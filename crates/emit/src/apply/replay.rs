//! What the gates so far give for every input, where the inputs are few.

use std::collections::BTreeSet;

use bennett_exec::Wire;

use super::bits::{Bit, Circuit};
use super::truth::{Table, Tables, assigned};

/// Follows the forward gates for every assignment of a small interface.
#[derive(Clone)]
pub(super) struct Replay {
    tables: Tables,
    read_gates: usize,
}

impl Replay {
    /// None if there are too many `inputs`.
    pub(super) fn new(inputs: impl IntoIterator<Item = Wire>) -> Option<Self> {
        Some(Self { tables: Tables::new(inputs)?, read_gates: 0 })
    }

    /// The inputs with `guard` set, or None if the circuit ran out of wires.
    pub(super) fn inputs(&mut self, circuit: &Circuit, guard: Bit) -> Option<Table> {
        if !circuit.fits() {
            return None;
        }
        for gate in &circuit.forward_gates()[self.read_gates..] {
            // The replay follows the physical operands and changes to those wires.
            self.tables.flip(gate.target, &gate.controls);
        }
        self.read_gates = circuit.forward_len();
        let (guard, assignments) = (self.tables.bit(guard), self.tables.assignments());
        Some(std::array::from_fn(|word| guard[word] & assignments[word]))
    }

    /// `bit`, or its value if that is the same for every input with `guard` set.
    pub(super) fn known(&mut self, circuit: &Circuit, bit: Bit, guard: Bit) -> Bit {
        if bit.literal().is_some() {
            return bit;
        }
        let inputs = self.inputs(circuit, guard);
        inputs.and_then(|inputs| self.tables.known(bit, inputs)).map_or(bit, Bit::Constant)
    }

    /// The values `word` has on the inputs with `guard` set.
    pub(super) fn values(&mut self, circuit: &Circuit, word: &[Bit], guard: Bit) -> Option<BTreeSet<u128>> {
        let inputs = self.inputs(circuit, guard)?;
        let tables: Vec<_> = word.iter().map(|&bit| self.tables.bit(bit)).collect();
        let value = |assignment: usize| {
            tables.iter().enumerate().fold(0, |value, (bit, table)| {
                value | u128::from(table[assignment / 64] >> (assignment % 64) & 1) << bit
            })
        };
        Some(assigned(&inputs).map(value).collect())
    }
}
