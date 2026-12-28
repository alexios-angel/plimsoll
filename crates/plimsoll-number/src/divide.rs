//! Quotients.

use crate::context::Context;
use crate::convert::clamp;
use crate::float::{Float, Kind, Part, digits_for};
use crate::round::{Raw, is_settled};
use crate::short::with_count;
use plimsoll_base::Result;
use std::cmp::Ordering::{self, Equal};

/// `a / b`, and the direction in which it was rounded.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, div};
/// let mut c = Context::new(53).unwrap();
/// let (third, _) = div(&Float::from(1), &Float::from(3), &mut c).unwrap();
/// assert_eq!(third.to_f64(Round::Nearest), 1.0 / 3.0);
/// assert!(div(&third, &Float::zero(false), &mut c).unwrap().0.is_infinite());
/// assert!(c.flags.divide_by_zero);
/// ```
pub fn div(a: &Float, b: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = div_to(&mut out, a, b, c)?;
    Ok((out, direction))
}

/// `a / b`, written into a number that exists already.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, div_to};
/// let mut c = Context::new(53).unwrap();
/// let mut quotient = Float::default();
/// div_to(&mut quotient, &Float::from(-7), &Float::from(2), &mut c).unwrap();
/// assert_eq!(quotient.to_f64(Round::Nearest), -3.5);
/// ```
#[inline]
pub fn div_to(out: &mut Float, a: &Float, b: &Float, c: &mut Context) -> Result<Ordering> {
    with_count!(c, short_divide::divide(out, a, b, c), divide_any(out, a, b, c))
}

/// The quotient of two numbers of any kind and length.
#[inline(never)]
pub(crate) fn divide_any(
    out: &mut Float,
    a: &Float,
    b: &Float,
    c: &mut Context,
) -> Result<Ordering> {
    if a.kind != Kind::Regular || b.kind != Kind::Regular {
        return Ok(special_quotient(out, a, b, c));
    }
    divide_parts(out, a.part(), b.part(), c)
}

/// The quotient of two whole numbers that are not zero, times 2^exponent, whatever their length.
#[inline(never)]
pub(crate) fn divide_whole_any(
    out: &mut Float,
    a: &[u64],
    b: &[u64],
    exponent: i64,
    is_negative: bool,
    c: &mut Context,
) -> Result<Ordering> {
    let _room = c.limits.room(a.len().saturating_add(b.len()).saturating_mul(8))?;
    let a = Float::from_digits(is_negative, a, exponent)?;
    let b = Float::from_digits(false, b, 0)?;
    divide_parts(out, a.part(), b.part(), c)
}

/// `a / b * 2^exponent` for two whole numbers that are not zero.
pub(crate) fn divide_whole(
    out: &mut Float,
    a: &[u64],
    b: &[u64],
    exponent: i64,
    is_negative: bool,
    c: &mut Context,
) -> Result<Ordering> {
    with_count!(
        c,
        short_divide::divide_whole(out, a, b, exponent, is_negative, c),
        divide_whole_any(out, a, b, exponent, is_negative, c)
    )
}

/// The quotient when at least one of the two is not regular.
#[cold]
fn special_quotient(out: &mut Float, a: &Float, b: &Float, c: &mut Context) -> Ordering {
    use Kind::{Infinite, Nan, Zero};
    let is_negative = a.is_negative != b.is_negative;
    match (a.kind, b.kind) {
        (Nan, _) | (_, Nan) | (Infinite, Infinite) | (Zero, Zero) => c.not_a_number(out),
        (Infinite, _) => c.infinite(out, is_negative),
        (_, Zero) => c.pole(out, is_negative),
        _ => c.zero(out, is_negative, Equal),
    }
}

/// The quotient of two regular numbers.
pub(crate) fn divide_parts(
    out: &mut Float,
    a: Part<'_>,
    b: Part<'_>,
    c: &mut Context,
) -> Result<Ordering> {
    // Short divisors have fast exact quotients.
    if b.digits.len() >= digits_for(c.precision)
        && let Some(direction) = divide_upper(out, a, b, c)?
    {
        return Ok(direction);
    }
    divide_with_rest(out, a, b, false, c)
}

/// The quotient, if an approximation is enough to round it. Exact results never are.
fn divide_upper(
    out: &mut Float,
    a: Part<'_>,
    b: Part<'_>,
    c: &mut Context,
) -> Result<Option<Ordering>> {
    // One digit more than the result has.
    let count = digits_for(c.precision).saturating_add(1);
    let size = count.saturating_add(1);
    let mut work = c.work(size.saturating_mul(5))?;
    let (rest, others) = work.split_at_mut(count + size);
    let (divisor, digits) = others.split_at_mut(size);
    let digits = &mut digits[..size];
    copy_top(rest, a.digits);
    copy_top(divisor, b.digits);
    let mut exponent = clamp(a.exponent - b.exponent);
    // Both numbers are from 1/2 to 1. The first one has to be the smaller one, and then the quotient is above 1/2.
    if rest[count..].iter().rev().cmp(divisor.iter().rev()).is_ge() {
        plimsoll_digits::shift_right(rest, 1);
        exponent += 1;
    }
    plimsoll_digits::quotient_high(&mut digits[1..], rest, divisor, &c.limits)?;
    // The true quotient is larger than the digits less 1, and by less than 3 units. What was cut off from the two
    // numbers adds much less than one: 1 / B^size for a, and 2 / B for b, where B = 2^64.
    plimsoll_digits::subtract_one(&mut digits[1..]);
    let mut direction = None;
    if is_settled(digits, c.precision, 4) {
        let is_negative = a.is_negative != b.is_negative;
        direction = Some(c.finish(out, Raw { is_negative, exponent, digits, is_more: true })?);
    }
    c.give_back(work);
    Ok(direction)
}

/// The highest digits of a number, with zeros below them if it is short.
pub(crate) fn copy_top(out: &mut [u64], digits: &[u64]) {
    let used = digits.len().min(out.len());
    let (zeros, top) = out.split_at_mut(out.len() - used);
    zeros.fill(0);
    top.copy_from_slice(&digits[digits.len() - used..]);
}

/// The quotient of two regular numbers. `is_cut` says that the first one is a little larger than it looks.
pub(crate) fn divide_with_rest(
    out: &mut Float,
    a: Part<'_>,
    b: Part<'_>,
    is_cut: bool,
    c: &mut Context,
) -> Result<Ordering> {
    // One digit more than the result has, and one at the top that is 0 or 1.
    let count = digits_for(c.precision).saturating_add(2);
    let length = b.digits.len() + count - 1;
    let mut above = c.limits.list(length)?;
    let missing = length.saturating_sub(a.digits.len());
    let (cut, used) = a.digits.split_at(a.digits.len().saturating_sub(length));
    above.resize(missing, 0);
    above.extend_from_slice(used);
    let mut quotient = c.work(count)?;
    let mut rest = c.limits.zeros(length + 1)?;
    plimsoll_digits::divide(&mut quotient, &mut rest, &above, b.digits, &c.limits)?;
    // Digits of a that were cut off are less than one unit of the quotient, like the remainder.
    let is_more = is_cut || rest[..b.digits.len()].iter().chain(cut).any(|&digit| digit != 0);
    let raw = Raw {
        is_negative: a.is_negative != b.is_negative,
        // Both are fractions, so the quotient has its point below the digit at the top.
        exponent: clamp(a.exponent - b.exponent) + 64,
        digits: &quotient,
        is_more,
    };
    let direction = c.finish(out, raw);
    c.give_back(quotient);
    direction
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Round;
    use crate::multiply::tests::number;
    use plimsoll_base::Random;

    /// Rounding an approximation gives what the exact quotient with its remainder gives.
    #[test]
    fn approximations_round_like_exact_quotients() {
        let mut random = Random::new(5);
        let mut settled = 0;
        for i in 0..20_000 {
            let count = 5 + i % 30 + 90 * usize::from(i % 50 == 0);
            let b = number(&mut random, count);
            let mut c = Context::new(64 * count as u64 - random.below(64) as u64).unwrap();
            let mut a = number(&mut random, [count, 1, count + 3, 2 * count + 5][i % 4]);
            if i % 3 == 0 {
                // A rounded product, whose quotient is very close to the other factor.
                a = crate::mul(&a, &b, &mut c).unwrap().0;
            }
            for rounding in [Round::Nearest, Round::Zero, Round::Up, Round::Down, Round::Away] {
                c.rounding = rounding;
                let (mut fast, mut slow) = (Float::default(), Float::default());
                let Some(direction) = divide_upper(&mut fast, a.part(), b.part(), &mut c).unwrap()
                else {
                    continue;
                };
                settled += 1;
                let expected =
                    divide_with_rest(&mut slow, a.part(), b.part(), false, &mut c).unwrap();
                assert_eq!(
                    (direction, fast.digits(), fast.exponent),
                    (expected, slow.digits(), slow.exponent)
                );
            }
        }
        assert!((50_000..99_000).contains(&settled), "{settled}");
    }
}
