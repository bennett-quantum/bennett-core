//! Gate lowering and counts for a logical device with single-qubit gates, two-qubit gates and Toffolis.
#![deny(clippy::wildcard_enum_match_arm)]

mod apply;
mod compiler;
mod count;
mod lower;
mod schedule;

pub use apply::{
    ApplyError, ApplyInput, ApplyMemory, ApplyMode, Argument, BlockApplyInput, BlockField, CompiledApply, Construction,
    MemoryCounts, ReachedCounts, compile_apply, compile_apply_with, compile_block_apply, compile_block_apply_with,
};
pub use compiler::GateCompiler;
pub use count::{CountingAlongside, CountingDevice, Counts, seeded_bits};
pub use lower::LowerControls;
