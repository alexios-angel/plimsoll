//! Sums, differences and shifts of lists of 64-bit digits, the lowest digit first.
//!
//! From Sorrel, crates/sorrel-int/src/digits/mod.rs (Alexios Angel, 2026, LGPL-3.0-or-later).

use std::cmp::Ordering;

/// How many digits are worked on together where vectors help.
const BLOCK: usize = 8;

/// The digits without the zeros at the top.
///
/// ```
/// assert_eq!(plimsoll_digits::trim(&[1, 2, 0, 0]), [1, 2]);
/// ```
#[inline]
pub fn trim(x: &[u64]) -> &[u64] {
    let used = x.iter().rposition(|&digit| digit != 0).map_or(0, |last| last + 1);
    &x[..used]
}

/// Takes the zeros at the top away.
///
/// ```
/// let mut x = vec![1, 2, 0, 0];
/// plimsoll_digits::trim_list(&mut x);
/// assert_eq!(x, [1, 2]);
/// ```
pub fn trim_list(x: &mut Vec<u64>) {
    x.truncate(trim(x).len());
}

/// Compares two numbers without zeros at the top.
///
/// ```
/// assert!(plimsoll_digits::compare(&[0, 1], &[u64::MAX]).is_gt());
/// ```
#[inline]
pub fn compare(a: &[u64], b: &[u64]) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| a.iter().rev().cmp(b.iter().rev()))
}

/// Compares two numbers of the same length.
#[inline]
pub(crate) fn compare_same(a: &[u64], b: &[u64]) -> Ordering {
    a.iter().rev().cmp(b.iter().rev())
}

/// How many bits a number without zeros at the top has.
///
/// ```
/// assert_eq!(plimsoll_digits::bits(&[0, 4]), 67);
/// ```
#[inline]
pub fn bits(x: &[u64]) -> usize {
    x.last().map_or(0, |top| 64 * x.len() - top.leading_zeros() as usize)
}

/// `a + b`, for a `b` that is not longer than `a`. `out` is as long as `a`, and the carry comes back.
///
/// ```
/// let mut sum = [0; 2];
/// assert!(!plimsoll_digits::add(&mut sum, &[u64::MAX, 1], &[1]));
/// assert_eq!(sum, [0, 2]);
/// ```
#[inline]
pub fn add(out: &mut [u64], a: &[u64], b: &[u64]) -> bool {
    let (low, high) = out.split_at_mut(b.len());
    let mut carry = add_all(low, &a[..b.len()], b, false);
    for (out, &a) in high.iter_mut().zip(&a[b.len()..]) {
        (*out, carry) = a.overflowing_add(u64::from(carry));
    }
    carry
}

/// `a - b`, for a `b` that is not longer than `a`. `out` is as long as `a`, and the borrow comes back.
///
/// ```
/// let mut rest = [0; 2];
/// assert!(!plimsoll_digits::subtract(&mut rest, &[0, 2], &[1]));
/// assert_eq!(rest, [u64::MAX, 1]);
/// ```
#[inline]
pub fn subtract(out: &mut [u64], a: &[u64], b: &[u64]) -> bool {
    let (low, high) = out.split_at_mut(b.len());
    let mut borrow = subtract_all(low, &a[..b.len()], b, false);
    for (out, &a) in high.iter_mut().zip(&a[b.len()..]) {
        (*out, borrow) = a.overflowing_sub(u64::from(borrow));
    }
    borrow
}

/// `sum += b`, for a `b` that is not longer than `sum`.
///
/// ```
/// let mut sum = [u64::MAX; 2];
/// assert!(plimsoll_digits::add_to(&mut sum, &[1]));
/// assert_eq!(sum, [0, 0]);
/// ```
#[inline]
pub fn add_to(sum: &mut [u64], b: &[u64]) -> bool {
    let (low, high) = sum.split_at_mut(b.len());
    let mut carry = false;
    // In blocks of known length, the carry can stay in the processor's flag.
    let ((sums, last), (blocks, rest)) = (low.as_chunks_mut::<8>(), b.as_chunks::<8>());
    for (sum, b) in sums.iter_mut().zip(blocks) {
        for i in 0..8 {
            (sum[i], carry) = sum[i].carrying_add(b[i], carry);
        }
    }
    for (sum, &b) in last.iter_mut().zip(rest) {
        (*sum, carry) = sum.carrying_add(b, carry);
    }
    carry && add_one(high)
}

/// `rest -= b`, for a `b` that is not longer than `rest`.
///
/// ```
/// let mut rest = [0, 1];
/// assert!(!plimsoll_digits::subtract_from(&mut rest, &[1]));
/// assert_eq!(rest, [u64::MAX, 0]);
/// ```
#[inline]
pub fn subtract_from(rest: &mut [u64], b: &[u64]) -> bool {
    let (low, high) = rest.split_at_mut(b.len());
    let mut borrow = false;
    let ((rests, last), (blocks, left)) = (low.as_chunks_mut::<8>(), b.as_chunks::<8>());
    for (rest, b) in rests.iter_mut().zip(blocks) {
        for i in 0..8 {
            (rest[i], borrow) = rest[i].borrowing_sub(b[i], borrow);
        }
    }
    for (rest, &b) in last.iter_mut().zip(left) {
        (*rest, borrow) = rest.borrowing_sub(b, borrow);
    }
    borrow && subtract_one(high)
}

/// Adds one, and says whether there was no room for the carry.
///
/// ```
/// let mut x = [u64::MAX, 4];
/// assert!(!plimsoll_digits::add_one(&mut x));
/// assert_eq!(x, [0, 5]);
/// ```
#[inline]
pub fn add_one(x: &mut [u64]) -> bool {
    for digit in x {
        *digit = digit.wrapping_add(1);
        if *digit != 0 {
            return false;
        }
    }
    true
}

/// Subtracts one, and says whether the number was zero.
///
/// ```
/// let mut x = [0, 5];
/// assert!(!plimsoll_digits::subtract_one(&mut x));
/// assert_eq!(x, [u64::MAX, 4]);
/// ```
#[inline]
pub fn subtract_one(x: &mut [u64]) -> bool {
    for digit in x {
        let was = *digit;
        *digit = was.wrapping_sub(1);
        if was != 0 {
            return false;
        }
    }
    true
}

/// `|a - b|` for lists of the same length, or a `b` that is shorter. Says whether `b` was larger.
pub(crate) fn difference(out: &mut [u64], a: &[u64], b: &[u64]) -> bool {
    let is_less = trim(a).len() < trim(b).len() || compare(trim(a), trim(b)) == Ordering::Less;
    if is_less {
        let used = trim(b).len();
        subtract(&mut out[..used], &b[..used], &a[..used]);
        out[used..].fill(0);
    } else {
        subtract(out, a, b);
    }
    is_less
}

/// `a * digit + carry`. The top digit comes back.
///
/// ```
/// let mut product = [0];
/// assert_eq!(plimsoll_digits::multiply_digit(&mut product, &[1 << 63], 6, 5), 3);
/// assert_eq!(product, [5]);
/// ```
#[inline]
pub fn multiply_digit(out: &mut [u64], a: &[u64], digit: u64, mut carry: u64) -> u64 {
    for (out, &a) in out.iter_mut().zip(a) {
        (*out, carry) = a.carrying_mul(digit, carry);
    }
    carry
}

/// `x *= digit`. The top digit comes back.
#[inline]
pub(crate) fn multiply_in_place(x: &mut [u64], digit: u64) -> u64 {
    let mut carry = 0;
    for x in x {
        (*x, carry) = x.carrying_mul(digit, carry);
    }
    carry
}

/// `sum += a * digit` over the length of `a`. The top digit comes back.
///
/// ```
/// let mut sum = [1, 1];
/// assert_eq!(plimsoll_digits::add_multiple(&mut sum, &[2, 3], 10), 0);
/// assert_eq!(sum, [21, 31]);
/// ```
#[cfg_attr(not(test), allow(dead_code, reason = "some processors have a faster one"))]
#[inline]
pub fn add_multiple(sum: &mut [u64], a: &[u64], digit: u64) -> u64 {
    let mut carry = 0;
    for (sum, &a) in sum.iter_mut().zip(a) {
        (*sum, carry) = a.carrying_mul_add(digit, *sum, carry);
    }
    carry
}

/// `rest -= a * digit` over the length of `a`. What has to be borrowed above comes back.
///
/// ```
/// let mut rest = [21, 31];
/// assert_eq!(plimsoll_digits::subtract_multiple(&mut rest, &[2, 3], 10), 0);
/// assert_eq!(rest, [1, 1]);
/// ```
#[cfg_attr(not(test), allow(dead_code, reason = "some processors have a faster one"))]
#[inline]
pub fn subtract_multiple(rest: &mut [u64], a: &[u64], digit: u64) -> u64 {
    let mut carry = 0;
    for (rest, &a) in rest.iter_mut().zip(a) {
        let (low, high) = a.carrying_mul(digit, carry);
        let borrow;
        (*rest, borrow) = rest.overflowing_sub(low);
        // The product and the carry are at most 2^128 - 2^64, so this can't overflow.
        carry = high + u64::from(borrow);
    }
    carry
}

/// `out += a * (low + high * 2^64)`, where the two digits above `a` are new. `before` is the digit of a longer
/// number below `a`, which counts for the second row only.
#[inline(always)]
pub(crate) fn add_two_rows(out: &mut [u64], a: &[u64], [low, high]: [u64; 2], mut before: u64) {
    let (row, rest) = out.split_at_mut(a.len());
    let (mut one, mut two) = (0u64, 0u64);
    for (out, &a) in row.iter_mut().zip(a) {
        let sum;
        (sum, one) = a.carrying_mul_add(low, *out, one);
        (*out, two) = before.carrying_mul_add(high, sum, two);
        before = a;
    }
    (rest[0], rest[1]) = before.carrying_mul_add(high, one, two);
}

/// `out += a * b`, usually two rows in one pass, which loads and stores half as often. The digits of `out` from
/// `a.len()` on are overwritten, so they have to be 0 or not yet used.
#[cfg_attr(not(test), allow(dead_code, reason = "some processors have a faster one"))]
pub(crate) fn add_rows(out: &mut [u64], a: &[u64], b: &[u64]) {
    let (pairs, last) = b.as_chunks::<2>();
    for (i, &digits) in pairs.iter().enumerate() {
        add_two_rows(&mut out[2 * i..], a, digits, 0);
    }
    if let &[digit] = last {
        let (row, rest) = out[b.len() - 1..].split_at_mut(a.len());
        rest[0] = add_multiple(row, a, digit);
    }
}

/// Moves a number up by less than 64 bits. The bits that don't fit come back.
///
/// ```
/// let mut out = [0; 2];
/// assert_eq!(plimsoll_digits::shift_left(&mut out, &[1 << 63, 1 << 62], 3), 2);
/// assert_eq!(out, [0, 4]);
/// ```
#[inline]
pub fn shift_left(out: &mut [u64], a: &[u64], shift: u32) -> u64 {
    if shift == 0 {
        out[..a.len()].copy_from_slice(a);
        return 0;
    }
    let mut below = 0;
    for (out, &a) in out.iter_mut().zip(a) {
        *out = a << shift | below;
        below = a >> (64 - shift);
    }
    below
}

/// Moves a number down by less than 64 bits.
///
/// ```
/// let mut x = [0, 4];
/// plimsoll_digits::shift_right(&mut x, 3);
/// assert_eq!(x, [1 << 63, 0]);
/// ```
#[inline]
pub fn shift_right(x: &mut [u64], shift: u32) {
    let Some(last) = x.len().checked_sub(1) else { return };
    if shift == 0 {
        return;
    }
    // A copy of a few digits lets the compiler use vectors.
    let mut start = 0;
    while let Some(&block) = x[start..].first_chunk::<{ BLOCK + 1 }>() {
        for (i, x) in x[start..start + BLOCK].iter_mut().enumerate() {
            *x = block[i] >> shift | block[i + 1] << (64 - shift);
        }
        start += BLOCK;
    }
    for i in start..last {
        x[i] = x[i] >> shift | x[i + 1] << (64 - shift);
    }
    x[last] >>= shift;
}

/// `out = a + b / 2^shift`, or minus with `IS_MINUS`, where the bits that fall off are ignored, but `carry` comes
/// in at the bottom. The shift is below 64, and b is not longer than a. The new carry comes back.
///
/// ```
/// // 8 + 4 / 2^2
/// let mut sum = [0];
/// assert!(!plimsoll_digits::combine_shifted::<false>(&mut sum, &[8], &[4], 2, false));
/// assert_eq!(sum, [9]);
/// ```
#[inline]
pub fn combine_shifted<const IS_MINUS: bool>(
    out: &mut [u64],
    a: &[u64],
    b: &[u64],
    shift: u32,
    mut carry: bool,
) -> bool {
    // The moved digits wait in a short list. So vectors do the shifts, and one chain of carries the rest, while
    // long numbers go through memory only once.
    let mut ready = [0; 4 * BLOCK];
    let mut left = b;
    for (out, a) in out.chunks_mut(4 * BLOCK).zip(a.chunks(4 * BLOCK)) {
        let ready = &mut ready[..a.len()];
        let count = left.len().min(ready.len());
        let moved = |low: u64, high: u64| low >> shift | high << 1 << (63 - shift);
        let mut start = 0;
        while let Some(block) = left[start..].first_chunk::<{ BLOCK + 1 }>()
            && let Some(ready) = ready[start..].first_chunk_mut::<BLOCK>()
        {
            for i in 0..BLOCK {
                ready[i] = moved(block[i], block[i + 1]);
            }
            start += BLOCK;
        }
        for (ready, pair) in ready[start..].iter_mut().zip(left[start..].windows(2)) {
            *ready = moved(pair[0], pair[1]);
        }
        if count == left.len() {
            // The highest digit of b has none above it, and zeros follow.
            if let Some(&top) = left.last() {
                ready[count - 1] = top >> shift;
            }
            ready[count..].fill(0);
        }
        left = &left[count..];
        carry = if IS_MINUS {
            subtract_all(out, a, ready, carry)
        } else {
            add_all(out, a, ready, carry)
        };
    }
    carry
}

/// `out = a + b + carry` for lists of the same length. The new carry comes back.
///
/// This isn't part of its callers, because the compiler would mix it with their vectors and lose the chain of
/// carries, which is one instruction per digit. The blocks have a known length for the same reason.
#[inline(never)]
fn add_all(out: &mut [u64], a: &[u64], b: &[u64], mut carry: bool) -> bool {
    let ((outs, last), (a, a_last), (b, b_last)) =
        (out.as_chunks_mut::<8>(), a.as_chunks::<8>(), b.as_chunks::<8>());
    for ((out, a), b) in outs.iter_mut().zip(a).zip(b) {
        for i in 0..8 {
            (out[i], carry) = a[i].carrying_add(b[i], carry);
        }
    }
    for ((out, a), &b) in last.iter_mut().zip(a_last).zip(b_last) {
        (*out, carry) = a.carrying_add(b, carry);
    }
    carry
}

/// `out = a - b - borrow`, like [`add_all`].
#[inline(never)]
fn subtract_all(out: &mut [u64], a: &[u64], b: &[u64], mut borrow: bool) -> bool {
    let ((outs, last), (a, a_last), (b, b_last)) =
        (out.as_chunks_mut::<8>(), a.as_chunks::<8>(), b.as_chunks::<8>());
    for ((out, a), b) in outs.iter_mut().zip(a).zip(b) {
        for i in 0..8 {
            (out[i], borrow) = a[i].borrowing_sub(b[i], borrow);
        }
    }
    for ((out, a), &b) in last.iter_mut().zip(a_last).zip(b_last) {
        (*out, borrow) = a.borrowing_sub(b, borrow);
    }
    borrow
}

/// Moves a number up by 1 to 63 bits. The bits at the top fall off, and the highest ones of `below` come in.
///
/// ```
/// let mut x = [1, 1];
/// plimsoll_digits::shift_left_in(&mut x, 1 << 63, 1);
/// assert_eq!(x, [3, 2]);
/// ```
#[inline]
pub fn shift_left_in(x: &mut [u64], below: u64, shift: u32) {
    let mut end = x.len();
    while let Some(&block) = x[..end].last_chunk::<{ BLOCK + 1 }>() {
        for (i, x) in x[end - BLOCK..end].iter_mut().enumerate() {
            *x = block[i + 1] << shift | block[i] >> (64 - shift);
        }
        end -= BLOCK;
    }
    for i in (1..end).rev() {
        x[i] = x[i] << shift | x[i - 1] >> (64 - shift);
    }
    if let Some(x) = x.first_mut() {
        *x = *x << shift | below >> (64 - shift);
    }
}
