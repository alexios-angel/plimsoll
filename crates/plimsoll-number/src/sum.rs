//! Sums and dot products of long lists, rounded only once.
//!
//! When the sizes of the numbers don't differ too much, all of them are added exactly, in any order, into lanes
//! that need no carries. That covers every list of doubles, and every list of their products. Otherwise the
//! numbers are sorted, and only as many of them are added as matter.

use crate::context::Context;
use crate::float::{Float, INLINE, Kind, Part, digits_for};
use crate::multiply::exact_product;
use crate::short::{digits_of, move_up, product, shift_up, with_count};
use plimsoll_base::{Error, Limits, Memory, Result};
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
    let mut seen = Seen::default();
    for x in list {
        seen.see(x.kind, x.is_negative, x.exponent, digits_for(x.precision));
    }
    if let Some(direction) = seen.special(&mut out, c) {
        return Ok((out, direction));
    }
    if let Some(mut lanes) = seen.lanes(list.len()) {
        for list in list.chunks(CHUNK) {
            c.limits.check()?;
            with_count!(longer list[0], sum::collect(&mut lanes, list), collect::<1>(&mut lanes, list));
        }
        let direction = lanes.round(&mut out, c)?;
        return Ok((out, direction));
    }
    let direction = sorted_sum(&mut out, list, c)?;
    Ok((out, direction))
}

/// The sum of a list whose regular numbers may differ in size as much as they like.
fn sorted_sum(out: &mut Float, list: &[Float], c: &mut Context) -> Result<Ordering> {
    let (mut terms, _room) = c.limits.plain_list(list.len())?;
    terms.extend(list.iter().filter(|x| x.is_regular()).map(|x| Term::from(x.part())));
    sum_terms(out, terms, c)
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
        return Err(Error::invalid("the two lists have different lengths"));
    }
    let mut out = Float::default();
    let mut seen = Seen::default();
    for (a, b) in a.iter().zip(b) {
        // Neither the precisions nor the exponents of numbers that aren't regular count, so they may be anything.
        let digits = digits_for(a.precision).wrapping_add(digits_for(b.precision));
        let exponent = a.exponent.wrapping_add(b.exponent);
        seen.see(product_kind(a, b), a.is_negative != b.is_negative, exponent, digits);
    }
    if let Some(direction) = seen.special(&mut out, c) {
        return Ok((out, direction));
    }
    if let Some(mut lanes) = seen.lanes(a.len()) {
        for (a, b) in a.chunks(CHUNK).zip(b.chunks(CHUNK)) {
            c.limits.check()?;
            with_count!(
                longer a[0],
                sum::collect_products(&mut lanes, a, b, c),
                collect_products::<1>(&mut lanes, a, b, c)
            )?;
        }
        let direction = lanes.round(&mut out, c)?;
        return Ok((out, direction));
    }
    let direction = sorted_dot(&mut out, a, b, c)?;
    Ok((out, direction))
}

/// The same for the sum of the products.
fn sorted_dot(out: &mut Float, a: &[Float], b: &[Float], c: &mut Context) -> Result<Ordering> {
    // The digits of all products are in one list.
    let length = |(a, b): (&Float, &Float)| a.digits().len() + b.digits().len();
    let pairs = || a.iter().zip(b).filter(|(a, b)| a.is_regular() && b.is_regular());
    let mut digits = c.limits.zeros(pairs().map(length).sum())?;
    let mut left = &mut digits[..];
    let (mut terms, _room) = c.limits.plain_list(a.len())?;
    for (a, b) in pairs() {
        c.limits.check()?;
        let (digits, others) = std::mem::take(&mut left).split_at_mut(length((a, b)));
        left = others;
        terms.push(Term::from(exact_product(digits, a.part(), b.part(), c)?));
    }
    sum_terms(out, terms, c)
}

/// What kind of number a product is.
#[inline(always)]
fn product_kind(a: &Float, b: &Float) -> Kind {
    match (a.kind, b.kind) {
        (Kind::Regular, Kind::Regular) => Kind::Regular,
        (Kind::Nan, _) | (_, Kind::Nan) => Kind::Nan,
        (Kind::Infinite, Kind::Zero) | (Kind::Zero, Kind::Infinite) => Kind::Nan,
        (Kind::Infinite, _) | (_, Kind::Infinite) => Kind::Infinite,
        _ => Kind::Zero,
    }
}

/// So many numbers are added before the limits are looked at again.
const CHUNK: usize = 1024;

/// Which kinds of numbers a list has, with their signs: `[positive, negative]`, and how large the regular ones are.
struct Seen {
    has_nan: bool,
    infinite: [bool; 2],
    zero: [bool; 2],
    /// The largest exponent of a regular number.
    highest: i64,
    /// The smallest exponent of a lowest digit. The smallest of all words says that it may be even smaller.
    lowest: i64,
}

impl Default for Seen {
    fn default() -> Seen {
        let (highest, lowest) = (i64::MIN, i64::MAX);
        Seen { has_nan: false, infinite: [false; 2], zero: [false; 2], highest, lowest }
    }
}

impl Seen {
    #[inline(always)]
    fn see(&mut self, kind: Kind, is_negative: bool, exponent: i64, digits: usize) {
        match kind {
            Kind::Regular => {
                self.highest = self.highest.max(exponent);
                let bits = (digits as i64).saturating_mul(64);
                self.lowest = self.lowest.min(exponent.saturating_sub(bits));
            }
            Kind::Nan => self.has_nan = true,
            Kind::Infinite => self.infinite[usize::from(is_negative)] = true,
            Kind::Zero => self.zero[usize::from(is_negative)] = true,
        }
    }

    /// The result, unless regular numbers decide it.
    fn special(&self, out: &mut Float, c: &mut Context) -> Option<Ordering> {
        match (self.infinite, self.zero) {
            _ if self.has_nan => Some(c.not_a_number(out)),
            ([true, true], _) => Some(c.not_a_number(out)),
            ([true, false], _) => Some(c.infinite(out, false)),
            ([false, true], _) => Some(c.infinite(out, true)),
            _ if self.lowest != i64::MAX => None,
            // Without any number at all the sum is +0.
            (_, [_, false]) => Some(c.zero(out, false, Equal)),
            (_, [false, true]) => Some(c.zero(out, true, Equal)),
            _ => Some(c.zero(out, c.sign_of_zero(), Equal)),
        }
    }

    /// Empty lanes that have room for the sum of so many numbers, if there are enough of them.
    fn lanes(&self, length: usize) -> Option<Lanes> {
        // The sum is below 2^(highest + the bits of the length), and one more bit is for its sign.
        let bits = self.highest.abs_diff(self.lowest);
        let count = bits.saturating_add(u64::from(bits_of(length)) + 1).div_ceil(64);
        if self.lowest == i64::MIN || count > LANES as u64 || bits_of(length) > 32 {
            return None;
        }
        Some(Lanes { lowest: self.lowest, count: count as usize, lanes: [[[0; LANES]; 2]; 2] })
    }
}

fn bits_of(length: usize) -> u32 {
    usize::BITS - length.leading_zeros()
}

/// The sum of regular numbers may have so many digits.
const LANES: usize = 80;

/// The lower half of a digit.
const LOWER: u64 = 0xffff_ffff;

/// An exact sum of numbers in any order.
///
/// Lane i collects digits that count 2^(lowest + 64 * i), and the upper and the lower halves of their bits apart. That
/// leaves room for 2^32 of them, so nothing has to be carried before the end, and the compiler can use vectors.
/// Positive and negative numbers have lanes of their own, so that no branch depends on the sign.
pub(crate) struct Lanes {
    lowest: i64,
    count: usize,
    /// `[positive, negative]`, and of each `[lower, upper]`.
    lanes: [[[u64; LANES]; 2]; 2],
}

impl Lanes {
    /// The lanes for ±0.digits * 2^exponent, one more than there are digits, and how far the digits move up.
    #[inline(always)]
    fn at(&mut self, is_negative: bool, exponent: i64, count: usize) -> ([&mut [u64]; 2], u32) {
        // This is not below zero, and the last lane that is used is at most (exponent - lowest) / 64, which is
        // below the count.
        let place = exponent - 64 * count as i64 - self.lowest;
        let skip = (place / 64) as usize;
        let lanes = self.lanes[usize::from(is_negative)].each_mut();
        (lanes.map(|half| &mut half[skip..=skip + count]), (place % 64) as u32)
    }

    /// Adds ±0.digits * 2^exponent.
    #[inline(always)]
    fn add(&mut self, is_negative: bool, exponent: i64, digits: &[u64]) {
        let ([lower, upper], shift) = self.at(is_negative, exponent, digits.len());
        let mut below = 0;
        for ((lower, upper), &digit) in lower.iter_mut().zip(upper.iter_mut()).zip(digits) {
            let moved = shift_up(digit, below, shift);
            *lower += moved & LOWER;
            *upper += moved >> 32;
            below = digit;
        }
        let top = shift_up(0, below, shift);
        lower[digits.len()] += top & LOWER;
        upper[digits.len()] += top >> 32;
    }

    /// The same for more digits. It does one step after the other for all of them, so that the compiler can use
    /// vectors.
    #[inline(always)]
    fn add_long<const N: usize>(&mut self, is_negative: bool, exponent: i64, digits: &[u64; N]) {
        let ([lower, upper], shift) = self.at(is_negative, exponent, N);
        let mut moved = [0; N];
        move_up(&mut moved, digits, 0, shift);
        for (lower, moved) in lower[..N].iter_mut().zip(&moved) {
            *lower += moved & LOWER;
        }
        for (upper, moved) in upper[..N].iter_mut().zip(&moved) {
            *upper += moved >> 32;
        }
        let top = shift_up(0, digits[N - 1], shift);
        lower[N] += top & LOWER;
        upper[N] += top >> 32;
    }

    fn round(&self, out: &mut Float, c: &mut Context) -> Result<Ordering> {
        // The sum modulo 2^(64 * count), where a negative number has its highest bit set.
        let mut digits = [0; LANES];
        let digits = &mut digits[..self.count];
        let mut carry = 0;
        for (i, digit) in digits.iter_mut().enumerate() {
            let [plus, minus] = self
                .lanes
                .map(|[lower, upper]| i128::from(lower[i]) + (i128::from(upper[i]) << 32));
            let total = plus - minus + carry;
            *digit = total as u64;
            carry = total >> 64;
        }
        let is_negative = make_positive(digits);
        let digits = plimsoll_digits::trim(digits);
        if digits.is_empty() {
            return Ok(c.zero(out, c.sign_of_zero(), Equal));
        }
        // What is too large for a word is too large for every exponent range.
        let exponent = self.lowest.saturating_add(64 * digits.len() as i64);
        c.round_part(out, Part { is_negative, exponent, digits })
    }
}

/// Turns a number whose highest bit stands for a minus into its size, and says whether it was negative.
fn make_positive(digits: &mut [u64]) -> bool {
    let is_negative = digits.last().is_some_and(|top| top >> 63 == 1);
    if is_negative {
        digits.iter_mut().for_each(|digit| *digit = !*digit);
        plimsoll_digits::add_one(digits);
    }
    is_negative
}

/// Adds a list to the lanes. Numbers of N digits are faster.
#[inline(never)]
pub(crate) fn collect<const N: usize>(lanes: &mut Lanes, list: &[Float]) {
    for x in list {
        match digits_of::<N>(x) {
            Some(digits) if N > INLINE => lanes.add_long(x.is_negative, x.exponent, digits),
            Some(digits) => lanes.add(x.is_negative, x.exponent, digits),
            None if x.is_regular() => lanes.add(x.is_negative, x.exponent, x.digits.get()),
            None => {}
        }
    }
}

/// Adds the products of two lists to the lanes. Numbers of N digits are faster.
#[inline(never)]
pub(crate) fn collect_products<const N: usize>(
    lanes: &mut Lanes,
    a: &[Float],
    b: &[Float],
    c: &Context,
) -> Result<()> {
    for (a, b) in a.iter().zip(b).filter(|(a, b)| a.is_regular() && b.is_regular()) {
        let is_negative = a.is_negative != b.is_negative;
        let exponent = a.exponent + b.exponent;
        if let (Some(x), Some(y)) = (digits_of::<N>(a), digits_of::<N>(b)) {
            if N <= INLINE {
                lanes.add(is_negative, exponent, product(x, y).as_flattened());
                continue;
            }
            let mut product = [[0; N]; 2];
            plimsoll_digits::multiply(product.as_flattened_mut(), x, y, &c.limits)?;
            lanes.add_long(is_negative, exponent, &product[1]);
            lanes.add_long(is_negative, exponent - 64 * N as i64, &product[0]);
        } else {
            let (x, y) = (a.digits.get(), b.digits.get());
            let mut product = [0; LANES];
            let product = &mut product[..x.len() + y.len()];
            plimsoll_digits::multiply(product, x, y, &c.limits)?;
            lanes.add(is_negative, exponent, product);
        }
    }
    Ok(())
}

/// One number of a sum: ±0.digits * 2^exponent.
///
/// The exponent of a product can fill a word already, and that of its lowest digit is even smaller.
struct Term<'a> {
    is_negative: bool,
    exponent: i128,
    digits: &'a [u64],
}

impl<'a> From<Part<'a>> for Term<'a> {
    fn from(part: Part<'a>) -> Term<'a> {
        let Part { is_negative, exponent, digits } = part;
        Term { is_negative, exponent: exponent.into(), digits }
    }
}

impl Term<'_> {
    /// The exponent of the lowest digit.
    fn bottom(&self) -> i128 {
        self.exponent - 64 * self.digits.len() as i128
    }
}

/// The sum of regular numbers.
///
/// The numbers are sorted, the largest exponent first, and cut into groups. Within a group they are added
/// exactly. All numbers after a group together are too small to matter for more than the last step of the
/// rounding, so of them only the sign of their sum is needed.
fn sum_terms(out: &mut Float, mut list: Vec<Term<'_>>, c: &mut Context) -> Result<Ordering> {
    list.sort_unstable_by_key(|term| std::cmp::Reverse(term.exponent));
    // All that follow a group are below 2^(their exponent + spread), and that has to be below half of the
    // last bit of any result that is not zero, and below the last bit of the group.
    let spread = i128::from(bits_of(list.len()));
    let margin = spread + i128::from(c.precision) + 2;
    let mut first: Option<Group> = None;
    let mut left = &list[..];
    while !left.is_empty() {
        let (group, rest) = left.split_at(group_length(left, margin));
        left = rest;
        c.limits.check()?;
        let group = Group::new(group, spread, &c.limits)?;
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
fn group_length(list: &[Term<'_>], margin: i128) -> usize {
    let mut lowest = i128::MAX;
    for (i, term) in list.iter().enumerate() {
        if i > 0 && term.exponent + margin <= lowest {
            return i;
        }
        lowest = lowest.min(term.bottom());
    }
    list.len()
}

/// An exact sum: ±0.digits * 2^exponent.
struct Group {
    is_negative: bool,
    exponent: i128,
    digits: Memory<u64>,
}

impl Group {
    /// Adds numbers of which the first has the largest exponent. `spread` is how many bits their number
    /// has.
    fn new(list: &[Term<'_>], spread: i128, limits: &Limits) -> Result<Group> {
        let highest = list.first().map_or(0, |term| term.exponent) + spread + 1;
        let lowest = list.iter().map(Term::bottom).min().unwrap_or(0);
        let count = usize::try_from(highest.abs_diff(lowest).div_ceil(64)).unwrap_or(usize::MAX);
        // The sum is kept modulo 2^64n, where a negative number has its highest bit set.
        let mut digits = limits.zeros(count)?;
        let longest = list.iter().map(|term| term.digits.len()).max().unwrap_or(0);
        let mut moved = limits.list(longest + 1)?;
        for term in list {
            let place = term.bottom().abs_diff(lowest);
            let (skip, shift) = ((place / 64) as usize, (place % 64) as u32);
            moved.resize(term.digits.len() + 1, 0);
            moved[term.digits.len()] = plimsoll_digits::shift_left(&mut moved, term.digits, shift);
            let used = moved.len().min(count - skip);
            if term.is_negative {
                plimsoll_digits::subtract_from(&mut digits[skip..], &moved[..used]);
            } else {
                plimsoll_digits::add_to(&mut digits[skip..], &moved[..used]);
            }
        }
        let is_negative = make_positive(&mut digits);
        Ok(Group { is_negative, exponent: lowest + 64 * count as i128, digits })
    }

    fn part(&self) -> Part<'_> {
        // What doesn't fit into a word is too large or too small for every exponent range.
        let exponent = self.exponent.clamp(i64::MIN.into(), i64::MAX.into()) as i64;
        Part { is_negative: self.is_negative, exponent, digits: &self.digits }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::context::Round;
    use crate::multiply::tests::number;
    use plimsoll_base::Random;

    /// Lanes give the same as sorted groups, for numbers of all lengths that have code of their own.
    #[test]
    fn lanes_agree_with_groups() {
        let mut random = Random::new(11);
        for i in 0..20_000 {
            let digits = 1 + i % 20;
            let count = 1 + random.below(9);
            let span = [3, 200, 3000][random.below(3)];
            let mut list: Vec<Float> = (0..count)
                .map(|_| {
                    let mut x =
                        number(&mut random, if i % 7 == 0 { 1 + digits / 2 } else { digits });
                    x.exponent = random.below(span) as i64;
                    x
                })
                .collect();
            if i % 3 == 0 {
                // Everything cancels, or all but a little.
                let others: Vec<Float> = list.iter().map(|x| x.clone().negated()).collect();
                list.extend(others);
                list.extend((i % 2 == 0).then(|| Float::from(1)));
            }
            let mut c = Context::new(1 + random.below(1100) as u64).unwrap();
            c.rounding = Round::ALL[i % 5];
            let mut general = c.clone();
            let mut slow = Float::default();
            let expected = sorted_sum(&mut slow, &list, &mut general).unwrap();
            let (fast, direction) = sum(&list, &mut c).unwrap();
            assert_eq!((direction, c.flags), (expected, general.flags), "{list:?}");
            assert_eq!((&fast, fast.is_negative), (&slow, slow.is_negative), "{list:?}");

            let factors: Vec<Float> = list.iter().map(|_| number(&mut random, digits)).collect();
            let expected = sorted_dot(&mut slow, &list, &factors, &mut general).unwrap();
            let (fast, direction) = dot(&list, &factors, &mut c).unwrap();
            assert_eq!((direction, c.flags), (expected, general.flags), "{list:?} {factors:?}");
            assert_eq!((&fast, fast.is_negative), (&slow, slow.is_negative), "{list:?}");
        }
    }
}
