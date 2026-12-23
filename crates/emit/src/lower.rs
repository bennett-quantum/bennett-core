//! Expand gates beyond the logical device's native controls.

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use bennett_exec::{BlockOp, ClearByMeasurement, Device, GateBlock, GateBlockKey, GateOp, RunError, Wire};
use bennett_ir::{FixedGate, Gate};
use rangemap::RangeSet;

const X: Gate = Gate::Fixed(FixedGate::X);

fn native(gate: GateOp<&[Wire]>) -> bool {
    let count = gate.controls.len();
    count <= 1 || (count == 2 && gate.kind == X)
}

fn scratch_range(live: &RangeSet<Wire>, count: u64) -> Result<Range<Wire>, RunError> {
    // Search downwards so the usual low-numbered program wires need no remapping. A window that ends above
    // the start of the highest live run it meets still meets that run, so the next window ends there.
    let mut end = Wire::MAX;
    loop {
        let start = end.checked_sub(count).ok_or(RunError::Device("no unused wire range for scratch"))?;
        if let Some(occupied) = live.overlapping(start..end).next_back() {
            end = occupied.start;
        } else {
            return Ok(start..end);
        }
    }
}

/// Marks `wires` live; an empty range changes nothing.
fn insert(live: &mut RangeSet<Wire>, wires: &Range<Wire>) {
    if !wires.is_empty() {
        live.insert(wires.clone());
    }
}

/// Marks `wires` no longer live; an empty range changes nothing.
fn remove(live: &mut RangeSet<Wire>, wires: &Range<Wire>) {
    if !wires.is_empty() {
        live.remove(wires.clone());
    }
}

fn lower(
    gate: GateOp<&[Wire]>,
    live: &RangeSet<Wire>,
    clearing: bool,
    ops: &mut Vec<BlockOp>,
) -> Result<Range<Wire>, RunError> {
    let scratch = scratch_range(live, (gate.controls.len() - 1) as u64)?;
    let ladder = gate.controls[1..].iter().enumerate().map(|(index, &control)| {
        let target = scratch.start + index as u64;
        let previous = if index == 0 { gate.controls[0] } else { target - 1 };
        (target, vec![previous, control])
    });
    ops.push(BlockOp::Allocate(scratch.clone()));
    ops.extend(ladder.clone().map(|(target, controls)| BlockOp::Gate(GateOp { kind: X, target, controls })));
    ops.push(BlockOp::Gate(GateOp { kind: gate.kind, target: gate.target, controls: vec![scratch.end - 1] }));
    for (target, controls) in ladder.rev() {
        if clearing {
            ops.extend([BlockOp::Clear(target), BlockOp::CorrectPhase { cleared: target, controls }]);
        } else {
            ops.push(BlockOp::Gate(GateOp { kind: X, target, controls }));
        }
    }
    ops.push(BlockOp::ReleaseZero(scratch.clone()));
    Ok(scratch)
}

/// A lowered block remains valid until a current allocation occupies its generated scratch.
enum LoweredBlock {
    Native,
    WithScratch { definition: GateBlock, scratch: BTreeSet<(Wire, Wire)> },
}

impl LoweredBlock {
    fn available<'a>(&'a self, original: &'a GateBlock, live: &RangeSet<Wire>) -> Option<&'a GateBlock> {
        match self {
            Self::Native => Some(original),
            Self::WithScratch { definition, scratch } => {
                scratch.iter().all(|&(start, end)| live.overlapping(start..end).next().is_none()).then_some(definition)
            }
        }
    }

    fn new(block: &GateBlock, live: &RangeSet<Wire>, clearing: bool) -> Result<Self, RunError> {
        let needs_lowering = block.ops().iter().any(|op| match op {
            BlockOp::Gate(gate) => !native(gate.borrowed()),
            BlockOp::Allocate(_) | BlockOp::Clear(_) | BlockOp::CorrectPhase { .. } | BlockOp::ReleaseZero(_) => false,
        });
        if !needs_lowering {
            return Ok(Self::Native);
        }

        let mut live = live.clone();
        let mut ops = Vec::new();
        let mut scratch = BTreeSet::new();
        for op in block.ops() {
            match op {
                BlockOp::Gate(gate) if !native(gate.borrowed()) => {
                    let wires = lower(gate.borrowed(), &live, clearing, &mut ops)?;
                    scratch.insert((wires.start, wires.end));
                    continue;
                }
                BlockOp::Allocate(wires) => insert(&mut live, wires),
                BlockOp::Gate(_) | BlockOp::Clear(_) | BlockOp::CorrectPhase { .. } => {}
                BlockOp::ReleaseZero(wires) => remove(&mut live, wires),
            }
            ops.push(op.clone());
        }
        Ok(Self::WithScratch { definition: GateBlock::from_ops(block.name(), ops), scratch })
    }
}

/// Lowers controlled gates using temporary qubits, forwarding other commands to the inner device.
pub struct LowerControls<D> {
    inner: D,
    /// Whether the lowering clears its own scratch by measuring it.
    clearing: bool,
    /// The allocated wires, as runs: a register costs one entry however many qubits it has.
    live: RangeSet<Wire>,
    blocks: HashMap<GateBlockKey, LoweredBlock>,
}

impl<D> LowerControls<D> {
    /// Wrap a device before allocating any wires.
    pub fn new(inner: D) -> Self {
        Self { inner, clearing: false, live: RangeSet::new(), blocks: HashMap::new() }
    }

    fn end_wires(&mut self, wires: Range<Wire>) {
        remove(&mut self.live, &wires);
    }

    /// Clear the lowering's scratch by measuring it, which halves its Toffolis, or refuse if the device does not
    /// allow that.
    pub fn clearing_by_measurement(mut self) -> Result<Self, RunError>
    where
        D: Device,
    {
        if self.inner.clearing().is_none() {
            return Err(RunError::ClearingNotAllowed);
        }
        Ok(Self { clearing: true, ..self })
    }

    /// Inspect the inner device, for example to read its gate counts.
    pub fn inner(&self) -> &D {
        &self.inner
    }
}

impl<D: Device> Device for LowerControls<D> {
    fn allocate(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        self.inner.allocate(wires.clone())?;
        insert(&mut self.live, &wires);
        Ok(())
    }

    fn gate(&mut self, gate: GateOp<&[Wire]>) -> Result<(), RunError> {
        if native(gate) {
            return self.inner.gate(gate);
        }
        let mut ops = Vec::new();
        lower(gate, &self.live, self.clearing, &mut ops)?;
        for op in ops {
            op.send(&mut self.inner)?;
        }
        Ok(())
    }

    fn measure(&mut self, wire: Wire) -> Result<bool, RunError> {
        self.inner.measure(wire)
    }

    fn measure_many(&mut self, ranges: &[Range<Wire>]) -> Result<Vec<u64>, RunError> {
        self.inner.measure_many(ranges)
    }

    fn discard(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        self.inner.discard(wires.clone())?;
        self.end_wires(wires);
        Ok(())
    }

    fn release_zero(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        self.inner.release_zero(wires.clone())?;
        self.end_wires(wires);
        Ok(())
    }

    /// What the device says.
    fn clearing(&mut self) -> Option<&mut dyn ClearByMeasurement> {
        self.inner.clearing()
    }

    fn repeat(&mut self, block: &GateBlock, times: u64) -> Result<(), RunError> {
        if times == 0 {
            return Ok(());
        }
        let key = block.key();
        if let Some(available) = self.blocks.get(&key).and_then(|lowered| lowered.available(block, &self.live)) {
            return self.inner.repeat(available, times);
        }
        // Drop the obsolete definition before issuing the new one, so the inner device can prune it.
        self.blocks.remove(&key);
        self.blocks.retain(|key, _| key.is_live());
        let lowered = LoweredBlock::new(block, &self.live, self.clearing)?;
        let definition = match &lowered {
            LoweredBlock::Native => block,
            LoweredBlock::WithScratch { definition, .. } => definition,
        };
        self.inner.repeat(definition, times)?;
        self.blocks.insert(key, lowered);
        Ok(())
    }
}
