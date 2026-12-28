//! Numbers as text to any base from 2 to 256. Long ones are cut in two at a power of the base, again and
//! again.
//!
//! From Sorrel, crates/sorrel-int/src/digits/decimal.rs (Alexios Angel, 2026, LGPL-3.0-or-later), for
//! other bases than ten, and for places that are numbers instead of characters.

use crate::Modulus;
use crate::basic::{add_to, trim, trim_list};
use crate::divide::Divisor;
use crate::multiply::{multiply, square};
use plimsoll_base::{Limits, Result};

/// Numbers of up to this many digits are converted digit by digit.
const SHORT: usize = 24;

/// The largest power of the base in one digit, and its exponent.
#[derive(Clone, Copy)]
struct Chunk {
    value: u64,
    places: usize,
    base: u64,
}

impl Chunk {
    fn new(base: u8) -> Chunk {
        let base = u64::from(base.max(2));
        let (mut value, mut places) = (base, 1);
        while let Some(next) = value.checked_mul(base) {
            value = next;
            places += 1;
        }
        Chunk { value, places, base }
    }

    /// The powers chunk^(SHORT / 2 * 2^k), as long as they have at most this many digits.
    fn powers(self, digits: usize, limits: &Limits) -> Result<Vec<Vec<u64>>> {
        let mut chunks = vec![0; SHORT / 2];
        chunks.push(1);
        let mut power = self.read_short(&chunks);
        trim_list(&mut power);
        let mut list = Vec::new();
        while power.len() <= digits {
            let mut next = vec![0; 2 * power.len()];
            square(&mut next, &power, limits)?;
            trim_list(&mut next);
            list.push(std::mem::replace(&mut power, next));
        }
        Ok(list)
    }

    /// Appends at least so many places, with zeros in front.
    fn write(
        self,
        text: &mut Vec<u8>,
        x: &[u64],
        divisors: &[Divisor],
        places: usize,
        limits: &Limits,
    ) -> Result<()> {
        let x = trim(x);
        let Some((divisor, smaller)) = divisors.split_last().filter(|_| x.len() > SHORT) else {
            self.write_short(text, x, places);
            return Ok(());
        };
        if x.len() < divisor.len() {
            return self.write(text, x, smaller, places, limits);
        }
        limits.check()?;
        let low_places = (SHORT / 2 * self.places) << smaller.len();
        let mut quotient = vec![0; x.len() + 1 - divisor.len()];
        let mut rest = vec![0; x.len() + 1];
        divisor.divide(&mut quotient, &mut rest, x, limits)?;
        // The quotient can still be longer than this power.
        self.write(text, &quotient, divisors, places.saturating_sub(low_places), limits)?;
        self.write(text, &rest[..divisor.len()], smaller, low_places, limits)
    }

    fn write_short(self, text: &mut Vec<u8>, x: &[u64], places: usize) {
        let divisor = Modulus::new(self.value);
        let (mut left, mut chunks) = (x.to_vec(), Vec::with_capacity(x.len() + 1));
        while !left.is_empty() {
            let mut rest = 0;
            for digit in left.iter_mut().rev() {
                (*digit, rest) = divisor.div_rem_wide(rest, *digit);
            }
            chunks.push(rest);
            trim_list(&mut left);
        }
        let count = places.max(self.places * chunks.len());
        text.resize(text.len() + count, 0);
        let end = text.len();
        for (i, mut chunk) in chunks.into_iter().enumerate() {
            let last = end - i * self.places;
            for place in text[last - self.places..last].iter_mut().rev() {
                *place = (chunk % self.base) as u8;
                chunk /= self.base;
            }
        }
    }

    /// The number with these digits to the base `value`, lowest first.
    fn read(self, chunks: &[u64], powers: &[Vec<u64>], limits: &Limits) -> Result<Vec<u64>> {
        let Some((power, smaller)) = powers.split_last().filter(|_| chunks.len() > SHORT) else {
            return Ok(self.read_short(chunks));
        };
        let split = (SHORT / 2) << smaller.len();
        if chunks.len() <= split {
            return self.read(chunks, smaller, limits);
        }
        limits.check()?;
        let (low, high) = chunks.split_at(split);
        let (low, high) = (self.read(low, smaller, limits)?, self.read(high, powers, limits)?);
        let mut x = vec![0; high.len() + power.len() + 1];
        multiply(&mut x[..high.len() + power.len()], &high, power, limits)?;
        add_to(&mut x, trim(&low));
        Ok(x)
    }

    fn read_short(self, chunks: &[u64]) -> Vec<u64> {
        let mut x: Vec<u64> = Vec::with_capacity(chunks.len());
        for &chunk in chunks.iter().rev() {
            let mut carry = chunk;
            for digit in &mut x {
                (*digit, carry) = digit.carrying_mul(self.value, carry);
            }
            x.push(carry);
        }
        x
    }
}

/// The places of a number to a base, the highest first. Zero has none.
///
/// ```
/// use plimsoll_base::Limits;
/// assert_eq!(plimsoll_digits::to_radix(&[1024], 10, &Limits::none()).unwrap(), [1, 0, 2, 4]);
/// ```
pub fn to_radix(x: &[u64], base: u8, limits: &Limits) -> Result<Vec<u8>> {
    let (x, chunk) = (trim(x), Chunk::new(base));
    let powers = if x.len() > SHORT { chunk.powers(x.len().div_ceil(2), limits)? } else { vec![] };
    let divisors: Vec<Divisor> = powers.iter().map(|power| Divisor::new(power)).collect();
    let mut text = Vec::new();
    chunk.write(&mut text, x, &divisors, 0, limits)?;
    let zeros = text.iter().position(|&place| place != 0).unwrap_or(text.len());
    text.drain(..zeros);
    Ok(text)
}

/// The number with these places to a base, the highest first. Each place has to be below the base.
///
/// ```
/// use plimsoll_base::Limits;
/// assert_eq!(plimsoll_digits::from_radix(&[1, 0, 2, 4], 10, &Limits::none()).unwrap(), [1024]);
/// ```
pub fn from_radix(text: &[u8], base: u8, limits: &Limits) -> Result<Vec<u64>> {
    let chunk = Chunk::new(base);
    let read = |part: &[u8]| part.iter().fold(0, |x, &place| chunk.base * x + u64::from(place));
    let chunks: Vec<u64> = text.rchunks(chunk.places).map(read).collect();
    let powers =
        if chunks.len() > SHORT { chunk.powers(chunks.len().div_ceil(2), limits)? } else { vec![] };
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
        let modulus = Modulus::new(base.into());
        let (mut left, mut text) = (x.to_vec(), Vec::new());
        while !trim(&left).is_empty() {
            let mut next = vec![0; left.len()];
            text.insert(0, divide_by_digit(&mut next, &left, &modulus) as u8);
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
                assert!(from_radix(&text, base, &Limits::none()).unwrap() == x);
            }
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

    #[test]
    fn zeros_in_front() {
        let mut text = vec![0; 1000];
        text.push(7);
        assert_eq!(from_radix(&text, 10, &Limits::none()).unwrap(), [7]);
    }
}
