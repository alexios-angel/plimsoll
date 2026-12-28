//! Numbers as text to any base from 2 to 255.
//!
//! **Writing** starts from a fraction. Each time it is multiplied with a power of the base, the next places come out in
//! front of the point, so nothing has to be divided. A long fraction is cut in two: its upper digits are enough for the
//! first half of the places, and one product gives the fraction for the second half. This is after Bouvier and
//! Zimmermann, "Division-Free Binary-to-Decimal Conversion", IEEE Transactions on Computers 63 (2014).
//!
//! **Reading** goes the other way, with whole numbers: the upper half times a power of the base, plus the lower half.
//!
//! In the comments, B is 2^64.

use crate::DigitDivisor;
use crate::basic::{add_to, bits, multiply_in_place, shift_left, trim, trim_list};
use crate::divide::divide;
use crate::multiply::{multiply, square};
use crate::switch::{READ, TRANSFORM, WRITE};
use plimsoll_base::{Error, Limits, Memory, Result};

/// A fraction has so many digits more than chunks.
const GUARD: usize = 2;
/// How many units of its last digit a fraction can lose on the way. Each chunk costs one unit at most, and so does each
/// cut in two, of which there are fewer than 64.
const LOSS: u64 = 1 << 10;

/// The largest power of the base in one digit.
#[derive(Clone, Copy)]
struct Chunk {
    value: u64,
    places: usize,
    base: u64,
}

/// The chunk for each base.
const CHUNKS: [Chunk; 256] = {
    let mut chunks = [Chunk { value: 0, places: 0, base: 0 }; 256];
    let mut base = 0;
    while base < 256 {
        // There are no numbers to the bases 0 and 1. `Chunk::new` refuses them.
        let own = if base < 2 { 2 } else { base as u64 };
        let (mut value, mut places) = (own, 1);
        while let Some(next) = value.checked_mul(own) {
            value = next;
            places += 1;
        }
        chunks[base] = Chunk { value, places, base: own };
        base += 1;
    }
    chunks
};

/// chunk^chunks = digits * B^zeros
struct Power {
    chunks: usize,
    digits: Memory<u64>,
    zeros: usize,
}

/// The first places of a fraction, and what is left of it.
#[derive(Debug)]
pub struct Places {
    /// The places as numbers.
    pub places: Vec<u8>,
    /// What follows after them, times 2^128.
    pub rest: u128,
    /// The rest may be too small by less than this.
    pub error: u128,
}

impl Places {
    /// Whether the places are those of the true fraction. Otherwise that may be so much larger that one more has to be
    /// added in the last place, as in 0.2999... for 0.3.
    ///
    /// ```
    /// use plimsoll_digits::{fraction_digits, fraction_places};
    /// // Whatever follows, a third starts with 0.3333.
    /// let mut third = vec![u64::MAX / 3; fraction_digits(4, 10)];
    /// let limits = plimsoll_base::Limits::none();
    /// let found = fraction_places(&mut third, 1, 10, 4, &limits)?;
    /// assert!(found.is_certain());
    /// assert_eq!(found.places, [3; 4]);
    /// # plimsoll_base::Result::Ok(())
    /// ```
    #[must_use]
    pub fn is_certain(&self) -> bool {
        self.rest.checked_add(self.error).is_some()
    }
}

impl Power {
    /// The digits after the point of x / B^n * power, for the n digits of x. Those before it are not computed.
    fn fraction_of_product(&self, x: &[u64], limits: &Limits) -> Result<Memory<u64>> {
        // The zeros move the point down.
        let point = x.len() - self.zeros;
        let (x, digits) = (&x[..point], &self.digits[..]);
        if digits.len() >= TRANSFORM {
            let mut product = limits.zeros(point + digits.len())?;
            multiply(&mut product, x, digits, limits)?;
            product.truncate(point);
            return Ok(product);
        }
        let (mut product, mut part) = (limits.zeros(point)?, limits.zeros(2 * digits.len())?);
        for (i, piece) in x.chunks(digits.len()).enumerate() {
            let sum = &mut product[i * digits.len()..];
            let digits = &digits[..digits.len().min(sum.len())];
            let part = &mut part[..piece.len() + digits.len()];
            multiply(part, piece, digits, limits)?;
            let used = part.len().min(sum.len());
            add_to(sum, &part[..used]);
        }
        Ok(product)
    }
}

impl Chunk {
    fn new(base: u8) -> Result<Chunk> {
        if base < 2 {
            return Err(Error::invalid(format!("a base must be from 2 to 255, not {base}")));
        }
        Ok(CHUNKS[usize::from(base)])
    }

    /// The powers that so many chunks are cut at: `first`, twice that, and so on, each less than all of them. No more
    /// than `short` chunks are left between two cuts.
    fn powers(&self, chunks: usize, short: usize, limits: &Limits) -> Result<Vec<Power>> {
        let levels = (0..).find(|&levels| chunks.div_ceil(1 << levels) <= short).unwrap_or(0);
        let first = chunks.div_ceil(1 << levels);
        let mut list = Vec::new();
        for _ in 0..levels {
            list.push(self.next_power(list.last(), first, limits)?);
        }
        Ok(list)
    }

    /// The square of a power, or the first one.
    fn next_power(&self, last: Option<&Power>, first: usize, limits: &Limits) -> Result<Power> {
        let (chunks, mut digits, zeros) = match last {
            Some(last) => {
                let mut digits = limits.zeros(2 * last.digits.len())?;
                square(&mut digits, &last.digits, limits)?;
                (2 * last.chunks, digits, 2 * last.zeros)
            }
            None => {
                let mut one = limits.zeros(first + 1)?;
                one[first] = 1;
                (first, self.read_short(&one, limits)?, 0)
            }
        };
        trim_list(&mut digits);
        let empty = digits.iter().take_while(|&&digit| digit == 0).count();
        digits.drain(..empty);
        Ok(Power { chunks, digits, zeros: zeros + empty })
    }

    /// Writes the places of x / B^n, for the n digits of x, and gives what is left of the fraction, times B^2.
    ///
    /// There is room for n - 2 chunks. The fraction may be too small by less than `error` units of the last digit, and
    /// then the rest is, too. Together with the places before it, it is as wrong as that and no more.
    fn write(
        &self,
        out: &mut [u8],
        x: &mut [u64],
        powers: &[Power],
        error: u128,
        limits: &Limits,
    ) -> Result<u128> {
        let chunks = x.len() - GUARD;
        let Some((power, smaller)) = powers.split_last() else {
            return Ok(self.write_short(out, x));
        };
        if chunks <= power.chunks {
            return self.write(out, x, smaller, error, limits);
        }
        limits.check()?;
        let after = chunks - power.chunks;
        let mut product = power.fraction_of_product(x, limits)?;
        let start = product.len() - after - GUARD;
        let lower = &mut product[start..];
        let is_small = lower[lower.len() - 1] >> 63 == 0;
        // For the upper half, the digits below don't count. They can only matter if what is left there is almost 1. The
        // lower half knows better: if it starts with zeros, a carry got lost.
        let (upper_out, lower_out) = out.split_at_mut(power.chunks * self.places);
        let rest = self.write(upper_out, &mut x[after..], smaller, error, limits)?;
        if rest.checked_add(error).is_none() && is_small {
            add_one_place(upper_out, self.base as u8);
        }
        self.write(lower_out, lower, powers, error, limits)
    }

    fn write_short(&self, out: &mut [u8], mut x: &mut [u64]) -> u128 {
        if out.is_empty() {
            return u128::from(x[1]) << 64 | u128::from(x[0]);
        }
        let value = DigitDivisor::new(self.value);
        for places in out.chunks_exact_mut(self.places) {
            // The product is less than the chunk times B^n, so its top digit is one chunk of places. What is left has
            // become more exact by nearly one digit, so the lowest one isn't needed any more.
            let chunk = multiply_in_place(x, self.value);
            self.write_chunk(places, chunk, &value);
            x = &mut x[1..];
        }
        u128::from(x[1]) << 64 | u128::from(x[0])
    }

    /// The places of a number below the chunk.
    fn write_chunk(&self, out: &mut [u8], chunk: u64, value: &DigitDivisor) {
        // As a fraction of the chunk, but too large by at most 1/B. After k places this has grown to base^k/B, which
        // is still less than one unit of the last place of all.
        let mut fraction = value.divide(chunk, 0).0 + 1;
        for place in out {
            let next;
            (fraction, next) = fraction.carrying_mul(self.base, 0);
            *place = next as u8;
        }
    }

    /// The number with these places, which has to fit into one digit.
    fn read_chunk(&self, places: &[u8]) -> u64 {
        let [two, four] = [self.base.pow(2), self.base.pow(4)];
        let (blocks, last) = places.as_chunks::<8>();
        let mut x = 0;
        for block in blocks {
            // Eight places at once: neighbours are joined to four numbers of 16 bits, those to two of 32 bits, and
            // those to one. The first place is in the lowest byte, but it counts most.
            const BYTES: u64 = 0x00ff_00ff_00ff_00ff;
            const PAIRS: u64 = 0x0000_ffff_0000_ffff;
            let eight = u64::from_le_bytes(*block);
            let eight = (eight & BYTES) * self.base + (eight >> 8 & BYTES);
            let eight = (eight & PAIRS) * two + (eight >> 16 & PAIRS);
            let eight = (eight & 0xffff_ffff) * four + (eight >> 32);
            x = x * four * four + eight;
        }
        last.iter().fold(x, |x, &place| self.base * x + u64::from(place))
    }

    /// The number with these digits to the base `value`, lowest first.
    fn read(&self, chunks: &[u64], powers: &[Power], limits: &Limits) -> Result<Memory<u64>> {
        let Some((power, smaller)) = powers.split_last() else {
            return self.read_short(chunks, limits);
        };
        if chunks.len() <= power.chunks {
            return self.read(chunks, smaller, limits);
        }
        limits.check()?;
        let (low, high) = chunks.split_at(power.chunks);
        let (low, high) = (self.read(low, smaller, limits)?, self.read(high, powers, limits)?);
        let mut x = limits.zeros(power.zeros + power.digits.len() + high.len() + 1)?;
        let end = x.len() - 1;
        multiply(&mut x[power.zeros..end], &high, &power.digits, limits)?;
        add_to(&mut x, trim(&low));
        Ok(x)
    }

    fn read_short(&self, chunks: &[u64], limits: &Limits) -> Result<Memory<u64>> {
        let mut x = limits.list::<u64>(chunks.len())?;
        for &chunk in chunks.iter().rev() {
            let mut carry = chunk;
            for digit in x.iter_mut() {
                (*digit, carry) = digit.carrying_mul(self.value, carry);
            }
            x.push(carry);
        }
        Ok(x)
    }
}

/// Adds one in the last place, and says whether there was no room for the carry.
///
/// ```
/// let mut places = [1, 9, 9];
/// assert!(!plimsoll_digits::add_one_place(&mut places, 10));
/// assert_eq!(places, [2, 0, 0]);
/// ```
pub fn add_one_place(places: &mut [u8], base: u8) -> bool {
    for place in places.iter_mut().rev() {
        *place += 1;
        if *place < base {
            return false;
        }
        *place = 0;
    }
    true
}

/// How many digits a fraction needs for so many places to a base from 2 to 255.
///
/// ```
/// // A digit holds 19 decimal places. Two more digits take the errors.
/// assert_eq!(plimsoll_digits::fraction_digits(38, 10), 4);
/// ```
#[must_use]
pub fn fraction_digits(count: usize, base: u8) -> usize {
    count / CHUNKS[usize::from(base)].places + GUARD
}

/// The first `count` places of the fraction x / B^n to a base from 2 to 255, for the n digits of x. There have to be as
/// many as [`fraction_digits`] says. The true fraction may be larger by less than `error` units of the last digit, but
/// it is below 1. [`Places::is_certain`] says whether that could change a place.
///
/// ```
/// use plimsoll_base::Limits;
/// let half = &mut [0, 1 << 63];
/// let found = plimsoll_digits::fraction_places(half, 1, 10, 3, &Limits::none()).unwrap();
/// assert_eq!((found.places, found.rest), (vec![5, 0, 0], 0));
/// ```
pub fn fraction_places(
    x: &mut [u64],
    error: u64,
    base: u8,
    count: usize,
    limits: &Limits,
) -> Result<Places> {
    let chunk = Chunk::new(base)?;
    let powers = chunk.powers(x.len() - GUARD, WRITE, limits)?;
    let mut error = u128::from(error) + u128::from(LOSS);
    let (mut places, _room) = limits.plain_list(count)?;
    places.resize(count, 0);
    let (whole, last) = places.split_at_mut(count - count % chunk.places);
    let mut rest = chunk.write(whole, x, &powers, error, limits)?;
    for place in last {
        let (low, carry) = (rest as u64).carrying_mul(chunk.base, 0);
        let (high, next) = ((rest >> 64) as u64).carrying_mul(chunk.base, carry);
        *place = next as u8;
        rest = u128::from(high) << 64 | u128::from(low);
        error = error.saturating_mul(chunk.base.into());
    }
    Ok(Places { places, rest, error })
}

/// The places of a number to a base from 2 to 255, the highest first. Zero has none.
///
/// ```
/// use plimsoll_base::Limits;
/// assert_eq!(plimsoll_digits::to_radix(&[1024], 10, &Limits::none()).unwrap(), [1, 0, 2, 4]);
/// ```
pub fn to_radix(x: &[u64], base: u8, limits: &Limits) -> Result<Vec<u8>> {
    let (x, chunk) = (trim(x), Chunk::new(base)?);
    if x.is_empty() {
        return Ok(Vec::new());
    }
    // Enough chunks for x, and as many as the next power has.
    let chunks = bits(x).div_ceil(chunk.value.ilog2() as usize);
    let powers = chunk.powers(chunks, WRITE, limits)?;
    let all = chunk.next_power(powers.last(), chunks, limits)?;
    // The fraction (x + 1/2) / all. Its places are those of x, and the 1/2 that is left at the end shows that nothing
    // could go wrong. It is the same as (2 * x + 1) / (2 * all).
    let size = all.chunks + GUARD;
    let mut below = limits.zeros(all.digits.len() + 1)?;
    below[all.digits.len()] = shift_left(&mut below, &all.digits, 1);
    trim_list(&mut below);
    // One digit more than the product of the two has, for a carry that is always 0.
    let mut above = limits.zeros(size + below.len() + 1)?;
    let top = &mut above[size - all.zeros..][..=x.len()];
    top[x.len()] = shift_left(top, x, 1);
    top[0] |= 1;
    let (mut quotient, mut rest) = (limits.zeros(size + 2)?, limits.zeros(above.len() + 1)?);
    divide(&mut quotient, &mut rest, &above, &below, limits)?;
    let count = all.chunks * chunk.places;
    let found = fraction_places(&mut quotient[..size], 1, base, count, limits)?;
    if !found.is_certain() {
        return Err(Error::invalid("internal error: the places of a whole number are uncertain"));
    }
    let Places { mut places, .. } = found;
    let zeros = places.iter().take_while(|&&place| place == 0).count();
    places.drain(..zeros);
    Ok(places)
}

/// The number with these places to a base from 2 to 255, the highest first. Each place has to be below the base.
///
/// ```
/// use plimsoll_base::Limits;
/// assert_eq!(*plimsoll_digits::from_radix(&[1, 0, 2, 4], 10, &Limits::none()).unwrap(), [1024]);
/// ```
pub fn from_radix(text: &[u8], base: u8, limits: &Limits) -> Result<Memory<u64>> {
    let chunk = Chunk::new(base)?;
    if text.len() <= chunk.places {
        let mut x = vec![chunk.read_chunk(text)];
        trim_list(&mut x);
        return Ok(x.into());
    }
    let mut chunks = limits.list(text.len().div_ceil(chunk.places))?;
    chunks.extend(text.rchunks(chunk.places).map(|part| chunk.read_chunk(part)));
    let powers = chunk.powers(chunks.len(), READ, limits)?;
    let mut x = chunk.read(&chunks, &powers, limits)?;
    trim_list(&mut x);
    Ok(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::subtract_one;
    use crate::divide::divide_by_digit;
    use plimsoll_base::Random;

    /// One place after the other.
    fn slow(x: &[u64], base: u8) -> Vec<u8> {
        let divisor = DigitDivisor::new(base.into());
        let (mut left, mut text) = (x.to_vec(), Vec::new());
        while !trim(&left).is_empty() {
            let mut next = vec![0; left.len()];
            text.insert(0, divide_by_digit(&mut next, &left, &divisor) as u8);
            left = next;
        }
        text
    }

    #[test]
    fn both_ways() {
        let mut random = Random::new(1);
        for count in [0, 1, 2, 12, 23, 24, 25, 26, 47, 48, 49, 50, 97, 150, 300] {
            for (kind, base) in [(0, 10), (1, 10), (2, 10), (0, 2), (1, 3), (0, 62), (2, 255)] {
                let mut x = random.digits(count, kind);
                trim_list(&mut x);
                let text = to_radix(&x, base, &Limits::none()).unwrap();
                assert!(text == slow(&x, base), "{count} digits to the base {base}");
                assert!(*from_radix(&text, base, &Limits::none()).unwrap() == x);
            }
        }
    }

    #[test]
    fn there_are_no_numbers_to_the_bases_0_and_1() {
        for base in [0, 1] {
            assert!(to_radix(&[5], base, &Limits::none()).is_err());
            assert!(from_radix(&[0], base, &Limits::none()).is_err());
            assert!(fraction_places(&mut [5; 8], 1, base, 0, &Limits::none()).is_err());
        }
    }

    #[test]
    fn powers_of_ten() {
        for places in [1, 18, 19, 20, 38, 455, 456, 457, 912, 5000] {
            let mut text = vec![0; places + 1];
            text[0] = 1;
            let mut x = from_radix(&text, 10, &Limits::none()).unwrap();
            assert_eq!(to_radix(&x, 10, &Limits::none()).unwrap(), text);
            subtract_one(&mut x);
            assert_eq!(to_radix(&x, 10, &Limits::none()).unwrap(), vec![9; places]);
        }
    }

    /// The places of a fraction one by one, and the first 128 bits of what is left. Nothing is cut off.
    fn slow_fraction(x: &[u64], base: u8, count: usize) -> (Vec<u8>, u128) {
        let mut x = x.to_vec();
        let places = (0..count).map(|_| multiply_in_place(&mut x, base.into()) as u8).collect();
        let n = x.len();
        (places, u128::from(x[n - 1]) << 64 | u128::from(x[n - 2]))
    }

    #[test]
    fn fractions() {
        let mut random = Random::new(2);
        for count in [1, 17, 18, 19, 20, 310, 1899, 1900, 1901, 1938, 3801, 5000] {
            for base in [10, 3, 62, 255] {
                let size = fraction_digits(count, base);
                for kind in 0..3 {
                    let mut x = random.digits(size, kind);
                    let (places, rest) = slow_fraction(&x, base, count);
                    let found = fraction_places(&mut x, 1, base, count, &Limits::none()).unwrap();
                    if !found.is_certain() {
                        // Only a rest of nearly 1 may be refused.
                        assert!(rest > u128::MAX - (1 << 80), "{count} places to the base {base}");
                        continue;
                    }
                    assert!(found.places == places, "{count} places to the base {base}");
                    let is_close = found.rest <= rest && rest < found.rest + found.error;
                    assert!(is_close, "{count} places to the base {base}: the rest");
                }
            }
        }
    }

    /// Where a long fraction is cut in two, the upper digits alone can give 0.4999... for 0.5000... .
    #[test]
    fn carries_at_the_cuts() {
        for run in [1900..3700, 950..1850, 2850..3790, 1..3799] {
            for place in [0, 9] {
                let mut places = vec![3; 3800];
                places[run.clone()].fill(place);
                let x = from_radix(&places, 10, &Limits::none()).unwrap();
                assert!(to_radix(&x, 10, &Limits::none()).unwrap() == places, "{place} in {run:?}");
            }
        }
    }

    #[test]
    fn zeros_in_front() {
        let mut text = vec![0; 1000];
        text.push(7);
        assert_eq!(*from_radix(&text, 10, &Limits::none()).unwrap(), [7]);
    }
}
