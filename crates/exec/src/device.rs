//! Commands issued by the classical controller to a quantum device.

use std::hash::{Hash, Hasher};
use std::ops::Range;
use std::sync::{Arc, Weak};

use bennett_ir::Gate;

use crate::RunError;

/// A caller-assigned qubit identity, live from allocation to release.
pub type Wire = u64;

/// A named single-target gate enabled when every control wire is one.
/// Owned gates can be kept in a gate list, and devices receive borrowed controls.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GateOp<C = Vec<Wire>> {
    /// The gate, including the angle of a rotation.
    pub kind: Gate,
    /// The qubit changed by the gate.
    pub target: Wire,
    /// Distinct control qubits, different from the target.
    pub controls: C,
}

impl GateOp {
    /// Borrow the controls while sending an owned gate to a device.
    pub fn borrowed(&self) -> GateOp<&[Wire]> {
        GateOp { kind: self.kind, target: self.target, controls: &self.controls }
    }
}

/// A command in a gate block. Allocations are local scratch, released in zero before the block ends.
#[derive(Clone, Debug, PartialEq)]
pub enum BlockOp {
    /// Allocate scratch wires in zero.
    Allocate(Range<Wire>),
    /// Apply a gate to live wires.
    Gate(GateOp),
    /// Clear a scratch wire by measuring it ([`ClearByMeasurement::clear`]).
    Clear(Wire),
    /// Undo the sign the last clearing of `cleared` left ([`ClearByMeasurement::correct_phase`]).
    CorrectPhase {
        /// The scratch wire whose clearing is corrected. No gate has acted on it since.
        cleared: Wire,
        /// The sign is undone where every one of these is 1: at most two distinct wires.
        controls: Vec<Wire>,
    },
    /// Release zeroed scratch wires.
    ReleaseZero(Range<Wire>),
}

impl BlockOp {
    /// Whether the command is part of a clearing by measurement, which a device can refuse.
    pub fn is_clearing(&self) -> bool {
        match self {
            Self::Clear(_) | Self::CorrectPhase { .. } => true,
            Self::Allocate(_) | Self::Gate(_) | Self::ReleaseZero(_) => false,
        }
    }

    /// Expand a command on the device.
    pub fn send(&self, device: &mut (impl Device + ?Sized)) -> Result<(), RunError> {
        match self {
            Self::Allocate(wires) => device.allocate(wires.clone()),
            Self::Gate(gate) => device.gate(gate.borrowed()),
            Self::Clear(wire) => device.clearing().ok_or(RunError::ClearingNotAllowed)?.clear(*wire),
            Self::CorrectPhase { cleared, controls } => {
                device.clearing().ok_or(RunError::ClearingNotAllowed)?.correct_phase(*cleared, controls)
            }
            Self::ReleaseZero(wires) => device.release_zero(wires.clone()),
        }
    }
}

/// A named, reusable sequence. The only measurements in it clear its own scratch, and only if the compiler was asked
/// for them. Scratch lifetimes must fit within one call.
/// Clones refer to the same immutable definition, so devices can cache it by identity.
#[derive(Clone, Debug)]
pub struct GateBlock(Arc<BlockDefinition>);

#[derive(Debug)]
struct BlockDefinition {
    name: String,
    ops: Vec<BlockOp>,
}

/// A cache key for a gate block. It does not keep the block's commands alive.
#[derive(Debug)]
pub struct GateBlockKey(Weak<BlockDefinition>);

impl GateBlockKey {
    /// Whether an owner still holds the block definition.
    pub fn is_live(&self) -> bool {
        self.0.strong_count() != 0
    }
}

impl PartialEq for GateBlockKey {
    fn eq(&self, other: &Self) -> bool {
        self.0.ptr_eq(&other.0)
    }
}

impl Eq for GateBlockKey {}

impl Hash for GateBlockKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.as_ptr().hash(state);
    }
}

impl GateBlock {
    /// Define a block of gates over wires allocated by the caller.
    pub fn new(name: impl Into<String>, gates: impl IntoIterator<Item = GateOp>) -> Self {
        Self::from_ops(name, gates.into_iter().map(BlockOp::Gate))
    }

    /// Define a block that can allocate and release local scratch.
    pub fn from_ops(name: impl Into<String>, ops: impl IntoIterator<Item = BlockOp>) -> Self {
        Self(Arc::new(BlockDefinition { name: name.into(), ops: ops.into_iter().collect() }))
    }

    /// The name for a device or writer that records this block.
    pub fn name(&self) -> &str {
        &self.0.name
    }

    /// Get a cache key that stops being live when the last definition owner goes away.
    pub fn key(&self) -> GateBlockKey {
        GateBlockKey(Arc::downgrade(&self.0))
    }

    /// Commands in execution order.
    pub fn ops(&self) -> &[BlockOp] {
        &self.0.ops
    }

    /// The commands, moved out if this is the definition's only owner.
    pub fn into_ops(self) -> Vec<BlockOp> {
        Arc::try_unwrap(self.0).map_or_else(|shared| shared.ops.clone(), |definition| definition.ops)
    }
}

impl PartialEq for GateBlock {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for GateBlock {}

impl Hash for GateBlock {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Arc::as_ptr(&self.0).hash(state);
    }
}

/// Clearing the compiler's own scratch by measuring it (`docs/design/emitter.md`, "Clearing by measurement").
///
/// A device that offers this promises that it can measure one qubit in the middle of a circuit, inside a gate block, and
/// apply a later Z or CZ of the same block or not, depending on the outcome.
pub trait ClearByMeasurement {
    /// Apply H to a live scratch wire, measure it, and reset it to zero. The device keeps the outcome for the
    /// corrections and does not report it: it is no measurement of the program.
    fn clear(&mut self, wire: Wire) -> Result<(), RunError>;

    /// If the last clearing of `cleared` gave 1, multiply the state by -1 where every control is 1: a Z for one
    /// control and a CZ for two. With no control the sign is global, and a device without a state can ignore it.
    fn correct_phase(&mut self, cleared: Wire, controls: &[Wire]) -> Result<(), RunError>;
}

/// A destination for quantum commands. Callers supply free wires for allocation and live wires for
/// other commands. Empty allocation and release ranges have no effect. A failed command stops the forward run.
pub trait Device {
    /// Allocate the given consecutive wires in zero.
    fn allocate(&mut self, wires: Range<Wire>) -> Result<(), RunError>;
    /// Apply a named gate.
    fn gate(&mut self, gate: GateOp<&[Wire]>) -> Result<(), RunError>;
    /// Measure one qubit in the computational basis and return its bit.
    fn measure(&mut self, wire: Wire) -> Result<bool, RunError>;
    /// Release the wires by taking their partial trace.
    fn discard(&mut self, wires: Range<Wire>) -> Result<(), RunError>;
    /// Release wires that the caller has returned to zero.
    fn release_zero(&mut self, wires: Range<Wire>) -> Result<(), RunError>;

    /// Whether the device allows the compiler to clear its own scratch by measuring it, and how: `None` if it does
    /// not. Every device must say. The answer stays the same for the life of the device.
    fn clearing(&mut self) -> Option<&mut dyn ClearByMeasurement>;

    /// Execute a previously defined gate block once.
    fn call(&mut self, block: &GateBlock) -> Result<(), RunError> {
        self.repeat(block, 1)
    }

    /// Execute a gate block `times` times. A device may process the repetition as one command.
    fn repeat(&mut self, block: &GateBlock, times: u64) -> Result<(), RunError> {
        for _ in 0..times {
            for op in block.ops() {
                op.send(self)?;
            }
        }
        Ok(())
    }

    /// Measure disjoint nonempty ranges of at most 64 wires each, returning one little-endian word per range.
    /// The sparse simulator overrides this to preserve its seeded joint sampling.
    fn measure_many(&mut self, ranges: &[Range<Wire>]) -> Result<Vec<u64>, RunError> {
        ranges
            .iter()
            .map(|range| {
                range
                    .clone()
                    .enumerate()
                    .try_fold(0, |word, (bit, wire)| Ok(word | (u64::from(self.measure(wire)?) << bit)))
            })
            .collect()
    }
}
