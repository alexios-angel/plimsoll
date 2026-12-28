//! A divisor of one word that many numbers will be divided by.
//!
//! From Sorrel, crates/sorrel-word/src/modulus.rs (Alexios Angel, 2026, LGPL-3.0-or-later), for quotients only.

/// A divisor from 1 to 2^64 - 1, together with a reciprocal that turns divisions into products.
///
/// The method is Möller and Granlund, "Improved division by invariant integers", IEEE Transactions on
/// Computers 60 (2011).
#[derive(Clone, Copy, Debug)]
pub(crate) struct DigitDivisor {
    /// The divisor, moved up until its highest bit is set.
    normalized: u64,
    shift: u32,
    /// floor((2^128 - 1) / normalized) - 2^64
    reciprocal: u64,
}

impl DigitDivisor {
    /// Zero counts as one.
    pub(crate) fn new(value: u64) -> DigitDivisor {
        let value = value.max(1);
        let shift = value.leading_zeros();
        let normalized = value << shift;
        let reciprocal = (u128::MAX / u128::from(normalized)) as u64;
        DigitDivisor { normalized, shift, reciprocal }
    }

    /// The quotient and the remainder of `high * 2^64 + low` for a `high` below the divisor.
    #[inline(always)]
    pub(crate) fn divide(&self, high: u64, low: u64) -> (u64, u64) {
        debug_assert!(high < self.normalized >> self.shift);
        let number = (u128::from(high) << 64 | u128::from(low)) << self.shift;
        let (high, low) = ((number >> 64) as u64, number as u64);
        let guess = u128::from(self.reciprocal) * u128::from(high) + number;
        let mut quotient = ((guess >> 64) as u64).wrapping_add(1);
        let mut rest = low.wrapping_sub(quotient.wrapping_mul(self.normalized));
        if rest > guess as u64 {
            quotient = quotient.wrapping_sub(1);
            rest = rest.wrapping_add(self.normalized);
        }
        if rest >= self.normalized {
            quotient = quotient.wrapping_add(1);
            rest -= self.normalized;
        }
        (quotient, rest >> self.shift)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plimsoll_base::Random;

    fn check(n: u64, x: u64, y: u64) {
        let (high, n) = (x % n, u128::from(n));
        let number = u128::from(high) << 64 | u128::from(y);
        let expected = ((number / n) as u64, (number % n) as u64);
        assert_eq!(DigitDivisor::new(n as u64).divide(high, y), expected, "{number} / {n}");
    }

    #[test]
    fn agrees_with_division() {
        let mut random = Random::new(1);
        for n in
            [1, 2, 3, 10, 65_537, (1 << 32) - 5, (1 << 62) - 57, 1 << 63, (1 << 63) + 2, u64::MAX]
        {
            // The largest numbers are where carries get lost.
            check(n, n - 1, u64::MAX);
            check(n, n - 1, 0);
            // For 2^63 + 2, this is a multiple whose rest is as large as the divisor at first.
            check(n, 1 << 63, u64::MAX - 3);
            for _ in 0..400 {
                check(n, random.word(), random.word());
            }
        }
    }
}
