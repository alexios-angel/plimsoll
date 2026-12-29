//! Products of long numbers through the transform.
//!
//! A number is cut into coefficients of a few bits. The product of the two polynomials then has the coefficients of the
//! product, which only have to be put together with their carries. The coefficients c_0 to c_(2n - 1) are real, so half
//! of a complex transform would be wasted on them. Instead, c_j + i * c_(n + j) is taken as coefficient j of a
//! polynomial with n complex coefficients: that is the remainder modulo x^n - i, and it says everything about the
//! remainder modulo x^2n + 1, because the one modulo x^n + i is its mirror image. (Percival, "Rapid multiplication
//! modulo the sum and difference of highly composite numbers", Mathematics of Computation 72, 2003.)
//!
//! **Why the result is exact.** The coefficients are whole numbers of both signs, at most 2^(w - 1) in size. A number
//! of d digits has at most 64 * d / w + 2 that aren't 0: one may be begun and one is for the carry. If both numbers
//! have t digits together, that is at most 64 * t / w + 4 for both. Since 2 * |a| * |b| is at most |a|^2 + |b|^2, it
//! follows that |a| * |b| is at most 2^(2 * w - 2) * (32 * t / w + 2). transform.rs shows that a coefficient of the
//! product is wrong by less than (36 * steps + 21) * 2^-53 times that. [`Shape`] keeps this below 1/2, and then
//! rounding to a whole number gives the true one.

use crate::basic::{add_to, subtract_from};
use crate::transform::{FIRST_POWERS, Four, Other, Roots, fuse};
use plimsoll_base::{Error, Limits, Memory, Result, Stop};
use std::array::from_fn;

/// Two numbers may not have more digits together, because the proof ends there. It would need over 30 terabytes.
const LONGEST: u64 = 1 << 36;

/// The lengths for one product.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Shape {
    /// The complex coefficients, four at a time.
    fours: usize,
    /// The coefficients of a block that is multiplied directly, and the number of these blocks for each lane.
    last: usize,
    blocks: usize,
    /// The bits of a coefficient.
    width: usize,
    /// The digits for an eighth of all coefficients.
    section: usize,
}

const TWO_52: f64 = (1u64 << 52) as f64;

impl Shape {
    /// The shortest one that has room for so many digits of a product. The two numbers have `both` digits together.
    /// That is more if only the remainder of the product is wanted.
    ///
    /// The loop ends: one bit is exact for all numbers up to `LONGEST`, and then more blocks are always enough.
    fn new(digits: usize, both: usize) -> Result<Shape> {
        if digits.max(both) as u64 > LONGEST {
            return Err(Error::Stopped(Stop::Memory));
        }
        let mut blocks = 4;
        loop {
            for (last, blocks) in [(4, blocks), (5, blocks), (3, 2 * blocks)] {
                if let Some(shape) = Shape::with(last, blocks, both)
                    && 8 * shape.section >= digits
                {
                    return Ok(shape);
                }
            }
            blocks *= 2;
        }
    }

    /// The one with the widest coefficients that are still exact. Short transforms have none for very long numbers.
    fn with(last: usize, blocks: usize, both: usize) -> Option<Shape> {
        let fours = last * blocks;
        let steps = 1 + u64::from(blocks.ilog2().div_ceil(2));
        // The error is below 1/2 if 2^(2 * width - 2) * (36 * steps + 21) * (32 * both / width + 2) is below 2^52. The
        // 3 is for rounding down.
        let is_exact = |width: usize| {
            (36 * steps + 21) * (32 * both as u64 / width as u64 + 3) < 1 << (54 - 2 * width)
        };
        // Each section has to begin with a new digit.
        // For the longest numbers, the count of bits needs more than the 32 bits that a usize has on some processors.
        let bits = |width: usize| fours as u64 * width as u64;
        let fits = |width: usize| bits(width).is_multiple_of(64);
        let width = (1..=18).rev().find(|&width| fits(width) && is_exact(width))?;
        Some(Shape { fours, last, blocks, width, section: (bits(width) / 64) as usize })
    }

    /// Puts the values of a number behind those that are there. `room` has 8 sections.
    fn load(
        &self,
        values: &mut Vec<Four>,
        digits: &[u64],
        room: &mut [u64],
        limits: &Limits,
    ) -> Result<()> {
        let start = values.len();
        let half = 4 * self.section;
        let used = if digits.len() > half { 2 * half } else { half };
        let (low, high) = room[..used].split_at_mut(digits.len());
        low.copy_from_slice(digits);
        high.fill(0);
        let carry = self.add_halves(&mut room[..used]);
        let mut fields = [[0.0; 4]; 64];
        for first in (0..self.fours).step_by(64) {
            check_sometimes(first, limits)?;
            for &x in self.cut(&room[..half], first, &mut fields) {
                values.push(combine(x));
            }
        }
        if used > half {
            for first in (0..self.fours).step_by(64) {
                check_sometimes(first, limits)?;
                let fields = self.cut(&room[half..used], first, &mut fields);
                for (value, &x) in values[start + first..].iter_mut().zip(fields) {
                    *value = value.add(combine(x).times_i());
                }
            }
        } else if carry {
            // Coefficient n is 1, which is an imaginary 1 at place 0.
            values[start].im = values[start].im.map(|x| x + 1.0);
        }
        Ok(())
    }

    /// Adds half of 2^width at every place. Whoever subtracts it again after cutting the number gets coefficients of
    /// both signs. The carry comes back.
    fn add_halves(&self, x: &mut [u64]) -> bool {
        let width = self.width;
        let ones = (0..64).step_by(width).fold(0, |ones, place| ones | 1 << place);
        // The highest bit of each coefficient. In the next digit, they are 64 places lower.
        let (mut first, mut carry) = (width - 1, false);
        let step = width - 64 % width;
        for x in x {
            (*x, carry) = x.carrying_add(ones << first, carry);
            first += step;
            first -= if first >= width { width } else { 0 };
        }
        carry
    }

    /// Cuts up to 64 coefficients out of each quarter of `digits`, from place `first` on, which is a multiple of 64.
    /// Those of the four quarters stand next to each other.
    ///
    /// Here and in `store`, each loop does one simple thing with whole arrays, so that the compiler uses vectors.
    fn cut<'a>(&self, digits: &[u64], first: usize, out: &'a mut [[f64; 4]; 64]) -> &'a [[f64; 4]] {
        let (width, section) = (self.width, self.section);
        let out = &mut out[..(self.fours - first).min(64)];
        // Row k gets the bits from 32 * k to 32 * k + 63. No coefficient has more than 18, so one row is enough for it.
        let mut rows = [[0; 4]; 37];
        let used = out.len() * width / 64;
        for (i, row) in rows.iter_mut().step_by(2).take(used).enumerate() {
            *row = from_fn(|t| digits[t * section + first / 64 * width + i]);
        }
        for i in (0..2 * used).step_by(2) {
            rows[i + 1] = from_fn(|t| rows[i][t] >> 32 | rows[i + 2][t] << 32);
        }
        let mask = u64::MAX >> (64 - width);
        // As the lower bits of a floating-point number, a whole number is 2^52 too large.
        let too_large = TWO_52 + (1u64 << (width - 1)) as f64;
        for (i, out) in out.iter_mut().enumerate() {
            let (row, shift) = (&rows[i * width / 32], i * width % 32);
            *out = row.map(|x| f64::from_bits(x >> shift & mask | TWO_52.to_bits()) - too_large);
        }
        out
    }

    /// The product of `x` and `y`, times a power of two that `store` takes away.
    fn convolve(&self, roots: &Roots, x: &mut [Four], y: Other, limits: &Limits) -> Result<()> {
        let block = (0, Four::ZERO);
        match self.last {
            3 => roots.convolve::<3>(x, y, block, limits),
            4 => roots.convolve::<4>(x, y, block, limits),
            _ => roots.convolve::<5>(x, y, block, limits),
        }
    }

    /// Undoes the first step and puts the coefficients together. `out` has 8 sections. What goes above them comes back.
    fn store(&self, values: &[Four], out: &mut [u64], limits: &Limits) -> Result<i64> {
        let width = self.width;
        // Adding this rounds a value to a whole number, after the factor that the transform left. The number is then in
        // the lower bits, plus 2^51. This is a multiple of 2^width, so it changes only the carry, not what is cut off.
        let rounder = 1.5 * TWO_52 * (4 * self.blocks) as f64;
        const PLUS: u64 = 1 << 51;
        let offset = rounder.to_bits() - PLUS + (PLUS >> width);
        let mask = u64::MAX >> (64 - width);
        let mut words = [[0; 8]; 64];
        let mut rows = [[0; 8]; 18];
        let mut sum = [PLUS; 8];
        for (block, values) in values.chunks(64).enumerate() {
            check_sometimes(64 * block, limits)?;
            for (words, value) in words.iter_mut().zip(values) {
                let x = separate(value);
                *words = from_fn(|i| {
                    let x = if i < 4 { x.re[i] } else { x.im[i - 4] };
                    (x + rounder).to_bits() - offset
                });
            }
            let (mut ready, mut used, mut row) = ([0; 8], 0, 0);
            for words in &words[..values.len()] {
                sum = from_fn(|i| words[i] + (sum[i] >> width));
                let field = sum.map(|x| x & mask);
                ready = from_fn(|i| ready[i] | field[i] << used);
                used += width;
                if used >= 64 {
                    used -= 64;
                    rows[row] = ready;
                    ready = field.map(|x| x >> (width - used));
                    row += 1;
                }
            }
            for (i, out) in out.chunks_exact_mut(self.section).enumerate() {
                for (out, row) in out[block * width..].iter_mut().zip(&rows[..row]) {
                    *out = row[i];
                }
            }
        }
        // What is left of each section belongs to the next one.
        let mut above = 0;
        for (i, sum) in (1..).zip(sum) {
            let carry = (sum >> width) as i64 - (PLUS >> width) as i64;
            let out = &mut out[i * self.section..];
            above += if out.is_empty() { carry } else { add_signed(out, carry) };
        }
        Ok(above)
    }
}

/// Looks at the limits once in 4096 values, which take some ten microseconds.
#[inline]
fn check_sometimes(place: usize, limits: &Limits) -> Result<()> {
    if place.is_multiple_of(4096) { limits.check() } else { Ok(()) }
}

/// Adds a small number of any sign. The carry comes back.
fn add_signed(x: &mut [u64], small: i64) -> i64 {
    let size = [small.unsigned_abs()];
    if small < 0 { -i64::from(subtract_from(x, &size)) } else { i64::from(add_to(x, &size)) }
}

/// The sums of x_t * y_k^t over t, for the four numbers y of the first step.
#[inline(always)]
fn combine(x: [f64; 4]) -> Four {
    let mut sum = Four { re: [x[0]; 4], im: [0.0; 4] };
    for t in 1..4 {
        for k in 0..4 {
            sum.re[k] = fuse(x[t], TURNED[t].re[k], sum.re[k]);
            sum.im[k] = fuse(x[t], TURNED[t].im[k], sum.im[k]);
        }
    }
    sum
}

/// Number k of entry t is y_k^t.
const TURNED: &[Four; 4] = &{
    let mut out = [Four::ZERO; 4];
    let mut i = 0;
    while i < 16 {
        let (k, t) = (i / 4, i % 4);
        out[t].re[k] = FIRST_POWERS[k].re[t];
        out[t].im[k] = FIRST_POWERS[k].im[t];
        i += 1;
    }
    out
};

/// Undoes `combine`, times 4: the sums of v_k / y_k^t over k.
#[inline(always)]
fn separate(v: &Four) -> Four {
    // The four numbers y are s times 1, -1, i and -i. So all sums come from four, and then only s^t is missing.
    let ([a, b, c, d], [e, f, g, h]) = (v.re, v.im);
    let (even, odd) = ([a + b, a - b], [e + f, e - f]);
    let (sum, rest) = ([c + d, g - h], [g + h, d - c]);
    let re = [even[0] + sum[0], even[1] + sum[1], even[0] - sum[0], even[1] - sum[1]];
    let im = [odd[0] + rest[0], odd[1] + rest[1], odd[0] - rest[0], odd[1] - rest[1]];
    Four { re, im }.undo_mul(FIRST_POWERS[0])
}

/// The product of two numbers, or the square if both are the same list. `out` has room for the digits of both.
pub(crate) fn multiply_digits(
    out: &mut [u64],
    a: &[u64],
    b: &[u64],
    limits: &Limits,
) -> Result<()> {
    let mut factor = Factor::new(b, a.len(), out.len(), limits)?;
    if !std::ptr::eq(a, b) {
        return factor.multiply(out, a);
    }
    let Factor { shape, roots, values, digits, .. } = &mut factor;
    shape.convolve(roots, values, Other::Same, limits)?;
    let above = shape.store(values, digits, limits)?;
    finish(digits, above);
    out.copy_from_slice(&digits[..out.len()]);
    Ok(())
}

/// A number that others are multiplied with. Its transform is computed only once.
///
/// The products are computed modulo B^m + 1, where B is 2^64 and m is the number of digits. So a longer product can
/// be had for less, if it is known up to a multiple of that.
pub(crate) struct Factor<'a> {
    shape: Shape,
    roots: Roots,
    values: Memory<Four>,
    is_transformed: bool,
    /// Memory for the values of the other number, and for m digits.
    others: Memory<Four>,
    digits: Memory<u64>,
    limits: &'a Limits,
}

impl<'a> Factor<'a> {
    /// For products with numbers of up to `other` digits, whose results have up to `digits` digits. Both numbers must
    /// be shorter than that, which leaves room for the carry of the highest coefficient.
    pub(crate) fn new(
        number: &[u64],
        other: usize,
        digits: usize,
        limits: &'a Limits,
    ) -> Result<Factor<'a>> {
        debug_assert!(number.len().max(other) < digits);
        let shape = Shape::new(digits, number.len() + other)?;
        let mut digits = limits.zeros(8 * shape.section)?;
        let mut values = limits.list(shape.fours)?;
        shape.load(&mut values, number, &mut digits, limits)?;
        Ok(Factor {
            shape,
            roots: Roots::new(shape.blocks, limits)?,
            values,
            is_transformed: false,
            others: limits.list(0)?,
            digits,
            limits,
        })
    }

    /// Puts the lowest m digits of a number into `self.digits` that is the product with `a`, plus or minus a multiple
    /// of B^m + 1. What comes back is the number above these digits.
    fn times(&mut self, a: &[u64]) -> Result<i64> {
        if self.others.capacity() == 0 {
            self.others = self.limits.list(self.shape.fours)?;
        }
        self.others.clear();
        self.shape.load(&mut self.others, a, &mut self.digits, self.limits)?;
        let values = &mut self.values;
        let y = if self.is_transformed { Other::Ready(values) } else { Other::New(values) };
        self.shape.convolve(&self.roots, &mut self.others, y, self.limits)?;
        self.is_transformed = true;
        self.shape.store(&self.others, &mut self.digits, self.limits)
    }

    /// The product with `a`, which has room in `out`.
    pub(crate) fn multiply(&mut self, out: &mut [u64], a: &[u64]) -> Result<()> {
        let above = self.times(a)?;
        finish(&mut self.digits, above);
        out.copy_from_slice(&self.digits[..out.len()]);
        Ok(())
    }

    /// Subtracts the product with `a` from `x`. What is left must be from 0 to B^m - 1.
    pub(crate) fn subtract_product(&mut self, x: &mut [u64], a: &[u64]) -> Result<()> {
        let above = self.times(a)?;
        let used = x.len();
        let Some((low, high)) = x.split_at_mut_checked(self.digits.len()) else {
            // The product isn't longer than `x`, so there is room for it.
            finish(&mut self.digits, above);
            subtract_from(x, &self.digits[..used]);
            return Ok(());
        };
        // B^m is -1 here.
        let borrow =
            i64::from(subtract_from(low, &self.digits)) + i64::from(subtract_from(low, high));
        high.fill(0);
        finish(low, -above - borrow);
        Ok(())
    }
}

/// Turns `x + above * B^m` into the number below B^m that differs from it by a multiple of B^m + 1. There must be one,
/// which only fails for B^m itself.
fn finish(x: &mut [u64], mut above: i64) {
    for _ in 0..2 {
        above = add_signed(x, -above);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use plimsoll_base::Random;

    fn schoolbook(a: &[u64], b: &[u64]) -> Vec<u64> {
        let mut out = vec![0u64; a.len() + b.len()];
        for (i, &x) in a.iter().enumerate() {
            let mut carry = 0;
            for (out, &y) in out[i..].iter_mut().zip(b) {
                (*out, carry) = x.carrying_mul_add(y, *out, carry);
            }
            out[i + b.len()] = carry;
        }
        out
    }

    fn check(a: &[u64], b: &[u64]) {
        let mut out = vec![7; a.len() + b.len()];
        multiply_digits(&mut out, a, b, &Limits::none()).unwrap();
        assert!(out == schoolbook(a, b), "{} by {} digits", a.len(), b.len());
        let mut square = vec![7; 2 * a.len()];
        multiply_digits(&mut square, a, a, &Limits::none()).unwrap();
        assert!(square == schoolbook(a, a), "square of {} digits", a.len());
    }

    #[test]
    fn products_of_all_kinds() {
        let mut random = Random::new(8);
        for (m, n) in
            [(1, 1), (2, 1), (7, 9), (40, 41), (100, 3), (300, 299), (1000, 777), (9, 700)]
        {
            for kind in 0..6 {
                check(&random.digits(m, kind % 3), &random.digits(n, kind / 2));
            }
        }
    }

    #[test]
    fn products_that_fill_every_length() {
        let mut random = Random::new(9);
        let mut digits = 0;
        while digits < 3000 {
            // The longest product for each shape, and one digit more. Here some coefficients don't fit.
            digits = 8 * Shape::new(digits + 1, digits + 1).unwrap().section;
            for kind in 0..3 {
                for total in [digits, digits + 1] {
                    let a = random.digits(total / 2, kind);
                    check(&a, &random.digits(total - total / 2, kind));
                    check(&random.digits(total - total / 5, kind), &random.digits(total / 5, kind));
                }
            }
            let mut high = vec![0; digits / 2];
            high[digits / 2 - 1] = 1 << 63;
            check(&high, &high);
        }
    }

    /// The proven bound for the error of a coefficient, if both numbers have so many digits together.
    fn bound(shape: &Shape, both: usize) -> f64 {
        let w = shape.width as f64;
        let steps = 1.0 + ((shape.blocks as f64).log2() / 2.0).ceil();
        (36.0 * steps + 21.0) * (32.0 * both as f64 / w + 2.0) * (2.0 * w - 2.0 - 53.0).exp2()
    }

    /// Everything that a factor does, for a product plus a small number.
    fn check_factor(b: &[u64], others: [&[u64]; 2], count: usize, small: &[u64]) {
        let limits = Limits::none();
        let longest = others.iter().map(|other| other.len()).max().unwrap().max(b.len());
        let mut factor = Factor::new(b, longest, count, &limits).unwrap();
        assert!(bound(&factor.shape, b.len() + longest) < 0.5);
        for (a, zeros) in [(b, 0), (others[0], 0), (others[1], 2)] {
            let mut x = schoolbook(a, b);
            // One digit more for the carry.
            x.resize(x.len().max(count) + 1 + zeros, 0);
            assert!(!add_to(&mut x, small));
            factor.subtract_product(&mut x, a).unwrap();
            assert!(x.starts_with(small) && x[small.len()..].iter().all(|&x| x == 0));
        }
    }

    #[test]
    fn products_may_wrap_around() {
        let mut random = Random::new(11);
        for (i, n) in (0..).zip([1, 2, 17, 32, 33, 60, 64, 100, 140, 271, 272, 500]) {
            for kind in 0..9 {
                let b = random.digits(n, kind % 3);
                let (a, c) = (random.digits(n, kind / 3), random.digits(n / 2 + 1, kind / 3));
                // What is left has fewer digits than the shortest result. The longest one that fits is all ones.
                let count = n + 1 + i % 3;
                let small = random.digits(if kind == 4 { count } else { n }, kind % 3);
                check_factor(&b, [&a, &c], count, &small);
            }
        }
    }

    /// For whole products, and for remainders of the longest products that a shape is used for.
    #[test]
    fn shapes_are_exact_and_in_order() {
        let longest = LONGEST.min(isize::MAX as u64 / 8) as usize;
        for times in [1, 2] {
            let (mut before, mut digits) = (0, 1);
            while times * digits <= longest {
                let both = times * digits;
                let shape = Shape::new(digits, both).unwrap();
                assert!(bound(&shape, both) < 0.5, "{shape:?} for {both} digits");
                assert!(8 * shape.section >= digits && shape.fours >= before);
                before = shape.fours;
                digits += digits / 9 + 1;
            }
        }
        if longest as u64 == LONGEST {
            for (digits, both) in [(longest + 1, longest), (longest, longest + 1)] {
                assert_eq!(Shape::new(digits, both), Err(Error::Stopped(Stop::Memory)));
            }
        }
    }

    /// The coefficients of a number, as `load` cuts it.
    fn coefficients(shape: &Shape, digits: &[u64]) -> Vec<i128> {
        let mut carry = 0;
        let bit =
            |i: usize| digits.get(i / 64).map_or(0, |digit| i128::from(digit >> (i % 64) & 1));
        let (width, half) = (shape.width, 1 << (shape.width - 1));
        (0..8 * shape.fours)
            .map(|i| {
                let x = carry + (0..width).map(|j| bit(i * width + j) << j).sum::<i128>();
                carry = i128::from(x >= half);
                x - carry * 2 * half
            })
            .collect()
    }

    /// The largest error of a coefficient before it is rounded, as a part of its bound.
    fn worst_error(shape: Shape, a: &[u64], b: &[u64]) -> f64 {
        let mut values = Vec::new();
        let mut room = vec![0; 8 * shape.section];
        shape.load(&mut values, a, &mut room, &Limits::none()).unwrap();
        shape.load(&mut values, b, &mut room, &Limits::none()).unwrap();
        let (x, y) = values.split_at_mut(shape.fours);
        let limits = Limits::none();
        let roots = Roots::new(shape.blocks, &limits).unwrap();
        shape.convolve(&roots, x, Other::New(y), &limits).unwrap();
        let (a, b) = (coefficients(&shape, a), coefficients(&shape, b));
        let count = a.len();
        let mut product = vec![0i128; count];
        for (i, &x) in a.iter().enumerate().filter(|(_, x)| **x != 0) {
            for (j, &y) in b.iter().enumerate() {
                if i + j < count {
                    product[i + j] += x * y
                } else {
                    product[i + j - count] -= x * y
                }
            }
        }
        let size = |x: &[i128]| (x.iter().map(|x| x * x).sum::<i128>() as f64).sqrt();
        let steps = 1.0 + (shape.blocks.ilog2().div_ceil(2)) as f64;
        let bound = (36.0 * steps + 21.0) * size(&a) * size(&b) / 2f64.powi(53);
        let factor = (4 * shape.blocks) as f64;
        let mut worst = 0f64;
        for (i, value) in x.iter().enumerate() {
            let x = separate(value);
            for t in 0..4 {
                let place = t * shape.fours + i;
                // The true value is a whole number below 2^52, so the difference is exact.
                worst = worst.max((x.re[t] / factor - product[place] as f64).abs());
                worst =
                    worst.max((x.im[t] / factor - product[4 * shape.fours + place] as f64).abs());
            }
        }
        worst / bound
    }

    #[test]
    fn real_errors_stay_below_their_bound() {
        let mut random = Random::new(10);
        let mut worst = 0f64;
        for (last, blocks) in [(4, 4), (5, 8), (3, 16), (4, 64), (5, 32), (3, 256), (4, 512)] {
            for times in [1, 2] {
                // Whole products, and remainders of products that are twice as long.
                let shape = Shape::with(last, blocks, 2 * times * last * blocks).unwrap();
                let digits = times * 4 * shape.section - 1;
                for kind in 0..3 {
                    let (a, b) = (random.digits(digits, kind), random.digits(digits, kind));
                    worst = worst.max(worst_error(shape, &a, &b));
                }
            }
        }
        println!("The largest error of a coefficient is {worst:.3} of its bound.");
        assert!(worst < 1.0);
    }

    /// The remainder modulo 2^61 - 1, where 2^64 counts as 8.
    fn remainder(digits: &[u64]) -> u128 {
        digits.iter().rev().fold(0, |rest, &digit| (8 * rest + u128::from(digit)) % ((1 << 61) - 1))
    }

    /// Longer than all tables. Multiplying digit by digit would take minutes here, so only remainders are compared.
    #[test]
    fn very_long_products() {
        let mut random = Random::new(12);
        let (a, b) = (random.digits(1_200_000, 0), random.digits(1_100_000, 0));
        for (a, b) in [(&a, &a), (&a, &b)] {
            let mut out = vec![0; a.len() + b.len()];
            multiply_digits(&mut out, a, b, &Limits::none()).unwrap();
            assert_eq!(remainder(&out), remainder(a) * remainder(b) % ((1 << 61) - 1));
        }
    }

    #[test]
    fn memory_and_time_are_limited() {
        let a = vec![1; 1 << 14];
        let mut out = vec![0; 1 << 15];
        let limits = Limits::none().with_bytes(100_000);
        assert!(multiply_digits(&mut out, &a, &a, &limits).is_err());
        let limits = Limits::none().with_seconds(0.0).unwrap();
        assert!(multiply_digits(&mut out, &a, &a, &limits).is_err());
    }
}
