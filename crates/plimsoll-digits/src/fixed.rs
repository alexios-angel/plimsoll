//! Quotients and square roots of one to four digits, for lengths that the compiler knows.
//!
//! The first guess for a digit comes from a table, from doubles, or from a division of 128-bit numbers. Whole numbers
//! check it and put it right, so every machine gives the same digits. In the comments, B is 2^64.

use crate::divide::TopTwo;

/// How many bits of a digit come from the first guess, and how many are left for the second one.
const FIRST: f64 = (1u64 << 50) as f64;
const LEFT: u32 = 14;

/// `out = a - b - borrow`. The new borrow comes back.
///
/// This stays on its own. As part of a caller that also moves digits, the compiler would mix the two, and lose the
/// chain of borrows that takes one instruction per digit.
///
/// ```
/// let mut out = [0; 2];
/// assert!(!plimsoll_digits::subtract_fixed(&mut out, &[0, 3], &[1, 1], false));
/// assert_eq!(out, [u64::MAX, 1]);
/// ```
#[inline(never)]
pub fn subtract_fixed<const N: usize>(
    out: &mut [u64; N],
    a: &[u64; N],
    b: &[u64; N],
    mut borrow: bool,
) -> bool {
    for i in 0..N {
        (out[i], borrow) = a[i].borrowing_sub(b[i], borrow);
    }
    borrow
}

/// Divides `high * B + low` by a `divisor` whose highest bit is set, for a `high` below the divisor.
///
/// ```
/// assert_eq!(plimsoll_digits::divide_pair(1, 5, 1 << 63), (2, 5));
/// ```
#[inline(always)]
pub fn divide_pair(high: u64, low: u64, divisor: u64) -> (u64, u64) {
    if cfg!(target_arch = "x86_64") {
        // The compiler calls its library here, which divides with one instruction. That takes a third of the time of
        // the other way.
        let (number, divisor) = (pair(high, low), u128::from(divisor));
        return ((number / divisor) as u64, (number % divisor) as u64);
    }
    divide_by_doubles(high, low, divisor)
}

/// The same for processors that can't divide two digits by one.
#[inline(always)]
fn divide_by_doubles(high: u64, low: u64, divisor: u64) -> (u64, u64) {
    let number = pair(high, low);
    // About 2 / divisor. Signed words, because old processors can't convert others in one step.
    let inverse = 1.0 / to_double(divisor >> 1);
    // The quotient as a fraction of B is wrong by at most 2^-50.9: `high` was rounded by less than 2^-53 of the
    // divisor, and so were the divisor, its inverse and the product. `low` adds less than 2^-63. In units of
    // 2^-50 that is 0.54, and rounding down adds up to 1. So with 1 less, the true quotient is larger by
    // 0.46 to 2.54 units, or by at most 2.54 if the guess is 0.
    let first = ((to_double(high >> 1) * inverse * FIRST) as i64 - 1).max(0) as u64;
    let left = number - u128::from(first << LEFT) * u128::from(divisor);
    // This is below 2.54 * 2^14 * B < 2^79.4, so 17 bits less fit into a signed word. The quotient is
    // below 2^15.4, and wrong by less than 2^-33.
    let second = (to_double((left >> 17) as u64) * inverse * 65536.0) as i64 as u64;
    // So `second` is right, or wrong by 1 to one side.
    let mut quotient = (first << LEFT).wrapping_add(second);
    let mut rest = left.wrapping_sub(u128::from(second) * u128::from(divisor)) as i128;
    if rest < 0 {
        quotient = quotient.wrapping_sub(1);
        rest += i128::from(divisor);
    }
    if rest >= i128::from(divisor) {
        quotient = quotient.wrapping_add(1);
        rest -= i128::from(divisor);
    }
    (quotient, rest as u64)
}

/// A word below 2^63 as a double.
#[inline(always)]
fn to_double(x: u64) -> f64 {
    x as i64 as f64
}

/// Divides `rest * B^N` by a divisor whose highest bit is set, for a `rest` below the divisor. Gives the
/// quotient, and one more digit that rounds like all those that follow: it is 0, below a half, a half or
/// more, just as they are.
///
/// ```
/// assert_eq!(plimsoll_digits::divide_fixed([1 << 62], &[1 << 63]), ([1 << 63], 0));
/// ```
#[inline(always)]
pub fn divide_fixed<const N: usize>(mut rest: [u64; N], divisor: &[u64; N]) -> ([u64; N], u64) {
    let mut quotient = [0; N];
    if N == 1 {
        (quotient[0], rest[0]) = divide_pair(rest[0], 0, divisor[0]);
    } else if N == 2 {
        let top = TopTwo::new(divisor[1], divisor[0]);
        let mut left = pair(rest[1], rest[0]);
        for digit in quotient.iter_mut().rev() {
            (*digit, left) = top.divide(left, 0);
        }
        (rest[0], rest[1]) = (left as u64, (left >> 64) as u64);
    } else {
        let top = TopTwo::new(divisor[N - 1], divisor[N - 2]);
        for digit in quotient.iter_mut().rev() {
            *digit = next_digit(&mut rest, divisor, &top);
        }
    }
    (quotient, following(&rest, false, divisor, true))
}

/// The quotient of [`divide_fixed`] in less time, but only nearly right: the true one is larger by less than
/// 22. There is one for two digits only, because the exact way is as fast for others.
///
/// This follows mpfr_div2_approx in MPFR 4.2.2, src/div.c, translated to Rust, with a bound of its own. Copyright
/// 1999, 2001-2025 Free Software Foundation, Inc. LGPL-3.0-or-later. Contributed by the Pascaline and Caramba
/// projects, INRIA.
///
/// ```
/// let [low, high] = plimsoll_digits::quotient_below([0, 1 << 62], &[0, 1 << 63]).unwrap();
/// let quotient = u128::from(high) << 64 | u128::from(low);
/// assert!((1 << 127) - quotient < 22);
/// ```
#[inline(always)]
pub fn quotient_below<const N: usize>(rest: [u64; N], divisor: &[u64; N]) -> Option<[u64; N]> {
    if N != 2 {
        return None;
    }
    let (a1, a0, d1, d0) = (rest[1], rest[0], divisor[1], divisor[0]);
    // B + v is B^2 / (d1 + 1), rounded down, so it is below B^3 / d.
    let above = d1.wrapping_add(1);
    let v = if above == 0 { 0 } else { divide_pair(!above, u64::MAX, above).0 };
    let part = |x: u64| (u128::from(x) * u128::from(v)) >> 64;
    // This digit is too small by less than 6: up to 2 for leaving out a0, 2 for the 1 in d1 + 1, and 2 for the
    // rounding of v and of the product.
    let first = a1 + part(a1) as u64;
    // So less than 6 * d is left. Those are three digits, and the lowest one isn't needed.
    let (low, high) = (u128::from(first) * u128::from(d0), u128::from(first) * u128::from(d1));
    let borrow = low as u64 != 0;
    let left = pair(a1, a0).wrapping_sub(high).wrapping_sub((low >> 64) + u128::from(borrow));
    let (r2, r1) = ((left >> 64) as u64, left as u64);
    // The same for what is left. The lowest digit counts for up to 2, the 1 in d1 + 1 for 6 * 2, the rounding of
    // v for 6, and that of the product for 1.
    let second = left + u128::from(r2) * u128::from(v) + part(r1);
    let sum = (u128::from(first) << 64) + second;
    let mut digits = [0; N];
    [digits[0], digits[1]] = [sum as u64, (sum >> 64) as u64];
    Some(digits)
}

/// The root of [`root_fixed`] in less time, but only nearly right: the true one is larger by less than 33. There
/// is one for one or two digits only. `below` is at most 2^63.
///
/// ```
/// let [root] = plimsoll_digits::root_below(&[1 << 62], 0).unwrap();
/// assert!((1 << 63) - root < 33);
/// ```
#[inline(always)]
pub fn root_below<const N: usize>(high: &[u64; N], below: u64) -> Option<[u64; N]> {
    debug_assert!(below <= 1 << 63);
    let mut digits = [0; N];
    if N == 1 {
        digits[0] = root_of_digit(high[0]);
        return (below == 0).then_some(digits);
    }
    // The few numbers at the very end of the range are left to the exact way.
    if N != 2 || high[1] > ALMOST_ALL {
        return None;
    }
    let sum = root_of_two(high[1], high[0])?;
    [digits[0], digits[1]] = [sum as u64, (sum >> 64) as u64];
    Some(digits)
}

/// The square root of a number n of two digits, times B.
///
/// This follows mpfr_sqrt2_approx in MPFR 4.2.2, src/sqrt.c, translated to Rust, but finds the first digit without
/// branches. Copyright 1999-2025 Free Software Foundation, Inc. LGPL-3.0-or-later. Contributed by the Pascaline and
/// Caramba projects, INRIA.
#[inline(always)]
fn root_of_two(high: u64, low: u64) -> Option<u128> {
    let x = inverse_root_digit(high);
    let times_x = |y: u64| (u128::from(x) * u128::from(y)) >> 64;
    // The root of high * B is R = high * (B + x) / B. The error of x and the rounding make this too small by less than
    // 26, and `low` adds less than 1 to the root. So a part from 0 to 27 is missing.
    let first = high + times_x(high) as u64;
    let left = pair(high, low) - u128::from(first) * u128::from(first);
    // Whole units of that part: left / 2R, from the highest bits of both. Less than 1.23 is missing afterwards, since
    // cutting x to 8 bits takes away up to 27 / 128, and cutting off `left` 1 / 128.
    let more = ((left >> 57) as u64 * (x >> 57 | 128)) >> 15;
    let root = first + more;
    let left = left.wrapping_sub(u128::from(more) * (u128::from(first) + u128::from(root)));
    // Rarely, this has one bit too many. It also has if there was a unit too much, because it is below zero then.
    let half = u64::try_from(left >> 1).ok()?;
    // What is missing now is t = left / (2 * root + t). In units of 1 / B, half * (B + x) / B is
    //
    // - too small by less than 25 for x, 1 for the rounding, 1 for the bit that `half` has lost, and 1/2 for what the
    //   number has below its second digit;
    // - too small by less than 3.03, because R stands for the root. The two differ by less than 1.23 if the root is
    //   smaller, which counts t * B / R times. That is at most 1.23 * 2;
    // - too large by at most t^2 = 1.52 for leaving out t in the divisor. If the root is larger than R by a, that makes
    //   up to 2 * a * t more, but then t is below 1 - a, and both together are below 1.
    //
    // So with 2 less, it is too small by more than 0 and by less than 33.
    Some(pair(root, 0) + u128::from(half) + times_x(half) - 2)
}

/// One step of a long division: divides `rest * B`, and leaves the remainder.
#[inline(always)]
fn next_digit<const N: usize>(rest: &mut [u64; N], divisor: &[u64; N], top: &TopTwo) -> u64 {
    let high = pair(rest[N - 1], rest[N - 2]);
    // With only two digits of the divisor, the guess is right or too large by 1.
    let mut guess = if high >= top.value { u64::MAX } else { top.divide(high, rest[N - 3]).0 };
    let highest = rest[N - 1];
    let (mut carry, mut borrow) = (0, false);
    let mut below = 0;
    for i in 0..N {
        let (product, over) = divisor[i].carrying_mul(guess, carry);
        carry = over;
        let digit = std::mem::replace(&mut below, rest[i]);
        (rest[i], borrow) = digit.borrowing_sub(product, borrow);
    }
    if u128::from(highest) < u128::from(carry) + u128::from(borrow) {
        guess -= 1;
        let mut carry = false;
        for i in 0..N {
            (rest[i], carry) = rest[i].carrying_add(divisor[i], carry);
        }
    }
    guess
}

/// The square root of `high * B^N + below * B^(N - 1)`, rounded down, for a `high` with one of its two highest
/// bits set. The second number is a digit that rounds like all those that follow.
///
/// ```
/// assert_eq!(plimsoll_digits::root_fixed(&[1 << 62], 0), ([1 << 63], 0));
/// ```
#[inline(always)]
pub fn root_fixed<const N: usize>(high: &[u64; N], below: u64) -> ([u64; N], u64) {
    let digit = |i: usize| match i {
        _ if i >= N => high[i - N],
        _ if i + 1 == N => below,
        _ => 0,
    };
    let (one, left) = root_of_pair(high[N - 1], digit(2 * N - 2));
    let mut root = [0; N];
    let mut rest = [0; N];
    if N == 1 {
        (root[0], rest[0]) = (one, left as u64);
        return (root, following(&rest, left >> 64 != 0, &root, false));
    }
    let (two, left, mut is_over) = second_digit(one, left, digit(2 * N - 3), digit(2 * N - 4));
    [root[0], root[1]] = [two as u64, (two >> 64) as u64];
    [rest[0], rest[1]] = [left as u64, (left >> 64) as u64];
    if N > 2 {
        let top = TopTwo::new(root[1], root[0]);
        for k in 2..N {
            let next = [digit(2 * (N - k) - 2), digit(2 * (N - k) - 1)];
            is_over = next_root_digit(&mut root, &mut rest, is_over, k, next, &top);
        }
    }
    (root, following(&rest, is_over, &root, false))
}

/// sqrt(2^30 / (i + 1)) for every i from 256 on, rounded down, and the same to the third power. The first quarter
/// is empty, so the highest 10 bits of a number are always a valid index.
static INVERSE_ROOTS: [(u64, u64); 1024] = {
    let mut table = [(0, 0); 1024];
    let mut i = 256;
    while i < 1024 {
        let root = ((1u64 << 30) / (i as u64 + 1)).isqrt();
        table[i] = (root, root * root * root);
        i += 1;
    }
    table
};

/// 2^53 / sqrt(d) for a `d` from 2^62 on, too small by less than 2^-16.5 of its size. The second number is d / 2^27,
/// rounded up.
///
/// This function, the next one, `inverse_root_digit` and `root_of_digit` follow MPFR 4.2.2, src/invsqrt_limb.h,
/// translated to Rust, with other names and bounds of their own. Copyright 2017-2025 Free Software Foundation, Inc.
/// LGPL-3.0-or-later. Contributed by the Pascaline and Caramba projects, INRIA.
#[inline(always)]
fn coarse_inverse_root(d: u64) -> (u64, u64) {
    // v is below 2^42 / sqrt(d) by at most 2^-8.6 of its size, which the test looks at for all entries.
    let (v, cube) = INVERSE_ROOTS[(d >> 54) as usize];
    let short = 1 + (d >> 27);
    // One step of Newton's method, v + v * e / 2 with e = 1 - v^2 * d / 2^84. It leaves 3/2 of the square of
    // the relative error, or 2^-16.6. `short` adds 2^-36, and rounding down 2^-21. All of them make it smaller.
    // The difference is v * e * 2^57 < 2^61, so it doesn't matter that its terms have more than 64 bits.
    let change = (v << 57).wrapping_sub(cube.wrapping_mul(short));
    let better = (v << 11) + (change >> 47);
    (better, short)
}

/// 2^63 / sqrt(d) for a `d` from 2^62 on, too small by less than 1.1 + 2^-32 of its size.
#[inline(always)]
fn inverse_root(d: u64) -> u64 {
    let (v, short) = coarse_inverse_root(d);
    // Another step. Here e = 1 - v^2 * d / 2^106 is from 0 to 2^-15, so e * 2^79 is known from its lowest 64
    // bits. The step leaves 3/2 * 2^-33. `short` is too large by up to 1, which costs v^3 / 2^70 < 0.1.
    let error = (v * v).wrapping_mul(short).wrapping_neg();
    (v << 10) + (((u128::from(v) * u128::from(error)) >> 64) as u64 >> 6)
}

/// Up to here, 2^96 / sqrt(d) is at least B + 25.
const ALMOST_ALL: u64 = u64::MAX - 63;

/// 2^96 / sqrt(d) - B for a `d` from 2^62 to `ALMOST_ALL`, too small by less than 25. This is MPFR's
/// __gmpfr_invsqrt_limb_approx.
#[inline(always)]
fn inverse_root_digit(d: u64) -> u64 {
    // This is V = 2^63 / sqrt(d), too small by a part p of its size, which is below 2^-32 + 1.1 / V.
    let v = inverse_root(d);
    // The third step. e = 1 - v^2 * d / 2^126 is less than 2 * p. `error` is that in units of 2^-61, too small by up to
    // 1, which counts for v / 2^29 < 8. v * error is below 2^64: it is at most 2^62 * V * p < 2^62 + 1.1 * 2^62.
    let product = ((u128::from(v * v) * u128::from(d)) >> 64) as u64;
    let error = (1 << 61) - (product + 2) / 2;
    // The step leaves 3/2 * p^2 of the size, which is below 15.4 for V = 2^31, and less for others. The rounding
    // adds 1.
    (v << 33).wrapping_add((v * error) >> 29)
}

/// The square root of `high * B`, too small by less than 30, for a `high` from 2^62 on. This is MPFR's
/// __gmpfr_sqrt_limb_approx without the corrections after the product.
#[inline(always)]
fn root_of_digit(high: u64) -> u64 {
    let x = inverse_root(high);
    // First y = sqrt(high), which is s * 2^32 for an s from 1/2 to 1. It is too small by less than s for the relative
    // error of x, 2.2 * s^2 for its 1.1, 1 / (2 * s) for the bits cut off from `high`, and 1 for the rounding. This d
    // is below 3.1 at s = 1/2, and grows to less than 4.7 at s = 1.
    let y = (x * (high >> 31)) >> 32;
    let left = high - y * y;
    // Then y * 2^32 + left * x / 2^32. This is too small by d^2 / (2 * s), which is a convex function of s and so
    // largest at one of the ends: 9.7 or 11.1. The relative error of x adds d * 2^32 times itself. That is at most
    // (1 + 2.2) * 4.7 = 15.1. The rounding adds 1.
    (y << 32) + ((u128::from(x) * u128::from(left)) >> 32) as u64
}

/// The square root of two digits, which may be too small by 1, or very rarely too large by 1, and what is left
/// of them.
#[inline(always)]
fn guess_root(high: u64, low: u64) -> (u128, i128) {
    let number = pair(high, low);
    // The root is 2^33 * sqrt(high / 4). Take it in units of 2^11. The conversion and the root are wrong by less
    // than 2^-53 of their size, which is 1.5 units, and rounding down adds up to 1. So with 2 less, the true
    // root is larger by 0.5 to 4.5 units.
    let first = (to_double(high >> 2).sqrt() * 4194304.0) as i64 as u64 - 2;
    let upper = u128::from(first << 11);
    let left = number - upper * upper;
    // `left` is below 2^78.2. Divided by 2 * upper, it is the missing part t plus t^2 / (2 * upper), and that
    // is less than 2^-38. The quotient is below 2^13.2, so the inverse makes it too small by less than 0.15, and
    // cutting off 47 bits of `left` by less than 2^-17.
    let second = u128::from(((left >> 47) as u64 * coarse_inverse_root(high).0) >> 39);
    let rest = left.wrapping_sub(second * (2 * upper + second)) as i128;
    (upper + second, rest)
}

/// The square root of two digits, and what is left. That is at most twice the root.
#[inline(always)]
pub(crate) fn root_of_pair(high: u64, low: u64) -> (u64, u128) {
    let (root, mut rest) = guess_root(high, low);
    let mut root = root as i128;
    if rest < 0 {
        root -= 1;
        rest += 2 * root + 1;
    }
    if rest > 2 * root {
        rest -= 2 * root + 1;
        root += 1;
    }
    (root as u64, rest as u128)
}

/// Goes from a root of one digit to one of two, when the number has the next digits `a1` and `a0`. Gives the
/// root, what is left, and whether that has one more bit at the top.
///
/// This is one step of Zimmermann, "Karatsuba Square Root", INRIA research report 3805, 1999.
#[inline(always)]
fn second_digit(root: u64, left: u128, a1: u64, a0: u64) -> (u128, u128, bool) {
    // Divide left * B + a1 by the root first, and halve the quotient. `left` is at most twice the root.
    let (mut high, mut over) = (left, 0u128);
    while high >= u128::from(root) {
        high -= u128::from(root);
        over += 1;
    }
    let (quotient, _) = divide_pair(high as u64, a1, root);
    let digit = ((over << 64 | u128::from(quotient)) >> 1).min(u128::from(u64::MAX));
    // Less than 4 * root is left, so what goes over 128 bits on the way doesn't matter.
    let twice = (2 * u128::from(root)).wrapping_mul(digit);
    let left = (left << 64 | u128::from(a1)).wrapping_sub(twice);
    let (mut rest, borrow) = (left << 64 | u128::from(a0)).overflowing_sub(digit * digit);
    let mut top = (left >> 64) as i64 - i64::from(borrow);
    let mut root = u128::from(root) << 64 | digit;
    // The square of the digit was left out of the division. That can make the digit too large by 1.
    while top < 0 {
        root -= 1;
        let (sum, carry) = rest.overflowing_add(root << 1 | 1);
        rest = sum;
        top += (root >> 127) as i64 + i64::from(carry);
    }
    (root, rest, top != 0)
}

/// Goes from a root of k digits to one of k + 1, like [`second_digit`]. `next` has the next two digits of the
/// number, the lower one first. The digits of `root` and `rest` above the first k are not used yet.
#[inline(always)]
fn next_root_digit<const N: usize>(
    root: &mut [u64; N],
    rest: &mut [u64; N],
    is_over: bool,
    k: usize,
    next: [u64; 2],
    top: &TopTwo,
) -> bool {
    // Half of what is left, divided by the root. Two digits of the root give a guess that is right or too
    // large by 1, and leaving out the square of the digit can add another 1.
    let high = u128::from(is_over) << 127 | pair(rest[k - 1], rest[k - 2]) >> 1;
    let below = if k > 2 { rest[k - 3] } else { next[1] };
    let low = rest[k - 2] << 63 | below >> 1;
    let mut guess = if high >= top.value { u64::MAX } else { top.divide(high, low).0 };
    // The root gets its new digit, and guess * (2 * root * B + guess) goes off. What is left has k + 1 digits,
    // and `above` is what lies over them.
    let mut above = i128::from(rest[k - 1]) + (i128::from(is_over) << 64);
    for i in (1..=k).rev() {
        root[i] = root[i - 1];
        rest[i] = if i > 1 { rest[i - 2] } else { next[1] };
    }
    (root[0], rest[0]) = (0, next[0]);
    let (mut carry, mut borrow, mut bit) = (0, false, 0);
    for i in 0..=k {
        let twice = if i == 0 { guess } else { root[i] << 1 | bit };
        bit = if i == 0 { 0 } else { root[i] >> 63 };
        let (product, over) = twice.carrying_mul(guess, carry);
        carry = over;
        (rest[i], borrow) = rest[i].borrowing_sub(product, borrow);
    }
    above -= i128::from(carry) + i128::from(borrow) + i128::from(bit) * i128::from(guess);
    while above < 0 {
        // Going down by one gives back twice the new root and 1. If the guess is 0, nothing was too large.
        guess -= 1;
        root[0] = guess;
        let (mut carry, mut bit) = (false, 1);
        for i in 0..=k {
            (rest[i], carry) = rest[i].carrying_add(root[i] << 1 | bit, carry);
            bit = root[i] >> 63;
        }
        above += i128::from(carry) + i128::from(bit);
    }
    root[0] = guess;
    above != 0
}

/// A digit that rounds like the quotient `rest / whole` (or half of it, unless `is_quotient`): it is 0, below a
/// half, a half, or more.
#[inline(always)]
fn following<const N: usize>(
    rest: &[u64; N],
    is_over: bool,
    whole: &[u64; N],
    is_quotient: bool,
) -> u64 {
    // Compare rest * 2 with a divisor, and the rest itself with a root.
    let (mut borrow, mut bit, mut any) = (false, 0, u64::from(is_over));
    let mut is_equal = true;
    for i in 0..N {
        let digit = if is_quotient { rest[i] << 1 | bit } else { rest[i] };
        bit = if is_quotient { rest[i] >> 63 } else { u64::from(is_over) };
        any |= rest[i];
        is_equal &= digit == whole[i];
        (_, borrow) = digit.borrowing_sub(whole[i], borrow);
    }
    let is_half = bit != 0 || !borrow;
    // (root + 1/2)^2 is not a whole number, so if exactly the root is left, that is less than a half.
    let is_middle = is_equal && bit == 0;
    if is_quotient {
        u64::from(is_half) << 63 | u64::from(any != 0 && !is_middle)
    } else {
        u64::from(is_half && !is_middle) << 63 | u64::from(any != 0)
    }
}

#[inline(always)]
fn pair(high: u64, low: u64) -> u128 {
    u128::from(high) << 64 | u128::from(low)
}

#[cfg(test)]
mod tests {
    use super::*;
    use plimsoll_base::{Limits, Random};

    /// Digits that are often at an end of their range.
    fn hard(random: &mut Random, count: usize, i: usize) -> Vec<u64> {
        let mut digits = random.digits(count, i % 3);
        if i.is_multiple_of(5) {
            digits[count - 1] = [1 << 63, u64::MAX, (1 << 63) + 1, u64::MAX - 1][i / 5 % 4];
        }
        digits[count - 1] |= 1 << 63;
        digits
    }

    #[test]
    fn pairs_are_divided_exactly() {
        let mut random = Random::new(3);
        for i in 0..200_000 {
            let divisor = hard(&mut random, 1, i)[0];
            let [mut high, low] = random.digits(2, i % 3)[..] else { panic!() };
            if i.is_multiple_of(7) {
                high = divisor - 1 - (i / 7 % 3) as u64;
            }
            let high = high % divisor;
            let number = pair(high, low);
            let right = (number / u128::from(divisor), number % u128::from(divisor));
            let (quotient, rest) = divide_pair(high, low, divisor);
            assert_eq!((quotient.into(), rest.into()), right, "{high} {low} {divisor}");
            assert_eq!(divide_by_doubles(high, low, divisor), (quotient, rest));
        }
    }

    /// The bound that the comments start from. For one entry, the error is largest for the smallest d.
    #[test]
    fn the_table_of_roots_is_close_enough() {
        for i in 256..1024u64 {
            let (v, cube) = INVERSE_ROOTS[i as usize];
            // v / (2^42 / sqrt(d)) for d = i * 2^54, and at the other end just below 1.
            let ratio = v as f64 * (i as f64).sqrt() / 32768.0;
            assert!(1.0 - ratio < 2f64.powf(-8.6), "{i}");
            assert!(v * v * (i + 1) <= 1 << 30 && cube == v * v * v, "{i}");
        }
    }

    #[test]
    fn inverse_roots_stay_within_their_bounds() {
        let mut random = Random::new(6);
        for i in 0..200_000u64 {
            let near = (256 + i % 768) << 54;
            let offset = random.digits(1, 0)[0] >> 10;
            let d = match i % 3 {
                0 => near,
                1 => near | ((1 << 54) - 1),
                _ => near | offset,
            };
            // x <= 2^63 / sqrt(d) means x^2 * d <= 2^126, and the same with x + 1.1 + 2^-32 * x < x + 3.
            let below = |x: u64, power: u32| {
                let square = u128::from(x) * u128::from(x);
                square.checked_mul(d.into()).is_some_and(|product| product <= 1 << power)
            };
            let x = inverse_root(d);
            assert!(below(x, 126) && !below(x + 3, 126), "{d}");
            let v = coarse_inverse_root(d).0;
            assert!(below(v, 106) && !below(v + (v >> 16) + 1, 106), "{d}");
            check_third_step(d.min(ALMOST_ALL));
        }
    }

    /// Compares with the root of (2^318 - 1) / d, which is 2^63 times as large.
    fn check_third_step(d: u64) {
        let (mut square, mut root) = ([0; 5], [0; 2]);
        crate::divide_digit(&mut square, &[!0, !0, !0, !0, (1 << 62) - 1], d);
        crate::square_root(&mut root, &mut square[..4], &Limits::none()).unwrap();
        let error = (pair(root[1], root[0]) >> 63) - pair(1, inverse_root_digit(d));
        assert!(error < 25, "{d}: {error}");
    }

    /// The digit that rounds like what a general function has left over, from twice the rest and the whole.
    fn expect(rest: &[u64], whole: &[u64], is_root: bool) -> u64 {
        let any = rest.iter().any(|&digit| digit != 0);
        let factor = if is_root { 1 } else { 2 };
        let mut twice = vec![0; rest.len() + 1];
        twice[rest.len()] = crate::multiply_digit(&mut twice[..rest.len()], rest, factor, 0);
        match crate::compare(crate::trim(&twice), crate::trim(whole)) {
            std::cmp::Ordering::Less => any.into(),
            std::cmp::Ordering::Equal if is_root => 1,
            std::cmp::Ordering::Equal => 1 << 63,
            std::cmp::Ordering::Greater => 1 << 63 | 1,
        }
    }

    fn check_quotients<const N: usize>() {
        let mut random = Random::new(4);
        for i in 0..20_000 {
            let divisor = hard(&mut random, N, i);
            let mut number = vec![0; 2 * N];
            number[N..].copy_from_slice(&hard(&mut random, N, i / 3));
            if i.is_multiple_of(4) {
                number[N..].copy_from_slice(&divisor);
                number[N] ^= i as u64 / 4 % 8;
            }
            if crate::compare(&number[N..], &divisor).is_ge() {
                crate::shift_right(&mut number[N..], 1);
            }
            let (mut quotient, mut rest) = (vec![0; N + 1], vec![0; 2 * N + 1]);
            crate::divide(&mut quotient, &mut rest, &number, &divisor, &Limits::none()).unwrap();
            let high = number[N..].try_into().unwrap();
            let (digits, next) = divide_fixed::<N>(high, divisor[..].try_into().unwrap());
            assert_eq!(digits[..], quotient[..N], "{number:?} / {divisor:?}");
            assert_eq!(next, expect(&rest[..N], &divisor, false), "{number:?} / {divisor:?}");
            if let Some(below) = quotient_below::<N>(high, divisor[..].try_into().unwrap()) {
                assert!(above(&digits, &below) < 22, "{number:?} / {divisor:?}");
            }
        }
    }

    /// How much larger the last two digits of the first list are.
    fn above(exact: &[u64], below: &[u64]) -> u128 {
        let last = |x: &[u64]| pair(x.get(1).copied().unwrap_or(0), x[0]);
        last(exact).wrapping_sub(last(below))
    }

    #[test]
    fn short_quotients_agree_with_long_ones() {
        check_quotients::<1>();
        check_quotients::<2>();
        check_quotients::<3>();
        check_quotients::<4>();
    }

    fn check_roots<const N: usize>() {
        let mut random = Random::new(5);
        for i in 0..20_000 {
            let mut high = hard(&mut random, N, i);
            if i.is_multiple_of(4) {
                // The upper half of a square, or a little more.
                let mut square = vec![0; 2 * N];
                crate::square(&mut square, &high, &Limits::none()).unwrap();
                high.copy_from_slice(&square[N..]);
                high[0] = high[0].wrapping_add(i as u64 / 4 % 3);
            } else if i % 4 == 1 {
                crate::shift_right(&mut high, 1);
            }
            let mut number = vec![0; 2 * N];
            number[N..].copy_from_slice(&high);
            number[N - 1] = (i as u64 / 2 % 2) << 63;
            let mut root = vec![0; N];
            crate::square_root(&mut root, &mut number.clone(), &Limits::none()).unwrap();
            let (mut square, mut rest) = (vec![0; 2 * N], vec![0; 2 * N]);
            crate::square(&mut square, &root, &Limits::none()).unwrap();
            crate::subtract(&mut rest, &number, &square);
            let (digits, next) = root_fixed::<N>(high[..].try_into().unwrap(), number[N - 1]);
            assert_eq!(digits[..], root[..], "{high:?}");
            assert_eq!(next, expect(&rest, &root, true), "{high:?}");
            if let Some(below) = root_below::<N>(high[..].try_into().unwrap(), number[N - 1]) {
                assert!(above(&digits, &below) < 33, "{high:?}");
            }
        }
    }

    #[test]
    fn short_roots_agree_with_long_ones() {
        check_roots::<1>();
        check_roots::<2>();
        check_roots::<3>();
        check_roots::<4>();
    }
}
