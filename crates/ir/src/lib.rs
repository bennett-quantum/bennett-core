#![cfg_attr(not(test), deny(clippy::wildcard_enum_match_arm))]

//! The Bennett device program: one data structure, one text reader, one text writer and one validator.
//!
//! A [`Module`] comes from [`read`] or is built directly, is checked by [`validate`] into a
//! [`ValidModule`], and is printed by [`write`]. Every name is resolved to a dense index when the
//! module is read; nothing downstream looks anything up by name. [`load`] reads and validates in one go.

mod codes;
mod fault;
mod module;
mod ops;
mod primitive;
mod reader;
mod types;
mod validate;
mod writer;

pub use codes::{GATE_CODES, ROTATION_CODES, gate_code, rotation_code};
pub use fault::Fault;
pub use module::{
    Block, BlockApply, CONTROL_ENTRY_BYTES, Controls, DataItem, DataSegment, ENTRY_RETURN_ADDRESS, FIELD_ENTRY_BYTES,
    FIELD_IN, FIELD_OUT, Function, GateKind, Inst, JUMP_RECORD_BYTES, MEMORY_QUBIT_BITS, MeasureSource, Module, Param,
    Place, Qubit, Signature, SwitchCase, Target, Terminator, code_address,
};
pub use ops::{BinOp, CastOp, FixedGate, Gate, Predicate, Rotation};
pub use primitive::{BoundPrimitive, PrimitiveEntry};
pub use reader::{NameKind, ReadError, ReadErrorKind, read};
pub use types::{BlockId, Const, FuncId, Operand, Qubits, Slot, Type, Width};
pub use validate::{Expected, Location, Problem, ValidModule, ValidationError, ValidationErrors, validate};
pub use writer::write;

use thiserror::Error;

/// Why text could not be loaded as a valid module.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum LoadError {
    /// The text is not a module.
    #[error("{0}")]
    Read(#[from] ReadError),
    /// The module breaks the validator's rules.
    #[error("{0}")]
    Invalid(#[from] ValidationErrors),
}

/// Reads and validates a module.
pub fn load(text: &str) -> Result<ValidModule, LoadError> {
    Ok(validate(read(text)?)?)
}
