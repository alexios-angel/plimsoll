//! Square roots, their reciprocals, and the length of a hypotenuse.

use crate::add::add_parts;
use crate::context::{Context, ExponentRange};
use crate::divide::copy_top;
use crate::float::{Float, Kind, Part, digits_for, reserve};
use crate::multiply::Product;
use crate::round::{Raw, is_settled};
use crate::short::with_count;
use plimsoll_base::Result;
use std::cmp::Ordering::{self, Equal};

/// The square root, and the direction in which it was rounded. The root of -0 is -0.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, sqrt};
/// let mut c = Context::new(53).unwrap();
/// let (root, _) = sqrt(&Float::from(2), &mut c).unwrap();
/// assert_eq!(root.to_f64(Round::Nearest), 2f64.sqrt());
/// assert!(sqrt(&Float::from(-2), &mut c).unwrap().0.is_nan());
/// ```
pub fn sqrt(a: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = sqrt_to(&mut out, a, c)?;
    Ok((out, direction))
}

/// The square root, written into a number that exists already.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, sqrt_to};
/// let mut c = Context::new(53).unwrap();
/// let mut root = Float::default();
/// sqrt_to(&mut root, &Float::from(9), &mut c).unwrap();
/// assert_eq!(root.to_f64(Round::Nearest), 3.0);
/// ```
#[inline]
pub fn sqrt_to(out: &mut Float, a: &Float, c: &mut Context) -> Result<Ordering> {
    with_count!(c, short_divide::root(out, a, c), root_any(out, a, c))
}

/// The square root of a number of any kind and length.
#[inline(never)]
pub(crate) fn root_any(out: &mut Float, a: &Float, c: &mut Context) -> Result<Ordering> {
    match a.kind {
        Kind::Zero => return Ok(c.zero(out, a.is_negative, Equal)),
        Kind::Nan => return Ok(c.not_a_number(out)),
        _ if a.is_negative => return Ok(c.not_a_number(out)),
        Kind::Infinite => return Ok(c.infinite(out, false)),
        Kind::Regular => {}
    }
    root_of_part(out, a.part(), c)
}

/// The square root of a positive number.
fn root_of_part(out: &mut Float, a: Part<'_>, c: &mut Context) -> Result<Ordering> {
    if let Some(direction) = root_upper(out, a, c)? {
        return Ok(direction);
    }
    exact_root(out, a, c)
}

/// The square root, if an approximation is enough to round it. Exact results never are.
fn root_upper(out: &mut Float, a: Part<'_>, c: &mut Context) -> Result<Option<Ordering>> {
    // One digit more than the result has, and one below that is 0.
    let count = digits_for(c.precision).saturating_add(1);
    let mut work = c.work(count.saturating_mul(3).saturating_add(1))?;
    let (digits, square) = work.split_at_mut(count + 1);
    copy_even(square, a);
    plimsoll_digits::root_high(&mut digits[1..], square, &c.limits)?;
    let mut direction = None;
    // The root is too small by less than 6 units. What was cut off from a adds much less than one.
    if is_settled(digits, c.precision, 7) {
        let exponent = half_up(a.exponent);
        direction =
            Some(c.finish(out, Raw { is_negative: false, exponent, digits, is_more: true })?);
    }
    c.give_back(work);
    Ok(direction)
}

/// The highest digits of a number, moved down by one bit if its exponent is odd.
fn copy_even(square: &mut [u64], a: Part<'_>) {
    copy_top(square, a.digits);
    if a.exponent & 1 == 1 {
        plimsoll_digits::shift_right(square, 1);
    }
}

/// The square root, from one that is rounded down and what is left over.
fn exact_root(out: &mut Float, a: Part<'_>, c: &mut Context) -> Result<Ordering> {
    let count = digits_for(c.precision).saturating_add(1);
    let mut square = Vec::new();
    // With an even exponent, the root of the exponent's part is a power of two.
    let is_cut = even_digits(&mut square, a, count.saturating_mul(2))?;
    let mut root = c.work(count)?;
    let is_over = plimsoll_digits::square_root(&mut root, &square, &c.limits)?;
    let raw = Raw {
        is_negative: false,
        exponent: half_up(a.exponent),
        digits: &root,
        is_more: is_over || is_cut,
    };
    let direction = c.finish(out, raw);
    c.give_back(root);
    direction
}

/// Half of an exponent, rounded up.
pub(crate) fn half_up(exponent: i64) -> i64 {
    exponent.div_euclid(2) + exponent.rem_euclid(2)
}

/// The first digits of a number, moved down by one bit if the exponent is odd. Says whether anything was
/// cut off.
fn even_digits(square: &mut Vec<u64>, a: Part<'_>, count: usize) -> Result<bool> {
    reserve(square, count)?;
    let missing = count.saturating_sub(a.digits.len());
    let (cut, used) = a.digits.split_at(a.digits.len().saturating_sub(count));
    square.resize(missing, 0);
    square.extend_from_slice(used);
    let mut is_cut = cut.iter().any(|&digit| digit != 0);
    if a.exponent & 1 == 1 {
        is_cut |= square[0] & 1 == 1;
        // Without a cut and without zeros below, the last bit would be lost.
        plimsoll_digits::shift_right(square, 1);
    }
    Ok(is_cut)
}

/// `1 / sqrt(a)`, and the direction in which it was rounded.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, rec_sqrt};
/// let mut c = Context::new(53).unwrap();
/// let (root, direction) = rec_sqrt(&Float::from(16), &mut c).unwrap();
/// assert_eq!(root.to_f64(Round::Nearest), 0.25);
/// assert!(direction.is_eq());
/// ```
pub fn rec_sqrt(a: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = rec_sqrt_to(&mut out, a, c)?;
    Ok((out, direction))
}

/// `1 / sqrt(a)`, written into a number that exists already.
///
/// ```
/// use plimsoll_number::{Context, Float, rec_sqrt_to};
/// let mut c = Context::new(53).unwrap();
/// let mut root = Float::default();
/// rec_sqrt_to(&mut root, &Float::zero(true), &mut c).unwrap();
/// assert!(root.is_infinite() && !root.is_negative());
/// ```
#[inline]
pub fn rec_sqrt_to(out: &mut Float, a: &Float, c: &mut Context) -> Result<Ordering> {
    with_count!(c, short_divide::inverse_root(out, a, c), inverse_root_any(out, a, c))
}

/// `1 / sqrt(a)` for a number of any kind and length.
#[inline(never)]
pub(crate) fn inverse_root_any(out: &mut Float, a: &Float, c: &mut Context) -> Result<Ordering> {
    match a.kind {
        // Unlike IEEE 754, MPFR gives +infinity for -0, too.
        Kind::Zero => return Ok(c.pole(out, false)),
        Kind::Nan => return Ok(c.not_a_number(out)),
        _ if a.is_negative => return Ok(c.not_a_number(out)),
        Kind::Infinite => return Ok(c.zero(out, false, Equal)),
        Kind::Regular => {}
    }
    let a = a.part();
    // The result is a binary fraction only if a is an even power of two: if m is odd and 1 / m is the
    // square of a binary fraction, then m is 1.
    let is_power = a.digits.iter().rev().skip(1).all(|&digit| digit == 0)
        && a.digits.last() == Some(&(1 << 63));
    if is_power && a.exponent & 1 == 1 {
        let digits = &[1 << 63];
        // a is 2^(e - 1), and the result 2^((1 - e) / 2).
        let exponent = (1 - a.exponent) / 2 + 1;
        return c.round_part(out, Part { is_negative: false, exponent, digits });
    }
    if let Some(direction) = inverse_root_upper(out, a, c)? {
        return Ok(direction);
    }
    exact_inverse_root(out, a, c)
}

/// `1 / sqrt(a)`, if an approximation is enough to round it.
fn inverse_root_upper(out: &mut Float, a: Part<'_>, c: &mut Context) -> Result<Option<Ordering>> {
    // The root gets two digits more than the result, and the quotient one.
    let size = digits_for(c.precision).saturating_add(2);
    let mut work = c.work(size.saturating_mul(4))?;
    let (digits, others) = work.split_at_mut(size);
    let (root, square) = others.split_at_mut(size);
    copy_even(square, a);
    plimsoll_digits::root_high(root, square, &c.limits)?;
    // The true root r * B^size has r from 1/2 to 1, so this is never too large.
    if root[size - 1] >> 63 == 0 {
        root.fill(0);
        root[size - 1] = 1 << 63;
    }
    // Divide a half by it, which gives 1 / 2r.
    let rest = &mut square[1..];
    rest.fill(0);
    rest[2 * size - 2] = 1 << 63;
    plimsoll_digits::quotient_high(&mut digits[1..], rest, root, &c.limits)?;
    // The root was too small by less than 7 units, which is 14 / B^size of its size, so the quotient is too large by
    // less than 14 / B of a unit. With that, the true one is larger than the digits less 2, by less than 4 units.
    plimsoll_digits::subtract_from(&mut digits[1..], &[2]);
    let mut direction = None;
    if is_settled(digits, c.precision, 4) {
        let exponent = 1 - half_up(a.exponent);
        direction =
            Some(c.finish(out, Raw { is_negative: false, exponent, digits, is_more: true })?);
    }
    c.give_back(work);
    Ok(direction)
}

/// `1 / sqrt(a)` from a quotient and a root that are rounded down, for an a that is no power of 4.
fn exact_inverse_root(out: &mut Float, a: Part<'_>, c: &mut Context) -> Result<Ordering> {
    // Let f be the fraction from 1/4 to 1 that is left when the exponent is even. With n digits for the
    // root, take the root of q = floor(2^(128n - 2) / f), which is below 2^128n. Rounding down twice is
    // the same as rounding down once, so the root is floor(2^(64n - 1) / sqrt(f)).
    let count = digits_for(c.precision).saturating_add(1);
    let mut fraction = Vec::new();
    let is_odd = a.exponent & 1 == 1;
    even_digits(&mut fraction, a, a.digits.len() + usize::from(is_odd))?;
    let length = 2 * count + fraction.len();
    let mut above = Vec::new();
    reserve(&mut above, length)?;
    above.resize(length, 0);
    above[length - 1] = 1 << 62;
    let (mut square, mut rest) = (vec![0; 2 * count + 1], vec![0; length + 1]);
    plimsoll_digits::divide(&mut square, &mut rest, &above, &fraction, &c.limits)?;
    let mut root = c.work(count)?;
    plimsoll_digits::square_root(&mut root, &square[..2 * count], &c.limits)?;
    let exponent = 1 - half_up(a.exponent);
    let raw = Raw { is_negative: false, exponent, digits: &root, is_more: true };
    let direction = c.finish(out, raw);
    c.give_back(root);
    direction
}

/// `sqrt(a^2 + b^2)`, and the direction in which it was rounded. No square overflows on the way.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, hypot};
/// let mut c = Context::new(53).unwrap();
/// let (length, _) = hypot(&Float::from(3), &Float::from(-4), &mut c).unwrap();
/// assert_eq!(length.to_f64(Round::Nearest), 5.0);
/// ```
pub fn hypot(a: &Float, b: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = match (a.kind, b.kind) {
        // An infinity wins even over NaN, because the result is the same for any number.
        (Kind::Infinite, _) | (_, Kind::Infinite) => c.infinite(&mut out, false),
        (Kind::Nan, _) | (_, Kind::Nan) => c.not_a_number(&mut out),
        (Kind::Zero, Kind::Zero) => c.zero(&mut out, false, Equal),
        (Kind::Zero, _) => c.round_part(&mut out, Part { is_negative: false, ..b.part() })?,
        (_, Kind::Zero) => c.round_part(&mut out, Part { is_negative: false, ..a.part() })?,
        _ => length_of(&mut out, a.part(), b.part(), c)?,
    };
    Ok((out, direction))
}

fn length_of(out: &mut Float, a: Part<'_>, b: Part<'_>, c: &mut Context) -> Result<Ordering> {
    let (a, b) = if a.exponent < b.exponent { (b, a) } else { (a, b) };
    let gap = a.exponent.abs_diff(b.exponent);
    // The root is above a by less than b^2 / 2a, which is below 2^(ea - 2 * gap).
    let reach = 64 * (a.digits.len().max(digits_for(c.precision) + 1) as u64);
    if gap >= reach.div_ceil(2) {
        return c.round_beside(out, Part { is_negative: false, ..a }, true);
    }
    // The exponent of a is put back at the end, so that the squares stay in range.
    let near = |part: Part<'_>| {
        Product::new(
            Part { exponent: part.exponent - a.exponent, ..part },
            part_at(part, a.exponent),
            c,
        )
    };
    let (first, second) = (near(a)?, near(b)?);
    let mut exact = Context::new(64 * 2 * (a.digits.len() + b.digits.len()) as u64 + 2 * gap + 64)?;
    exact.exponents = ExponentRange::WIDEST;
    exact.limits = c.limits.clone();
    let mut sum = Float::default();
    let direction = add_parts(&mut sum, first.part(), second.part(), &mut exact)?;
    debug_assert!(direction == Equal);
    let range = std::mem::replace(&mut c.exponents, ExponentRange::WIDEST);
    let flags = c.flags;
    let direction = root_of_part(out, sum.part(), c);
    c.exponents = range;
    c.flags = flags;
    out.exponent += a.exponent;
    c.check_range(out, direction?)
}

fn part_at(part: Part<'_>, exponent: i64) -> Part<'_> {
    Part { exponent: part.exponent - exponent, ..part }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Round;
    use crate::multiply::tests::number;
    use plimsoll_base::Random;

    type Exact = fn(&mut Float, Part<'_>, &mut Context) -> Result<Ordering>;
    type Upper = fn(&mut Float, Part<'_>, &mut Context) -> Result<Option<Ordering>>;

    /// Rounding an approximation gives what the exact way gives.
    #[test]
    fn approximations_round_like_exact_roots() {
        let mut random = Random::new(6);
        let ways: [(Upper, Exact); 2] =
            [(root_upper, exact_root), (inverse_root_upper, exact_inverse_root)];
        let mut settled = [0; 2];
        for i in 0..10_000 {
            let count = 5 + i % 30 + 90 * usize::from(i % 50 == 0);
            let mut c = Context::new(64 * count as u64 - random.below(64) as u64).unwrap();
            let mut a = number(&mut random, [count, 1, count + 3, 2 * count + 5][i % 4]);
            if i % 3 == 0 {
                // A rounded square, or the reciprocal of one, whose root is very close to a number.
                a = crate::sqr(&a, &mut c).unwrap().0;
                if i % 2 == 0 {
                    a = crate::div(&Float::from(1), &a, &mut c).unwrap().0;
                }
            }
            (a.is_negative, a.exponent) = (false, a.exponent + (i % 5) as i64);
            for rounding in [Round::Nearest, Round::Zero, Round::Up, Round::Down, Round::Away] {
                c.rounding = rounding;
                for (settled, (upper, exact)) in settled.iter_mut().zip(ways) {
                    let (mut fast, mut slow) = (Float::default(), Float::default());
                    let Some(direction) = upper(&mut fast, a.part(), &mut c).unwrap() else {
                        continue;
                    };
                    *settled += 1;
                    let expected = exact(&mut slow, a.part(), &mut c).unwrap();
                    assert_eq!(
                        (direction, fast.digits(), fast.exponent),
                        (expected, slow.digits(), slow.exponent)
                    );
                }
            }
        }
        assert!(settled.iter().all(|n| (25_000..50_000).contains(n)), "{settled:?}");
    }
}
