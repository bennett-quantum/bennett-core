//! Where the gates of a circuit come from, kept with the feature `profile`. `unprofiled.rs` stands in without it.

use std::panic::Location;

use bennett_exec::Wire;
use bennett_ir::{Block, BlockId, FuncId};
use bennett_ir::{Inst, Terminator};
use std::cell::RefCell;

use super::bits::Bit;
use super::symbolic::Point;

/// What emitted a gate.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Source {
    /// The program instruction being emitted, or the part of the construction.
    pub work: &'static str,
    /// The line of the compiler that asked for the gate.
    pub line: &'static Location<'static>,
}

/// One step of the step machine: a program point and the inputs that take it.
#[derive(Clone, Debug)]
pub struct Visit {
    /// The tick, or the turn of the schedule.
    pub round: u64,
    /// The function, and which copy of it: there is one for each way to reach it.
    pub function: FuncId,
    /// The copy.
    pub copy: usize,
    /// The point in that function.
    pub block: BlockId,
    /// The instruction, or the number of instructions for the terminator.
    pub index: usize,
    /// The forward gates before the visit.
    pub gates: usize,
    /// Whether an input is there: a wire and whether it is inverted, or a constant.
    pub enabled: Result<(Wire, bool), bool>,
}

/// The sources of one circuit.
#[derive(Clone, Debug, Default)]
pub struct Profile {
    /// The source of each forward gate and of each gate of the copy after them, in order.
    pub gates: Vec<Source>,
    /// How many of them are emitted a second time, as the inverse.
    pub forward: usize,
    /// The visits of the step machine.
    pub visits: Vec<Visit>,
}

/// The kind of the instruction at `index` of `block`, or of its terminator.
fn work(block: &Block, index: usize) -> &'static str {
    match block.insts.get(index) {
        Some(Inst::Binary { op, .. }) => op.mnemonic(),
        Some(Inst::Compare { .. }) => "icmp",
        Some(Inst::Select { .. }) => "select",
        Some(Inst::Cast { op, .. }) => op.mnemonic(),
        Some(Inst::Load { .. }) => "load",
        Some(Inst::Store { .. }) => "store",
        Some(Inst::Alloca { .. }) => "alloca",
        Some(Inst::StackSave { .. } | Inst::StackRestore { .. }) => "stack pointer",
        Some(Inst::Call { .. } | Inst::CallIndirect { .. }) => "call",
        Some(_) => "other instruction",
        None => match block.term {
            Terminator::Return(_) => "return",
            Terminator::Jump(_)
            | Terminator::Branch { .. }
            | Terminator::Switch { .. }
            | Terminator::Exit(_)
            | Terminator::Longjmp { .. }
            | Terminator::Fault(_) => "branch",
        },
    }
}

thread_local! {
    static FINISHED: RefCell<Vec<Profile>> = const { RefCell::new(Vec::new()) };
}

/// The profiles of the circuits finished on this thread since the last call.
pub fn take_profiles() -> Vec<Profile> {
    FINISHED.take()
}

#[derive(Default)]
pub(super) struct Sources {
    work: &'static str,
    round: u64,
    kept: Profile,
}

/// The gates and visits so far.
#[derive(Clone, Copy)]
pub(super) struct Mark(usize, usize);

impl Sources {
    pub(super) fn mark(&self) -> Mark {
        Mark(self.kept.gates.len(), self.kept.visits.len())
    }

    pub(super) fn work(&mut self, work: &'static str) {
        self.work = work;
    }

    pub(super) fn round(&mut self, round: u64) {
        self.round = round;
    }

    pub(super) fn step(&mut self, block: &Block, index: usize) {
        self.work = work(block, index);
    }

    pub(super) fn visit(&mut self, function: FuncId, point: Point, enabled: Bit) {
        let Point { copy, block, index } = point;
        let (round, gates) = (self.round, self.kept.gates.len());
        let enabled = enabled.wire().ok_or(enabled.is_one());
        self.kept.visits.push(Visit { round, function, copy, block, index, gates, enabled });
    }

    pub(super) fn push(&mut self, line: &'static Location<'static>) {
        self.kept.gates.push(Source { work: self.work, line });
    }

    pub(super) fn repeat(&mut self, index: usize) {
        self.kept.gates.push(self.kept.gates[index]);
    }

    pub(super) fn truncate(&mut self, Mark(gates, visits): Mark) {
        self.kept.gates.truncate(gates);
        self.kept.visits.truncate(visits);
    }

    /// The gates and visits after `mark`.
    pub(super) fn split_off(&mut self, Mark(gates, visits): Mark) -> Self {
        let mut taken = self.kept.visits.split_off(visits);
        taken.iter_mut().for_each(|visit| visit.gates -= gates);
        let kept = Profile { gates: self.kept.gates.split_off(gates), visits: taken, forward: 0 };
        Self { kept, ..Self::default() }
    }

    /// Goes on with what `suffix` has.
    pub(super) fn append(&mut self, suffix: &mut Self) {
        let before = self.kept.gates.len();
        suffix.kept.visits.iter_mut().for_each(|visit| visit.gates += before);
        self.kept.gates.append(&mut suffix.kept.gates);
        self.kept.visits.append(&mut suffix.kept.visits);
    }

    pub(super) fn finish(&mut self, forward: usize, place: impl Fn(Wire) -> Wire) {
        let mut kept = std::mem::take(&mut self.kept);
        kept.forward = forward;
        for (wire, _) in kept.visits.iter_mut().flat_map(|visit| &mut visit.enabled) {
            *wire = place(*wire);
        }
        FINISHED.with_borrow_mut(|finished| finished.push(kept));
    }
}
