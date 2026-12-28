//! Products: digit by digit for short numbers, Karatsuba's method for longer ones, and the transform above that.
//!
//! From Sorrel, crates/sorrel-int/src/digits/multiply.rs (Alexios Angel, 2026, LGPL-3.0-or-later).

use crate::add_rows;
use crate::basic::{add, add_to, difference, multiply_digit, shift_left_in, subtract_from};
use crate::convolution::{Factor, multiply_digits};
use crate::switch::{KARATSUBA, SQUARE_KARATSUBA, SQUARE_TRANSFORM, TRANSFORM};
use plimsoll_base::{Limits, Result};

/// `a * b` into `out`, which has room for the digits of both.
pub fn multiply(out: &mut [u64], a: &[u64], b: &[u64], limits: &Limits) -> Result<()> {
    let (a, b) = if a.len() < b.len() { (b, a) } else { (a, b) };
    if b.len() < KARATSUBA {
        by_digits(out, a, b);
        return Ok(());
    }
    // Powers of ten and short numbers with many digits end in zeros.
    let zeros = |x: &[u64]| x.iter().take_while(|&&digit| digit == 0).count();
    let (a_zeros, b_zeros) = (zeros(a), zeros(b));
    if a_zeros + b_zeros > 0 {
        let (low, out) = out.split_at_mut(a_zeros + b_zeros);
        low.fill(0);
        return multiply(out, &a[a_zeros..], &b[b_zeros..], limits);
    }
    // The time for the transform depends on both lengths together, so it pays earlier if one of them is long.
    let is_long = b.len() >= TRANSFORM || (2 * b.len() >= TRANSFORM && a.len() >= 4 * b.len());
    let mut size = b.len();
    if is_long {
        if a.len() <= 16 * b.len() {
            return multiply_digits(out, a, b, limits);
        }
        size *= 8;
    }
    // Two of a kind are done as they are. A long number is cut into pieces.
    if a.len() == b.len() {
        balanced(out, a, Some(b), &mut limits.zeros(scratch(a.len()))?);
        return Ok(());
    }
    out.fill(0);
    let mut product = limits.zeros(size + b.len())?;
    for (i, piece) in a.chunks(size).enumerate() {
        limits.check()?;
        let product = &mut product[..piece.len() + b.len()];
        multiply(product, piece, b, limits)?;
        add_to(&mut out[i * size..], product);
    }
    Ok(())
}

/// `a * a` into `out`, which has room for twice the digits.
pub fn square(out: &mut [u64], a: &[u64], limits: &Limits) -> Result<()> {
    if a.len() < SQUARE_KARATSUBA {
        square_by_digits(out, a);
    } else if a.len() < SQUARE_TRANSFORM {
        balanced(out, a, None, &mut limits.zeros(scratch(a.len()))?);
    } else {
        multiply_digits(out, a, a, limits)?;
    }
    Ok(())
}

/// Subtracts `a * b` from `x`, if what is left is known to be a number of at most `count` digits, and not negative.
/// That takes less time than the whole product. `a` and `b` may not be longer than `count` either.
pub(crate) fn subtract_product(
    x: &mut [u64],
    (a, b): (&[u64], &[u64]),
    count: usize,
    limits: &Limits,
) -> Result<()> {
    if a.len().min(b.len()) >= TRANSFORM {
        return Factor::new(b, count, limits)?.subtract_product(x, a);
    }
    let mut product = limits.zeros(a.len() + b.len())?;
    multiply(&mut product, a, b, limits)?;
    subtract_from(x, &product);
    Ok(())
}

/// Digit by digit. `b` is not longer than `a`.
fn by_digits(out: &mut [u64], a: &[u64], b: &[u64]) {
    if let &[digit] = b {
        out[a.len()] = multiply_digit(out, a, digit, 0);
        return;
    }
    out[..a.len()].fill(0);
    add_rows(out, a, b);
}

/// The products of different digits come up twice, so they are computed once and doubled.
///
/// Row i would have the products of digit i with all that follow, so each row would have another length, and the
/// processor would guess the end of each loop wrong. Eight rows at a time have the same length up to a triangle,
/// whose size is known at compile time.
fn square_by_digits(out: &mut [u64], a: &[u64]) {
    let n = a.len();
    #[cfg(all(target_arch = "x86_64", target_feature = "adx", target_feature = "bmi2"))]
    if n >= 4 {
        return crate::square_x86::square_rows(out, a);
    }
    out.fill(0);
    for (start, block) in (0..n).step_by(8).zip(a.chunks(8)) {
        // Rows only get higher, so the digit above each one is still 0.
        let rest = &a[start + block.len()..];
        if !rest.is_empty() {
            add_rows(&mut out[2 * start + 8..], rest, block);
        }
        let mut triangle = [0; 16];
        fill_triangle(&mut triangle, block);
        add_to(&mut out[2 * start..], &triangle[..2 * block.len()]);
    }
    double_and_add_squares(out, a);
}

/// The products of all pairs of different digits, for up to eight digits.
fn fill_triangle(out: &mut [u64; 16], a: &[u64]) {
    fn fill<const N: usize>(out: &mut [u64; 16], a: &[u64]) {
        let Some(a) = a.first_chunk::<N>() else { return };
        for i in 0..N {
            let mut carry = 0;
            for j in i + 1..N {
                (out[i + j], carry) = a[i].carrying_mul_add(a[j], out[i + j], carry);
            }
            out[i + N] = carry;
        }
    }
    match a.len() {
        2 => fill::<2>(out, a),
        3 => fill::<3>(out, a),
        4 => fill::<4>(out, a),
        5 => fill::<5>(out, a),
        6 => fill::<6>(out, a),
        7 => fill::<7>(out, a),
        8 => fill::<8>(out, a),
        _ => {}
    }
}

fn double_and_add_squares(out: &mut [u64], a: &[u64]) {
    shift_left_in(out, 0, 1);
    let mut carry = false;
    let mut add_square = |low: &mut u64, high: &mut u64, a: u64| {
        let square = a.carrying_mul(a, 0);
        (*low, carry) = low.carrying_add(square.0, carry);
        (*high, carry) = high.carrying_add(square.1, carry);
    };
    // In blocks of known length, the carry can stay in the processor's flag.
    let ((blocks, last), (digits, rest)) = (out.as_chunks_mut::<8>(), a.as_chunks::<4>());
    for ([a, b, c, d, e, f, g, h], &[i, j, k, l]) in blocks.iter_mut().zip(digits) {
        add_square(a, b, i);
        add_square(c, d, j);
        add_square(e, f, k);
        add_square(g, h, l);
    }
    for ([low, high], &a) in last.as_chunks_mut::<2>().0.iter_mut().zip(rest) {
        add_square(low, high, a);
    }
}

/// How many digits `balanced` needs to work.
fn scratch(digits: usize) -> usize {
    // With h for half of the digits, rounded up, `karatsuba` takes 2 * h and what one h needs, or 2 * h + 1 if that is
    // more. So each level adds at most 4 to twice the digits, and there are fewer than 32 levels.
    2 * digits + 128
}

/// The product of two numbers of the same length, or the square of the first one.
fn balanced(out: &mut [u64], a: &[u64], b: Option<&[u64]>, scratch: &mut [u64]) {
    match b {
        Some(b) if a.len() < KARATSUBA => by_digits(out, a, b),
        None if a.len() < SQUARE_KARATSUBA => square_by_digits(out, a),
        _ => karatsuba(out, a, b, scratch),
    }
}

/// Karatsuba and Ofman, 1962: with a = a0 + a1 * x and b = b0 + b1 * x, the middle of the product is
/// a0 * b0 + a1 * b1 - (a0 - a1) * (b0 - b1).
fn karatsuba(out: &mut [u64], a: &[u64], b: Option<&[u64]>, scratch: &mut [u64]) {
    let half = a.len().div_ceil(2);
    let (a0, a1) = a.split_at(half);
    let (middle, scratch) = scratch.split_at_mut(2 * half);
    let (left, right) = out[..2 * half].split_at_mut(half);
    let is_negative =
        difference(left, a0, a1) ^ b.is_some_and(|b| difference(right, &b[..half], &b[half..]));
    // A square is never negative.
    let is_negative = is_negative && b.is_some();
    balanced(middle, left, b.map(|_| &*right), scratch);
    balanced(&mut out[..2 * half], a0, b.map(|b| &b[..half]), scratch);
    balanced(&mut out[2 * half..], a1, b.map(|b| &b[half..]), scratch);
    add_middle(out, middle, is_negative, &mut scratch[..=2 * half]);
}

/// Adds the sum of the two outer products, minus the one in the middle, half a length up.
fn add_middle(out: &mut [u64], middle: &[u64], is_negative: bool, sum: &mut [u64]) {
    let (low, high) = out.split_at(middle.len());
    sum[middle.len()] = u64::from(add(&mut sum[..middle.len()], low, high));
    if is_negative {
        add_to(sum, middle);
    } else {
        subtract_from(sum, middle);
    }
    // The product fits, so what is cut off here is zero.
    let place = middle.len() / 2;
    let used = sum.len().min(out.len() - place);
    add_to(&mut out[place..], &sum[..used]);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::add_multiple;
    use plimsoll_base::Random;

    fn slow(a: &[u64], b: &[u64]) -> Vec<u64> {
        let mut out = vec![0; a.len() + b.len()];
        for (i, &digit) in b.iter().enumerate() {
            out[i + a.len()] = add_multiple(&mut out[i..], a, digit);
        }
        out
    }

    fn check(a: &[u64], b: &[u64]) {
        let (expected, mut out) = (slow(a, b), vec![7; a.len() + b.len()]);
        multiply(&mut out, a, b, &Limits::none()).unwrap();
        assert!(out == expected, "{} by {} digits", a.len(), b.len());
        multiply(&mut out, b, a, &Limits::none()).unwrap();
        assert!(out == expected, "{} by {} digits", b.len(), a.len());
        let mut out = vec![7; 2 * a.len()];
        square(&mut out, a, &Limits::none()).unwrap();
        assert!(out == slow(a, a), "square of {} digits", a.len());
    }

    #[test]
    fn all_methods_agree() {
        let mut random = Random::new(1);
        let lengths =
            [0, 1, 2, 3, 4, 7, 16, 27, 28, 29, 31, 55, 56, 57, 64, 100, 113, 200, 399, 777];
        let pairs = lengths.iter().flat_map(|&m| lengths.iter().map(move |&n| (m, n)));
        for (m, n) in pairs.filter(|(m, n)| m >= n).chain([(9_000, 450)]) {
            for kind in 0..3 {
                check(&random.digits(m, kind), &random.digits(n, kind));
            }
        }
    }
}
