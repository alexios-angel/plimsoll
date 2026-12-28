//! Products, squares and quotients of up to 17 digits, column by column. Column k has the products of all digits i and
//! j with i + j = k.
//!
//! For such short numbers, starting a loop and guessing its end takes as long as the products themselves. Here the
//! compiler knows the length and unrolls every loop. That makes much code for each length, so it stops at 17 digits,
//! which are 1,024 bits and one digit more to round with.
//!
//! All functions for lists of digits give `false` or nothing if they are longer than that.

use crate::divide::TopTwo;

/// A sum of products: the digit of the column at hand, and all that is above it.
///
/// Up to 17 products come to less than 2^133, twice as much for squares. What the column before hands on is less
/// than 2^70. So the upper part stays far below 2^128.
#[derive(Default)]
struct Sum(u64, u128);

impl Sum {
    #[inline(always)]
    fn add(&mut self, a: u64, b: u64) {
        let high;
        (self.0, high) = a.carrying_mul(b, self.0);
        self.1 += u128::from(high);
    }

    #[inline(always)]
    fn double(&mut self) {
        *self = Self(self.0 << 1, self.1 << 1 | u128::from(self.0 >> 63));
    }

    #[inline(always)]
    fn add_sum(&mut self, other: &Self) {
        let carry;
        (self.0, carry) = self.0.overflowing_add(other.0);
        self.1 += other.1 + u128::from(carry);
    }

    /// The digit of this column. What is left belongs to the next one.
    #[inline(always)]
    fn next(&mut self) -> u64 {
        let digit = self.0;
        *self = Self(self.1 as u64, self.1 >> 64);
        digit
    }
}

/// Repeats a piece of code for each column that two numbers of 17 digits can have. The compiler knows its number.
macro_rules! for_each_column {
    ($k:ident => $code:block) => {
        for_each_column!(@ $k => $code; 0 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16
            17 18 19 20 21 22 23 24 25 26 27 28 29 30 31 32)
    };
    (@ $k:ident => $code:block; $($value:literal)*) => {
        $({ const $k: usize = $value; $code })*
    };
}

/// Calls a function with a length that the compiler knows, if there is one for it.
macro_rules! with_length {
    ($length:expr, $n:ident => $call:expr) => {
        with_length!(@ $length, $n => $call; 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17)
    };
    (@ $length:expr, $n:ident => $call:expr; $($value:literal)*) => {
        match $length {
            $($value => { const $n: usize = $value; $call })*
            _ => Default::default(),
        }
    };
}

/// `a * b` for two numbers with the same number of digits.
pub(crate) fn multiply(out: &mut [u64], a: &[u64], b: &[u64]) -> bool {
    a.len() == b.len() && with_length!(a.len(), N => product_from::<N, 0>(out, a, b))
}

/// The columns of `a * b` from n - 2 on.
pub(crate) fn multiply_high(out: &mut [u64], a: &[u64], b: &[u64]) -> bool {
    with_length!(a.len(), N => product_from::<N, { N.saturating_sub(2) }>(out, a, b))
}

/// `a * a`.
pub(crate) fn square(out: &mut [u64], a: &[u64]) -> bool {
    with_length!(a.len(), N => square_from::<N, 0>(out, a))
}

/// The columns of `a * a` from n - 2 on.
pub(crate) fn square_high(out: &mut [u64], a: &[u64]) -> bool {
    with_length!(a.len(), N => square_from::<N, { N.saturating_sub(2) }>(out, a))
}

/// What [`quotient_high`](crate::quotient_high) finds, but `dividend` stays as it is. `top` has the two highest digits
/// of the divisor. Gives what is left of the columns from n - 1 on, or nothing in the rare cases that need a digit to
/// be put right.
pub(crate) fn quotient_high(
    quotient: &mut [u64],
    dividend: &[u64],
    divisor: &[u64],
    top: TopTwo,
) -> Option<u128> {
    with_length!(quotient.len(), N => quotient_of::<N>(quotient, dividend, divisor, top))
}

/// Turns the dividend of [`quotient_high`] into the remainder, by subtracting the columns below n - 1 as well. `left`
/// is what that function gave. Says whether the remainder is below zero. Then the digits above it are all ones.
pub(crate) fn subtract_low(
    dividend: &mut [u64],
    left: u128,
    quotient: &[u64],
    divisor: &[u64],
) -> bool {
    with_length!(quotient.len(), N => rest_of::<N>(dividend, left, quotient, divisor))
}

/// `a * b` from column `FROM` on, without what the columns below would hand on.
#[inline(never)]
fn product_from<const N: usize, const FROM: usize>(out: &mut [u64], a: &[u64], b: &[u64]) -> bool {
    let (out, a, b) = (&mut out[..2 * N - FROM], &a[..N], &b[..N]);
    let mut sum = Sum::default();
    for_each_column!(K => {
        if (FROM..2 * N - 1).contains(&K) {
            for i in (K + 1).saturating_sub(N)..N.min(K + 1) {
                sum.add(a[i], b[K - i]);
            }
            out[K - FROM] = sum.next();
        }
    });
    out[2 * N - 1 - FROM] = sum.next();
    true
}

/// The same for `a * a`. The products of different digits come up twice, so they are added once and doubled.
#[inline(never)]
fn square_from<const N: usize, const FROM: usize>(out: &mut [u64], a: &[u64]) -> bool {
    let (out, a) = (&mut out[..2 * N - FROM], &a[..N]);
    let mut left = Sum::default();
    for_each_column!(K => {
        if (FROM..2 * N - 1).contains(&K) {
            let mut sum = Sum::default();
            for i in (K + 1).saturating_sub(N)..K.div_ceil(2) {
                sum.add(a[i], a[K - i]);
            }
            sum.double();
            if K.is_multiple_of(2) {
                sum.add(a[K / 2], a[K / 2]);
            }
            sum.add_sum(&left);
            out[K - FROM] = sum.next();
            left = sum;
        }
    });
    out[2 * N - 1 - FROM] = left.next();
    true
}

/// The digits of a quotient from the highest one on, as on paper. But there, each digit times the divisor is subtracted
/// at once. Here, a column is added up only when its turn comes.
///
/// `left` can be too large until then, and so can a digit. That shows as a number below zero in one of the next columns.
/// At the last column, n - 1, nothing from there on is missing, and what is left is neither below zero nor as large as
/// the highest two digits of the divisor. The bound of [`quotient_high`](crate::quotient_high) needs no more than that.
#[inline(never)]
fn quotient_of<const N: usize>(
    quotient: &mut [u64],
    dividend: &[u64],
    divisor: &[u64],
    top: TopTwo,
) -> Option<u128> {
    let (quotient, dividend, divisor) =
        (&mut quotient[..N], &dividend[..2 * N + 1], &divisor[..N + 1]);
    let mut left = u128::from(dividend[2 * N]) << 64 | u128::from(dividend[2 * N - 1]);
    for_each_column!(K => {
        if K < N {
            let i = N - 1 - K;
            // The digit that was found last takes part last, so that the others don't have to wait for it.
            let mut sum = Sum::default();
            for j in (i + 1..N).rev() {
                sum.add(quotient[j], divisor[N + i - 1 - j]);
            }
            let (low, borrow) = dividend[N + i - 1].overflowing_sub(sum.0);
            let (high, is_negative) = left.overflowing_sub(sum.1 + u128::from(borrow));
            if is_negative || high >= top.value {
                return None;
            }
            (quotient[i], left) = top.divide(high, low);
        }
    });
    Some(left)
}

#[inline(never)]
fn rest_of<const N: usize>(
    dividend: &mut [u64],
    left: u128,
    quotient: &[u64],
    divisor: &[u64],
) -> bool {
    let (dividend, quotient, divisor) = (&mut dividend[..2 * N + 1], &quotient[..N], &divisor[..N]);
    let (mut sum, mut borrow) = (Sum::default(), false);
    for_each_column!(K => {
        if K + 1 < N {
            for i in 0..K + 1 {
                sum.add(quotient[i], divisor[K - i]);
            }
            (dividend[K], borrow) = dividend[K].borrowing_sub(sum.next(), borrow);
        }
    });
    let sum = (u128::from(sum.0) | sum.1 << 64) + u128::from(borrow);
    let (left, is_negative) = left.overflowing_sub(sum);
    (dividend[N - 1], dividend[N]) = (left as u64, (left >> 64) as u64);
    dividend[N + 1..].fill(if is_negative { u64::MAX } else { 0 });
    is_negative
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::add_rows;
    use plimsoll_base::Random;

    #[test]
    fn every_length_gives_what_the_rows_give() {
        let mut random = Random::new(9);
        for (n, kind) in (1..=17).flat_map(|n| (0..9).map(move |kind| (n, kind))) {
            let (a, b) = (random.digits(n, kind % 3), random.digits(n, kind / 3));
            let (mut columns, mut rows) = (vec![7; 2 * n], vec![0; 2 * n]);
            assert!(multiply(&mut columns, &a, &b));
            add_rows(&mut rows, &a, &b);
            assert_eq!(columns, rows, "{n} digits");
            assert!(square(&mut columns, &a));
            rows.fill(0);
            add_rows(&mut rows, &a, &a);
            assert_eq!(columns, rows, "{n} digits");
        }
        assert!(!multiply(&mut [0; 36], &[1; 18], &[1; 18]));
    }
}
