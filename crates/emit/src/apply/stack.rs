//! Stack state carried by each copied frame.

use bennett_exec::STACK_ALIGNMENT;
use bennett_ir::{BinOp, Predicate, Slot};

use super::arithmetic;
use super::bits::{Bit, Circuit, Word, ZERO, constant};

#[derive(Clone, Copy)]
pub(super) struct StackSlots {
    pub(super) current: Slot,
    pub(super) top: Slot,
}

impl StackSlots {
    /// The next two of `count` slots.
    pub(super) fn at(count: &mut usize) -> Self {
        let current = Slot(*count as u32);
        *count += 2;
        Self { current, top: Slot(current.0 + 1) }
    }

    pub(super) fn append(slots: &mut Vec<Word>, address: u64) -> Self {
        let current = Slot(slots.len() as u32);
        let top = Slot(current.0 + 1);
        slots.extend([word(address), word(address)]);
        Self { current, top }
    }
}

/// Whether `pointer` is no saved stack pointer of a frame that has moved from `top` to `current`.
pub(super) fn bad_restore(circuit: &mut Circuit, current: &[Bit], top: &[Bit], pointer: &[Bit]) -> Bit {
    let below = arithmetic::compare(circuit, Predicate::Ult, pointer, current);
    let above = arithmetic::compare(circuit, Predicate::Ugt, pointer, top);
    circuit.and(below.not(), above.not()).not()
}

pub(super) fn reserve(circuit: &mut Circuit, current: &[Bit], size: &[Bit], floor: u64, align: bool) -> (Word, Bit) {
    let underflow = arithmetic::compare(circuit, Predicate::Ult, current, size);
    let mut lowered = arithmetic::binary(circuit, BinOp::Sub, current, size).expect("stack subtraction");
    if align {
        lowered[..STACK_ALIGNMENT.trailing_zeros() as usize].fill(ZERO);
    }
    let below = arithmetic::compare(circuit, Predicate::Ult, &lowered, &word(floor));
    (lowered, circuit.and(underflow.not(), below.not()).not())
}

pub(super) fn word(value: u64) -> Word {
    constant(u128::from(value), u64::BITS as usize)
}
