//! Sums and dot products of long lists, rounded only once.

use crate::context::Context;
use crate::float::{Float, Kind, Part, reserve};
use crate::multiply::Product;
use plimsoll_base::Result;
use std::cmp::Ordering::{self, Equal};

/// The sum of a list, rounded only once, and the direction.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, sum};
/// let mut c = Context::new(53).unwrap();
/// let list = [1e100, 1.0, -1e100].map(Float::from);
/// let (total, _) = sum(&list, &mut c).unwrap();
/// assert_eq!(total.to_f64(Round::Nearest), 1.0);
/// ```
pub fn sum(list: &[Float], c: &mut Context) -> Result<(Float, Ordering)> {
    let mut out = Float::default();
    let mut kinds = Kinds::default();
    list.iter().for_each(|x| kinds.see(x.kind, x.is_negative));
    if let Some(direction) = kinds.special(&mut out, c) {
        return Ok((out, direction));
    }
    let parts = list.iter().filter(|x| x.is_regular()).map(Float::part).collect();
    let direction = sum_parts(&mut out, parts, c)?;
    Ok((out, direction))
}

/// The sum of all `a[i] * b[i]`, rounded only once, and the direction. The lists have the same length.
///
/// ```
/// use plimsoll_number::{Context, Float, Round, dot};
/// let mut c = Context::new(53).unwrap();
/// let (a, b) = ([1, 2, 3].map(Float::from), [4, 5, 6].map(Float::from));
/// assert_eq!(dot(&a, &b, &mut c).unwrap().0.to_f64(Round::Nearest), 32.0);
/// assert!(dot(&a, &b[..2], &mut c).is_err());
/// ```
pub fn dot(a: &[Float], b: &[Float], c: &mut Context) -> Result<(Float, Ordering)> {
    if a.len() != b.len() {
        return Err(plimsoll_base::Error::invalid("the two lists have different lengths"));
    }
    let mut out = Float::default();
    let mut kinds = Kinds::default();
    let mut products = Vec::with_capacity(a.len());
    for (a, b) in a.iter().zip(b) {
        let is_negative = a.is_negative != b.is_negative;
        let kind = match (a.kind, b.kind) {
            (Kind::Regular, Kind::Regular) => {
                products.push(Product::new(a.part(), b.part(), c)?);
                Kind::Regular
            }
            (Kind::Nan, _) | (_, Kind::Nan) => Kind::Nan,
            (Kind::Infinite, Kind::Zero) | (Kind::Zero, Kind::Infinite) => Kind::Nan,
            (Kind::Infinite, _) | (_, Kind::Infinite) => Kind::Infinite,
            _ => Kind::Zero,
        };
        kinds.see(kind, is_negative);
    }
    if let Some(direction) = kinds.special(&mut out, c) {
        return Ok((out, direction));
    }
    let direction = sum_parts(&mut out, products.iter().map(Product::part).collect(), c)?;
    Ok((out, direction))
}

/// Which kinds of numbers a list has, with their signs: `[positive, negative]`.
#[derive(Default)]
struct Kinds {
    has_nan: bool,
    infinite: [bool; 2],
    zero: [bool; 2],
    has_regular: bool,
}

impl Kinds {
    fn see(&mut self, kind: Kind, is_negative: bool) {
        match kind {
            Kind::Nan => self.has_nan = true,
            Kind::Infinite => self.infinite[usize::from(is_negative)] = true,
            Kind::Zero => self.zero[usize::from(is_negative)] = true,
            Kind::Regular => self.has_regular = true,
        }
    }

    /// The result, unless regular numbers decide it.
    fn special(&self, out: &mut Float, c: &mut Context) -> Option<Ordering> {
        match (self.infinite, self.zero) {
            _ if self.has_nan => Some(c.not_a_number(out)),
            ([true, true], _) => Some(c.not_a_number(out)),
            ([true, false], _) => Some(c.infinite(out, false)),
            ([false, true], _) => Some(c.infinite(out, true)),
            _ if self.has_regular => None,
            // Without any number at all the sum is +0.
            (_, [_, false]) => Some(c.zero(out, false, Equal)),
            (_, [false, true]) => Some(c.zero(out, true, Equal)),
            _ => Some(c.zero(out, c.sign_of_zero(), Equal)),
        }
    }
}

/// The sum of regular numbers.
///
/// The numbers are sorted, the largest exponent first, and cut into groups. Within a group they are added
/// exactly. All numbers after a group together are too small to matter for more than the last step of the
/// rounding, so of them only the sign of their sum is needed.
fn sum_parts(out: &mut Float, mut list: Vec<Part<'_>>, c: &mut Context) -> Result<Ordering> {
    list.sort_unstable_by_key(|part| std::cmp::Reverse(part.exponent));
    // All that follow a group are below 2^(their exponent + spread), and that has to be below half of the
    // last bit of any result that is not zero, and below the last bit of the group.
    let spread = i64::from(usize::BITS - list.len().leading_zeros());
    let margin = spread.saturating_add_unsigned(c.precision).saturating_add(2);
    let mut first: Option<Group> = None;
    let mut left = &list[..];
    while !left.is_empty() {
        let (group, rest) = left.split_at(group_length(left, margin));
        left = rest;
        c.limits.check()?;
        let group = Group::new(group, spread)?;
        if group.digits.iter().all(|&digit| digit == 0) {
            continue;
        }
        let Some(first) = &first else {
            first = Some(group);
            continue;
        };
        return c.round_beside(out, first.part(), first.is_negative == group.is_negative);
    }
    match first {
        Some(first) => c.round_part(out, first.part()),
        None => Ok(c.zero(out, c.sign_of_zero(), Equal)),
    }
}

/// How many numbers have to be added before all others are tiny.
fn group_length(list: &[Part<'_>], margin: i64) -> usize {
    let mut lowest = i64::MAX;
    for (i, part) in list.iter().enumerate() {
        if i > 0 && part.exponent.saturating_add(margin) <= lowest {
            return i;
        }
        lowest = lowest.min(part.exponent - 64 * part.digits.len() as i64);
    }
    list.len()
}

/// An exact sum: ±0.digits * 2^exponent.
struct Group {
    is_negative: bool,
    exponent: i64,
    digits: Vec<u64>,
}

impl Group {
    /// Adds numbers of which the first has the largest exponent. `spread` is how many bits their number
    /// has.
    fn new(list: &[Part<'_>], spread: i64) -> Result<Group> {
        let highest = list.first().map_or(0, |part| part.exponent) + spread + 1;
        let bottom = |part: &Part<'_>| part.exponent - 64 * part.digits.len() as i64;
        let lowest = list.iter().map(bottom).min().unwrap_or(0);
        let count = usize::try_from((highest.abs_diff(lowest)).div_ceil(64)).unwrap_or(usize::MAX);
        let mut digits = Vec::new();
        reserve(&mut digits, count)?;
        // The sum is kept modulo 2^64n, where a negative number has its highest bit set.
        digits.resize(count, 0);
        let mut moved = Vec::new();
        for part in list {
            let place = bottom(part).abs_diff(lowest);
            let (skip, shift) = ((place / 64) as usize, (place % 64) as u32);
            moved.resize(part.digits.len() + 1, 0);
            moved[part.digits.len()] = plimsoll_digits::shift_left(&mut moved, part.digits, shift);
            let used = moved.len().min(count - skip);
            if part.is_negative {
                plimsoll_digits::subtract_from(&mut digits[skip..], &moved[..used]);
            } else {
                plimsoll_digits::add_to(&mut digits[skip..], &moved[..used]);
            }
        }
        let is_negative = digits.last().is_some_and(|top| top >> 63 == 1);
        if is_negative {
            digits.iter_mut().for_each(|digit| *digit = !*digit);
            plimsoll_digits::add_one(&mut digits);
        }
        Ok(Group { is_negative, exponent: lowest + 64 * count as i64, digits })
    }

    fn part(&self) -> Part<'_> {
        Part { is_negative: self.is_negative, exponent: self.exponent, digits: &self.digits }
    }
}
