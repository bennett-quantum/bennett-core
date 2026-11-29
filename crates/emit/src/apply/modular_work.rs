//! Work shared by the speculative modular constructions in one apply.
//!
//! One unit of emitter work is one cell visited or one gate emitted (`docs/DESIGN.md`, "Emitter work"). A
//! proof that replays definite values emits no gate, so it is charged the cells it visits: each instruction
//! and terminator, each slot, each bit of a word read, built or compared, each byte with its eight bits,
//! and each gate a construction visits and folds to a constant.

use bennett_ir::{BinOp, Inst, Operand, Terminator, Width};

use super::bits::Word;
use super::calls::Program;
use super::symbolic::Point;

/// Counts work independently of the run-time clock. A proof can spend this
/// allowance only once, including unsuccessful candidates.
pub(super) struct Work {
    remaining: usize,
}

impl Default for Work {
    fn default() -> Self {
        Self { remaining: 1 << 26 }
    }
}

impl Work {
    #[cfg(test)]
    pub(super) fn with_limit(remaining: usize) -> Self {
        Self { remaining }
    }

    pub(super) fn charge(&mut self, units: usize) -> Option<()> {
        self.remaining = match self.remaining.checked_sub(units) {
            Some(remaining) => remaining,
            None => {
                self.remaining = 0;
                return None;
            }
        };
        Some(())
    }

    /// Whether `count` repetitions of `units` each fit what is left, without spending anything: a proof that
    /// must make them all refuses before the first when they cannot fit.
    pub(super) fn affords(&self, count: usize, units: usize) -> bool {
        count.checked_mul(units).is_some_and(|total| total <= self.remaining)
    }
}

/// Division steps of extended Euclid on a value below `modulus`: the remainder at least halves every two
/// steps, so the loop ends within twice the modulus's bit count.
pub(super) fn euclid_steps(modulus: u64) -> usize {
    2 * (u64::BITS - modulus.leading_zeros()) as usize
}

/// The bits copied into the target block's parameters.
pub(super) fn argument_bits(program: &Program<'_>, slots: &[Word], point: Point, args: &[Operand]) -> Option<usize> {
    args.iter().try_fold(0usize, |bits, arg| bits.checked_add(program.read(slots, point, arg).len()))
}

/// The cells one instruction visits on definite values: the instruction, the bits of its operands and of
/// its result, and the gates its construction visits and folds. Only the additions fold more gates than
/// they write bits: a ripple addition of `w` bits (`arithmetic.rs`) visits two XORs per bit and two ANDs
/// and an XOR per carry, `5w - 3`, and a product by a definite factor is one such addition per set bit of
/// the factor, at most `w`; `fold_products` is false where a product is only marked, never folded. A
/// comparison visits an XOR and an AND or a selection per bit pair. A call copies the callee's slots, each
/// with at most `Width::MAX_BITS` bits; a load or store reads the address and visits each byte with its
/// eight bits.
pub(super) fn instruction_cells(
    program: &Program<'_>,
    slots: &[Word],
    point: Point,
    inst: &Inst,
    fold_products: bool,
) -> Option<usize> {
    let read = |operand: &Operand| program.read(slots, point, operand).len();
    let bits = |width: Width| width.bits() as usize;
    let addition = |width: usize| (5 * width).saturating_sub(3);
    let bytes = |width: &Width| (1 + u8::BITS as usize).checked_mul(width.bytes() as usize);
    let visits = match inst {
        Inst::Call { .. } | Inst::CallIndirect { .. } => {
            program.resolved_child_slots(point).checked_mul(1 + Width::MAX_BITS as usize)?
        }
        Inst::Load { width, address, .. } => read(address).checked_add(bytes(width)?)?,
        Inst::Store { width, address, value } => read(address).checked_add(read(value))?.checked_add(bytes(width)?)?,
        Inst::Binary { op, lhs, rhs, width, .. } => {
            let w = bits(*width);
            let folded = match op {
                BinOp::Mul if fold_products => w.checked_mul(addition(w))?,
                BinOp::Mul => 0,
                BinOp::Add | BinOp::Sub => addition(w),
                BinOp::Udiv
                | BinOp::Sdiv
                | BinOp::Urem
                | BinOp::Srem
                | BinOp::And
                | BinOp::Or
                | BinOp::Xor
                | BinOp::Shl
                | BinOp::Lshr
                | BinOp::Ashr => 0,
            };
            read(lhs).checked_add(read(rhs))?.checked_add(w)?.checked_add(folded)?
        }
        Inst::Compare { lhs, rhs, .. } => read(lhs).checked_add(read(rhs))?.checked_mul(2)?.checked_add(1)?,
        Inst::Cast { value, to, .. } => read(value).checked_add(bits(*to))?,
        Inst::Select { cond, if_true, if_false, .. } => {
            read(cond).checked_add(read(if_true))?.checked_add(read(if_false))?.checked_add(read(if_true))?
        }
        // The `i64` address written.
        Inst::FuncAddr { .. } => u64::BITS as usize,
        Inst::Alloca { .. }
        | Inst::StackSave { .. }
        | Inst::StackRestore { .. }
        | Inst::Setjmp { .. }
        | Inst::ReturnAddress { .. }
        | Inst::Effect { .. }
        | Inst::Qalloc { .. }
        | Inst::QallocBy { .. }
        | Inst::Qwidth { .. }
        | Inst::Qfree { .. }
        | Inst::Gate { .. }
        | Inst::GateAt { .. }
        | Inst::RotateBy { .. }
        | Inst::GateBy { .. }
        | Inst::MeasureSlice { .. }
        | Inst::ApplyBlock { .. }
        | Inst::Measure { .. }
        | Inst::Apply { .. } => 0,
    };
    visits.checked_add(1)
}

/// The cells one terminator visits: the terminator and the bits it reads, a switch's value with one
/// comparison per case, or the returned word copied into the caller. A jump's arguments are charged where
/// they are copied ([`argument_bits`]).
pub(super) fn terminator_cells(
    program: &Program<'_>,
    slots: &[Word],
    point: Point,
    term: &Terminator,
) -> Option<usize> {
    let read = |operand: &Operand| program.read(slots, point, operand).len();
    let visits = match term {
        Terminator::Branch { cond, .. } => read(cond),
        Terminator::Switch { value, cases, .. } => read(value).checked_add(cases.len())?,
        Terminator::Return(value) => value.as_ref().map_or(0, read),
        Terminator::Jump(_) | Terminator::Exit(_) | Terminator::Longjmp { .. } | Terminator::Fault(_) => 0,
    };
    visits.checked_add(1)
}
