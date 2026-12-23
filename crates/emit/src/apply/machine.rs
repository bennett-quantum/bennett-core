//! Instruction dispatch after the definite prefix.
//!
//! Each program point that some input may be at has its own state. A step changes the state of its point and
//! nothing else, so it needs no guard; states are merged where inputs meet (`docs/design/emitter.md`).

use std::collections::{BTreeMap, BTreeSet};

use bennett_ir::{BinOp, BlockId, CastOp, Fault, Inst, Operand, Predicate, Slot, Target, Terminator};

use super::allowance::{self, Stop};
use super::bits::{Bit, Checkpoint, Circuit, Word, ZERO, constant, definite};
use super::calls::{Call, Program};
use super::cases::{self, Cases, Name};
use super::definite::Fact;
use super::frames::{Frames, State};
use super::memory::{Access, AccessError, Memory};
use super::merges::{Facts, Held, Merges, Value};
use super::order::{Order, Place, Reads, Schedule};
use super::steps::{Meetings, Steps, Taken};
use super::switches::Edges;
use super::symbolic::{IndirectCall, Point, Step};
use super::truth::Table;
use super::{ApplyError, Copies, arithmetic, shifts, stack};

const STACK: &str = "a stack pointer where stack bytes are allocated";

/// The inputs that wait at each point, by the bit that is set for those of one route, in the order of the schedule.
type Waiting = BTreeMap<Place, (Point, Vec<(Bit, State)>)>;

/// What the machine starts from.
pub(super) struct Start<'s> {
    pub(super) slots: &'s [Word],
    /// The slots of loops that were constant in an earlier pass and are not now (`Passes`).
    pub(super) varied: &'s BTreeSet<Slot>,
    pub(super) point: Point,
    pub(super) enabled: Bit,
    /// The steps an input may still take.
    pub(super) remaining: u64,
}

struct Emitted {
    copies: Copies,
    rounds: u64,
    /// Toffolis, then scratch qubits.
    cost: [usize; 2],
}

enum End {
    /// The circuit is dearer than one that is there already.
    Dearer,
    /// It wrote more than it may.
    Limit,
    Stop(Stop),
}

impl From<Stop> for End {
    fn from(stop: Stop) -> Self {
        Self::Stop(stop)
    }
}

impl From<ApplyError> for End {
    fn from(error: ApplyError) -> Self {
        Self::Stop(error.into())
    }
}

/// Emits the machine under each schedule and keeps the cheapest circuit; `finish` adds the copy out, for its cost.
/// Without a replay a schedule can emit many passes that no input takes, so neither gets much more work than the
/// others need: the limit starts at what loading the module wrote and doubles. Each may use the whole allowance of
/// the program, or the first could leave none for a cheaper one.
pub(super) fn run<'a>(
    circuit: &mut Circuit,
    program: &mut Program<'a>,
    memory: &mut Memory<'_>,
    start: &Start<'_>,
    finish: &dyn Fn(&mut Circuit, Copies),
) -> Result<(Copies, u64), Stop> {
    let checkpoint = circuit.checkpoint();
    let before = memory.clone();
    let written = program.written();
    let emit = |circuit: &mut Circuit, program: &mut Program<'a>, schedule, limit, rival: Option<&Emitted>| {
        let mut memory = before.clone();
        let result = drive(circuit, program, &mut memory, start, schedule, limit, rival.map(|rival| rival.cost));
        let result = result.map(|mut emitted| {
            let end = circuit.checkpoint();
            finish(circuit, emitted.copies.clone());
            emitted.cost = cost(circuit, &checkpoint, &end);
            circuit.rewind(end);
            (emitted, circuit.detach(&checkpoint), memory)
        });
        if result.is_err() {
            circuit.rewind(checkpoint.clone());
        }
        program.rewound(circuit.forward_len(), written);
        result
    };
    let mut limit = allowance::loaded(program.module());
    let mut kept = loop {
        let limited = match emit(circuit, program, Schedule::Joins, Some(limit), None) {
            Ok(joins) => {
                break match emit(circuit, program, Schedule::Clock, None, Some(&joins.0)) {
                    Ok(clock) if clock.0.cost <= joins.0.cost => clock,
                    Ok(_) | Err(_) => joins,
                };
            }
            Err(End::Stop(Stop::Spent)) => return Err(Stop::Spent),
            Err(End::Limit) => Some(limit),
            Err(End::Dearer | End::Stop(_)) => None,
        };
        match emit(circuit, program, Schedule::Clock, limited, None) {
            // It wrote no more than the limit, and waiting did.
            Ok(clock) => break clock,
            Err(End::Limit) => limit = limit.saturating_mul(2),
            Err(End::Dearer) => return Err(Stop::Spent),
            Err(End::Stop(stop)) => return Err(stop),
        }
    };
    // An order of the blocks lets inputs meet that the program's own values can keep apart.
    for reads in [Reads::Selectors, Reads::Addresses, Reads::Conditions] {
        if let Ok(apart) = emit(circuit, program, Schedule::Apart(reads), Some(limit), Some(&kept.0))
            && apart.0.cost < kept.0.cost
        {
            kept = apart;
        }
    }
    let (emitted, suffix, after) = kept;
    circuit.replace_after(checkpoint, suffix);
    *memory = after;
    Ok((emitted.copies, emitted.rounds))
}

/// Toffolis of the finished circuit since `start`, twice for those before the copy out, which is emitted once, and
/// scratch qubits.
fn cost(circuit: &Circuit, start: &Checkpoint, copy_out: &Checkpoint) -> [usize; 2] {
    let gates = circuit.forward_gates();
    let (start, copy_out) = (circuit.before(start).len(), circuit.before(copy_out).len());
    let mut holders = circuit.holders();
    holders.toffolis(&gates[..start]);
    let [forward, copies] = [start..copy_out, copy_out..gates.len()].map(|part| holders.toffolis(&gates[part]));
    [
        forward.saturating_mul(2).saturating_add(copies),
        circuit.peak_scratch().map_or(usize::MAX, |scratch| scratch as usize),
    ]
}

fn drive<'a>(
    circuit: &mut Circuit,
    program: &mut Program<'a>,
    memory: &mut Memory<'_>,
    start: &Start<'_>,
    schedule: Schedule,
    limit: Option<u64>,
    rival: Option<[usize; 2]>,
) -> Result<Emitted, End> {
    let rival = [rival, program.rival()].into_iter().flatten().min();
    let mut counted = circuit.forward_len();
    let mut holders = circuit.holders();
    holders.toffolis(circuit.forward_gates());
    let (mut spent, mut written) = (0usize, 0u64);
    let state = State {
        frames: Frames::placed(program, start.slots, start.point.copy),
        bytes: std::mem::take(&mut memory.bytes),
        facts: Facts::default(),
        steps: Steps::NONE,
        cases: None,
    };
    memory.cases = memory.merges.replay.is_none().then(Cases::default);
    memory.step = cases::Step::default();
    let mut machine = Machine {
        circuit,
        program,
        memory,
        order: Order::new(schedule),
        waiting: Waiting::new(),
        meetings: Meetings::default(),
        taken: Taken::new(),
        remaining: start.remaining,
        steps: Steps::NONE,
        enabled: start.enabled,
        copies: Copies::default(),
        zeros: BTreeMap::new(),
    };
    let mut apart = machine.order.around(machine.program, start.point);
    apart.retain(|&slot| start.varied.contains(&machine.program.slot(start.point, slot)));
    machine.part(&apart, start.enabled, state, &mut |machine, enabled, mut state| {
        state.cases = machine.memory.cases.clone();
        machine.wait(start.point, enabled, state);
    });
    let (mut rounds, mut last) = (0, None);
    let (loaded, mut followed) = (allowance::loaded(machine.program.module()), 0);
    while let Some((_, (point, routes))) = machine.waiting.pop_first() {
        // Each gate is there twice, forward and inverse.
        let gates = &machine.circuit.forward_gates()[counted..];
        spent = spent.saturating_add(holders.toffolis(gates).saturating_mul(2));
        written += gates.iter().map(|gate| 2 * allowance::gate(gate) + machine.memory.replay_bits()).sum::<u64>();
        written += allowance::record::<(Place, Point, Bit, State)>(routes.len());
        counted = machine.circuit.forward_len();
        let scratch = machine.circuit.peak_scratch().map_or(usize::MAX, |scratch| scratch as usize);
        if rival.is_some_and(|rival| [spent, scratch] > rival) {
            return Err(End::Dearer);
        }
        if limit.is_some_and(|limit| written > limit) {
            return Err(End::Limit);
        }

        followed += machine.memory.step.written();
        let (enabled, mut state) = machine.meet(routes);
        if let Some(cases) = &mut state.cases {
            followed += cases.written();
            // Following the cases may write as much as the module and the gates, and no more.
            if followed > loaded + written {
                cases.forget();
            }
        }
        machine.memory.cases = state.cases.take();
        if let Some(inputs) = machine.memory.inputs(machine.circuit, enabled) {
            if inputs == Table::default() {
                continue;
            }
            machine.taken.step(&mut state.steps, &inputs);
        }
        if let Some(cases) = &machine.memory.cases {
            machine.memory.step = cases::Step::new(machine.circuit, cases, enabled);
            state.steps.bound(cases.steps());
        }
        let least = state.steps.least();
        if least >= start.remaining {
            // No input here can take the step.
            machine.copies.faulted.push((enabled, Fault::Budget));
            continue;
        }
        if schedule != Schedule::Clock || last != Some(least) {
            rounds += 1;
            last = Some(least);
        }
        machine.circuit.sources.round(rounds - 1);
        machine.steps = state.steps.clone();
        machine.enabled = enabled;
        machine.step(point, enabled, state)?;
    }
    Ok(Emitted { copies: machine.copies, rounds, cost: [0, 0] })
}

struct Machine<'m, 'a, 'b> {
    circuit: &'m mut Circuit,
    program: &'m mut Program<'a>,
    /// Between steps its bytes are of no point: every state has its own.
    memory: &'m mut Memory<'b>,
    order: Order,
    waiting: Waiting,
    meetings: Meetings,
    taken: Taken,
    remaining: u64,
    /// The steps that the inputs at the current point took before.
    steps: Steps,
    /// The bit that is set for the inputs at the current point.
    enabled: Bit,
    copies: Copies,
    /// The words of the slots at entry, by width.
    zeros: BTreeMap<usize, Value>,
}

impl<'a> Machine<'_, 'a, '_> {
    /// The inputs of all `routes`, each of which took one of them: an input waits at one point only.
    fn meet(&mut self, mut routes: Vec<(Bit, State)>) -> (Bit, State) {
        if routes.len() == 1 {
            return routes.remove(0);
        }
        self.circuit.sources.work("meeting");
        let (mut guards, mut frames, mut bytes, mut facts) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let (mut steps, mut cases) = (Vec::new(), Vec::new());
        for (guard, state) in routes {
            guards.push(guard);
            frames.push(state.frames);
            bytes.push(state.bytes);
            facts.push(state.facts);
            steps.push(state.steps);
            cases.extend(state.cases);
        }
        let enabled = guards.iter().fold(ZERO, |enabled, &route| self.circuit.xor(enabled, route));
        let common = Facts::common(&facts);
        let merges = self.memory.merges.len();
        let known = facts.clone();
        let routes = self.memory.merges.routes_with(guards.into_iter().map(Some).collect(), facts);
        let frames = Frames::merge(&mut self.memory.merges, routes, &frames);
        let steps = self.meetings.meet(routes, steps);
        let bytes = self.memory.merge(routes, &bytes);
        let merges = merges..self.memory.merges.len();
        let cases = (!cases.is_empty()).then(|| {
            let named = Cases::names(&self.memory.merges, &cases, merges.clone());
            let mut live = BTreeSet::new();
            let mut visit = |value: &Value| {
                let bits = self.memory.merges.bits(value).filter_map(Name::of);
                live.extend(bits.filter(|name| named.contains(name)));
            };
            frames.visit(&mut visit);
            bytes.values().for_each(visit);
            Cases::meet(&mut self.memory.merges, &cases, |route, bit| known[route].apply(bit), merges, &live)
        });
        (enabled, State { frames, bytes, facts: common, steps, cases })
    }

    /// Lets the inputs with `enabled` set, which took a step, wait at `point`.
    fn go(&mut self, point: Point, enabled: Bit, mut state: State) {
        state.steps = self.steps.next();
        state.cases = self.memory.cases.as_ref().map(Cases::next);
        self.wait(point, enabled, state);
    }

    fn wait(&mut self, point: Point, enabled: Bit, state: State) {
        if !enabled.is_zero() && !state.cases.as_ref().is_some_and(Cases::nobody) {
            let at = (&*self.program, &self.memory.merges);
            let place = self.order.place(at, point, &state.frames, state.steps.least());
            self.waiting.entry(place).or_insert_with(|| (point, Vec::new())).1.push((enabled, state));
        }
    }

    /// Gives `then` the inputs with `enabled` set, parted by their values of `slots`, which are then constants for each
    /// part. They stay together if neither a replay nor the cases give the values.
    fn part(&mut self, slots: &[Slot], enabled: Bit, state: State, then: &mut dyn FnMut(&mut Self, Bit, State)) {
        let Some((&slot, others)) = slots.split_first() else { return then(self, enabled, state) };
        if enabled.is_zero() || self.memory.merges.constant(state.frames.slot(slot)).is_some() {
            return self.part(others, enabled, state, then);
        }
        let word = self.memory.merges.word(self.circuit, state.frames.slot(slot));
        let word: Word = word.into_iter().map(|bit| state.facts.apply(bit)).collect();
        let Some(values) = self.memory.possible(self.circuit, &word, enabled) else {
            return self.part(others, enabled, state, then);
        };
        let mut rest = enabled;
        let last = values.last().copied();
        for value in values {
            let here = constant(value, word.len());
            let inputs = if Some(value) == last {
                rest
            } else {
                let equal = arithmetic::compare(self.circuit, Predicate::Eq, &word, &here);
                let inputs = self.circuit.and(enabled, equal);
                rest = self.circuit.xor(rest, inputs);
                inputs
            };
            let mut state = state.clone();
            state.facts.assume_word(&word, value);
            state.frames.set(slot, Value::now(here));
            self.only(&word, |held| held == value, |machine| machine.part(others, inputs, state, then));
        }
    }

    /// Does `then` for the inputs where `word` has a value that `keep` allows.
    fn only(&mut self, word: &[Bit], keep: impl Fn(u128) -> bool, then: impl FnOnce(&mut Self)) {
        let all = self.memory.cases.clone();
        self.memory.restrict(self.circuit, word, keep);
        then(self);
        self.memory.cases = all;
    }

    /// Writes a value that the step computed.
    fn set(&mut self, state: &mut State, slot: Slot, value: Value) {
        self.memory.keep(self.circuit, &value);
        state.frames.set(slot, value);
    }

    fn set_stack(&mut self, state: &mut State, pointer: Value) {
        self.memory.keep(self.circuit, &pointer);
        state.frames.set_stack(pointer);
    }

    /// The inputs with `enabled` set that could take the current step. The others stop at the budget.
    fn in_time(&mut self, enabled: Bit) -> Bit {
        let late = self.meetings.reached(self.circuit, &mut self.memory.merges, &self.steps, self.remaining);
        let late = self.circuit.and(enabled, late);
        if late.is_zero() {
            return enabled;
        }
        self.copies.faulted.push((late, Fault::Budget));
        self.circuit.xor(enabled, late)
    }

    fn fault(&mut self, enabled: Bit, fault: Fault) {
        if !enabled.is_zero() {
            let enabled = self.in_time(enabled);
            self.copies.faulted.push((enabled, fault));
        }
    }

    /// Lets the inputs with `failed` set stop at `fault`. The others are left.
    fn check(&mut self, enabled: Bit, facts: &mut Facts, failed: Bit, fault: Fault) -> Bit {
        if failed.is_zero() {
            return enabled;
        }
        self.memory.restrict(self.circuit, &[failed], |failed| failed == 0);
        facts.assume(failed, false);
        let stopped = self.circuit.and(enabled, failed);
        self.fault(stopped, fault);
        self.circuit.xor(enabled, stopped)
    }

    fn step(&mut self, point: Point, enabled: Bit, mut state: State) -> Result<(), Stop> {
        self.circuit.sources.visit(self.program.copy(point.copy).frame.callee, point, enabled);
        self.circuit.sources.step(self.program.block(point), point.index);
        let target = self.program.indirect_target(point).map(|target| self.word(point, &state, target));
        self.program.arrive(self.circuit, point, self.memory, enabled, target)?;
        let block = self.program.block(point);
        let Some(inst) = block.insts.get(point.index) else {
            return self.leave(point, enabled, state, &block.term);
        };
        let next = point.next();
        if let Some((dst, value)) = self.wiring(point, &state, inst) {
            self.set(&mut state, dst, value);
            self.go(next, enabled, state);
            return Ok(());
        }
        match inst {
            Inst::Load { width, dst, address } => {
                let address = self.word(point, &state, address);
                std::mem::swap(&mut self.memory.bytes, &mut state.bytes);
                let loaded = self.memory.load(self.circuit, &address, enabled, *width);
                std::mem::swap(&mut self.memory.bytes, &mut state.bytes);
                if let Some((enabled, value)) = self.accessed(point, enabled, &mut state.facts, "load", loaded)? {
                    self.set(&mut state, *dst, value);
                    self.go(next, enabled, state);
                }
            }
            Inst::Store { width, value, address } => {
                let address = self.word(point, &state, address);
                let bits = self.bits(point, &state, value);
                std::mem::swap(&mut self.memory.bytes, &mut state.bytes);
                let stored = self.memory.store(self.circuit, &address, enabled, *width, bits);
                std::mem::swap(&mut self.memory.bytes, &mut state.bytes);
                if let Some((enabled, _)) = self.accessed(point, enabled, &mut state.facts, "store", stored)? {
                    self.go(next, enabled, state);
                }
            }
            Inst::Alloca { size, dst } => {
                let size = self.word(point, &state, size);
                let [current, _] = self.stack(&state);
                let floor = self.program.stack_floor();
                let (top, failed) = stack::reserve(self.circuit, &current, &size, floor, true);
                let enabled = self.check(enabled, &mut state.facts, failed, Fault::StackOverflow);
                let top = Value::now(top);
                self.set(&mut state, *dst, top.clone());
                self.set_stack(&mut state, top);
                self.go(next, enabled, state);
            }
            Inst::StackSave { dst } => {
                let [current, _] = state.frames.stack().expect(STACK).clone();
                self.set(&mut state, *dst, current);
                self.go(next, enabled, state);
            }
            Inst::StackRestore { pointer } => {
                let pointer = self.word(point, &state, pointer);
                let [current, top] = self.stack(&state);
                let failed = stack::bad_restore(self.circuit, &current, &top, &pointer);
                let enabled = self.check(enabled, &mut state.facts, failed, Fault::BadStackRestore);
                self.set_stack(&mut state, Value::now(pointer));
                self.go(next, enabled, state);
            }
            Inst::Call { .. } | Inst::CallIndirect { .. } => self.call(point, enabled, state),
            Inst::Binary { .. }
            | Inst::Compare { .. }
            | Inst::Select { .. }
            | Inst::Cast { .. }
            | Inst::Setjmp { .. }
            | Inst::ReturnAddress { .. }
            | Inst::FuncAddr { .. }
            | Inst::Effect { .. }
            | Inst::Qalloc { .. }
            | Inst::QallocBy { .. }
            | Inst::Qwidth { .. }
            | Inst::Qfree { .. }
            | Inst::Gate { .. }
            | Inst::GateAt { .. }
            | Inst::RotateBy { .. }
            | Inst::GateBy { .. }
            | Inst::Measure { .. }
            | Inst::MeasureSlice { .. }
            | Inst::ApplyBlock(_)
            | Inst::Apply { .. } => {
                let mut slots = Vec::new();
                inst.visit_uses(|slot| slots.push(slot));
                let words: Vec<_> =
                    slots.into_iter().map(|slot| (slot, self.word(point, &state, &Operand::Slot(slot)))).collect();
                let read = |operand: &Operand| match operand {
                    Operand::Const(value) => constant(value.value(), value.width().bits() as usize),
                    Operand::Slot(slot) => {
                        let read = words.iter().find(|(read, _)| read == slot);
                        read.expect("a slot the instruction reads").1.clone()
                    }
                };
                match self.program.copy(point.copy).frame.step(self.circuit, read, point, None)? {
                    Step::Write(next, dst, word) => {
                        self.set(&mut state, dst, Value::now(word));
                        self.go(next, enabled, state);
                    }
                    Step::CheckedTransfer(next, writes, _, faults) => {
                        let enabled = faults.into_iter().fold(enabled, |enabled, (failed, fault)| {
                            self.check(enabled, &mut state.facts, failed, fault)
                        });
                        for (slot, word) in writes {
                            self.set(&mut state, slot, Value::now(word));
                        }
                        self.go(next, enabled, state);
                    }
                    Step::Fault(fault) => self.fault(enabled, fault),
                    Step::Jump(_)
                    | Step::Branch(..)
                    | Step::Switch(..)
                    | Step::Indirect
                    | Step::Return(_)
                    | Step::Transfer(..)
                    | Step::Inactive => unreachable!("an operation goes on or faults"),
                }
            }
        }
        Ok(())
    }

    /// The instruction's slot and value if it only wires bits, or chooses between two values: those need no gate
    /// before they are read. A bitwise operation emits its gates for the pairs of bits without a constant.
    fn wiring(&mut self, point: Point, state: &State, inst: &Inst) -> Option<(Slot, Value)> {
        Some(match inst {
            Inst::Cast { op, dst, value, to, .. } => {
                let mut bits = self.bits(point, state, value);
                let pad = if *op == CastOp::Sext { bits[bits.len() - 1] } else { Held::Now(ZERO) };
                bits.resize(to.bits() as usize, pad);
                (*dst, Value::new(bits))
            }
            Inst::Select { dst, cond, if_true, if_false, .. } => {
                let condition = self.word(point, state, cond)[0];
                let value = match condition.literal() {
                    Some(value) => self.value(point, state, if value { if_true } else { if_false }),
                    None => {
                        let values = [if_false, if_true].map(|choice| self.value(point, state, choice));
                        let routes = self.memory.merges.routes(vec![None, Some(condition)]);
                        let merged = self.memory.merges.merge(routes, values.into());
                        self.memory.chosen(self.circuit, &[condition], [(0, 0), (1, 1)], &merged);
                        merged
                    }
                };
                (*dst, value)
            }
            Inst::Binary { op: op @ (BinOp::And | BinOp::Or | BinOp::Xor), dst, lhs, rhs, .. } => {
                let (left, right) = (self.bits(point, state, lhs), self.bits(point, state, rhs));
                let bits: Vec<_> = left.into_iter().zip(right).map(|(a, b)| self.bitwise(*op, a, b)).collect();
                (*dst, Value::new(bits))
            }
            Inst::Binary { op: op @ (BinOp::Shl | BinOp::Lshr | BinOp::Ashr), dst, lhs, rhs, .. } => {
                let amount = definite(&self.word(point, state, rhs))?;
                (*dst, Value::new(shifts::wired(*op, &self.bits(point, state, lhs), amount, Held::Now(ZERO))))
            }
            Inst::Binary { .. }
            | Inst::Compare { .. }
            | Inst::Load { .. }
            | Inst::Store { .. }
            | Inst::Alloca { .. }
            | Inst::StackSave { .. }
            | Inst::StackRestore { .. }
            | Inst::Call { .. }
            | Inst::CallIndirect { .. }
            | Inst::Setjmp { .. }
            | Inst::ReturnAddress { .. }
            | Inst::FuncAddr { .. }
            | Inst::Effect { .. }
            | Inst::Qalloc { .. }
            | Inst::QallocBy { .. }
            | Inst::Qwidth { .. }
            | Inst::Qfree { .. }
            | Inst::Gate { .. }
            | Inst::GateAt { .. }
            | Inst::RotateBy { .. }
            | Inst::GateBy { .. }
            | Inst::Measure { .. }
            | Inst::MeasureSlice { .. }
            | Inst::ApplyBlock(_)
            | Inst::Apply { .. } => return None,
        })
    }

    fn bitwise(&mut self, op: BinOp, left: Held, right: Held) -> Held {
        let (bit, constant) = match (left.literal(), right.literal()) {
            (_, Some(constant)) => (left, constant),
            (Some(constant), None) => (right, constant),
            (None, None) => {
                let [left, right] = [left, right].map(|bit| self.read(bit));
                if let Some(result) = [(left, right), (right, left)]
                    .into_iter()
                    .find_map(|(bit, other)| other.literal().map(|constant| masked(op, Held::Now(bit), constant)))
                {
                    return result;
                }
                let result = arithmetic::binary(self.circuit, op, &[left], &[right]).expect("a bitwise operation");
                return Held::Now(result[0]);
            }
        };
        masked(op, bit, constant)
    }

    /// The bit itself, or its value if every input at the current point has the same.
    fn read(&mut self, bit: Held) -> Bit {
        self.memory.read(self.circuit, bit, self.enabled)
    }

    /// The inputs whose access succeeded, and its value. The others stop.
    fn accessed<T>(
        &mut self,
        point: Point,
        mut enabled: Bit,
        facts: &mut Facts,
        operation: &'static str,
        access: Result<Access<T>, AccessError>,
    ) -> Result<Option<(Bit, T)>, Stop> {
        let Access { value, mut faults, always_faults } = match access {
            Ok(access) => access,
            Err(error) => {
                if let Some(fault) = self.program.no_access(point, operation, error)? {
                    self.fault(enabled, fault);
                }
                return Ok(None);
            }
        };
        let rest = if always_faults { faults.pop() } else { None };
        for (failed, fault) in faults {
            enabled = self.check(enabled, facts, failed, fault);
        }
        if let Some((_, fault)) = rest {
            self.fault(enabled, fault);
            return Ok(None);
        }
        Ok(Some((enabled, value)))
    }

    fn call(&mut self, point: Point, enabled: Bit, state: State) {
        let called = self.program.call(point, |target| {
            let bits = bits(self.program, &self.memory.merges, point, &state, target);
            bits.into_iter().map(|bit| state.facts.apply(self.memory.read(self.circuit, bit, self.enabled))).collect()
        });
        match called {
            Call::None => {}
            Call::Fault(fault) => self.fault(enabled, fault),
            Call::One(child, args) => self.enter(point, enabled, state, child, args),
            Call::Several(IndirectCall { address, args, targets, invalid_possible }) => {
                let mut unmatched = enabled;
                // Every input takes the only target left when the others have no copy.
                let only = targets.len() == 1 && !invalid_possible;
                for (target, child) in targets {
                    let take = if only { enabled } else { self.equal(enabled, &address, u128::from(target)) };
                    if invalid_possible {
                        unmatched = self.circuit.xor(unmatched, take);
                    }
                    match child {
                        Ok(child) => {
                            let mut state = state.clone();
                            let value = u128::from(target);
                            state.facts.assume_word(&address, value);
                            self.only(
                                &address,
                                |address| address == value,
                                |machine| {
                                    machine.enter(point, take, state, child, args);
                                },
                            );
                        }
                        Err(fault) => self.fault(take, fault),
                    }
                }
                if invalid_possible {
                    self.fault(unmatched, Fault::BadIndirect);
                }
            }
        }
    }

    fn enter(&mut self, point: Point, mut enabled: Bit, mut state: State, child: usize, args: &[Operand]) {
        if enabled.is_zero() {
            return;
        }
        if !self.program.frame_fits(child) {
            return self.fault(enabled, Fault::StackOverflow);
        }
        let stack = state.frames.stack().is_some().then(|| {
            let [current, _] = self.stack(&state);
            let (top, failed) = self.program.reserve_frame(self.circuit, child, &current);
            enabled = self.check(enabled, &mut state.facts, failed, Fault::StackOverflow);
            let top = Value::now(top);
            self.memory.keep(self.circuit, &top);
            top
        });
        let args: Vec<_> = args.iter().map(|arg| self.value(point, &state, arg)).collect();
        let frame = &self.program.copy(child).frame;
        let function = frame.module.function(frame.callee);
        let mut slots: Vec<_> = (0..function.slot_count())
            .map(|slot| {
                let width = frame.slot_width(Slot(slot as u32));
                self.zeros.entry(width).or_insert_with(|| Value::now(vec![ZERO; width])).clone()
            })
            .collect();
        for (param, arg) in function.params.iter().zip(args) {
            slots[param.slot.index()] = arg;
        }
        let state = State { frames: state.frames.enter(slots, stack), ..state };
        self.go(Point { copy: child, ..Point::entry(BlockId(0)) }, enabled, state);
    }

    fn leave(&mut self, point: Point, enabled: Bit, mut state: State, term: &'a Terminator) -> Result<(), Stop> {
        match term {
            Terminator::Jump(target) => self.jump(point, enabled, state, target),
            Terminator::Branch { cond, if_true, if_false } => {
                let condition = self.word(point, &state, cond)[0];
                if let Some(value) = condition.literal() {
                    self.assume(point, &mut state, cond, value);
                    self.jump(point, enabled, state, if value { if_true } else { if_false });
                } else {
                    let yes = self.circuit.and(enabled, condition);
                    let no = self.circuit.xor(enabled, yes);
                    for (take, value, target) in [(yes, true, if_true), (no, false, if_false)] {
                        let mut state = state.clone();
                        self.assume(point, &mut state, cond, value);
                        state.facts.assume(yes, value);
                        let taken = |bit| (bit == 1) == value;
                        self.only(&[condition], taken, |machine| machine.jump(point, take, state, target));
                    }
                }
            }
            Terminator::Return(value) => {
                let Some((resume, dst)) = self.program.copy(point.copy).caller else {
                    let word = value.as_ref().map_or_else(Word::new, |value| self.word(point, &state, value));
                    self.memory.bytes = state.bytes;
                    let word = self.program.returned(self.circuit, word, self.memory);
                    let enabled = self.in_time(enabled);
                    self.copies.returned.push((enabled, word));
                    return Ok(());
                };
                let value = dst.zip(value.as_ref()).map(|(dst, value)| (dst, self.value(point, &state, value)));
                state.frames = state.frames.caller().expect("a copied call has a caller").clone();
                if let Some((dst, value)) = value {
                    state.frames.set(dst, value);
                }
                self.go(resume, enabled, state);
            }
            Terminator::Switch { value, .. } => {
                let selector = self.word(point, &state, value);
                let frame = &self.program.copy(point.copy).frame;
                match frame.step(self.circuit, |_| selector.clone(), point, None)? {
                    Step::Jump(target) => self.jump(point, enabled, state, target),
                    Step::Switch(edges) => self.switch(point, enabled, &state, &selector, edges),
                    Step::Write(..)
                    | Step::Branch(..)
                    | Step::Indirect
                    | Step::Return(_)
                    | Step::Transfer(..)
                    | Step::CheckedTransfer(..)
                    | Step::Inactive
                    | Step::Fault(_) => unreachable!("a switch jumps"),
                }
            }
            Terminator::Exit(_) => self.fault(enabled, Fault::ExitInRegion),
            Terminator::Fault(fault) => self.fault(enabled, *fault),
            Terminator::Longjmp { .. } => unreachable!("checked the terminators before lowering"),
        }
        Ok(())
    }

    fn switch(&mut self, point: Point, enabled: Bit, state: &State, selector: &[Bit], mut edges: Edges<'a>) {
        if let Some(values) = self.memory.possible(self.circuit, selector, enabled) {
            edges.cases.retain(|case| values.contains(&case.value));
            if edges.cases.len() == values.len() {
                edges.default = None;
            }
        }
        // The inputs that no other edge takes need no test.
        let last = match edges.default {
            Some(default) => Some((None, default)),
            None => edges.cases.pop().map(|case| (Some(case.value), &case.target)),
        };
        let tested: BTreeSet<_> = edges.cases.iter().map(|case| case.value).collect();
        let mut unmatched = enabled;
        for case in edges.cases {
            let take = self.equal(enabled, selector, case.value);
            // Case values are distinct, so removing a matching dispatch is an XOR.
            unmatched = self.circuit.xor(unmatched, take);
            let mut state = state.clone();
            state.facts.assume_word(selector, case.value);
            self.only(selector, |value| value == case.value, |machine| machine.jump(point, take, state, &case.target));
        }
        if let Some((value, target)) = last {
            let mut state = state.clone();
            if let Some(value) = value {
                state.facts.assume_word(selector, value);
            }
            self.only(
                selector,
                |value| !tested.contains(&value),
                |machine| machine.jump(point, unmatched, state, target),
            );
        }
    }

    /// Adds what the inputs know that branch on `condition` with this `value`.
    fn assume(&mut self, point: Point, state: &mut State, condition: &Operand, value: bool) {
        let bit = self.word(point, state, condition)[0];
        state.facts.assume(bit, value);
        // The comparison in the same block still has the operands it read.
        let mut insts = self.program.block(point).insts.iter();
        let compared = insts.find_map(|inst| {
            let Inst::Compare { pred, dst, lhs, rhs, .. } = inst else { return None };
            (*condition == Operand::Slot(*dst)).then_some((*pred, lhs, rhs))
        });
        if let Some((pred, lhs, rhs)) = compared
            && pred == if value { Predicate::Eq } else { Predicate::Ne }
        {
            for (left, right) in self.word(point, state, lhs).into_iter().zip(self.word(point, state, rhs)) {
                match (left.literal(), right.literal()) {
                    (_, Some(value)) => state.facts.assume(left, value),
                    (Some(value), None) => state.facts.assume(right, value),
                    (None, None) => {}
                }
            }
        }
    }

    /// Whether an input with `enabled` set has the constant `value` in `word`.
    fn equal(&mut self, enabled: Bit, word: &[Bit], value: u128) -> Bit {
        let equal = arithmetic::compare(self.circuit, Predicate::Eq, word, &constant(value, word.len()));
        self.circuit.and(enabled, equal)
    }

    fn jump(&mut self, point: Point, enabled: Bit, mut state: State, target: &Target) {
        if enabled.is_zero() {
            return;
        }
        let params = &self.program.function(point).block(target.block).params;
        // The arguments are read before any parameter is written.
        let incoming: Vec<_> =
            params.iter().zip(&target.args).map(|(param, arg)| (param.slot, self.value(point, &state, arg))).collect();
        // A value that was no constant in the last pass is data of the loop, and to part the inputs by it would list them.
        let mut apart = self.order.apart(self.program, point, target.block).to_vec();
        apart.retain(|&slot| self.memory.merges.constant(state.frames.slot(slot)).is_some());
        for (slot, value) in incoming {
            state.frames.set(slot, value);
        }
        self.part(&apart, enabled, state, &mut |machine, enabled, state| {
            machine.go(Point { copy: point.copy, ..Point::entry(target.block) }, enabled, state);
        });
    }

    fn stack(&mut self, state: &State) -> [Word; 2] {
        let stack = state.frames.stack().expect(STACK);
        let stack = stack.each_ref().map(|pointer| self.memory.merges.bits(pointer).collect::<Vec<_>>());
        stack.map(|bits| bits.into_iter().map(|bit| self.read(bit)).collect())
    }

    /// The operand's value, chosen now.
    fn word(&mut self, point: Point, state: &State, operand: &Operand) -> Word {
        let bits = self.bits(point, state, operand);
        bits.into_iter().map(|bit| state.facts.apply(self.read(bit))).collect()
    }

    fn bits(&self, point: Point, state: &State, operand: &Operand) -> Vec<Held> {
        bits(self.program, &self.memory.merges, point, state, operand)
    }

    /// The operand's value as it is: moving it emits nothing.
    fn value(&self, point: Point, state: &State, operand: &Operand) -> Value {
        match operand {
            Operand::Slot(slot) if !self.program.copy(point.copy).frame.constants.knows(*slot) => {
                state.frames.slot(*slot).clone()
            }
            Operand::Slot(_) | Operand::Const(_) => Value::new(self.bits(point, state, operand)),
        }
    }
}

/// The bitwise operation of `bit` and a constant.
fn masked(op: BinOp, bit: Held, constant: bool) -> Held {
    // The constant that decides the result alone is 0 for an AND and 1 for an OR.
    if op == BinOp::Xor {
        bit.with_flip(constant)
    } else if constant == (op == BinOp::Or) {
        Held::Now(Bit::Constant(constant))
    } else {
        bit
    }
}

fn bits(program: &Program<'_>, merges: &Merges, point: Point, state: &State, operand: &Operand) -> Vec<Held> {
    let slot = match operand {
        Operand::Const(value) => {
            let word = constant(value.value(), value.width().bits() as usize);
            return word.into_iter().map(Held::Now).collect();
        }
        Operand::Slot(slot) => *slot,
    };
    let constants = &program.copy(point.copy).frame.constants;
    let bits = merges.bits(state.frames.slot(slot)).enumerate();
    bits.map(|(index, bit)| match constants.fact(slot, index) {
        Fact::Unknown => bit,
        Fact::Literal(value) => Held::Now(Bit::Constant(value)),
        Fact::Argument(slot, index, inverted) => merges.bit(state.frames.slot(slot), index).with_flip(inverted),
    })
    .map(|bit| match bit {
        Held::Now(bit) => Held::Now(state.facts.apply(bit)),
        Held::Later { .. } => bit,
    })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_circuit_costs_its_gates_twice_and_the_copy_out_once() {
        let mut circuit = Circuit::new(6);
        let inputs = [0, 1, 2, 3].map(Bit::input);
        circuit.and(inputs[0], inputs[1]);
        let start = circuit.checkpoint();
        circuit.and(inputs[0], inputs[2]);
        circuit.and(inputs[1], inputs[2]);
        circuit.xor(inputs[0], inputs[3]);
        let copy_out = circuit.checkpoint();
        for target in [4, 5, 4] {
            circuit.xor_into(target, inputs[0], inputs[3]);
        }
        assert_eq!(cost(&circuit, &start, &copy_out), [2 * 2 + 3, 4]);
    }
}
