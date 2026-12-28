//! What a call needs to know besides its operands: precision, rounding, exponent range and limits. It also
//! collects the flags. In MPFR, the exponent range, the flags and the defaults are global or belong to a thread. Here
//! they belong to the caller.

use crate::float::digits_for;
use plimsoll_base::{Error, Limits, Memory, Result, Stop};

/// To which neighbour a result is rounded that lies between two numbers.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Hash)]
pub enum Round {
    /// The nearest one, and of two that are equally near, the one whose last bit is 0. MPFR's `RNDN`.
    #[default]
    Nearest,
    /// The one that is nearer to zero. MPFR's `RNDZ`.
    Zero,
    /// The upper one. MPFR's `RNDU`.
    Up,
    /// The lower one. MPFR's `RNDD`.
    Down,
    /// The one that is farther from zero. MPFR's `RNDA`.
    Away,
}

impl Round {
    /// All five, in MPFR's order.
    pub const ALL: [Round; 5] = [Round::Nearest, Round::Zero, Round::Up, Round::Down, Round::Away];

    /// The rounding of `-x` that gives the same as this rounding of `x`, with the other sign.
    ///
    /// ```
    /// use plimsoll_number::Round;
    /// assert_eq!(Round::Up.mirrored(), Round::Down);
    /// ```
    #[must_use]
    pub fn mirrored(self) -> Round {
        match self {
            Round::Up => Round::Down,
            Round::Down => Round::Up,
            other => other,
        }
    }

    /// Whether a number of this sign that lies between two others goes to the larger size. `None` for
    /// the nearest, which depends on the number.
    #[inline(always)]
    pub(crate) fn grows(self, is_negative: bool) -> Option<bool> {
        match self {
            Round::Nearest => None,
            Round::Zero => Some(false),
            Round::Away => Some(true),
            Round::Up => Some(!is_negative),
            Round::Down => Some(is_negative),
        }
    }
}

/// What happened since the flags were last cleared. An operation only ever raises them.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Flags {
    /// A result was too small for the exponent range.
    pub underflow: bool,
    /// A result was too large for the exponent range.
    pub overflow: bool,
    /// A finite number was divided by zero, or a function has a pole there.
    pub divide_by_zero: bool,
    /// A result is not a number.
    pub nan: bool,
    /// A result had to be rounded.
    pub inexact: bool,
    /// A conversion or a comparison made no sense, such as NaN to a whole number. MPFR's `erange`.
    pub range: bool,
}

/// The smallest and the largest exponent that a result may have.
///
/// A number is written as 0.1... * 2^exponent, so 1 has the exponent 1.
///
/// ```
/// use plimsoll_number::ExponentRange;
/// let double = ExponentRange::new(-1073, 1024).unwrap();
/// assert_eq!((double.min(), double.max()), (-1073, 1024));
/// assert!(ExponentRange::new(5, 4).is_err());
/// ```
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ExponentRange {
    min: i64,
    max: i64,
}

/// No exponent is larger than this. It leaves room to add two of them.
const EXPONENT_LIMIT: i64 = (1 << 62) - 1;

impl ExponentRange {
    /// From MPFR's smallest exponent to its largest one.
    pub const WIDEST: ExponentRange = ExponentRange { min: -EXPONENT_LIMIT, max: EXPONENT_LIMIT };

    /// For a step on the way to a result. It may lead out of the widest range, by as many bits as an operand has.
    pub(crate) const STEPS: ExponentRange =
        ExponentRange { min: -EXPONENT_LIMIT - (1 << 61), max: EXPONENT_LIMIT + (1 << 61) };

    /// Both ends may be up to 2^62 - 1 in size.
    ///
    /// ```
    /// use plimsoll_number::{Context, ExponentRange, Float, mul};
    /// let mut c = Context::new(53)?;
    /// c.exponents = ExponentRange::new(-1073, 1024)?; // that of a double
    /// let large = Float::from(1e200);
    /// assert!(mul(&large, &large, &mut c)?.0.is_infinite());
    /// # plimsoll_number::Result::Ok(())
    /// ```
    pub fn new(min: i64, max: i64) -> Result<ExponentRange> {
        if min > max || min < -EXPONENT_LIMIT || max > EXPONENT_LIMIT {
            return Err(Error::invalid(format!("exponents can't range from {min} to {max}")));
        }
        Ok(ExponentRange { min, max })
    }

    /// The smallest exponent.
    ///
    /// ```
    /// assert_eq!(plimsoll_number::ExponentRange::default().min(), 1 - (1 << 30));
    /// ```
    #[must_use]
    #[inline(always)]
    pub fn min(self) -> i64 {
        self.min
    }

    /// The largest exponent.
    ///
    /// ```
    /// assert_eq!(plimsoll_number::ExponentRange::default().max(), (1 << 30) - 1);
    /// ```
    #[must_use]
    #[inline(always)]
    pub fn max(self) -> i64 {
        self.max
    }
}

impl Default for ExponentRange {
    /// MPFR's default: 2^30 - 1 in both directions.
    fn default() -> ExponentRange {
        ExponentRange { min: 1 - (1 << 30), max: (1 << 30) - 1 }
    }
}

/// How results are rounded, and what happened on the way.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, div};
/// let mut c = Context::new(53).unwrap();
/// c.rounding = Round::Up;
/// let (third, direction) = div(&Float::from(1), &Float::from(3), &mut c).unwrap();
/// assert_eq!(third.to_f64(Round::Nearest), 0.33333333333333337);
/// assert!(direction.is_gt() && c.flags.inexact);
/// ```
#[derive(Clone, Debug)]
pub struct Context {
    /// How many bits a result has, at least 1.
    pub precision: u64,
    /// How a result is rounded.
    pub rounding: Round,
    /// The exponents that a result may have.
    pub exponents: ExponentRange,
    /// What happened so far.
    pub flags: Flags,
    /// How long a call may take, and how much memory it may use.
    pub limits: Limits,
    /// Memory for a few digits that is used again and again.
    pub(crate) work: Vec<u64>,
}

/// Lists with so many digits come from the limits, which count them.
const LONG: usize = 1 << 12;

impl Context {
    /// Results of so many bits, rounded to the nearest number, with MPFR's default exponent range.
    ///
    /// ```
    /// assert!(plimsoll_number::Context::new(0).is_err());
    /// ```
    pub fn new(precision: u64) -> Result<Context> {
        if precision == 0 {
            return Err(no_precision());
        }
        Ok(Context {
            precision,
            rounding: Round::Nearest,
            exponents: ExponentRange::default(),
            flags: Flags::default(),
            limits: Limits::none(),
            work: Vec::new(),
        })
    }

    /// How many digits a result has. A precision of 0 is an error, and so is one that no memory can hold. That leaves
    /// room for sums and products of such counts.
    #[inline(always)]
    pub(crate) fn digits(&self) -> Result<usize> {
        match digits_for(self.precision) {
            0 => Err(no_precision()),
            count if count > isize::MAX as usize / 64 => Err(Error::Stopped(Stop::Memory)),
            count => Ok(count),
        }
    }

    /// A context for a step on the way to a result: with the same limits, but with all exponents and flags of its own.
    pub(crate) fn inner(&self, precision: u64) -> Result<Context> {
        let mut inner = Context::new(precision)?;
        inner.exponents = ExponentRange::STEPS;
        inner.limits = self.limits.clone();
        Ok(inner)
    }

    /// Memory for so many digits, all of them 0. Hand it back with [`Context::give_back`].
    #[inline(always)]
    pub(crate) fn work(&mut self, count: usize) -> Result<Memory<u64>> {
        if count >= LONG {
            return self.limits.zeros(count);
        }
        let mut work = std::mem::take(&mut self.work);
        work.clear();
        work.resize(count, 0);
        Ok(work.into())
    }

    #[inline(always)]
    pub(crate) fn give_back(&mut self, work: Memory<u64>) {
        if let Some(work) = work.into_short() {
            self.work = work;
        }
    }
}

#[cold]
pub(crate) fn no_precision() -> Error {
    Error::invalid("a precision can't be 0")
}
