//! Products, and sums with products that are rounded once.

use crate::add::add_parts;
use crate::context::Context;
use crate::float::{Float, INLINE, Kind, Part, digits_for};
use crate::round::{Raw, is_settled};
use crate::short::with_count;
use plimsoll_base::{Memory, Result};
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
    let count = digits_for(c.precision);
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
    let direction = fused(&mut out, a, b, (z, !z.is_negative), c)?;
    Ok((out, direction))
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
    let mut here = [0; HERE];
    if let Some(digits) = here.get_mut(..a.digits.len() + b.digits.len()) {
        return add_parts(out, exact_product(digits, a, b, c)?, z, c);
    }
    if let Some(direction) = fused_upper(out, a, b, z, c)? {
        return Ok(direction);
    }
    let product = Product::new(a, b, c)?;
    add_parts(out, product.part(), z, c)
}

/// Products of up to this many digits are kept without asking for memory.
const HERE: usize = 48;

/// From this many digits on, the upper half of a product and two sums take less time than the whole product and one.
const FUSED: usize = 100;

/// `a * b + z`, if the upper half of the product is enough to round it.
///
/// The product lies between its upper half and that plus the largest possible error. If both give the same result in
/// the same direction, with the same flags, then so does everything between them, because rounding keeps the order.
fn fused_upper(
    out: &mut Float,
    a: Part<'_>,
    b: Part<'_>,
    z: Part<'_>,
    c: &mut Context,
) -> Result<Option<Ordering>> {
    let count = a.digits.len();
    if count < FUSED || b.digits.len() != count {
        return Ok(None);
    }
    let mut product = Product::upper(a, b, c)?;
    let flags = c.flags;
    let below = add_parts(out, product.part(), z, c)?;
    let flags_below = std::mem::replace(&mut c.flags, flags);
    // The digits may have moved up by one bit.
    if plimsoll_digits::add_to(&mut product.digits[1..], &[2 * count as u64]) {
        return Ok(None);
    }
    let mut other = Float::default();
    let above = add_parts(&mut other, product.part(), z, c)?;
    let is_same = above == below
        && above != Equal
        && c.flags == flags_below
        && (other.kind, other.is_negative, other.exponent)
            == (out.kind, out.is_negative, out.exponent)
        && other.digits() == out.digits();
    if !is_same {
        c.flags = flags;
    }
    Ok(is_same.then_some(above))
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
        product_digits(&mut digits, a, b, c)?;
        Ok(Product::normal(a, b, digits))
    }

    /// The upper half of a product of numbers with the same length n. It is too small by less than 2 * n units of its
    /// second digit.
    fn upper(a: Part<'_>, b: Part<'_>, c: &Context) -> Result<Product> {
        let mut digits = c.limits.zeros(a.digits.len() + 2)?;
        upper_digits(&mut digits, a, b, c)?;
        Ok(Product::normal(a, b, digits))
    }

    /// Moves the digits up if their highest bit is 0.
    fn normal(a: Part<'_>, b: Part<'_>, mut digits: Memory<u64>) -> Product {
        let exponent = a.exponent + b.exponent - normalize(&mut digits);
        Product { is_negative: a.is_negative != b.is_negative, exponent, digits }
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
            let count = FUSED + i % 9;
            let (a, b) = (number(&mut random, count), number(&mut random, count));
            let mut c = Context::new(64 * count as u64 - random.below(130) as u64).unwrap();
            let mut z = number(&mut random, count);
            if i % 3 == 0 {
                z = crate::mul(&a, &b, &mut c).unwrap().0.negated();
            }
            z.exponent += [0, 0, 1, -64, 6_400, -6_400, 6_300][i % 7];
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
        assert!((5_000..9_900).contains(&settled), "{settled}");
    }
}
