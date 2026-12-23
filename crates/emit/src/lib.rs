//! Gate lowering and counts for a logical device with single-qubit gates, two-qubit gates and Toffolis.
#![deny(clippy::wildcard_enum_match_arm)]

mod apply;
mod clearing;
mod compiler;
mod count;
mod lower;
mod reuse;
mod schedule;
mod values;

pub use apply::{
    ApplyError, ApplyInput, ApplyMemory, ApplyMode, ApplyOptions, Argument, BlockApplyInput, BlockField, CompiledApply,
    Construction, MemoryCounts, compile_apply, compile_apply_with, compile_block_apply, compile_block_apply_with,
};
#[cfg(feature = "profile")]
pub use apply::{Profile, Source, Visit, take_profiles};
pub use clearing::clear_by_measurement;
pub use compiler::GateCompiler;
pub use count::{CountingAlongside, CountingDevice, Counts, seeded_bits};
pub use lower::LowerControls;
