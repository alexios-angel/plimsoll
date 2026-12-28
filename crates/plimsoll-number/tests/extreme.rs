//! Numbers at both ends of the widest exponent range. Sums and differences of their exponents nearly fill a word.
//!
//! No operation may overflow there, which a debug build would answer with a panic, and different ways to the same
//! result have to agree.

use plimsoll_number::*;
use std::cmp::Ordering;
use std::slice::from_ref;

const WIDEST: ExponentRange = ExponentRange::WIDEST;

fn widest(precision: u64) -> Context {
    let mut c = Context::new(precision).unwrap();
    c.exponents = WIDEST;
    c
}

/// The largest power of two that a number can be.
fn top() -> Float {
    Float::from_digits(false, &[1], WIDEST.max() - 1).unwrap()
}

/// Steps on the way to a result may leave the widest range, although the result itself doesn't.
#[test]
fn steps_beyond_the_widest_range() {
    let c = &mut widest(53);
    // Whole numbers with zeros above their highest bit.
    assert_eq!(from_integer(false, &[1], WIDEST.max() - 1, c), Ok((top(), Ordering::Equal)));
    let quarter = Float::from_digits(false, &[1], WIDEST.max() - 3).unwrap();
    let three = Float::from_digits(false, &[3], WIDEST.max() - 3).unwrap();
    assert_eq!(fmod(&top(), &three, c), Ok((quarter, Ordering::Equal)));
    // The number times the denominator of a fraction, or a number that is rounded up to a power of two.
    let third = Fraction::new(false, &[1], &[3]).unwrap();
    assert_eq!(add_fraction(&top(), &third, c), Ok((top(), Ordering::Less)));
    let ones = Float::from_digits(false, &[u64::MAX], WIDEST.max() - 64).unwrap();
    let half = Float::from(0.5);
    let found = fraction_and_exponent(&ones, c).unwrap();
    assert_eq!(found, (half, WIDEST.max() + 1, Ordering::Greater));
    assert_eq!(c.flags, Flags { inexact: true, ..Flags::default() });
}

/// The exponent of a sum of products can fill a whole word.
#[test]
fn a_sum_of_the_largest_products() {
    let c = &mut widest(53);
    let ones = Float::from_digits(false, &[u64::MAX], WIDEST.max() - 64).unwrap();
    let small = Float::from_digits(false, &[1 << 63], WIDEST.max() - 127).unwrap();
    let (a, b) = ([ones.clone(), ones.clone(), top()], [ones.clone(), ones, small]);
    let (x, direction) = dot(&a, &b, c).unwrap();
    assert!(x.is_infinite() && direction.is_gt() && c.flags.overflow);
}

/// Four numbers with each exponent: a power of two, a negative one, one with bits at both ends, and a long one.
fn ends() -> Vec<Float> {
    let c = widest(53);
    let (min, max) = (WIDEST.min(), WIDEST.max());
    let exponents = [min, min + 1, min + 63, -1, 0, 1, max - 63, max - 1, max];
    let mut sizes = vec![Float::from(1), Float::from(-1.25), Float::from(1.0 + f64::EPSILON)];
    sizes.push(Float::from_digits(false, &[3; 16], 0).unwrap());
    let pairs = exponents.iter().flat_map(|&e| sizes.iter().map(move |x| (x, e)));
    pairs.map(|(x, e)| with_exponent(x, e, &c).unwrap()).collect()
}

/// Every precision with its own code, all roundings, and ranges at both ends.
fn contexts() -> Vec<Context> {
    let (min, max) = (WIDEST.min(), WIDEST.max());
    let ranges = [(min, max), (1 - (1 << 30), (1 << 30) - 1), (5, 5), (min, min), (max, max)];
    let mut contexts = vec![];
    for (min, max) in ranges {
        for precision in [1, 53, 64, 200, 1024] {
            for rounding in Round::ALL {
                let mut c = Context::new(precision).unwrap();
                (c.exponents, c.rounding) = (ExponentRange::new(min, max).unwrap(), rounding);
                contexts.push(c);
            }
        }
    }
    contexts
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

#[test]
fn two_ways_agree() {
    let (ends, one) = (ends(), Float::from(1));
    for (i, c) in contexts().iter().enumerate() {
        for a in &ends {
            let square = answer(c, |c| mul(a, a, c));
            assert_eq!(answer(c, |c| sqr(a, c)), square);
            assert_eq!(answer(c, |c| sum(from_ref(a), c)), answer(c, |c| round(a, c)));
            for b in &ends {
                let what = format!("{a:?} {b:?} {c:?}");
                let product = answer(c, |c| mul(a, b, c));
                assert_eq!(answer(c, |c| dot(from_ref(a), from_ref(b), c)), product, "{what}");
                let total = answer(c, |c| add(a, b, c));
                assert_eq!(answer(c, |c| sum(&[a.clone(), b.clone()], c)), total, "{what}");
                assert_eq!(answer(c, |c| fmma(a, &one, &one, b, c)), total, "{what}");
            }
        }
        // Three numbers at a time are many, so each context takes other ones.
        let few: Vec<&Float> = ends.iter().skip(i % 5).step_by(5).collect();
        for (a, b, z) in few
            .iter()
            .flat_map(|a| few.iter().map(move |b| (*a, *b)))
            .flat_map(|(a, b)| few.iter().map(move |z| (a, b, *z)))
        {
            let what = format!("{a:?} {b:?} {z:?} {c:?}");
            let list = |x: &Float, y: &Float| [x.clone(), y.clone()];
            let fused = answer(c, |c| fma(a, b, z, c));
            assert_eq!(answer(c, |c| dot(&list(a, z), &list(b, &one), c)), fused, "{what}");
            let fused = answer(c, |c| fmms(a, b, z, a, c));
            let minus = a.clone().negated();
            assert_eq!(answer(c, |c| dot(&list(a, z), &list(b, &minus), c)), fused, "{what}");
        }
    }
}

/// A quotient has the exponent that follows from its two numbers, or is out of range.
#[test]
fn quotients_and_roots() {
    let ends = ends();
    for c in contexts() {
        for a in &ends {
            for b in &ends {
                let mut near = c.clone();
                near.exponents = WIDEST;
                let small = |x: &Float, c: &Context| with_exponent(x, 0, c).unwrap();
                let (quotient, _) = div(&small(a, &near), &small(b, &near), &mut near).unwrap();
                let exponent = |x: &Float| i128::from(x.exponent().unwrap());
                let wanted = exponent(&quotient) + exponent(a) - exponent(b);
                let (kind, _, found, digits, _, flags) = answer(&c, |c| div(a, b, c));
                assert_eq!(flags.overflow, wanted > c.exponents.max().into(), "{a:?} {b:?} {c:?}");
                assert_eq!(flags.underflow, wanted < c.exponents.min().into(), "{a:?} {b:?} {c:?}");
                if !flags.overflow && !flags.underflow {
                    assert_eq!((kind, &digits[..]), (Kind::Regular, quotient.digits()));
                    assert_eq!(found.map(i128::from), Some(wanted));
                }
            }
            // The rest only has to come back.
            let c = &mut c.clone();
            let _ = (sqrt(a, c), rec_sqrt(a, c), next_above(a, c), next_below(a, c));
            let _ = (scale(a, i64::MIN, c), scale(a, i64::MAX, c), fraction_of(a, c), split(a, c));
            let _ = (to_i64(a, c), a.to_f64(Round::Nearest), fraction_and_exponent(a, c));
            let _ = (to_whole(a, Whole::HalfAway, c), subnormalize(a, Ordering::Equal, c));
            let _ = (hypot(a, a, c), dim(a, &ends[0], c), to_integer_and_exponent(a, c));
        }
    }
}
