//! A number and a fraction, with a single rounding.

use crate::add::{add_parts, add_whole, compare_sizes};
use crate::compare::compare;
use crate::context::{Context, Round};
use crate::divide::divide_with_rest;
use crate::float::Float;
use crate::multiply::{Product, mul_to};
use plimsoll_base::Result;
use std::cmp::Ordering::{self, Equal};

/// A fraction of two whole numbers. It need not be in lowest terms.
///
/// Zero below the line stands for an infinity, or for NaN if zero is above it, too.
///
/// ```
/// use plimsoll_number::{Context, Float, Fraction, Round, add_fraction};
/// let third = Fraction::new(false, &[1], &[3]).unwrap();
/// let mut c = Context::new(53).unwrap();
/// let (x, _) = add_fraction(&Float::from(1), &third, &mut c).unwrap();
/// assert_eq!(x.to_f64(Round::Nearest), 4.0 / 3.0);
/// ```
#[derive(Clone, Debug)]
pub struct Fraction {
    above: Float,
    below: Float,
}

impl Fraction {
    /// The sign, and the digits above and below the line, the lowest first.
    ///
    /// ```
    /// assert!(plimsoll_number::Fraction::new(true, &[1], &[3]).is_ok());
    /// ```
    pub fn new(is_negative: bool, above: &[u64], below: &[u64]) -> Result<Fraction> {
        let mut above = Float::from_digits(is_negative, above, 0)?;
        // A fraction has no negative zero.
        above.is_negative &= above.is_regular();
        Ok(Fraction { above, below: Float::from_digits(false, below, 0)? })
    }

    /// The fraction as a number, if that needs no rounding because it is zero, infinite or NaN.
    fn special(&self) -> Option<Float> {
        match (self.above.is_zero(), self.below.is_zero()) {
            (true, true) => Some(Float::nan()),
            (true, false) => Some(Float::zero(false)),
            (false, true) => Some(Float::infinity(self.above.is_negative)),
            _ => None,
        }
    }

    fn negated(&self, c: &Context) -> Result<Fraction> {
        let above = self.above.copy(&c.limits)?.negated();
        Ok(Fraction { above, below: self.below.copy(&c.limits)? })
    }
}

/// `x` plus a fraction, and the direction in which it was rounded.
///
/// ```
/// use plimsoll_number::{Context, Float, Fraction, add_fraction};
/// let mut c = Context::new(53).unwrap();
/// let half = Fraction::new(false, &[1], &[2]).unwrap();
/// assert_eq!(add_fraction(&Float::from(1), &half, &mut c).unwrap().0, Float::from(1.5));
/// ```
pub fn add_fraction(x: &Float, y: &Fraction, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    if let Some(special) = y.special() {
        return add_whole(x, &special, c);
    }
    if x.is_zero() {
        let direction = divide_with_rest(&mut out, y.above.part(), y.below.part(), false, c)?;
        return Ok((out, direction));
    }
    if !x.is_regular() {
        return crate::convert::round(x, c);
    }
    // x + n / d is (x * d + n) / d. The sum is cut off after enough bits that every product of d with a
    // number in the middle between two results still fits. So cutting it off can't move it past one.
    let product = Product::new(x.part(), y.below.part(), c)?;
    let mut wide = c.inner(c.precision.saturating_add(y.below.precision).saturating_add(2))?;
    wide.rounding = Round::Zero;
    let mut sum = Float::default();
    let is_cut = add_parts(&mut sum, product.part(), y.above.part(), &mut wide)? != Equal;
    drop(product);
    let _room = c.limits.room(8 * sum.digits().len())?;
    let direction = if sum.is_zero() {
        c.zero(&mut out, c.sign_of_zero(), Equal)?
    } else {
        divide_with_rest(&mut out, sum.part(), y.below.part(), is_cut, c)?
    };
    Ok((out, direction))
}

/// `x` minus a fraction, and the direction in which it was rounded.
///
/// ```
/// use plimsoll_number::{Context, Float, Fraction, sub_fraction};
/// let mut c = Context::new(53).unwrap();
/// let half = Fraction::new(false, &[1], &[2]).unwrap();
/// assert_eq!(sub_fraction(&Float::from(1), &half, &mut c).unwrap().0, Float::from(0.5));
/// ```
pub fn sub_fraction(x: &Float, y: &Fraction, c: &mut Context) -> Result<(Float, Ordering)> {
    add_fraction(x, &y.negated(c)?, c)
}

/// `x` times a fraction, and the direction in which it was rounded.
///
/// ```
/// use plimsoll_number::{Context, Float, Fraction, mul_fraction};
/// let mut c = Context::new(53).unwrap();
/// let half = Fraction::new(false, &[1], &[2]).unwrap();
/// assert_eq!(mul_fraction(&Float::from(3), &half, &mut c).unwrap().0, Float::from(1.5));
/// ```
pub fn mul_fraction(x: &Float, y: &Fraction, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = match y.special() {
        Some(special) => mul_to(&mut out, x, &special, c)?,
        None if !x.is_regular() => mul_to(&mut out, x, &y.above, c)?,
        None => {
            let product = Product::new(x.part(), y.above.part(), c)?;
            divide_with_rest(&mut out, product.part(), y.below.part(), false, c)?
        }
    };
    Ok((out, direction))
}

/// `x` divided by a fraction, and the direction in which it was rounded.
///
/// ```
/// use plimsoll_number::{Context, Float, Fraction, div_fraction};
/// let mut c = Context::new(53).unwrap();
/// let half = Fraction::new(false, &[1], &[2]).unwrap();
/// assert_eq!(div_fraction(&Float::from(3), &half, &mut c).unwrap().0, Float::from(6));
/// ```
pub fn div_fraction(x: &Float, y: &Fraction, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = match y.special() {
        Some(special) => crate::divide::div_to(&mut out, x, &special, c)?,
        None if !x.is_regular() => crate::divide::div_to(&mut out, x, &y.above, c)?,
        None => {
            let product = Product::new(x.part(), y.below.part(), c)?;
            divide_with_rest(&mut out, product.part(), y.above.part(), false, c)?
        }
    };
    Ok((out, direction))
}

/// A fraction divided by `y`, and the direction in which it was rounded.
///
/// ```
/// use plimsoll_number::{Context, Float, Fraction, fraction_div};
/// let mut c = Context::new(53).unwrap();
/// let half = Fraction::new(false, &[1], &[2]).unwrap();
/// assert_eq!(fraction_div(&half, &Float::from(2), &mut c).unwrap().0, Float::from(0.25));
/// ```
pub fn fraction_div(x: &Fraction, y: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = match x.special() {
        Some(special) => crate::divide::div_to(&mut out, &special, y, c)?,
        None if !y.is_regular() => crate::divide::div_to(&mut out, &x.above, y, c)?,
        None => {
            let product = Product::new(y.part(), x.below.part(), c)?;
            divide_with_rest(&mut out, x.above.part(), product.part(), false, c)?
        }
    };
    Ok((out, direction))
}

/// Compares a number with a fraction. NaN is taken for equal, and raises the range flag.
///
/// ```
/// use plimsoll_number::{Context, Float, Fraction, compare_fraction};
/// let mut c = Context::new(53).unwrap();
/// let third = Fraction::new(false, &[1], &[3]).unwrap();
/// assert!(compare_fraction(&Float::from(0.3), &third, &mut c).unwrap().is_lt());
/// ```
pub fn compare_fraction(x: &Float, y: &Fraction, c: &mut Context) -> Result<Ordering> {
    if let Some(special) = y.special() {
        return Ok(compare(x, &special, c));
    }
    if !x.is_regular() || x.is_negative != y.above.is_negative {
        return Ok(compare(x, &y.above, c));
    }
    let product = Product::new(x.part(), y.below.part(), c)?;
    let order = compare_sizes(product.part(), y.above.part());
    Ok(if x.is_negative { order.reverse() } else { order })
}
