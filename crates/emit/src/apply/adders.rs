//! Sums and majorities of three bits, with one Toffoli for each carry.

use super::bits::{Bit, Circuit, distinct_terms};

/// A bit of a sum under construction.
#[derive(Clone, Copy)]
pub(super) struct Term {
    pub(super) bit: Bit,
    /// Nothing else reads the bit's wire, so a later sum may take its place.
    spare: bool,
}

impl Term {
    pub(super) fn shared(bit: Bit) -> Self {
        Self { bit, spare: false }
    }

    /// The AND of two bits, spare if it needed a wire of its own.
    pub(super) fn and(circuit: &mut Circuit, left: Bit, right: Bit) -> Self {
        let bit = circuit.and(left, right);
        Self { bit, spare: bit.literal().is_none() && !bit.same_value(left) && !bit.same_value(right) }
    }
}

/// The value at least two of three bits have.
pub(super) fn majority(circuit: &mut Circuit, a: Bit, b: Bit, c: Bit) -> Bit {
    carry(circuit, a, b, c).bit
}

fn carry(circuit: &mut Circuit, a: Bit, b: Bit, c: Bit) -> Term {
    // Two equal bits decide, and two opposite bits leave the decision to the third.
    for [x, y, z] in [[a, b, c], [a, c, b], [b, c, a]] {
        if x.same_value(y) {
            return Term::shared(x);
        }
        if x.same_value(y.not()) {
            return Term::shared(z);
        }
    }
    for [x, y, z] in [[a, b, c], [b, c, a], [c, a, b]] {
        match x.literal() {
            Some(false) => return Term::and(circuit, y, z),
            Some(true) => {
                let neither = Term::and(circuit, y.not(), z.not());
                return Term { bit: neither.bit.not(), ..neither };
            }
            None => {}
        }
    }
    // `a XOR (a XOR b) AND (a XOR c)`, with both differences on the operands' own wires meanwhile.
    let wire = circuit.fresh();
    circuit.with_difference(b, a, |circuit, with_b| {
        circuit.with_difference(c, a, |circuit, with_c| {
            circuit.xor_into(wire, with_b, with_c);
        });
    });
    let product = circuit.value(wire);
    Term { bit: circuit.xor_onto(product, &[a]), spare: true }
}

/// The sum of three bits, on the wire of a spare one if there is any, and their carry if it is `wanted`.
pub(super) fn full_add(circuit: &mut Circuit, terms: [Term; 3], wanted: bool) -> (Term, Option<Term>) {
    let [a, b, c] = terms.map(|term| term.bit);
    let mut carry = wanted.then(|| carry(circuit, a, b, c));
    let (left, inverted) = distinct_terms(&[a, b, c]);
    let spare = |bit: Bit| terms.iter().any(|term| term.spare && term.bit.wire() == bit.wire());
    let mut sum = match left.as_slice() {
        [] => Term::shared(Bit::Constant(false)),
        &[bit] => Term { bit, spare: spare(bit) },
        left => {
            // With two terms left or more, no operand passed through as the carry.
            let held = left.iter().position(|&bit| spare(bit));
            let bit = if let Some(held) = held {
                let mut others = left.to_vec();
                let held = others.remove(held);
                circuit.xor_onto(held, &others)
            } else {
                let wire = circuit.fresh();
                circuit.xor_onto(circuit.value(wire), left)
            };
            Term { bit, spare: true }
        }
    };
    sum.bit = sum.bit.with_flip(inverted);
    if let Some(carry) = &mut carry
        && let (Some((left, _)), Some((right, _))) = (sum.bit.wire(), carry.bit.wire())
        && left == right
    {
        sum.spare = false;
        carry.spare = false;
    }
    (sum, carry)
}

#[cfg(test)]
mod tests {
    use bennett_ir::{BinOp, Predicate};

    use super::*;
    use crate::apply::arithmetic::{binary, compare};
    use crate::apply::bits::{ONE, Word, ZERO, constant};
    use crate::apply::gadget_tests::{check, run};

    fn inputs(range: std::ops::Range<u64>) -> Word {
        range.map(Bit::input).collect()
    }

    // The bit `kind` names: a constant, or one of the three inputs, plain or complemented.
    fn choose(kind: usize) -> Bit {
        if kind < 2 { Bit::Constant(kind == 1) } else { Bit::input(kind as u64 / 2 - 1).with_flip(kind % 2 == 1) }
    }

    fn value(kind: usize, values: u128) -> u128 {
        if kind < 2 { kind as u128 } else { values >> (kind / 2 - 1) & 1 ^ (kind % 2) as u128 }
    }

    #[test]
    fn a_full_adder_takes_one_toffoli_whatever_its_bits_share() {
        for kinds in 0..512 {
            let kinds = [kinds >> 6, kinds >> 3 & 7, kinds & 7];
            let mut circuit = Circuit::new(3);
            let (sum, carry) = full_add(&mut circuit, kinds.map(|kind| Term::shared(choose(kind))), true);
            let result = vec![sum.bit, carry.expect("a wanted carry").bit];
            let [a, b, c] = kinds.map(|kind| kind / 2);
            let toffolis = usize::from(a != b && a != c && b != c);
            let block = circuit.finish(0, "full adder").expect("valid gadget wires");
            for values in 0..8 {
                let expected = kinds.iter().map(|&kind| value(kind, values)).sum();
                check(&block, &result, &[(3, values)], expected, toffolis);
            }
        }
    }

    #[test]
    fn a_sum_takes_the_wire_of_a_spare_bit_only() {
        let mut circuit = Circuit::new(3);
        let [a, b, c] = [0, 1, 2].map(Bit::input);
        let product = Term::and(&mut circuit, a, b);
        assert!(!Term::and(&mut circuit, a, a).spare && !Term::and(&mut circuit, a, ONE).spare);
        assert!(!Term::and(&mut circuit, a, a.not()).spare && !Term::and(&mut circuit, ONE, a).spare);
        let before = circuit.scratch_end();
        let (sum, carry) = full_add(&mut circuit, [Term::shared(c), product, Term::shared(ZERO)], false);
        assert!(carry.is_none() && sum.spare);
        assert_eq!((sum.bit.wire(), circuit.scratch_end()), (product.bit.wire(), before));
        // A carry that is the third bit itself shares its wire with the sum.
        let (sum, carry) = full_add(&mut circuit, [Term::shared(a), Term::shared(a.not()), sum], true);
        let carry = carry.expect("a wanted carry");
        assert!(!sum.spare && !carry.spare);
        assert_eq!(sum.bit.wire().map(|(wire, _)| wire), carry.bit.wire().map(|(wire, _)| wire));
    }

    #[test]
    fn sums_and_comparisons_take_their_least_toffolis() {
        for width in [1, 2, 3, 4, 64, 128] {
            let mask = u128::MAX >> (128 - width);
            let (left, right) = (inputs(0..width as u64), inputs(width as u64..2 * width as u64));
            let samples: Vec<(u128, u128)> = if width <= 4 {
                (0..=mask).flat_map(|x| (0..=mask).map(move |y| (x, y))).collect()
            } else {
                [(0, 0), (mask, mask), (mask, 0), (0, mask), (mask, 1), (1 << (width - 1), mask >> 1)].to_vec()
            };
            for op in [BinOp::Add, BinOp::Sub] {
                let mut circuit = Circuit::new(2 * width as u64);
                let result = binary(&mut circuit, op, &left, &right).expect("a sum");
                assert_eq!(circuit.peak_scratch(), Some(width as u64), "one wire for each bit of the sum");
                let block = circuit.finish(0, "sum").expect("valid gadget wires");
                for &(x, y) in &samples {
                    let sum = if op == BinOp::Add { x.wrapping_add(y) } else { x.wrapping_sub(y) };
                    check(&block, &result, &[(width, x), (width, y)], sum & mask, width - 1);
                }
            }
            for pred in [Predicate::Eq, Predicate::Ne, Predicate::Ult, Predicate::Uge, Predicate::Slt, Predicate::Sle] {
                let mut circuit = Circuit::new(2 * width as u64);
                let result = vec![compare(&mut circuit, pred, &left, &right)];
                assert_eq!(circuit.peak_scratch(), Some(width as u64), "one wire for each bit compared");
                let block = circuit.finish(0, "comparison").expect("valid gadget wires");
                let toffolis = if matches!(pred, Predicate::Eq | Predicate::Ne) { width - 1 } else { width };
                let signed = |value: u128| (value << (128 - width)).cast_signed();
                for &(x, y) in &samples {
                    let holds = match pred {
                        Predicate::Eq => x == y,
                        Predicate::Ne => x != y,
                        Predicate::Ult => x < y,
                        Predicate::Uge => x >= y,
                        Predicate::Slt => signed(x) < signed(y),
                        Predicate::Sle => signed(x) <= signed(y),
                        Predicate::Ugt | Predicate::Ule | Predicate::Sgt | Predicate::Sge => unreachable!("not listed"),
                    };
                    // A comparison leaves its carries to the inverse of the whole circuit.
                    let found = run(&block, &result, &[(width, x), (width, y)]);
                    assert_eq!(found, (u128::from(holds), toffolis), "{pred:?} i{width} {x} {y}");
                }
            }
        }
    }

    #[test]
    fn extended_words_repeat_neither_carries_nor_comparisons() {
        let extended = |start: u64| {
            let mut word = inputs(start..start + 3);
            word.resize(16, word[2]);
            word
        };
        let (left, right) = (extended(0), extended(3));
        let extend = |value: u128| if value & 4 != 0 { value | 0xfff8 } else { value };
        for x in 0..8 {
            for y in 0..8 {
                let mut circuit = Circuit::new(6);
                let result = binary(&mut circuit, BinOp::Add, &left, &right).expect("a sum");
                assert_eq!(circuit.peak_scratch(), Some(4));
                let block = circuit.finish(0, "extended sum").expect("valid gadget wires");
                check(&block, &result, &[(3, x), (3, y)], (extend(x) + extend(y)) & 0xffff, 3);
                // The signed order complements the top pair, which still repeats the lower ones.
                for (pred, toffolis) in [(Predicate::Eq, 2), (Predicate::Slt, 3), (Predicate::Ult, 3)] {
                    let mut circuit = Circuit::new(6);
                    let result = vec![compare(&mut circuit, pred, &left, &right)];
                    let block = circuit.finish(0, "extended comparison").expect("valid gadget wires");
                    let holds = if pred == Predicate::Eq {
                        x == y
                    } else if pred == Predicate::Slt {
                        (x ^ 4) < (y ^ 4)
                    } else {
                        extend(x) < extend(y)
                    };
                    assert_eq!(run(&block, &result, &[(3, x), (3, y)]), (u128::from(holds), toffolis));
                }
            }
        }
    }

    #[test]
    fn an_equality_may_follow_from_a_bit_compared_with_a_constant() {
        // The second pair holds its difference beside the wire that already carries the first pair's result.
        let left = [Bit::input(0), Bit::input(1), Bit::input(0)];
        let right = [ONE, Bit::input(0), Bit::input(2)];
        let mut circuit = Circuit::new(3);
        let result = vec![compare(&mut circuit, Predicate::Eq, &left, &right)];
        let block = circuit.finish(0, "equality").expect("valid gadget wires");
        for values in 0..8u128 {
            assert_eq!(run(&block, &result, &[(3, values)]).0, u128::from(values == 7));
        }
        assert!(compare(&mut Circuit::new(3), Predicate::Eq, &constant(5, 3), &constant(5, 3)).is_one());
    }
}
