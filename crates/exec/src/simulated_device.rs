//! The sparse simulator as a device of its own, for a controller run on another device.
//!
//! A writer that records a run's commands, such as the OpenQASM exporter, has no quantum state from which to
//! draw measurement outcomes. It can forward every command to a [`SimulatedDevice`] and take each outcome from
//! it: the outcomes then follow the run's own simulation, sampled with a seeded generator as the simulator
//! samples them, and a request to release wires in zero is checked against the simulated state.

use std::ops::Range;

use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

use crate::device::{Device, GateOp, Wire};
use crate::device_io::Simulator;
use crate::executor::RunError;
use crate::quantum::QuantumState;

/// The executor's sparse state-vector simulator behind the [`Device`] interface: wires are bound to storage
/// columns as they are allocated, gates act on the amplitudes, and measurements sample the state with a
/// generator seeded like the simulator's own (`Options::seed`).
#[derive(Clone, Debug)]
pub struct SimulatedDevice {
    state: QuantumState,
    rng: ChaCha8Rng,
    limit: Option<usize>,
    allowance: Option<u64>,
}

impl SimulatedDevice {
    /// A device with no wires, sampling measurements from `seed`, stopping a gate that would make more
    /// than `limit` basis configurations.
    pub fn new(seed: u64, limit: Option<usize>) -> Self {
        Self { state: QuantumState::default(), rng: ChaCha8Rng::seed_from_u64(seed), limit, allowance: None }
    }

    /// The device with its configurations kept within `allowance` bytes as well: a gate is stopped
    /// (`RunError::ConfigurationLimit`, naming the limit then in force) if it would make more configurations
    /// than [`SimulatedDevice::configuration_limit`] gives for the columns stored at that gate.
    #[must_use]
    pub fn with_allowance(self, allowance: u64) -> Self {
        Self { allowance: Some(allowance), ..self }
    }

    /// The most configurations the device lets a gate make now: the limit it was given, or for an
    /// allowance of `A` bytes `A / (3 b)`, where `b` is [`SimulatedDevice::configuration_bytes`]. A gate
    /// builds its configurations beside the ones it replaces, and each configuration gives it at most two,
    /// so `n` stored configurations and the at most `2 n` of the next gate together take `3 n b` bytes.
    pub fn configuration_limit(&self) -> Option<usize> {
        let bytes = self.configuration_bytes();
        let allowed = self.allowance.map(|allowance| usize::try_from(allowance / (3 * bytes)).unwrap_or(usize::MAX));
        match (self.limit, allowed) {
            (Some(limit), Some(allowed)) => Some(limit.min(allowed)),
            (limit, allowed) => limit.or(allowed),
        }
    }

    /// The bytes of one stored configuration with the columns stored now: the slice of one `u64` per column,
    /// its pointer and length, and the complex amplitude. The ordered map's nodes and the allocator's
    /// rounding come on top and are not counted.
    pub fn configuration_bytes(&self) -> u64 {
        self.state.configuration_bytes()
    }

    /// The number of basis configurations with nonzero amplitude: one before any gate. The device offers no
    /// snapshot of registers: it has none, only wires, and a release of some wires of a storage column
    /// leaves the others at their bit positions, which a register snapshot would read as another value.
    pub fn configurations(&self) -> usize {
        self.state.configurations()
    }

    fn simulator(&mut self) -> Simulator<'_> {
        let limit = self.configuration_limit();
        Simulator { state: &mut self.state, rng: &mut self.rng, limit, reserved: None }
    }
}

impl Device for SimulatedDevice {
    fn allocate(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        self.simulator().allocate(wires)
    }

    fn gate(&mut self, gate: GateOp<&[Wire]>) -> Result<(), RunError> {
        self.simulator().gate(gate)
    }

    fn measure(&mut self, wire: Wire) -> Result<bool, RunError> {
        self.simulator().measure(wire)
    }

    fn discard(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        self.simulator().discard(wires)
    }

    fn release_zero(&mut self, wires: Range<Wire>) -> Result<(), RunError> {
        self.simulator().release_zero(wires)
    }

    fn measure_many(&mut self, ranges: &[Range<Wire>]) -> Result<Vec<u64>, RunError> {
        self.simulator().measure_many(ranges)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bennett_ir::{FixedGate, Gate};

    fn hadamard(device: &mut SimulatedDevice, target: Wire) -> Result<(), RunError> {
        device.gate(GateOp { kind: Gate::Fixed(FixedGate::H), target, controls: &[] })
    }

    /// A configuration of one column takes its slice of one word, the slice's pointer and length and the
    /// amplitude; a second column adds a word.
    #[test]
    fn a_configuration_takes_a_word_per_column_beside_its_slice_and_amplitude() {
        let mut device = SimulatedDevice::new(0, None);
        let fixed = (std::mem::size_of::<Box<[u64]>>() + std::mem::size_of::<num_complex::Complex64>()) as u64;
        assert_eq!(device.configuration_bytes(), fixed);
        device.allocate(0..1).expect("one wire");
        assert_eq!(device.configuration_bytes(), fixed + 8);
        device.allocate(1..2).expect("another wire, another column");
        assert_eq!(device.configuration_bytes(), fixed + 16);
    }

    /// An allowance of `A` bytes lets a gate make `A / (3 b)` configurations, `b` from the columns stored at
    /// that gate: with one column, `3 * 2 * b` bytes hold the two of a Hadamard and one byte less holds one;
    /// the same allowance holds one configuration once a second column is stored.
    #[test]
    fn the_allowance_limit_follows_the_columns_stored_at_each_gate() {
        let one_column = |allowance| {
            let mut device = SimulatedDevice::new(0, None).with_allowance(allowance);
            device.allocate(0..1).expect("one wire");
            device
        };
        let bytes = one_column(0).configuration_bytes();
        let mut room = one_column(3 * 2 * bytes);
        assert_eq!(room.configuration_limit(), Some(2));
        assert_eq!(hadamard(&mut room, 0), Ok(()));
        assert_eq!(room.configurations(), 2);
        let mut short = one_column(3 * 2 * bytes - 1);
        assert_eq!(hadamard(&mut short, 0), Err(RunError::ConfigurationLimit { limit: 1 }));
        assert_eq!(short.configurations(), 1, "the refused gate left the state as it was");
        let mut wider = one_column(3 * 2 * bytes);
        wider.allocate(1..2).expect("a second column");
        assert_eq!(wider.configuration_limit(), Some(1));
        assert_eq!(hadamard(&mut wider, 1), Err(RunError::ConfigurationLimit { limit: 1 }));
    }

    /// A limit given as a count and an allowance both hold: the smaller is in force.
    #[test]
    fn a_count_and_an_allowance_give_the_smaller_limit() {
        let device = SimulatedDevice::new(0, Some(5));
        assert_eq!(device.configuration_limit(), Some(5));
        let bytes = device.configuration_bytes();
        assert_eq!(device.clone().with_allowance(3 * 2 * bytes).configuration_limit(), Some(2));
        assert_eq!(device.with_allowance(3 * 9 * bytes).configuration_limit(), Some(5));
        assert_eq!(SimulatedDevice::new(0, None).configuration_limit(), None);
    }
}
