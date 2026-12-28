//! Sums and differences.

use crate::context::Context;
use crate::float::{Float, Kind, Part};
use crate::round::{Below, Raw};
use crate::short::with_count;
use plimsoll_base::{Memory, Result};
use plimsoll_digits::{
    add_one, add_to as add_digits, combine_shifted, shift_left, shift_left_in, shift_right,
    subtract_from, subtract_one,
};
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
    with_count!(longer c, short::add(out, a, b, is_negative, c), add_any(out, a, b, is_negative, c))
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
        let count = c.digits()?;
        let (x, y) = (a.part(), Part { is_negative, ..b.part() });
        if x.digits.len() == count
            && y.digits.len() == count
            && let Some(direction) = add_equal(out, x, y, c)?
        {
            return Ok(direction);
        }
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
    match (a.kind, b.kind) {
        (Nan, _) | (_, Nan) => c.not_a_number(out),
        (Infinite, Infinite) if a.is_negative != is_negative => c.not_a_number(out),
        (Infinite, _) => c.infinite(out, a.is_negative),
        (_, Infinite) => c.infinite(out, is_negative),
        (Zero, Zero) if a.is_negative == is_negative => c.zero(out, is_negative, Equal),
        (Zero, Zero) => c.zero(out, c.sign_of_zero(), Equal),
        (Regular, _) => c.round_part(out, a.part()),
        (_, Regular) => c.round_part(out, Part { is_negative, ..b.part() }),
    }
}

/// `x + y`, where `y` comes from a type whose zero has no sign, such as a whole number.
///
/// Adding such a zero changes nothing, not even the sign of a zero.
///
/// ```
/// use plimsoll_number::{Context, Float, add_whole};
/// let mut c = Context::new(53).unwrap();
/// assert!(add_whole(&Float::zero(true), &Float::from(0), &mut c).unwrap().0.is_negative());
/// ```
pub fn add_whole(x: &Float, y: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    if y.is_zero() { crate::convert::round(x, c) } else { add(x, y, c) }
}

/// `x - y`, where `y` comes from a type whose zero has no sign, such as a whole number.
///
/// ```
/// use plimsoll_number::{Context, Float, sub_whole};
/// let mut c = Context::new(53).unwrap();
/// assert!(sub_whole(&Float::zero(true), &Float::from(0), &mut c).unwrap().0.is_negative());
/// ```
pub fn sub_whole(x: &Float, y: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    if y.is_zero() { crate::convert::round(x, c) } else { sub(x, y, c) }
}

/// `y - x`, where `y` comes from a type whose zero has no sign, such as a whole number.
///
/// ```
/// use plimsoll_number::{Context, Float, whole_sub};
/// let mut c = Context::new(53).unwrap();
/// assert!(whole_sub(&Float::from(0), &Float::zero(false), &mut c).unwrap().0.is_negative());
/// ```
pub fn whole_sub(y: &Float, x: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    if y.is_zero() { crate::convert::neg(x, c) } else { sub(y, x, c) }
}

impl Context {
    /// Rounds a number that is known exactly.
    #[inline(always)]
    pub(crate) fn round_part(&mut self, out: &mut Float, a: Part<'_>) -> Result<Ordering> {
        let Part { is_negative, exponent, digits } = a;
        round_digits(out, digits, exponent, is_negative, self)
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
        let exponent = exponent.saturating_sub(64 * (empty - digits.len()) as i64);
        let count = digits.len().max(self.digits()?) + 2;
        let mut work = self.work(count)?;
        work[count - digits.len()..].copy_from_slice(digits);
        subtract_one(&mut work);
        let raw = Raw { is_negative, exponent, digits: &work, is_more: true };
        let direction = self.finish(out, raw);
        self.give_back(work);
        direction
    }
}

/// Rounds ±0.digits * 2^exponent. The arguments are single words, which stay in registers.
#[inline]
fn round_digits(
    out: &mut Float,
    digits: &[u64],
    exponent: i64,
    is_negative: bool,
    c: &mut Context,
) -> Result<Ordering> {
    with_count!(
        longer c,
        short::round(out, digits, exponent, is_negative, c),
        c.finish(out, Raw { is_negative, exponent, digits, is_more: false })
    )
}

/// The sum of two regular numbers that have as many digits as the result, without a list for the work. Gives
/// nothing in the rare cases that the general code has to do.
#[inline]
fn add_equal(
    out: &mut Float,
    a: Part<'_>,
    b: Part<'_>,
    c: &mut Context,
) -> Result<Option<Ordering>> {
    // The larger number comes first.
    let (a, b) = if compare_sizes(a, b) == Less { (b, a) } else { (a, b) };
    let gap = a.exponent.abs_diff(b.exponent);
    let count = a.digits.len();
    if gap / 64 >= count as u64 {
        return Ok(None);
    }
    let (skip, shift) = ((gap / 64) as usize, (gap % 64) as u32);
    let digits = out.prepare(c.precision, &c.limits)?;
    // b moves down. What falls off below is kept in `next` and `is_more`.
    let (lost, kept) = b.digits.split_at(skip);
    let after = kept[0];
    let (mut next, mut is_more) = match lost.split_last() {
        None => (after << 1 << (63 - shift), false),
        Some((&first, rest)) => (
            first >> shift | after << 1 << (63 - shift),
            first << 1 << (63 - shift) != 0 || rest.iter().any(|&digit| digit != 0),
        ),
    };
    let mut exponent = a.exponent;
    if a.is_negative == b.is_negative {
        if combine_shifted::<false>(digits, a.digits, kept, shift, false) {
            is_more |= next & 1 == 1;
            next = next >> 1 | digits[0] << 63;
            shift_right(digits, 1);
            digits[count - 1] |= 1 << 63;
            exponent += 1;
        }
    } else {
        // 0 minus what is below, where "more" takes one unit of `next` and leaves something positive.
        let is_borrow = next != 0 || is_more;
        next = next.wrapping_neg().wrapping_sub(is_more.into());
        combine_shifted::<true>(digits, a.digits, kept, shift, is_borrow);
        let shift = digits[count - 1].leading_zeros();
        if shift == 64 {
            // More than a digit has cancelled out, or everything. What was written so far is not a number.
            out.set_special(Kind::Zero, false, 1);
            return Ok(None);
        }
        if shift > 0 {
            shift_left_in(digits, next, shift);
            next <<= shift;
            exponent -= i64::from(shift);
        }
    }
    out.is_negative = a.is_negative;
    out.exponent = exponent;
    c.finish_here(out, Below { next, is_more }).map(Some)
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
    let reach = a.digits.len().max(c.digits()? + 1);
    if gap / 64 >= reach as u64 {
        return c.round_beside(out, a, a.is_negative == b.is_negative);
    }
    let (skip, shift) = ((gap / 64) as usize, (gap % 64) as u32);
    let lowest = a.digits.len().max(skip + b.digits.len() + usize::from(shift > 0));
    // One more digit at the top takes the carry.
    let mut work = c.work(lowest + 1)?;
    let is_sum = a.is_negative == b.is_negative;
    let is_below = if lowest == a.digits.len() {
        combine(&mut work, a.digits, b.digits, (skip, shift), is_sum)
    } else {
        work[lowest - a.digits.len()..lowest].copy_from_slice(a.digits);
        let moved = c.moved(b.digits, shift)?;
        let place = lowest - skip - moved.len();
        if is_sum {
            add_digits(&mut work[place..], &moved)
        } else {
            subtract_from(&mut work[place..], &moved)
        }
    };
    let mut is_negative = a.is_negative;
    if is_below {
        // b was larger, so this is 2^64n minus the size. That happens only for equal exponents.
        is_negative = b.is_negative;
        negate(&mut work);
    }
    let is_zero = work.iter().all(|&digit| digit == 0);
    let direction = if is_zero {
        c.zero(out, c.sign_of_zero(), Equal)
    } else {
        // The digit at the top has the exponent that is 64 higher.
        let exponent = a.exponent.saturating_add(64);
        let raw = Raw { is_negative, exponent, digits: &work, is_more: false };
        c.finish(out, raw)
    };
    c.give_back(work);
    direction
}

/// Turns 2^64n - x into x.
pub(crate) fn negate(digits: &mut [u64]) {
    digits.iter_mut().for_each(|digit| *digit = !*digit);
    add_one(digits);
}

/// `out = a + b / 2^gap`, or minus, in one pass. `out` has one more digit than a. Says whether the result is below 0.
///
/// If b reaches below the lowest digit of a, the result is too small by at most one unit of that digit.
#[inline]
pub(crate) fn combine(
    out: &mut [u64],
    a: &[u64],
    mut b: &[u64],
    (skip, shift): (usize, u32),
    is_sum: bool,
) -> bool {
    let room = a.len() - skip;
    // The lowest digit of b comes to this place, and the bits that the shift moves out of it to the one below.
    let place = room.saturating_sub(b.len());
    let mut carry = false;
    if b.len() + usize::from(shift > 0) > room {
        b = &b[b.len().saturating_sub(room)..];
        // What falls off is less than one unit, and a difference would be too large without it.
        carry = !is_sum;
    } else if shift == 0 {
        out[..place].copy_from_slice(&a[..place]);
    } else {
        let below = b[0] << (64 - shift);
        out[..place - 1].copy_from_slice(&a[..place - 1]);
        (out[place - 1], carry) = if is_sum {
            a[place - 1].overflowing_add(below)
        } else {
            a[place - 1].overflowing_sub(below)
        };
    }
    let (out, top) = out[place..].split_at_mut(a.len() - place);
    if is_sum {
        top[0] = combine_shifted::<false>(out, &a[place..], b, shift, carry).into();
        return false;
    }
    let is_below = combine_shifted::<true>(out, &a[place..], b, shift, carry);
    top[0] = if is_below { u64::MAX } else { 0 };
    is_below
}

impl Context {
    /// Digits moved down by less than 64 bits, with one more digit below if there is a shift.
    fn moved(&mut self, digits: &[u64], shift: u32) -> Result<Memory<u64>> {
        let mut moved = self.limits.list(digits.len() + 1)?;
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
    a.exponent.cmp(&b.exponent).then_with(|| compare_digits(a.digits, b.digits))
}

/// Compares two numbers below one that start with their highest digit.
#[inline]
pub(crate) fn compare_digits(a: &[u64], b: &[u64]) -> Ordering {
    let common = a.len().min(b.len());
    let (a_low, a_high) = a.split_at(a.len() - common);
    let (b_low, b_high) = b.split_at(b.len() - common);
    for (a, b) in a_high.iter().rev().zip(b_high.iter().rev()) {
        if a != b {
            return a.cmp(b);
        }
    }
    // The longer one is larger if more than zeros follow.
    let is_over = |low: &[u64]| low.iter().any(|&digit| digit != 0);
    is_over(a_low).cmp(&is_over(b_low))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Round;
    use plimsoll_base::{Limits, Random};

    /// A number whose digits are random, or often all ones or zeros, which gives long carries.
    fn number(random: &mut Random, count: usize, unused: u32, exponent: i64) -> Float {
        let kind = random.word() as usize % 3;
        let mut digits = random.digits(count, kind);
        digits[count - 1] |= 1 << 63;
        digits[0] = digits[0] >> unused << unused;
        let mut x = Float::default();
        x.prepare(64 * count as u64 - u64::from(unused), &Limits::none())
            .unwrap()
            .copy_from_slice(&digits);
        (x.kind, x.exponent, x.is_negative) = (Kind::Regular, exponent, random.word() & 1 == 1);
        x
    }

    /// Every short way gives what the general code gives.
    #[test]
    fn short_ways_agree_with_the_general_code() {
        let mut random = Random::new(7);
        let roundings = [Round::Nearest, Round::Zero, Round::Up, Round::Down, Round::Away];
        for i in 0..60_000usize {
            let count = 1 + i % 40;
            let unused = [0, 1, 11, 63][i / 40 % 4];
            // Most gaps are small, some pass whole digits, and some more than all of them.
            let gap = match i % 5 {
                0 => 0,
                1 | 2 => random.word() % 70,
                3 => random.word() % (64 * count as u64 + 70),
                _ => random.word() % 3,
            } as i64;
            let a = number(&mut random, count, unused, 0);
            let mut b = number(&mut random, count, unused, if i % 2 == 0 { gap } else { -gap });
            if i % 11 == 0 {
                // Nearly the same digits, so that most of them cancel out.
                b.clone_from(&a);
                b.is_negative = !a.is_negative;
                b.digits.get_mut()[(i / 11) % count] ^= 1 << (63 - unused.max(1));
                b.digits.get_mut()[count - 1] |= 1 << 63;
            }
            let mut c = Context::new(a.precision()).unwrap();
            c.rounding = roundings[i % 7 % 5];
            let mut general = c.clone();
            let (mut fast, mut slow) = (Float::default(), Float::default());
            let direction = add_to(&mut fast, &a, &b, &mut c).unwrap();
            let expected = add_parts(&mut slow, a.part(), b.part(), &mut general).unwrap();
            assert_eq!(direction, expected, "{a:?} + {b:?}");
            assert_eq!((fast.kind, fast.exponent), (slow.kind, slow.exponent), "{a:?} + {b:?}");
            assert_eq!(fast.part().digits, slow.part().digits, "{a:?} + {b:?}");
            assert_eq!(fast.is_negative, slow.is_negative, "{a:?} + {b:?}");
            assert_eq!(c.flags, general.flags, "{a:?} + {b:?}");
        }
    }

    /// Zeros below a number change nothing, but decide which code adds it.
    #[test]
    fn one_pass_agrees_with_separate_steps() {
        let mut random = Random::new(8);
        let roundings = [Round::Nearest, Round::Zero, Round::Up, Round::Down, Round::Away];
        for i in 0..40_000usize {
            let count = 1 + random.below(20);
            let length = 1 + random.below(24);
            let gap = random.below([1, 64 * count, 700][i % 3]) as i64;
            let a = number(&mut random, length, 0, gap);
            let mut b = number(&mut random, count, 0, 0);
            if i % 7 == 0 {
                b.clone_from(&a);
                b.is_negative ^= i % 2 == 0;
            }
            let mut c = Context::new(1 + random.below(1500) as u64).unwrap();
            c.rounding = roundings[i % 5];
            let longer = |x: &Float| [&[0; 40], x.digits()].concat();
            let (more_a, more_b) = (longer(&a), longer(&b));
            let (mut one, mut many) = (Float::default(), Float::default());
            let x = Part { digits: &more_a, ..a.part() };
            let y = Part { digits: &more_b, ..b.part() };
            let direction = add_parts(&mut one, x, b.part(), &mut c).unwrap();
            let expected = add_parts(&mut many, a.part(), y, &mut c).unwrap();
            assert_eq!(direction, expected, "{a:?} + {b:?}");
            assert_eq!((one.kind, one.exponent), (many.kind, many.exponent), "{a:?} + {b:?}");
            assert_eq!(one.part().digits, many.part().digits, "{a:?} + {b:?}");
            assert_eq!(one.is_negative, many.is_negative, "{a:?} + {b:?}");
        }
    }
}
