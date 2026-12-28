//! What is left of a division with a whole quotient.
//!
//! The rules are those of rem1.c in MPFR 4.2.2: with q = x / y rounded to a whole number, the result is
//! x - q * y, which is rounded only once. If it is zero, it has the sign of x.

use crate::context::Context;
use crate::float::{Float, Kind};
use crate::round::unused_bits;
use plimsoll_base::{Limits, Memory, Result};
use plimsoll_digits::{bits, compare, shift_right, subtract_from, trim_list};
use std::cmp::Ordering::{self, Equal, Greater, Less};

/// How many of the lowest bits of a quotient are given back.
const QUOTIENT_BITS: u64 = 63;

/// `x - q * y` for the quotient `q`, rounded towards zero, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, fmod};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(fmod(&Float::from(-7), &Float::from(4), &mut c).unwrap().0, Float::from(-3));
/// ```
pub fn fmod(x: &Float, y: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let (rest, _, direction) = remainder_with(x, y, false, c)?;
    Ok((rest, direction))
}

/// The same, with the lowest 63 bits of the quotient in between, which have the sign of the quotient.
///
/// ```
/// use plimsoll_number::{Context, Float, fmod_quotient};
/// let mut c = Context::new(53).unwrap();
/// let (rest, quotient, _) = fmod_quotient(&Float::from(-7), &Float::from(4), &mut c).unwrap();
/// assert_eq!((rest, quotient), (Float::from(-3), -1));
/// ```
pub fn fmod_quotient(x: &Float, y: &Float, c: &mut Context) -> Result<(Float, i64, Ordering)> {
    remainder_with(x, y, false, c)
}

/// `x - q * y` for the quotient `q`, rounded to the nearest whole number, and the direction. Of two that
/// are equally near, the even one counts.
///
/// ```
/// use plimsoll_number::{Context, Float, remainder};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(remainder(&Float::from(7), &Float::from(4), &mut c).unwrap().0, Float::from(-1));
/// ```
pub fn remainder(x: &Float, y: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let (rest, _, direction) = remainder_with(x, y, true, c)?;
    Ok((rest, direction))
}

/// The same, with the lowest 63 bits of the quotient in between, which have the sign of the quotient.
///
/// ```
/// use plimsoll_number::{Context, Float, remainder_quotient};
/// let mut c = Context::new(53).unwrap();
/// let (rest, quotient, _) = remainder_quotient(&Float::from(7), &Float::from(4), &mut c).unwrap();
/// assert_eq!((rest, quotient), (Float::from(-1), 2));
/// ```
pub fn remainder_quotient(x: &Float, y: &Float, c: &mut Context) -> Result<(Float, i64, Ordering)> {
    remainder_with(x, y, true, c)
}

/// A number as an odd whole number times a power of two.
fn odd_part(x: &Float, limits: &Limits) -> Result<(Memory<u64>, i64)> {
    let precision = x.min_precision();
    let count = crate::float::digits_for(precision);
    let mut digits = copy_of(&x.digits()[x.digits().len() - count..], limits)?;
    shift_right(&mut digits, unused_bits(precision));
    Ok((digits, x.exponent - precision as i64))
}

fn copy_of(digits: &[u64], limits: &Limits) -> Result<Memory<u64>> {
    let mut copy = limits.list(digits.len())?;
    copy.extend_from_slice(digits);
    Ok(copy)
}

/// The digits of a number times a power of two.
fn moved_up(x: &[u64], shift: u64, limits: &Limits) -> Result<Memory<u64>> {
    let skip = usize::try_from(shift / 64).unwrap_or(usize::MAX);
    let mut out = limits.list(skip.saturating_add(x.len() + 1))?;
    out.resize(skip + x.len(), 0);
    let top = plimsoll_digits::shift_left(&mut out[skip..], x, (shift % 64) as u32);
    out.push(top);
    trim_list(&mut out);
    Ok(out)
}

/// Quotient and remainder, without zeros at the top.
fn divided(a: &[u64], b: &[u64], limits: &Limits) -> Result<(Memory<u64>, Memory<u64>)> {
    if a.len() < b.len() {
        return Ok((limits.list(0)?, copy_of(a, limits)?));
    }
    let mut quotient = limits.zeros(a.len() + 1 - b.len())?;
    let mut rest = limits.zeros(a.len() + 1)?;
    plimsoll_digits::divide(&mut quotient, &mut rest, a, b, limits)?;
    trim_list(&mut quotient);
    trim_list(&mut rest);
    Ok((quotient, rest))
}

fn product(a: &[u64], b: &[u64], limits: &Limits) -> Result<Memory<u64>> {
    let mut out = limits.zeros(a.len() + b.len())?;
    if !a.is_empty() && !b.is_empty() {
        plimsoll_digits::multiply(&mut out, a, b, limits)?;
    }
    trim_list(&mut out);
    Ok(out)
}

/// `2^exponent` modulo a number.
fn power_modulo(exponent: u64, modulus: &[u64], limits: &Limits) -> Result<Memory<u64>> {
    // The first bits of the exponent give a power that is hardly longer than the modulus.
    let mut left = 0;
    while exponent >> left > 2 * bits(modulus) as u64 {
        left += 1;
    }
    let mut power = divided(&moved_up(&[1], exponent >> left, limits)?, modulus, limits)?.1;
    for place in (0..left).rev() {
        limits.check()?;
        let mut square = product(&power, &power, limits)?;
        if exponent >> place & 1 == 1 {
            square = moved_up(&square, 1, limits)?;
        }
        power = divided(&square, modulus, limits)?.1;
    }
    Ok(power)
}

/// Divides the sizes of two regular numbers. Gives the lowest bits of the quotient, rounded down, and the
/// remainder and the divisor as whole numbers with the same exponent, which follows.
fn divide_whole(
    x: &Float,
    y: &Float,
    limits: &Limits,
) -> Result<(u64, Memory<u64>, Memory<u64>, i64)> {
    let ((mx, ex), (my, ey)) = (odd_part(x, limits)?, odd_part(y, limits)?);
    let lowest = |quotient: Memory<u64>| quotient.first().copied().unwrap_or(0);
    if ex <= ey {
        let my = moved_up(&my, ey.abs_diff(ex), limits)?;
        let (quotient, rest) = divided(&mx, &my, limits)?;
        return Ok((lowest(quotient), rest, my, ex));
    }
    // The remainder modulo 2^63 * y has all that is needed: its quotient by y has the lowest bits.
    let wide = moved_up(&my, QUOTIENT_BITS, limits)?;
    let power = power_modulo(ex.abs_diff(ey), &wide, limits)?;
    let left = divided(&product(&power, &mx, limits)?, &wide, limits)?.1;
    let (quotient, rest) = divided(&left, &my, limits)?;
    Ok((lowest(quotient), rest, my, ey))
}

fn remainder_with(
    x: &Float,
    y: &Float,
    is_nearest: bool,
    c: &mut Context,
) -> Result<(Float, i64, Ordering)> {
    let mut out = Float::default();
    if x.is_nan() || y.is_nan() || x.is_infinite() || y.is_zero() {
        let direction = c.not_a_number(&mut out);
        return Ok((out, 0, direction));
    }
    // A size of x below a quarter of y gives the quotient 0. This keeps the numbers below short.
    if x.is_zero() || y.kind == Kind::Infinite || x.exponent < y.exponent - 1 {
        let (rest, direction) = crate::convert::round(x, c)?;
        return Ok((rest, 0, direction));
    }
    let (mut quotient, mut rest, mut divisor, exponent) = divide_whole(x, y, &c.limits)?;
    let mut is_negative = x.is_negative;
    if is_nearest && !rest.is_empty() {
        let twice = moved_up(&rest, 1, &c.limits)?;
        let order = compare(&twice, &divisor);
        if order == Greater || order == Equal && quotient & 1 == 1 {
            // y - rest, with the other sign.
            subtract_from(&mut divisor, &rest);
            trim_list(&mut divisor);
            rest = divisor;
            is_negative = !is_negative;
            quotient = quotient.wrapping_add(1);
        }
        debug_assert!(order != Less || !rest.is_empty());
    }
    let size = (quotient & (u64::MAX >> (64 - QUOTIENT_BITS))) as i64;
    let quotient = if x.is_negative == y.is_negative { size } else { -size };
    if rest.is_empty() {
        let direction = c.zero(&mut out, x.is_negative, Equal);
        return Ok((out, quotient, direction));
    }
    let direction = crate::convert::from_integer_to(&mut out, is_negative, &rest, exponent, c)?;
    Ok((out, quotient, direction))
}
