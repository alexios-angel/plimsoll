//! Every pair of numbers with up to 6 bits, in every direction, against exact fractions.

use plimsoll_number::*;
use std::cmp::Ordering::{self, Equal, Greater, Less};

/// ±(above / below), or its square root.
#[derive(Clone, Copy)]
struct Exact {
    above: i128,
    below: i128,
    is_root: bool,
}

/// The rounded number as whole * 2^exponent, computed only with whole numbers.
fn expect(x: Exact, bits: u32, rounding: Round) -> (bool, i128, i64, Ordering) {
    let is_negative = x.above < 0;
    let mut exponent = 0;
    // The whole part of |x| * 2^-exponent, and how twice the rest compares with 1.
    let cut = |exponent: i64| -> (i128, Ordering, bool) {
        let twos = if x.is_root { 2 } else { 1 };
        let up = |power: i64| 1i128 << (power.max(0) * twos);
        let (above, below) = (x.above.abs() * up(-exponent), x.below * up(exponent));
        if !x.is_root {
            let (whole, rest) = (above / below, above % below);
            return (whole, (2 * rest).cmp(&below), rest == 0);
        }
        let whole = (above / below).isqrt();
        let middle = (2 * whole + 1) * (2 * whole + 1);
        (whole, (4 * above).cmp(&(middle * below)), whole * whole * below == above)
    };
    while cut(exponent).0 >= 1 << bits {
        exponent += 1;
    }
    while cut(exponent).0 < 1 << (bits - 1) {
        exponent -= 1;
    }
    let (whole, half, is_exact) = cut(exponent);
    if is_exact {
        return (is_negative, whole, exponent, Equal);
    }
    let grows = match rounding {
        Round::Nearest => half == Greater || half == Equal && whole % 2 == 1,
        Round::Zero => false,
        Round::Away => true,
        Round::Up => !is_negative,
        Round::Down => is_negative,
    };
    let direction = if grows == is_negative { Less } else { Greater };
    (is_negative, whole + i128::from(grows), exponent, direction)
}

/// The exponent as Plimsoll counts it: for a number below one.
fn top(whole: i128, exponent: i64) -> i64 {
    exponent + i64::from(128 - whole.leading_zeros())
}

fn check(name: &str, got: (Float, Ordering), exact: Exact, c: &Context) {
    let (is_negative, whole, exponent, direction) = expect(exact, c.precision as u32, c.rounding);
    let (out, given) = got;
    assert_eq!(out.precision(), c.precision);
    let (min, max) = (c.exponents.min(), c.exponents.max());
    let grown = if is_negative { Less } else { Greater };
    let place = top(whole, exponent);
    let case = || format!("{name} of {}/{} with {c:?}: {out:?}", exact.above, exact.below);
    assert!(out.is_negative() == is_negative, "{}", case());
    if place > max {
        let grows = given == grown;
        let wants = match c.rounding {
            Round::Nearest | Round::Away => true,
            Round::Zero => false,
            Round::Up => !is_negative,
            Round::Down => is_negative,
        };
        assert!(grows == wants && given != Equal, "{}", case());
        assert!(out.is_infinite() == grows && c.flags.overflow && c.flags.inexact, "{}", case());
        assert!(grows || out.exponent() == Some(max), "{}", case());
        assert!(grows || out.min_precision() == c.precision, "{}", case());
        return;
    }
    if place < min {
        // The smallest number is 2^(min - 1), and the middle to zero is half of it.
        let half = Float::from_digits(false, &[1], min - 2).unwrap();
        let size = Float::from_digits(false, &[whole as u64], exponent).unwrap();
        let is_above = size > half || size == half && direction != Equal && direction != grown;
        let grows = match c.rounding {
            Round::Nearest => is_above,
            Round::Away => true,
            Round::Zero => false,
            Round::Up => !is_negative,
            Round::Down => is_negative,
        };
        assert!(given == if grows { grown } else { grown.reverse() }, "{}", case());
        assert!(out.is_zero() != grows && c.flags.underflow && c.flags.inexact, "{}", case());
        assert!(!grows || out.exponent() == Some(min) && out.min_precision() == 1, "{}", case());
        return;
    }
    let want = Float::from_digits(is_negative, &[whole as u64], exponent).unwrap();
    assert!(out == want && given == direction, "{} instead of {want:?}", case());
    let flags = Flags { inexact: direction != Equal, ..Flags::default() };
    assert_eq!(c.flags, flags, "{}", case());
}

/// All numbers of up to 6 bits from 1 to 2^span, as whole numbers in units of 2^-5.
fn numbers(span: u32) -> impl Iterator<Item = i128> + Clone {
    (0..span).flat_map(|e| (32..64i128).map(move |m| m << e)).flat_map(|m| [m, -m])
}

fn float(x: i128) -> Float {
    let mut c = Context::new(6).unwrap();
    let size = x.unsigned_abs() as u64;
    from_integer(x < 0, &[size], -5, &mut c).unwrap().0
}

fn contexts() -> Vec<Context> {
    let mut list = Vec::new();
    for bits in 1..=6 {
        for rounding in Round::ALL {
            // In the last one, sums of two products with the same sign get close to the smallest number too.
            let narrow = |min, max| ExponentRange::new(min, max).unwrap();
            for range in [ExponentRange::default(), narrow(-1, 2), narrow(2, 5)] {
                let mut c = Context::new(bits).unwrap();
                (c.rounding, c.exponents) = (rounding, range);
                list.push(c);
            }
        }
    }
    list
}

#[test]
fn all_pairs() {
    let mut count = 0u64;
    let contexts = contexts();
    let list: Vec<(i128, Float)> = numbers(4).map(|x| (x, float(x))).collect();
    let quotient = |above: i128, below: i128| {
        let sign = below.signum();
        Exact { above: sign * above, below: sign * below, is_root: false }
    };
    for (x, a) in &list {
        for (y, b) in &list {
            for c in &contexts {
                let mut run = |name,
                               f: fn(&Float, &Float, &mut Context) -> Result<(Float, Ordering)>,
                               exact: Exact| {
                    let mut c = c.clone();
                    let got = f(a, b, &mut c).unwrap();
                    count += 1;
                    if exact.above == 0 {
                        let is_negative = c.rounding == Round::Down;
                        assert!(
                            got.0.is_zero() && got.0.is_negative() == is_negative && got.1 == Equal
                        );
                    } else {
                        check(name, got, exact, &c);
                    }
                };
                run("sum", add, quotient(x + y, 32));
                run("difference", sub, quotient(x - y, 32));
                run("product", mul, quotient(x * y, 1024));
                run("quotient", div, quotient(*x, *y));
            }
            assert_eq!(a.partial_cmp(b), Some(x.cmp(y)));
            if *x > 0 && *y > 0 {
                for c in &contexts {
                    let mut c = c.clone();
                    let got = hypot(a, b, &mut c).unwrap();
                    check(
                        "hypot",
                        got,
                        Exact { above: x * x + y * y, below: 1024, is_root: true },
                        &c,
                    );
                    count += 1;
                }
            }
        }
    }
    println!("{count} results from pairs");
}

#[test]
fn all_single_numbers() {
    let mut count = 0u64;
    for (x, c) in numbers(8).flat_map(|x| contexts().into_iter().map(move |c| (x, c))) {
        let a = float(x);
        let mut run = |name,
                       f: fn(&Float, &mut Context) -> Result<(Float, Ordering)>,
                       above,
                       below,
                       is_root| {
            let mut c = c.clone();
            check(name, f(&a, &mut c).unwrap(), Exact { above, below, is_root }, &c);
            count += 1;
        };
        run("the number", round, x, 32, false);
        run("negation", neg, -x, 32, false);
        run("square", sqr, x * x, 1024, false);
        if x > 0 {
            run("square root", sqrt, x, 32, true);
            run("reciprocal square root", rec_sqrt, 32, x, true);
        }
    }
    println!("{count} results from single numbers");
}

/// How a number in units of 1/32 is rounded to a whole one.
fn whole(x: i128, how: Whole) -> i128 {
    let (floor, rest) = (x.div_euclid(32), x.rem_euclid(32));
    let goes_up = match how {
        Whole::By(Round::Down) => false,
        Whole::By(Round::Up) => rest > 0,
        Whole::By(Round::Zero) => rest > 0 && x < 0,
        Whole::By(Round::Away) => rest > 0 && x > 0,
        Whole::By(Round::Nearest) => rest > 16 || rest == 16 && floor % 2 != 0,
        Whole::HalfAway => rest > 16 || rest == 16 && x > 0,
    };
    floor + i128::from(goes_up)
}

#[test]
fn all_ways_to_whole_numbers() {
    let mut count = 0u64;
    // Numbers below one, too.
    for x in numbers(8).chain((1..32).flat_map(|x| [x, -x])) {
        let a = float(x);
        for how in Round::ALL.map(Whole::By).into_iter().chain([Whole::HalfAway]) {
            let mut c = Context::new(20).unwrap();
            let expected = whole(x, how);
            let order = (32 * expected).cmp(&x);
            let (out, direction) = to_whole(&a, how, &mut c).unwrap();
            let digits = [expected.unsigned_abs() as u64];
            assert_eq!(out, Float::from_digits(expected < 0, &digits, 0).unwrap(), "{x} {how:?}");
            assert_eq!((direction, out.is_negative()), (order, x < 0), "{x} {how:?}");
            assert_eq!(c.flags.inexact, order != Equal, "{x} {how:?}");
            if let Whole::By(rounding) = how {
                let mut c = Context::new(20).unwrap();
                c.rounding = rounding;
                let ((is_negative, digits), direction) = to_integer(&a, &mut c).unwrap();
                assert!(digits.last() != Some(&0) && is_negative == (expected < 0));
                let size = digits.first().map_or(0, |&digit| i128::from(digit));
                assert_eq!((size, digits.len() < 2), (expected.abs(), true), "{x} {how:?}");
                assert_eq!((direction, c.flags.inexact), (order, order != Equal), "{x} {how:?}");
                assert_eq!(i128::from(to_i64(&a, &mut c)), expected);
            }
            count += 1;
        }
    }
    println!("{count} results from whole numbers");
}

#[test]
fn all_triples_of_three_bits() {
    let mut count = 0u64;
    let list: Vec<i128> =
        (0..5).flat_map(|e| (4..8).map(move |m| m << (e + 2))).flat_map(|m| [m, -m]).collect();
    let floats: Vec<Float> = list.iter().map(|&x| float(x)).collect();
    for (x, a) in list.iter().zip(&floats) {
        for (y, b) in list.iter().zip(&floats) {
            for (z, d) in list.iter().zip(&floats) {
                for c in contexts().iter().filter(|c| c.precision < 4) {
                    for (name, f, above) in [
                        ("fma", fma as fn(&_, &_, &_, &mut _) -> _, x * y + 32 * z),
                        ("fms", fms, x * y - 32 * z),
                        (
                            "sum",
                            |a: &Float, b: &Float, d: &Float, c: &mut Context| {
                                sum(&[a.clone(), b.clone(), d.clone()], c)
                            },
                            32 * (x + y + z),
                        ),
                        (
                            "dot",
                            |a: &Float, b: &Float, d: &Float, c: &mut Context| {
                                dot(&[a.clone(), d.clone()], &[b.clone(), a.clone()], c)
                            },
                            x * y + x * z,
                        ),
                        ("fmma", |a, b, d, c| fmma(a, b, d, a, c), x * y + z * x),
                        ("fmms", |a, b, d, c| fmms(a, b, d, a, c), x * y - z * x),
                    ] {
                        let mut c = c.clone();
                        let got: (Float, Ordering) = f(a, b, d, &mut c).unwrap();
                        count += 1;
                        if above == 0 {
                            assert!(
                                got.0.is_zero()
                                    && got.0.is_negative() == (c.rounding == Round::Down)
                            );
                        } else {
                            check(name, got, Exact { above, below: 1024, is_root: false }, &c);
                        }
                    }
                }
            }
        }
    }
    println!("{count} results from triples");
}

#[test]
fn all_remainders() {
    let mut count = 0u64;
    let list: Vec<(i128, Float)> = numbers(5).map(|x| (x, float(x))).collect();
    for ((x, a), (y, b)) in list.iter().flat_map(|a| list.iter().map(move |b| (a, b))) {
        // Twice the quotient, rounded down, tells on which side of the middle it is.
        let (down, twice) = (x.abs() / y.abs(), 2 * x.abs() / y.abs());
        let is_tie = 2 * x.abs() % y.abs() == 0 && twice % 2 == 1;
        let near = if is_tie { down + down % 2 } else { (twice + 1) / 2 };
        let sign = x.signum() * y.signum();
        for (name, f, quotient) in [
            ("fmod", fmod_quotient as fn(&_, &_, &mut _) -> _, sign * down),
            ("remainder", remainder_quotient, sign * near),
        ] {
            let above = x - quotient * y;
            for mut c in contexts() {
                let (rest, given, direction): (Float, i64, _) = f(a, b, &mut c).unwrap();
                assert_eq!(i128::from(given), quotient, "{name} of {x} and {y}");
                count += 1;
                if above == 0 {
                    let is_right = rest.is_zero() && rest.is_negative() == (*x < 0);
                    assert!(is_right && direction == Equal, "{name} of {x} and {y}: {rest:?}");
                } else {
                    check(name, (rest, direction), Exact { above, below: 32, is_root: false }, &c);
                }
            }
        }
    }
    println!("{count} remainders");
}

#[test]
fn all_neighbours() {
    let mut count = 0u64;
    for bits in 1..=6 {
        let mut c = Context::new(bits).unwrap();
        c.exponents = ExponentRange::new(-1, 2).unwrap();
        let mut make = |is_negative, size, exponent: i64| {
            from_integer(is_negative, &[size], exponent - bits as i64, &mut c).unwrap().0
        };
        // Every number that there is, from the smallest to the largest.
        let mut all = vec![Float::zero(false)];
        for exponent in -1..=2 {
            all.extend((1 << (bits - 1)..1 << bits).map(|size| make(false, size, exponent)));
        }
        // The number beside it has the precision that it has itself.
        all.push(round(&Float::infinity(false), &mut c).unwrap().0);
        let below: Vec<Float> = all[1..].iter().rev().map(|x| x.clone().negated()).collect();
        all.splice(0..0, below);
        for pair in all.windows(2) {
            let (low, high) = (&pair[0], &pair[1]);
            let up = next_above(low, &mut c).unwrap();
            assert!(&up == high && up.is_negative() == low.is_negative(), "above {low:?}: {up:?}");
            let down = next_below(high, &mut c).unwrap();
            let is_right =
                &down == low && (down.is_negative() == high.is_negative() || high.is_zero());
            assert!(is_right, "below {high:?}: {down:?}");
            assert_eq!(c.flags, Flags::default());
            count += 2;
        }
    }
    println!("{count} neighbours");
}
