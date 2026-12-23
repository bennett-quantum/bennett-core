//! Compare completed circuits before selecting a newly eligible lowering.

use std::cmp::Ordering;

use bennett_exec::{GateOp, Wire};

use crate::count::isolated_gate_counts;

use super::bits::Circuit;
use super::modular_work::Work;

pub(super) fn cheaper(
    proposed: &Circuit,
    prefix: &[GateOp],
    proposed_forward: usize,
    ordinary: &Circuit,
    ordinary_forward: usize,
    work: &mut Work,
) -> bool {
    let visits =
        prefix.len() * 2 + proposed.forward_len() + proposed_forward + ordinary.forward_len() + ordinary_forward;
    if work.charge(visits).is_none() {
        return false;
    }
    let ordinary = resources(ordinary, &[], ordinary_forward);
    let proposed = resources(proposed, prefix, proposed_forward);
    proposed != ordinary && proposed.into_iter().zip(ordinary).all(|(new, old)| new <= old)
}

fn resources(circuit: &Circuit, prefix: &[GateOp], forward: usize) -> [u128; 5] {
    let gates = circuit.forward_gates();
    let execution = prefix.iter().chain(gates).chain(gates[..forward].iter().rev()).chain(prefix.iter().rev());
    let count = isolated_gate_counts(execution);
    let scratch = circuit.peak_scratch().expect("costs are compared only for fitting circuits");
    [count.one_qubit, count.two_qubit, count.toffoli, count.depth, u128::from(scratch)]
}

/// Count both complete schedules against the same allowance. Prefer a reduction
/// in Toffolis and scratch; those are the resources tracked by the modular
/// construction's cost tests. For ties, require a reduction in gate count and
/// no increase in depth.
///
/// If one has fewer Toffolis and the other fewer qubits, prefer the smaller product of Toffolis and peak
/// qubits, the space-time measure of `docs/design/emitter.md`, "In-place modular multiplication".
pub(super) fn cheaper_modular(
    proposed: &Circuit,
    proposed_forward: usize,
    ordinary: &Circuit,
    ordinary_forward: usize,
    work: &mut Work,
) -> bool {
    let visits = proposed.forward_len() + proposed_forward + ordinary.forward_len() + ordinary_forward;
    if work.charge(visits).is_none() {
        return false;
    }
    let proposed = resources(proposed, &[], proposed_forward);
    wins_in_place(proposed, resources(ordinary, &[], ordinary_forward), ordinary.interface())
}

fn wins_in_place(proposed: [u128; 5], ordinary: [u128; 5], interface: Wire) -> bool {
    let [new_one, new_two, new_toffoli, new_depth, new_scratch] = proposed;
    let [old_one, old_two, old_toffoli, old_depth, old_scratch] = ordinary;
    if [new_toffoli, new_scratch] == [old_toffoli, old_scratch] {
        return new_one + new_two < old_one + old_two && new_depth <= old_depth;
    }
    smaller_volume([new_toffoli, new_scratch], [old_toffoli, old_scratch], interface)
}

/// Whether a circuit of the `new` Toffolis and scratch is no dearer than one of the `old`, with `interface` wires
/// besides scratch in both. If one has fewer Toffolis and the other fewer qubits, the smaller product of Toffolis
/// and peak qubits decides, the space-time measure of `docs/design/emitter.md`, "In-place modular multiplication".
pub(super) fn smaller_volume(new: [u128; 2], old: [u128; 2], interface: Wire) -> bool {
    match (new[0].cmp(&old[0]), new[1].cmp(&old[1])) {
        (Ordering::Less, Ordering::Greater) | (Ordering::Greater, Ordering::Less) => {
            let volume = |[toffolis, scratch]: [u128; 2]| toffolis * (u128::from(interface) + scratch);
            volume(new) < volume(old)
        }
        (toffolis, scratch) => toffolis.is_le() && scratch.is_le(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trade_of_toffolis_for_qubits_is_settled_by_their_product() {
        let circuit = |toffolis, scratch| [0, 0, toffolis, 0, scratch];
        // Shor for 15 in place and with control gates, 21 wires of interface.
        assert!(wins_in_place(circuit(1552, 16), circuit(1210, 495), 21));
        assert!(!wins_in_place(circuit(1210, 495), circuit(1552, 16), 21));
        // The interface counts: 10 x 12 against 6 x 20, then 10 x 13 against 6 x 21 and 10 x 11 against 6 x 19.
        assert!(!wins_in_place(circuit(10, 2), circuit(6, 10), 10));
        assert!(!wins_in_place(circuit(10, 2), circuit(6, 10), 11));
        assert!(wins_in_place(circuit(10, 2), circuit(6, 10), 9));
    }

    #[test]
    fn the_product_counts_the_wires_before_the_scratch_wires() {
        let circuit = |start, wires, toffolis| {
            let mut circuit = Circuit::new(start);
            let wires: Vec<_> = (0..wires).map(|_| circuit.fresh()).collect();
            for _ in 0..toffolis {
                let [left, right] = [0, 1].map(|wire| circuit.value(wire));
                circuit.xor_into(wires[0], left, right);
            }
            circuit
        };
        // 10 Toffolis on 2 scratch wires against 6 on 10.
        for (start, wins) in [(9, true), (11, false)] {
            let [proposed, ordinary] = [circuit(start, 2, 5), circuit(start, 10, 3)];
            assert_eq!(cheaper_modular(&proposed, 5, &ordinary, 3, &mut Work::with_limit(1_000)), wins, "{start}");
        }
    }

    #[test]
    fn a_circuit_no_worse_in_both_wins_and_a_tie_needs_fewer_gates() {
        for (proposed, wins) in [
            ([9, 9, 4, 9, 5], true),
            ([9, 9, 5, 9, 4], true),
            ([0, 0, 6, 0, 5], false),
            ([0, 0, 5, 0, 6], false),
            ([1, 1, 5, 3, 5], true),
            ([1, 2, 5, 3, 5], false),
            ([1, 1, 5, 4, 5], false),
        ] {
            assert_eq!(wins_in_place(proposed, [1, 2, 5, 3, 5], 1), wins, "{proposed:?}");
        }
    }
}
