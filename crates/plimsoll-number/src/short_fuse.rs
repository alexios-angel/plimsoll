//! Fused multiply-add for numbers of one to four digits, when all of them have equally many.

use crate::context::Context;
use crate::float::Float;
use crate::multiply::fused_any;
use crate::short::{Long, digits_of, shift_down, shift_up};
use plimsoll_base::Result;
use std::cmp::Ordering;

/// Room for the longest exact sum, 2 * 4 + 2 digits and a carry.
const ROOM: usize = 11;

/// `a * b + z` for regular numbers, where `z` has the sign `z_is_negative`.
#[inline(never)]
pub(crate) fn fuse<const N: usize>(
    out: &mut Float,
    a: &Float,
    b: &Float,
    z: (&Float, bool),
    c: &mut Context,
) -> Result<Ordering> {
    let (z, z_is_negative) = z;
    let (Some(x), Some(y), Some(third)) = (digits_of::<N>(a), digits_of::<N>(b), digits_of::<N>(z))
    else {
        return fused_any(out, a, b, (z, z_is_negative), c);
    };
    // Both terms go into a window of 2N + 2 digits. The one with the larger exponent starts at its top.
    let size = 2 * N + 2;
    let exponent = a.exponent + b.exponent;
    let gap = exponent.wrapping_sub(z.exponent);
    // Nothing may fall off at the lower end. z has N + 2 digits of room, and the product two.
    if gap > 64 * (N as i64 + 2) || gap < -128 {
        return fused_any(out, a, b, (z, z_is_negative), c);
    }
    let mut product = [0; ROOM];
    for i in 0..N {
        let mut carry = 0;
        for j in 0..N {
            (product[i + j + 2], carry) = x[j].carrying_mul_add(y[i], product[i + j + 2], carry);
        }
        product[i + N + 2] = carry;
    }
    let mut addend = [0; ROOM];
    addend[N + 2..2 * N + 2].copy_from_slice(third);
    if gap >= 0 {
        addend = moved_down(&addend, gap as usize, size);
    } else {
        product = moved_down(&product, gap.unsigned_abs() as usize, size);
    }
    let mut is_negative = a.is_negative != b.is_negative;
    if is_negative == z_is_negative {
        let mut carry = false;
        for i in 0..size {
            (product[i], carry) = product[i].carrying_add(addend[i], carry);
        }
        product[size] = carry.into();
    } else {
        let mut borrow = false;
        for i in 0..size {
            (product[i], borrow) = product[i].borrowing_sub(addend[i], borrow);
        }
        if borrow {
            is_negative = z_is_negative;
            let mut carry = true;
            for digit in &mut product[..size] {
                (*digit, carry) = (!*digit).carrying_add(0, carry);
            }
        }
    }
    let mut top = size;
    while top > N && product[top] == 0 {
        top -= 1;
    }
    if top <= N {
        // Nearly everything cancelled out.
        return fused_any(out, a, b, (z, z_is_negative), c);
    }
    let shift = product[top].leading_zeros();
    let mut digits = [0; N];
    for (i, digit) in digits.iter_mut().enumerate() {
        let at = top + 1 - N + i;
        *digit = shift_up(product[at], product[at - 1], shift);
    }
    let last = top - N;
    let below = product[last - 1];
    let next = shift_up(product[last], below, shift);
    // What `next` has already may count again, because this only says that something isn't zero.
    let is_more = below << shift != 0 || product[..last - 1].iter().any(|&digit| digit != 0);
    let exponent =
        exponent.max(z.exponent) + (64 * (top as i64 + 1 - size as i64) - i64::from(shift));
    c.finish_short(out, Long { is_negative, exponent, digits, next, is_more })
}

/// The first `size` digits, moved down by some bits.
#[inline(always)]
fn moved_down(digits: &[u64; ROOM], bits: usize, size: usize) -> [u64; ROOM] {
    let (whole, shift) = (bits / 64, (bits % 64) as u32);
    let mut moved = [0; ROOM];
    for (i, moved) in moved[..size].iter_mut().enumerate() {
        let at = |i: usize| digits.get(i).copied().unwrap_or(0);
        *moved = shift_down(at(i + whole + 1), at(i + whole), shift);
    }
    moved
}
