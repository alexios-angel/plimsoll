//! Different ways to the same result agree, for numbers of any length.

use plimsoll_base::Random;
use plimsoll_number::*;
use std::cmp::Ordering;

/// A number of up to 24 digits, most of which are often all 0 or all 1, with an exponent of up to `span`.
fn number(random: &mut Random, span: u64) -> Float {
    let count = 1 + random.below(24);
    let kind = random.below(3);
    let digits = random.digits(count, kind);
    let exponent = (random.word() % (2 * span + 1)) as i64 - span as i64 - 64 * count as i64;
    let x = Float::from_digits(random.word() & 1 == 1, &digits, exponent).unwrap();
    if x.is_regular() { x } else { Float::from(-1.5) }
}

fn context(random: &mut Random, bits: usize) -> Context {
    let mut c = Context::new(1 + random.below(bits) as u64).unwrap();
    c.rounding = Round::ALL[random.below(5)];
    c
}

type Answer = (Kind, bool, Option<i64>, Vec<u64>, Ordering, Flags);

/// What an operation gives, with the flags that it raises.
fn answer(
    c: &Context,
    operation: impl FnOnce(&mut Context) -> Result<(Float, Ordering)>,
) -> Answer {
    let mut c = c.clone();
    let (x, direction) = operation(&mut c).unwrap();
    (x.kind(), x.is_negative(), x.exponent(), x.digits().to_vec(), direction, c.flags)
}

/// Rounding, and a product with 1 or a quotient of whole numbers, which general code computes.
#[test]
fn conversions_agree_with_products_and_quotients() {
    let (mut random, one) = (Random::new(1), Float::from(1));
    for i in 0..30_000 {
        let c = context(&mut random, [64, 256, 1100][i % 3]);
        let x = number(&mut random, 200);
        let product = answer(&c, |c| mul(&x, &one, c));
        assert_eq!(answer(&c, |c| round(&x, c)), product, "{x:?} {c:?}");
        let (exponent, count) = (x.exponent().unwrap(), 64 * x.digits().len() as i64);
        let from = |c: &mut Context| from_integer(x.is_negative(), x.digits(), exponent - count, c);
        assert_eq!(answer(&c, from), product, "{x:?} {c:?}");
        let double = f64::from_bits(random.word() >> (random.below(8) * random.below(8)));
        if double.is_finite() && double != 0.0 {
            let product = answer(&c, |c| mul(&Float::from(double), &one, c));
            assert_eq!(answer(&c, |c| from_f64(double, c)), product, "{double:?} {c:?}");
        }
        let y = number(&mut random, 200);
        let whole = |x: &Float| Float::from_digits(x.is_negative(), x.digits(), 0).unwrap();
        let quotient = answer(&c, |c| div(&whole(&x), &whole(&y).negated(), c));
        let is_negative = x.is_negative() == y.is_negative();
        let from = |c: &mut Context| from_fraction(is_negative, x.digits(), y.digits(), c);
        assert_eq!(answer(&c, from), quotient, "{x:?} {y:?} {c:?}");
    }
}

/// Whole numbers and fractions come back, and are rounded like numbers.
#[test]
fn whole_numbers_and_fractions_come_back() {
    let mut random = Random::new(2);
    let mut wide = Context::new(4000).unwrap();
    for i in 0..20_000 {
        let x = number(&mut random, [3, 70, 1600][i % 3]);
        let (is_negative, above, below) = to_fraction(&x, &mut wide).unwrap();
        assert_eq!(from_fraction(is_negative, &above, &below, &mut wide).unwrap().0, x);
        assert!(above[0] & 1 == 1 || below == [1], "{x:?} is not in lowest terms");
        for rounding in Round::ALL {
            let mut c = wide.clone();
            (c.rounding, c.flags) = (rounding, Flags::default());
            let ((is_negative, digits), direction) = to_integer(&x, &mut c).unwrap();
            let (whole, expected) = to_whole(&x, Whole::By(rounding), &mut wide).unwrap();
            let back = from_integer(is_negative, &digits, 0, &mut wide).unwrap().0;
            assert_eq!((&back, direction), (&whole, expected), "{x:?} {rounding:?}");
            assert_eq!(c.flags.inexact, !is_whole(&x), "{x:?} {rounding:?}");
        }
    }
}

/// The order of two numbers is the sign of their difference.
#[test]
fn comparisons_agree_with_differences() {
    let mut random = Random::new(3);
    let mut c = Context::new(1).unwrap();
    for i in 0..60_000 {
        let a = number(&mut random, 1);
        let mut b = number(&mut random, 1);
        if i % 2 == 0 {
            // The same number, or one that differs only far below.
            let mut digits = vec![0; random.below(3)];
            digits.extend_from_slice(a.digits());
            let place = random.below(digits.len());
            digits[place] ^= random.word() & random.word() & u64::from(i % 4 == 0);
            let exponent = a.exponent().unwrap() - 64 * digits.len() as i64;
            b = Float::from_digits(a.is_negative(), &digits, exponent).unwrap();
        }
        let (difference, _) = sub(&a, &b, &mut c).unwrap();
        let order = if difference.is_zero() {
            Ordering::Equal
        } else if difference.is_negative() {
            Ordering::Less
        } else {
            Ordering::Greater
        };
        assert_eq!(compare(&a, &b, &mut c), order, "{a:?} {b:?}");
        assert_eq!(compare(&b, &a, &mut c), order.reverse(), "{a:?} {b:?}");
        assert_eq!(compare_abs(&a.clone().negated(), &a, &mut c), Ordering::Equal);
        assert_eq!(a == b, order.is_eq());
    }
}

/// p / q / x is p / (q * x), and there, both sides are whole numbers.
#[test]
fn a_fraction_divided_agrees_with_a_quotient() {
    let mut random = Random::new(5);
    for i in 0..10_000 {
        let c = context(&mut random, [64, 256, 1100][i % 3]);
        let [p, q, x] = [(); 3].map(|()| number(&mut random, 200));
        let ratio = Fraction::new(p.is_negative(), p.digits(), q.digits()).unwrap();
        let whole = |x: &Float, sign| Float::from_digits(sign, x.digits(), 0).unwrap();
        let product = mul_exact(&whole(&q, false), &x);
        let quotient = answer(&c, |c| div(&whole(&p, p.is_negative()), &product, c));
        assert_eq!(
            answer(&c, |c| fraction_div(&ratio, &x, c)),
            quotient,
            "{p:?} {q:?} {x:?} {c:?}"
        );
    }
}

fn mul_exact(x: &Float, y: &Float) -> Float {
    let (product, direction) =
        mul(x, y, &mut Context::new(x.precision() + y.precision()).unwrap()).unwrap();
    assert_eq!(direction, Ordering::Equal);
    product
}
