//! Arithmetic modulo a number that fits into one word.
//!
//! From Sorrel, crates/sorrel-word/src/modulus.rs (Alexios Angel, 2026, LGPL-3.0-or-later), with fewer
//! operations.

/// A modulus from 1 to 2^64 - 1, together with a reciprocal that turns divisions into products.
///
/// The method is Möller and Granlund, "Improved division by invariant integers", IEEE Transactions on
/// Computers 60 (2011).
///
/// Every number below is a residue, unless its comment says otherwise.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Modulus {
    value: u64,
    /// The value, moved up until its highest bit is set.
    normalized: u64,
    shift: u32,
    /// floor((2^128 - 1) / normalized) - 2^64
    reciprocal: u64,
}

/// A number that many others will be multiplied with, together with its quotient by the modulus.
/// This is Shoup's trick. It works for moduli below 2^63.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct Fixed {
    pub(crate) value: u64,
    pub(crate) quotient: u64,
}

impl Modulus {
    /// Prepares a modulus. Zero counts as one.
    pub(crate) fn new(value: u64) -> Modulus {
        let value = value.max(1);
        let shift = value.leading_zeros();
        let normalized = value << shift;
        let reciprocal = (u128::MAX / u128::from(normalized)) as u64;
        Modulus { value, normalized, shift, reciprocal }
    }

    /// The modulus itself.
    #[inline(always)]
    pub(crate) fn value(&self) -> u64 {
        self.value
    }

    /// The remainder of `high * 2^64 + low`, where `high` is below the normalized modulus and the
    /// whole number has been moved up as far as the modulus. The remainder is moved up, too.
    #[inline(always)]
    fn divide(&self, high: u64, low: u64) -> (u64, u64) {
        let guess = u128::from(self.reciprocal) * u128::from(high)
            + (u128::from(high) << 64 | u128::from(low));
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
        (quotient, rest)
    }

    /// `x` modulo the modulus.
    #[inline(always)]
    pub(crate) fn reduce(&self, x: u64) -> u64 {
        if x < self.value { x } else { self.reduce_below(u128::from(x)) }
    }

    /// `x` modulo the modulus, for an `x` below the modulus times 2^64. All products are.
    #[inline(always)]
    pub(crate) fn reduce_below(&self, x: u128) -> u64 {
        let x = x << self.shift;
        self.divide((x >> 64) as u64, x as u64).1 >> self.shift
    }

    /// The quotient and the remainder of `high * 2^64 + low` for `high` below the modulus.
    #[inline(always)]
    pub(crate) fn div_rem_wide(&self, high: u64, low: u64) -> (u64, u64) {
        debug_assert!(high < self.value);
        let x = (u128::from(high) << 64 | u128::from(low)) << self.shift;
        let (quotient, rest) = self.divide((x >> 64) as u64, x as u64);
        (quotient, rest >> self.shift)
    }

    /// `a + b`. Like all operations below, it wants residues, and it gives one.
    #[inline(always)]
    pub(crate) fn add(&self, a: u64, b: u64) -> u64 {
        let room = self.value - b;
        if a >= room { a - room } else { a + b }
    }

    /// `-a`.
    #[inline(always)]
    pub(crate) fn negate(&self, a: u64) -> u64 {
        if a == 0 { 0 } else { self.value - a }
    }

    /// `a * b`.
    #[inline(always)]
    pub(crate) fn mul(&self, a: u64, b: u64) -> u64 {
        self.reduce_below(u128::from(a) * u128::from(b))
    }

    /// `a * b + c`.
    #[inline(always)]
    pub(crate) fn mul_add(&self, a: u64, b: u64, c: u64) -> u64 {
        // (n - 1)^2 + n - 1 is still below n * 2^64.
        self.reduce_below(u128::from(a) * u128::from(b) + u128::from(c))
    }

    /// `a` to a power. Zero to the power of zero is one.
    pub(crate) fn power(&self, a: u64, mut exponent: u64) -> u64 {
        let (mut square, mut result) = (a, self.reduce(1));
        while exponent > 0 {
            if exponent & 1 == 1 {
                result = self.mul(result, square);
            }
            exponent >>= 1;
            if exponent > 0 {
                square = self.mul(square, square);
            }
        }
        result
    }

    /// The inverse of `a`, for a prime modulus and an `a` that is not zero.
    pub(crate) fn inverse(&self, a: u64) -> u64 {
        // Euclid's algorithm. Each `x` is what `a` has to be multiplied with to give the number next
        // to it, and the signs of the `x` take turns.
        let (mut r, mut s) = (self.value, a);
        let (mut x, mut y) = (0u64, 1u64);
        let mut is_negative = false;
        while s != 0 {
            let quotient = r / s;
            (r, s) = (s, r - quotient * s);
            (x, y) = (y, x.wrapping_add(quotient.wrapping_mul(y)));
            is_negative = !is_negative;
        }
        if is_negative { x } else { self.value - x }
    }

    /// Prepares a residue for many products. The modulus has to be below 2^63.
    #[inline]
    pub(crate) fn fixed(&self, value: u64) -> Fixed {
        debug_assert!(self.shift > 0 && value < self.value);
        let x = u128::from(value) << (64 + self.shift);
        Fixed { value, quotient: self.divide((x >> 64) as u64, 0).0 }
    }

    /// `a * b` for a prepared `b`. Here `a` may be any word.
    #[inline(always)]
    pub(crate) fn mul_fixed(&self, a: u64, b: Fixed) -> u64 {
        let rest = self.mul_lazy(a, b);
        if rest >= self.value { rest - self.value } else { rest }
    }

    /// `a * b` for a prepared `b`, up to one modulus too large.
    #[inline(always)]
    pub(crate) fn mul_lazy(&self, a: u64, b: Fixed) -> u64 {
        let quotient = (u128::from(a) * u128::from(b.quotient)) >> 64;
        a.wrapping_mul(b.value).wrapping_sub((quotient as u64).wrapping_mul(self.value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plimsoll_base::Random;

    fn check(n: u64, x: u64, y: u64) {
        let m = Modulus::new(n);
        let slow = |x: u128| (x % u128::from(n)) as u64;
        let (a, b) = (x % n, y % n);
        let product = u128::from(a) * u128::from(b);
        assert_eq!(m.reduce(x), a);
        let number = u128::from(a) << 64 | u128::from(y);
        assert_eq!(m.div_rem_wide(a, y), ((number / u128::from(n)) as u64, slow(number)));
        assert_eq!(m.add(a, b), slow(u128::from(a) + u128::from(b)));
        assert_eq!(m.add(m.negate(a), a), 0);
        assert_eq!(m.mul(a, b), slow(product));
        assert_eq!(m.mul_add(a, b, a), slow(product + u128::from(a)));
        assert_eq!(m.power(a, 3), m.mul(a, m.mul(a, a)));
        if n < 1 << 63 {
            assert_eq!(m.mul_fixed(x, m.fixed(b)), slow(u128::from(x) * u128::from(b)));
        }
    }

    #[test]
    fn agrees_with_division() {
        let mut random = Random::new(1);
        for n in [1, 2, 3, 10, 65_537, (1 << 32) - 5, (1 << 62) - 57, 1 << 63, u64::MAX] {
            // The largest residues are where carries get lost.
            check(n, n - 1, n - 1);
            for _ in 0..400 {
                check(n, random.word(), random.word());
            }
        }
    }

    #[test]
    fn inverses() {
        let mut random = Random::new(2);
        for p in [2, 3, 65_537, (1 << 32) - 5, (1 << 62) - 57] {
            let m = Modulus::new(p);
            for a in [1, p - 1, random.word() % (p - 1) + 1] {
                assert_eq!(m.mul(a, m.inverse(a)), 1);
            }
        }
    }
}
