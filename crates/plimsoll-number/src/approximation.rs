//! Numbers that know how wrong they may be, and the loop that rounds with them.
//!
//! The loop is Ziv, "Fast evaluation of elementary mathematical functions with correctly rounded last
//! bit", ACM Transactions on Mathematical Software 17 (1991).

use crate::context::{Context, Round};
use crate::float::{Float, Part};
use crate::round::Raw;
use plimsoll_base::Result;
use std::cmp::Ordering;

/// A number close to one that isn't known exactly.
///
/// Its digits are a fraction v from 1/2 to 1. The true value lies between v * (1 - e) and v * (1 + e) for
/// e = `error` * 2^-64n, where n is the number of digits. An error of 0 means that v is exact.
///
/// **The rules for errors.** Let a and b have the relative errors x and y, both at most 2^-2. Then the
/// product a * b has at most x + y + x * y. Cutting it off after n digits loses less than one unit of the
/// last digit, which is at most 2 * 2^-64n of the result, because the result is at least 1/2. In units
/// of 2^-64n that is x + y + 2, and the term x * y is below 1 as long as both errors are below 2^32n. For
/// a / b the same holds with (1 + x) / (1 - y) - 1, which is at most x + y + 2 * (x + y) * y.
#[derive(Clone, Debug)]
pub struct Approximation {
    is_negative: bool,
    exponent: i64,
    digits: Vec<u64>,
    error: u64,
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
    ) -> Approximation {
        let empty = digits.len();
        let digits = plimsoll_digits::trim(digits);
        let empty = empty - digits.len();
        let zeros = digits.last().map_or(0, |top| top.leading_zeros());
        let mut kept = vec![0; count.max(1)];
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
        Approximation {
            is_negative,
            exponent: exponent - 64 * empty as i64 - i64::from(zeros),
            digits: kept,
            error,
        }
    }

    /// A number that is known exactly, with at most `count` digits of it.
    pub(crate) fn from_part(part: Part<'_>, count: usize) -> Approximation {
        Approximation::cut(part.is_negative, part.exponent, part.digits, false, 0, count)
    }

    /// Whether it is exact.
    pub(crate) fn is_exact(&self) -> bool {
        self.error == 0
    }

    pub(crate) fn part(&self) -> Part<'_> {
        Part { is_negative: self.is_negative, exponent: self.exponent, digits: &self.digits }
    }

    /// The product, with `count` digits. Both factors have to have at least as many, or be exact.
    pub(crate) fn times(
        &self,
        other: &Approximation,
        count: usize,
        c: &Context,
    ) -> Result<Approximation> {
        let mut product = vec![0; self.digits.len() + other.digits.len()];
        let (a, b) = (without_low_zeros(&self.digits), without_low_zeros(&other.digits));
        let place = product.len() - a.len() - b.len();
        if std::ptr::eq(self, other) {
            plimsoll_digits::square(&mut product[place..], a, &c.limits)?;
        } else {
            plimsoll_digits::multiply(&mut product[place..], a, b, &c.limits)?;
        }
        Ok(Approximation::cut(
            self.is_negative != other.is_negative,
            self.exponent + other.exponent,
            &product,
            false,
            joint_error(self.error, other.error),
            count,
        ))
    }

    /// The quotient, with `count` digits. Both have to have at least as many, or be exact.
    pub(crate) fn divided_by(
        &self,
        other: &Approximation,
        count: usize,
        c: &Context,
    ) -> Result<Approximation> {
        let below = without_low_zeros(&other.digits);
        let length = below.len() + count + 1;
        let missing = length.saturating_sub(self.digits.len());
        let mut above = vec![0; missing];
        above.extend_from_slice(&self.digits[self.digits.len().saturating_sub(length)..]);
        let (mut quotient, mut rest) = (vec![0; count + 2], vec![0; length + 1]);
        plimsoll_digits::divide(&mut quotient, &mut rest, &above, below, &c.limits)?;
        Ok(Approximation::cut(
            self.is_negative != other.is_negative,
            self.exponent - other.exponent + 64,
            &quotient,
            true,
            // Digits of the upper number that were not used cost far less than one unit.
            joint_error(self.error, other.error).saturating_add(1),
            count,
        ))
    }

    /// A small odd number to a power.
    pub(crate) fn power(
        base: u64,
        exponent: u64,
        count: usize,
        c: &Context,
    ) -> Result<Approximation> {
        let base = Float::from(base);
        let base = Approximation::from_part(base.part(), 1);
        let one = Float::from(1);
        let mut power = Approximation::from_part(one.part(), 1);
        if base.part().digits == one.part().digits {
            return Ok(power);
        }
        for place in (0..u64::BITS - exponent.leading_zeros()).rev() {
            c.limits.check()?;
            // An exact power is kept short, so that its products stay exact as long as they can.
            power = power.times(&power, count.min(2 * power.digits.len()), c)?;
            if exponent >> place & 1 == 1 {
                power = power.times(&base, count.min(power.digits.len() + 1), c)?;
            }
        }
        Ok(power)
    }

    /// Whether all numbers that this one may stand for are rounded to the same number in the same
    /// direction, to so many bits.
    pub(crate) fn is_certain(&self, bits: u64, rounding: Round) -> bool {
        if self.error == 0 {
            return true;
        }
        // Rounding changes at the numbers with so many bits, and to the nearest also in the middle between
        // two. Those are the multiples of one bit. The true value is less than `error` units away, so there
        // has to be more than that between v and the nearest such multiple on both sides.
        let all = 64 * self.digits.len() as u64;
        let bits = bits + u64::from(rounding == Round::Nearest);
        let Some(below) = all.checked_sub(bits).filter(|&below| below > 0) else { return false };
        let (count, top) = ((below / 64) as usize, (below % 64) as u32);
        // What is below the multiple is `low`, and `high` is how much is missing to the next one.
        let mut low = self.digits[..count].to_vec();
        if top > 0 {
            low.push(self.digits[count] & (u64::MAX >> (64 - top)));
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

fn joint_error(x: u64, y: u64) -> u64 {
    let sum = x.saturating_add(y);
    if sum == 0 { 0 } else { sum.saturating_add(1) }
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

    /// All fractions of six bits are followed by zeros up to 64 bits, plus a small part.
    #[test]
    fn certain_means_that_both_ends_are_rounded_alike() {
        for (top, small) in (32..64u64).flat_map(|t| (0..128u64).map(move |s| (t, s))) {
            for (error, rounding) in [(1, Round::Nearest), (3, Round::Down), (40, Round::Nearest)] {
                // The small part has 7 bits, so 13 bits are used, and those below are empty.
                let digit = (top << 58).wrapping_add(small).wrapping_sub(64);
                if digit >> 63 == 0 {
                    continue;
                }
                let x =
                    Approximation { is_negative: false, exponent: 0, digits: vec![digit], error };
                let distance = small.abs_diff(64);
                let bits = if rounding == Round::Nearest { 5 } else { 6 };
                assert_eq!(x.is_certain(bits, rounding), distance > error + u64::from(small < 64));
            }
        }
    }
}
