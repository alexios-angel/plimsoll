//! Division with remainder: digit by digit for short quotients, and by halves for long ones.
//!
//! The recursion is `RecursiveDivRem` in Brent and Zimmermann, "Modern Computer Arithmetic", 2010. The
//! remainder stays in the place of the dividend all the time, so a guess that is too
//! large shows as a borrow at the top.
//!
//! From Sorrel, crates/sorrel-int/src/digits/divide.rs (Alexios Angel, 2026, LGPL-3.0-or-later).
//! Exact quotients were left out.

use crate::basic::{
    add_one, add_to, compare, compare_same, shift_left, shift_left_in, shift_right, subtract_from,
    subtract_one, trim,
};
use crate::convolution::Factor;
use crate::fixed::divide_pair;
use crate::multiply::multiply;
use crate::switch::{DIVISION, MENDED, NEWTON, SHORT_DIVISION};
use crate::{DigitDivisor, columns, subtract_multiple};
use plimsoll_base::{Limits, Memory, Result};
use std::cmp::Ordering;

/// Divides by one digit, which is not 0. `quotient` is as long as `a`, and the remainder comes back.
///
/// ```
/// let mut quotient = [0; 2];
/// assert_eq!(plimsoll_digits::divide_digit(&mut quotient, &[7, 6], 3), 1);
/// assert_eq!(quotient, [2, 2]);
/// ```
pub fn divide_digit(quotient: &mut [u64], a: &[u64], divisor: u64) -> u64 {
    divide_by_digit(quotient, a, &DigitDivisor::new(divisor))
}

pub(crate) fn divide_by_digit(quotient: &mut [u64], a: &[u64], divisor: &DigitDivisor) -> u64 {
    let mut rest = 0;
    for (quotient, &a) in quotient.iter_mut().zip(a).rev() {
        (*quotient, rest) = divisor.divide(rest, a);
    }
    rest
}

/// The two highest digits of a divisor whose highest bit is set, and floor((B^3 - 1) / them) - B for
/// B = 2^64.
///
/// The method is Möller and Granlund, "Improved division by invariant integers", IEEE Transactions on
/// Computers 60 (2011), algorithms 4 and 6.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TopTwo {
    pub(crate) value: u128,
    reciprocal: u64,
}

impl TopTwo {
    #[inline(always)]
    pub(crate) fn new(high: u64, low: u64) -> TopTwo {
        // floor((B^2 - 1) / high) - B is the quotient of B^2 - 1 - high * B.
        let (mut reciprocal, _) = divide_pair(!high, u64::MAX, high);
        let mut p = high.wrapping_mul(reciprocal).wrapping_add(low);
        if p < low {
            reciprocal = reciprocal.wrapping_sub(1);
            if p >= high {
                reciprocal = reciprocal.wrapping_sub(1);
                p -= high;
            }
            p = p.wrapping_sub(high);
        }
        let value = u128::from(high) << 64 | u128::from(low);
        let product = u128::from(reciprocal) * u128::from(low);
        let (sum, is_over) = p.overflowing_add((product >> 64) as u64);
        if is_over {
            reciprocal = reciprocal.wrapping_sub(1);
            if u128::from(sum) << 64 | u128::from(product as u64) >= value {
                reciprocal = reciprocal.wrapping_sub(1);
            }
        }
        TopTwo { value, reciprocal }
    }

    /// Divides three digits, of which the higher two are below the divisor.
    #[inline(always)]
    pub(crate) fn divide(&self, high: u128, low: u64) -> (u64, u128) {
        let (d1, d0) = ((self.value >> 64) as u64, self.value as u64);
        let guess = u128::from(self.reciprocal) * (high >> 64) + high;
        let (mut quotient, below) = ((guess >> 64) as u64, guess as u64);
        let top = (high as u64).wrapping_sub(quotient.wrapping_mul(d1));
        let mut rest = (u128::from(top) << 64 | u128::from(low))
            .wrapping_sub(self.value)
            .wrapping_sub(u128::from(quotient) * u128::from(d0));
        quotient = quotient.wrapping_add(1);
        if (rest >> 64) as u64 >= below {
            quotient = quotient.wrapping_sub(1);
            rest = rest.wrapping_add(self.value);
        }
        if rest >= self.value {
            quotient = quotient.wrapping_add(1);
            rest -= self.value;
        }
        (quotient, rest)
    }
}

/// A divisor of two digits or more, moved up until its highest bit is set.
#[derive(Debug)]
pub(crate) struct Divisor {
    digits: Memory<u64>,
    shift: u32,
    top: TopTwo,
}

impl Divisor {
    /// Prepares a divisor without zeros at the top.
    pub(crate) fn new(divisor: &[u64], limits: &Limits) -> Result<Divisor> {
        let shift = divisor[divisor.len() - 1].leading_zeros();
        let mut digits = limits.zeros(divisor.len())?;
        shift_left(&mut digits, divisor, shift);
        let top = TopTwo::new(digits[digits.len() - 1], digits[digits.len() - 2]);
        Ok(Divisor { digits, shift, top })
    }

    /// Divides `a`. `rest` needs one digit more than `a`, and has the remainder in its lowest digits
    /// afterwards. `quotient` has as many digits as `rest` has more than the divisor.
    pub(crate) fn divide(
        &self,
        quotient: &mut [u64],
        rest: &mut [u64],
        a: &[u64],
        limits: &Limits,
    ) -> Result<()> {
        // The new top digit is below the highest digit of the divisor, so the quotient has room.
        let top = shift_left(rest, a, self.shift);
        rest[a.len()] = top;
        self.divide_blocks(quotient, rest, limits)?;
        shift_right(&mut rest[..self.digits.len()], self.shift);
        Ok(())
    }

    /// Cuts a long quotient into pieces as long as the divisor.
    fn divide_blocks(&self, quotient: &mut [u64], rest: &mut [u64], limits: &Limits) -> Result<()> {
        let size = self.digits.len();
        let mut left = quotient.len();
        while left > 0 {
            let next = (left - 1) / size * size;
            let part = &mut rest[next..left + size];
            divide_normal(&mut quotient[next..left], part, &self.digits, self.top, limits)?;
            left = next;
            limits.check()?;
        }
        Ok(())
    }
}

/// Divides `a` by a divisor without zeros at the top.
///
/// `rest` needs one digit more than `a`, and has the remainder in its lowest digits afterwards. `quotient`
/// has as many digits as `rest` has more than the divisor.
///
/// ```
/// // 100 = 14 * 7 + 2
/// let (mut quotient, mut rest) = ([0], [0; 2]);
/// let limits = plimsoll_base::Limits::none();
/// plimsoll_digits::divide(&mut quotient, &mut rest, &[100], &[7], &limits)?;
/// assert_eq!((quotient, rest), ([14], [2, 0]));
/// # plimsoll_base::Result::Ok(())
/// ```
pub fn divide(
    quotient: &mut [u64],
    rest: &mut [u64],
    a: &[u64],
    divisor: &[u64],
    limits: &Limits,
) -> Result<()> {
    if let &[digit] = divisor {
        rest.fill(0);
        rest[0] = divide_by_digit(quotient, a, &DigitDivisor::new(digit));
        return Ok(());
    }
    Divisor::new(divisor, limits)?.divide(quotient, rest, a, limits)
}

/// Divides `rest`, whose highest digits are below the divisor, by a divisor with its highest bit set. The quotient has
/// as many digits as `rest` has more than the divisor, and the remainder takes the place of `rest`.
pub(crate) fn divide_normalized(
    quotient: &mut [u64],
    rest: &mut [u64],
    divisor: &[u64],
    limits: &Limits,
) -> Result<()> {
    let size = divisor.len();
    if let &[divisor] = divisor {
        let mut left = rest[quotient.len()];
        for (quotient, rest) in quotient.iter_mut().zip(&*rest).rev() {
            (*quotient, left) = divide_pair(left, *rest, divisor);
        }
        rest.fill(0);
        rest[0] = left;
        return Ok(());
    }
    let top = TopTwo::new(divisor[size - 1], divisor[size - 2]);
    divide_normal(quotient, rest, divisor, top, limits)
}

/// Divides `rest` by a divisor with its highest bit set. The quotient must fit into `quotient`, whose
/// length and that of the divisor make up the length of `rest`. It isn't longer than the divisor.
fn divide_normal(
    quotient: &mut [u64],
    rest: &mut [u64],
    divisor: &[u64],
    top: TopTwo,
    limits: &Limits,
) -> Result<()> {
    let n = quotient.len();
    let half = n / 2;
    // The highest digits of both numbers give a quotient q that is never too small. For the numbers A and D from those
    // digits, less than the two highest digits of D are left in the columns from n - 1 on. So A < (q + 1) * D, and
    // since these are whole numbers, digits below them can't change that.
    if n >= MENDED && divisor.len() > n {
        let (lower, upper) = divisor.split_at(divisor.len() - n - 1);
        let part = &mut rest[lower.len()..];
        if let Some(left) = columns::quotient_high(quotient, part, upper, top) {
            let is_negative = columns::subtract_low(part, left, quotient, upper);
            return subtract_and_mend(quotient, rest, (lower, divisor), is_negative, limits);
        }
    }
    if n < DIVISION || divisor.len() < half + 2 {
        divide_by_digits(quotient, rest, divisor, top);
        return Ok(());
    }
    if half >= NEWTON && divisor.len() >= half + 3 {
        let mut inverse = Inverse::new(divisor, quotient.len() - half + 1, limits)?;
        let mut factor = Factor::new(divisor, n - half, divisor.len() + 1, limits)?;
        let (low, high) = quotient.split_at_mut(half);
        inverse.divide(high, &mut rest[half..], (divisor, &mut factor))?;
        let rest = &mut rest[..half + divisor.len()];
        return inverse.divide(low, rest, (divisor, &mut factor));
    }
    let (low, high) = quotient.split_at_mut(half);
    divide_half(high, &mut rest[half..], (divisor, half), top, limits)?;
    divide_half(low, &mut rest[..half + divisor.len()], (divisor, half), top, limits)
}

/// Subtracts a guessed quotient times `lower` from the rest, which are the digits of the divisor that the guess didn't
/// look at. If the rest is below zero then, or `is_negative` says that it was before, the guess was too large. It gets
/// smaller until the rest isn't below zero any more.
///
/// A guess must never be too small. Those that come here are too large by two at most, so the loop ends soon.
fn subtract_and_mend(
    quotient: &mut [u64],
    rest: &mut [u64],
    (lower, divisor): (&[u64], &[u64]),
    mut is_negative: bool,
    limits: &Limits,
) -> Result<()> {
    if !lower.is_empty() {
        let mut product = limits.zeros(quotient.len() + lower.len())?;
        multiply(&mut product, quotient, lower, limits)?;
        // A number below zero has ones above it here, so it is too large to go below zero once more.
        is_negative |= subtract_from(rest, &product);
    }
    while is_negative {
        subtract_one(quotient);
        is_negative = !add_to(rest, divisor);
    }
    Ok(())
}

/// What long divisions by the same number multiply with. For a divisor d with the highest bit set, with its point
/// before the first digit, this is 1 / 2d, which is from 1/2 to 1.
///
/// To find it, a half is divided by d, which takes an inverse of half as many digits. This is Newton's method; see
/// section 3.4 of Brent and Zimmermann, "Modern Computer Arithmetic", 2010.
struct Inverse<'a> {
    /// k digits, too small by less than 3 units, and never too large.
    digits: Memory<u64>,
    factor: Factor<'a>,
    limits: &'a Limits,
}

impl<'a> Inverse<'a> {
    /// `count` digits, for a divisor that has at least one digit more.
    fn new(divisor: &[u64], count: usize, limits: &'a Limits) -> Result<Inverse<'a>> {
        let mut half = limits.zeros(2 * count + 1)?;
        half[2 * count] = 1 << 63;
        let mut digits = limits.zeros(count)?;
        // Cutting off the lower digits of the divisor makes the quotient too large by at most 2 / B units. If the
        // divisor is a half, the quotient is 1, and `quotient_high` gives the largest number below.
        let divisor = &divisor[divisor.len() - count - 1..];
        quotient_high(&mut digits, &mut half, divisor, limits)?;
        // The digits are too large by at most 2 * k / B units for what `quotient_high` leaves out and 2 / B for the cut,
        // or too small by less than 2. So with one unit less, they are never too large, and too small by less than 3.
        subtract_from(&mut digits, &[1]);
        let factor = Factor::new(&digits, count, 2 * count, limits)?;
        Ok(Inverse { digits, factor, limits })
    }

    /// The upper digits of the quotient of `rest`, whose upper digits are below the divisor. There must be fewer
    /// than k.
    ///
    /// Let r be `rest` with its point before the first digit. The quotient r / d is 2 * r * (1 / 2d). Using k digits
    /// of r makes it smaller by less than 2 / B^k, and the inverse by less than 2 * 3 / B^k. The result has at least
    /// one digit less, so **it is at most the true quotient, and lacks less than 1 + 8 / B units.**
    fn guess(&mut self, quotient: &mut [u64], rest: &[u64]) -> Result<()> {
        let count = self.digits.len();
        if is_half(rest) {
            // The quotient of a half is the inverse itself.
            quotient.copy_from_slice(&self.digits[count - quotient.len()..]);
            return Ok(());
        }
        let mut product = self.limits.zeros(2 * count)?;
        self.factor.multiply(&mut product, &rest[rest.len() - count..])?;
        shift_left_in(&mut product, 0, 1);
        quotient.copy_from_slice(&product[2 * count - quotient.len()..]);
        Ok(())
    }

    /// The same, but exactly, with the remainder in the place of `rest`. The factor is for results with one digit
    /// more than the divisor.
    fn divide(
        &mut self,
        quotient: &mut [u64],
        rest: &mut [u64],
        (divisor, factor): (&[u64], &mut Factor),
    ) -> Result<()> {
        self.guess(quotient, rest)?;
        // The guess was too small by at most one, so less than two divisors are left.
        factor.subtract_product(rest, quotient)?;
        let (left, top) = rest.split_at(divisor.len());
        if !trim(top).is_empty() || compare_same(left, divisor).is_ge() {
            subtract_from(rest, divisor);
            add_one(quotient);
        }
        Ok(())
    }
}

fn is_half(x: &[u64]) -> bool {
    x.split_last().is_some_and(|(&top, rest)| top == 1 << 63 && trim(rest).is_empty())
}

/// Finds one half of the quotient with the higher digits of the divisor alone, and then mends it with
/// those below `split`.
fn divide_half(
    quotient: &mut [u64],
    rest: &mut [u64],
    (divisor, split): (&[u64], usize),
    top: TopTwo,
    limits: &Limits,
) -> Result<()> {
    let (low, high) = divisor.split_at(split);
    let upper = &mut rest[split..];
    if compare(&upper[quotient.len()..], high) == Ordering::Less {
        divide_normal(quotient, upper, high, top, limits)?;
    } else {
        // The guess has one digit too many. The largest one that fits is B^k - 1.
        quotient.fill(u64::MAX);
        subtract_from(&mut upper[quotient.len()..], high);
        add_to(upper, high);
    }
    subtract_and_mend(quotient, rest, (low, divisor), false, limits)
}

/// Finds one digit of the quotient after the other, as on paper (Knuth, "The Art of Computer
/// Programming", volume 2, "The classical algorithms").
fn divide_by_digits(quotient: &mut [u64], rest: &mut [u64], divisor: &[u64], top: TopTwo) {
    for (i, quotient) in quotient.iter_mut().enumerate().rev() {
        *quotient = next_digit(&mut rest[i..=i + divisor.len()], divisor, top);
    }
}

/// The quotient of a number with one digit more than the divisor. The remainder takes its place.
#[inline(always)]
fn next_digit(rest: &mut [u64], divisor: &[u64], top: TopTwo) -> u64 {
    let size = divisor.len();
    let highest = u128::from(rest[size]) << 64 | u128::from(rest[size - 1]);
    if highest == top.value {
        let borrow = subtract_multiple(&mut rest[..size], divisor, u64::MAX);
        rest[size] = rest[size].wrapping_sub(borrow);
        return u64::MAX;
    }
    let (digit, left) = top.divide(highest, rest[size - 2]);
    let (low, high) = rest.split_at_mut(size - 2);
    let lower = &divisor[..size - 2];
    let borrow = subtract_multiple(low, lower, digit);
    let (mut left, is_negative) = left.overflowing_sub(u128::from(borrow));
    if is_negative {
        let carry = add_to(low, lower);
        left = left.wrapping_add(top.value).wrapping_add(u128::from(carry));
    }
    (high[0], high[1], high[2]) = (left as u64, (left >> 64) as u64, 0);
    digit.wrapping_sub(u64::from(is_negative))
}

/// The quotient of `rest` and `divisor`, as `quotient.len()` digits that may be off by a little more than one unit:
/// **the true quotient, with its fraction, is larger than `quotient` - 1 and smaller than `quotient` + 2.** This
/// takes about half as long as an exact division.
///
/// For n digits of the quotient, the divisor has n + 1 with the highest bit set, and `rest` has 2 * n + 1. Its upper
/// n + 1 digits must be below the divisor. Its digits are used up.
///
/// The method is Mulders' short division (see [`multiply_high`](crate::multiply_high)). For the digit with index i,
/// only the highest i + 2 digits of the divisor are used, so products below column n - 1 are left out, where
/// column k is the one with the weight B^k for B = 2^64. Why the error stays small:
///
/// - The digits left out for index i are less than B^(n - 1 - i), and the digit is less than B^(i + 1) with its place.
///   So each row leaves out less than B^n, and all together less than n * B^n. The divisor is at least B^(n + 1) / 2,
///   so this is less than 2 * n / B units of the quotient. Call it e.
/// - Since too little is subtracted, the digits stand for a number of whole units up to e too large, and the rest is
///   less than one unit plus e.
/// - If the rest is not below the divisor's highest digits, all digits to come are B - 1. The true rest is then
///   at least the divisor times what those digits stand for, up to e, and at most one unit more.
///
/// ```
/// use plimsoll_base::Limits;
/// let mut quotient = [0];
/// plimsoll_digits::quotient_high(&mut quotient, &mut [0, 0, 3 << 61], &[0, 1 << 63], &Limits::none()).unwrap();
/// assert_eq!(quotient, [3 << 62]);
/// ```
pub fn quotient_high(
    quotient: &mut [u64],
    rest: &mut [u64],
    divisor: &[u64],
    limits: &Limits,
) -> Result<()> {
    let n = quotient.len();
    let top = TopTwo::new(divisor[n], divisor[n - 1]);
    quotient_part(quotient, rest, divisor, top, limits)
}

fn quotient_part(
    quotient: &mut [u64],
    rest: &mut [u64],
    divisor: &[u64],
    top: TopTwo,
    limits: &Limits,
) -> Result<()> {
    let n = quotient.len();
    if columns::quotient_high(quotient, rest, divisor, top).is_some() {
        return Ok(());
    }
    if n < SHORT_DIVISION {
        quotient_by_digits(quotient, rest, divisor, top);
        return Ok(());
    }
    if compare(&rest[n..], divisor) != Ordering::Less {
        quotient.fill(u64::MAX);
        return Ok(());
    }
    limits.check()?;
    let half = n / 2;
    let (low, high) = quotient.split_at_mut(half);
    if half >= NEWTON {
        let mut inverse = Inverse::new(divisor, n - half + 1, limits)?;
        let mut factor = Factor::new(divisor, n - half, divisor.len() + 1, limits)?;
        inverse.divide(high, &mut rest[half..], (divisor, &mut factor))?;
        // This one is at most the true quotient, and lacks less than 1 + 8 / B units.
        return inverse.guess(low, &rest[..=n + half]);
    }
    divide_half(high, &mut rest[half..], (divisor, half), top, limits)?;
    let skip = n - half;
    quotient_part(low, &mut rest[skip..=n + half], &divisor[skip..], top, limits)
}

#[inline(never)]
fn quotient_by_digits(quotient: &mut [u64], rest: &mut [u64], divisor: &[u64], top: TopTwo) {
    let n = quotient.len();
    let rest = &mut rest[n - 1..];
    for i in (0..n).rev() {
        let (part, divisor) = (&mut rest[..i + 3], &divisor[n - 1 - i..]);
        let highest = u128::from(part[i + 2]) << 64 | u128::from(part[i + 1]);
        if highest >= top.value && compare(&part[1..], divisor) != Ordering::Less {
            quotient[..=i].fill(u64::MAX);
            return;
        }
        quotient[i] = next_digit(part, divisor, top);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::difference;
    use plimsoll_base::Random;

    /// Divides, and checks a = q * d + r with r < d.
    fn check(a: &[u64], d: &[u64]) {
        let (a, d) = (trim(a), trim(d));
        let mut quotient = vec![7; (a.len() + 1).saturating_sub(d.len())];
        let mut rest = vec![7; a.len() + 1];
        if a.len() < d.len() {
            return;
        }
        divide(&mut quotient, &mut rest, a, d, &Limits::none()).unwrap();
        let what = format!("{} digits by {}", a.len(), d.len());
        assert!(rest[d.len()..].iter().all(|&x| x == 0), "{what}");
        assert!(compare(trim(&rest), d) == Ordering::Less, "{what}");
        let mut back = vec![0; quotient.len() + d.len()];
        multiply(&mut back, &quotient, d, &Limits::none()).unwrap();
        assert!(!add_to(&mut back, &rest[..d.len()]), "{what}");
        assert!(trim(&back) == a, "{what}");
    }

    #[test]
    fn quotient_and_remainder() {
        let mut random = Random::new(1);
        for n in [1, 2, 3, 4, 9, 47, 48, 49, 60, 130, 3_100] {
            for i in (0..54).filter(|i| n < 1_000 || i % 7 == 0) {
                let m = [n, n + 1, n + 3, 2 * n, 2 * n + 50, 3 * n + 101][i / 9];
                let mut d = random.digits(n, i % 3);
                d[n - 1] = (d[n - 1] >> i).max(1);
                check(&random.digits(m, i / 3 % 3), &d);
            }
        }
    }

    /// Divides a multiple of the divisor and the number below it, where guesses are most often wrong.
    fn check_near_multiple(q: &[u64], d: &[u64]) {
        let mut a = vec![0; q.len() + d.len()];
        multiply(&mut a, q, d, &Limits::none()).unwrap();
        if !trim(d).is_empty() {
            check(&a, d);
            subtract_one(&mut a);
            check(&a, d);
        }
    }

    #[test]
    fn quotients_near_the_border() {
        let mut random = Random::new(2);
        for n in [1, 2, 3, 50, 100, 200, 3_001] {
            for kind in 0..9 {
                check_near_multiple(&random.digits(n, kind / 3), &random.digits(n, kind % 3));
            }
        }
    }

    /// Checks the bound of the short division, and says whether its result was not the exact one, rounded down.
    /// It multiplies back, because `divide` shares some code with it.
    fn check_high(a: &[u64], d: &[u64]) -> bool {
        let n = d.len() - 1;
        let mut quotient = vec![0; n + 1];
        quotient_high(&mut quotient[..n], &mut a.to_vec(), d, &Limits::none()).unwrap();
        let mut product = vec![0; 2 * n + 2];
        multiply(&mut product, &quotient, d, &Limits::none()).unwrap();
        let (a, mut rest) = ([a, &[0]].concat(), vec![0; 2 * n + 2]);
        let is_too_large = difference(&mut rest, &a, &product);
        let is_too_small = !is_too_large && compare(trim(&rest), d).is_ge();
        if is_too_small {
            subtract_from(&mut rest, d);
        }
        assert!(compare(trim(&rest), d).is_lt(), "{n} digits, too large: {is_too_large}");
        is_too_large || is_too_small
    }

    #[test]
    fn short_quotients_stay_within_their_bound() {
        let mut random = Random::new(4);
        let (mut inexact, mut by_columns) = (0, 0);
        for i in 0..6_000 {
            let n = 1
                + i % 30
                + if i % 40 == 0 { 170 } else { 0 }
                + if i % 400 == 4 { 3_000 } else { 0 };
            let mut d = random.digits(n + 1, i % 3);
            d[n] |= 1 << 63;
            // A multiple of the divisor, or nearly one, or anything smaller than its upper digits.
            let mut a = vec![0; 2 * n + 1];
            if i % 4 < 2 {
                multiply(&mut a, &random.digits(n, i / 3 % 3), &d, &Limits::none()).unwrap();
                if i % 4 == 0 {
                    subtract_from(&mut a, &[1]);
                }
            } else {
                a = random.digits(2 * n + 1, i / 9 % 3);
            }
            if compare(&a[n..], &d) != Ordering::Less {
                // The largest number that is allowed.
                a[n..].copy_from_slice(&d);
                subtract_one(&mut a);
            }
            inexact += usize::from(check_high(&a, &d));
            let top = TopTwo::new(d[n], d[n - 1]);
            let (mut quotient, mut exact) = (vec![0; n], vec![0; n]);
            if columns::quotient_high(&mut quotient, &a, &d, top).is_some() {
                by_columns += 1;
                divide_by_digits(&mut exact, &mut a, &d, top);
                assert!(compare_same(&quotient, &exact).is_ge(), "too small, {n} digits");
            }
        }
        // Both ways have to be taken, or one of them isn't tested.
        assert!(inexact > 0 && (1_500..3_000).contains(&by_columns), "{inexact} {by_columns}");
    }

    /// A half divided by these numbers is a little less than one with only half of the digits. So a reciprocal that is
    /// a little too large gives a quotient that is one too large.
    #[test]
    fn quotients_just_below_a_short_number() {
        let mut random = Random::new(5);
        for n in [9, 60, 300, 500, 801] {
            let mut short = random.digits(n - n / 2, 0);
            short[n - n / 2 - 1] |= 1 << 63;
            let mut half = vec![0; 2 * n + 1];
            half[2 * n] = 1 << 63;
            let (mut d, mut rest) = (vec![0; n + 2], vec![0; 2 * n + 2 - n / 2]);
            divide(&mut d, &mut rest, &half[n / 2..], &short, &Limits::none()).unwrap();
            add_one(&mut d);
            check_high(&half, &d[..=n]);
            check(&half, &d[..=n]);
        }
    }

    #[test]
    fn one_digit() {
        let mut random = Random::new(3);
        for d in [1, 2, 3, 10, 1 << 32, u64::MAX] {
            let a = random.digits(20, 0);
            let mut quotient = [0; 21];
            let divisor = DigitDivisor::new(d);
            let rest = divide_by_digit(&mut quotient[..20], &a, &divisor);
            assert_eq!(crate::basic::multiply_digit(&mut quotient[..20].to_vec(), &a, 1, 0), 0);
            let mut back = vec![0; 20];
            assert_eq!(crate::basic::multiply_digit(&mut back, &quotient[..20], d, rest), 0);
            assert_eq!(back, a);
        }
    }
}
