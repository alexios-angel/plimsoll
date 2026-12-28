//! Sums and products of numbers of one to four digits, when both operands and the result have equally many. Sums
//! have it for up to 16.
//!
//! These are arrays of a fixed size, so the compiler unrolls the loops. Up to four digits are never allocated. Whatever
//! is rare is left to the general code.

use crate::context::{Context, Round};
use crate::float::{Digits, Float, INLINE, Kind};
use crate::round::{Below, Raw, direction, unused_bits};
use plimsoll_base::Result;
use std::cmp::Ordering::{self, Equal};
use std::hint::select_unpredictable;

/// The digits of a result with its highest bit set, and what follows below them.
pub(crate) struct Long<const N: usize> {
    pub is_negative: bool,
    pub exponent: i64,
    pub digits: [u64; N],
    /// The next 64 bits.
    pub next: u64,
    /// Whether anything that isn't zero follows after those.
    pub is_more: bool,
}

/// The digits of a regular number, if there are N of them.
#[inline(always)]
pub(crate) fn digits_of<const N: usize>(x: &Float) -> Option<&[u64; N]> {
    match &x.digits {
        Digits::Here(count, digits) if N <= INLINE && usize::from(*count) == N => {
            digits.first_chunk()
        }
        Digits::There(digits) if N > INLINE => digits.as_slice().try_into().ok(),
        _ => None,
    }
}

impl Context {
    /// Rounds like [`Context::finish`], for a number of digits that is known to the compiler.
    #[inline(always)]
    pub(crate) fn finish_short<const N: usize>(
        &mut self,
        out: &mut Float,
        x: Long<N>,
    ) -> Result<Ordering> {
        self.finish_short_at(out, x, unused_bits(self.precision))
    }

    /// The same, but the last `unused` bits of the lowest digit become 0. There are less than 64 of them, and
    /// at least as many as the precision leaves.
    #[inline(always)]
    pub(crate) fn finish_short_at<const N: usize>(
        &mut self,
        out: &mut Float,
        x: Long<N>,
        unused: u32,
    ) -> Result<Ordering> {
        let Long { is_negative, mut exponent, mut digits, next, is_more } = x;
        // The bits that are cut off, moved to the top of a word. Whatever is lower only counts as "not zero",
        // and one bit at the bottom says that.
        let low = digits[0];
        let cut = if unused == 0 { next } else { low << (64 - unused) | u64::from(next != 0) };
        let cut = cut | u64::from(is_more);
        let is_exact = cut == 0;
        let grows = if self.rounding == Round::Nearest {
            // More than a half, or a half while the last bit is 1.
            cut > (1 << 63) - (low >> unused & 1)
        } else {
            !is_exact && self.rounding.grows(is_negative) == Some(true)
        };
        digits[0] = low >> unused << unused;
        let mut carry;
        (digits[0], carry) = digits[0].overflowing_add(u64::from(grows) << unused);
        if N <= INLINE {
            for digit in &mut digits[1..] {
                (*digit, carry) = digit.overflowing_add(carry.into());
            }
        } else if carry {
            // With so many digits, following a carry that hardly ever comes would take longer than the branch.
            carry = plimsoll_digits::add_one(&mut digits[1..]);
        }
        if carry {
            digits[N - 1] = 1 << 63;
            exponent += 1;
        }
        let direction = if is_exact { Equal } else { direction(grows, is_negative) };
        if N > INLINE {
            match &mut out.digits {
                Digits::There(old) if old.len() == N => old.copy_from_slice(&digits),
                // So few digits don't count towards a limit.
                other => *other = Digits::There(digits.to_vec()),
            }
        } else if let Digits::Here(count, all) = &mut out.digits {
            *count = N as u8;
            all[..N].copy_from_slice(&digits);
        } else {
            let mut all = [0; INLINE];
            all[..N].copy_from_slice(&digits);
            out.digits = Digits::Here(N as u8, all);
        }
        out.kind = Kind::Regular;
        out.is_negative = is_negative;
        out.precision = self.precision;
        out.exponent = exponent;
        self.check_range(out, direction)
    }
}

/// The sum of two regular numbers of one digit. It is the most common one, and this takes less time than
/// [`add`].
#[inline(never)]
pub(crate) fn add_one(
    out: &mut Float,
    a: &Float,
    b: &Float,
    b_is_negative: bool,
    c: &mut Context,
) -> Result<Ordering> {
    let (Some(&[x]), Some(&[y])) = (digits_of::<1>(a), digits_of::<1>(b)) else {
        return crate::add::add_any(out, a, b, b_is_negative, c);
    };
    // The larger one comes first. Which one that is can't be predicted, so there is no branch.
    let gap = a.exponent.wrapping_sub(b.exponent);
    let is_first = gap > 0 || gap == 0 && x >= y;
    let (high, low) = select_unpredictable(is_first, (x, y), (y, x));
    let is_negative = select_unpredictable(is_first, a.is_negative, b_is_negative);
    let mut exponent = select_unpredictable(is_first, a.exponent, b.exponent);
    let gap = gap.unsigned_abs();
    if gap >= 64 {
        return crate::add::add_any(out, a, b, b_is_negative, c);
    }
    let (low, below) = (low >> gap, low << 1 << (63 - gap));
    let (digit, next) = if a.is_negative == b_is_negative {
        let (sum, carry) = high.overflowing_add(low);
        // A carry moves everything down by one bit. The one that falls off still counts as "not zero".
        let carry = u32::from(carry);
        let next = shift_down(sum, below, carry) | below & u64::from(carry);
        exponent += i64::from(carry);
        (sum >> carry | u64::from(carry) << 63, next)
    } else {
        let (next, borrow) = 0u64.overflowing_sub(below);
        let rest = high - low - u64::from(borrow);
        let shift = rest.leading_zeros();
        if shift == 64 {
            return crate::add::add_any(out, a, b, b_is_negative, c);
        }
        exponent -= i64::from(shift);
        (shift_up(rest, next, shift), next << shift)
    };
    c.finish_short(out, Long { is_negative, exponent, digits: [digit], next, is_more: false })
}

/// The sum of two regular numbers, where the second one has the sign `b_is_negative`.
#[inline(never)]
pub(crate) fn add<const N: usize>(
    out: &mut Float,
    a: &Float,
    b: &Float,
    b_is_negative: bool,
    c: &mut Context,
) -> Result<Ordering> {
    let (Some(mut x), Some(mut y)) = (digits_of::<N>(a), digits_of::<N>(b)) else {
        return crate::add::add_any(out, a, b, b_is_negative, c);
    };
    let (mut exponent, mut gap) = (a.exponent, a.exponent.wrapping_sub(b.exponent));
    let mut is_negative = a.is_negative;
    let is_sum = a.is_negative == b_is_negative;
    // The larger one comes first. With equal exponents their digits decide.
    if gap < 0 || gap == 0 && !is_sum && is_below(x, y) {
        (x, y) = (y, x);
        (exponent, gap, is_negative) = (b.exponent, -gap, b_is_negative);
    }
    if gap >= 64 {
        return crate::add::add_any(out, a, b, b_is_negative, c);
    }
    // The second one moves down by less than one digit, and fills one more below.
    let gap = gap as u32;
    let mut low = shift_down(y[0], 0, gap);
    let mut digits = [0; N];
    if is_sum {
        let mut carry = false;
        for i in 0..N {
            let above = if i + 1 < N { y[i + 1] } else { 0 };
            (digits[i], carry) = x[i].carrying_add(shift_down(above, y[i], gap), carry);
        }
        let mut is_more = false;
        if carry {
            is_more = low & 1 == 1;
            low = low >> 1 | digits[0] << 63;
            for i in 0..N {
                let above = if i + 1 < N { digits[i + 1] } else { 1 };
                digits[i] = digits[i] >> 1 | above << 63;
            }
            exponent += 1;
        }
        return c.finish_short(out, Long { is_negative, exponent, digits, next: low, is_more });
    }
    let mut borrow;
    (low, borrow) = 0u64.overflowing_sub(low);
    if N > INLINE {
        plimsoll_digits::subtract_fixed(&mut digits, x, &moved_down(y, gap), borrow);
    } else {
        for i in 0..N {
            let above = if i + 1 < N { y[i + 1] } else { 0 };
            (digits[i], borrow) = x[i].borrowing_sub(shift_down(above, y[i], gap), borrow);
        }
    }
    let shift = digits[N - 1].leading_zeros();
    if shift == 64 {
        return crate::add::add_any(out, a, b, b_is_negative, c);
    }
    // Into another array, so that the compiler can use vectors.
    let mut moved = [0; N];
    moved[0] = shift_up(digits[0], low, shift);
    for i in 1..N {
        moved[i] = shift_up(digits[i], digits[i - 1], shift);
    }
    let next = low << shift;
    exponent -= i64::from(shift);
    c.finish_short(out, Long { is_negative, exponent, digits: moved, next, is_more: false })
}

/// Rounds ±0.digits * 2^exponent, for any number of digits.
#[inline(never)]
pub(crate) fn round<const N: usize>(
    out: &mut Float,
    digits: &[u64],
    exponent: i64,
    is_negative: bool,
    c: &mut Context,
) -> Result<Ordering> {
    let raw = Raw { is_negative, exponent, digits, is_more: false };
    let mut padded = [0; N];
    let (rest, top) = match digits.split_last_chunk::<N>() {
        Some(parts) => parts,
        None if N > INLINE => return c.finish(out, raw),
        None => {
            padded[N - digits.len()..].copy_from_slice(digits);
            (&[][..], &padded)
        }
    };
    let shift = top[N - 1].leading_zeros();
    if shift == 64 {
        return c.finish(out, raw);
    }
    let (mut below, mut next, mut is_more) = (0, 0, false);
    if let Some((&digit, rest)) = rest.split_last() {
        let after = rest.last().copied().unwrap_or(0);
        (below, next) = (digit, shift_up(digit, after, shift));
        is_more = after << shift != 0 || rest.iter().rev().skip(1).any(|&digit| digit != 0);
    }
    let exponent = exponent - i64::from(shift);
    if N > INLINE
        && let Some(to) = out.prepare(c.precision, &c.limits)?.first_chunk_mut::<N>()
    {
        // Digits of another number are in their place already.
        if shift == 0 {
            *to = *top;
        } else {
            move_up(to, top, below, shift);
        }
        (out.is_negative, out.exponent) = (is_negative, exponent);
        return c.finish_here(out, Below { next, is_more });
    }
    let mut digits = [0; N];
    move_up(&mut digits, top, below, shift);
    c.finish_short(out, Long { is_negative, exponent, digits, next, is_more })
}

/// All digits, moved up by less than 64 bits. The highest ones of `below` come in. As a function of its own this
/// tells the compiler that the two lists don't overlap, so that it can use vectors.
#[inline]
pub(crate) fn move_up<const N: usize>(
    out: &mut [u64; N],
    digits: &[u64; N],
    below: u64,
    shift: u32,
) {
    out[0] = shift_up(digits[0], below, shift);
    for i in 1..N {
        out[i] = shift_up(digits[i], digits[i - 1], shift);
    }
}

/// All digits, moved down by less than 64 bits.
#[inline(always)]
fn moved_down<const N: usize>(x: &[u64; N], shift: u32) -> [u64; N] {
    let mut moved = [0; N];
    for i in 0..N - 1 {
        moved[i] = shift_down(x[i + 1], x[i], shift);
    }
    moved[N - 1] = x[N - 1] >> shift;
    moved
}

/// The lower digit of a pair that was moved down by less than 64 bits.
#[inline(always)]
pub(crate) fn shift_down(high: u64, low: u64, shift: u32) -> u64 {
    low >> (shift & 63) | high << 1 << (!shift & 63)
}

/// The higher digit of a pair that was moved up by less than 64 bits.
#[inline(always)]
pub(crate) fn shift_up(high: u64, low: u64, shift: u32) -> u64 {
    high << (shift & 63) | low >> 1 >> (!shift & 63)
}

#[inline(always)]
pub(crate) fn is_below<const N: usize>(x: &[u64; N], y: &[u64; N]) -> bool {
    let mut borrow = false;
    for i in 0..N {
        (_, borrow) = x[i].borrowing_sub(y[i], borrow);
    }
    borrow
}

/// The lower and the upper half of a product.
#[inline(always)]
pub(crate) fn product<const N: usize>(x: &[u64; N], y: &[u64; N]) -> [[u64; N]; 2] {
    let mut product = [[0; N]; 2];
    let all = product.as_flattened_mut();
    for i in 0..N {
        let mut carry = 0;
        for j in 0..N {
            (all[i + j], carry) = x[j].carrying_mul_add(y[i], all[i + j], carry);
        }
        all[i + N] = carry;
    }
    product
}

/// The product of two regular numbers.
#[inline(never)]
pub(crate) fn multiply<const N: usize>(
    out: &mut Float,
    a: &Float,
    b: &Float,
    c: &mut Context,
) -> Result<Ordering> {
    let (Some(x), Some(y)) = (digits_of::<N>(a), digits_of::<N>(b)) else {
        return crate::multiply::multiply_any(out, a, b, c);
    };
    let [low, mut digits] = product(x, y);
    // A bit that moves into `next` counts here, too. With it, `next` is neither 0 nor a half, so nothing changes.
    let is_more = low[..N - 1].iter().fold(0, |any, &digit| any | digit) != 0;
    let mut next = low[N - 1];
    // The product of two fractions from 1/2 to 1 is at least 1/4.
    let shift = digits[N - 1].leading_zeros() & 1;
    for i in (1..N).rev() {
        digits[i] = shift_up(digits[i], digits[i - 1], shift);
    }
    digits[0] = shift_up(digits[0], next, shift);
    let below = if N > 1 { low[N.saturating_sub(2)] } else { 0 };
    next = shift_up(next, below, shift);
    let exponent = a.exponent + b.exponent - i64::from(shift);
    let is_negative = a.is_negative != b.is_negative;
    c.finish_short(out, Long { is_negative, exponent, digits, next, is_more })
}

/// Calls a function of a module for the number of digits that the result has, or another one if that is
/// too large.
///
/// `longer` also covers 5 to 16 digits.
macro_rules! with_count {
    (longer $c:expr, $module:ident::$function:ident($($argument:expr),*), $other:expr) => {
        match $c.precision.div_ceil(64) {
            5 => crate::$module::$function::<5>($($argument),*),
            6 => crate::$module::$function::<6>($($argument),*),
            7 => crate::$module::$function::<7>($($argument),*),
            8 => crate::$module::$function::<8>($($argument),*),
            9 => crate::$module::$function::<9>($($argument),*),
            10 => crate::$module::$function::<10>($($argument),*),
            11 => crate::$module::$function::<11>($($argument),*),
            12 => crate::$module::$function::<12>($($argument),*),
            13 => crate::$module::$function::<13>($($argument),*),
            14 => crate::$module::$function::<14>($($argument),*),
            15 => crate::$module::$function::<15>($($argument),*),
            16 => crate::$module::$function::<16>($($argument),*),
            _ => crate::short::with_count!($c, $module::$function($($argument),*), $other),
        }
    };
    ($c:expr, $module:ident::$function:ident($($argument:expr),*), $other:expr) => {
        match $c.precision {
            // A precision of 0 is refused by the general code.
            1..=64 => crate::$module::$function::<1>($($argument),*),
            65..=128 => crate::$module::$function::<2>($($argument),*),
            129..=192 => crate::$module::$function::<3>($($argument),*),
            193..=256 => crate::$module::$function::<4>($($argument),*),
            _ => $other,
        }
    };
}
pub(crate) use with_count;
