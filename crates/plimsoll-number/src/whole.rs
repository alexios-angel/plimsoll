//! Rounding to whole numbers, and what is left after the point.

use crate::context::{Context, Round};
use crate::float::{Float, Kind, Part};
use crate::round::{Raw, direction};
use crate::short::Long;
use plimsoll_base::Result;
use std::cmp::Ordering::{self, Equal};

/// How to round to a whole number.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Whole {
    /// In one of the usual ways. `Round::Down` gives the floor, for example.
    By(Round),
    /// To the nearest one, and halves away from zero, like C's `round`.
    HalfAway,
}

/// Rounds to a whole number that has the precision of the context, in one step, and gives the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, Whole, to_whole};
/// let mut c = Context::new(53).unwrap();
/// let half = Float::from(2.5);
/// let mut round = |how| to_whole(&half, how, &mut c).unwrap().0;
/// assert_eq!(round(Whole::By(Round::Nearest)), Float::from(2));
/// assert_eq!(round(Whole::HalfAway), Float::from(3));
/// assert_eq!(round(Whole::By(Round::Down)), Float::from(2));
/// ```
pub fn to_whole(x: &Float, how: Whole, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = to_whole_to(&mut out, x, how, c)?;
    Ok((out, direction))
}

/// `x`, rounded like [`to_whole`] does and written into a number that exists already. Gives the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, Whole, to_whole_to};
/// let mut c = Context::new(53).unwrap();
/// let mut out = Float::default();
/// to_whole_to(&mut out, &Float::from(-0.5), Whole::By(Round::Down), &mut c).unwrap();
/// assert_eq!(out, Float::from(-1));
/// ```
pub fn to_whole_to(out: &mut Float, x: &Float, how: Whole, c: &mut Context) -> Result<Ordering> {
    if !x.is_regular() {
        return crate::convert::round_to(out, x, c);
    }
    let before = c.rounding;
    if let Whole::By(rounding) = how {
        c.rounding = rounding;
    }
    let done = if x.exponent <= 0 {
        below_one(out, x, how, c)
    } else {
        let kept = x.exponent.unsigned_abs().min(c.precision);
        round_at(out, x.part(), kept, how, c)
    };
    c.rounding = before;
    done
}

/// Rounds a number whose size is below one to 0 or 1.
fn below_one(out: &mut Float, x: &Float, how: Whole, c: &mut Context) -> Result<Ordering> {
    let goes_up = x.exponent == 0 && (how == Whole::HalfAway || x.min_precision() > 1);
    let grows = match how {
        Whole::HalfAway => goes_up,
        Whole::By(rounding) => rounding.grows(x.is_negative).unwrap_or(goes_up),
    };
    let direction = direction(grows, x.is_negative);
    if !grows {
        return c.zero(out, x.is_negative, direction);
    }
    c.power_of_two(out, x.is_negative, 1)?;
    c.check_range(out, direction)
}

/// Rounds to the first `kept` bits.
fn round_at(
    out: &mut Float,
    x: Part<'_>,
    kept: u64,
    how: Whole,
    c: &mut Context,
) -> Result<Ordering> {
    let Part { is_negative, exponent, digits } = x;
    if how == Whole::HalfAway {
        // The first bit that is cut off decides.
        let is_set = bit_after(digits, kept);
        c.rounding = if is_set { Round::Away } else { Round::Zero };
    }
    if let &[digit] = digits
        && (1..=64).contains(&c.precision)
    {
        let x = Long { is_negative, exponent, digits: [digit], next: 0, is_more: false };
        return c.finish_short_at(out, x, crate::round::unused_bits(kept));
    }
    c.finish_at(out, Raw { is_negative, exponent, digits, is_more: false }, kept)
}

/// The bit that follows the first `kept` bits.
fn bit_after(digits: &[u64], kept: u64) -> bool {
    let place = usize::try_from(kept / 64).unwrap_or(usize::MAX);
    let digit = digits.iter().rev().nth(place).copied().unwrap_or(0);
    digit << (kept % 64) >> 63 == 1
}

/// Rounds to a whole number of any length first, and then to the precision and with the rounding of the
/// context. The direction is that of the second rounding only, as for MPFR's `mpfr_rint_round` and its relatives.
///
/// ```
/// use plimsoll_number::{Context, Float, Whole, to_whole_first};
/// let mut c = Context::new(2).unwrap();
/// // 5.5 -> 6, which has two bits. So the second rounding is exact.
/// let (x, direction) = to_whole_first(&Float::from(5.5), Whole::HalfAway, &mut c).unwrap();
/// assert_eq!((x, direction), (Float::from(6), std::cmp::Ordering::Equal));
/// ```
pub fn to_whole_first(x: &Float, how: Whole, c: &mut Context) -> Result<(Float, Ordering)> {
    if !x.is_regular() || x.is_whole() {
        return crate::convert::round(x, c);
    }
    let (whole, _) = to_whole(x, how, &mut c.inner(x.precision)?)?;
    crate::convert::round(&whole, c)
}

impl Float {
    /// Whether it is a whole number.
    ///
    /// ```
    /// use plimsoll_number::Float;
    /// assert!(Float::from(4).is_whole() && !Float::from(0.5).is_whole());
    /// assert!(Float::zero(true).is_whole() && !Float::infinity(false).is_whole());
    /// ```
    #[must_use]
    pub fn is_whole(&self) -> bool {
        match self.kind {
            Kind::Zero => true,
            Kind::Regular => {
                self.exponent > 0 && self.min_precision() <= self.exponent.unsigned_abs()
            }
            _ => false,
        }
    }
}

/// What comes after the point, with the sign of the number, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, fraction_of};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(fraction_of(&Float::from(-2.75), &mut c).unwrap().0, Float::from(-0.75));
/// ```
pub fn fraction_of(x: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    if x.is_nan() {
        let direction = c.not_a_number(&mut out)?;
        return Ok((out, direction));
    }
    if x.is_infinite() || x.is_whole() {
        let direction = c.zero(&mut out, x.is_negative, Equal)?;
        return Ok((out, direction));
    }
    let part = x.part();
    if part.exponent <= 0 {
        return crate::convert::round(x, c);
    }
    // Take the bits before the point away.
    let before = part.exponent.unsigned_abs();
    let below = &part.digits[..part.digits.len() - (before / 64) as usize];
    let mut digits = c.limits.list(below.len())?;
    digits.extend_from_slice(below);
    if let Some(top) = digits.last_mut() {
        *top &= u64::MAX >> (before % 64);
    }
    let exponent = part.exponent - 64 * (before / 64) as i64;
    let raw = Raw { is_negative: part.is_negative, exponent, digits: &digits, is_more: false };
    let direction = c.finish(&mut out, raw)?;
    Ok((out, direction))
}

/// The whole part and the rest, each rounded to the precision of the context, with their directions.
///
/// ```
/// use plimsoll_number::{Context, Float, split};
/// let mut c = Context::new(53).unwrap();
/// let [(whole, _), (rest, _)] = split(&Float::from(-2.75), &mut c).unwrap();
/// assert_eq!((whole, rest), (Float::from(-2), Float::from(-0.75)));
/// ```
pub fn split(x: &Float, c: &mut Context) -> Result<[(Float, Ordering); 2]> {
    Ok([to_whole_first(x, Whole::By(Round::Zero), c)?, fraction_of(x, c)?])
}
