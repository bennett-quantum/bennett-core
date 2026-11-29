//! One clock for instruction dispatch after the definite prefix.

use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

use bennett_ir::{Fault, Operand, Predicate, Slot, Target};

use super::arithmetic;
use super::bits::{Bit, Circuit, Word, ZERO, constant};
use super::calls::{CallEntry, Program};
use super::memory::Memory;
use super::symbolic::{Point, Step};
use super::{ApplyError, Copies};

type Dispatch = BTreeMap<Point, Bit>;
type Writes = BTreeMap<Slot, Vec<(Bit, Word)>>;

/// What the step machine needs of a program: the step of one instruction under an enable, the entry of a
/// call, block arguments, and the update of a register at the end of a tick.
pub(super) trait Steps<'a> {
    fn step_in(
        &mut self,
        circuit: &mut Circuit,
        point: Point,
        memory: &mut Memory<'_>,
        enabled: Bit,
    ) -> Result<Step<'a>, ApplyError>;

    fn enter(
        &mut self,
        circuit: &mut Circuit,
        point: Point,
        target: Result<usize, Fault>,
        args: &[Operand],
    ) -> Result<CallEntry, Fault>;

    fn incoming(&self, point: Point, target: &Target) -> Vec<(Slot, Word)>;

    /// Gives `dst` each `(enabled, word)` in turn where `enabled` is 1.
    fn update(&mut self, circuit: &mut Circuit, dst: Slot, alternatives: Vec<(Bit, Word)>);

    fn returned(&self, word: Word, memory: &Memory<'_>) -> Word;

    /// Whether the memory's replay decides each dispatch edge before its gates are written: on the route that
    /// makes copies where execution reaches them.
    fn prunes(&self) -> bool;

    /// Records the points active at the start of a tick, and how many of them hold a definite input when the
    /// replay can tell.
    fn observe(&mut self, active: usize, holding: Option<usize>);
}

/// A planned program with its slots, all copies made before emission.
pub(super) struct Planned<'p, 'a> {
    pub(super) program: &'p Program<'a>,
    pub(super) slots: &'p mut [Word],
}

impl<'a> Steps<'a> for Planned<'_, 'a> {
    fn step_in(
        &mut self,
        circuit: &mut Circuit,
        point: Point,
        memory: &mut Memory<'_>,
        enabled: Bit,
    ) -> Result<Step<'a>, ApplyError> {
        self.program.step_in(circuit, self.slots, point, memory, enabled)
    }

    fn enter(
        &mut self,
        circuit: &mut Circuit,
        point: Point,
        target: Result<usize, Fault>,
        args: &[Operand],
    ) -> Result<CallEntry, Fault> {
        self.program.enter(circuit, self.slots, point, target, args)
    }

    fn incoming(&self, point: Point, target: &Target) -> Vec<(Slot, Word)> {
        self.program.incoming(self.slots, point, target)
    }

    fn update(&mut self, circuit: &mut Circuit, dst: Slot, alternatives: Vec<(Bit, Word)>) {
        let word = &mut self.slots[dst.index()];
        for (enabled, update) in alternatives {
            for (old, value) in word.iter_mut().zip(update) {
                *old = circuit.select(enabled, value, *old);
            }
        }
    }

    fn returned(&self, word: Word, memory: &Memory<'_>) -> Word {
        self.program.returned(word, memory)
    }

    fn prunes(&self) -> bool {
        false
    }

    fn observe(&mut self, _active: usize, _holding: Option<usize>) {}
}

pub(super) fn run<'a>(
    circuit: &mut Circuit,
    program: &mut impl Steps<'a>,
    memory: &mut Memory<'_>,
    start: (Point, Bit),
    remaining: u64,
) -> Result<(Copies, u64), ApplyError> {
    let prunes = program.prunes();
    let mut copies = Copies::default();
    let mut dispatch = Dispatch::new();
    activate(circuit, &mut dispatch, start.0, start.1);
    let mut ticks = 0;
    for _ in 0..remaining {
        if dispatch.is_empty() {
            break;
        }
        if prunes {
            let holding =
                dispatch.values().map(|&enabled| memory.holds_input(circuit, enabled)).collect::<Option<Vec<_>>>();
            program.observe(dispatch.len(), holding.map(|holding| holding.into_iter().filter(|&held| held).count()));
        }

        let mut next = Dispatch::new();
        let mut writes = Writes::new();
        for (point, enabled) in dispatch {
            let mut gate = Gate { circuit: &mut *circuit, memory: &mut *memory, prunes };
            match program.step_in(gate.circuit, point, gate.memory, enabled)? {
                Step::Write(successor, dst, word) => {
                    writes.entry(dst).or_default().push((enabled, word));
                    activate(circuit, &mut next, successor, enabled);
                }
                Step::Jump(target) => {
                    jump(circuit, &*program, &mut next, &mut writes, (point, target), enabled);
                }
                Step::Branch(condition, yes, no) => {
                    let take_yes = gate.and(enabled, condition);
                    let take_no = gate.and(enabled, condition.not());
                    jump(circuit, &*program, &mut next, &mut writes, (point, yes), take_yes);
                    jump(circuit, &*program, &mut next, &mut writes, (point, no), take_no);
                }
                Step::Switch(selector, mut edges) => {
                    if let Some(values) = gate.values(&selector, enabled) {
                        // Only the edges some enabled input takes get a comparison.
                        let default_taken =
                            values.iter().any(|value| edges.cases.iter().all(|case| case.value != *value));
                        edges.cases.retain(|case| values.contains(&case.value));
                        edges.default = edges.default.filter(|_| default_taken);
                        let only = match (edges.cases.as_slice(), edges.default) {
                            ([case], None) => Some(&case.target),
                            ([], Some(default)) => Some(default),
                            _ => None,
                        };
                        if let Some(target) = only {
                            jump(circuit, &*program, &mut next, &mut writes, (point, target), enabled);
                            continue;
                        }
                    }
                    let mut unmatched = enabled;
                    for case in edges.cases {
                        let pattern = constant(case.value, selector.len());
                        let equal = arithmetic::compare(circuit, Predicate::Eq, &selector, &pattern);
                        let take = circuit.and(enabled, equal);
                        if edges.default.is_some() {
                            // Case values are distinct, so removing a matching dispatch is an XOR.
                            unmatched = circuit.xor(unmatched, take);
                        }
                        jump(circuit, &*program, &mut next, &mut writes, (point, &case.target), take);
                    }
                    if let Some(default) = edges.default {
                        jump(circuit, &*program, &mut next, &mut writes, (point, default), unmatched);
                    }
                }
                Step::Indirect(call) => {
                    let mut unmatched = enabled;
                    for (address, index) in call.targets {
                        let pattern = constant(u128::from(address), call.address.len());
                        let equal = arithmetic::compare(circuit, Predicate::Eq, &call.address, &pattern);
                        let take = circuit.and(enabled, equal);
                        if call.invalid_possible {
                            unmatched = circuit.xor(unmatched, take);
                        }
                        if take.is_zero() {
                            continue;
                        }
                        match program.enter(circuit, point, index, call.args) {
                            Ok(entry) => {
                                let mut gate = Gate { circuit: &mut *circuit, memory: &mut *memory, prunes };
                                if !entry.failed.is_zero() {
                                    copies.faulted.push((gate.and(take, entry.failed), Fault::StackOverflow));
                                }
                                let succeeded = gate.and(take, entry.failed.not());
                                transfer(circuit, &mut next, &mut writes, entry.next, entry.writes, succeeded);
                            }
                            Err(fault) => copies.faulted.push((take, fault)),
                        }
                    }
                    if call.invalid_possible {
                        copies.faulted.push((unmatched, Fault::BadIndirect));
                    }
                }
                // The memory before this tick's writes is the memory at the return.
                Step::Return(word) => copies.returned.push((enabled, program.returned(word, memory))),
                Step::CheckedTransfer(successor, incoming, succeeded, faults) => {
                    let failures: Vec<_> =
                        faults.into_iter().map(|(failed, fault)| (gate.and(enabled, failed), fault)).collect();
                    copies.faulted.extend(failures);
                    let succeeded = gate.and(enabled, succeeded);
                    transfer(circuit, &mut next, &mut writes, successor, incoming, succeeded);
                }
                Step::Inactive => {}
                Step::Fault(fault) => copies.faulted.push((enabled, fault)),
                Step::Transfer(successor, incoming) => {
                    transfer(circuit, &mut next, &mut writes, successor, incoming, enabled);
                }
            }
        }

        // All operands, including every incoming block argument, were read from the same
        // pre-tick frame. Updates leave every other input's slots unchanged.
        for (dst, alternatives) in writes {
            program.update(circuit, dst, alternatives);
        }
        memory.commit(circuit);
        dispatch = next;
        ticks += 1;
    }
    copies.faulted.extend(dispatch.into_values().map(|enabled| (enabled, Fault::Budget)));
    Ok((copies, ticks))
}

/// Gates of one dispatch, decided by the memory's replay where the program prunes.
struct Gate<'c, 'm, 'b> {
    circuit: &'c mut Circuit,
    memory: &'m mut Memory<'b>,
    prunes: bool,
}

impl Gate<'_, '_, '_> {
    /// The AND of `enabled` and `condition`. Where the program prunes and the replay finds `condition` the same
    /// on every input `enabled` selects, the result is `enabled` or 0 and no gate is written.
    fn and(&mut self, enabled: Bit, condition: Bit) -> Bit {
        if self.prunes
            && let Some((one, zero)) = self.memory.split(self.circuit, enabled, condition)
        {
            match (one, zero) {
                (false, _) => return ZERO,
                (true, false) => return enabled,
                (true, true) => {}
            }
        }
        self.circuit.and(enabled, condition)
    }

    /// The values `word` has on the inputs `enabled` selects, where the program prunes and the replay can tell.
    fn values(&mut self, word: &[Bit], enabled: Bit) -> Option<BTreeSet<u128>> {
        if self.prunes { self.memory.values_under(self.circuit, word, enabled) } else { None }
    }
}

fn activate(circuit: &mut Circuit, dispatch: &mut Dispatch, point: Point, enabled: Bit) {
    if enabled.is_zero() {
        return;
    }
    match dispatch.entry(point) {
        Entry::Vacant(entry) => {
            entry.insert(enabled);
        }
        Entry::Occupied(mut entry) => {
            // An input can come from only one point and take only one edge in a tick.
            let joined = circuit.xor(*entry.get(), enabled);
            if joined.is_zero() {
                entry.remove();
            } else {
                entry.insert(joined);
            }
        }
    }
}

fn jump<'a>(
    circuit: &mut Circuit,
    program: &impl Steps<'a>,
    dispatch: &mut Dispatch,
    writes: &mut Writes,
    (point, target): (Point, &Target),
    enabled: Bit,
) {
    if enabled.is_zero() {
        return;
    }
    for (dst, value) in program.incoming(point, target) {
        writes.entry(dst).or_default().push((enabled, value));
    }
    activate(circuit, dispatch, Point { copy: point.copy, ..Point::entry(target.block) }, enabled);
}

fn transfer(
    circuit: &mut Circuit,
    dispatch: &mut Dispatch,
    writes: &mut Writes,
    successor: Point,
    incoming: Vec<(Slot, Word)>,
    enabled: Bit,
) {
    if enabled.is_zero() {
        return;
    }
    for (dst, word) in incoming {
        writes.entry(dst).or_default().push((enabled, word));
    }
    activate(circuit, dispatch, successor, enabled);
}
