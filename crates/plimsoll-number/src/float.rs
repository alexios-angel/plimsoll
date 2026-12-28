//! The number itself.

use crate::context::{ExponentRange, no_precision};
use crate::convert::clamp;
use plimsoll_base::{Error, Limits, Result};

/// A binary floating-point number of a fixed precision, or an infinity, or NaN.
///
/// A regular number is ±0.1... * 2^exponent, with as many bits after the point as its precision says. It
/// doesn't know how it was rounded.
///
/// ```
/// use plimsoll_number::Float;
/// let x = Float::from(-6);
/// assert!(x.is_negative() && x.exponent() == Some(3));
/// assert_eq!(x.digits(), [0b11 << 62]);
/// ```
#[derive(Clone, Debug)]
pub struct Float {
    pub(crate) digits: Digits,
    pub(crate) exponent: i64,
    pub(crate) precision: u64,
    pub(crate) kind: Kind,
    pub(crate) is_negative: bool,
}

/// What a number is, before one looks at its digits.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Kind {
    /// Not a number: the result of 0/0 and the like.
    Nan,
    /// Plus or minus infinity.
    Infinite,
    /// Plus or minus zero.
    Zero,
    /// Everything else. Only these have digits and an exponent.
    Regular,
}

/// Up to so many digits are kept in the number itself.
pub(crate) const INLINE: usize = 4;

/// 64-bit digits, the lowest first. The highest bit of a regular number is set, and the bits below its
/// precision are 0.
#[derive(Clone, Debug)]
pub(crate) enum Digits {
    Here(u8, [u64; INLINE]),
    There(Vec<u64>),
}

/// How many digits so many bits need.
#[inline(always)]
pub(crate) fn digits_for(bits: u64) -> usize {
    usize::try_from(bits.div_ceil(64)).unwrap_or(usize::MAX)
}

impl Default for Digits {
    /// None at all.
    #[inline]
    fn default() -> Digits {
        Digits::Here(0, [0; INLINE])
    }
}

impl Digits {
    #[inline(always)]
    pub(crate) fn get(&self) -> &[u64] {
        match self {
            Digits::Here(count, digits) => &digits[..usize::from(*count).min(INLINE)],
            Digits::There(digits) => digits,
        }
    }

    #[inline(always)]
    pub(crate) fn get_mut(&mut self) -> &mut [u64] {
        match self {
            Digits::Here(count, digits) => &mut digits[..usize::from(*count).min(INLINE)],
            Digits::There(digits) => digits,
        }
    }

    /// Room for so many digits, which keep any value that they had.
    #[inline(always)]
    pub(crate) fn prepare(&mut self, count: usize, limits: &Limits) -> Result<()> {
        if count > INLINE {
            return self.prepare_list(count, limits);
        }
        match self {
            Digits::Here(old, _) => *old = count as u8,
            Digits::There(_) => *self = Digits::Here(count as u8, [0; INLINE]),
        }
        Ok(())
    }

    fn prepare_list(&mut self, count: usize, limits: &Limits) -> Result<()> {
        if !matches!(self, Digits::There(..)) {
            *self = Digits::There(Vec::new());
        }
        if let Digits::There(digits) = self
            && digits.len() != count
        {
            digits.clear();
            limits.reserve(digits, count)?;
            digits.resize(count, 0);
        }
        Ok(())
    }
}

/// A regular number as seen by the algorithms: ±0.digits * 2^exponent. The highest bit is set.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Part<'a> {
    pub is_negative: bool,
    pub exponent: i64,
    pub digits: &'a [u64],
}

impl Default for Float {
    /// Zero, with a precision of one bit.
    #[inline]
    fn default() -> Float {
        Float::special(Kind::Zero, false, 1)
    }
}

impl Float {
    #[inline]
    pub(crate) fn special(kind: Kind, is_negative: bool, precision: u64) -> Float {
        Float { digits: Digits::default(), exponent: 0, precision, kind, is_negative }
    }

    /// Not a number.
    ///
    /// ```
    /// assert!(plimsoll_number::Float::nan().is_nan());
    /// ```
    #[must_use]
    pub fn nan() -> Float {
        Float::special(Kind::Nan, false, 1)
    }

    /// Plus or minus infinity.
    ///
    /// ```
    /// use plimsoll_number::{Float, Round};
    /// assert_eq!(Float::infinity(true).to_f64(Round::Nearest), f64::NEG_INFINITY);
    /// ```
    #[must_use]
    pub fn infinity(is_negative: bool) -> Float {
        Float::special(Kind::Infinite, is_negative, 1)
    }

    /// Plus or minus zero.
    ///
    /// ```
    /// assert!(plimsoll_number::Float::zero(true).is_negative());
    /// ```
    #[must_use]
    pub fn zero(is_negative: bool) -> Float {
        Float::special(Kind::Zero, is_negative, 1)
    }

    /// Exactly the whole number with these digits, the lowest first, times 2^exponent. Its precision is 64 bits for
    /// each digit, not counting zeros at the top.
    ///
    /// It fails if there is not enough memory, or if the exponent of the result is outside of
    /// [`ExponentRange::WIDEST`].
    ///
    /// ```
    /// use plimsoll_number::{Float, Round};
    /// let x = Float::from_digits(true, &[3], -1).unwrap();
    /// assert_eq!(x.to_f64(Round::Nearest), -1.5);
    /// ```
    pub fn from_digits(is_negative: bool, digits: &[u64], exponent: i64) -> Result<Float> {
        let x = Float::whole(is_negative, digits, exponent)?;
        let range = ExponentRange::WIDEST;
        if !(range.min()..=range.max()).contains(&x.exponent) {
            return Err(Error::invalid("the exponent of this number is out of range"));
        }
        Ok(x)
    }

    /// The same for a step on the way to a result. An exponent that is out of every range stays there. The caller
    /// counts the memory.
    pub(crate) fn whole(is_negative: bool, digits: &[u64], exponent: i64) -> Result<Float> {
        let digits = plimsoll_digits::trim(digits);
        let Some(&top) = digits.last() else { return Ok(Float::zero(is_negative)) };
        let mut result = Float::default();
        let shift = top.leading_zeros();
        result.digits.prepare(digits.len(), &Limits::none())?;
        plimsoll_digits::shift_left(result.digits.get_mut(), digits, shift);
        let bits = 64 * digits.len() as u64;
        result.precision = bits;
        result.exponent = clamp(exponent.saturating_add_unsigned(bits - u64::from(shift)));
        result.kind = Kind::Regular;
        result.is_negative = is_negative;
        Ok(result)
    }

    /// Whether it is regular, zero, infinite or NaN.
    ///
    /// ```
    /// use plimsoll_number::{Float, Kind};
    /// assert_eq!(Float::from(1).kind(), Kind::Regular);
    /// assert_eq!(Float::from(0).kind(), Kind::Zero);
    /// ```
    #[must_use]
    #[inline(always)]
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Whether it is not a number.
    ///
    /// ```
    /// assert!(plimsoll_number::Float::from(f64::NAN).is_nan());
    /// ```
    #[must_use]
    pub fn is_nan(&self) -> bool {
        self.kind == Kind::Nan
    }

    /// Whether it is plus or minus infinity.
    ///
    /// ```
    /// assert!(plimsoll_number::Float::from(f64::NEG_INFINITY).is_infinite());
    /// ```
    #[must_use]
    pub fn is_infinite(&self) -> bool {
        self.kind == Kind::Infinite
    }

    /// Whether it is plus or minus zero.
    ///
    /// ```
    /// assert!(plimsoll_number::Float::from(-0.0).is_zero());
    /// ```
    #[must_use]
    pub fn is_zero(&self) -> bool {
        self.kind == Kind::Zero
    }

    /// Whether it is neither NaN nor infinite.
    ///
    /// ```
    /// use plimsoll_number::Float;
    /// assert!(Float::from(0).is_finite());
    /// assert!(!Float::from(f64::INFINITY).is_finite());
    /// ```
    #[must_use]
    pub fn is_finite(&self) -> bool {
        matches!(self.kind, Kind::Zero | Kind::Regular)
    }

    /// Whether it is neither NaN nor infinite nor zero.
    ///
    /// ```
    /// use plimsoll_number::Float;
    /// assert!(Float::from(0.5).is_regular());
    /// assert!(!Float::from(0).is_regular());
    /// ```
    #[must_use]
    pub fn is_regular(&self) -> bool {
        self.kind == Kind::Regular
    }

    /// Whether its sign is a minus. Zeros and NaN have signs, too.
    ///
    /// ```
    /// assert!(plimsoll_number::Float::from(-0.0).is_negative());
    /// ```
    #[must_use]
    #[inline(always)]
    pub fn is_negative(&self) -> bool {
        self.is_negative
    }

    /// How many bits it has. For a result, that is the precision of the context, even if the last bits are zeros.
    /// Zeros, infinities and NaN have a precision, too, which is 1 for [`Float::zero`], [`Float::infinity`] and
    /// [`Float::nan`].
    ///
    /// ```
    /// use plimsoll_number::{Context, Float, sqrt};
    /// let (root, _) = sqrt(&Float::from(2), &mut Context::new(100)?)?;
    /// assert_eq!(root.precision(), 100);
    /// # plimsoll_number::Result::Ok(())
    /// ```
    #[must_use]
    #[inline(always)]
    pub fn precision(&self) -> u64 {
        self.precision
    }

    /// The exponent of a regular number: 1 for 1, and 0 for 1/2.
    ///
    /// ```
    /// use plimsoll_number::Float;
    /// assert_eq!(Float::from(1).exponent(), Some(1));
    /// assert_eq!(Float::from(0.5).exponent(), Some(0));
    /// assert_eq!(Float::from(0).exponent(), None);
    /// ```
    #[must_use]
    pub fn exponent(&self) -> Option<i64> {
        self.is_regular().then_some(self.exponent)
    }

    /// The digits of a regular number, the lowest first. The highest bit is set. The list is empty for all
    /// others.
    ///
    /// ```
    /// assert_eq!(plimsoll_number::Float::from(3).digits(), [0b11 << 62]);
    /// ```
    #[must_use]
    pub fn digits(&self) -> &[u64] {
        if self.is_regular() { self.digits.get() } else { &[] }
    }

    /// How many bits a number needs to hold this one exactly. It is 0 for all that is not regular.
    ///
    /// ```
    /// assert_eq!(plimsoll_number::Float::from(40).min_precision(), 3);
    /// ```
    #[must_use]
    pub fn min_precision(&self) -> u64 {
        64 * self.digits().len() as u64 - zeros_at_the_end(self.digits())
    }

    /// The same number with the other sign, or NaN with the other sign.
    ///
    /// ```
    /// assert!(plimsoll_number::Float::from(1).negated().is_negative());
    /// ```
    #[must_use]
    pub fn negated(mut self) -> Float {
        self.is_negative = !self.is_negative;
        self
    }

    /// A copy, if there is enough memory for it.
    pub(crate) fn copy(&self, limits: &Limits) -> Result<Float> {
        let mut out = Float::special(self.kind, self.is_negative, self.precision);
        if self.is_regular() {
            out.prepare(self.precision, limits)?.copy_from_slice(self.digits());
            out.exponent = self.exponent;
        }
        Ok(out)
    }

    #[inline(always)]
    pub(crate) fn part(&self) -> Part<'_> {
        Part { is_negative: self.is_negative, exponent: self.exponent, digits: self.digits.get() }
    }

    /// Turns this into a regular number of this precision, and gives its digits to be filled. If there is no room for
    /// them, it becomes zero, so that a number is always valid.
    #[inline(always)]
    pub(crate) fn prepare(&mut self, precision: u64, limits: &Limits) -> Result<&mut [u64]> {
        let done = match digits_for(precision) {
            0 => Err(no_precision()),
            count => self.digits.prepare(count, limits),
        };
        if let Err(error) = done {
            self.set_special(Kind::Zero, false, 1);
            return Err(error);
        }
        self.kind = Kind::Regular;
        self.precision = precision;
        Ok(self.digits.get_mut())
    }

    /// Turns this into something without digits.
    #[inline]
    pub(crate) fn set_special(&mut self, kind: Kind, is_negative: bool, precision: u64) {
        self.kind = kind;
        self.is_negative = is_negative;
        self.precision = precision;
        // Fast code looks only at the number of digits to see that a number is regular.
        match &mut self.digits {
            Digits::Here(count, _) => *count = 0,
            Digits::There(digits) => digits.clear(),
        }
    }
}

/// How many zeros follow after the last 1 of a number.
pub(crate) fn zeros_at_the_end(digits: &[u64]) -> u64 {
    let empty = digits.iter().take_while(|&&digit| digit == 0).count();
    64 * empty as u64 + digits.get(empty).map_or(0, |digit| u64::from(digit.trailing_zeros()))
}

macro_rules! from_whole {
    ($($kind:ty)*) => { $(
        impl From<$kind> for Float {
            /// Exactly this number, with a precision of 64 bits.
            #[inline]
            fn from(x: $kind) -> Float {
                #[allow(unused_comparisons)]
                let is_negative = x < 0;
                let size = i128::from(x).unsigned_abs() as u64;
                if size == 0 {
                    return Float::special(Kind::Zero, false, 64);
                }
                let shift = size.leading_zeros();
                Float {
                    digits: Digits::Here(1, [size << shift, 0, 0, 0]),
                    exponent: i64::from(64 - shift),
                    precision: 64,
                    kind: Kind::Regular,
                    is_negative,
                }
            }
        }
    )* };
}
from_whole!(u8 u16 u32 u64 i8 i16 i32 i64);
