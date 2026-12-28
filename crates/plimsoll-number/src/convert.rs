//! Between numbers and whole numbers, fractions and doubles, and changes of precision, sign and exponent.

use crate::context::{Context, ExponentRange, Round};
use crate::float::{Float, Kind, Part, zeros_at_the_end};
use crate::round::direction;
use crate::short::{Long, shift_down};
use plimsoll_base::{Error, Limits, Result};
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

/// `x`, rounded to the precision of the context and written into a number that exists already. Gives the direction.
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
        Kind::Zero => c.zero(out, is_negative, Equal),
        Kind::Infinite => c.infinite(out, is_negative),
        Kind::Nan => {
            let direction = c.not_a_number(out)?;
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
    Ok(Float { exponent, ..x.copy(&c.limits)? })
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
    // Rounding up to a power of two can lead one beyond the widest range.
    let range = std::mem::replace(&mut c.exponents, ExponentRange::STEPS);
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

/// A whole number times 2^exponent, rounded and written into a number that exists already. Gives the direction.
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
    let Some(top) = digits.last() else { return c.zero(out, false, Equal) };
    // The exponent belongs to the highest bit that is 1.
    let zeros = i64::from(top.leading_zeros());
    let exponent = exponent.saturating_add_unsigned(64 * digits.len() as u64);
    let exponent = clamp(exponent.saturating_sub(zeros)) + zeros;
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
    let mut out = Integer::default();
    let direction = to_integer_to(&mut out, x, c)?;
    Ok((out, direction))
}

/// `x`, rounded to a whole number like [`to_integer`] does and written into one that exists already. Gives the
/// direction. After an error, the whole number is zero.
///
/// ```
/// use plimsoll_number::{Context, Float, to_integer_to};
/// let mut c = Context::new(53).unwrap();
/// let mut out = (false, vec![]);
/// to_integer_to(&mut out, &Float::from(-7), &mut c).unwrap();
/// assert_eq!(out, (true, vec![7]));
/// ```
pub fn to_integer_to(out: &mut Integer, x: &Float, c: &mut Context) -> Result<Ordering> {
    let (is_negative, whole) = out;
    *is_negative = false;
    whole.clear();
    if !x.is_finite() {
        c.flags.range = true;
        return Err(Error::invalid("NaN and infinities are not whole numbers"));
    }
    if x.is_zero() {
        return Ok(Equal);
    }
    let Part { exponent, digits, .. } = x.part();
    // How many bits are after the point.
    let after = 64 * digits.len() as i64 - exponent;
    if after <= 0 {
        move_up(whole, digits, after.unsigned_abs(), &c.limits)?;
        *is_negative = x.is_negative;
        return Ok(Equal);
    }
    let after = after.unsigned_abs();
    move_down(whole, digits, after, &c.limits)?;
    let (is_half, is_more) = first_bit_below(digits, after);
    if !is_half && !is_more {
        *is_negative = x.is_negative;
        return Ok(Equal);
    }
    c.flags.inexact = true;
    let grows = c.rounding.grows(x.is_negative).unwrap_or_else(|| {
        let is_odd = whole.first().is_some_and(|digit| digit & 1 == 1);
        is_half && (is_more || is_odd)
    });
    if grows && plimsoll_digits::add_one(whole) {
        c.limits.reserve(whole, 1)?;
        whole.push(1);
    }
    *is_negative = x.is_negative && !whole.is_empty();
    Ok(direction(grows, x.is_negative))
}

/// `digits / 2^bits` without what comes after the point, into an empty list.
fn move_down(out: &mut Vec<u64>, digits: &[u64], bits: u64, limits: &Limits) -> Result<()> {
    let skip = usize::try_from(bits / 64).unwrap_or(usize::MAX);
    let Some(digits @ [.., top]) = digits.get(skip..) else { return Ok(()) };
    limits.reserve(out, digits.len())?;
    let shift = (bits % 64) as u32;
    out.extend(digits.windows(2).map(|pair| shift_down(pair[1], pair[0], shift)));
    out.push(top >> shift);
    plimsoll_digits::trim_list(out);
    Ok(())
}

/// `digits * 2^bits`, into an empty list.
fn move_up(out: &mut Vec<u64>, digits: &[u64], bits: u64, limits: &Limits) -> Result<()> {
    let zeros = usize::try_from(bits / 64).unwrap_or(usize::MAX);
    limits.reserve(out, zeros.saturating_add(digits.len() + 1))?;
    out.resize(zeros + digits.len(), 0);
    let top = plimsoll_digits::shift_left(&mut out[zeros..], digits, (bits % 64) as u32);
    out.push(top);
    plimsoll_digits::trim_list(out);
    Ok(())
}

/// The highest one of the lowest `count` bits, and whether any other of them is set. `count` is not 0.
fn first_bit_below(digits: &[u64], count: u64) -> (bool, bool) {
    let place = usize::try_from((count - 1) / 64).unwrap_or(usize::MAX);
    let digit = digits.get(place).copied().unwrap_or(0);
    let bit = 1 << ((count - 1) % 64);
    let below = &digits[..place.min(digits.len())];
    let is_more = digit & (bit - 1) != 0 || below.iter().rev().any(|&digit| digit != 0);
    (digit & bit != 0, is_more)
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
        return Err(Error::invalid("NaN and infinities are not whole numbers"));
    }
    if x.is_zero() {
        return Ok(((false, Vec::new()), c.exponents.min()));
    }
    let mut digits = Vec::new();
    c.limits.reserve(&mut digits, x.digits().len())?;
    digits.extend_from_slice(x.digits());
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

/// A fraction of two whole numbers, rounded and written into a number that exists already. Gives the direction.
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
    let (above, below) = (plimsoll_digits::trim(above), plimsoll_digits::trim(below));
    match (above.is_empty(), below.is_empty()) {
        (false, false) => crate::divide::divide_whole(out, above, below, 0, is_negative, c),
        (true, false) => c.zero(out, false, Equal),
        // MPFR takes a fraction with zero below the line for an infinity, and raises no flag for it.
        (false, true) => c.infinite(out, is_negative),
        (true, true) => c.not_a_number(out),
    }
}

/// The parts of a fraction: whether it is negative, and the digits above and below the line.
pub type Ratio = (bool, Vec<u64>, Vec<u64>);

/// The fraction that is exactly `x`, in lowest terms. NaN and infinities are refused, and raise the range
/// flag.
///
/// ```
/// use plimsoll_number::{Context, Float, to_fraction};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(to_fraction(&Float::from(-2.5), &mut c).unwrap(), (true, vec![5], vec![2]));
/// ```
pub fn to_fraction(x: &Float, c: &mut Context) -> Result<Ratio> {
    let mut out = Ratio::default();
    to_fraction_to(&mut out, x, c)?;
    Ok(out)
}

/// The fraction that is exactly `x`, written into one that exists already. After an error, that one is 0/1.
///
/// ```
/// use plimsoll_number::{Context, Float, to_fraction_to};
/// let mut c = Context::new(53).unwrap();
/// let mut out = (false, vec![], vec![]);
/// to_fraction_to(&mut out, &Float::from(0.75), &mut c).unwrap();
/// assert_eq!(out, (false, vec![3], vec![4]));
/// ```
pub fn to_fraction_to(out: &mut Ratio, x: &Float, c: &mut Context) -> Result<()> {
    out.0 = false;
    out.1.clear();
    out.2.clear();
    out.2.push(1);
    if !x.is_finite() {
        c.flags.range = true;
        return Err(Error::invalid("NaN and infinities are not fractions"));
    }
    if x.is_zero() {
        return Ok(());
    }
    let done = fill_fraction(&mut out.1, &mut out.2, x.part(), &c.limits);
    if done.is_err() {
        out.1.clear();
        out.2.clear();
        out.2.push(1);
        return done;
    }
    out.0 = x.is_negative;
    Ok(())
}

/// Writes the digits above and below the line into two lists. The first one is empty, and the second one is 1.
fn fill_fraction(
    above: &mut Vec<u64>,
    below: &mut Vec<u64>,
    x: Part<'_>,
    limits: &Limits,
) -> Result<()> {
    let Part { exponent, digits, .. } = x;
    let after = 64 * digits.len() as i64 - exponent;
    // The zeros at the end of the digits. What is above them is odd.
    let zeros = zeros_at_the_end(digits);
    if after < 0 {
        return move_up(above, digits, after.unsigned_abs(), limits);
    }
    if after <= zeros as i64 {
        return move_down(above, digits, after.unsigned_abs(), limits);
    }
    move_down(above, digits, zeros, limits)?;
    let _room = limits.room(8 * above.len())?;
    below.clear();
    move_up(below, &[1], after.unsigned_abs() - zeros, limits)
}

macro_rules! to_small {
    ($($name:ident $fits:ident $kind:ident)*) => { $(
        #[doc = concat!("The number as an `", stringify!($kind), "`, rounded to a whole number as the context says.")]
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
            let Ok(mut inner) = c.inner(1) else { return false };
            inner.rounding = c.rounding;
            whole_number(x, &mut inner).is_some_and(|whole| <$kind>::try_from(whole).is_ok())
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
        exactly(53, x.is_sign_negative(), parts_of_double(x))
    }
}

/// A double, rounded to the precision of the context, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, from_f64};
/// let mut c = Context::new(2).unwrap();
/// let (x, direction) = from_f64(5.0, &mut c).unwrap();
/// assert_eq!(x, Float::from(4));
/// assert!(direction.is_lt());
/// ```
pub fn from_f64(x: f64, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = from_f64_to(&mut out, x, c)?;
    Ok((out, direction))
}

/// A double, rounded and written into a number that exists already. Gives the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, from_f64_to};
/// let mut c = Context::new(100).unwrap();
/// let mut out = Float::default();
/// from_f64_to(&mut out, -0.1, &mut c).unwrap();
/// assert_eq!((out.precision(), out), (100, Float::from(-0.1)));
/// ```
pub fn from_f64_to(out: &mut Float, x: f64, c: &mut Context) -> Result<Ordering> {
    let is_negative = x.is_sign_negative();
    let (exponent, digit) = match parts_of_double(x) {
        Ok(parts) => parts,
        Err(kind) => {
            return with_sign_to(out, &Float::special(kind, is_negative, 53), is_negative, c);
        }
    };
    // The other way refuses a precision of 0.
    if (1..=64).contains(&c.precision) {
        let x = Long { is_negative, exponent, digits: [digit], next: 0, is_more: false };
        return c.finish_short(out, x);
    }
    if let Some((top, low)) = out.prepare(c.precision, &c.limits)?.split_last_mut() {
        *top = digit;
        low.fill(0);
    }
    (out.is_negative, out.exponent) = (is_negative, exponent);
    c.check_range(out, Equal)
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
        let parts = parts_of_ieee(exponent, fraction, &Format { bits: 24, max: 128 });
        exactly(24, x.is_sign_negative(), parts)
    }
}

#[inline(always)]
fn parts_of_double(x: f64) -> std::result::Result<(i64, u64), Kind> {
    let bits = x.to_bits();
    let (fraction, exponent) = (bits & ((1 << 52) - 1), (bits >> 52 & 0x7ff) as i64);
    parts_of_ieee(exponent, fraction, &Format { bits: 53, max: 1024 })
}

/// A number of up to 64 bits from what [`parts_of_ieee`] gives.
#[inline(always)]
fn exactly(
    precision: u64,
    is_negative: bool,
    parts: std::result::Result<(i64, u64), Kind>,
) -> Float {
    let (exponent, digit) = match parts {
        Ok(parts) => parts,
        Err(kind) => return Float::special(kind, is_negative, precision),
    };
    let digits = crate::float::Digits::Here(1, [digit, 0, 0, 0]);
    Float { digits, exponent, precision, kind: Kind::Regular, is_negative }
}

/// The exponent and the digit of a number that is stored as IEEE 754 says, or what kind of number it is if
/// it has none.
#[inline(always)]
fn parts_of_ieee(
    exponent: i64,
    fraction: u64,
    format: &Format,
) -> std::result::Result<(i64, u64), Kind> {
    // The exponent of numbers without a leading one is 1, too.
    let (first, exponent) = match exponent {
        0 if fraction == 0 => return Err(Kind::Zero),
        0 => (0, 1),
        _ if exponent == 2 * format.max - 1 && fraction == 0 => return Err(Kind::Infinite),
        _ if exponent == 2 * format.max - 1 => return Err(Kind::Nan),
        _ => (1 << (format.bits - 1), exponent),
    };
    let digit = first | fraction;
    let shift = digit.leading_zeros();
    let exponent = exponent - format.max + 2 - (i64::from(shift) - (64 - format.bits));
    Ok((exponent, digit << shift))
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

    /// A double from 1/2 to 1 and an exponent that give this number together. The exponent is 0 for all that is not
    /// regular.
    ///
    /// ```
    /// use plimsoll_number::{Float, Round};
    /// assert_eq!(Float::from(-6).to_f64_and_exponent(Round::Nearest), (-0.75, 3));
    /// ```
    #[must_use]
    pub fn to_f64_and_exponent(&self, rounding: Round) -> (f64, i64) {
        if !self.is_regular() {
            return (self.to_f64(rounding), 0);
        }
        let fraction = Float { exponent: 0, ..self.clone() }.to_f64(rounding);
        // Rounding can lead up to 1.
        if fraction.abs() == 1.0 {
            return (fraction / 2.0, self.exponent + 1);
        }
        (fraction, self.exponent)
    }
}
