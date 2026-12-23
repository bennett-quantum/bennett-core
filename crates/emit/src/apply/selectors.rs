//! Address and switch values allowed by proved bits and shared qubits.

use std::collections::{BTreeMap, btree_map::Entry};

use super::bits::{Bit, Circuit, ONE, Word};
use super::identity::Identity;

pub(super) struct Selector {
    fixed: u128,
    mask: u128,
    aliases: Vec<(usize, usize, bool)>,
    distinct_sources: usize,
}

impl Selector {
    pub(super) fn new(selector: &[Bit]) -> Self {
        let mut fixed = 0;
        let mut mask = 0;
        let mut first_use = BTreeMap::new();
        let mut aliases = Vec::new();
        for (index, &bit) in selector.iter().enumerate() {
            match bit.identity() {
                Identity::Literal(value) => {
                    mask |= 1u128 << index;
                    fixed |= u128::from(value) << index;
                }
                Identity::Source(source, inverted) => match first_use.entry(source) {
                    Entry::Vacant(entry) => {
                        entry.insert((index, inverted));
                    }
                    Entry::Occupied(entry) => {
                        let &(first, first_inverted) = entry.get();
                        aliases.push((index, first, inverted != first_inverted));
                    }
                },
            }
        }
        Self { fixed, mask, aliases, distinct_sources: first_use.len() }
    }

    pub(super) fn allows(&self, value: u128) -> bool {
        value & self.mask == self.fixed
            && self.aliases.iter().all(|&(index, first, inverted)| {
                let different = (value >> index ^ value >> first) & 1 != 0;
                different == inverted
            })
    }

    // Each compatible value describes one assignment to the distinct sources.
    // The caller supplies the count of distinct compatible values.
    pub(super) fn covered_by(&self, count: usize) -> bool {
        1usize.checked_shl(self.distinct_sources as u32) == Some(count)
    }
}

/// Match the marked candidates in address order, assuming the address is in the
/// sorted, distinct candidate set. Unmarked candidates count towards the partition.
pub(super) fn load_matches(circuit: &mut Circuit, address: &[Bit], candidates: &[(u64, bool)]) -> Word {
    debug_assert!(candidates.windows(2).all(|pair| pair[0].0 < pair[1].0));
    let mut matches = Vec::new();
    if candidates.iter().any(|&(_, wanted)| wanted) {
        split_matches(circuit, address, candidates, ONE, &mut matches);
    }
    matches
}

fn split_matches(circuit: &mut Circuit, address: &[Bit], candidates: &[(u64, bool)], parent: Bit, matches: &mut Word) {
    if let [_] = candidates {
        matches.push(parent);
        return;
    }
    // At this node the shared high bits hold by membership. Split on the
    // highest bit where the first and last candidates differ.
    let position = (candidates[0].0 ^ candidates[candidates.len() - 1].0).ilog2() as usize;
    let pivot = candidates.partition_point(|&(candidate, _)| candidate >> position & 1 == 0);
    let (low, high) = candidates.split_at(pivot);
    let bit = address[position];
    match (low.iter().any(|&(_, wanted)| wanted), high.iter().any(|&(_, wanted)| wanted)) {
        (true, true) => {
            let low_match = circuit.and(parent, bit.not());
            let high_match = circuit.xor(parent, low_match);
            split_matches(circuit, address, low, low_match, matches);
            split_matches(circuit, address, high, high_match, matches);
        }
        (true, false) => {
            let low_match = circuit.and(parent, bit.not());
            split_matches(circuit, address, low, low_match, matches);
        }
        (false, true) => {
            let high_match = circuit.and(parent, bit);
            split_matches(circuit, address, high, high_match, matches);
        }
        (false, false) => unreachable!("a visited subtree has a marked candidate"),
    }
}

#[cfg(test)]
mod tests {
    use rand::{Rng, SeedableRng};
    use rand_chacha::ChaCha8Rng;

    use super::*;
    use crate::apply::bits::ZERO;
    use crate::apply::gadget_tests::run;

    fn check_matches(width: usize, candidates: &[(u64, bool)], toffolis: usize, scratch: u64) {
        let inputs = width as u64;
        let mut address = (0..inputs).map(Bit::input).collect::<Word>();
        address.extend([ONE, ZERO]);
        let base = 1 << width;
        let candidates: Vec<_> = candidates.iter().map(|&(value, wanted)| (base + value, wanted)).collect();
        let valid = Bit::input(inputs);
        let mut circuit = Circuit::new(inputs + 1);
        let result = load_matches(&mut circuit, &address, &candidates);
        assert_eq!(circuit.scratch_end(), Some(inputs + 1 + scratch));
        assert_eq!(circuit.forward_gates().iter().filter(|gate| gate.controls.len() == 2).count(), toffolis);
        // Model the success guard supplied by the load. Invalid addresses must
        // have no observable match, even if they follow a candidate's path.
        let result: Word = result.into_iter().map(|matched| circuit.and(valid, matched)).collect();
        let block = circuit.finish(0, "load candidate matches").expect("valid gadget");
        let expected_inputs: Vec<_> =
            candidates.iter().filter_map(|&(value, wanted)| wanted.then_some(value)).collect();
        for value in 0..base {
            let valid = candidates.binary_search_by_key(&(base + value), |&(value, _)| value).is_ok();
            let (found, _) = run(&block, &result, &[(width, u128::from(value)), (1, u128::from(valid))]);
            let expected = expected_inputs.iter().position(|&input| input == base + value);
            assert_eq!(found, expected.map_or(0, |index| 1 << index));
        }
    }

    #[test]
    fn sparse_candidate_sets_need_one_toffoli_per_nonroot_fork() {
        let mut rng = ChaCha8Rng::seed_from_u64(17);
        for width in 1..=6 {
            for _ in 0..16 {
                let candidates: Vec<_> = (0..1 << width).filter(|_| rng.random()).map(|value| (value, true)).collect();
                let toffolis = candidates.len().saturating_sub(2);
                check_matches(width, &candidates, toffolis, 2 * toffolis as u64);
            }
        }
    }

    #[test]
    fn default_candidates_preserve_the_partition_without_needing_match_wires() {
        let candidates: Vec<_> = (0..8).map(|value| (value, matches!(value, 1 | 6))).collect();
        check_matches(3, &candidates, 4, 4);
        check_matches(3, &[(1, false), (2, true)], 0, 0);
        check_matches(3, &[(1, false), (2, false)], 0, 0);
        check_matches(3, &[(1, true)], 0, 0);
    }
}
