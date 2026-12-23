//! Truncated integer products and constant multiplication.

use super::adders::{Term, full_add};
use super::bits::{Bit, Circuit, Word, ZERO};
use super::ranges::{product_bits, unsigned_max};

pub(super) fn multiply(circuit: &mut Circuit, left: &[Bit], right: &[Bit]) -> Word {
    let left_max = unsigned_max(left);
    let right_max = unsigned_max(right);
    let width = product_bits(left_max, right_max, left.len());
    let mut result = circuit.clean_word(width, |circuit| {
        let mut columns = vec![Vec::new(); width];
        for (i, &a) in left.iter().take(width).enumerate() {
            for (j, &b) in right.iter().take(width - i).enumerate() {
                if !a.is_zero() && !b.is_zero() {
                    columns[i + j].push(Term::and(circuit, a, b));
                }
            }
        }

        let mut word = Vec::with_capacity(width);
        for index in 0..width {
            let (current, rest) = columns[index..].split_at_mut(1);
            let column = &mut current[0];
            let mut next = rest.first_mut();
            while column.len() >= 2 {
                let a = column.pop().expect("two bits remain");
                let b = column.pop().expect("two bits remain");
                let c = column.pop().unwrap_or(Term::shared(ZERO));
                let (sum, carry) = full_add(circuit, [a, b, c], next.is_some());
                column.push(sum);
                if let (Some(higher), Some(carry)) = (&mut next, carry) {
                    higher.push(carry);
                }
            }
            word.push(column.pop().map_or(ZERO, |sum| sum.bit));
        }
        word
    });
    result.resize(left.len(), ZERO);
    result
}

/// Multiplies by a constant that is the inverse of `1 + 2^distance` at this word width.
pub(super) fn multiply_by_inverse(circuit: &mut Circuit, word: &[Bit], factor: u128) -> Option<Word> {
    let distance = factor.wrapping_sub(1).trailing_zeros() as usize;
    if distance == 0 || distance >= word.len() {
        return None;
    }
    let mask = u128::MAX >> (u128::BITS as usize - word.len());
    if factor.wrapping_add(factor << distance) & mask != 1 {
        return None;
    }

    // Let q = factor * x. The equation q = x - (q << distance) lets us read
    // each shifted bit before producing the current quotient bit and borrow.
    let width = product_bits(unsigned_max(word), factor, word.len());
    let mut product = word[..distance.min(width)].to_vec();
    let mut borrow = Term::shared(ZERO);
    for (index, &input) in word.iter().enumerate().take(width).skip(distance) {
        let shifted = product[index - distance];
        let terms = [Term::shared(input.not()), Term::shared(shifted), borrow];
        let (sum, carry) = full_add(circuit, terms, index + 1 < width);
        product.push(sum.bit.not());
        if let Some(carry) = carry {
            borrow = carry;
        }
    }
    product.resize(word.len(), ZERO);
    Some(product)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apply::gadget_tests::check;

    #[test]
    fn inverse_products_match_wrapping_multiplication() {
        for (width, factor) in [(8, 171u128), (8, 205), (8, 57), (8, 129), (128, u128::MAX / 3 * 2 + 1)] {
            let input = (0..width as u64).map(Bit::input).collect::<Word>();
            let mut circuit = Circuit::new(width as u64);
            let result = multiply_by_inverse(&mut circuit, &input, factor).expect("inverse of one plus a power of two");
            let block = circuit.finish(0, "fixed inverse product").expect("valid gadget wires");
            let mask = u128::MAX >> (128 - width);
            let distance = factor.wrapping_sub(1).trailing_zeros() as usize;
            let toffolis = width - distance - 1;
            assert_eq!(
                block.ops().first(),
                Some(&bennett_exec::BlockOp::Allocate(width as u64..(2 * width - distance) as u64))
            );
            for value in (0..=mask.min(255)).chain([mask, mask >> 1, (mask >> 1) + 1]) {
                check(&block, &result, &[(width, value)], value.wrapping_mul(factor) & mask, toffolis);
            }
        }
    }

    #[test]
    fn inverse_products_reject_other_constants() {
        let input = (0..128).map(Bit::input).collect::<Word>();
        let mut circuit = Circuit::new(128);
        for factor in [0, 1, 2, 7] {
            assert!(multiply_by_inverse(&mut circuit, &input, factor).is_none());
            assert_eq!(circuit.forward_len(), 0);
        }
    }

    // Independent column-height recurrence for disjoint, fully variable inputs.
    fn expected_toffolis(left: usize, right: usize, width: usize) -> usize {
        let mut incoming = 0;
        let mut count = 0;
        for column in 0..width {
            let partial = (column + 1).min(left).saturating_sub((column + 1).saturating_sub(right));
            count += partial;
            let height = partial + incoming;
            let full = height.saturating_sub(1) / 2;
            let half = usize::from(height != 0 && height.is_multiple_of(2));
            if column + 1 < width {
                count += full + half;
            }
            incoming = full + half;
        }
        2 * count
    }

    #[test]
    fn product_counts_and_clears_its_work_wires() {
        for (left, right, width) in [(1, 1, 2), (4, 4, 4), (4, 4, 8), (6, 3, 9), (6, 6, 12), (8, 8, 16), (64, 64, 128)]
        {
            let args = (left + right) as u64;
            let input = |start: u64, n| {
                (start..start + n as u64).map(Bit::input).chain(std::iter::repeat(ZERO)).take(width).collect::<Word>()
            };
            let mut circuit = Circuit::new(args);
            let result = multiply(&mut circuit, &input(0, left), &input(left as u64, right));
            let block = circuit.finish(0, "product").expect("valid gadget wires");
            let x = (1u128 << left) - 1;
            let y = (1u128 << right) - 1;
            let expected = (x * y) & (u128::MAX >> (128 - width));
            check(&block, &result, &[(left, x), (right, y)], expected, expected_toffolis(left, right, width));
        }
    }
}
