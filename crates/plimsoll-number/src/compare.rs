//! Comparisons.

use crate::add::{compare_digits, compare_sizes, sub_to};
use crate::context::Context;
use crate::float::{Float, Kind};
use plimsoll_base::Result;
use std::cmp::Ordering::{self, Equal, Greater, Less};

/// Compares two numbers. NaN has no place among them, and +0 and -0 are equal.
///
/// The operators `<`, `==` and so on do the same.
impl PartialOrd for Float {
    #[inline]
    fn partial_cmp(&self, other: &Float) -> Option<Ordering> {
        let is_alike = (self.kind == other.kind) & (self.is_negative == other.is_negative);
        if is_alike && self.kind == Kind::Regular {
            // The digits are only looked for when the exponents don't decide it already.
            let digits = || compare_digits(self.digits.get(), other.digits.get());
            let order = self.exponent.cmp(&other.exponent).then_with(digits);
            return Some(if self.is_negative { order.reverse() } else { order });
        }
        if self.is_nan() || other.is_nan() { None } else { Some(self.rank().cmp(&other.rank())) }
    }
}

impl PartialEq for Float {
    fn eq(&self, other: &Float) -> bool {
        self.partial_cmp(other) == Some(Equal)
    }
}

impl Float {
    /// The total order of IEEE 754: -NaN, -infinity, ..., -0, +0, ..., +infinity, +NaN.
    ///
    /// ```
    /// use plimsoll_number::Float;
    /// assert!(Float::zero(true).total_cmp(&Float::zero(false)).is_lt());
    /// assert!(Float::infinity(false).total_cmp(&Float::nan()).is_lt());
    /// ```
    #[must_use]
    pub fn total_cmp(&self, other: &Float) -> Ordering {
        // -1 for a NaN below all numbers, and 1 for one above them.
        let place = |x: &Float| match (x.is_nan(), x.is_negative) {
            (false, _) => 0,
            (true, true) => -1,
            (true, false) => 1,
        };
        let order = self.partial_cmp(other).unwrap_or(Equal);
        let signs = other.is_negative.cmp(&self.is_negative);
        place(self).cmp(&place(other)).then(order).then(signs)
    }

    /// Enough to compare two numbers of different kinds or signs.
    fn rank(&self) -> i8 {
        let size = match self.kind {
            Kind::Zero | Kind::Nan => 0,
            Kind::Regular => 1,
            Kind::Infinite => 2,
        };
        if self.is_negative { -size } else { size }
    }
}

/// Compares two numbers. NaN counts as equal to everything, and raises the range flag.
///
/// ```
/// use plimsoll_number::{Context, Float, compare};
/// let mut c = Context::new(53).unwrap();
/// assert!(compare(&Float::from(1), &Float::from(2), &mut c).is_lt());
/// assert!(compare(&Float::nan(), &Float::from(2), &mut c).is_eq() && c.flags.range);
/// ```
#[inline]
pub fn compare(a: &Float, b: &Float, c: &mut Context) -> Ordering {
    a.partial_cmp(b).unwrap_or_else(|| {
        c.flags.range = true;
        Equal
    })
}

/// Compares two numbers without their signs. NaN counts as equal to everything, and raises the range
/// flag.
///
/// ```
/// use plimsoll_number::{Context, Float, compare_abs};
/// let mut c = Context::new(53).unwrap();
/// assert!(compare_abs(&Float::from(-3), &Float::from(2), &mut c).is_gt());
/// ```
pub fn compare_abs(a: &Float, b: &Float, c: &mut Context) -> Ordering {
    if a.is_regular() && b.is_regular() {
        return compare_sizes(a.part(), b.part());
    }
    if a.is_nan() || b.is_nan() {
        c.flags.range = true;
        return Equal;
    }
    a.rank().abs().cmp(&b.rank().abs())
}

/// The smaller one of two numbers, rounded. NaN counts only if both are NaN, and -0 is below +0.
///
/// ```
/// use plimsoll_number::{Context, Float, min};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(min(&Float::from(1), &Float::from(2), &mut c).unwrap().0, Float::from(1));
/// assert_eq!(min(&Float::nan(), &Float::from(2), &mut c).unwrap().0, Float::from(2));
/// ```
pub fn min(a: &Float, b: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    pick(a, b, Less, c)
}

/// The larger one of two numbers, rounded. NaN counts only if both are NaN, and -0 is below +0.
///
/// ```
/// use plimsoll_number::{Context, Float, max};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(max(&Float::from(1), &Float::from(2), &mut c).unwrap().0, Float::from(2));
/// ```
pub fn max(a: &Float, b: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    pick(a, b, Greater, c)
}

fn pick(a: &Float, b: &Float, wanted: Ordering, c: &mut Context) -> Result<(Float, Ordering)> {
    let picked = match (a.is_nan(), b.is_nan()) {
        (true, _) => b,
        (_, true) => a,
        _ if b.total_cmp(a) == wanted => b,
        _ => a,
    };
    crate::convert::round(picked, c)
}

/// `a - b` if `a` is larger, and +0 if not. The direction follows.
///
/// ```
/// use plimsoll_number::{Context, Float, dim};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(dim(&Float::from(5), &Float::from(3), &mut c).unwrap().0, Float::from(2));
/// assert!(dim(&Float::from(3), &Float::from(5), &mut c).unwrap().0.is_zero());
/// ```
pub fn dim(a: &Float, b: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = match a.partial_cmp(b) {
        None => c.not_a_number(&mut out),
        Some(Greater) => sub_to(&mut out, a, b, c),
        Some(_) => c.zero(&mut out, false, Equal),
    };
    Ok((out, direction?))
}
