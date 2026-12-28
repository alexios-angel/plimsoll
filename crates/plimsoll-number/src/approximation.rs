//! Numbers that know how wrong they may be, and the loop that rounds with them.
//!
//! The loop is Ziv, "Fast evaluation of elementary mathematical functions with correctly rounded last
//! bit", ACM Transactions on Mathematical Software 17 (1991).

use crate::context::{Context, Round};
use crate::float::{Digits, Float, INLINE, Part};
use crate::round::Raw;
use plimsoll_base::{Limits, Result, Room};
use std::cmp::Ordering;

/// A number close to one that isn't known exactly.
///
/// Its digits are a fraction v from 1/2 to 1. The true value lies between v * (1 - e) and v * (1 + e) for
/// e = `error` * 2^-64n, where n is the number of digits. An error of 0 means that v is exact.
///
/// **The rules for errors.** Let a and b have the relative errors x and y, both at most 2^-2. Then the
/// product a * b has at most x + y + x * y. Cutting it off after n digits loses less than one unit of the
/// last digit, which is at most 2 * 2^-64n of the result, because the result is at least 1/2. In units
/// of 2^-64n that is x + y + 2, and the term x * y is below 1 as long as both errors are below 2^(32n - 1). For
/// a / b the same holds with (1 + x) / (1 - y) - 1, which is at most x + y + 2 * (x + y) * y. Errors that are too large
/// for this, or for a word, become `UNKNOWN`. Nothing can be concluded from such a number.
#[derive(Debug)]
pub(crate) struct Approximation {
    is_negative: bool,
    exponent: i64,
    digits: Digits,
    error: u64,
    /// The memory of the digits.
    _room: Room,
}

/// The error of a number that may be anything.
const UNKNOWN: u64 = u64::MAX;

/// Room for so many digits that are only needed for a moment. A few don't need an allocation.
macro_rules! room {
    ($name:ident, $count:expr, $c:expr) => {
        let count = $count;
        let (mut short, mut long) = ([0; 2 * INLINE], None);
        let $name = match short.get_mut(..count) {
            Some(short) => short,
            None => &mut long.insert($c.limits.zeros(count)?)[..],
        };
    };
}

impl Approximation {
    /// The first `count` digits of a list that starts with any number of zeros. If digits are cut off, the
    /// error grows by the 2 units that the rule above says.
    fn cut(
        is_negative: bool,
        exponent: i64,
        digits: &[u64],
        is_more: bool,
        error: u64,
        count: usize,
        limits: &Limits,
    ) -> Result<Approximation> {
        let room = limits.room(count.saturating_mul(8))?;
        let empty = digits.len();
        let digits = plimsoll_digits::trim(digits);
        let empty = empty - digits.len();
        let zeros = digits.last().map_or(0, |top| top.leading_zeros());
        let mut all = Digits::default();
        all.prepare(count.max(1), limits)?;
        let kept = all.get_mut();
        let (cut, used) = digits.split_at(digits.len().saturating_sub(count));
        let place = kept.len() - used.len();
        plimsoll_digits::shift_left(&mut kept[place..], used, zeros);
        let mut is_more = is_more;
        if let Some((&next, rest)) = cut.split_last() {
            if zeros > 0 {
                kept[0] |= next >> (64 - zeros);
            }
            is_more |= next << zeros != 0 || rest.iter().any(|&digit| digit != 0);
        }
        let error = error.saturating_add(2 * u64::from(is_more));
        let exponent = exponent - 64 * empty as i64 - i64::from(zeros);
        Ok(Approximation { is_negative, exponent, digits: all, error, _room: room })
    }

    /// A number that is known exactly, with at most `count` digits of it.
    pub(crate) fn from_part(part: Part<'_>, count: usize, c: &Context) -> Result<Approximation> {
        let Part { is_negative, exponent, digits } = part;
        Approximation::cut(is_negative, exponent, digits, false, 0, count, &c.limits)
    }

    /// Whether it is exact.
    pub(crate) fn is_exact(&self) -> bool {
        self.error == 0
    }

    pub(crate) fn part(&self) -> Part<'_> {
        let digits = self.digits.get();
        Part { is_negative: self.is_negative, exponent: self.exponent, digits }
    }

    /// The digits after the point of a number below 1, too small by less than so many units of the last one. There are
    /// none if the number is less than 2^-64, or not below 1.
    pub(crate) fn as_fraction(&mut self) -> Option<(&mut [u64], u64)> {
        let shift = u32::try_from(self.exponent.checked_neg()?).ok().filter(|&shift| shift < 64)?;
        let digits = self.digits.get_mut();
        plimsoll_digits::shift_right(digits, shift);
        // The number may have been too large or too small by `error`, and moving it cut off less than one unit.
        let is_below_zero = plimsoll_digits::subtract_from(digits, &[self.error]);
        let error = self.error.checked_mul(2)?.checked_add(1)?;
        (!is_below_zero).then_some((digits, error))
    }

    /// The product, with `count` digits. Both factors have to have at least as many, or be exact.
    pub(crate) fn times(
        &self,
        other: &Approximation,
        count: usize,
        c: &Context,
    ) -> Result<Approximation> {
        let (a, b) = (self.digits.get(), other.digits.get());
        room!(product, a.len() + b.len(), c);
        let (a, b) = (without_low_zeros(a), without_low_zeros(b));
        let place = product.len() - a.len() - b.len();
        if std::ptr::eq(self, other) {
            plimsoll_digits::square(&mut product[place..], a, &c.limits)?;
        } else {
            plimsoll_digits::multiply(&mut product[place..], a, b, &c.limits)?;
        }
        Approximation::cut(
            self.is_negative != other.is_negative,
            self.exponent + other.exponent,
            product,
            false,
            joint_error(self.error, other.error, count),
            count,
            &c.limits,
        )
    }

    /// The quotient, with `count` digits. Both have to have at least as many, or be exact.
    pub(crate) fn divided_by(
        &self,
        other: &Approximation,
        count: usize,
        c: &Context,
    ) -> Result<Approximation> {
        let (above, below) = (self.digits.get(), without_low_zeros(other.digits.get()));
        let length = below.len() + count + 1;
        let above = &above[above.len().saturating_sub(length)..];
        room!(padded, length, c);
        padded[length - above.len()..].copy_from_slice(above);
        room!(quotient, count + 2, c);
        if let &[digit] = below {
            plimsoll_digits::divide_digit(quotient, padded, digit);
        } else {
            room!(rest, length + 1, c);
            plimsoll_digits::divide(quotient, rest, padded, below, &c.limits)?;
        }
        Approximation::cut(
            self.is_negative != other.is_negative,
            self.exponent - other.exponent + 64,
            quotient,
            true,
            // Digits of the upper number that were not used cost far less than one unit.
            joint_error(self.error, other.error, count).saturating_add(1),
            count,
            &c.limits,
        )
    }

    /// A small odd number to a power.
    pub(crate) fn power(
        base: u64,
        exponent: u64,
        count: usize,
        c: &Context,
    ) -> Result<Approximation> {
        // The highest bits of the exponent, as long as the power fits into one digit.
        let (mut start, mut left) = (1u64, u64::BITS - exponent.leading_zeros());
        while let Some(place) = left.checked_sub(1) {
            let factor = if exponent >> place & 1 == 1 { base } else { 1 };
            let next = start.checked_mul(start).and_then(|square| square.checked_mul(factor));
            let Some(next) = next else { break };
            (start, left) = (next, place);
        }
        let exact = |x: u64| {
            let Float { exponent, digits, .. } = Float::from(x);
            let _room = Room::default();
            Approximation { is_negative: false, exponent, digits, error: 0, _room }
        };
        let mut power = exact(start);
        if left == 0 {
            return Ok(power);
        }
        let base = exact(base);
        for place in (0..left).rev() {
            c.limits.check()?;
            // An exact power is kept short, so that its products stay exact as long as they can.
            power = power.times(&power, count.min(2 * power.digits.get().len()), c)?;
            if exponent >> place & 1 == 1 {
                power = power.times(&base, count.min(power.digits.get().len() + 1), c)?;
            }
        }
        Ok(power)
    }

    /// Whether all numbers that this one may stand for are rounded to the same number in the same
    /// direction, to so many bits.
    pub(crate) fn is_certain(&self, bits: u64, rounding: Round) -> bool {
        if self.error == 0 || self.error == UNKNOWN {
            return self.error == 0;
        }
        // Rounding changes at the numbers with so many bits, and to the nearest also in the middle between
        // two. Those are the multiples of one bit. The true value is less than `error` units away, so there
        // has to be more than that between v and the nearest such multiple on both sides.
        let digits = self.digits.get();
        let all = 64 * digits.len() as u64;
        let bits = bits + u64::from(rounding == Round::Nearest);
        let Some(below) = all.checked_sub(bits).filter(|&below| below > 0) else { return false };
        let (count, top) = ((below / 64) as usize, (below % 64) as u32);
        // What is below the multiple is `low`, and `high` is how much is missing to the next one.
        let mut low = digits[..count].to_vec();
        if top > 0 {
            low.push(digits[count] & (u64::MAX >> (64 - top)));
        }
        let is_far = |x: &[u64]| x[0] > self.error || x[1..].iter().any(|&digit| digit != 0);
        if !is_far(&low) {
            return false;
        }
        low.iter_mut().for_each(|digit| *digit = !*digit);
        if top > 0 {
            low[count] &= u64::MAX >> (64 - top);
        }
        is_far(&low)
    }
}

/// The digits without the zeros at the bottom, except for one digit.
fn without_low_zeros(digits: &[u64]) -> &[u64] {
    let zeros = digits.iter().position(|&digit| digit != 0).unwrap_or(0);
    &digits[zeros..]
}

/// The error of a product or a quotient with `count` digits, before it is cut off.
fn joint_error(x: u64, y: u64, count: usize) -> u64 {
    // With three digits, every word is small enough.
    let is_small = |error: u64| count > 2 || error >> (32 * count - 1) == 0;
    match x.saturating_add(y) {
        0 => 0,
        sum if is_small(x) && is_small(y) => sum.saturating_add(1),
        _ => UNKNOWN,
    }
}

impl Context {
    /// Rounds an approximation, if all numbers that it may stand for give the same result.
    pub(crate) fn round_if_certain(
        &mut self,
        out: &mut Float,
        x: &Approximation,
    ) -> Result<Option<Ordering>> {
        if !x.is_certain(self.precision, self.rounding) {
            return Ok(None);
        }
        let Part { is_negative, exponent, digits } = x.part();
        // No multiple lies between v and the true value, so rounding v and a little more gives the same.
        self.finish(out, Raw { is_negative, exponent, digits, is_more: !x.is_exact() }).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::multiply::tests::number;
    use crate::{mul, sub};
    use plimsoll_base::Random;

    /// The product of both errors is only below one unit if each is below half of the digits.
    #[test]
    fn nothing_is_known_about_a_product_of_large_errors() {
        assert_eq!(joint_error(0, 0, 1), 0);
        for (count, limit) in [(1, 1 << 31), (2, 1 << 63)] {
            assert_eq!(joint_error(limit - 1, 1, count), limit + 1);
            assert_eq!(joint_error(limit, 0, count), UNKNOWN);
            assert_eq!(joint_error(0, limit, count), UNKNOWN);
        }
        assert_eq!(joint_error(1 << 63, 1, 3), (1 << 63) + 2);
        assert_eq!(joint_error(UNKNOWN, 0, 3), UNKNOWN);
    }

    /// The size of an approximation as a number, and of one unit of its last digit.
    fn size_and_unit(x: &Approximation) -> (Float, Float) {
        let Part { exponent, digits, .. } = x.part();
        let below = exponent - 64 * digits.len() as i64;
        let number = |digits: &[u64]| Float::from_digits(false, digits, below).unwrap();
        (number(digits), number(&[1]))
    }

    /// Does some operations with n digits, and the same ones with many more. The two may not differ by more than the
    /// first one's bound. Gives the largest part of a bound that was used.
    fn largest_error(random: &mut Random, rounds: usize) -> f64 {
        let mut c = Context::new(4096).unwrap();
        let mut largest = 0f64;
        for i in 0..rounds {
            let count = 1 + i % 9;
            let more = count + 8;
            let parts = [1 + i % 5, count, more].map(|length| number(random, length));
            let of = |x: &Float, count| Approximation::from_part(x.part(), count, &c).unwrap();
            let mut pair = [of(&parts[0], count), of(&parts[0], more)];
            for _ in 0..1 + random.below(6) {
                let next = &parts[random.below(3)];
                let (is_product, is_power) = (random.below(2) == 0, random.below(3) == 0);
                let (base, exponent) = (3 + random.below(60) as u64, random.below(3000) as u64);
                pair = [(count, &pair[0]), (more, &pair[1])].map(|(count, x)| {
                    let other = if is_power {
                        Approximation::power(base, exponent, count, &c).unwrap()
                    } else {
                        of(next, count)
                    };
                    let work =
                        if is_product { Approximation::times } else { Approximation::divided_by };
                    work(x, &other, count, &c).unwrap()
                });
            }
            let ((x, unit), (true_x, true_unit)) =
                (size_and_unit(&pair[0]), size_and_unit(&pair[1]));
            let error = sub(&x, &true_x, &mut c).unwrap().0;
            let error = if error.is_negative() { error.negated() } else { error };
            // The bound is relative to a number below one, so in units it is at most as many.
            let bound = mul(&unit, &Float::from(pair[0].error), &mut c).unwrap().0;
            let better = mul(&true_unit, &Float::from(pair[1].error), &mut c).unwrap().0;
            assert!(sub(&error, &better, &mut c).unwrap().0 <= bound, "{count} digits: {pair:?}");
            if pair[0].error > 0 {
                largest =
                    largest.max(crate::div(&error, &bound, &mut c).unwrap().0.to_f64(Round::Up));
            }
            let [x, _] = pair;
            check_fraction(x, &true_x, &better, &mut c);
        }
        largest
    }

    /// The digits after the point are at most the true ones, and lack less than they say.
    fn check_fraction(mut x: Approximation, true_x: &Float, better: &Float, c: &mut Context) {
        // Any exponent will do, as long as the number is below one.
        let moved = -(x.exponent.rem_euclid(64)) - x.exponent;
        x.exponent += moved;
        let count = x.digits.get().len() as i64;
        let Some((digits, error)) = x.as_fraction() else { return };
        let low = Float::from_digits(false, digits, -64 * count - moved).unwrap();
        let room = Float::from_digits(false, &[error], -64 * count - moved).unwrap();
        let above = sub(true_x, &low, c).unwrap().0;
        assert!(crate::add(&above, better, c).unwrap().0 >= Float::zero(false));
        assert!(sub(&above, better, c).unwrap().0 < room);
    }

    #[test]
    fn real_errors_stay_below_their_bounds() {
        let rounds = 30_000;
        let largest = largest_error(&mut Random::new(9), rounds);
        println!("{rounds} approximations: the largest error is {largest:.3} of its bound");
        assert!((0.3..=1.0).contains(&largest), "{largest}");
    }

    /// All fractions of six bits are followed by zeros up to 64 bits, plus a small part.
    #[test]
    fn certain_means_that_both_ends_are_rounded_alike() {
        let c = Context::new(53).unwrap();
        for (top, small) in (32..64u64).flat_map(|t| (0..128u64).map(move |s| (t, s))) {
            for (error, rounding) in [(1, Round::Nearest), (3, Round::Down), (40, Round::Nearest)] {
                // The small part has 7 bits, so 13 bits are used, and those below are empty.
                let digit = (top << 58).wrapping_add(small).wrapping_sub(64);
                if digit >> 63 == 0 {
                    continue;
                }
                let part = Part { is_negative: false, exponent: 0, digits: &[digit] };
                let x = Approximation { error, ..Approximation::from_part(part, 1, &c).unwrap() };
                let distance = small.abs_diff(64);
                let bits = if rounding == Round::Nearest { 5 } else { 6 };
                assert_eq!(x.is_certain(bits, rounding), distance > error + u64::from(small < 64));
            }
        }
    }
}
