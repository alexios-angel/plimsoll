//! Quotients.

use crate::context::Context;
use crate::float::{Float, Kind, Part, digits_for, reserve};
use crate::round::Raw;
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
    divide_with_rest(out, a, b, false, c)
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
    let mut above = Vec::new();
    reserve(&mut above, length)?;
    let missing = length.saturating_sub(a.digits.len());
    let (cut, used) = a.digits.split_at(a.digits.len().saturating_sub(length));
    above.resize(missing, 0);
    above.extend_from_slice(used);
    let mut quotient = c.work(count)?;
    let mut rest = Vec::new();
    reserve(&mut rest, length + 1)?;
    rest.resize(length + 1, 0);
    plimsoll_digits::divide(&mut quotient, &mut rest, &above, b.digits, &c.limits)?;
    // Digits of a that were cut off are less than one unit of the quotient, like the remainder.
    let is_more = is_cut || rest[..b.digits.len()].iter().chain(cut).any(|&digit| digit != 0);
    let raw = Raw {
        is_negative: a.is_negative != b.is_negative,
        // Both are fractions, so the quotient has its point below the digit at the top.
        exponent: a.exponent - b.exponent + 64,
        digits: &quotient,
        is_more,
    };
    let direction = c.finish(out, raw);
    c.give_back(quotient);
    direction
}
