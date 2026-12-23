//! Count gates and live wires without keeping a quantum state.
//!
//! The live wires are kept as runs and a gate layer only for the wires gates have acted on, so a register
//! costs host memory for the qubits it uses, not for its width.

use std::collections::hash_map::Entry;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::iter::{Empty, Repeat, empty, from_fn, repeat};
use std::ops::Range;

use bennett_exec::{BlockOp, ClearByMeasurement, Device, GateBlock, GateBlockKey, GateOp, RunError, Wire};
use bennett_ir::{FixedGate, Gate};
use rand::{Rng, SeedableRng};
use rand_chacha::ChaCha8Rng;
use rangemap::RangeSet;

use crate::schedule::Schedule;

/// Resources used by one run on the logical device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// Gates with only a target.
    pub one_qubit: u128,
    /// Gates with a target and one control.
    pub two_qubit: u128,
    /// X gates with two controls.
    pub toffoli: u128,
    /// Scratch qubits cleared by measurement: each an H, a measurement and a reset, counted in no other field.
    pub clearings: u128,
    /// Z gates that depend on a clearing's outcome, at most: half of them act on average.
    pub conditional_z: u128,
    /// CZ gates that depend on a clearing's outcome, at most: half of them act on average.
    pub conditional_cz: u128,
    /// The maximum number of simultaneously allocated qubits, in 64 bits on every host: a register can
    /// have 2^32 - 1 qubits, and several can be live.
    pub peak_qubits: u64,
    /// The largest gate layer, counting dependencies between gates on the same live wire.
    pub depth: u128,
    /// Qubits discarded by partial trace.
    pub discarded_qubits: u128,
    /// Qubits released in zero.
    pub zero_released_qubits: u128,
}

impl Counts {
    fn gate(&mut self, gate: GateOp<&[Wire]>) -> Result<(), RunError> {
        let count = match gate.controls.len() {
            0 => &mut self.one_qubit,
            1 => &mut self.two_qubit,
            2 if gate.kind == Gate::Fixed(FixedGate::X) => &mut self.toffoli,
            _ => return Err(RunError::Device("gate needs control lowering")),
        };
        *count = count.checked_add(1).ok_or(RunError::Device("gate count overflow"))?;
        Ok(())
    }

    fn clear(&mut self) -> Result<(), RunError> {
        self.clearings = self.clearings.checked_add(1).ok_or(RunError::Device("gate count overflow"))?;
        Ok(())
    }

    /// A correction without controls is a global sign, which needs no gate.
    fn correct_phase(&mut self, controls: &[Wire]) -> Result<(), RunError> {
        let count = match controls.len() {
            0 => return Ok(()),
            1 => &mut self.conditional_z,
            2 => &mut self.conditional_cz,
            _ => return Err(RunError::Device("phase correction has more than two controls")),
        };
        *count = count.checked_add(1).ok_or(RunError::Device("gate count overflow"))?;
        Ok(())
    }

    fn add_block(&mut self, block: Self, times: u64) -> Result<(), RunError> {
        let add = |total: u128, per_call: u128| {
            per_call
                .checked_mul(u128::from(times))
                .and_then(|delta| total.checked_add(delta))
                .ok_or(RunError::Device("device count overflow"))
        };
        *self = Self {
            one_qubit: add(self.one_qubit, block.one_qubit)?,
            two_qubit: add(self.two_qubit, block.two_qubit)?,
            toffoli: add(self.toffoli, block.toffoli)?,
            clearings: add(self.clearings, block.clearings)?,
            conditional_z: add(self.conditional_z, block.conditional_z)?,
            conditional_cz: add(self.conditional_cz, block.conditional_cz)?,
            zero_released_qubits: add(self.zero_released_qubits, block.zero_released_qubits)?,
            peak_qubits: self.peak_qubits.max(block.peak_qubits),
            ..*self
        };
        Ok(())
    }
}

/// The allocated wires and the layer of each wire a gate has acted on since its allocation; an
/// allocated wire without a layer entry is at layer 0.
#[derive(Default)]
struct LiveWires {
    runs: RangeSet<Wire>,
    /// The number of wires in `runs`.
    count: u64,
    layers: BTreeMap<Wire, u128>,
}

impl LiveWires {
    fn contains(&self, wire: Wire) -> bool {
        self.runs.contains(&wire)
    }

    /// How many of `wires` are live.
    fn live_in(&self, wires: &Range<Wire>) -> u64 {
        covered(&self.runs, wires)
    }

    /// Makes `wires` live at layer 0, as a fresh allocation is.
    fn allocate(&mut self, wires: Range<Wire>) {
        if wires.is_empty() {
            return;
        }
        self.count += (wires.end - wires.start) - self.live_in(&wires);
        self.runs.insert(wires.clone());
        self.forget_layers(wires);
    }

    fn end(&mut self, wires: Range<Wire>) {
        if wires.is_empty() {
            return;
        }
        self.count -= self.live_in(&wires);
        self.runs.remove(wires.clone());
        self.forget_layers(wires);
    }

    fn forget_layers(&mut self, wires: Range<Wire>) {
        let touched: Vec<Wire> = self.layers.range(wires).map(|(&wire, _)| wire).collect();
        for wire in touched {
            self.layers.remove(&wire);
        }
    }

    fn layer(&self, wire: Wire) -> u128 {
        self.layers.get(&wire).copied().unwrap_or(0)
    }
}

/// How many of `wires` lie in `runs`.
fn covered(runs: &RangeSet<Wire>, wires: &Range<Wire>) -> u64 {
    runs.overlapping(wires.clone()).map(|run| run.end.min(wires.end) - run.start.max(wires.start)).sum()
}

/// A block's resources and layer dependencies, independent of the live wires around a call. Its scratch
/// is kept as runs and a schedule row only for scratch wires a gate uses, so a block that allocates a wide
/// register costs host memory for the qubits it uses, as a direct allocation does.
struct BlockSummary {
    schedule: Schedule,
    counts: Counts,
    inputs: HashSet<Wire>,
    /// Every wire the block allocates.
    scratch_wires: RangeSet<Wire>,
}

impl BlockSummary {
    fn new(block: &GateBlock) -> Result<Self, RunError> {
        let mut counts = Counts::default();
        let mut schedule = Schedule::default();
        let mut inputs = HashSet::new();
        // The scratch allocated now, how many wires it has, the part no gate has used since its
        // allocation (its schedule row, at layer 0, is made at its first gate), and the part that has rows.
        let mut scratch = RangeSet::new();
        let mut scratch_count = 0u64;
        let mut fresh = RangeSet::new();
        let mut scheduled = BTreeSet::new();
        let mut scratch_wires = RangeSet::new();
        for op in block.ops() {
            // A wire a gate or a clearing acts on is an input, or scratch that has a schedule row from now on.
            let mut touch = |wire: Wire, schedule: &mut Schedule| {
                if !scratch.contains(&wire) {
                    inputs.insert(wire);
                } else if fresh.contains(&wire) {
                    fresh.remove(wire..wire + 1);
                    scheduled.insert(wire);
                    schedule.allocate(wire);
                }
            };
            match op {
                BlockOp::Allocate(wires) if wires.is_empty() => {}
                BlockOp::Allocate(wires) => {
                    if scratch.overlaps(wires) {
                        return Err(RunError::Device("block allocates a live wire"));
                    }
                    scratch.insert(wires.clone());
                    fresh.insert(wires.clone());
                    scratch_wires.insert(wires.clone());
                    scratch_count += wires.end - wires.start;
                    counts.peak_qubits = counts.peak_qubits.max(scratch_count);
                }
                BlockOp::Gate(gate) => {
                    std::iter::once(&gate.target).chain(&gate.controls).for_each(|&wire| touch(wire, &mut schedule));
                    counts.gate(gate.borrowed())?;
                    schedule.gate(gate);
                }
                BlockOp::Clear(wire) => {
                    touch(*wire, &mut schedule);
                    counts.clear()?;
                    schedule.clear(*wire);
                }
                BlockOp::CorrectPhase { cleared, controls } => {
                    std::iter::once(cleared).chain(controls).for_each(|&wire| touch(wire, &mut schedule));
                    counts.correct_phase(controls)?;
                    if !controls.is_empty() {
                        schedule.correct_phase(*cleared, controls);
                    }
                }
                BlockOp::ReleaseZero(wires) if wires.is_empty() => {}
                BlockOp::ReleaseZero(wires) => {
                    let count = wires.end - wires.start;
                    if covered(&scratch, wires) != count {
                        return Err(RunError::Device("block can only release its own scratch"));
                    }
                    scratch.remove(wires.clone());
                    fresh.remove(wires.clone());
                    let released: Vec<Wire> = scheduled.range(wires.clone()).copied().collect();
                    for wire in released {
                        scheduled.remove(&wire);
                        schedule.release(wire);
                    }
                    scratch_count -= count;
                    counts.zero_released_qubits += u128::from(count);
                }
            }
        }
        if !scratch.is_empty() {
            return Err(RunError::Device("block leaves scratch allocated"));
        }
        Ok(Self { schedule, counts, inputs, scratch_wires })
    }

    fn repeat(&self, times: u64, live: &mut LiveWires, counts: &mut Counts) -> Result<(), RunError> {
        if self.scratch_wires.iter().any(|run| live.runs.overlaps(run)) {
            return Err(RunError::Device("block allocates a live wire"));
        }
        if !self.inputs.iter().all(|&wire| live.contains(wire)) {
            return Err(RunError::Device("block uses an unallocated wire"));
        }
        let mut per_call = self.counts;
        per_call.peak_qubits =
            per_call.peak_qubits.checked_add(live.count).ok_or(RunError::Device("device count overflow"))?;
        let mut total = *counts;
        total.add_block(per_call, times)?;
        self.schedule.apply_repeated(times, &mut live.layers, &mut total.depth)?;
        *counts = total;
        Ok(())
    }
}

/// Counts native gates. Measurement takes one bit from the supplied iterator per qubit.
pub struct CountingDevice<I = Repeat<bool>> {
    bits: I,
    outcomes: Vec<bool>,
    live: LiveWires,
    counts: Counts,
    blocks: HashMap<GateBlockKey, BlockSummary>,
    #[cfg(test)]
    summaries_built: usize,
}

impl<I: Iterator<Item = bool>> CountingDevice<I> {
    /// Use the given measurement source. If it runs out, measurement stops the run.
    pub fn new(bits: I) -> Self {
        Self {
            bits,
            outcomes: Vec::new(),
            live: LiveWires::default(),
            counts: Counts::default(),
            blocks: HashMap::new(),
            #[cfg(test)]
            summaries_built: 0,
        }
    }

    /// Resources counted so far.
    pub fn counts(&self) -> Counts {
        self.counts
    }

    /// Bits returned by measurements so far, in the order they were consumed.
    pub fn outcomes(&self) -> &[bool] {
        &self.outcomes
    }

    fn end_wires(&mut self, wires: Range<Wire>) {
        self.live.end(wires);
    }
}

impl Default for CountingDevice {
    /// A counter that always measures zero.
    fn default() -> Self {
        Self::new(repeat(false))
    }
}

/// Native gate counts and depth with every participating wire starting in layer zero.
pub(crate) fn isolated_gate_counts<'a>(gates: impl IntoIterator<Item = &'a GateOp>) -> Counts {
    let mut device = CountingDevice::default();
    for gate in gates {
        for &wire in std::iter::once(&gate.target).chain(&gate.controls) {
            if !device.live.contains(wire) {
                device.live.allocate(wire..wire + 1);
            }
        }
        device.gate(gate.borrowed()).expect("the emitter has lowered the controls");
    }
    device.counts()
}

/// Reproducible synthetic measurement bits, independent of the gates issued.
pub fn seeded_bits(seed: u64) -> impl Iterator<Item = bool> {
    let mut rng = ChaCha8Rng::seed_from_u64(seed);
    from_fn(move || Some(rng.random()))
}

/// A gate the counter accepts, counted but not yet recorded: the counts with it and its layer.
#[derive(Clone, Copy)]
struct CountedGate {
    counts: Counts,
    layer: u128,
}

impl<I> CountingDevice<I> {
    /// The layer after the latest layer of `wires`, which must be live.
    fn next_layer(&self, wires: impl IntoIterator<Item = Wire>) -> Result<u128, RunError> {
        let mut latest = 0;
        for wire in wires {
            if !self.live.contains(wire) {
                return Err(RunError::Device("gate on an unallocated wire"));
            }
            latest = latest.max(self.live.layer(wire));
        }
        latest.checked_add(1).ok_or(RunError::Device("gate depth overflow"))
    }

    /// Count `gate` without recording it, or the reason the counter refuses it; nothing changes either way.
    fn count_gate(&self, gate: GateOp<&[Wire]>) -> Result<CountedGate, RunError> {
        let layer = self.next_layer(std::iter::once(gate.target).chain(gate.controls.iter().copied()))?;
        let mut counts = self.counts;
        counts.gate(gate)?;
        counts.depth = counts.depth.max(layer);
        Ok(CountedGate { counts, layer })
    }

    /// Record a gate [`Self::count_gate`] accepted.
    fn commit_gate(&mut self, gate: GateOp<&[Wire]>, counted: CountedGate) {
        self.counts = counted.counts;
        for wire in std::iter::once(&gate.target).chain(gate.controls) {
            self.live.layers.insert(*wire, counted.layer);
        }
    }
}

/// Clearing outcomes are not consumed from the measurement source: a count does not depend on them.
impl<I> ClearByMeasurement for CountingDevice<I> {
    fn clear(&mut self, wire: Wire) -> Result<(), RunError> {
        let layer = self.next_layer([wire])?;
        self.counts.clear()?;
        self.counts.depth = self.counts.depth.max(layer);
        self.live.layers.insert(wire, layer);
        Ok(())
    }

    fn correct_phase(&mut self, cleared: Wire, controls: &[Wire]) -> Result<(), RunError> {
        let layer = self.next_layer(controls.iter().copied().chain([cleared]))?;
        self.counts.correct_phase(controls)?;
        if !controls.is_empty() {
            self.counts.depth = self.counts.depth.max(layer);
        }
        self.live.layers.extend(controls.iter().map(|&wire| (wire, layer)));
        Ok(())
    }
}

impl<I: Iterator<Item = bool>> Device for CountingDevice<I> {
    fn allocate(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        self.live.allocate(wires);
        self.counts.peak_qubits = self.counts.peak_qubits.max(self.live.count);
        Ok(())
    }

    fn gate(&mut self, gate: GateOp<&[Wire]>) -> Result<(), RunError> {
        let counted = self.count_gate(gate)?;
        self.commit_gate(gate, counted);
        Ok(())
    }

    fn measure(&mut self, _wire: Wire) -> Result<bool, RunError> {
        let outcome = self.bits.next().ok_or(RunError::Device("measurement source exhausted"))?;
        self.outcomes.push(outcome);
        Ok(outcome)
    }

    fn discard(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        self.counts.discarded_qubits = self
            .counts
            .discarded_qubits
            .checked_add(u128::from(wires.end.saturating_sub(wires.start)))
            .ok_or(RunError::Device("device count overflow"))?;
        self.end_wires(wires);
        Ok(())
    }

    fn release_zero(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        self.counts.zero_released_qubits = self
            .counts
            .zero_released_qubits
            .checked_add(u128::from(wires.end.saturating_sub(wires.start)))
            .ok_or(RunError::Device("device count overflow"))?;
        self.end_wires(wires);
        Ok(())
    }

    /// A count needs no quantum computer to allow anything.
    fn clearing(&mut self) -> Option<&mut dyn ClearByMeasurement> {
        Some(self)
    }

    fn repeat(&mut self, block: &GateBlock, times: u64) -> Result<(), RunError> {
        if times > 0 {
            let key = block.key();
            if !self.blocks.contains_key(&key) {
                self.blocks.retain(|key, _| key.is_live());
            }
            let summary = match self.blocks.entry(key) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    let summary = BlockSummary::new(block)?;
                    #[cfg(test)]
                    {
                        self.summaries_built += 1;
                    }
                    entry.insert(summary)
                }
            };
            summary.repeat(times, &mut self.live, &mut self.counts)?;
        }
        Ok(())
    }
}

/// Counts native gates as [`CountingDevice`] does while `device`, a simulation, carries out every command
/// and gives each measurement its outcome: the counts of a run whose measurements follow its own state, as
/// the OpenQASM writer's simulated outcomes do.
pub struct CountingAlongside<D> {
    counter: CountingDevice<Empty<bool>>,
    device: D,
    outcomes: Vec<bool>,
}

impl<D: Device> CountingAlongside<D> {
    /// Count the commands `device` carries out.
    pub fn new(device: D) -> Self {
        Self { counter: CountingDevice::new(empty()), device, outcomes: Vec::new() }
    }

    /// Resources counted so far.
    pub fn counts(&self) -> Counts {
        self.counter.counts()
    }

    /// Outcomes of the measurements so far, one bit per qubit, in order.
    pub fn outcomes(&self) -> &[bool] {
        &self.outcomes
    }

    /// The device that carries out the commands.
    pub fn device(&self) -> &D {
        &self.device
    }
}

/// Every command is counted only once the device has carried it out, so a run that stops is counted up to
/// where it stopped: a failed allocation adds no qubits, and a block that stops counts the gates before. A
/// gate the counter refuses never reaches the device.
impl<D: Device> Device for CountingAlongside<D> {
    fn allocate(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        self.device.allocate(wires.clone())?;
        self.counter.allocate(wires)
    }

    /// A gate the counter refuses (one it cannot count, such as an X with three controls) is refused
    /// before the device carries it out, so a refusal leaves the state as it was.
    fn gate(&mut self, gate: GateOp<&[Wire]>) -> Result<(), RunError> {
        let counted = self.counter.count_gate(gate)?;
        self.device.gate(gate)?;
        self.counter.commit_gate(gate, counted);
        Ok(())
    }

    fn measure(&mut self, wire: Wire) -> Result<bool, RunError> {
        let outcome = self.device.measure(wire)?;
        self.outcomes.push(outcome);
        Ok(outcome)
    }

    /// One joint sample of all the ranges, as the device takes it.
    fn measure_many(&mut self, ranges: &[Range<Wire>]) -> Result<Vec<u64>, RunError> {
        let words = self.device.measure_many(ranges)?;
        for (range, word) in ranges.iter().zip(&words) {
            self.outcomes.extend((0..range.end - range.start).map(|bit| word >> bit & 1 == 1));
        }
        Ok(words)
    }

    fn discard(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        self.device.discard(wires.clone())?;
        self.counter.discard(wires)
    }

    fn release_zero(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        self.device.release_zero(wires.clone())?;
        self.counter.release_zero(wires)
    }

    /// Allowed if the simulation allows it.
    fn clearing(&mut self) -> Option<&mut dyn ClearByMeasurement> {
        if self.device.clearing().is_some() { Some(self) } else { None }
    }

    // A block is not repeated as one command: the simulation carries it out command by command anyway,
    // and each is counted once it has been carried out (the trait's default).
}

impl<D: Device> ClearByMeasurement for CountingAlongside<D> {
    fn clear(&mut self, wire: Wire) -> Result<(), RunError> {
        self.device.clearing().ok_or(RunError::ClearingNotAllowed)?.clear(wire)?;
        self.counter.clear(wire)
    }

    fn correct_phase(&mut self, cleared: Wire, controls: &[Wire]) -> Result<(), RunError> {
        self.device.clearing().ok_or(RunError::ClearingNotAllowed)?.correct_phase(cleared, controls)?;
        self.counter.correct_phase(cleared, controls)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::LowerControls;

    /// Counting alongside a simulation gives the plain counter's counts and the simulation's outcomes: a
    /// qubit flipped by X measures 1, one put through H and H again measures 0, where the plain counter's
    /// source of ones gives 1 for both.
    #[test]
    fn counting_alongside_a_simulation_takes_its_outcomes() {
        let x = GateOp { kind: Gate::Fixed(FixedGate::X), target: 0, controls: vec![] };
        let h = GateOp { kind: Gate::Fixed(FixedGate::H), target: 1, controls: vec![] };
        let run = |device: &mut dyn Device| -> Vec<bool> {
            device.allocate(0..2).expect("two qubits");
            let block = GateBlock::new("x, h, h", [x.clone(), h.clone(), h.clone()]);
            device.call(&block).expect("gates");
            vec![device.measure(0).expect("measured"), device.measure(1).expect("measured")]
        };
        let mut alongside = CountingAlongside::new(bennett_exec::SimulatedDevice::new(0, None));
        let mut plain = CountingDevice::new(repeat(true));
        assert_eq!(run(&mut alongside), [true, false]);
        assert_eq!(run(&mut plain), [true, true]);
        assert_eq!(alongside.outcomes(), [true, false]);
        assert_eq!(alongside.counts(), plain.counts());
        assert_eq!(alongside.counts().one_qubit, 3);
    }

    /// A block that stops counts only the gates the simulation carried out: X on a zero qubit keeps one
    /// basis configuration, the H after it would make two and stops at a limit of one, and the last X is
    /// never reached.
    #[test]
    fn a_stopped_block_counts_the_gates_carried_out() {
        let gate = |kind| GateOp { kind: Gate::Fixed(kind), target: 0, controls: vec![] };
        let mut alongside = CountingAlongside::new(bennett_exec::SimulatedDevice::new(0, Some(1)));
        alongside.allocate(0..1).expect("one qubit");
        let block = GateBlock::new("x, h, x", [FixedGate::X, FixedGate::H, FixedGate::X].map(gate));
        assert_eq!(alongside.call(&block), Err(RunError::ConfigurationLimit { limit: 1 }));
        let counts = alongside.counts();
        assert_eq!((counts.one_qubit, counts.depth, counts.peak_qubits), (1, 1, 1));
        assert_eq!(alongside.measure(0), Ok(true));
    }

    /// An allocation the simulation refuses adds no qubits: two live qubits and 2^32 - 1 more exceed the
    /// simulator's qubit count, which it refuses before reserving any storage.
    #[test]
    fn a_refused_allocation_is_not_counted() {
        let mut alongside = CountingAlongside::new(bennett_exec::SimulatedDevice::new(0, None));
        alongside.allocate(0..2).expect("two qubits");
        let more = 2..2 + Wire::from(u32::MAX);
        assert!(matches!(alongside.allocate(more), Err(RunError::QubitCount { live: 2, .. })));
        assert_eq!(alongside.counts().peak_qubits, 2);
        alongside.release_zero(0..2).expect("released");
        assert_eq!(alongside.counts().zero_released_qubits, 2);
    }

    /// A gate the counter refuses leaves the simulation's state as it was: an X with three controls, all
    /// set, on a zero target is refused, the target still measures 0, and nothing more is counted.
    #[test]
    fn a_refused_gate_is_not_carried_out() {
        let x =
            |target, controls: &[Wire]| GateOp { kind: Gate::Fixed(FixedGate::X), target, controls: controls.to_vec() };
        let mut alongside = CountingAlongside::new(bennett_exec::SimulatedDevice::new(0, None));
        alongside.allocate(0..4).expect("four qubits");
        for control in 0..3 {
            alongside.gate(x(control, &[]).borrowed()).expect("a control set");
        }
        let before = alongside.counts();
        let refused = alongside.gate(x(3, &[0, 1, 2]).borrowed());
        assert_eq!(refused, Err(RunError::Device("gate needs control lowering")));
        assert_eq!(alongside.counts(), before);
        let bits: Vec<bool> = (0..4).map(|wire| alongside.measure(wire).expect("measured")).collect();
        assert_eq!(bits, [true, true, true, false]);
    }

    #[test]
    fn calls_reuse_a_summary_across_layer_and_unrelated_allocation_changes() {
        let mut device = CountingDevice::default();
        device.allocate(0..1).expect("input");
        let block = GateBlock::new("flip", [GateOp { kind: Gate::Fixed(FixedGate::X), target: 0, controls: vec![] }]);
        device.call(&block).expect("first call counts");
        device.allocate(1..3).expect("unrelated wires");
        device.call(&block.clone()).expect("clones share the summary");
        assert_eq!(device.summaries_built, 1);
        assert_eq!(device.counts().depth, 2);
        assert_eq!(device.counts().peak_qubits, 3);
        device.discard(0..1).expect("input gone");
        assert_eq!(device.call(&block), Err(RunError::Device("block uses an unallocated wire")));
        assert_eq!(device.summaries_built, 1);
    }

    #[test]
    fn repeated_lowered_calls_reuse_the_definition_with_the_same_wire_placement() {
        let mut device = LowerControls::new(CountingDevice::default());
        device.allocate(0..3).expect("inputs");
        let block = GateBlock::new(
            "two controls",
            [GateOp { kind: Gate::Fixed(FixedGate::H), target: 2, controls: vec![0, 1] }],
        );
        device.call(&block).expect("first call lowers");
        device.call(&block).expect("call again");
        assert_eq!(device.inner().summaries_built, 1);
        assert_eq!(device.inner().counts().two_qubit, 2);
        assert_eq!(device.inner().counts().toffoli, 4);
    }

    #[test]
    fn unrelated_allocations_do_not_accumulate_summaries_for_one_block() {
        for gate in [
            GateOp { kind: Gate::Fixed(FixedGate::X), target: 2, controls: vec![] },
            GateOp { kind: Gate::Fixed(FixedGate::H), target: 2, controls: vec![0, 1] },
        ] {
            let mut device = LowerControls::new(CountingDevice::default());
            device.allocate(0..3).expect("input wires");
            let is_x = gate.kind == Gate::Fixed(FixedGate::X);
            let block = GateBlock::new("fixed block", [gate]);
            for _ in 0..20_000 {
                device.allocate(3..4).expect("unrelated wire");
                device.call(&block).expect("call the same block");
                device.release_zero(3..4).expect("release the unrelated wire");
            }
            assert_eq!(device.inner().counts().one_qubit, if is_x { 20_000 } else { 0 });
            assert_eq!(device.inner().counts().two_qubit, if is_x { 0 } else { 20_000 });
            assert_eq!(device.inner().blocks.len(), 1);
            assert_eq!(device.inner().summaries_built, 1);
            if is_x {
                assert!(device.inner().blocks.contains_key(&block.key()));
            }
        }
    }

    #[test]
    fn reassigned_scratch_does_not_retain_obsolete_summaries() {
        let mut device = LowerControls::new(CountingDevice::default());
        device.allocate(0..3).expect("input wires");
        let block = GateBlock::new(
            "two controls",
            [GateOp { kind: Gate::Fixed(FixedGate::H), target: 2, controls: vec![0, 1] }],
        );
        device.call(&block).expect("first placement");
        for wire in (Wire::MAX - 32..Wire::MAX).rev() {
            device.allocate(wire..wire + 1).expect("claim the last scratch wire");
            device.call(&block).expect("call with a new scratch location");
            assert_eq!(device.inner().blocks.len(), 1);
        }
        assert_eq!(device.inner().summaries_built, 33);
        assert_eq!(device.inner().counts().two_qubit, 33);
        assert_eq!(device.inner().counts().toffoli, 66);
        assert_eq!(device.inner().counts().peak_qubits, 36);
    }
}
