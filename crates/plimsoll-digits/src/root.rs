//! Square roots of long numbers.
//!
//! The method is Zimmermann, "Karatsuba Square Root", INRIA research report 3805, 1999. The code follows
//! mpn_dc_sqrtrem in GMP 6.3.0, mpn/generic/sqrtrem.c, translated to Rust, with other names:
//!
//! Copyright 1999-2002, 2004, 2005, 2008, 2010, 2012, 2015, 2017 Free Software Foundation, Inc.
//! LGPL-3.0-or-later. Contributed to the GNU project by Paul Zimmermann (most code), Torbjorn Granlund
//! and Marco Bodrato.

use crate::add_multiple;
use crate::basic::{add_one, add_to, subtract_from, subtract_one, trim};
use crate::divide::divide;
use crate::multiply::square;
use plimsoll_base::{Limits, Result};

/// The square root of `a`, rounded down, for an `a` of an even number of digits, one of whose two highest
/// bits is set. `root` has half as many digits. Says whether something is left over.
///
/// ```
/// use plimsoll_base::Limits;
/// let mut root = [0];
/// let is_over = plimsoll_digits::square_root(&mut root, &[5, 1 << 62], &Limits::none()).unwrap();
/// assert_eq!((root, is_over), ([1 << 63], true));
/// ```
pub fn square_root(root: &mut [u64], a: &[u64], limits: &Limits) -> Result<bool> {
    let mut rest = a.to_vec();
    let carry = root_and_rest(root, &mut rest, limits)?;
    Ok(carry || !trim(&rest[..root.len()]).is_empty())
}

/// Leaves `a - root^2` in the lower half of `a`, and gives its highest bit, for which there is no room
/// there. What is left is at most twice the root.
fn root_and_rest(root: &mut [u64], a: &mut [u64], limits: &Limits) -> Result<bool> {
    let n = root.len();
    if n == 1 {
        let number = u128::from(a[1]) << 64 | u128::from(a[0]);
        root[0] = number.isqrt() as u64;
        let left = number - u128::from(root[0]) * u128::from(root[0]);
        a[0] = left as u64;
        return Ok(left >> 64 != 0);
    }
    limits.check()?;
    // The root of the upper part of a is the upper part of the root.
    let low = n / 2;
    let is_even = 2 * low == n;
    let (lower, upper) = root.split_at_mut(low);
    let is_over = root_and_rest(upper, &mut a[2 * low..], limits)?;
    if is_over {
        subtract_from(&mut a[2 * low..low + n], upper);
    }
    // The lower part is what is left, with the next digits of a, divided by twice the upper part.
    let mut quotient = vec![0; low + 1];
    let mut rest = vec![0; n + 1];
    divide(&mut quotient, &mut rest, &a[low..low + n], upper, limits)?;
    a[low..n].copy_from_slice(&rest[..n - low]);
    let mut high = quotient[low] + u64::from(is_over);
    let mut balance = 0i64;
    if quotient[0] & 1 == 1 {
        balance = i64::from(add_to(&mut a[low..n], upper));
    }
    let mut above = high;
    for (lower, &digit) in lower.iter_mut().zip(&quotient).rev() {
        *lower = digit >> 1 | above << 63;
        above = digit;
    }
    high >>= 1;
    // Now subtract the square of the lower part. If it is B^low itself, `high` is 1 and the rest is 0.
    let mut product = vec![0; 2 * low];
    square(&mut product, lower, limits)?;
    let mut borrow = high + u64::from(subtract_from(&mut a[..2 * low], &product));
    if !is_even {
        borrow = u64::from(subtract_from(&mut a[2 * low..n], &[borrow]));
    }
    balance -= borrow as i64;
    if balance < 0 {
        // The root is one too large. Going down by one adds 2 * root - 1.
        if high != 0 {
            high = u64::from(add_one(upper));
        }
        balance += (add_multiple(&mut a[..n], root, 2) + 2 * high) as i64;
        balance -= i64::from(subtract_one(&mut a[..n]));
        subtract_one(root);
    }
    Ok(balance != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::{compare, subtract};
    use plimsoll_base::Random;
    use std::cmp::Ordering;

    /// Checks root^2 <= a < (root + 1)^2.
    fn check(a: &[u64]) {
        let n = a.len() / 2;
        let mut root = vec![7; n];
        let is_over = square_root(&mut root, a, &Limits::none()).unwrap();
        let mut product = vec![0; 2 * n];
        square(&mut product, &root, &Limits::none()).unwrap();
        assert!(compare(trim(&product), trim(a)) != Ordering::Greater, "{n} digits");
        let mut rest = vec![0; 2 * n];
        subtract(&mut rest, a, &product);
        assert_eq!(is_over, !trim(&rest).is_empty(), "{n} digits");
        let mut twice = vec![0; n + 1];
        twice[n] = add_multiple(&mut twice[..n], &root, 2);
        assert!(compare(trim(&rest), trim(&twice)) != Ordering::Greater, "{n} digits");
    }

    #[test]
    fn roots_are_rounded_down() {
        let mut random = Random::new(1);
        for n in [1, 2, 3, 4, 5, 7, 8, 9, 31, 64, 100, 161] {
            for i in 0..60 {
                let mut a = random.digits(2 * n, i % 3);
                a[2 * n - 1] |= 1 << (62 + i % 2);
                check(&a);
                // Squares, and the numbers beside them.
                let mut root = random.digits(n, i % 3);
                root[n - 1] |= 1 << 63;
                square(&mut a, &root, &Limits::none()).unwrap();
                check(&a);
                add_one(&mut a);
                check(&a);
                subtract_one(&mut a);
                subtract_one(&mut a);
                if a[2 * n - 1] >> 62 != 0 {
                    check(&a);
                }
            }
        }
    }
}
