//! Products, and sums with products that are rounded once.

use crate::add::{add_parts, combine, negate};
use crate::context::Context;
use crate::divide::copy_top;
use crate::float::{Float, INLINE, Kind, Part};
use crate::round::{Raw, is_settled};
use crate::short::with_count;
use plimsoll_base::{Memory, Result};
use plimsoll_digits::subtract_from;
use std::cmp::Ordering::{self, Equal};

/// `a * b`, and the direction in which it was rounded.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, mul};
/// let mut c = Context::new(4).unwrap();
/// let (product, direction) = mul(&Float::from(3), &Float::from(7), &mut c).unwrap();
/// assert_eq!(product.to_f64(Round::Nearest), 20.0);
/// assert!(direction.is_lt());
/// ```
pub fn mul(a: &Float, b: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = mul_to(&mut out, a, b, c)?;
    Ok((out, direction))
}

/// `a * b`, written into a number that exists already.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, mul_to};
/// let mut c = Context::new(53).unwrap();
/// let mut product = Float::default();
/// mul_to(&mut product, &Float::from(3), &Float::from(7), &mut c).unwrap();
/// assert_eq!(product.to_f64(Round::Nearest), 21.0);
/// ```
#[inline]
pub fn mul_to(out: &mut Float, a: &Float, b: &Float, c: &mut Context) -> Result<Ordering> {
    with_count!(c, short::multiply(out, a, b, c), multiply_any(out, a, b, c))
}

/// The product of two numbers of any kind and length.
#[inline(never)]
pub(crate) fn multiply_any(
    out: &mut Float,
    a: &Float,
    b: &Float,
    c: &mut Context,
) -> Result<Ordering> {
    if a.kind != Kind::Regular || b.kind != Kind::Regular {
        return Ok(special_product(out, a, b, c));
    }
    multiply_parts(out, a.part(), b.part(), c)
}

/// The product of two regular numbers.
pub(crate) fn multiply_parts(
    out: &mut Float,
    a: Part<'_>,
    b: Part<'_>,
    c: &mut Context,
) -> Result<Ordering> {
    let count = c.digits()?;
    if count > INLINE
        && a.digits.len() == count
        && b.digits.len() == count
        && let Some(direction) = multiply_upper(out, a, b, c)?
    {
        return Ok(direction);
    }
    let is_negative = a.is_negative != b.is_negative;
    let mut work = c.work(a.digits.len() + b.digits.len())?;
    let done = product_digits(&mut work, a, b, c);
    let exponent = a.exponent + b.exponent;
    let raw = Raw { is_negative, exponent, digits: &work, is_more: false };
    let direction = done.and_then(|()| c.finish(out, raw));
    c.give_back(work);
    direction
}

/// The product, if its upper half is enough to round it. Exact results never are.
fn multiply_upper(
    out: &mut Float,
    a: Part<'_>,
    b: Part<'_>,
    c: &mut Context,
) -> Result<Option<Ordering>> {
    let count = a.digits.len();
    let mut work = c.work(count + 2)?;
    upper_digits(&mut work, a, b, c)?;
    let mut direction = None;
    if is_settled(&work, c.precision, count as u64) {
        let is_negative = a.is_negative != b.is_negative;
        let exponent = a.exponent + b.exponent;
        direction =
            Some(c.finish(out, Raw { is_negative, exponent, digits: &work, is_more: true })?);
    }
    c.give_back(work);
    Ok(direction)
}

/// `a * a`, and the direction in which it was rounded.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, sqr};
/// let mut c = Context::new(53).unwrap();
/// let (square, _) = sqr(&Float::from(-3), &mut c).unwrap();
/// assert_eq!(square.to_f64(Round::Nearest), 9.0);
/// ```
pub fn sqr(a: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    mul(a, a, c)
}

/// `a * a`, written into a number that exists already.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, sqr_to};
/// let mut c = Context::new(53).unwrap();
/// let mut square = Float::default();
/// sqr_to(&mut square, &Float::from(5), &mut c).unwrap();
/// assert_eq!(square.to_f64(Round::Nearest), 25.0);
/// ```
#[inline]
pub fn sqr_to(out: &mut Float, a: &Float, c: &mut Context) -> Result<Ordering> {
    mul_to(out, a, a, c)
}

/// The digits of a product. A number times itself is done faster.
fn product_digits(work: &mut [u64], a: Part<'_>, b: Part<'_>, c: &Context) -> Result<()> {
    if std::ptr::eq(a.digits, b.digits) {
        plimsoll_digits::square(work, a.digits, &c.limits)
    } else {
        plimsoll_digits::multiply(work, a.digits, b.digits, &c.limits)
    }
}

/// The upper digits of a product, two more than each of the two numbers has.
fn upper_digits(work: &mut [u64], a: Part<'_>, b: Part<'_>, c: &Context) -> Result<()> {
    if std::ptr::eq(a.digits, b.digits) {
        plimsoll_digits::square_high(work, a.digits, &c.limits)
    } else {
        plimsoll_digits::multiply_high(work, a.digits, b.digits, &c.limits)
    }
}

/// The product when at least one of the two is not regular.
#[cold]
fn special_product(out: &mut Float, a: &Float, b: &Float, c: &mut Context) -> Ordering {
    use Kind::{Infinite, Nan, Zero};
    let is_negative = a.is_negative != b.is_negative;
    match (a.kind, b.kind) {
        (Nan, _) | (_, Nan) | (Infinite, Zero) | (Zero, Infinite) => c.not_a_number(out),
        (Infinite, _) | (_, Infinite) => c.infinite(out, is_negative),
        _ => c.zero(out, is_negative, Equal),
    }
}

/// `a * b + z`, rounded only once, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, fma};
/// let mut c = Context::new(53).unwrap();
/// let x = Float::from(1.0 + f64::EPSILON);
/// let (rest, _) = fma(&x, &x, &Float::from(-1.0 - 2.0 * f64::EPSILON), &mut c).unwrap();
/// assert_eq!(rest.to_f64(Round::Nearest), f64::EPSILON * f64::EPSILON);
/// ```
pub fn fma(a: &Float, b: &Float, z: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = fma_to(&mut out, a, b, z, c)?;
    Ok((out, direction))
}

/// `a * b + z`, written into a number that exists already.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, fma_to};
/// let mut c = Context::new(53).unwrap();
/// let mut out = Float::default();
/// fma_to(&mut out, &Float::from(2), &Float::from(3), &Float::from(4), &mut c).unwrap();
/// assert_eq!(out.to_f64(Round::Nearest), 10.0);
/// ```
#[inline]
pub fn fma_to(
    out: &mut Float,
    a: &Float,
    b: &Float,
    z: &Float,
    c: &mut Context,
) -> Result<Ordering> {
    fused(out, a, b, (z, z.is_negative), c)
}

/// `a * b - z`, rounded only once, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, fms};
/// let mut c = Context::new(53).unwrap();
/// let (out, _) = fms(&Float::from(2), &Float::from(3), &Float::from(4), &mut c).unwrap();
/// assert_eq!(out.to_f64(Round::Nearest), 2.0);
/// ```
pub fn fms(a: &Float, b: &Float, z: &Float, c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let direction = fms_to(&mut out, a, b, z, c)?;
    Ok((out, direction))
}

/// `a * b - z`, written into a number that exists already.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, fms_to};
/// let mut c = Context::new(53).unwrap();
/// let mut out = Float::default();
/// fms_to(&mut out, &Float::from(2), &Float::from(3), &Float::from(4), &mut c).unwrap();
/// assert_eq!(out.to_f64(Round::Nearest), 2.0);
/// ```
#[inline]
pub fn fms_to(
    out: &mut Float,
    a: &Float,
    b: &Float,
    z: &Float,
    c: &mut Context,
) -> Result<Ordering> {
    fused(out, a, b, (z, !z.is_negative), c)
}

/// `a * b` plus the size of `z` with another sign.
#[inline]
fn fused(
    out: &mut Float,
    a: &Float,
    b: &Float,
    z: (&Float, bool),
    c: &mut Context,
) -> Result<Ordering> {
    with_count!(c, short_fuse::fuse(out, a, b, z, c), fused_any(out, a, b, z, c))
}

/// The same for numbers of any kind and length.
#[inline(never)]
pub(crate) fn fused_any(
    out: &mut Float,
    a: &Float,
    b: &Float,
    (z, z_is_negative): (&Float, bool),
    c: &mut Context,
) -> Result<Ordering> {
    let is_negative = a.is_negative != b.is_negative;
    if a.kind != Kind::Regular || b.kind != Kind::Regular || z.kind != Kind::Regular {
        // An infinity or a zero decides, so the product needs only its kind and sign.
        if z.kind == Kind::Zero && a.is_regular() && b.is_regular() {
            return mul_to(out, a, b, c);
        }
        let flags = c.flags;
        let mut product = Float::default();
        if a.is_regular() && b.is_regular() {
            product = Float::special(Kind::Zero, is_negative, 1);
        } else {
            special_product(&mut product, a, b, c);
            c.flags = flags;
        }
        return crate::add::add_any(out, &product, z, z_is_negative, c);
    }
    let (a, b, z) = (a.part(), b.part(), Part { is_negative: z_is_negative, ..z.part() });
    if let Some(direction) = fused_upper(out, a, b, z, c)? {
        return Ok(direction);
    }
    let product = Product::new(a, b, c)?;
    add_parts(out, product.part(), z, c)
}

/// `a * b + z`, if the upper half of the product is enough to round it. Exact results never are.
fn fused_upper(
    out: &mut Float,
    a: Part<'_>,
    b: Part<'_>,
    z: Part<'_>,
    c: &mut Context,
) -> Result<Option<Ordering>> {
    let count = a.digits.len();
    let length = count + 2;
    let exponent = a.exponent + b.exponent;
    if count <= INLINE
        || count < c.digits()?
        || b.digits.len() != count
        || z.digits.len() > length
        || exponent.abs_diff(z.exponent) >= 64 * count as u64
    {
        return Ok(None);
    }
    let mut work = c.work(3 * length + 1)?;
    let (digits, others) = work.split_at_mut(length);
    let (longer_z, sum) = others.split_at_mut(length);
    upper_digits(digits, a, b, c)?;
    let is_negative = a.is_negative != b.is_negative;
    let product = Part { is_negative, exponent, digits };
    // The exact product is larger by less than n units of the second digit.
    let raw = add_to_larger(sum, longer_z, product, z, count as u64);
    let mut direction = None;
    if let Some(raw) = raw
        && is_settled(raw.digits, c.precision, count as u64 + 2)
    {
        direction = Some(c.finish(out, raw)?);
    }
    c.give_back(work);
    Ok(direction)
}

/// `product + z`, where the exact product is larger than this one by less than `error` units of its second digit. The
/// result is smaller than the exact one, by less than `error + 2` units of its own second digit. Gives nothing if
/// it isn't above zero.
///
/// `sum` needs one digit more than the product, and `longer_z` as many, which are 0.
fn add_to_larger<'a>(
    sum: &'a mut [u64],
    longer_z: &mut [u64],
    product: Part<'_>,
    z: Part<'_>,
    error: u64,
) -> Option<Raw<'a>> {
    let length = product.digits.len();
    let gap = product.exponent.abs_diff(z.exponent);
    let shift = ((gap / 64) as usize, (gap % 64) as u32);
    let is_sum = product.is_negative == z.is_negative;
    // The one with the larger exponent stays in its place. If that is z, the units of the product become smaller. What
    // falls off below is less than one unit.
    let mut is_product = product.exponent >= z.exponent;
    let is_below = if is_product {
        combine(sum, product.digits, z.digits, shift, is_sum)
    } else {
        copy_top(longer_z, z.digits);
        combine(sum, longer_z, product.digits, shift, is_sum)
    };
    if is_below {
        // The other one was larger. That can only be z, because its highest bit is 1.
        negate(sum);
        is_product = false;
    }
    let is_negative = if is_sum || is_product { product.is_negative } else { z.is_negative };
    if !is_sum && !is_product && subtract_from(&mut sum[1..], &[error + 1]) {
        // Too little was subtracted from z, so the sum was too large.
        return None;
    }
    let digits = if sum[length] == 0 { &sum[..length] } else { &*sum };
    let exponent = product.exponent.max(z.exponent) + 64 * (digits.len() - length) as i64;
    Some(Raw { is_negative, exponent, digits, is_more: true })
}

/// Moves the digits of a product up if their highest bit is 0, and says by how many bits. Two numbers from 1/2 to 1
/// have a product from 1/4 to 1, so that is one at most.
#[inline]
fn normalize(digits: &mut [u64]) -> i64 {
    if digits.last().is_none_or(|top| top >> 63 == 1) {
        return 0;
    }
    plimsoll_digits::shift_left_in(digits, 0, 1);
    1
}

/// The exact product of two regular numbers, in a list that has as many digits as both together.
pub(crate) fn exact_product<'a>(
    digits: &'a mut [u64],
    a: Part<'_>,
    b: Part<'_>,
    c: &Context,
) -> Result<Part<'a>> {
    product_digits(digits, a, b, c)?;
    let exponent = a.exponent + b.exponent - normalize(digits);
    Ok(Part { is_negative: a.is_negative != b.is_negative, exponent, digits })
}

/// A product with a list of its own.
pub(crate) struct Product {
    is_negative: bool,
    exponent: i64,
    digits: Memory<u64>,
}

impl Product {
    pub(crate) fn new(a: Part<'_>, b: Part<'_>, c: &Context) -> Result<Product> {
        let mut digits = c.limits.zeros(a.digits.len() + b.digits.len())?;
        let Part { is_negative, exponent, .. } = exact_product(&mut digits, a, b, c)?;
        Ok(Product { is_negative, exponent, digits })
    }

    pub(crate) fn part(&self) -> Part<'_> {
        Part { is_negative: self.is_negative, exponent: self.exponent, digits: &self.digits }
    }
}

/// `x * y + z * t`, rounded only once, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, fmma};
/// let mut c = Context::new(53).unwrap();
/// let [x, y, z, t] = [2, 3, 4, 5].map(Float::from);
/// let (out, _) = fmma(&x, &y, &z, &t, &mut c).unwrap();
/// assert_eq!(out.to_f64(Round::Nearest), 26.0);
/// ```
pub fn fmma(
    x: &Float,
    y: &Float,
    z: &Float,
    t: &Float,
    c: &mut Context,
) -> Result<(Float, Ordering)> {
    two_products([x, y], [z, t], false, c)
}

/// `x * y - z * t`, rounded only once, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, fmms};
/// let mut c = Context::new(53).unwrap();
/// let [x, y, z, t] = [2, 3, 4, 5].map(Float::from);
/// let (out, _) = fmms(&x, &y, &z, &t, &mut c).unwrap();
/// assert_eq!(out.to_f64(Round::Nearest), -14.0);
/// ```
pub fn fmms(
    x: &Float,
    y: &Float,
    z: &Float,
    t: &Float,
    c: &mut Context,
) -> Result<(Float, Ordering)> {
    two_products([x, y], [z, t], true, c)
}

fn two_products(
    [x, y]: [&Float; 2],
    [z, t]: [&Float; 2],
    is_difference: bool,
    c: &mut Context,
) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let is_negative = z.is_negative != (t.is_negative != is_difference);
    let direction = if z.is_regular() && t.is_regular() {
        let second = Product::new(z.part(), t.part(), c)?;
        if x.is_regular() && y.is_regular() {
            let first = Product::new(x.part(), y.part(), c)?;
            let second = Part { is_negative, ..second.part() };
            add_parts(&mut out, first.part(), second, c)?
        } else {
            let one = signed_one(is_negative);
            // The first product is a zero, an infinity or NaN.
            let kind = special_kind(x, y);
            match kind.kind {
                Kind::Zero => c.round_part(&mut out, Part { is_negative, ..second.part() })?,
                _ => crate::add::add_to(&mut out, &kind, &one, c)?,
            }
        }
    } else {
        let second = Float { is_negative, ..special_kind(z, t) };
        fused(&mut out, x, y, (&second, is_negative), c)?
    };
    Ok((out, direction))
}

fn signed_one(is_negative: bool) -> Float {
    let one = Float::from(1);
    if is_negative { one.negated() } else { one }
}

/// The product of two numbers that are not both regular.
fn special_kind(a: &Float, b: &Float) -> Float {
    use Kind::{Infinite, Nan, Zero};
    let kind = match (a.kind, b.kind) {
        (Nan, _) | (_, Nan) | (Infinite, Zero) | (Zero, Infinite) => Nan,
        (Infinite, _) | (_, Infinite) => Infinite,
        _ => Zero,
    };
    Float::special(kind, a.is_negative != b.is_negative, 1)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::context::Round;
    use plimsoll_base::{Limits, Random};

    /// A number of `count` digits, most of which are often all 0 or all 1. The product of two of those is very
    /// close to a number of the same precision, or to halfway between two.
    pub(crate) fn number(random: &mut Random, count: usize) -> Float {
        let mut digits = match random.below(4) {
            0 => random.digits(count, 0),
            1 => vec![u64::MAX; count],
            _ => vec![0; count],
        };
        digits[0] ^= random.word() >> random.below(64);
        digits[count - 1] |= 1 << 63;
        let mut x = Float::default();
        x.prepare(64 * count as u64, &Limits::none()).unwrap().copy_from_slice(&digits);
        (x.kind, x.exponent, x.is_negative) = (Kind::Regular, 0, random.word() & 1 == 1);
        x
    }

    /// Rounding from the upper half gives what the whole product gives.
    #[test]
    fn upper_halves_round_like_whole_products() {
        let mut random = Random::new(3);
        let mut settled = 0;
        for i in 0..20_000 {
            let count = 5 + i % 40 + 60 * usize::from(i % 50 == 0);
            let a = number(&mut random, count);
            let b = if i % 3 == 0 { a.clone() } else { number(&mut random, count) };
            let b = if i % 3 == 0 { &a } else { &b };
            let mut c = Context::new(64 * count as u64 - random.below(64) as u64).unwrap();
            for rounding in [Round::Nearest, Round::Zero, Round::Up, Round::Down, Round::Away] {
                c.rounding = rounding;
                let (mut fast, mut slow) = (Float::default(), Float::default());
                let Some(direction) =
                    multiply_upper(&mut fast, a.part(), b.part(), &mut c).unwrap()
                else {
                    continue;
                };
                settled += 1;
                let whole = Product::new(a.part(), b.part(), &c).unwrap();
                let expected = c.round_part(&mut slow, whole.part()).unwrap();
                assert_eq!(
                    (direction, fast.digits(), fast.exponent),
                    (expected, slow.digits(), slow.exponent)
                );
            }
        }
        // Neither all nor none, or this would test nothing.
        assert!((50_000..99_000).contains(&settled), "{settled}");
    }

    /// The same for a product and a sum. The sums are often close to a number, or nearly cancel out.
    #[test]
    fn upper_halves_are_enough_for_fused_sums() {
        let mut random = Random::new(4);
        let mut settled = 0;
        for i in 0..2_000 {
            let count = 5 + i % 40 + 60 * usize::from(i % 50 == 0);
            let (a, b) = (number(&mut random, count), number(&mut random, count));
            let mut c = Context::new(64 * count as u64 - random.below(130) as u64).unwrap();
            let mut z = number(&mut random, count);
            if i % 3 == 0 {
                z = crate::mul(&a, &b, &mut c).unwrap().0.negated();
            }
            let far = 64 * count as i64;
            z.exponent += [0, 0, 1, -1, -64, 65, far, -far, far - 100, 90 - far][i % 10];
            if i % 3 == 1 {
                z = just_beside(&mut random, &a, &b, &c);
            }
            for rounding in [Round::Nearest, Round::Zero, Round::Up, Round::Down, Round::Away] {
                c.rounding = rounding;
                let (mut fast, mut slow) = (Float::default(), Float::default());
                let Some(direction) =
                    fused_upper(&mut fast, a.part(), b.part(), z.part(), &mut c).unwrap()
                else {
                    continue;
                };
                settled += 1;
                let whole = Product::new(a.part(), b.part(), &c).unwrap();
                let expected = add_parts(&mut slow, whole.part(), z.part(), &mut c).unwrap();
                assert_eq!(
                    (direction, fast.digits(), fast.exponent),
                    (expected, slow.digits(), slow.exponent)
                );
            }
        }
        assert!((4_000..6_700).contains(&settled), "{settled}");
    }

    /// A number z for which a * b + z lies a hair beside a number with the precision of the context, or halfway
    /// between two.
    fn just_beside(random: &mut Random, a: &Float, b: &Float, c: &Context) -> Float {
        let mut wide = Context::new(c.precision + 1).unwrap();
        let mut near = random_number(random, a.digits().len(), &mut wide);
        near.exponent = 3 - random.below(70) as i64;
        let product = Product::new(a.part(), b.part(), c).unwrap();
        let product = Part { is_negative: !product.is_negative, ..product.part() };
        wide.precision = 64 * (a.digits().len() as u64 + 2);
        wide.rounding = if random.word() & 1 == 1 { Round::Up } else { Round::Down };
        let mut z = Float::default();
        add_parts(&mut z, near.part(), product, &mut wide).unwrap();
        z
    }

    fn random_number(random: &mut Random, count: usize, c: &mut Context) -> Float {
        let digits = random.digits(count + 1, 0);
        let raw = Raw {
            is_negative: random.word() & 1 == 1,
            exponent: 0,
            digits: &digits,
            is_more: false,
        };
        let mut out = Float::default();
        c.finish(&mut out, raw).unwrap();
        out
    }
}
