//! Between numbers and whole numbers, fractions and doubles, and changes of precision, sign and exponent.

use crate::context::{Context, ExponentRange, Round};
use crate::divide::divide_parts;
use crate::float::{Float, Kind, Part, digits_for};
use crate::whole::{Whole, to_whole};
use plimsoll_base::{Error, Result};
use std::cmp::Ordering::{self, Equal};

/// The same number, rounded to the precision of the context, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, round};
/// let mut c = Context::new(2).unwrap();
/// let (x, direction) = round(&Float::from(5), &mut c).unwrap();
/// assert_eq!(x, Float::from(4));
/// assert!(direction.is_lt());
/// ```
pub fn round(x: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = round_to(&mut out, x, c)?;
    Ok((out, direction))
}

/// The same, written into a number that exists already.
///
/// ```
/// use plimsoll_number::{Context, Float, round_to};
/// let mut c = Context::new(53).unwrap();
/// let mut out = Float::default();
/// round_to(&mut out, &Float::from(5), &mut c).unwrap();
/// assert_eq!((out.precision(), out), (53, Float::from(5)));
/// ```
pub fn round_to(out: &mut Float, x: &Float, c: &mut Context) -> Result<Ordering> {
    with_sign_to(out, x, x.is_negative, c)
}

fn with_sign_to(
    out: &mut Float,
    x: &Float,
    is_negative: bool,
    c: &mut Context,
) -> Result<Ordering> {
    match x.kind {
        Kind::Regular => c.round_part(out, Part { is_negative, ..x.part() }),
        Kind::Zero => Ok(c.zero(out, is_negative, Equal)),
        Kind::Infinite => Ok(c.infinite(out, is_negative)),
        Kind::Nan => {
            let direction = c.not_a_number(out);
            out.is_negative = is_negative;
            Ok(direction)
        }
    }
}

/// The number with this sign, rounded, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, with_sign};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(with_sign(&Float::from(5), true, &mut c).unwrap().0, Float::from(-5));
/// ```
pub fn with_sign(x: &Float, is_negative: bool, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = with_sign_to(&mut out, x, is_negative, c)?;
    Ok((out, direction))
}

/// The size of a number, rounded, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, abs};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(abs(&Float::from(-5), &mut c).unwrap().0, Float::from(5));
/// ```
pub fn abs(x: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    with_sign(x, false, c)
}

/// The number with the other sign, rounded, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, neg};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(neg(&Float::from(-5), &mut c).unwrap().0, Float::from(5));
/// ```
pub fn neg(x: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    with_sign(x, !x.is_negative, c)
}

/// The size of the first number with the sign of the second one, rounded, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, copy_sign};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(copy_sign(&Float::from(5), &Float::zero(true), &mut c).unwrap().0, Float::from(-5));
/// ```
pub fn copy_sign(x: &Float, sign: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    with_sign(x, sign.is_negative, c)
}

/// `x * 2^exponent`, rounded, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, scale};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(scale(&Float::from(5), -1, &mut c).unwrap().0, Float::from(2.5));
/// ```
pub fn scale(x: &Float, exponent: i64, c: &mut Context) -> Result<(Float, Ordering)> {
    if !x.is_regular() {
        return round(x, c);
    }
    let mut out = Float::default();
    let part = x.part();
    let exponent = clamp(part.exponent.saturating_add(exponent));
    let direction = c.round_part(&mut out, Part { exponent, ..part })?;
    Ok((out, direction))
}

/// An exponent beyond every range stays there, but leaves room for sums.
pub(crate) fn clamp(exponent: i64) -> i64 {
    exponent.clamp(ExponentRange::WIDEST.min() - 3, ExponentRange::WIDEST.max() + 3)
}

/// The number with another exponent, which has to be in the range of the context. The number itself has
/// to be regular.
///
/// ```
/// use plimsoll_number::{Context, Float, with_exponent};
/// let c = Context::new(53).unwrap();
/// assert_eq!(with_exponent(&Float::from(6), 0, &c).unwrap(), Float::from(0.75));
/// ```
pub fn with_exponent(x: &Float, exponent: i64, c: &Context) -> Result<Float> {
    if !x.is_regular() || exponent < c.exponents.min() || exponent > c.exponents.max() {
        return Err(Error::invalid(format!("this number can't have the exponent {exponent}")));
    }
    Ok(Float { exponent, ..x.clone() })
}

/// A number from 1/2 to 1 and an exponent that give `x` together, and the direction of the rounding. The
/// exponent is 0 for all that is not regular.
///
/// ```
/// use plimsoll_number::{Context, Float, fraction_and_exponent};
/// let mut c = Context::new(53).unwrap();
/// let (fraction, exponent, _) = fraction_and_exponent(&Float::from(6), &mut c).unwrap();
/// assert_eq!((fraction, exponent), (Float::from(0.75), 3));
/// ```
pub fn fraction_and_exponent(x: &Float, c: &mut Context) -> Result<(Float, i64, Ordering)> {
    if !x.is_regular() {
        let (out, direction) = round(x, c)?;
        return Ok((out, 0, direction));
    }
    let mut out = Float::default();
    let flags = c.flags;
    let range = std::mem::replace(&mut c.exponents, ExponentRange::WIDEST);
    let direction = c.round_part(&mut out, x.part());
    c.exponents = range;
    c.flags = flags;
    let exponent = std::mem::take(&mut out.exponent);
    let direction = c.check_range(&mut out, direction?)?;
    Ok((out, exponent, direction))
}

/// What a whole number consists of: whether it is negative, and its digits of 64 bits, the lowest first,
/// without zeros at the top.
pub type Integer = (bool, Vec<u64>);

/// A whole number, given by its sign and its digits, times 2^exponent, rounded, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, from_integer};
/// let mut c = Context::new(53).unwrap();
/// let (x, direction) = from_integer(true, &[0, 1], -60, &mut c).unwrap();
/// assert_eq!(x, Float::from(-16));
/// assert!(direction.is_eq());
/// ```
pub fn from_integer(
    is_negative: bool,
    digits: &[u64],
    exponent: i64,
    c: &mut Context,
) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = from_integer_to(&mut out, is_negative, digits, exponent, c)?;
    Ok((out, direction))
}

/// The same, written into a number that exists already.
///
/// ```
/// use plimsoll_number::{Context, Float, from_integer_to};
/// let mut c = Context::new(53).unwrap();
/// let mut out = Float::default();
/// from_integer_to(&mut out, false, &[7], 0, &mut c).unwrap();
/// assert_eq!(out, Float::from(7));
/// ```
pub fn from_integer_to(
    out: &mut Float,
    is_negative: bool,
    digits: &[u64],
    exponent: i64,
    c: &mut Context,
) -> Result<Ordering> {
    let digits = plimsoll_digits::trim(digits);
    if digits.is_empty() {
        return Ok(c.zero(out, false, Equal));
    }
    let exponent = clamp(exponent.saturating_add_unsigned(64 * digits.len() as u64));
    c.round_part(out, Part { is_negative, exponent, digits })
}

/// The nearest whole number in the given direction, and how the result compares with `x`.
///
/// NaN and infinities are refused, and raise the range flag.
///
/// ```
/// use plimsoll_number::{Context, Float, to_integer};
/// let mut c = Context::new(53).unwrap();
/// let ((is_negative, digits), direction) = to_integer(&Float::from(-2.5), &mut c).unwrap();
/// assert_eq!((is_negative, digits), (true, vec![2]));
/// assert!(direction.is_gt());
/// assert!(to_integer(&Float::nan(), &mut c).is_err() && c.flags.range);
/// ```
pub fn to_integer(x: &Float, c: &mut Context) -> Result<(Integer, Ordering)> {
    if !x.is_finite() {
        c.flags.range = true;
        return Err(Error::invalid("NaN and infinities are no whole numbers"));
    }
    if x.is_zero() {
        return Ok(((false, Vec::new()), Equal));
    }
    // All bits before the point, so that only what comes after it is rounded.
    let mut exact = Context::new(x.exponent.max(1).unsigned_abs())?;
    exact.exponents = ExponentRange::WIDEST;
    let (whole, direction) = to_whole(x, Whole::By(c.rounding), &mut exact)?;
    c.flags.inexact |= direction != Equal;
    let mut digits = Vec::new();
    if whole.is_regular() {
        let Part { exponent, digits: from, .. } = whole.part();
        // The point is at a multiple of 64 bits after moving down by the bits that are missing.
        let count = digits_for(exponent.unsigned_abs());
        crate::float::reserve(&mut digits, count.max(from.len()))?;
        digits.resize(count.saturating_sub(from.len()), 0);
        digits.extend_from_slice(from);
        let shift = (exponent.wrapping_neg() & 63) as u32;
        plimsoll_digits::shift_right(&mut digits, shift);
        plimsoll_digits::trim_list(&mut digits);
    }
    Ok(((x.is_negative && !digits.is_empty(), digits), direction))
}

/// The whole number `m` and the exponent for which `x` is exactly `m * 2^exponent`, where `m` has as many
/// bits as the precision says. NaN and infinities are refused, and raise the range flag.
///
/// ```
/// use plimsoll_number::{Context, Float, round, to_integer_and_exponent};
/// let mut c = Context::new(4).unwrap();
/// let (x, _) = round(&Float::from(3), &mut c).unwrap();
/// assert_eq!(to_integer_and_exponent(&x, &mut c).unwrap(), ((false, vec![12]), -2));
/// ```
pub fn to_integer_and_exponent(x: &Float, c: &mut Context) -> Result<(Integer, i64)> {
    if !x.is_finite() {
        c.flags.range = true;
        return Err(Error::invalid("NaN and infinities are no whole numbers"));
    }
    if x.is_zero() {
        return Ok(((false, Vec::new()), c.exponents.min()));
    }
    let mut digits = x.digits().to_vec();
    plimsoll_digits::shift_right(&mut digits, crate::round::unused_bits(x.precision));
    Ok(((x.is_negative, digits), x.exponent - x.precision as i64))
}

/// A fraction of two whole numbers, given by their digits, rounded, and the direction. Zero below the line
/// gives an infinity, or NaN if zero is above it, too.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, from_fraction};
/// let mut c = Context::new(53).unwrap();
/// let (third, _) = from_fraction(false, &[1], &[3], &mut c).unwrap();
/// assert_eq!(third.to_f64(Round::Nearest), 1.0 / 3.0);
/// ```
pub fn from_fraction(
    is_negative: bool,
    above: &[u64],
    below: &[u64],
    c: &mut Context,
) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = from_fraction_to(&mut out, is_negative, above, below, c)?;
    Ok((out, direction))
}

/// The same, written into a number that exists already.
///
/// ```
/// use plimsoll_number::{Context, Float, from_fraction_to};
/// let mut c = Context::new(53).unwrap();
/// let mut out = Float::default();
/// from_fraction_to(&mut out, true, &[3], &[2], &mut c).unwrap();
/// assert_eq!(out, Float::from(-1.5));
/// ```
pub fn from_fraction_to(
    out: &mut Float,
    is_negative: bool,
    above: &[u64],
    below: &[u64],
    c: &mut Context,
) -> Result<Ordering> {
    let (a, b) = (Float::from_digits(is_negative, above, 0)?, Float::from_digits(false, below, 0)?);
    if a.is_zero() && b.is_regular() {
        return Ok(c.zero(out, false, Equal));
    }
    if a.is_zero() || b.is_zero() {
        // MPFR takes a fraction with zero below the line for an infinity, and raises no flag for it.
        return Ok(if a.is_zero() { c.not_a_number(out) } else { c.infinite(out, is_negative) });
    }
    divide_parts(out, a.part(), b.part(), c)
}

/// The fraction that is exactly `x`, in lowest terms: its sign, and the digits above and below the line.
/// NaN and infinities are refused, and raise the range flag.
///
/// ```
/// use plimsoll_number::{Context, Float, to_fraction};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(to_fraction(&Float::from(-2.5), &mut c).unwrap(), (true, vec![5], vec![2]));
/// ```
pub fn to_fraction(x: &Float, c: &mut Context) -> Result<(bool, Vec<u64>, Vec<u64>)> {
    if !x.is_finite() {
        c.flags.range = true;
        return Err(Error::invalid("NaN and infinities are no fractions"));
    }
    if x.is_zero() {
        return Ok((false, Vec::new(), vec![1]));
    }
    let bits = x.min_precision();
    // x is an odd whole number of that many bits, times 2^exponent.
    let exponent = x.exponent - bits as i64;
    let count = digits_for(bits);
    let mut odd = x.digits()[x.digits().len() - count..].to_vec();
    plimsoll_digits::shift_right(&mut odd, crate::round::unused_bits(bits));
    let power = exponent.unsigned_abs();
    if exponent <= 0 {
        return Ok((x.is_negative, odd, power_of_two(power)?));
    }
    let mut above = zeros((power / 64) as usize, count + 1)?;
    let top = {
        let place = above.len();
        above.resize(place + count, 0);
        plimsoll_digits::shift_left(&mut above[place..], &odd, (power % 64) as u32)
    };
    above.push(top);
    plimsoll_digits::trim_list(&mut above);
    Ok((x.is_negative, above, vec![1]))
}

/// So many zeros, and room for more.
fn zeros(count: usize, more: usize) -> Result<Vec<u64>> {
    let mut list = Vec::new();
    crate::float::reserve(&mut list, count.saturating_add(more))?;
    list.resize(count, 0);
    Ok(list)
}

fn power_of_two(exponent: u64) -> Result<Vec<u64>> {
    let mut list = zeros((exponent / 64) as usize, 1)?;
    list.push(1 << (exponent % 64));
    Ok(list)
}

macro_rules! to_small {
    ($($name:ident $fits:ident $kind:ident)*) => { $(
        #[doc = concat!("A whole number of the type `", stringify!($kind), "`.")]
        ///
        /// A number that is too large gives the largest or the smallest one of the type, and NaN gives 0.
        /// Both raise the range flag.
        ///
        /// ```
        /// use plimsoll_number::{Context, Float};
        /// let mut c = Context::new(53).unwrap();
        #[doc = concat!("assert_eq!(plimsoll_number::", stringify!($name), "(&Float::from(6.75), &mut c), 7);")]
        #[doc = concat!("assert_eq!(plimsoll_number::", stringify!($name), "(&Float::from(1e300), &mut c), ", stringify!($kind), "::MAX);")]
        /// assert!(c.flags.range);
        /// ```
        pub fn $name(x: &Float, c: &mut Context) -> $kind {
            let before = c.flags;
            let whole = whole_number(x, c);
            match whole.map(<$kind>::try_from) {
                Some(Ok(result)) => result,
                _ => {
                    c.flags = before;
                    c.flags.range = true;
                    if x.is_nan() { 0 } else if x.is_negative { $kind::MIN } else { $kind::MAX }
                }
            }
        }

        #[doc = concat!("Whether the number, rounded to a whole one, fits into the type `", stringify!($kind), "`.")]
        ///
        /// ```
        /// use plimsoll_number::{Context, Float};
        /// let c = Context::new(53).unwrap();
        #[doc = concat!("assert!(plimsoll_number::", stringify!($fits), "(&Float::from(6.75), &c));")]
        #[doc = concat!("assert!(!plimsoll_number::", stringify!($fits), "(&Float::nan(), &c));")]
        /// ```
        #[must_use]
        pub fn $fits(x: &Float, c: &Context) -> bool {
            whole_number(x, &mut c.clone()).is_some_and(|whole| <$kind>::try_from(whole).is_ok())
        }
    )* };
}
to_small! {
    to_i64 fits_i64 i64
    to_u64 fits_u64 u64
    to_i32 fits_i32 i32
    to_u32 fits_u32 u32
    to_i16 fits_i16 i16
    to_u16 fits_u16 u16
}

/// The number rounded to a whole one, if that has at most 64 bits.
fn whole_number(x: &Float, c: &mut Context) -> Option<i128> {
    if !x.is_finite() || x.is_regular() && x.exponent > 64 {
        return None;
    }
    let ((is_negative, digits), _) = to_integer(x, c).ok()?;
    let size = match digits[..] {
        [] => 0,
        [digit] => i128::from(digit),
        _ => return None,
    };
    Some(if is_negative { -size } else { size })
}

/// The bits that a format of IEEE 754 has: those of the fraction, with the first one, and the largest
/// exponent.
struct Format {
    bits: i64,
    max: i64,
}

impl From<f64> for Float {
    /// Exactly this number, with a precision of 53 bits.
    ///
    /// ```
    /// use plimsoll_number::Float;
    /// assert_eq!(Float::from(0.5).exponent(), Some(0));
    /// assert_eq!(Float::from(5e-324).exponent(), Some(-1073));
    /// ```
    #[inline]
    fn from(x: f64) -> Float {
        let bits = x.to_bits();
        let fraction = bits & ((1 << 52) - 1);
        let exponent = (bits >> 52 & 0x7ff) as i64;
        from_ieee(x.is_sign_negative(), exponent, fraction, &Format { bits: 53, max: 1024 })
    }
}

impl From<f32> for Float {
    /// Exactly this number, with a precision of 24 bits.
    ///
    /// ```
    /// assert_eq!(plimsoll_number::Float::from(0.5f32).precision(), 24);
    /// ```
    #[inline]
    fn from(x: f32) -> Float {
        let bits = u64::from(x.to_bits());
        let (fraction, exponent) = (bits & ((1 << 23) - 1), (bits >> 23 & 0xff) as i64);
        from_ieee(x.is_sign_negative(), exponent, fraction, &Format { bits: 24, max: 128 })
    }
}

#[inline(always)]
fn from_ieee(is_negative: bool, exponent: i64, fraction: u64, format: &Format) -> Float {
    let precision = format.bits as u64;
    let special = |kind| Float::special(kind, is_negative, precision);
    // The exponent of numbers without a leading one is 1, too.
    let (first, exponent) = match exponent {
        0 if fraction == 0 => return special(Kind::Zero),
        0 => (0, 1),
        _ if exponent == 2 * format.max - 1 && fraction == 0 => return special(Kind::Infinite),
        _ if exponent == 2 * format.max - 1 => return special(Kind::Nan),
        _ => (1 << (format.bits - 1), exponent),
    };
    let digit = first | fraction;
    let shift = digit.leading_zeros();
    let mut out = special(Kind::Regular);
    out.digits = crate::float::Digits::Here(1, [digit << shift, 0, 0, 0]);
    out.exponent = exponent - format.max + 2 - (i64::from(shift) - (64 - format.bits));
    out
}

impl Float {
    /// The double next to this number in the given direction. No flag tells whether it was rounded.
    ///
    /// ```
    /// use plimsoll_number::{Float, Round};
    /// assert_eq!(Float::from(0.1).to_f64(Round::Nearest), 0.1);
    /// assert_eq!(Float::from(u64::MAX).to_f64(Round::Zero), 18446744073709549568.0);
    /// ```
    #[must_use]
    pub fn to_f64(&self, rounding: Round) -> f64 {
        let (exponent, fraction) = self.to_ieee(rounding, &Format { bits: 53, max: 1024 });
        let sign = u64::from(self.is_negative && !self.is_nan()) << 63;
        f64::from_bits(sign | ((exponent << 52) + fraction))
    }

    /// The number of the type `f32` next to this one in the given direction.
    ///
    /// ```
    /// use plimsoll_number::{Float, Round};
    /// assert_eq!(Float::from(0.1).to_f32(Round::Nearest), 0.1f32);
    /// ```
    #[must_use]
    pub fn to_f32(&self, rounding: Round) -> f32 {
        let (exponent, fraction) = self.to_ieee(rounding, &Format { bits: 24, max: 128 });
        let sign = u32::from(self.is_negative && !self.is_nan()) << 31;
        f32::from_bits(sign | ((exponent << 23) + fraction) as u32)
    }

    /// The exponent and the fraction as the format stores them. A fraction that has become too large by
    /// rounding has to be added to the exponent.
    #[inline(always)]
    fn to_ieee(&self, rounding: Round, format: &Format) -> (u64, u64) {
        let top = 2 * format.max as u64 - 1;
        match self.kind {
            Kind::Zero => return (0, 0),
            Kind::Infinite => return (top, 0),
            Kind::Nan => return (top, 1 << (format.bits - 2)),
            Kind::Regular => {}
        }
        let grows = rounding.grows(self.is_negative);
        let largest = (top - 1, (1 << (format.bits - 1)) - 1);
        if self.exponent > format.max {
            return if grows.unwrap_or(true) { (top, 0) } else { largest };
        }
        // The smallest number with a leading one is 2^(2 - max). Below it there are fewer bits.
        let missing = (3 - format.max - self.exponent).max(0);
        let bits = format.bits - missing;
        if bits < 0 {
            return (0, u64::from(grows.unwrap_or(false)));
        }
        let Some((&digit, below)) = self.digits.get().split_last() else { return (0, 0) };
        let is_more = below.iter().any(|&digit| digit != 0);
        let kept = if bits == 0 { 0 } else { digit >> (64 - bits) };
        let cut = digit << bits;
        let grows = (cut != 0 || is_more)
            && grows.unwrap_or(cut > 1 << 63 || cut == 1 << 63 && (is_more || kept & 1 == 1));
        let kept = kept + u64::from(grows);
        if missing > 0 {
            return (0, kept);
        }
        // The leading one is not stored. Leaving it in adds one to the exponent.
        ((self.exponent + format.max - 3) as u64, kept)
    }
}

/// A double from 1/2 to 1 and an exponent that give `x` together. The exponent is 0 for all that is not
/// regular.
///
/// ```
/// use plimsoll_number::{Float, Round, to_f64_and_exponent};
/// assert_eq!(to_f64_and_exponent(&Float::from(-6), Round::Nearest), (-0.75, 3));
/// ```
#[must_use]
pub fn to_f64_and_exponent(x: &Float, rounding: Round) -> (f64, i64) {
    if !x.is_regular() {
        return (x.to_f64(rounding), 0);
    }
    let fraction = Float { exponent: 0, ..x.clone() }.to_f64(rounding);
    if fraction.abs() == 1.0 { (fraction / 2.0, x.exponent + 1) } else { (fraction, x.exponent) }
}
