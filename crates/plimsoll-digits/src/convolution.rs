//! Products of long lists through the transform: modulo a few primes first, and then the true numbers
//! from their remainders.
//!
//! From Sorrel, crates/sorrel-word/src/convolution.rs (Alexios Angel, 2026, LGPL-3.0-or-later), for
//! products of numbers only.

use crate::transform::{Arithmetic, Fastest, Table, length};
use plimsoll_base::{Limits, Result};

/// A large number, cut into coefficients of so many bits.
struct Cuts<'a> {
    digits: &'a [u64],
    width: usize,
}

impl Cuts<'_> {
    fn count(&self) -> usize {
        (64 * self.digits.len()).div_ceil(self.width)
    }

    fn load<A: Arithmetic>(&self, table: &Table<A>, out: &mut [A::Value]) {
        let digit = |i: usize| u128::from(self.digits.get(i).copied().unwrap_or(0));
        let mask = u64::MAX >> (64 - self.width);
        for (i, out) in out.iter_mut().enumerate() {
            let place = i * self.width;
            let two = digit(place / 64) | digit(place / 64 + 1) << 64;
            *out = table.arithmetic.load((two >> (place % 64)) as u64 & mask);
        }
    }
}

/// Products of two polynomials modulo several primes.
struct Engine<A: Arithmetic> {
    tables: Vec<Table<A>>,
    points: usize,
}

/// How large numbers can be so that these many primes tell them apart, in bits. Two bits are left over
/// for `Joiner`.
fn capacity<A: Arithmetic>(primes: usize) -> usize {
    (A::BITS * primes as f64) as usize - 2
}

/// How many places are turned into words at once.
const BLOCK: usize = 64;

impl<A: Arithmetic> Engine<A> {
    fn new(coefficients: usize, primes: usize) -> Engine<A> {
        let points = length(coefficients);
        let tables = A::PRIMES[..primes].iter().map(|&p| Table::new(p, points)).collect();
        Engine { tables, points }
    }

    /// The bytes for the lists of values, which are by far the largest part.
    fn bytes(coefficients: usize, primes: usize) -> usize {
        (primes + 2) * length(coefficients) * size_of::<A::Value>()
    }

    fn values(&self, table: &Table<A>, a: &Cuts<'_>, limits: &Limits) -> Result<Vec<A::Value>> {
        let mut x = vec![A::Value::default(); self.points];
        a.load(table, &mut x[..a.count()]);
        table.forward(&mut x, a.count(), limits)?;
        Ok(x)
    }

    /// The remainders of the product modulo each prime, times the factor that `Joiner` wants. There is
    /// no second factor when a number is squared.
    fn product(
        &self,
        a: &Cuts<'_>,
        b: Option<Cuts<'_>>,
        limits: &Limits,
    ) -> Result<Vec<Vec<A::Value>>> {
        let mut results = Vec::with_capacity(self.tables.len());
        for (i, table) in self.tables.iter().enumerate() {
            let mut x = self.values(table, a, limits)?;
            let y = b.as_ref().map(|b| self.values(table, b, limits)).transpose()?;
            multiply_values(table, &mut x, y.as_deref(), self.share(i));
            table.backward(&mut x, limits)?;
            results.push(x);
        }
        Ok(results)
    }

    /// The inverse of the product of all other primes.
    fn share(&self, i: usize) -> u64 {
        let p = self.tables[i].prime;
        let others =
            self.tables.iter().map(|table| table.prime.value()).filter(|&q| q != p.value());
        p.inverse(others.fold(1, |all, q| p.mul(all, p.reduce(q))))
    }

    /// The remainders of some neighbours as words, one row for each prime.
    fn words(&self, lists: &[Vec<A::Value>], start: usize) -> [[u64; BLOCK]; 8] {
        let mut words = [[0; BLOCK]; 8];
        for ((row, list), table) in words.iter_mut().zip(lists).zip(&self.tables) {
            for (word, &x) in row.iter_mut().zip(&list[start..]) {
                *word = table.arithmetic.store(x);
            }
        }
        words
    }
}

/// The product at each point, times what undoes the transform.
fn multiply_values<A: Arithmetic>(
    table: &Table<A>,
    x: &mut [A::Value],
    y: Option<&[A::Value]>,
    share: u64,
) {
    let f = table.arithmetic;
    let mut place = 0;
    for (count, scale) in table.scales(x.len()) {
        let scale = f.root(table.prime.mul(scale, share));
        let part = &mut x[place..place + count];
        match y {
            Some(y) => part
                .iter_mut()
                .zip(&y[place..])
                .for_each(|(x, &y)| *x = f.product(f.mul(*x, scale), y)),
            None => part.iter_mut().for_each(|x| *x = f.product(f.mul(*x, scale), *x)),
        }
        place += count;
    }
}

/// Finds a number x from its remainders modulo the primes p.
///
/// Let P be the product of all primes, and let t be x / (P / p) modulo p. Then x is the sum of all
/// t * (P / p), minus a multiple of P. The sum of all t / p says which multiple: it is x / P plus a whole
/// number, and x / P is known to be small.
struct Joiner<const WORDS: usize> {
    /// The products of all other primes, for each prime.
    others: Vec<[u64; WORDS]>,
    reciprocals: Vec<f64>,
    /// 0, 1, 2, ... times the product of all primes.
    multiples: Vec<[u64; WORDS]>,
}

fn product_of<const WORDS: usize>(numbers: impl Iterator<Item = u64>) -> [u64; WORDS] {
    let mut all = [0; WORDS];
    all[0] = 1;
    for number in numbers {
        let mut carry = 0;
        for digit in &mut all {
            (*digit, carry) = u64::carrying_mul(*digit, number, carry);
        }
    }
    all
}

/// Rounding errors are far below this, and the numbers are at most a quarter of the way to 1.
const TINY: f64 = 1e-6;

impl<const WORDS: usize> Joiner<WORDS> {
    fn new(primes: &[u64]) -> Joiner<WORDS> {
        let others = |p: &u64| product_of(primes.iter().copied().filter(|q| q != p));
        let all = product_of(primes.iter().copied());
        let mut multiples = vec![[0; WORDS]];
        for i in 0..primes.len() {
            let mut next = multiples[i];
            add(&mut next, &all);
            multiples.push(next);
        }
        Joiner {
            others: primes.iter().map(others).collect(),
            reciprocals: primes.iter().map(|&p| 1.0 / p as f64).collect(),
            multiples,
        }
    }

    /// The number itself, from 0 to P / 4. Its remainders are at one place of all rows.
    #[inline(always)]
    fn join(&self, words: &[[u64; BLOCK]; 8], place: usize) -> [u64; WORDS] {
        let mut sum = [0u64; WORDS];
        let mut wraps = TINY;
        for ((row, other), reciprocal) in words.iter().zip(&self.others).zip(&self.reciprocals) {
            let t = row[place % BLOCK];
            wraps += t as f64 * reciprocal;
            let mut carry = 0;
            for (sum, &digit) in sum.iter_mut().zip(other) {
                (*sum, carry) = digit.carrying_mul_add(t, *sum, carry);
            }
        }
        subtract(&mut sum, &self.multiples[wraps as usize]);
        sum
    }
}

#[inline(always)]
fn add<const WORDS: usize>(sum: &mut [u64; WORDS], b: &[u64; WORDS]) {
    let mut carry = false;
    for (sum, &b) in sum.iter_mut().zip(b) {
        (*sum, carry) = sum.carrying_add(b, carry);
    }
}

#[inline(always)]
fn subtract<const WORDS: usize>(sum: &mut [u64; WORDS], b: &[u64; WORDS]) {
    let mut borrow = false;
    for (sum, &b) in sum.iter_mut().zip(b) {
        (*sum, borrow) = sum.borrowing_sub(b, borrow);
    }
}

fn bits(n: usize) -> usize {
    (usize::BITS - n.leading_zeros()) as usize
}

/// The product of two large numbers, given by their digits of 64 bits, lowest first. `out` has room for
/// the digits of both.
pub(crate) fn multiply_digits(
    out: &mut [u64],
    a: &[u64],
    b: &[u64],
    limits: &Limits,
) -> Result<()> {
    multiply_digits_with::<Fastest>(out, a, b, limits)
}

/// The best way to cut a product of so many digits: a number of primes, and the bits of a coefficient,
/// at most 64. The fewest points for all primes together win.
fn best_cut<A: Arithmetic>(digits: usize) -> (usize, usize) {
    // The number of points depends on the width, but its logarithm hardly does.
    let count = bits(2 * digits + 16) + 1;
    let cut = |primes| (primes, ((capacity::<A>(primes) - count) / 2).min(64));
    let cost = |&(primes, width): &(usize, usize)| primes * length((64 * digits).div_ceil(width));
    [cut(2), cut(3)].into_iter().min_by_key(cost).unwrap_or(cut(3))
}

fn multiply_digits_with<A: Arithmetic>(
    out: &mut [u64],
    a: &[u64],
    b: &[u64],
    limits: &Limits,
) -> Result<()> {
    let (primes, width) = best_cut::<A>(a.len() + b.len());
    let count = (64 * (a.len() + b.len())).div_ceil(width);
    let _room = limits.room(Engine::<A>::bytes(count, primes))?;
    let engine = Engine::<A>::new(count, primes);
    let second = (!std::ptr::eq(a, b)).then_some(Cuts { digits: b, width });
    let lists = engine.product(&Cuts { digits: a, width }, second, limits)?;
    out.fill(0);
    add_up(out, &engine, &lists, (count, width));
    Ok(())
}

/// Adds the coefficients up at their places. What doesn't fit into one place goes on to the next.
fn add_up<A: Arithmetic>(
    out: &mut [u64],
    engine: &Engine<A>,
    lists: &[Vec<A::Value>],
    (count, width): (usize, usize),
) {
    let joiner = Joiner::<3>::new(&A::PRIMES[..lists.len()]);
    let mut carry = [0u64; 3];
    for start in (0..count).step_by(BLOCK) {
        let words = engine.words(lists, start);
        for place in start..count.min(start + BLOCK) {
            add(&mut carry, &joiner.join(&words, place));
            put(out, place * width, width, &mut carry);
        }
    }
}

/// Moves the lowest bits of a number to their place in `out`, where there are zeros so far.
#[inline(always)]
fn put(out: &mut [u64], place: usize, width: usize, number: &mut [u64; 3]) {
    let part = u128::from(number[0] & u64::MAX >> (64 - width)) << (place % 64);
    if let Some(out) = out.get_mut(place / 64) {
        *out |= part as u64;
    }
    if let Some(out) = out.get_mut(place / 64 + 1) {
        *out |= (part >> 64) as u64;
    }
    let [a, b, c] = *number;
    let up = 64 - width;
    *number = match width {
        64 => [b, c, 0],
        _ => [a >> width | b << up, b >> width | c << up, c >> width],
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transform::{Float, Whole};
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

    fn check_digits<A: Arithmetic>(a: &[u64], b: &[u64]) {
        let mut out = vec![7; a.len() + b.len()];
        multiply_digits_with::<A>(&mut out, a, b, &Limits::none()).unwrap();
        assert_eq!(out, schoolbook(a, b), "{} by {} digits", a.len(), b.len());
        let mut square = vec![7; 2 * a.len()];
        multiply_digits_with::<A>(&mut square, a, a, &Limits::none()).unwrap();
        assert_eq!(square, schoolbook(a, a), "square of {} digits", a.len());
    }

    #[test]
    fn products_of_digits() {
        let mut random = Random::new(8);
        for (la, lb) in [(1, 1), (2, 1), (7, 9), (40, 41), (100, 3), (300, 299), (1000, 777)] {
            for kind in 0..3 {
                let (a, b) = (random.digits(la, kind), random.digits(lb, kind));
                check_digits::<Float>(&a, &b);
                check_digits::<Whole>(&a, &b);
            }
        }
    }

    #[test]
    fn memory_is_limited() {
        let a = vec![1; 1 << 14];
        let mut out = vec![0; 1 << 15];
        let limits = Limits::none().with_bytes(100_000);
        assert!(multiply_digits(&mut out, &a, &a, &limits).is_err());
    }
}
