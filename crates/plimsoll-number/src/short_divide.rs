//! Quotients and square roots of numbers of one to four digits, when all of them have equally many.
//!
//! In the comments, B is 2^64, and a number has N digits.

use crate::context::Context;
use crate::convert::clamp;
use crate::float::Float;
use crate::root::{half_up, inverse_root_any, root_any};
use crate::round::unused_bits;
use crate::short::{Long, digits_of, is_below, shift_down, shift_up};
use plimsoll_base::Result;
use plimsoll_digits::{divide_fixed, quotient_below, root_below, root_fixed};
use std::cmp::Ordering;

/// The quotient of two regular numbers.
#[inline(never)]
pub(crate) fn divide<const N: usize>(
    out: &mut Float,
    a: &Float,
    b: &Float,
    c: &mut Context,
) -> Result<Ordering> {
    let (Some(x), Some(y)) = (digits_of::<N>(a), digits_of::<N>(b)) else {
        return crate::divide::divide_any(out, a, b, c);
    };
    let is_negative = a.is_negative != b.is_negative;
    divide_digits(out, x, y, clamp(a.exponent - b.exponent), is_negative, c)
}

/// The quotient of two whole numbers that are not zero, times 2^exponent. They may have fewer digits than the result.
#[inline(never)]
pub(crate) fn divide_whole<const N: usize>(
    out: &mut Float,
    a: &[u64],
    b: &[u64],
    exponent: i64,
    is_negative: bool,
    c: &mut Context,
) -> Result<Ordering> {
    let (Some((x, x_exponent)), Some((y, y_exponent))) = (aligned::<N>(a), aligned::<N>(b)) else {
        return crate::divide::divide_whole_any(out, a, b, exponent, is_negative, c);
    };
    let exponent = clamp(exponent.saturating_add(x_exponent - y_exponent));
    divide_digits(out, &x, &y, exponent, is_negative, c)
}

/// A whole number of up to N digits as a fraction from 1/2 to 1, and its exponent. The highest digit is not 0.
#[inline(always)]
fn aligned<const N: usize>(digits: &[u64]) -> Option<([u64; N], i64)> {
    let shift = digits.last()?.leading_zeros();
    let empty = N.checked_sub(digits.len())?;
    let mut moved = [0; N];
    let mut below = 0;
    for (moved, &digit) in moved[empty..].iter_mut().zip(digits) {
        *moved = shift_up(digit, below, shift);
        below = digit;
    }
    Some((moved, 64 * digits.len() as i64 - i64::from(shift)))
}

/// The quotient of two fractions from 1/2 to 1, times 2^exponent.
#[inline(always)]
fn divide_digits<const N: usize>(
    out: &mut Float,
    x: &[u64; N],
    y: &[u64; N],
    exponent: i64,
    is_negative: bool,
    c: &mut Context,
) -> Result<Ordering> {
    // If x isn't below y, the quotient is 1 + (x - y) / y.
    let is_large = !is_below(x, y);
    let (mut rest, mut borrow) = ([0; N], false);
    let mask = u64::from(is_large).wrapping_neg();
    for i in 0..N {
        (rest[i], borrow) = x[i].borrowing_sub(y[i] & mask, borrow);
    }
    let (mut digits, mut next) = match quotient_below(rest, y) {
        Some(digits) if is_settled(digits[0], c.precision, is_large) => (digits, 1),
        _ => divide_fixed(rest, y),
    };
    // The 1 moves everything down by one bit.
    let shift = u32::from(is_large);
    next = shift_down(digits[0], next, shift) | next & u64::from(is_large);
    for i in 0..N {
        let above = if i + 1 < N { digits[i + 1] } else { 1 };
        digits[i] = shift_down(above, digits[i], shift);
    }
    let exponent = exponent + i64::from(is_large);
    c.finish_short(out, Long { is_negative, exponent, digits, next, is_more: false })
}

/// Whether a result that is too small by less than 33 rounds like the exact one, and isn't exact. `digit` is its
/// lowest digit, which moves down by one bit later if `is_moving`.
#[inline(always)]
fn is_settled(digit: u64, precision: u64, is_moving: bool) -> bool {
    // The bits that will be cut off, without the highest one. What counts is whether the exact ones are 0, or
    // reach the next multiple of a half.
    let half = 1u64 << unused_bits(precision) >> 1 << u32::from(is_moving);
    let cut = digit & half.wrapping_sub(1);
    half != 0 && cut != 0 && cut + 33 < half
}

/// The digits of a number, moved down by one bit if its exponent is odd, and the digit after them.
#[inline(always)]
fn even_digits<const N: usize>(a: &Float, digits: &[u64; N]) -> ([u64; N], u64) {
    let shift = (a.exponent & 1) as u32;
    let mut moved = [0; N];
    for i in 0..N {
        let above = if i + 1 < N { digits[i + 1] } else { 0 };
        moved[i] = shift_down(above, digits[i], shift);
    }
    (moved, shift_down(digits[0], 0, shift))
}

/// The square root of a regular number.
#[inline(never)]
pub(crate) fn root<const N: usize>(
    out: &mut Float,
    a: &Float,
    c: &mut Context,
) -> Result<Ordering> {
    let Some(x) = digits_of::<N>(a).filter(|_| !a.is_negative) else {
        return root_any(out, a, c);
    };
    let (fraction, below) = even_digits(a, x);
    let exponent = half_up(a.exponent);
    match root_below(&fraction, below) {
        Some(digits) if is_settled(digits[0], c.precision, false) => {
            let (is_negative, next, is_more) = (false, 1, false);
            c.finish_short(out, Long { is_negative, exponent, digits, next, is_more })
        }
        _ => exact_root(out, &fraction, below, exponent, c),
    }
}

/// The same when the approximation isn't enough.
#[inline(never)]
fn exact_root<const N: usize>(
    out: &mut Float,
    fraction: &[u64; N],
    below: u64,
    exponent: i64,
    c: &mut Context,
) -> Result<Ordering> {
    let (digits, next) = root_fixed(fraction, below);
    c.finish_short(out, Long { is_negative: false, exponent, digits, next, is_more: false })
}

/// `1 / sqrt(a)` for a regular number.
///
/// This is an approximation with 64 bits more than N digits. When those can't settle how to round, and that
/// includes all exact results, the general code takes over.
#[inline(never)]
pub(crate) fn inverse_root<const N: usize>(
    out: &mut Float,
    a: &Float,
    c: &mut Context,
) -> Result<Ordering> {
    let Some(x) = digits_of::<N>(a).filter(|_| !a.is_negative) else {
        return inverse_root_any(out, a, c);
    };
    let Some((digits, next)) = approximate(a, x) else {
        return inverse_root_any(out, a, c);
    };
    // The bits that will be cut off. They have to be further than the error from 0 and from a half.
    let unused = unused_bits(c.precision);
    let cut = if unused == 0 { next } else { digits[0] << (64 - unused) | next >> unused };
    if (cut << 1).wrapping_add(1 << 10) <= 1 << 11 {
        return inverse_root_any(out, a, c);
    }
    let exponent = 1 - half_up(a.exponent);
    c.finish_short(out, Long { is_negative: false, exponent, digits, next, is_more: true })
}

/// Half of 1 / sqrt(f), where f is the fraction from 1/4 to 1 that is left of `a` when its exponent is even. The
/// error is below 2^8 units of the second number, which is the digit after the first N.
#[inline(always)]
fn approximate<const N: usize>(a: &Float, x: &[u64; N]) -> Option<([u64; N], u64)> {
    let (fraction, below) = even_digits(a, x);
    let (root, _) = root_fixed(&fraction, below);
    // First y = 1 / (2 * root). It is from 1/2 to 1. The root was rounded down by less than one unit, and is at
    // least half of B^N, so that is a relative error below 2 / B^N. The quotient adds as much again.
    let mut half = [0; N];
    half[N - 1] = 1 << 63;
    let y = if root == half { [u64::MAX; N] } else { divide_fixed(half, &root).0 };
    // Then one step of Newton's method: y + y * e / 2 for e = 1 - 4 * f * y^2, which is below 8 / B^N. Its
    // error is about 3/8 * e^2, or 24 units of the digit after the first N if N is 1, and less otherwise.
    let mut square = [0; 8];
    multiply_into(&mut square, &y, &y);
    let mut product = [0; 12];
    for i in 0..2 * N {
        let mut carry = 0;
        for j in 0..N {
            (product[i + j], carry) = square[i].carrying_mul_add(x[j], product[i + j], carry);
        }
        product[i + N] = carry;
    }
    // 4 * f is 4 or 2 times the digits of x. The product is close to B^(3N), so all that counts is what remains
    // modulo that, with its sign. Two digits of it are -e * B^(N + 1), rounded down.
    let shift = 2 - (a.exponent & 1) as u32;
    let high = product[2 * N] << shift | product[2 * N - 1] >> (64 - shift);
    let low = product[2 * N - 1] << shift | product[2 * N - 2] >> (64 - shift);
    let error = -((u128::from(high) << 64 | u128::from(low)) as i128);
    // |error| is below 2^67. Cutting off 8 bits costs up to 2^7 units after the halving, and the digits of y
    // below the first one cost up to 8. With the 24 from above, that is less than 2^8.
    let change = ((error >> 8) * i128::from(y[N - 1])) >> 57;
    let (sum, is_over) = (u128::from(y[0]) << 64).overflowing_add_signed(change);
    let mut digits = y;
    digits[0] = (sum >> 64) as u64;
    // A carry is as rare as a result that is hard to round, so the general code may have it.
    (!is_over && digits[N - 1] >> 63 == 1).then_some((digits, sum as u64))
}

#[inline(always)]
fn multiply_into<const N: usize>(out: &mut [u64; 8], a: &[u64; N], b: &[u64; N]) {
    for i in 0..N {
        let mut carry = 0;
        for j in 0..N {
            (out[i + j], carry) = a[j].carrying_mul_add(b[i], out[i + j], carry);
        }
        out[i + N] = carry;
    }
}
