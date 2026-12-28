//! Sums and differences.

use crate::context::Context;
use crate::float::{Float, Kind, Part, digits_for};
use crate::round::Raw;
use crate::short::with_count;
use plimsoll_base::Result;
use plimsoll_digits::{add_one, add_to as add_digits, shift_left, subtract_from, subtract_one};
use std::cmp::Ordering::{self, Equal, Less};

/// `a + b`, and the direction in which it was rounded.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, add};
/// let mut c = Context::new(53).unwrap();
/// let (sum, direction) = add(&Float::from(0.1), &Float::from(0.2), &mut c).unwrap();
/// assert_eq!(sum.to_f64(Round::Nearest), 0.1 + 0.2);
/// assert!(direction.is_gt());
/// ```
pub fn add(a: &Float, b: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = add_to(&mut out, a, b, c)?;
    Ok((out, direction))
}

/// `a - b`, and the direction in which it was rounded.
///
/// ```
/// use plimsoll_number::{Context, Float, sub};
/// let mut c = Context::new(53).unwrap();
/// let (zero, direction) = sub(&Float::from(0.1), &Float::from(0.1), &mut c).unwrap();
/// assert!(zero.is_zero() && direction.is_eq());
/// ```
pub fn sub(a: &Float, b: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = sub_to(&mut out, a, b, c)?;
    Ok((out, direction))
}

/// `a + b`, written into a number that exists already.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, add_to};
/// let mut c = Context::new(53).unwrap();
/// let mut sum = Float::default();
/// add_to(&mut sum, &Float::from(2), &Float::from(3), &mut c).unwrap();
/// assert_eq!(sum.to_f64(Round::Nearest), 5.0);
/// ```
#[inline]
pub fn add_to(out: &mut Float, a: &Float, b: &Float, c: &mut Context) -> Result<Ordering> {
    signed_sum(out, a, b, b.is_negative, c)
}

/// `a - b`, written into a number that exists already.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, sub_to};
/// let mut c = Context::new(53).unwrap();
/// let mut difference = Float::default();
/// sub_to(&mut difference, &Float::from(2), &Float::from(3), &mut c).unwrap();
/// assert_eq!(difference.to_f64(Round::Nearest), -1.0);
/// ```
#[inline]
pub fn sub_to(out: &mut Float, a: &Float, b: &Float, c: &mut Context) -> Result<Ordering> {
    signed_sum(out, a, b, !b.is_negative, c)
}

/// `a + b`, where `b` gets another sign.
#[inline(always)]
fn signed_sum(
    out: &mut Float,
    a: &Float,
    b: &Float,
    is_negative: bool,
    c: &mut Context,
) -> Result<Ordering> {
    // The general code refuses a precision of 0.
    if (1..=64).contains(&c.precision) {
        return crate::short::add_one(out, a, b, is_negative, c);
    }
    with_count!(c, short::add(out, a, b, is_negative, c), add_any(out, a, b, is_negative, c))
}

/// The sum of two numbers of any kind and length.
#[inline(never)]
pub(crate) fn add_any(
    out: &mut Float,
    a: &Float,
    b: &Float,
    is_negative: bool,
    c: &mut Context,
) -> Result<Ordering> {
    if a.kind == Kind::Regular && b.kind == Kind::Regular {
        return add_parts(out, a.part(), Part { is_negative, ..b.part() }, c);
    }
    special_sum(out, a, b, is_negative, c)
}

/// The sum when at least one of the two is not regular.
#[cold]
fn special_sum(
    out: &mut Float,
    a: &Float,
    b: &Float,
    is_negative: bool,
    c: &mut Context,
) -> Result<Ordering> {
    use Kind::{Infinite, Nan, Regular, Zero};
    Ok(match (a.kind, b.kind) {
        (Nan, _) | (_, Nan) => c.not_a_number(out),
        (Infinite, Infinite) if a.is_negative != is_negative => c.not_a_number(out),
        (Infinite, _) => c.infinite(out, a.is_negative),
        (_, Infinite) => c.infinite(out, is_negative),
        (Zero, Zero) if a.is_negative == is_negative => c.zero(out, is_negative, Equal),
        (Zero, Zero) => c.zero(out, c.sign_of_zero(), Equal),
        (Regular, _) => return c.round_part(out, a.part()),
        (_, Regular) => return c.round_part(out, Part { is_negative, ..b.part() }),
    })
}

/// `x + y`, where `y` comes from a type whose zero has no sign, such as a whole number.
///
/// Adding such a zero changes nothing, not even the sign of a zero.
///
/// ```
/// use plimsoll_number::{Context, Float, add_exact};
/// let mut c = Context::new(53).unwrap();
/// assert!(add_exact(&Float::zero(true), &Float::from(0), &mut c).unwrap().0.is_negative());
/// ```
pub fn add_exact(x: &Float, y: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    if y.is_zero() { crate::convert::round(x, c) } else { add(x, y, c) }
}

/// `x - y`, where `y` comes from a type whose zero has no sign.
///
/// ```
/// use plimsoll_number::{Context, Float, sub_exact};
/// let mut c = Context::new(53).unwrap();
/// assert!(sub_exact(&Float::zero(true), &Float::from(0), &mut c).unwrap().0.is_negative());
/// ```
pub fn sub_exact(x: &Float, y: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    if y.is_zero() { crate::convert::round(x, c) } else { sub(x, y, c) }
}

/// `y - x`, where `y` comes from a type whose zero has no sign.
///
/// ```
/// use plimsoll_number::{Context, Float, exact_sub};
/// let mut c = Context::new(53).unwrap();
/// assert!(exact_sub(&Float::from(0), &Float::zero(false), &mut c).unwrap().0.is_negative());
/// ```
pub fn exact_sub(y: &Float, x: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    if y.is_zero() { crate::convert::neg(x, c) } else { sub(y, x, c) }
}

impl Context {
    /// Rounds a number that is known exactly.
    pub(crate) fn round_part(&mut self, out: &mut Float, a: Part<'_>) -> Result<Ordering> {
        let Part { is_negative, exponent, digits } = a;
        self.finish(out, Raw { is_negative, exponent, digits, is_more: false })
    }

    /// Rounds a number whose size is a tiny bit larger or smaller. "Tiny" means less than the last bit of
    /// `a`, and less than half of the last bit of the result.
    pub(crate) fn round_beside(
        &mut self,
        out: &mut Float,
        a: Part<'_>,
        is_larger: bool,
    ) -> Result<Ordering> {
        let Part { is_negative, exponent, digits } = a;
        if is_larger {
            return self.finish(out, Raw { is_negative, exponent, digits, is_more: true });
        }
        // One unit less in a digit that lies below both, and then the tiny bit more. Bits that are empty at
        // the top take room from that digit, so there is a second one.
        let empty = digits.len();
        let digits = plimsoll_digits::trim(digits);
        let exponent = exponent - 64 * (empty - digits.len()) as i64;
        let count = digits.len().max(digits_for(self.precision)) + 2;
        let mut work = self.work(count)?;
        work[count - digits.len()..].copy_from_slice(digits);
        subtract_one(&mut work);
        let raw = Raw { is_negative, exponent, digits: &work, is_more: true };
        let direction = self.finish(out, raw);
        self.give_back(work);
        direction
    }
}

/// The sum of two regular numbers.
pub(crate) fn add_parts(
    out: &mut Float,
    a: Part<'_>,
    b: Part<'_>,
    c: &mut Context,
) -> Result<Ordering> {
    let (a, b) = if a.exponent < b.exponent { (b, a) } else { (a, b) };
    let gap = a.exponent.abs_diff(b.exponent);
    // If b lies below the last digit of a and below a whole digit after the result, it only counts as
    // "tiny". This also bounds the memory that the other case needs.
    let reach = a.digits.len().max(digits_for(c.precision) + 1);
    if gap / 64 >= reach as u64 {
        return c.round_beside(out, a, a.is_negative == b.is_negative);
    }
    let (skip, shift) = ((gap / 64) as usize, (gap % 64) as u32);
    let lowest = a.digits.len().max(skip + b.digits.len() + usize::from(shift > 0));
    // One more digit at the top takes the carry.
    let mut work = c.work(lowest + 1)?;
    work[lowest - a.digits.len()..lowest].copy_from_slice(a.digits);
    let mut moved = c.moved(b.digits, shift)?;
    let place = lowest - skip - moved.len();
    let mut is_negative = a.is_negative;
    if a.is_negative == b.is_negative {
        add_digits(&mut work[place..], &moved);
    } else if subtract_from(&mut work[place..], &moved) {
        // b was larger, so this is 2^64n minus the size. That happens only for equal exponents.
        is_negative = b.is_negative;
        work.iter_mut().for_each(|digit| *digit = !*digit);
        add_one(&mut work);
    }
    moved.clear();
    let is_zero = work.iter().all(|&digit| digit == 0);
    let direction = if is_zero {
        Ok(c.zero(out, c.sign_of_zero(), Equal))
    } else {
        // The digit at the top has the exponent that is 64 higher.
        let raw = Raw { is_negative, exponent: a.exponent + 64, digits: &work, is_more: false };
        c.finish(out, raw)
    };
    c.give_back(work);
    direction
}

impl Context {
    /// Digits moved down by less than 64 bits, with one more digit below if there is a shift.
    fn moved(&mut self, digits: &[u64], shift: u32) -> Result<Vec<u64>> {
        let mut moved = Vec::new();
        crate::float::reserve(&mut moved, digits.len() + 1)?;
        if shift == 0 {
            moved.extend_from_slice(digits);
        } else {
            moved.resize(digits.len() + 1, 0);
            let top = shift_left(&mut moved, digits, 64 - shift);
            moved[digits.len()] = top;
        }
        Ok(moved)
    }
}

/// Compares the sizes of two regular numbers.
pub(crate) fn compare_sizes(a: Part<'_>, b: Part<'_>) -> Ordering {
    let digits = || {
        // The longer one is larger if the other one ends before they differ and more than zeros follow.
        let common = a.digits.len().min(b.digits.len());
        let (a_low, a_high) = a.digits.split_at(a.digits.len() - common);
        let (b_low, b_high) = b.digits.split_at(b.digits.len() - common);
        let is_over = |low: &[u64]| low.iter().any(|&digit| digit != 0);
        a_high.iter().rev().cmp(b_high.iter().rev()).then(is_over(a_low).cmp(&is_over(b_low)))
    };
    debug_assert!(Less < Equal);
    a.exponent.cmp(&b.exponent).then_with(digits)
}
