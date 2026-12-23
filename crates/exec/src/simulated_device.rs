//! The sparse simulator as a device of its own, for a controller run on another device.
//!
//! A writer that records a run's commands, such as the OpenQASM exporter, has no quantum state from which to
//! draw measurement outcomes. It can forward every command to a [`SimulatedDevice`] and take each outcome from
//! it: the outcomes then follow the run's own simulation, sampled with a seeded generator as the simulator
//! samples them, and a request to release wires in zero is checked against the simulated state.

use std::collections::HashMap;
use std::ops::Range;

use rand::SeedableRng;
use rand_chacha::ChaCha8Rng;

use crate::device::{ClearByMeasurement, Device, GateOp, Wire};
use crate::device_io::Simulator;
use crate::executor::{RunError, clearing_rng};
use crate::quantum::QuantumState;

/// The executor's sparse state-vector simulator behind the [`Device`] interface: wires are bound to storage
/// columns as they are allocated, gates act on the amplitudes, and measurements sample the state with a
/// generator seeded like the simulator's own (`Options::seed`).
#[derive(Clone, Debug)]
pub struct SimulatedDevice {
    state: QuantumState,
    rng: ChaCha8Rng,
    limit: Option<usize>,
    clearing_rng: ChaCha8Rng,
    /// The outcome of the last clearing of each wire cleared so far.
    cleared: HashMap<Wire, bool>,
}

impl SimulatedDevice {
    /// A device with no wires, sampling measurements from `seed`, stopping a gate that would make more
    /// than `limit` basis configurations.
    pub fn new(seed: u64, limit: Option<usize>) -> Self {
        Self {
            state: QuantumState::default(),
            rng: ChaCha8Rng::seed_from_u64(seed),
            limit,
            clearing_rng: clearing_rng(seed),
            cleared: HashMap::new(),
        }
    }

    /// The number of basis configurations with nonzero amplitude: one before any gate. The device offers no
    /// snapshot of registers: it has none, only wires, and a release of some wires of a storage column
    /// leaves the others at their bit positions, which a register snapshot would read as another value.
    pub fn configurations(&self) -> usize {
        self.state.configurations()
    }

    fn simulator(&mut self) -> Simulator<'_> {
        Simulator { state: &mut self.state, rng: &mut self.rng, limit: self.limit, reserved: None }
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

    fn clearing(&mut self) -> Option<&mut dyn ClearByMeasurement> {
        Some(self)
    }
}

impl ClearByMeasurement for SimulatedDevice {
    fn clear(&mut self, wire: Wire) -> Result<(), RunError> {
        let qubit = self.simulator().qubit(wire)?;
        let outcome = self.state.measure_x_and_reset(qubit, &mut self.clearing_rng);
        self.cleared.insert(wire, outcome);
        Ok(())
    }

    fn correct_phase(&mut self, cleared: Wire, controls: &[Wire]) -> Result<(), RunError> {
        let controls = controls.iter().map(|&wire| self.simulator().qubit(wire)).collect::<Result<Vec<_>, _>>()?;
        if *self.cleared.get(&cleared).ok_or(RunError::Device("correction without a clearing"))? {
            self.state.negate_where(&controls);
        }
        Ok(())
    }
}
