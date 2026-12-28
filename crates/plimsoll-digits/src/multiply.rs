//! Products: digit by digit for short numbers, Karatsuba's and Toom and Cook's methods for longer ones, and the
//! transform above that.
//!
//! From Sorrel, crates/sorrel-int/src/digits/multiply.rs (Alexios Angel, 2026, LGPL-3.0-or-later).

use crate::add_rows;
use crate::basic::{
    add, add_to, difference, multiply_digit, shift_left_in, shift_right, subtract_from,
};
use crate::convolution::multiply_digits;
use plimsoll_base::{Limits, Result};

/// From this many digits on, three products of half the length are faster than one digit by digit.
const KARATSUBA: usize = 44;
const SQUARE_KARATSUBA: usize = 64;
/// From this many digits on, five products of a third of the length are faster still.
const TOOM: usize = 160;
const SQUARE_TOOM: usize = 280;
/// From this many digits on, the transform is faster.
pub(crate) const TRANSFORM: usize = 1800;
pub(crate) const SQUARE_TRANSFORM: usize = 1800;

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
    // Two of a kind are done as they are. A long number is cut into pieces as long as the short one,
    // unless the transform can take it whole.
    if b.len() >= TRANSFORM && a.len() <= 4 * b.len() {
        return multiply_digits(out, a, b, limits);
    }
    if a.len() == b.len() {
        balanced(out, a, Some(b), &mut limits.zeros(scratch(a.len()))?);
        return Ok(());
    }
    out.fill(0);
    let mut product = limits.zeros(2 * b.len())?;
    for (i, piece) in a.chunks(b.len()).enumerate() {
        limits.check()?;
        let product = &mut product[..piece.len() + b.len()];
        multiply(product, piece, b, limits)?;
        add_to(&mut out[i * b.len()..], product);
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
    // Karatsuba's method takes 2 * digits + 3 on each level. Toom and Cook's takes twelve lists of a third and one
    // more digit, which is at most 4 * digits + 20, and then a third is left. There are fewer than 32 levels.
    6 * digits + 640
}

/// The product of two numbers of the same length, or the square of the first one.
fn balanced(out: &mut [u64], a: &[u64], b: Option<&[u64]>, scratch: &mut [u64]) {
    match (a.len(), b) {
        (0..KARATSUBA, Some(b)) => by_digits(out, a, b),
        (0..SQUARE_KARATSUBA, None) => square_by_digits(out, a),
        (0..TOOM, Some(_)) | (0..SQUARE_TOOM, None) => karatsuba(out, a, b, scratch),
        _ => toom(out, a, b, scratch),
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

/// Toom, 1963, and Cook, 1966: cut both numbers into three parts, take them for polynomials, and find their product
/// from its values at 0, 1, -1, 2 and infinity. That takes five products of a third of the length.
///
/// The steps are those of Bodrato, "Towards Optimal Toom-Cook Multiplication for Univariate and Multivariate
/// Polynomials in Characteristic 2 and 0", WAIFI 2007.
fn toom(out: &mut [u64], a: &[u64], b: Option<&[u64]>, scratch: &mut [u64]) {
    let third = a.len().div_ceil(3);
    let count = third + 1;
    let (a_values, scratch) = scratch.split_at_mut(3 * count);
    let (b_values, scratch) = scratch.split_at_mut(3 * count);
    let (products, scratch) = scratch.split_at_mut(6 * count);
    let is_negative = values(a_values, a, third) ^ b.is_some_and(|b| values(b_values, b, third));
    // A square is never negative.
    let is_negative = is_negative && b.is_some();
    let values = a_values.chunks_exact(count).zip(b_values.chunks_exact(count));
    for (product, (x, y)) in products.chunks_exact_mut(2 * count).zip(values) {
        balanced(product, x, b.map(|_| y), scratch);
    }
    let (low, rest) = out.split_at_mut(2 * third);
    let (middle, high) = rest.split_at_mut(2 * third);
    balanced(low, &a[..third], b.map(|b| &b[..third]), scratch);
    balanced(high, &a[2 * third..], b.map(|b| &b[2 * third..]), scratch);
    middle.fill(0);
    interpolate(products, is_negative, low, high);
    for (i, part) in products.chunks_exact(2 * count).enumerate() {
        // The product fits, so what is cut off here is zero.
        let place = (i + 1) * third;
        let used = part.len().min(out.len() - place);
        add_to(&mut out[place..], &part[..used]);
    }
}

/// The values of a0 + a1 * x + a2 * x^2 for x = 1, -1 and 2, each with one digit more than a0. Says whether the
/// second one is negative.
fn values(out: &mut [u64], a: &[u64], third: usize) -> bool {
    let (one, rest) = out.split_at_mut(third + 1);
    let (minus, two) = rest.split_at_mut(third + 1);
    let (a0, rest) = a.split_at(third);
    let (a1, a2) = rest.split_at(third);
    // `two` holds a0 + a2 for a while.
    two[third] = u64::from(add(&mut two[..third], a0, a2));
    let is_negative = difference(minus, two, a1);
    add(one, two, a1);
    // a0 + 2 * a1 + 4 * a2 = 2 * (a0 + a1 + a2 + a2) - a0. It is below 7 * B^third, so there is room.
    add(two, one, a2);
    shift_left_in(two, 0, 1);
    subtract_from(two, a0);
    is_negative
}

/// Turns the values of c0 + c1 * x + ... + c4 * x^4 at 1, -1 and 2 into c1, c2 and c3. No step goes below zero.
fn interpolate(products: &mut [u64], is_negative: bool, c0: &[u64], c4: &[u64]) {
    let count = products.len() / 3;
    let (one, rest) = products.split_at_mut(count);
    let (minus, two) = rest.split_at_mut(count);
    let combine = |x: &mut [u64], minus: &[u64]| {
        if is_negative { add_to(x, minus) } else { subtract_from(x, minus) }
    };
    combine(two, minus);
    divide_by_3(two); // c1 + c2 + 3 * c3 + 5 * c4
    if is_negative {
        add_to(minus, one);
    } else {
        reverse_subtract(minus, one);
    }
    shift_right(minus, 1); // c1 + c3
    subtract_from(one, c0); // c1 + c2 + c3 + c4
    subtract_from(two, one);
    shift_right(two, 1); // c3 + 2 * c4
    subtract_from(one, minus);
    subtract_from(one, c4); // c2
    subtract_from(two, c4);
    subtract_from(two, c4); // c3
    subtract_from(minus, two); // c1
    // They came out as c2, c1, c3.
    one.swap_with_slice(minus);
}

/// `x = from - x`, which is not negative.
fn reverse_subtract(x: &mut [u64], from: &[u64]) {
    let mut borrow = false;
    for (x, &from) in x.iter_mut().zip(from) {
        (*x, borrow) = from.borrowing_sub(*x, borrow);
    }
}

/// Divides a multiple of 3 by 3, from the lowest digit on: q = x / 3 modulo 2^64, and the upper digit of 3 * q is
/// what the next digit lacks.
fn divide_by_3(x: &mut [u64]) {
    const INVERSE: u64 = 0xaaaa_aaaa_aaaa_aaab;
    let mut borrow = 0;
    for x in x {
        let (rest, is_below) = x.overflowing_sub(borrow);
        *x = rest.wrapping_mul(INVERSE);
        borrow = x.carrying_mul(3, 0).1 + u64::from(is_below);
    }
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
