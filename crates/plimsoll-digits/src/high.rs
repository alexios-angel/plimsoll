//! The upper half of a product, which is all that a rounded result needs.
//!
//! Mulders, "On short multiplications and divisions", Applicable Algebra in Engineering, Communication and
//! Computing 11 (2000), and section 3.3 of Brent and Zimmermann, "Modern Computer Arithmetic", 2010.
//!
//! Let a and b have n digits, and let column k be the one with the weight B^k for B = 2^64. All products of digits
//! from column n - 2 on are added up. Row j, that is a * b\[j\], leaves out the digits of a below n - 2 - j. They are
//! less than B^(n - 2 - j), and b\[j\] * B^j is less than B^(j + 1), so a row lacks less than one unit of column
//! n - 1. **The whole product is therefore larger than the result by less than n units of column n - 1.**

use crate::basic::{add_to, add_two_rows};
use crate::multiply::{multiply, square};
use crate::switch::{MULDERS, SQUARE_TRANSFORM, TRANSFORM};
use crate::{ONE_ROW, add_multiple, columns};
use plimsoll_base::{Limits, Result};

/// The columns of `a * b` from n - 2 on, for two numbers of n digits, n > 1. `out` has exactly n + 2 digits. It is
/// too small by less than n units of its second digit.
///
/// ```
/// use plimsoll_base::Limits;
/// let mut out = [0; 4];
/// plimsoll_digits::multiply_high(&mut out, &[0, 5], &[0, 7], &Limits::none()).unwrap();
/// assert_eq!(out, [0, 0, 35, 0]);
/// ```
pub fn multiply_high(out: &mut [u64], a: &[u64], b: &[u64], limits: &Limits) -> Result<()> {
    let n = a.len();
    debug_assert_eq!((out.len(), b.len()), (n + 2, n));
    if columns::multiply_high(out, a, b) {
        return Ok(());
    }
    if n < MULDERS {
        by_rows(out, a, b);
        return Ok(());
    }
    if n >= TRANSFORM {
        // The transform saves nothing when only half of its result is wanted.
        let mut full = limits.zeros(2 * n)?;
        multiply(&mut full, a, b, limits)?;
        out.copy_from_slice(&full[n - 2..]);
        return Ok(());
    }
    // The upper `large` digits of both are multiplied in full, and short products add what one of the lower
    // `small` digits is part of. 2 * small < n, so nothing that counts is made of two lower digits. Up to 17 of them
    // are fast, and otherwise 3/10 is about the best.
    let small = if n < 72 { (n / 2 - 1).min(17) } else { 3 * n / 10 };
    let large = n - small;
    let mut part = limits.zeros(2 * large)?;
    multiply(&mut part, &a[small..], &b[small..], limits)?;
    // It starts at column 2 * small. The digits below column n - 2 are cut off, which costs less than one unit.
    out.copy_from_slice(&part[n - 2 - 2 * small..]);
    let part = &mut part[..small + 2];
    for (upper, lower) in [(a, b), (b, a)] {
        multiply_high(part, &upper[large..], &lower[..small], limits)?;
        add_to(out, part);
        // One product in column n - 2 belongs to neither.
        add_product(out, upper[large - 1], lower[small - 1]);
    }
    // Together that is less than 2 * small + 1 <= n units.
    Ok(())
}

/// The same for `a * a`.
///
/// ```
/// use plimsoll_base::Limits;
/// let mut out = [0; 4];
/// plimsoll_digits::square_high(&mut out, &[0, 5], &Limits::none()).unwrap();
/// assert_eq!(out, [0, 0, 25, 0]);
/// ```
pub fn square_high(out: &mut [u64], a: &[u64], limits: &Limits) -> Result<()> {
    let n = a.len();
    debug_assert_eq!(out.len(), n + 2);
    if columns::square_high(out, a) {
        return Ok(());
    }
    if n >= SQUARE_TRANSFORM {
        let mut full = limits.zeros(2 * n)?;
        square(&mut full, a, limits)?;
        out.copy_from_slice(&full[n - 2..]);
        return Ok(());
    }
    // Both short products are the same here, so one is enough, and it may be as large as possible.
    let small = n / 2 - 1;
    let large = n - small;
    let mut part = limits.zeros(2 * large)?;
    square(&mut part, &a[small..], limits)?;
    out.copy_from_slice(&part[n - 2 - 2 * small..]);
    let part = &mut part[..small + 2];
    multiply_high(part, &a[large..], &a[..small], limits)?;
    for _ in 0..2 {
        add_to(out, part);
        add_product(out, a[large - 1], a[small - 1]);
    }
    Ok(())
}

fn add_product(out: &mut [u64], a: u64, b: u64) {
    let (low, high) = a.carrying_mul(b, 0);
    add_to(out, &[low, high]);
}

/// Row by row.
fn by_rows(out: &mut [u64], a: &[u64], b: &[u64]) {
    let n = a.len();
    out.fill(0);
    if ONE_ROW {
        for (row, &digit) in b.iter().enumerate() {
            let start = (n - 2).saturating_sub(row);
            let (to, top) = out[start + row + 2 - n..].split_at_mut(n - start);
            top[0] = add_multiple(to, &a[start..], digit);
        }
        return;
    }
    let (pairs, last) = b.as_chunks::<2>();
    for (i, &digits) in pairs.iter().enumerate() {
        let row = 2 * i;
        // Column n - 2 is digit 0 of the result.
        let start = (n - 2).saturating_sub(row);
        let before = if start > 0 { a[start - 1] } else { 0 };
        add_two_rows(&mut out[start + row + 2 - n..], &a[start..], digits, before);
    }
    if let &[digit] = last {
        // The last row starts at digit 0 of a, in column n - 1.
        out[n + 1] = add_multiple(&mut out[1..=n], a, digit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::{compare, subtract, trim};
    use plimsoll_base::Random;

    /// The error has to be from 0 to n units of the second digit.
    fn check(high: &[u64], full: &[u64]) {
        let n = full.len() / 2;
        let mut error = vec![0; n + 2];
        assert!(!subtract(&mut error, &full[n - 2..], high), "{n} digits: too large");
        assert!(compare(trim(&error), &[0, n as u64]).is_lt(), "{n} digits: {error:?}");
    }

    #[test]
    fn upper_halves_stay_within_their_bound() {
        let mut random = Random::new(8);
        for n in (2..80).chain([99, 128, 200, 333, 700, 1_900]) {
            for kind in 0..6 {
                let (a, b) = (random.digits(n, kind % 3), random.digits(n, kind / 2));
                let (mut full, mut high) = (vec![0; 2 * n], vec![7; n + 2]);
                multiply(&mut full, &a, &b, &Limits::none()).unwrap();
                multiply_high(&mut high, &a, &b, &Limits::none()).unwrap();
                check(&high, &full);
                square(&mut full, &a, &Limits::none()).unwrap();
                square_high(&mut high, &a, &Limits::none()).unwrap();
                check(&high, &full);
            }
        }
    }
}
