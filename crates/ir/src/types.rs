//! Widths, value types, dense indices and operands.

use std::fmt;

/// The bit width of an integer value: 1 to 128 bits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Width(pub(crate) u8);

impl Width {
    /// One bit: the width of branch conditions and comparison results.
    pub const BIT: Width = Width(1);
    /// Eight bits: the width of a console byte.
    pub const BYTE: Width = Width(8);
    /// Thirty-two bits: the width of a `setjmp` result and a `longjmp` value (C's `int`).
    pub const JUMP_VALUE: Width = Width(32);
    /// Sixty-four bits: the width of addresses, allocation sizes and budgets.
    pub const WORD: Width = Width(64);

    /// The widest integer.
    pub const MAX_BITS: u32 = 128;

    /// The width of `bits` bits, or `None` outside 1 to 128.
    pub const fn new(bits: u32) -> Option<Width> {
        if bits >= 1 && bits <= Self::MAX_BITS { Some(Width(bits as u8)) } else { None }
    }

    /// The number of bits.
    pub const fn bits(self) -> u32 {
        self.0 as u32
    }

    /// All ones in the low `bits()` bits; every value of this width is at most this.
    pub const fn mask(self) -> u128 {
        u128::MAX >> (128 - self.0 as u32)
    }

    /// The number of bytes a value of this width occupies in memory.
    pub const fn bytes(self) -> u64 {
        (self.0 as u64).div_ceil(8)
    }
}

/// The number of qubits in a quantum register: 1 to [`Qubits::MAX`]. A register may be wider than any
/// integer; only the instructions that read a register as an integer (`measure` of the whole register and
/// the operands of `apply`) need its width to be at most [`Width::MAX_BITS`] (`docs/design/device.md`, "The device
/// program").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Qubits(pub(crate) u32);

impl Qubits {
    /// The most qubits in one register: a qubit's index in its register is a `u32`.
    pub const MAX: u32 = u32::MAX;

    /// A register of `qubits` qubits, or `None` for 0.
    pub const fn new(qubits: u32) -> Option<Qubits> {
        if qubits >= 1 { Some(Qubits(qubits)) } else { None }
    }

    /// The number of qubits.
    pub const fn count(self) -> u32 {
        self.0
    }

    /// The integer width of the same number of bits, if there is one (at most 128).
    pub const fn as_width(self) -> Option<Width> {
        Width::new(self.0)
    }
}

impl From<Width> for Qubits {
    /// A register as wide as an integer of `width`.
    fn from(width: Width) -> Qubits {
        Qubits(width.bits())
    }
}

/// What a value is: an integer, or a handle naming a quantum register.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Type {
    /// An integer of the given width. Pointers are `i64` addresses.
    Int(Width),
    /// A handle to a quantum register of the given number of qubits.
    Qreg(Qubits),
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Type::Int(width) => write!(f, "i{}", width.bits()),
            Type::Qreg(qubits) => write!(f, "q{}", qubits.count()),
        }
    }
}

macro_rules! dense_index {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub u32);

        impl $name {
            /// The index, for indexing the vector it refers into.
            pub fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

dense_index!(
    /// A value slot of a function's frame. Every parameter, block parameter and instruction result has
    /// its own slot, numbered densely per function.
    Slot
);
dense_index!(
    /// A block of a function. Block 0 is the entry block.
    BlockId
);
dense_index!(
    /// A function of a module.
    FuncId
);

/// An integer constant, always stored in canonical form: zero-extended from its width.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Const {
    width: Width,
    value: u128,
}

impl Const {
    /// The constant `value` of `width`, if `value` fits in `width` bits.
    pub fn new(width: Width, value: u128) -> Option<Const> {
        (value <= width.mask()).then_some(Const { width, value })
    }

    /// The constant a source literal denotes at `width`: either an unsigned value below `2^bits` or a
    /// negative value of at least `-2^(bits-1)` (`negative` with `magnitude` at most `2^(bits-1)`),
    /// stored as its two's complement.
    pub fn from_literal(width: Width, negative: bool, magnitude: u128) -> Option<Const> {
        if !negative {
            return Const::new(width, magnitude);
        }
        let signed_min_magnitude = 1u128 << (width.bits() - 1);
        (magnitude <= signed_min_magnitude).then(|| Const { width, value: magnitude.wrapping_neg() & width.mask() })
    }

    /// The width of the constant.
    pub fn width(self) -> Width {
        self.width
    }

    /// The value, zero-extended to 128 bits.
    pub fn value(self) -> u128 {
        self.value
    }
}

/// An instruction input: a slot of the current frame or a constant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Operand {
    /// The value in a slot.
    Slot(Slot),
    /// A constant.
    Const(Const),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_outside_one_to_one_hundred_twenty_eight_are_rejected() {
        assert_eq!(Width::new(0), None);
        assert_eq!(Width::new(129), None);
        assert_eq!(Width::new(64).map(Width::mask), Some(u128::from(u64::MAX)));
        assert_eq!(Width::new(128).map(Width::mask), Some(u128::MAX));
        assert_eq!(Width::new(65).map(Width::bytes), Some(9));
        assert_eq!(Width::new(1).map(Width::bytes), Some(1));
        assert_eq!(Width::new(9).map(Width::bytes), Some(2));
    }

    #[test]
    fn literals_accept_signed_and_unsigned_ranges() {
        let byte = Width::BYTE;
        assert_eq!(Const::from_literal(byte, false, 255).map(Const::value), Some(255));
        assert_eq!(Const::from_literal(byte, true, 1).map(Const::value), Some(255));
        assert_eq!(Const::from_literal(byte, true, 128).map(Const::value), Some(128));
        assert_eq!(Const::from_literal(byte, false, 256), None);
        assert_eq!(Const::from_literal(byte, true, 129), None);
        assert_eq!(Const::from_literal(Width::WORD, true, 1).map(Const::value), Some(u128::from(u64::MAX)));
        assert_eq!(Const::from_literal(Width::BIT, true, 1).map(Const::value), Some(1));
        let wide = Width::new(128).unwrap_or(Width::WORD);
        assert_eq!(Const::from_literal(wide, false, u128::MAX).map(Const::value), Some(u128::MAX));
        assert_eq!(Const::from_literal(wide, true, 1 << 127).map(Const::value), Some(1 << 127));
        assert_eq!(Const::from_literal(wide, true, (1 << 127) + 1), None);
    }
}
