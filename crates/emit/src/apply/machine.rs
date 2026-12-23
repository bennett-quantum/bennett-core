//! One clock for instruction dispatch after the definite prefix.
//!
//! Each program point that some input may be at has its own state. A step changes the state of its point and
//! nothing else, so it needs no guard; states are merged where inputs meet (`docs/design/emitter.md`).

use std::collections::BTreeMap;

use bennett_ir::{BinOp, BlockId, CastOp, Fault, Inst, Operand, Predicate, Slot, Target, Terminator};

use super::allowance::Stop;
use super::bits::{Bit, Circuit, Word, ZERO, constant, definite};
use super::calls::{Call, Program};
use super::definite::Fact;
use super::frames::{Frames, State};
use super::memory::{Access, AccessError, Memory};
use super::merges::{Facts, Held, Merges, Value};
use super::switches::Edges;
use super::symbolic::{IndirectCall, Point, Step};
use super::{Copies, arithmetic, shifts, stack};

const STACK: &str = "a stack pointer where stack bytes are allocated";

/// The inputs that come to each point of the next tick, by the bit that is set for those of one route.
type Arrivals = BTreeMap<Point, Vec<(Bit, State)>>;

pub(super) fn run<'a>(
    circuit: &mut Circuit,
    program: &mut Program<'a>,
    slots: &[Word],
    memory: &mut Memory<'_>,
    start: (Point, Bit),
    remaining: u64,
) -> Result<(Copies, u64), Stop> {
    let prune = program.copies_on_reach();
    let mut counted = circuit.forward_len();
    let mut toffolis = 0;
    let state = State {
        frames: Frames::placed(program, slots, start.0.copy),
        bytes: std::mem::take(&mut memory.bytes),
        facts: Facts::default(),
    };
    let mut machine = Machine {
        circuit,
        program,
        memory,
        prune,
        next: Arrivals::new(),
        copies: Copies::default(),
        zeros: BTreeMap::new(),
    };
    machine.go(start.0, start.1, state);
    let mut ticks = 0;
    for _ in 0..remaining {
        let arrivals = std::mem::take(&mut machine.next);
        if arrivals.is_empty() {
            break;
        }

        // Each gate is there twice, forward and inverse.
        let gates = &machine.circuit.forward_gates()[counted..];
        toffolis += 2 * gates.iter().filter(|gate| gate.controls.len() == 2).count();
        counted = machine.circuit.forward_len();
        let scratch = machine.circuit.peak_scratch().map_or(usize::MAX, |scratch| scratch as usize);
        machine.program.check_rival(toffolis, scratch)?;

        for (point, routes) in arrivals {
            let (enabled, state) = machine.meet(routes);
            machine.step(point, enabled, state)?;
        }
        ticks += 1;
    }
    let mut copies = machine.copies;
    for routes in machine.next.into_values() {
        let enabled = routes.into_iter().fold(ZERO, |enabled, (route, _)| machine.circuit.xor(enabled, route));
        copies.faulted.push((enabled, Fault::Budget));
    }
    Ok((copies, ticks))
}

struct Machine<'m, 'a, 'b> {
    circuit: &'m mut Circuit,
    program: &'m mut Program<'a>,
    /// Between steps its bytes are of no point: every state has its own.
    memory: &'m mut Memory<'b>,
    prune: bool,
    next: Arrivals,
    copies: Copies,
    /// The words of the slots at entry, by width.
    zeros: BTreeMap<usize, Value>,
}

impl<'a> Machine<'_, 'a, '_> {
    /// The inputs of all `routes`, each of which took one of them in the last tick: an input comes from only
    /// one point and takes only one edge in a tick.
    fn meet(&mut self, mut routes: Vec<(Bit, State)>) -> (Bit, State) {
        if routes.len() == 1 {
            return routes.remove(0);
        }
        let (mut guards, mut frames, mut bytes, mut facts) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for (guard, state) in routes {
            guards.push(guard);
            frames.push(state.frames);
            bytes.push(state.bytes);
            facts.push(state.facts);
        }
        let enabled = guards.iter().fold(ZERO, |enabled, &route| self.circuit.xor(enabled, route));
        let common = Facts::common(&facts);
        let routes = self.memory.merges.routes_with(guards.into_iter().map(Some).collect(), facts);
        let frames = Frames::merge(&mut self.memory.merges, routes, &frames);
        (enabled, State { frames, bytes: self.memory.merge(routes, &bytes), facts: common })
    }

    fn go(&mut self, point: Point, enabled: Bit, state: State) {
        if !enabled.is_zero() {
            self.next.entry(point).or_default().push((enabled, state));
        }
    }

    fn fault(&mut self, enabled: Bit, fault: Fault) {
        if !enabled.is_zero() {
            self.copies.faulted.push((enabled, fault));
        }
    }

    /// Lets the inputs with `failed` set stop at `fault`. The others are left.
    fn check(&mut self, enabled: Bit, facts: &mut Facts, failed: Bit, fault: Fault) -> Bit {
        if failed.is_zero() {
            return enabled;
        }
        facts.assume(failed, false);
        let stopped = self.circuit.and(enabled, failed);
        self.fault(stopped, fault);
        self.circuit.xor(enabled, stopped)
    }

    fn step(&mut self, point: Point, enabled: Bit, mut state: State) -> Result<(), Stop> {
        if self.prune && self.memory.possible(self.circuit, &[], enabled).is_some_and(|values| values.is_empty()) {
            return Ok(());
        }
        let target = self.program.indirect_target(point).map(|target| self.word(point, &state, target));
        self.program.arrive(self.circuit, point, self.memory, enabled, target)?;
        let block = self.program.block(point);
        let Some(inst) = block.insts.get(point.index) else {
            return self.leave(point, enabled, state, &block.term);
        };
        let next = point.next();
        if let Some((dst, value)) = self.wiring(point, &state, inst) {
            state.frames.set(dst, value);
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
                    state.frames.set(*dst, value);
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
                state.frames.set(*dst, top.clone());
                state.frames.set_stack(top);
                self.go(next, enabled, state);
            }
            Inst::StackSave { dst } => {
                let [current, _] = state.frames.stack().expect(STACK).clone();
                state.frames.set(*dst, current);
                self.go(next, enabled, state);
            }
            Inst::StackRestore { pointer } => {
                let pointer = self.word(point, &state, pointer);
                let [current, top] = self.stack(&state);
                let failed = stack::bad_restore(self.circuit, &current, &top, &pointer);
                let enabled = self.check(enabled, &mut state.facts, failed, Fault::BadStackRestore);
                state.frames.set_stack(Value::now(pointer));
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
                        state.frames.set(dst, Value::now(word));
                        self.go(next, enabled, state);
                    }
                    Step::CheckedTransfer(next, writes, _, faults) => {
                        let enabled = faults.into_iter().fold(enabled, |enabled, (failed, fault)| {
                            self.check(enabled, &mut state.facts, failed, fault)
                        });
                        for (slot, word) in writes {
                            state.frames.set(slot, Value::now(word));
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
                        self.memory.merges.merge(routes, values.into())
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
                let [left, right] = [left, right].map(|bit| self.memory.merges.read(self.circuit, bit));
                let result = arithmetic::binary(self.circuit, op, &[left], &[right]).expect("a bitwise operation");
                return Held::Now(result[0]);
            }
        };
        // The constant that decides the result alone is 0 for an AND and 1 for an OR.
        if op == BinOp::Xor {
            bit.with_flip(constant)
        } else if constant == (op == BinOp::Or) {
            Held::Now(Bit::Constant(constant))
        } else {
            bit
        }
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
            bits.into_iter().map(|bit| state.facts.apply(self.memory.merges.read(self.circuit, bit))).collect()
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
                            state.facts.assume_word(&address, u128::from(target));
                            self.enter(point, take, state, child, args);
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
        let stack = state.frames.stack().map(|[current, _]| self.memory.merges.word(self.circuit, current));
        let stack = stack.map(|current| {
            let (top, failed) = self.program.reserve_frame(self.circuit, child, &current);
            enabled = self.check(enabled, &mut state.facts, failed, Fault::StackOverflow);
            Value::now(top)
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
                let known = condition.literal().or_else(|| {
                    let values = self.prune.then(|| self.memory.possible(self.circuit, &[condition], enabled))??;
                    (values.len() == 1).then(|| values.contains(&1))
                });
                if let Some(value) = known {
                    self.jump(point, enabled, state, if value { if_true } else { if_false });
                } else {
                    let yes = self.circuit.and(enabled, condition);
                    let no = self.circuit.xor(enabled, yes);
                    for (take, value, target) in [(yes, true, if_true), (no, false, if_false)] {
                        let mut state = state.clone();
                        self.assume(point, &mut state, cond, value);
                        state.facts.assume(yes, value);
                        self.jump(point, take, state, target);
                    }
                }
            }
            Terminator::Return(value) => {
                let Some((resume, dst)) = self.program.copy(point.copy).caller else {
                    let word = value.as_ref().map_or_else(Word::new, |value| self.word(point, &state, value));
                    self.memory.bytes = state.bytes;
                    let word = self.program.returned(self.circuit, word, self.memory);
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
        if self.prune
            && let Some(values) = self.memory.possible(self.circuit, selector, enabled)
        {
            edges.cases.retain(|case| values.contains(&case.value));
            if edges.cases.len() == values.len() {
                edges.default = None;
            }
        }
        // The inputs that no other edge takes need no test.
        let last = if edges.default.is_none() { edges.cases.pop().map(|case| &case.target) } else { edges.default };
        let mut unmatched = enabled;
        for case in edges.cases {
            let take = self.equal(enabled, selector, case.value);
            // Case values are distinct, so removing a matching dispatch is an XOR.
            unmatched = self.circuit.xor(unmatched, take);
            let mut state = state.clone();
            state.facts.assume_word(selector, case.value);
            self.jump(point, take, state, &case.target);
        }
        if let Some(last) = last {
            self.jump(point, unmatched, state.clone(), last);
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
        for (slot, value) in incoming {
            state.frames.set(slot, value);
        }
        self.go(Point { copy: point.copy, ..Point::entry(target.block) }, enabled, state);
    }

    fn stack(&mut self, state: &State) -> [Word; 2] {
        let stack = state.frames.stack().expect(STACK);
        stack.each_ref().map(|pointer| self.memory.merges.word(self.circuit, pointer))
    }

    /// The operand's value, chosen now.
    fn word(&mut self, point: Point, state: &State, operand: &Operand) -> Word {
        let bits = self.bits(point, state, operand);
        bits.into_iter().map(|bit| state.facts.apply(self.memory.merges.read(self.circuit, bit))).collect()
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
