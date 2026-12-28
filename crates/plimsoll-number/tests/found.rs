//! Questions that were once answered wrongly. Comparisons with MPFR found most of them, and reviews the others.

use plimsoll_number::*;
use std::cmp::Ordering;
use std::slice::from_ref;

fn power(is_negative: bool, exponent: i64) -> Float {
    Float::from_digits(is_negative, &[1], exponent).unwrap()
}

/// The sum starts with empty digits, and is a power of two minus a tiny number.
#[test]
fn a_sum_just_below_a_power_of_two() {
    let list = [power(false, 1381), power(true, -3)];
    let mut c = Context::new(128).unwrap();
    for (rounding, is_power) in [(Round::Away, true), (Round::Nearest, true), (Round::Zero, false)]
    {
        c.rounding = rounding;
        let (x, direction) = sum(&list, &mut c).unwrap();
        assert_eq!((x == list[0], direction.is_gt()), (is_power, is_power), "{rounding:?}");
        assert_eq!(x.exponent(), Some(if is_power { 1382 } else { 1381 }));
    }
}

/// Zero plus a fraction is the fraction.
#[test]
fn zero_and_a_fraction() {
    let mut c = Context::new(53).unwrap();
    let third = Fraction::new(false, &[1], &[3]).unwrap();
    let (x, _) = add_fraction(&Float::zero(true), &third, &mut c).unwrap();
    assert_eq!(x.to_f64(Round::Nearest), 1.0 / 3.0);
}

/// The precision of a context is a public field, so someone can set it to 0 after the context was made. Neither short
/// ways nor results without digits may let that through.
#[test]
fn a_precision_of_zero_is_refused() {
    let mut c = Context::new(53).unwrap();
    c.precision = 0;
    let one = Float::from(1);
    assert!(add(&one, &one, &mut c).is_err());
    assert!(sub(&one, &Float::from(3), &mut c).is_err());
    assert!(mul(&one, &one, &mut c).is_err());
    assert!(div(&one, &Float::from(3), &mut c).is_err());
    assert!(sqrt(&Float::from(2), &mut c).is_err());
    assert!(rec_sqrt(&Float::from(2), &mut c).is_err());
    assert!(sum(from_ref(&one), &mut c).is_err());
    assert!(dot(from_ref(&one), from_ref(&one), &mut c).is_err());
    assert!(from_f64(0.1, &mut c).is_err());
    assert!(from_integer(false, &[3], 0, &mut c).is_err());
    assert!(from_fraction(false, &[1], &[3], &mut c).is_err());
    assert!(to_whole(&Float::from(2.5), Whole::HalfAway, &mut c).is_err());
    assert!(round(&one, &mut c).is_err());
    let (zero, infinity) = (Float::zero(false), Float::infinity(false));
    assert!(add(&zero, &zero, &mut c).is_err());
    assert!(sub(&one, &one, &mut c).is_err());
    assert!(mul(&zero, &one, &mut c).is_err());
    assert!(div(&one, &zero, &mut c).is_err());
    assert!(sqrt(&infinity, &mut c).is_err());
    assert!(rec_sqrt(&Float::nan(), &mut c).is_err());
    assert!(sum(&[], &mut c).is_err());
    assert!(fmod(&one, &one, &mut c).is_err());
    assert!(from_f64(0.0, &mut c).is_err());
    assert!(from_text("nan", 10, &mut c).is_err());
    assert!(to_whole(&zero, Whole::HalfAway, &mut c).is_err());
}

/// The number above the line was written before there turned out to be no room for the one below.
#[test]
fn a_fraction_after_an_error() {
    let mut c = Context::new(53).unwrap();
    c.limits = Limits::none().with_bytes(1 << 20);
    let mut out = Ratio::default();
    let far = Float::from_digits(false, &[7], -(1 << 40)).unwrap();
    assert!(to_fraction_to(&mut out, &far, &mut c).is_err());
    assert_eq!(out, (false, vec![], vec![1]));
}

/// Two such numbers have a product whose exponent doesn't fit into a word.
#[test]
fn a_number_outside_of_every_range_is_refused() {
    let (min, max) = (ExponentRange::WIDEST.min(), ExponentRange::WIDEST.max());
    for exponent in [i64::MIN, min - 3, max - 1, i64::MAX] {
        assert!(Float::from_digits(false, &[3], exponent).is_err(), "{exponent}");
    }
    let ends =
        [min - 2, max - 2].map(|exponent| Float::from_digits(false, &[3], exponent).unwrap());
    assert_eq!(ends.map(|x| x.exponent()), [Some(min), Some(max)]);
}

/// A long number that becomes zero or infinite keeps its memory for later. A sum that looks only at the digits must
/// not take it for a regular number. A test inside the crate found this before any release did.
#[test]
fn a_long_number_that_was_reused_for_zero() {
    let mut c = Context::new(640).unwrap();
    let third = div(&Float::from(1), &Float::from(3), &mut c).unwrap().0;
    let mut x = third.clone();
    sub_to(&mut x, &third, &third, &mut c).unwrap();
    assert!(x.is_zero());
    assert_eq!(add(&x, &third, &mut c).unwrap().0, third);
    div_to(&mut x, &third, &Float::zero(false), &mut c).unwrap();
    assert!(x.is_infinite() && add(&x, &third, &mut c).unwrap().0.is_infinite());
}

/// All ones, rounded up to a power of two that the exponent range doesn't have. MPFR leaves this undefined.
#[test]
fn a_subnormal_number_can_overflow() {
    let x = Float::from_digits(false, &[u64::MAX; 4], 50 - 256).unwrap();
    let mut c = Context::new(256).unwrap();
    c.exponents = ExponentRange::new(-50, 50).unwrap();
    let (y, direction) = subnormalize(&x, Ordering::Equal, &mut c).unwrap();
    assert!(y.is_infinite() && direction.is_gt() && c.flags.overflow && c.flags.underflow);
    c.rounding = Round::Down;
    let (y, direction) = subnormalize(&x, Ordering::Equal, &mut c).unwrap();
    assert_eq!((y.exponent(), y.min_precision(), direction), (Some(50), 101, Ordering::Less));
}

/// Zero times infinity has no value, wherever the product occurs.
#[test]
fn zero_times_infinity_is_nan() {
    let mut c = Context::new(53).unwrap();
    let one = Float::from(1);
    for (is_negative, other) in [(false, false), (false, true), (true, false), (true, true)] {
        let (zero, infinity) = (Float::zero(is_negative), Float::infinity(other));
        for (a, b) in [(&zero, &infinity), (&infinity, &zero)] {
            let results = [
                mul(a, b, &mut c),
                fma(a, b, &one, &mut c),
                fms(a, b, &one, &mut c),
                fmma(a, b, &one, &one, &mut c),
                fmms(&one, &one, a, b, &mut c),
                dot(std::slice::from_ref(a), std::slice::from_ref(b), &mut c),
            ];
            for (i, result) in results.into_iter().enumerate() {
                assert!(result.unwrap().0.is_nan(), "{i}: {a:?} * {b:?}");
            }
        }
    }
}
