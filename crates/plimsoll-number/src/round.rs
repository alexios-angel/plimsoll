//! The one place where results are rounded, checked against the exponent range, and flagged.
//!
//! The rules for overflow and underflow are MPFR's: a result is rounded first as if every exponent were
//! allowed. Only then does its exponent count. (Fousse, Hanrot, Lefèvre, Pélissier and Zimmermann,
//! "MPFR: A multiple-precision binary floating-point library with correct rounding", ACM Transactions on
//! Mathematical Software 33, 2007.)

use crate::context::{Context, Round, no_precision};
use crate::float::{Float, Kind, digits_for};
use plimsoll_base::Result;
use std::cmp::Ordering::{self, Equal, Greater, Less};

/// A result before it is rounded: its size is `0.digits * 2^exponent`, or a little more if `is_more`.
///
/// Zeros at the top are allowed. "A little" is less than one unit of the lowest digit.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Raw<'a> {
    pub is_negative: bool,
    pub exponent: i64,
    pub digits: &'a [u64],
    pub is_more: bool,
}

/// The direction of a rounded result, seen from the true one.
#[inline(always)]
pub(crate) fn direction(has_grown: bool, is_negative: bool) -> Ordering {
    if has_grown == is_negative { Less } else { Greater }
}

impl Context {
    /// Rounds a result that is not zero to the precision of the context.
    #[inline]
    pub(crate) fn finish(&mut self, out: &mut Float, raw: Raw<'_>) -> Result<Ordering> {
        self.finish_at(out, raw, self.precision)
    }

    /// Rounds a result that is not zero to its first `kept` bits. The bits after those, up to the
    /// precision of the context, become zeros. `kept` is from 1 to the precision.
    pub(crate) fn finish_at(
        &mut self,
        out: &mut Float,
        raw: Raw<'_>,
        kept: u64,
    ) -> Result<Ordering> {
        let digits = plimsoll_digits::trim(raw.digits);
        let zeros = raw.digits.len() - digits.len();
        let Some(top) = digits.last() else {
            debug_assert!(false, "a zero has no digits to round");
            return self.zero(out, raw.is_negative, Equal);
        };
        let shift = top.leading_zeros();
        out.is_negative = raw.is_negative;
        // A sum of products may have an exponent at the very end of a word, far outside of every range.
        out.exponent = raw.exponent.saturating_sub(64 * zeros as i64 + i64::from(shift));
        let to = out.prepare(self.precision, &self.limits)?;
        let unused = to.len() - digits_for(kept);
        let (low, to) = to.split_at_mut(unused);
        if !low.is_empty() {
            low.fill(0);
        }
        let below = copy_top(to, digits, shift);
        let is_more = raw.is_more || below.is_more;
        let (direction, is_carry) =
            round_digits(to, below.next, is_more, kept, self.rounding, raw.is_negative);
        if is_carry {
            if let Some(top) = to.last_mut() {
                *top = 1 << 63;
            }
            out.exponent += 1;
        }
        self.check_range(out, direction)
    }

    /// Rounds a result whose digits are in their place already, with the highest bit set. `below` is what
    /// follows after them.
    #[inline(always)]
    pub(crate) fn finish_here(&mut self, out: &mut Float, below: Below) -> Result<Ordering> {
        let (precision, rounding, is_negative) = (self.precision, self.rounding, out.is_negative);
        let digits = out.digits.get_mut();
        let (direction, is_carry) =
            round_digits(digits, below.next, below.is_more, precision, rounding, is_negative);
        if is_carry {
            if let Some(top) = digits.last_mut() {
                *top = 1 << 63;
            }
            out.exponent += 1;
        }
        self.check_range(out, direction)
    }

    /// Looks at the exponent of a rounded result, and raises the flags.
    #[inline(always)]
    pub(crate) fn check_range(&mut self, out: &mut Float, direction: Ordering) -> Result<Ordering> {
        if out.exponent > self.exponents.max() {
            return self.overflow(out, out.is_negative);
        }
        if out.exponent < self.exponents.min() {
            return self.too_small(out, direction);
        }
        if direction != Equal && !self.flags.inexact {
            self.flags.inexact = true;
        }
        Ok(direction)
    }

    #[cold]
    fn too_small(&mut self, out: &mut Float, direction: Ordering) -> Result<Ordering> {
        // The middle between 0 and the smallest number has the exponent min - 1, and is a power of two.
        // What is at most as large goes to zero. A size that was rounded down to the middle was larger.
        let was_larger = direction == self::direction(false, out.is_negative);
        let is_middle = out.min_precision() == 1 && !was_larger;
        let goes_up = out.exponent == self.exponents.min() - 1 && !is_middle;
        self.underflow(out, out.is_negative, goes_up)
    }

    /// A result that is too large for the exponent range.
    #[cold]
    pub(crate) fn overflow(&mut self, out: &mut Float, is_negative: bool) -> Result<Ordering> {
        self.flags.overflow = true;
        self.flags.inexact = true;
        let grows = self.rounding.grows(is_negative).unwrap_or(true);
        if grows {
            self.special(out, Kind::Infinite, is_negative)?;
        } else {
            self.largest(out, is_negative)?;
        }
        Ok(direction(grows, is_negative))
    }

    /// A result that is too small for the exponent range, but not zero. `goes_up` says what the rounding
    /// to the nearest does.
    #[cold]
    pub(crate) fn underflow(
        &mut self,
        out: &mut Float,
        is_negative: bool,
        goes_up: bool,
    ) -> Result<Ordering> {
        self.flags.underflow = true;
        self.flags.inexact = true;
        let grows = self.rounding.grows(is_negative).unwrap_or(goes_up);
        if grows {
            self.smallest(out, is_negative)?;
        } else {
            self.special(out, Kind::Zero, is_negative)?;
        }
        Ok(direction(grows, is_negative))
    }

    /// The largest number that the context allows.
    pub(crate) fn largest(&self, out: &mut Float, is_negative: bool) -> Result<()> {
        let digits = out.prepare(self.precision, &self.limits)?;
        digits.fill(u64::MAX);
        if let Some(low) = digits.first_mut() {
            *low <<= unused_bits(self.precision);
        }
        out.is_negative = is_negative;
        out.exponent = self.exponents.max();
        Ok(())
    }

    /// The smallest number above zero that the context allows.
    pub(crate) fn smallest(&self, out: &mut Float, is_negative: bool) -> Result<()> {
        self.power_of_two(out, is_negative, self.exponents.min())
    }

    /// The number ±0.1 * 2^exponent, which is not checked against the range.
    pub(crate) fn power_of_two(
        &self,
        out: &mut Float,
        is_negative: bool,
        exponent: i64,
    ) -> Result<()> {
        let digits = out.prepare(self.precision, &self.limits)?;
        digits.fill(0);
        if let Some(top) = digits.last_mut() {
            *top = 1 << 63;
        }
        out.is_negative = is_negative;
        out.exponent = exponent;
        Ok(())
    }

    /// A result without digits. It has a precision like every other one, so 0 is an error here, too.
    fn special(&self, out: &mut Float, kind: Kind, is_negative: bool) -> Result<()> {
        if self.precision == 0 {
            return Err(no_precision());
        }
        out.set_special(kind, is_negative, self.precision);
        Ok(())
    }

    /// Zero, either exactly or as a rounded result.
    pub(crate) fn zero(
        &mut self,
        out: &mut Float,
        is_negative: bool,
        direction: Ordering,
    ) -> Result<Ordering> {
        self.special(out, Kind::Zero, is_negative)?;
        self.flags.inexact |= direction != Equal;
        Ok(direction)
    }

    /// An exact infinity.
    pub(crate) fn infinite(&mut self, out: &mut Float, is_negative: bool) -> Result<Ordering> {
        self.special(out, Kind::Infinite, is_negative)?;
        Ok(Equal)
    }

    /// Something finite divided by zero, or the like.
    pub(crate) fn pole(&mut self, out: &mut Float, is_negative: bool) -> Result<Ordering> {
        self.flags.divide_by_zero = true;
        self.infinite(out, is_negative)
    }

    /// Not a number.
    pub(crate) fn not_a_number(&mut self, out: &mut Float) -> Result<Ordering> {
        self.flags.nan = true;
        self.special(out, Kind::Nan, false)?;
        Ok(Equal)
    }

    /// The sign of a sum that is exactly zero although its terms were not all zeros of one sign.
    pub(crate) fn sign_of_zero(&self) -> bool {
        self.rounding == Round::Down
    }
}

/// Whether a result rounds in the same way as the exact one, which is larger by less than `error` units of the
/// second digit. If so, the exact one is neither a number of `precision` bits nor halfway between two.
///
/// There are at least two digits more than the result has. If the highest one is 0, this gives up.
pub(crate) fn is_settled(digits: &[u64], precision: u64, error: u64) -> bool {
    let Some(top) = digits.last().filter(|&&top| top != 0) else { return false };
    // The 64 bits after those that are kept.
    let kept = precision + u64::from(top.leading_zeros());
    let (skip, shift) = ((kept / 64) as usize, (kept % 64) as u32);
    let Some(&[low, high]) = digits[..digits.len() - skip].last_chunk() else { return false };
    let next = high << shift | low >> 1 >> (63 - shift);
    // If the second digit is `high`, one unit of it is 2^shift units here. If it is `low` or below, all of them
    // together are less than `error`. One more is for what was cut off below.
    let scale = if skip + 2 == digits.len() { shift } else { 0 };
    if scale + 3 > error.leading_zeros() {
        return false;
    }
    let room = (error << scale) + 1;
    // The exact bits must be neither 0 nor a half, and not reach the next of these two. Without the highest bit,
    // both look like 0.
    next << 1 != 0 && (next << 1).checked_add(room << 1).is_some()
}

/// How many bits of the lowest digit a number of this precision doesn't use.
#[inline(always)]
pub(crate) fn unused_bits(precision: u64) -> u32 {
    (precision.wrapping_neg() & 63) as u32
}

/// What lies below the digits that a result keeps: the next 64 bits, and whether anything follows.
pub(crate) struct Below {
    pub next: u64,
    pub is_more: bool,
}

/// Fills `to` from the top with `digits`, moved up by `shift` bits. Zeros follow when there are too few.
#[inline]
fn copy_top(to: &mut [u64], digits: &[u64], shift: u32) -> Below {
    if to.len() > digits.len() {
        let missing = to.len() - digits.len();
        to[..missing].fill(0);
        plimsoll_digits::shift_left(&mut to[missing..], digits, shift);
        return Below { next: 0, is_more: false };
    }
    let (rest, kept) = digits.split_at(digits.len() - to.len());
    plimsoll_digits::shift_left(to, kept, shift);
    let Some((&next, rest)) = rest.split_last() else {
        return Below { next: 0, is_more: false };
    };
    if shift == 0 {
        return Below { next, is_more: rest.iter().any(|&digit| digit != 0) };
    }
    to[0] |= next >> (64 - shift);
    let after = rest.last().copied().unwrap_or(0);
    let is_more = after << shift != 0 || rest.iter().rev().skip(1).any(|&digit| digit != 0);
    Below { next: next << shift | after >> (64 - shift), is_more }
}

/// Rounds a number whose highest bit is set to its first `bits` bits, which fill all digits of `to`. Gives
/// the direction, and whether all bits were ones and have turned into zeros.
#[inline(always)]
fn round_digits(
    to: &mut [u64],
    next: u64,
    is_more: bool,
    bits: u64,
    rounding: Round,
    is_negative: bool,
) -> (Ordering, bool) {
    let unused = unused_bits(bits);
    let low = to[0];
    // The bits that are cut off, moved to the top of a word, and whether more of them are not 0.
    let (cut, is_more) =
        if unused == 0 { (next, is_more) } else { (low << (64 - unused), is_more || next != 0) };
    to[0] = low >> unused << unused;
    if cut == 0 && !is_more {
        return (Equal, false);
    }
    let grows = rounding.grows(is_negative).unwrap_or_else(|| {
        let is_odd = low >> unused & 1 == 1;
        cut > 1 << 63 || cut == 1 << 63 && (is_more || is_odd)
    });
    if !grows {
        return (direction(false, is_negative), false);
    }
    let (sum, mut carry) = to[0].overflowing_add(1 << unused);
    to[0] = sum;
    if carry {
        carry = plimsoll_digits::add_one(&mut to[1..]);
    }
    (direction(true, is_negative), carry)
}

/// Rounds a result once more as if the smallest exponents of the context were those of subnormal numbers, which have
/// fewer bits. `direction` is how the result was rounded so far, and the context must still have the rounding with
/// which it was computed. Gives the number and the direction that belongs to both roundings together.
///
/// With the precision and the exponent range of an IEEE format, this gives the results of that format. If rounding
/// leads beyond the largest exponent, the number overflows as usual, which MPFR leaves undefined.
///
/// ```
/// use plimsoll_number::{Context, ExponentRange, Float, Round, div, subnormalize};
/// let mut c = Context::new(53).unwrap();
/// c.exponents = ExponentRange::new(-1073, 1024).unwrap();
/// let (tiny, direction) = div(&Float::from(f64::MIN_POSITIVE), &Float::from(3), &mut c).unwrap();
/// let (tiny, _) = subnormalize(&tiny, direction, &mut c).unwrap();
/// assert_eq!(tiny.to_f64(Round::Nearest), f64::MIN_POSITIVE / 3.0);
/// ```
pub fn subnormalize(x: &Float, direction: Ordering, c: &mut Context) -> Result<(Float, Ordering)> {
    let kept = x.exponent.saturating_sub(c.exponents.min()).saturating_add(1);
    if x.kind != Kind::Regular || kept < 1 || kept as u64 >= x.precision {
        c.flags.inexact |= direction != Equal;
        return Ok((x.copy(&c.limits)?, direction));
    }
    c.flags.underflow = true;
    // The true value lies beside x, so round that one. Then no number is rounded twice.
    let mut digits = c.limits.list(x.digits().len() + 1)?;
    digits.push(0);
    digits.extend_from_slice(x.digits());
    let is_smaller = direction == self::direction(true, x.is_negative);
    if is_smaller {
        plimsoll_digits::subtract_one(&mut digits);
    }
    let raw = Raw {
        is_negative: x.is_negative,
        exponent: x.exponent,
        digits: &digits,
        is_more: direction != Equal,
    };
    let mut out = Float::default();
    let precision = std::mem::replace(&mut c.precision, x.precision);
    let direction = c.finish_at(&mut out, raw, kept as u64);
    c.precision = precision;
    Ok((out, direction?))
}

/// Looks at the exponent of a number that was rounded in this direction with a wider exponent range, and
/// gives what the range of the context makes of it. The context must have the rounding with which `x` was computed.
///
/// ```
/// use plimsoll_number::{Context, ExponentRange, Float, check_range};
/// let mut c = Context::new(53).unwrap();
/// c.exponents = ExponentRange::new(-1073, 1024).unwrap();
/// let large = Float::from_digits(false, &[1], 2000).unwrap();
/// let (x, direction) = check_range(&large, std::cmp::Ordering::Equal, &mut c).unwrap();
/// assert!(x.is_infinite() && direction.is_gt() && c.flags.overflow);
/// ```
pub fn check_range(x: &Float, direction: Ordering, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = x.copy(&c.limits)?;
    let direction = if x.is_regular() {
        let precision = std::mem::replace(&mut c.precision, x.precision);
        let direction = c.check_range(&mut out, direction);
        c.precision = precision;
        direction?
    } else {
        c.flags.overflow |= x.is_infinite() && direction != Equal;
        c.flags.inexact |= direction != Equal;
        direction
    };
    Ok((out, direction))
}
