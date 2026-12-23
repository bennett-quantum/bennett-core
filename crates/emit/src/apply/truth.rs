//! The value of each wire for every assignment of a few input wires.

use std::collections::BTreeSet;

use bennett_exec::{GateOp, Wire};

use super::bits::Bit;

/// A table has at most as many bits as the record of a gate, so evaluating a gate writes no more than
/// emitting it (`docs/design/emitter.md`, "Widths").
const MAX_INPUTS: usize = (u8::BITS as usize * size_of::<GateOp>()).ilog2() as usize;
const ASSIGNMENTS: usize = 1 << MAX_INPUTS;

/// One bit per assignment. With fewer inputs than the most, the assignments repeat.
pub(super) type Table = [u64; ASSIGNMENTS.div_ceil(u64::BITS as usize)];

/// The assignments in `table`, by number.
pub(super) fn assigned(table: &Table) -> impl Iterator<Item = usize> {
    table
        .iter()
        .enumerate()
        .flat_map(|(word, &bits)| (0..64).filter(move |bit| bits >> bit & 1 != 0).map(move |bit| 64 * word + bit))
}

#[derive(Clone)]
pub(super) struct Tables {
    inputs: BTreeSet<Wire>,
    // A wire past the end holds 0 for every assignment.
    wires: Vec<Table>,
}

impl Tables {
    /// The tables before any gate, or None if there are too many `inputs` (a wire may repeat).
    pub(super) fn new(inputs: impl IntoIterator<Item = Wire>) -> Option<Self> {
        let mut distinct = BTreeSet::new();
        for wire in inputs {
            distinct.insert(wire);
            if distinct.len() > MAX_INPUTS {
                return None;
            }
        }
        let mut tables = Self { inputs: distinct, wires: Vec::new() };
        for (index, wire) in tables.inputs.clone().into_iter().enumerate() {
            *tables.entry(wire) = std::array::from_fn(|word| {
                (0..64).filter(|bit| (word * 64 + bit) >> index & 1 != 0).fold(0, |table, bit| table | 1 << bit)
            });
        }
        Some(tables)
    }

    /// The assignments of the inputs, each once.
    pub(super) fn assignments(&self) -> Table {
        let count = 1usize << self.inputs.len();
        std::array::from_fn(|word| match count.saturating_sub(word * 64) {
            0 => 0,
            left => u64::MAX >> (64 - left.min(64)),
        })
    }

    pub(super) fn flip(&mut self, target: Wire, controls: &[Wire]) {
        let toggles = controls.iter().fold([u64::MAX; _], |all: Table, &control| {
            let control = self.wire(control);
            std::array::from_fn(|word| all[word] & control[word])
        });
        for (value, toggles) in self.entry(target).iter_mut().zip(toggles) {
            *value ^= toggles;
        }
    }

    /// Returns the wires from `start` on to 0.
    pub(super) fn release(&mut self, start: Wire) {
        self.wires.truncate(start as usize);
    }

    pub(super) fn bit(&self, bit: Bit) -> Table {
        match bit.wire() {
            None => [if bit.is_one() { u64::MAX } else { 0 }; _],
            Some((wire, false)) => self.wire(wire),
            Some((wire, true)) => self.wire(wire).map(|word| !word),
        }
    }

    /// The value of `bit` if it is the same for every assignment in `chosen`.
    pub(super) fn known(&self, bit: Bit, chosen: Table) -> Option<bool> {
        let table = self.bit(bit);
        let one = table.iter().zip(chosen).any(|(value, chosen)| value & chosen != 0);
        let zero = table.iter().zip(chosen).any(|(value, chosen)| !value & chosen != 0);
        (!(one && zero)).then_some(one)
    }

    /// Whether these are the tables after `gates`: undoing them must leave the inputs alone.
    pub(super) fn are_after(mut self, gates: &[GateOp]) -> bool {
        for gate in gates.iter().rev() {
            self.flip(gate.target, &gate.controls);
        }
        let start = Self::new(self.inputs.clone()).expect("few enough inputs");
        (0..self.wires.len() as Wire).all(|wire| self.wire(wire) == start.wire(wire))
    }

    fn wire(&self, wire: Wire) -> Table {
        self.wires.get(wire as usize).copied().unwrap_or_default()
    }

    fn entry(&mut self, wire: Wire) -> &mut Table {
        let wire = wire as usize;
        if wire >= self.wires.len() {
            self.wires.resize(wire + 1, Table::default());
        }
        &mut self.wires[wire]
    }
}

#[cfg(test)]
mod tests {
    use bennett_ir::{FixedGate, Gate};

    use super::*;

    #[test]
    fn a_table_is_no_longer_than_the_record_of_a_gate() {
        assert!(ASSIGNMENTS <= 8 * size_of::<GateOp>());
        assert!(2 * ASSIGNMENTS > 8 * size_of::<GateOp>());
        // The circuits of the applies with this many input qubits depend on it.
        assert_eq!(MAX_INPUTS, 8);
        assert!(Tables::new(0..8).is_some());
        assert!(Tables::new((0..8).chain(0..8)).is_some());
        assert!(Tables::new(0..9).is_none());
    }

    #[test]
    fn tables_hold_every_assignment() {
        let mut tables = Tables::new([3, 5, 3]).expect("two inputs");
        assert_eq!(tables.assignments(), [0b1111, 0, 0, 0]);
        let gates = [(6, vec![3, 5]), (5, vec![])].map(|(target, controls)| GateOp {
            kind: Gate::Fixed(FixedGate::X),
            target,
            controls,
        });
        for gate in &gates {
            tables.flip(gate.target, &gate.controls);
        }
        assert!(tables.clone().are_after(&gates));
        assert!(!tables.clone().are_after(&gates[..1]));
        assert!(!tables.clone().are_after(&gates[1..]));
        let chosen = tables.assignments();
        for (wire, values) in [(0, 0b0000), (3, 0b1010), (5, 0b0011), (6, 0b1000), (7, 0b0000)] {
            assert_eq!(tables.bit(Bit::input(wire))[0] & chosen[0], values, "wire {wire}");
            assert_eq!(tables.bit(Bit::input(wire).not())[0] & chosen[0], !values & 0b1111, "wire {wire}");
        }
        assert_eq!(tables.known(Bit::input(6), chosen), None);
        assert_eq!(tables.known(Bit::input(6), [0b0111, 0, 0, 0]), Some(false));
        assert_eq!(tables.known(Bit::input(6), [0b1000, 0, 0, 0]), Some(true));
        assert_eq!(tables.known(Bit::input(6).not(), [0b1000, 0, 0, 0]), Some(false));
        assert_eq!(tables.known(Bit::Constant(true), chosen), Some(true));
        tables.release(6);
        assert_eq!(tables.known(Bit::input(6), chosen), Some(false));
        assert_eq!(Tables::new(0..8).expect("eight inputs").assignments(), [u64::MAX; 4]);
    }
}
