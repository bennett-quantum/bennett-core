//! Reversible integer expressions. Every newly computed wire starts in zero.

use std::collections::HashSet;

use bennett_ir::{BinOp, CastOp, Predicate};

use super::adders::{Term, full_add, majority};
use super::bits::{Bit, Circuit, ONE, Word, ZERO, definite};
use super::identity::Identity;
use super::ranges::{product_bits, unsigned_max};
use super::{division, products, shifts};

pub(super) fn binary(circuit: &mut Circuit, op: BinOp, left: &[Bit], right: &[Bit]) -> Option<Word> {
    Some(match op {
        BinOp::Add => add(circuit, left, right.iter().copied(), ZERO),
        BinOp::Sub => add(circuit, left, right.iter().map(|bit| bit.not()), ONE),
        BinOp::And => left.iter().zip(right).map(|(&a, &b)| circuit.and(a, b)).collect(),
        BinOp::Or => left.iter().zip(right).map(|(&a, &b)| circuit.and(a.not(), b.not()).not()).collect(),
        BinOp::Xor => left.iter().zip(right).map(|(&a, &b)| circuit.xor(a, b)).collect(),
        BinOp::Mul => {
            let (word, factor) = match (definite(left), definite(right)) {
                (Some(factor), _) => (right, factor),
                (None, Some(factor)) => (left, factor),
                (None, None) => return Some(products::multiply(circuit, left, right)),
            };
            multiply(circuit, word, factor)
        }
        BinOp::Shl | BinOp::Lshr | BinOp::Ashr => shifts::shift(circuit, op, left, right),
        BinOp::Udiv | BinOp::Sdiv | BinOp::Urem | BinOp::Srem => return None,
    })
}

// The operand proof needs constant folding, without emitting a general product.
pub(super) fn fold_binary(circuit: &mut Circuit, op: BinOp, left: &[Bit], right: &[Bit]) -> Option<Word> {
    if matches!(op, BinOp::Udiv | BinOp::Sdiv | BinOp::Urem | BinOp::Srem) {
        return division::fold(op, left, right);
    }
    if matches!(op, BinOp::Shl | BinOp::Lshr | BinOp::Ashr) && definite(right).is_none() {
        return None;
    }
    if op == BinOp::Mul && definite(left).is_none() && definite(right).is_none() {
        return None;
    }
    binary(circuit, op, left, right)
}

fn add(circuit: &mut Circuit, left: &[Bit], right: impl Iterator<Item = Bit>, carry: Bit) -> Word {
    let pairs = left.iter().copied().zip(right).collect::<Vec<_>>();
    // From the second of a run of equal pairs on (two extended words), the carry and the sum stay the same.
    let repeated = pairs.last().map_or(0, |&(a, b)| {
        pairs.iter().rev().take_while(|(left, right)| left.same_value(a) && right.same_value(b)).count()
    });
    let distinct = pairs.len() - repeated.saturating_sub(2);
    let mut carry = Term::shared(carry);
    let mut word = Word::with_capacity(pairs.len());
    for (index, &(a, b)) in pairs[..distinct].iter().enumerate() {
        let (sum, next) = full_add(circuit, [Term::shared(a), Term::shared(b), carry], index + 1 < distinct);
        word.push(sum.bit);
        if let Some(next) = next {
            carry = next;
        }
    }
    if let Some(&last) = word.last() {
        word.resize(pairs.len(), last);
    }
    word
}

fn multiply(circuit: &mut Circuit, word: &[Bit], factor: u128) -> Word {
    let start = circuit.forward_len();
    let checkpoint = circuit.checkpoint();
    if products::multiply_by_inverse(circuit, word, factor).is_none() {
        return multiply_shifted(circuit, word, factor);
    }

    let cost = |circuit: &Circuit| {
        let scratch_end = circuit.scratch_end()?;
        let toffolis = circuit.forward_gates()[start..].iter().filter(|gate| gate.controls.len() == 2).count();
        Some((toffolis, scratch_end))
    };
    let inverse_cost = cost(circuit);
    circuit.rewind(checkpoint);

    let checkpoint = circuit.checkpoint();
    let shifted = multiply_shifted(circuit, word, factor);
    if let Some((toffolis, scratch)) = inverse_cost
        && cost(circuit).is_none_or(|(old_toffolis, old_scratch)| {
            toffolis <= old_toffolis && scratch <= old_scratch && (toffolis, scratch) != (old_toffolis, old_scratch)
        })
    {
        circuit.rewind(checkpoint);
        return products::multiply_by_inverse(circuit, word, factor).expect("same factor and width");
    }
    shifted
}

fn multiply_shifted(circuit: &mut Circuit, word: &[Bit], mut factor: u128) -> Word {
    let width = product_bits(unsigned_max(word), factor, word.len());
    let mut product = vec![ZERO; width];
    while factor != 0 {
        let shifted = shifts::fixed(BinOp::Shl, &word[..width], u128::from(factor.trailing_zeros()));
        product = add(circuit, &product, shifted.into_iter(), ZERO);
        factor &= factor - 1;
    }
    product.resize(word.len(), ZERO);
    product
}

#[track_caller]
pub(super) fn compare(circuit: &mut Circuit, pred: Predicate, lhs: &[Bit], rhs: &[Bit]) -> Bit {
    if matches!(pred, Predicate::Eq | Predicate::Ne)
        && lhs.iter().zip(rhs).any(|(&left, &right)| left.same_value(right.not()))
    {
        return Bit::Constant(pred == Predicate::Ne);
    }
    let checkpoint = circuit.checkpoint();
    let result = if matches!(pred, Predicate::Eq | Predicate::Ne) {
        let equal = distinct_pairs(lhs.iter().copied().zip(rhs.iter().copied()))
            .into_iter()
            .fold(ONE, |equal, (a, b)| and_same(circuit, equal, a, b));
        if pred == Predicate::Eq { equal } else { equal.not() }
    } else {
        order(circuit, pred, lhs, rhs)
    };
    if let Some(value) = result.literal()
        && circuit.fits()
    {
        circuit.rewind(checkpoint);
        return Bit::Constant(value);
    }
    result
}

// Two words differ first at the highest pair of unequal bits. A pair that comes again further up, as in
// extended words, decides nothing in its lower place.
fn distinct_pairs(pairs: impl DoubleEndedIterator<Item = (Bit, Bit)>) -> Vec<(Bit, Bit)> {
    let mut seen = HashSet::new();
    let mut kept = pairs
        .rev()
        .filter(|(a, b)| {
            let complement = matches!(a.identity(), Identity::Literal(true) | Identity::Source(_, true));
            seen.insert((a.with_flip(complement).identity(), b.with_flip(complement).identity()))
        })
        .collect::<Vec<_>>();
    kept.reverse();
    kept
}

/// `equal AND (a = b)`, with the difference on an operand's own wire while a Toffoli reads it.
fn and_same(circuit: &mut Circuit, equal: Bit, a: Bit, b: Bit) -> Bit {
    if equal.literal().is_some() || a.literal().is_some() || b.literal().is_some() || a.same_value(b) {
        let different = circuit.xor(a, b);
        return circuit.and(equal, different.not());
    }
    // `equal` can itself be a bit of one word that was compared with a constant.
    let on = |bit: Bit| bit.wire().zip(equal.wire()).is_some_and(|((left, _), (right, _))| left == right);
    let (held, other) = if on(b) { (a, b) } else { (b, a) };
    let wire = circuit.fresh();
    circuit.with_difference(held, other, |circuit, different| circuit.xor_into(wire, equal, different.not()));
    circuit.value(wire)
}

fn order(circuit: &mut Circuit, pred: Predicate, lhs: &[Bit], rhs: &[Bit]) -> Bit {
    let (mut lhs, mut rhs) = (lhs, rhs);
    if matches!(pred, Predicate::Ugt | Predicate::Ule | Predicate::Sgt | Predicate::Sle) {
        std::mem::swap(&mut lhs, &mut rhs);
    }
    let signed = matches!(pred, Predicate::Slt | Predicate::Sle | Predicate::Sgt | Predicate::Sge);
    // Complementing the sign bits puts negative numbers before nonnegative numbers.
    let pairs = lhs
        .iter()
        .zip(rhs)
        .enumerate()
        .map(|(index, (&a, &b))| if signed && index + 1 == lhs.len() { (a.not(), b.not()) } else { (a, b) });
    let pairs = distinct_pairs(pairs);
    // Any known difference decides the comparison of its bit and all lower bits.
    let decisive = pairs.iter().rposition(|(a, b)| a.same_value(b.not()));
    let (first, less) = decisive.map_or((0, ZERO), |index| (index + 1, pairs[index].1));
    // Where the bits differ, `b` decides, and otherwise the lower bits do: a borrow.
    let less = pairs[first..].iter().fold(less, |less, &(a, b)| majority(circuit, a.not(), b, less));
    if matches!(pred, Predicate::Ule | Predicate::Uge | Predicate::Sle | Predicate::Sge) { less.not() } else { less }
}

pub(super) fn cast(op: CastOp, mut value: Word, width: usize) -> Word {
    let pad = if op == CastOp::Sext { value[value.len() - 1] } else { ZERO };
    value.resize(width, pad);
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_products_must_improve_toffolis_or_scratch_without_a_trade() {
        let [a, b] = [0, 1].map(Bit::input);
        for (word, factor, (toffolis, scratch, other_gates)) in [
            // Both candidates tie in Toffolis and scratch.
            (vec![b, a, ZERO], 3, (1, 2, 3)),
            // The inverse would save scratch at the cost of a Toffoli.
            (vec![b, a.not(), a, ZERO], 11, (1, 4, 8)),
            // The inverse saves Toffolis and scratch and adds CNOTs and X gates.
            (vec![a, b, a, ZERO, ZERO], 11, (3, 4, 19)),
            // The inverse would use more scratch at the same Toffoli count.
            (vec![a.not(), b, a, ZERO, ONE, ZERO, ZERO], 77, (2, 3, 15)),
        ] {
            let mut circuit = Circuit::new(2);
            let _product = multiply(&mut circuit, &word, factor);
            let native_toffolis = circuit.forward_gates().iter().filter(|gate| gate.controls.len() == 2).count();
            assert_eq!(native_toffolis, toffolis);
            assert_eq!(circuit.scratch_end(), Some(2 + scratch));
            assert_eq!(circuit.forward_len() - native_toffolis, other_gates);
        }
    }

    #[test]
    fn or_uses_one_toffoli_per_distinct_bit_pair() {
        use crate::apply::gadget_tests::check;

        for width in [1, 4, 8, 64, 128] {
            let input = |start| (start..start + width as u64).map(Bit::input).collect::<Word>();
            let mut circuit = Circuit::new(2 * width as u64);
            let result = binary(&mut circuit, BinOp::Or, &input(0), &input(width as u64)).expect("or");
            let block = circuit.finish(0, "or").expect("valid gadget wires");
            check(&block, &result, &[(width, 1), (width, 1 << (width - 1))], 1 | 1 << (width - 1), width);
        }
    }

    #[test]
    fn proved_comparisons_skip_the_unneeded_low_bits() {
        let mut left = (0..127).map(Bit::input).collect::<Word>();
        left.push(ONE);
        let right = [ZERO; 128];
        for (predicate, expected) in [
            (Predicate::Eq, false),
            (Predicate::Ne, true),
            (Predicate::Ult, false),
            (Predicate::Uge, true),
            (Predicate::Slt, true),
            (Predicate::Sge, false),
        ] {
            let mut circuit = Circuit::new(127);
            assert_eq!(compare(&mut circuit, predicate, &left, &right).literal(), Some(expected));
            assert_eq!(circuit.forward_len(), 0, "{predicate:?}");
            assert_eq!(circuit.scratch_end(), Some(127));
        }
    }

    #[test]
    fn fixed_products_keep_proved_high_bits_zero() {
        let mut circuit = Circuit::new(4);
        let mut input = (0..4).map(Bit::input).collect::<Word>();
        input.resize(128, ZERO);
        let product = multiply(&mut circuit, &input, 11);
        // 15 * 11 is 165. The high 120 bits are definite even though the
        // arithmetic instruction and its result are both 128 bits wide.
        assert!(crate::apply::identity::same_word(&product[8..], &[ZERO; 120]));
        assert!(!product[7].is_zero());
        assert_eq!(product_bits(1 << 127, 2, 128), 128);
    }

    #[test]
    fn exact_pointer_difference_uses_one_borrow_per_bit() {
        use super::super::bits::constant;
        use crate::apply::gadget_tests::check;

        let width = 64;
        let input = (0..width as u64).map(Bit::input).collect::<Word>();
        let shifted = shifts::fixed(BinOp::Ashr, &input, 3);
        let inverse = constant(u128::from(u64::MAX / 3 * 2 + 1), width);
        for (lhs, rhs) in [(&shifted, &inverse), (&inverse, &shifted)] {
            let mut circuit = Circuit::new(width as u64);
            let quotient = binary(&mut circuit, BinOp::Mul, lhs, rhs).expect("fixed product");
            let block = circuit.finish(0, "pointer difference divided by element size").expect("valid gadget");
            for expected in [i64::MIN / 24, -127, -1, 0, 1, 127, i64::MAX / 24] {
                let dividend = u128::from((expected * 24).cast_unsigned());
                check(&block, &quotient, &[(width, dividend)], u128::from(expected.cast_unsigned()), 62);
            }
        }
    }
}
