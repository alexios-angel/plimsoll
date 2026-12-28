//! A fast Fourier transform for products of polynomials, in floating point.
//!
//! A polynomial modulo x^4m - s^4 is known from its remainders modulo x^m - y for the four numbers y with
//! y^4 = s^4. The transform splits again and again until the remainders have 3 to 5 coefficients. Those are
//! multiplied directly, and then all the steps are undone. (Bernstein, "Multidigit multiplication for
//! mathematicians", 2001, explains it in this way.) It starts with x^n - i, and convolution.rs says why.
//!
//! No loop here names a vector instruction: the compiler finds them.
//!
//! **How large the errors get.** Let e = 2^-53. A sum of two complex numbers is wrong by at most e times its size,
//! and a product by at most sqrt(5) * e times its size (Brent, Percival and Zimmermann, "Error bounds on complex
//! floating-point multiplication", Mathematics of Computation 76, 2007). With a fused multiply-add it is 2 * e
//! (Jeannerod, Kornerup, Louvet and Muller, the same journal, 86, 2017).
//!
//! - **Roots.** The tables are wrong by less than 0.9 * e, and a root is a product of at most three of their entries:
//!   3 * 0.9 + 2 * sqrt(5) < 7.2, in units of e.
//! - **A step** multiplies by a root and then adds twice: 7.2 + 2.3 + 2 < 12. The step for two parts adds once. The
//!   first step has real factors from the tables, but sums of four terms: at most 3 + 1.9 * sqrt(3) for each half of
//!   the input, which makes sqrt(2) times as much for both, and one more sum: 9.9 < 12.
//! - **A direct product** has at most 5 terms, so at most 4 sums of two roundings each, and one more root:
//!   2.3 + 8 + 7.2 + 2.3 < 20.
//!
//! A forward step multiplies the length of a vector by a constant, whatever the vector is. So an error that is small
//! against the length before the step is small against the length after it, and n steps make it at most 12 * n * e of
//! the length. In a direct product, each coefficient is at most the product of both lengths, by Cauchy's inequality.
//! On the way back, each result is a sum with one term for each direct product, times a root, divided by their number,
//! and each term is multiplied by 1 + 12 * e at most n times. **So a coefficient of the product of a and b is wrong
//! by less than (36 * n + 21) * e * |a| * |b|,** where |a| is the root of the sum of all squares, and the last unit
//! is for products of errors.

use plimsoll_base::{Limits, Memory, Result};
use std::array::from_fn;
use std::ops::Range;

/// Whether there is an instruction for a * b + c. Without one, it would be a slow call.
const FUSED: bool =
    cfg!(any(target_feature = "fma", target_arch = "aarch64", target_arch = "riscv64"));

/// Four complex numbers, in one line of the cache.
#[derive(Clone, Copy, Debug)]
#[repr(align(64))]
pub(crate) struct Four {
    pub re: [f64; 4],
    pub im: [f64; 4],
}

/// `a * b + c`, rounded once or twice.
#[inline(always)]
pub(crate) fn fuse(a: f64, b: f64, c: f64) -> f64 {
    if FUSED { a.mul_add(b, c) } else { a * b + c }
}

impl Four {
    pub(crate) const ZERO: Four = Four { re: [0.0; 4], im: [0.0; 4] };

    /// The same number four times.
    fn all((re, im): (f64, f64)) -> Four {
        Four { re: [re; 4], im: [im; 4] }
    }

    #[inline(always)]
    pub(crate) fn add(self, b: Four) -> Four {
        Four { re: from_fn(|i| self.re[i] + b.re[i]), im: from_fn(|i| self.im[i] + b.im[i]) }
    }

    #[inline(always)]
    fn sub(self, b: Four) -> Four {
        Four { re: from_fn(|i| self.re[i] - b.re[i]), im: from_fn(|i| self.im[i] - b.im[i]) }
    }

    #[inline(always)]
    fn mul(self, b: Four) -> Four {
        Four {
            re: from_fn(|i| fuse(self.re[i], b.re[i], -(self.im[i] * b.im[i]))),
            im: from_fn(|i| fuse(self.re[i], b.im[i], self.im[i] * b.re[i])),
        }
    }

    /// `self + a * b`.
    #[inline(always)]
    fn add_product(self, a: Four, b: Four) -> Four {
        Four {
            re: from_fn(|i| fuse(-a.im[i], b.im[i], fuse(a.re[i], b.re[i], self.re[i]))),
            im: from_fn(|i| fuse(a.im[i], b.re[i], fuse(a.re[i], b.im[i], self.im[i]))),
        }
    }

    /// The product with 1 / b, for a `b` of size 1.
    #[inline(always)]
    pub(crate) fn undo_mul(self, b: Four) -> Four {
        Four {
            re: from_fn(|i| fuse(self.re[i], b.re[i], self.im[i] * b.im[i])),
            im: from_fn(|i| fuse(self.im[i], b.re[i], -(self.re[i] * b.im[i]))),
        }
    }

    #[inline(always)]
    pub(crate) fn times_i(self) -> Four {
        Four { re: self.im.map(|x| -x), im: self.re }
    }

    #[inline(always)]
    fn negative(self) -> Four {
        Four { re: self.re.map(|x| -x), im: self.im.map(|x| -x) }
    }
}

/// e^(2 pi i * angle / 2^64).
const fn turn(angle: u64) -> (f64, f64) {
    // All numbers have 62 bits after the point. The angle in radians is wrong by 2 units, and each of the 28 terms of
    // the two series by one more unit than what it inherits. That is far less than 0.1 * 2^-53.
    const ONE: i128 = 1 << 62;
    const TWO_PI: u128 = 0x6487_ed51_10b4_611a;
    let x = (((angle << 2 >> 2) as u128 * TWO_PI) >> 62) as i128;
    let (mut cos, mut sin, mut term, mut k) = (ONE, 0, ONE, 1);
    while k < 28 {
        term = ((term * x) >> 62) / k;
        match k % 4 {
            0 => cos += term,
            1 => sin += term,
            2 => cos -= term,
            _ => sin -= term,
        }
        k += 1;
    }
    let (x, y) = (cos as f64 / ONE as f64, sin as f64 / ONE as f64);
    match angle >> 62 {
        0 => (x, y),
        1 => (-y, x),
        2 => (-x, -y),
        _ => (y, -x),
    }
}

/// The first four numbers y, for x^n - i, in units of 2^-64 of a turn: s times 1, -1, i and -i.
const FIRST: [u64; 4] =
    [1 << 60, (1 << 60) + (1 << 63), (1 << 60) + (1 << 62), (1 << 60) + (3 << 62)];

/// Their powers: number t of entry k is y_k^t.
pub(crate) const FIRST_POWERS: &[Four; 4] = &{
    let mut out = [Four::ZERO; 4];
    let mut i = 0;
    while i < 16 {
        let (k, t) = (i / 4, i % 4);
        (out[k].re[t], out[k].im[t]) = turn(FIRST[k].wrapping_mul(t as u64));
        i += 1;
    }
    out
};

/// The first root of level q for each lane, and its square and cube. See [`Roots`].
const STARTS: &[[Four; 3]; 40] = &{
    let mut out = [[Four::ZERO; 3]; 40];
    let mut i = 0;
    while i < 40 * 12 {
        let (q, power, lane) = (i / 12, i / 4 % 3, i % 4);
        let angle = (FIRST[lane] >> (q + 2)).wrapping_mul(power as u64 + 1);
        let four = &mut out[q][power];
        (four.re[lane], four.im[lane]) = turn(angle);
        i += 1;
    }
    out
};

/// What the bits of a number j add to the angle: bit t adds 2^-(t + 3) of a turn, or 2^-(t + 11) in the second table.
const NEAR: &[[(f64, f64); 3]; 256] = &angles(0);
const FAR: &[[(f64, f64); 3]; 256] = &angles(8);

const fn angles(shift: u32) -> [[(f64, f64); 3]; 256] {
    let mut out = [[(0.0, 0.0); 3]; 256];
    let mut j = 0;
    while j < 256 {
        out[j] = powers(j as u64, shift);
        j += 1;
    }
    out
}

/// One entry of these tables, with its square and its cube. Only products of over a hundred million bits need more
/// entries than there are, so those are computed each time.
const fn powers(j: u64, shift: u32) -> [(f64, f64); 3] {
    let angle = j.reverse_bits() >> 2 >> shift;
    [turn(angle), turn(2 * angle), turn(angle.wrapping_mul(3))]
}

/// The roots s for all steps after the first one, each with its square and cube.
///
/// The first step makes four parts, and lane k of every [`Four`] belongs to part k. From then on, all lanes do the same
/// steps with different roots. A step takes a block to four smaller ones. They are numbered in this order, level by
/// level: the parts of block b are 4 * b + 1 to 4 * b + 4.
///
/// With c for the angle of y_k, block j of the level that comes after q halvings has x^m - y, where y has the angle
/// (c + r) / 2^q, and r is j with its q bits in the reverse order. So s, which is y^(1/4), has the angle
/// c / 2^(q + 2) + r / 2^(q + 2), and bit t of j adds 2^-(t + 3) to it, on every level.
pub(crate) struct Roots(Memory<[Four; 3]>);

impl Roots {
    /// For so many blocks at the end, which is a power of two.
    pub(crate) fn new(blocks: usize, limits: &Limits) -> Result<Roots> {
        let mut roots = limits.list(blocks)?;
        for q in (0..blocks.ilog2()).step_by(2) {
            let count = 1usize << q;
            for j in 0..count.div_ceil(256) {
                limits.check()?;
                let mut start = STARTS[q as usize];
                if q > 8 {
                    let far = FAR.get(j).copied().unwrap_or_else(|| powers(j as u64, 8));
                    start = from_fn(|power| start[power].mul(Four::all(far[power])));
                }
                let near = &NEAR[..count.min(256)];
                roots.extend(near.iter().map(|near| -> [Four; 3] {
                    from_fn(|power| start[power].mul(Four::all(near[power])))
                }));
            }
        }
        Ok(Roots(roots))
    }

    /// The product of `x` and `y` modulo x^m - r, where m is the length of both and r belongs to the block. It is in
    /// `x` then, times the number of blocks at the end, which have `LAST` coefficients.
    pub(crate) fn convolve<const LAST: usize>(
        &self,
        x: &mut [Four],
        mut y: Other,
        (block, r): (usize, Four),
        limits: &Limits,
    ) -> Result<()> {
        let quarter = x.len() / 4;
        if quarter < LAST {
            self.last_blocks::<LAST>(x, y, (block, r));
            return Ok(());
        }
        if quarter >= 1 << 10 {
            limits.check()?;
        }
        let roots = &self.0[block];
        forward_step(x, roots);
        if let Other::New(y) = &mut y {
            forward_step(y, roots);
        }
        let turned = roots[0].times_i();
        let constants = [roots[0], roots[0].negative(), turned, turned.negative()];
        for (k, r) in constants.into_iter().enumerate() {
            let part = k * quarter..(k + 1) * quarter;
            let y = y.part(part.clone());
            self.convolve::<LAST>(&mut x[part], y, (4 * block + 1 + k, r), limits)?;
        }
        backward_step(x, roots);
        Ok(())
    }

    /// One block of the last size, or two after one more step.
    #[inline(never)]
    fn last_blocks<const LAST: usize>(
        &self,
        x: &mut [Four],
        mut y: Other,
        (block, r): (usize, Four),
    ) {
        // As arrays, because loops of unknown length would cost more than what they do.
        match x.as_chunks_mut::<LAST>().0 {
            [x] => direct(x, y.last(0), r),
            [a, b] => {
                let r = self.0[block][1];
                halve(a, b, r);
                if let Other::New(y) = &mut y
                    && let [c, d] = y.as_chunks_mut::<LAST>().0
                {
                    halve(c, d, r);
                }
                direct(a, y.last(0), r);
                direct(b, y.last(1), r.negative());
                for (a, b) in a.iter_mut().zip(b) {
                    (*a, *b) = (a.add(*b), a.sub(*b).undo_mul(r));
                }
            }
            _ => {}
        }
    }
}

/// What a polynomial is multiplied with.
pub(crate) enum Other<'a> {
    /// Itself.
    Same,
    /// One that isn't transformed yet. Afterwards it is.
    New(&'a mut [Four]),
    /// One that was transformed before.
    Ready(&'a [Four]),
}

impl Other<'_> {
    fn part(&mut self, range: Range<usize>) -> Other<'_> {
        match self {
            Other::Same => Other::Same,
            Other::New(y) => Other::New(&mut y[range]),
            Other::Ready(y) => Other::Ready(&y[range]),
        }
    }

    /// Block `i` of the last size.
    fn last<const LAST: usize>(&self, i: usize) -> Option<&[Four; LAST]> {
        let y = match self {
            Other::Same => return None,
            Other::New(y) => &**y,
            Other::Ready(y) => y,
        };
        y.as_chunks().0.get(i)
    }
}

/// Walks through the four quarters of a block at the same time.
#[inline(always)]
fn quarters<T>(x: &mut [T]) -> impl Iterator<Item = [&mut T; 4]> {
    let (left, right) = x.split_at_mut(x.len() / 2);
    let (a, b) = left.split_at_mut(left.len() / 2);
    let (c, d) = right.split_at_mut(right.len() / 2);
    a.iter_mut().zip(b).zip(c).zip(d).map(|(((a, b), c), d)| [a, b, c, d])
}

/// From x^4m - s^4 to x^m - y for y = s, -s, i * s and -i * s.
#[inline(never)]
fn forward_step(x: &mut [Four], [s, s2, s3]: &[Four; 3]) {
    for [a, b, c, d] in quarters(x) {
        let (p, q, r) = (b.mul(*s), c.mul(*s2), d.mul(*s3));
        let (even, odd) = (a.add(q), a.sub(q));
        let (sum, rest) = (p.add(r), p.sub(r).times_i());
        (*a, *b) = (even.add(sum), even.sub(sum));
        (*c, *d) = (odd.add(rest), odd.sub(rest));
    }
}

/// Undoes the step, times 4.
#[inline(never)]
fn backward_step(x: &mut [Four], [s, s2, s3]: &[Four; 3]) {
    for [a, b, c, d] in quarters(x) {
        let (even, sum) = (a.add(*b), a.sub(*b));
        let (odd, rest) = (c.add(*d), d.sub(*c).times_i());
        *a = even.add(odd);
        *b = sum.add(rest).undo_mul(*s);
        *c = even.sub(odd).undo_mul(*s2);
        *d = sum.sub(rest).undo_mul(*s3);
    }
}

/// From x^2m - r^2 to x^m - r and x^m + r.
#[inline(always)]
fn halve<const M: usize>(a: &mut [Four; M], b: &mut [Four; M], r: Four) {
    for (a, b) in a.iter_mut().zip(b) {
        let p = b.mul(r);
        (*a, *b) = (a.add(p), a.sub(p));
    }
}

/// The product of two polynomials with M coefficients, or the square of the first one, modulo x^M - r.
#[inline(always)]
fn direct<const M: usize>(x: &mut [Four; M], y: Option<&[Four; M]>, r: Four) {
    let a = *x;
    // Each coefficient is code of its own, again because of the length of the loops.
    macro_rules! set {
        ($coefficient:expr; $($k:literal)*) => {{
            $(if $k + 1 < M {
                x[$k] = $coefficient($k).add_product(r, $coefficient($k + M));
            } else if $k < M {
                x[$k] = $coefficient($k);
            })*
        }};
    }
    match y {
        Some(b) => set!(|s| coefficient(&a, b, s); 0 1 2 3 4),
        None => set!(|s| square_coefficient(&a, s); 0 1 2 3 4),
    }
}

/// Coefficient `s` of a * b.
#[inline(always)]
fn coefficient<const M: usize>(a: &[Four; M], b: &[Four; M], s: usize) -> Four {
    let first = s.saturating_sub(M - 1);
    let mut sum = a[first].mul(b[s - first]);
    for i in first + 1..=s.min(M - 1) {
        sum = sum.add_product(a[i], b[s - i]);
    }
    sum
}

/// Coefficient `s` of a * a. The products of different numbers come up twice.
#[inline(always)]
fn square_coefficient<const M: usize>(a: &[Four; M], s: usize) -> Four {
    let first = s.saturating_sub(M - 1);
    let half = s / 2;
    let other = if s.is_multiple_of(2) { a[half] } else { a[half + 1].add(a[half + 1]) };
    let mut sum = a[half].mul(other);
    for (i, x) in a.iter().enumerate().take(half).skip(first) {
        sum = sum.add_product(*x, a[s - i].add(a[s - i]));
    }
    sum
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far a number is from e^(2 pi i * turns), in units of 2^-53.
    fn error((re, im): (f64, f64), turns: f64) -> f64 {
        let (sin, cos) = (turns * std::f64::consts::TAU).sin_cos();
        (re - cos).hypot(im - sin) * 2f64.powi(53)
    }

    #[test]
    fn roots_are_as_exact_as_they_should_be() {
        // The angle and `sin_cos` may be wrong by some units, too.
        for i in 0..1000u64 {
            assert!(error(turn(i << 54), i as f64 / 1024.0) < 9.0, "{i}");
        }
        assert_eq!(turn(1 << 62), (0.0, 1.0));
        let blocks = 1 << 20;
        let limits = Limits::none();
        let roots = Roots::new(blocks, &limits).unwrap();
        let first_of_level = |q: usize| ((1 << q) - 1) / 3;
        assert_eq!(roots.0.len(), first_of_level(20));
        for q in (0..20).step_by(2) {
            // All of a short level, and every 65th of the longest one.
            for j in (0..1usize << q).step_by(1 + (1 << q >> 12)) {
                let reversed =
                    if q == 0 { 0 } else { j.reverse_bits() >> (usize::BITS as usize - q) };
                for (lane, &first) in FIRST.iter().enumerate() {
                    let c = first as f64 / 2f64.powi(64);
                    let angle = (c + reversed as f64) / 2f64.powi(q as i32 + 2);
                    for (power, root) in roots.0[first_of_level(q) + j].iter().enumerate() {
                        let angle = (angle * (power + 1) as f64).fract();
                        let error = error((root.re[lane], root.im[lane]), angle);
                        assert!(error < 7.2 + 8.0, "level {q}, block {j}: {error}");
                    }
                }
            }
        }
    }
}
