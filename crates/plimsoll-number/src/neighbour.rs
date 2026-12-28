//! The next number up or down.

use crate::context::{Context, ExponentRange};
use crate::float::{Float, Kind};
use crate::round::unused_bits;
use plimsoll_base::Result;

/// The next larger number of the same precision. No flag tells about it, except for NaN.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, next_above};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(next_above(&Float::from(1.0), &mut c).unwrap().to_f64(Round::Nearest), 1.0f64.next_up());
/// ```
pub fn next_above(x: &Float, c: &mut Context) -> Result<Float> {
    next(x, false, c)
}

/// The next smaller number of the same precision. No flag tells about it, except for NaN.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, next_below};
/// let mut c = Context::new(53).unwrap();
/// assert_eq!(next_below(&Float::from(1.0), &mut c).unwrap().to_f64(Round::Nearest), 1.0f64.next_down());
/// ```
pub fn next_below(x: &Float, c: &mut Context) -> Result<Float> {
    next(x, true, c)
}

/// The next number of the same precision on the way to `y`, or `x` itself if the two are equal.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, next_toward};
/// let mut c = Context::new(53).unwrap();
/// let next = next_toward(&Float::from(1.0), &Float::infinity(true), &mut c).unwrap();
/// assert_eq!(next.to_f64(Round::Nearest), 1.0f64.next_down());
/// ```
pub fn next_toward(x: &Float, y: &Float, c: &mut Context) -> Result<Float> {
    match y.partial_cmp(x) {
        None => next(&Float { precision: x.precision, ..Float::nan() }, false, c),
        Some(std::cmp::Ordering::Equal) => Ok(x.clone()),
        Some(order) => next(x, order.is_lt(), c),
    }
}

fn next(x: &Float, is_down: bool, c: &mut Context) -> Result<Float> {
    let mut out = x.clone();
    // Its neighbours have the precision of the number and the exponent range of the context.
    let mut own = Context::new(x.precision)?;
    own.exponents = c.exponents;
    let is_away = x.is_zero() || x.is_negative == is_down;
    match x.kind {
        Kind::Nan => c.flags.nan = true,
        Kind::Zero => own.smallest(&mut out, is_down)?,
        Kind::Infinite if is_away => {}
        Kind::Infinite => own.largest(&mut out, x.is_negative)?,
        Kind::Regular if is_away => away(&mut out, own.exponents)?,
        Kind::Regular => toward_zero(&mut out, own.exponents)?,
    }
    Ok(out)
}

fn away(x: &mut Float, range: ExponentRange) -> Result<()> {
    let step = 1 << unused_bits(x.precision);
    let digits = x.prepare(x.precision)?;
    if !plimsoll_digits::add_to(digits, &[step]) {
        return Ok(());
    }
    if let Some(top) = digits.last_mut() {
        *top = 1 << 63;
    }
    if x.exponent >= range.max() {
        x.set_special(Kind::Infinite, x.is_negative, x.precision);
    } else {
        x.exponent += 1;
    }
    Ok(())
}

fn toward_zero(x: &mut Float, range: ExponentRange) -> Result<()> {
    let step = 1 << unused_bits(x.precision);
    let digits = x.prepare(x.precision)?;
    plimsoll_digits::subtract_from(digits, &[step]);
    let Some(top) = digits.last_mut().filter(|top| **top >> 63 == 0) else { return Ok(()) };
    // It was a power of two. All bits are ones now, except for the first one.
    *top |= 1 << 63;
    if x.exponent <= range.min() {
        x.set_special(Kind::Zero, x.is_negative, x.precision);
    } else {
        x.exponent -= 1;
    }
    Ok(())
}
