//! What a compilation has written, against what it may write.

use std::cell::Cell;

use bennett_exec::GateOp;
use bennett_ir::ValidModule;

use super::ApplyError;
use super::bits::Bit;
use super::symbolic::Point;

/// Why one way of compiling an apply stopped.
#[derive(Debug)]
pub(super) enum Stop {
    /// It needs a construction the emitter does not have.
    Refused(ApplyError),
    /// It wrote more than its allowance.
    Spent,
    /// It needs the call at this point, which the plan of the entered calls left out.
    LeftOut(Point),
}

impl From<ApplyError> for Stop {
    fn from(error: ApplyError) -> Self {
        Self::Refused(error)
    }
}

/// Bits written, a gate charged at its record (`docs/design/emitter.md`, "Two ways to copy calls").
pub(super) struct Allowance {
    limit: Option<u64>,
    written: Cell<u64>,
}

impl Allowance {
    pub(super) fn new(limit: Option<u64>) -> Self {
        Self { limit, written: Cell::new(0) }
    }

    pub(super) fn charge(&self, bits: u64) {
        self.written.set(self.written.get().saturating_add(bits));
    }

    pub(super) fn charge_words(&self, bits: usize) {
        self.charge(record::<Bit>(bits));
    }

    pub(super) fn spent(&self) -> bool {
        self.limit.is_some_and(|limit| self.written.get() > limit)
    }

    pub(super) fn written(&self) -> u64 {
        self.written.get()
    }

    /// Goes back to what was written before a trial, so that the next one has as much left.
    pub(super) fn rewind(&self, written: u64) {
        self.written.set(written);
    }

    pub(super) fn check(&self) -> Result<(), Stop> {
        if self.spent() { Err(Stop::Spent) } else { Ok(()) }
    }
}

/// The size in bits of `count` records of type `T`.
pub(super) fn record<T>(count: usize) -> u64 {
    8 * (size_of::<T>() as u64) * count as u64
}

pub(super) fn gate(gate: &GateOp) -> u64 {
    record::<GateOp>(1) + 8 * size_of_val(gate.controls.as_slice()) as u64
}

/// The bits of `module`'s instructions and terminators, which loading it has already written.
pub(super) fn loaded(module: &ValidModule) -> u64 {
    module
        .functions
        .iter()
        .flat_map(|function| &function.blocks)
        .map(|block| 8 * (size_of_val(block.insts.as_slice()) + size_of_val(&block.term)) as u64)
        .sum()
}

#[cfg(test)]
mod tests {
    use bennett_ir::{FixedGate, Gate, Inst, Terminator};

    use super::*;
    use crate::apply::{ApplyInput, ApplyMode, Argument, compile_apply_with};

    #[test]
    fn an_allowance_is_spent_when_more_than_its_limit_is_written() {
        let allowance = Allowance::new(Some(3_000));
        allowance.charge(3_000 - record::<Bit>(2));
        allowance.charge_words(2);
        assert_eq!((allowance.written(), allowance.spent()), (3_000, false));
        allowance.charge(1);
        assert_eq!((allowance.written(), allowance.spent()), (3_001, true));
        let unlimited = Allowance::new(None);
        unlimited.charge(u64::MAX);
        unlimited.charge(1);
        assert_eq!((unlimited.written(), unlimited.spent()), (u64::MAX, false));
    }

    #[test]
    fn records_are_counted_in_bits() {
        assert_eq!(record::<u32>(3), 96);
        let x = GateOp { kind: Gate::Fixed(FixedGate::X), controls: Vec::new(), target: 2 };
        let toffoli = GateOp { controls: vec![0, 1], ..x.clone() };
        assert_eq!(gate(&x), 8 * size_of::<GateOp>() as u64);
        assert_eq!(gate(&toffoli) - gate(&x), 2 * u64::from(u64::BITS));
        let module =
            |body: &str| bennett_ir::load(&format!("func @f() {{\nentry:\n{body}    ret\n}}\n")).expect("valid");
        let [empty, one, two] = ["", "    %a = add i8 1, 2\n", "    %a = add i8 1, 2\n    %b = add i8 1, 2\n"]
            .map(|body| loaded(&module(body)));
        assert_eq!(empty, 8 * size_of::<Terminator>() as u64);
        assert_eq!([one - empty, two - one], [8 * size_of::<Inst>() as u64; 2]);
    }

    #[test]
    fn a_circuit_costs_its_toffolis_and_scratch() {
        let module = bennett_ir::load(
            "func @f(i1 %a, i1 %b, i1 %c) -> i1 {\nentry:\n    %both = and i1 %a, %b\n    \
             %all = and i1 %both, %c\n    ret %all\n}\n",
        )
        .expect("valid program");
        let input = ApplyInput {
            module: &module,
            callee: module.function_named("f").expect("f"),
            args: &[Argument::Register(0..1), Argument::Register(1..2), Argument::Register(2..3)],
            out: 3..4,
            fault: 4..9,
            budget: 3,
            entry_fault: None,
            stack_available: 0,
            memory: None,
            scratch_start: 9,
        };
        // Two ANDs, each into a scratch qubit, and their inverses.
        assert_eq!(compile_apply_with(input, ApplyMode::Automatic).expect("compiles").cost(), [4, 2]);
    }
}
