//! Copy a product some wire already holds instead of computing it again (`docs/design/emitter.md`, "Products that a
//! wire already holds").

use std::collections::{BTreeSet, HashMap};
use std::ops::Range;

use bennett_exec::{BlockOp, GateBlock, GateOp, RunError, Wire};

use crate::values::{Value, Wires, ZERO};

/// Reads a circuit of X, CNOT and Toffoli gates on scratch that starts at 0, and knows which wires hold which value.
pub(crate) struct Holders {
    wires: Wires,
    holders: HashMap<Value, BTreeSet<Wire>>,
}

impl Holders {
    pub(crate) fn new(scratch: Range<Wire>) -> Self {
        Self { wires: Wires::new(scratch), holders: HashMap::new() }
    }

    /// Reads the next gate. If it is a Toffoli whose product another wire than its target holds, that wire: a CNOT
    /// from it does the same.
    pub(crate) fn read(&mut self, gate: &GateOp) -> Result<Option<Wire>, RunError> {
        let written = self.wires.read(gate)?;
        let held = written.product.filter(|_| gate.controls.len() == 2).and_then(|product| self.holders.get(&product));
        let holder = held.and_then(|held| held.iter().copied().find(|&wire| wire != gate.target));
        if let Some(held) = self.holders.get_mut(&written.old) {
            held.remove(&gate.target);
        }
        if written.new != ZERO {
            self.holders.entry(written.new).or_default().insert(gate.target);
        }
        Ok(holder)
    }

    /// Reads `gates` and counts the Toffolis that stay. A circuit with more values than can be numbered cannot be
    /// finished either: it counts as the dearest.
    pub(crate) fn toffolis(&mut self, gates: &[GateOp]) -> usize {
        gates.iter().fold(0, |count: usize, gate| match self.read(gate) {
            Ok(held) => count.saturating_add(usize::from(gate.controls.len() == 2 && held.is_none())),
            Err(_) => usize::MAX,
        })
    }
}

/// `block`, a circuit of X, CNOT and Toffoli gates in one scratch lifetime, with a CNOT for every Toffoli whose product
/// another wire holds at that moment. Every gate keeps its place and its target.
pub(crate) fn reuse_products(block: GateBlock) -> Result<GateBlock, RunError> {
    let name = block.name().to_owned();
    let mut ops = block.into_ops();
    let Some(BlockOp::Allocate(scratch)) = ops.first() else { return Ok(GateBlock::from_ops(name, ops)) };
    let mut holders = Holders::new(scratch.clone());
    for op in &mut ops {
        if let BlockOp::Gate(gate) = op
            && let Some(holder) = holders.read(gate)?
        {
            gate.controls = vec![holder];
        }
    }
    Ok(GateBlock::from_ops(name, ops))
}

#[cfg(test)]
mod tests {
    use bennett_ir::{FixedGate, Gate};
    use rand::{Rng, SeedableRng};
    use rand_chacha::ChaCha8Rng;

    use super::*;

    /// Four inputs, then six scratch wires.
    const INPUTS: Wire = 4;
    const WIRES: Wire = 10;

    fn gate(target: Wire, controls: &[Wire]) -> GateOp {
        GateOp { kind: Gate::Fixed(FixedGate::X), target, controls: controls.to_vec() }
    }

    fn reused(gates: &[GateOp]) -> Vec<GateOp> {
        let gates = gates.iter().cloned().map(BlockOp::Gate);
        let ops = [BlockOp::Allocate(INPUTS..WIRES)].into_iter().chain(gates);
        let block = reuse_products(GateBlock::from_ops("reused", ops)).expect("few values");
        let gate = |op| if let BlockOp::Gate(gate) = op { Some(gate) } else { None };
        block.into_ops().into_iter().filter_map(gate).collect()
    }

    /// What every wire holds after every gate, for the sixteen inputs at once.
    fn trace(gates: &[GateOp]) -> Vec<Vec<u16>> {
        let mut wires = vec![0xaaaa, 0xcccc, 0xf0f0, 0xff00, 0, 0, 0, 0, 0, 0];
        let step = |gate: &GateOp| {
            let product = gate.controls.iter().fold(u16::MAX, |product, &wire| product & wires[wire as usize]);
            wires[gate.target as usize] ^= product;
            wires.clone()
        };
        gates.iter().map(step).collect()
    }

    #[test]
    fn a_product_is_copied_while_another_wire_holds_it() {
        let product = gate(4, &[0, 1]);
        for (between, again, expected) in [
            // The same factors in the other order, and copies of them.
            (vec![], gate(5, &[1, 0]), gate(5, &[4])),
            (vec![gate(6, &[0]), gate(7, &[1])], gate(5, &[6, 7]), gate(5, &[4])),
            // Added to a wire that holds something, input or scratch.
            (vec![gate(5, &[2])], gate(5, &[0, 1]), gate(5, &[4])),
            (vec![], gate(2, &[0, 1]), gate(2, &[4])),
            // Held by a copy when the first wire has moved on.
            (vec![gate(6, &[4]), gate(4, &[2])], gate(5, &[0, 1]), gate(5, &[6])),
            // Undoing the product needs another holder than the target.
            (vec![], gate(4, &[0, 1]), gate(4, &[0, 1])),
            (vec![gate(5, &[4])], gate(4, &[0, 1]), gate(4, &[5])),
            // A factor has changed, or the product is no longer there.
            (vec![gate(1, &[2])], gate(5, &[0, 1]), gate(5, &[0, 1])),
            (vec![gate(4, &[2])], gate(5, &[0, 1]), gate(5, &[0, 1])),
            // The factor and the holder went back to what they were.
            (vec![gate(1, &[2]), gate(4, &[]), gate(4, &[]), gate(1, &[2])], gate(5, &[0, 1]), gate(5, &[4])),
        ] {
            let gates = [vec![product.clone()], between, vec![again]].concat();
            let expected = [&gates[..gates.len() - 1], &[expected]].concat();
            assert_eq!(reused(&gates), expected);
        }
    }

    #[test]
    fn random_circuits_hold_the_same_values_after_every_gate() {
        let mut random = ChaCha8Rng::seed_from_u64(0);
        let mut copied = 0;
        for _ in 0..2_000 {
            let mut gates = Vec::new();
            for _ in 0..40 {
                let mut wires: Vec<Wire> = (0..WIRES).collect();
                let mut pick = || wires.swap_remove(random.random_range(0..wires.len()));
                let (target, controls) = (pick(), [pick(), pick()]);
                gates.push(gate(target, &controls[..random.random_range(0..3)]));
            }
            // Computed and undone, as the emitter does.
            gates.extend(gates.clone().into_iter().rev());
            let copies = reused(&gates);
            assert_eq!(trace(&copies), trace(&gates));
            let toffolis = |gates: &[GateOp]| gates.iter().filter(|gate| gate.controls.len() == 2).count();
            assert_eq!(Holders::new(INPUTS..WIRES).toffolis(&gates), toffolis(&copies));
            let (forward, inverse) = copies.split_at(copies.len() / 2);
            assert!(toffolis(inverse) <= toffolis(forward), "the inverse copies at least where the forward half did");
            copied += toffolis(&gates) - toffolis(&copies);
        }
        assert!(copied > 1_000, "{copied}");
    }
}
