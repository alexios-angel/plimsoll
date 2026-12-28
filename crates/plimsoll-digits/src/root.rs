//! Square roots of long numbers.
//!
//! The method is Zimmermann, "Karatsuba Square Root", INRIA research report 3805, 1999. The code follows
//! mpn_dc_sqrtrem in GMP 6.3.0, mpn/generic/sqrtrem.c, translated to Rust, with other names:
//!
//! Copyright 1999-2002, 2004, 2005, 2008, 2010, 2012, 2015, 2017 Free Software Foundation, Inc.
//! LGPL-3.0-or-later. Contributed to the GNU project by Paul Zimmermann (most code), Torbjorn Granlund
//! and Marco Bodrato.

use crate::add_multiple;
use crate::basic::{
    add_one, add_to, compare_same, shift_left_in, shift_right, subtract_from, subtract_one, trim,
};
use crate::divide::{divide_normalized, quotient_high};
use crate::fixed::root_of_pair;
use crate::multiply::{multiply, square, subtract_product};
use crate::switch::ROOT_NEWTON;
use plimsoll_base::{Limits, Result};

/// The square root of `a`, rounded down, for an `a` of an even number of digits, one of whose two highest
/// bits is set. `root` has half as many digits. The digits of `a` are used up. Says whether something is left over.
///
/// ```
/// use plimsoll_base::Limits;
/// let mut root = [0];
/// let is_over = plimsoll_digits::square_root(&mut root, &mut [5, 1 << 62], &Limits::none()).unwrap();
/// assert_eq!((root, is_over), ([1 << 63], true));
/// ```
pub fn square_root(root: &mut [u64], a: &mut [u64], limits: &Limits) -> Result<bool> {
    let carry = root_and_rest(root, a, limits)?;
    Ok(carry || !trim(&a[..root.len()]).is_empty())
}

/// Leaves `a - root^2` in the lower half of `a`, and gives its highest bit, for which there is no room
/// there. What is left is at most twice the root.
fn root_and_rest(root: &mut [u64], a: &mut [u64], limits: &Limits) -> Result<bool> {
    let n = root.len();
    if n == 1 {
        let left;
        (root[0], left) = root_of_pair(a[1], a[0]);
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
    let mut high = u64::from(is_over);
    if compare_same(&a[2 * low..low + n], upper).is_ge() {
        subtract_from(&mut a[2 * low..low + n], upper);
        high += 1;
    }
    // What was left is at most twice the upper part, whose highest bit is set. So now it is smaller than that part, as
    // the division needs.
    divide_normalized(lower, &mut a[low..low + n], upper, limits)?;
    let mut balance = 0i64;
    if lower[0] & 1 == 1 {
        balance = i64::from(add_to(&mut a[low..n], upper));
    }
    shift_right(lower, 1);
    lower[low - 1] |= high << 63;
    high >>= 1;
    // Now subtract the square of the lower part. If it is B^low itself, `high` is 1 and the rest is 0.
    let (a, used) = a.split_at_mut(n);
    square(&mut used[..2 * low], lower, limits)?;
    let mut borrow = high + u64::from(subtract_from(&mut a[..2 * low], &used[..2 * low]));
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

/// The square root of `a`, as `root.len()` digits, for an `a` like that of [`square_root`]. It takes less time, but
/// is only nearly right: **the true root is larger, by less than 6.** The digits of `a` are used up.
///
/// The upper part s of the root, which has more than half of its digits, is exact, and leaves r. With l digits to go,
/// a is s^2 * B^2l + N, where N is r with the next digits of a. The root is s * B^l + x, so x * (2 * s * B^l + x) = N.
/// The quotient y = N / (2 * s * B^l) is larger than x by x^2 / (2 * s * B^l), which is at most 1, because s has at
/// least as many digits as x, and its highest bit is set. [`quotient_high`] finds a q with q - 1 < y < q + 2, where
/// using only l + 1 digits of s and l digits less of N adds less than 4 / B. So q - 2.1 < x < q + 2, and q - 3 is
/// too small by less than 5.
///
/// ```
/// use plimsoll_base::Limits;
/// let mut root = [0; 3];
/// plimsoll_digits::root_high(&mut root, &mut [0, 0, 0, 0, 0, 1 << 62], &Limits::none()).unwrap();
/// assert_eq!(root, [u64::MAX - 2, u64::MAX, (1 << 63) - 1]);
/// ```
pub fn root_high(root: &mut [u64], a: &mut [u64], limits: &Limits) -> Result<()> {
    let n = root.len();
    let low = (n - 1) / 2;
    let (lower, upper) = root.split_at_mut(low);
    let is_over = root_and_rest(upper, &mut a[2 * low..], limits)?;
    if low > 0 {
        // Half of N, with the digits that the divisor's length asks for.
        let rest = &mut a[n - low - 1..n + low];
        shift_right(rest, 1);
        rest[2 * low] |= u64::from(is_over) << 63;
        quotient_high(lower, rest, &upper[n - 2 * low - 1..], limits)?;
    }
    subtract_from(root, &[3]);
    Ok(())
}

/// `1 / 2r` for the root r of `a`, where both have their point before the first digit, and `a` is from 1/4 to 1.
/// `a` has two digits more than twice as many as `out`, and is used up. As in [`quotient_high`], **the true result
/// is larger than `out` - 1 and smaller than `out` + 2.** If it is 1, `out` is the largest number below.
///
/// ```
/// use plimsoll_base::Limits;
/// let mut out = [0];
/// plimsoll_digits::inverse_root_high(&mut out, &mut [0, 0, 0, 1 << 62], &Limits::none()).unwrap();
/// assert_eq!(out, [u64::MAX]); // The root is 1/2.
/// ```
pub fn inverse_root_high(out: &mut [u64], a: &mut [u64], limits: &Limits) -> Result<()> {
    let n = out.len();
    if n >= ROOT_NEWTON {
        return newton_step(out, a, limits);
    }
    let mut root = limits.zeros(n + 1)?;
    root_high(&mut root, a, limits)?;
    // The true root is at least 1/2, so this is never too large.
    if root[n] >> 63 == 0 {
        root.fill(0);
        root[n] = 1 << 63;
    }
    // The root was too small by less than 6 units, which is 12 / B^(n + 1) of its size. So the quotient of a half is
    // too large by less than 12 / B units, and the bound of `quotient_high` has room for that: it comes from whole
    // numbers and errors of at most 2 * n / B.
    let half = &mut a[1..];
    half.fill(0);
    half[2 * n] = 1 << 63;
    quotient_high(out, half, &root, limits)
}

/// Doubles the number of digits. Let t be the true result, and w = t * (1 - d) one with h digits. Then
/// e = 1 - 4 * a * w^2 is 2 * d - d^2, and w + w * e / 2 is t * (1 - 3/2 * d^2 + d^3 / 2).
///
/// With h = n / 2 + 2 and d below 7 / B^h, this is too small by less than 74 / B^3 units of n digits. Cutting off a
/// makes e larger by up to 4 / B^(n + 2), and cutting off e makes it smaller by as much. Both change the result by
/// less than 3 / B^2 units. The last product is rounded down, which makes it smaller by less than one unit.
fn newton_step(out: &mut [u64], a: &[u64], limits: &Limits) -> Result<()> {
    let n = out.len();
    let h = n / 2 + 2;
    let mut w = limits.zeros(h)?;
    let top = &a[a.len() - 2 * h - 2..];
    let mut upper = limits.list(top.len())?;
    upper.extend_from_slice(top);
    inverse_root_high(&mut w, &mut upper, limits)?;
    drop(upper);
    // Now it is never too large, and too small by less than 3 units, which is 6 / B^h of its size.
    subtract_one(&mut w);
    let mut power = limits.zeros(2 * h)?;
    square(&mut power, &w, limits)?;
    // The product with a is (1 - e) / 4, so this leaves e / 4, whose first h - 1 digits are 0. Only those with a weight
    // of at least B^-(n + 2) count.
    let mut error = limits.zeros(2 * h + n + 2)?;
    error[2 * h + n + 1] = 1 << 62;
    subtract_product(&mut error, (&power, &a[a.len() - n - 2..]), h + n + 3, limits)?;
    let error = &error[2 * h..h + n + 3];
    // The change is w * e / 2, which is twice the product of w and e / 4.
    let mut change = limits.zeros(n + 3)?;
    multiply(&mut change, error, &w, limits)?;
    shift_left_in(&mut change, 0, 1);
    out[..n - h].fill(0);
    out[n - h..].copy_from_slice(&w);
    if add_to(out, &change[h + 2..]) {
        out.fill(u64::MAX);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::basic::{compare, subtract};
    use crate::divide::divide;
    use plimsoll_base::Random;
    use std::cmp::Ordering;

    /// The product of the result and twice the root, with one unit more or less, is on both sides of 1.
    fn check_inverse(a: &[u64]) {
        let n = a.len() / 2 - 1;
        let mut out = vec![0; n];
        inverse_root_high(&mut out, &mut a.to_vec(), &Limits::none()).unwrap();
        // out <= t + 1 means that 4 * a * (out - 1)^2 is at most 1. The other side is 4 * a * (out + 2)^2 > 1.
        let compare_with_one = |x: &[u64]| {
            let (mut power, mut product) = (vec![0; 2 * n + 2], vec![0; 4 * n + 4]);
            square(&mut power, x, &Limits::none()).unwrap();
            multiply(&mut product, &power, a, &Limits::none()).unwrap();
            let mut quarter = vec![0; 4 * n + 4];
            quarter[4 * n + 1] = 1 << 62;
            compare_same(&product, &quarter)
        };
        let (mut below, mut above) = (out.clone(), out);
        below.push(0);
        above.push(0);
        subtract_one(&mut below);
        add_to(&mut above, &[2]);
        assert!(compare_with_one(&below).is_le(), "{n} digits: too large");
        assert!(compare_with_one(&above).is_gt(), "{n} digits: too small");
    }

    #[test]
    fn inverse_roots_stay_within_their_bound() {
        let mut random = Random::new(3);
        for i in 0..1_500 {
            let n = 1 + i % 20 + if i % 100 == 0 { 1_990 + i / 10 } else { 0 };
            let mut a = random.digits(2 * n + 2, i % 3);
            a[2 * n + 1] |= 1 << (62 + i / 3 % 2);
            check_inverse(&a);
        }
    }

    /// The first half of the digits is a little larger than the result here, unless it is made smaller.
    #[test]
    fn inverse_roots_just_below_a_short_number() {
        let mut random = Random::new(4);
        for n in [300, 457, 1_000] {
            let h = n / 2 + 2;
            let (mut short, mut power) = (random.digits(h, 0), vec![0; 2 * h]);
            short[h - 1] |= 1 << 63;
            square(&mut power, &short, &Limits::none()).unwrap();
            // The first number above 1 / 4w^2 for this short number w, with only as many digits as the next step uses.
            let mut quarter = vec![0; 2 * h + n + 2];
            quarter[2 * h + n + 1] = 1 << 62;
            let (mut a, mut rest) = (vec![0; 2 * n + 3], vec![0; quarter.len() + 1]);
            divide(&mut a[n..], &mut rest, &quarter, &power, &Limits::none()).unwrap();
            add_one(&mut a[n..]);
            check_inverse(&a[..2 * n + 2]);
        }
    }

    #[test]
    fn short_roots_stay_within_their_bound() {
        let mut random = Random::new(2);
        let mut errors = [0; 6];
        for i in 0..20_000 {
            let n = 1 + i % 30 + if i % 100 == 0 { [230, 500][i / 100 % 2] } else { 0 };
            let mut a = random.digits(2 * n, i % 3);
            if i % 4 == 0 {
                let mut root = random.digits(n, i / 4 % 3);
                root[n - 1] |= 1 << 63;
                square(&mut a, &root, &Limits::none()).unwrap();
            }
            a[2 * n - 1] |= 1 << (62 + i / 3 % 2);
            let (mut root, mut exact) = (vec![0; n], vec![0; n]);
            root_high(&mut root, &mut a.clone(), &Limits::none()).unwrap();
            square_root(&mut exact, &mut a, &Limits::none()).unwrap();
            // The exact root was rounded down, so its difference can be 5 at most.
            assert!(!subtract_from(&mut exact, &root), "{n} digits: too large");
            assert!(trim(&exact[1..]).is_empty() && exact[0] < 6, "{n} digits: {exact:?}");
            errors[exact[0] as usize] += 1;
        }
        assert!(errors[2] > 0 && errors[3] > 0, "{errors:?}");
    }
    /// Checks root^2 <= a < (root + 1)^2.
    fn check(a: &[u64]) {
        let n = a.len() / 2;
        let mut root = vec![7; n];
        let is_over = square_root(&mut root, &mut a.to_vec(), &Limits::none()).unwrap();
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
