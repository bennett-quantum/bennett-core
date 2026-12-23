//! Compare completed circuits before selecting a newly eligible lowering.

use std::cmp::Ordering;

use bennett_exec::GateOp;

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
    let [new_one, new_two, new_toffoli, new_depth, new_scratch] = resources(proposed, &[], proposed_forward);
    let [old_one, old_two, old_toffoli, old_depth, old_scratch] = resources(ordinary, &[], ordinary_forward);
    let volume = |toffolis, scratch| toffolis * (u128::from(ordinary.interface()) + scratch);
    match (new_toffoli.cmp(&old_toffoli), new_scratch.cmp(&old_scratch)) {
        (Ordering::Equal, Ordering::Equal) => new_one + new_two < old_one + old_two && new_depth <= old_depth,
        (Ordering::Less, Ordering::Greater) | (Ordering::Greater, Ordering::Less) => {
            volume(new_toffoli, new_scratch) < volume(old_toffoli, old_scratch)
        }
        (toffolis, scratch) => toffolis.is_le() && scratch.is_le(),
    }
}
