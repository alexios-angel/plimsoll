//! Questions that look random. One in three is built to be hard: the result is exact, halfway between two
//! numbers or extremely close to one of those, or at the end of the exponent range.

use crate::Question;
use crate::operations::{OPERATIONS, Shape};
use plimsoll_base::Random;
use plimsoll_number::*;

/// What was asked, and whether it was built to be hard.
pub struct Made {
    /// The question.
    pub question: Question,
    /// Whether it is one of the hard ones.
    pub is_hard: bool,
}

/// Numbers in the questions have at most so many bits, except for a few.
const MOST_BITS: usize = 1000;

fn one_in(random: &mut Random, count: usize) -> bool {
    random.below(count) == 0
}

fn precision(random: &mut Random) -> u64 {
    let bits = match random.below(10) {
        0 | 1 => 1 + random.below(8),
        2 | 3 => 1 + random.below(130),
        4 => 53,
        5 => 64 * (1 + random.below(6)) - 1 + random.below(3),
        6 if one_in(random, 10) => 1 + random.below(20_000),
        _ => 1 + random.below(MOST_BITS),
    };
    bits as u64
}

fn exponent(random: &mut Random) -> i64 {
    let spread = [3, 20, 200, 3000][random.below(4)];
    random.below(2 * spread + 1) as i64 - spread as i64
}

/// Computes as if there were no limit to precision and exponents.
fn wide(precision: u64) -> Context {
    let mut c = Context::new(precision.max(1)).expect("the precision is not 0");
    c.exponents = ExponentRange::WIDEST;
    c
}

fn done<T, E: std::fmt::Display>(result: std::result::Result<T, E>) -> T {
    result.unwrap_or_else(|error| panic!("a question can't be made: {error}"))
}

fn regular(random: &mut Random, bits: u64) -> Float {
    let count = bits.div_ceil(64) as usize;
    let kind = random.below(5);
    let mut digits = random.digits(count, kind.saturating_sub(2));
    digits[count - 1] |= 1 << 63;
    let exponent = exponent(random) - 64 * count as i64;
    let mut c = wide(bits);
    c.rounding = Round::Zero;
    done(from_integer(random.below(2) == 0, &digits, exponent, &mut c)).0
}

fn number(random: &mut Random) -> Float {
    let bits = precision(random);
    let special = match random.below(60) {
        0 => Float::zero(false),
        1 => Float::zero(true),
        2 => Float::infinity(one_in(random, 2)),
        3 => Float::nan(),
        _ => return regular(random, bits),
    };
    done(round(&special, &mut wide(bits))).0
}

/// A result that is exact or halfway between two numbers of this precision.
fn target(random: &mut Random, bits: u64) -> Float {
    let longer = bits + random.below(3) as u64 % 2;
    let x = regular(random, longer);
    if one_in(random, 2) {
        return x;
    }
    // Setting the last bit makes sure that it is halfway.
    let last =
        done(Float::from_digits(x.is_negative(), &[1], x.exponent().unwrap_or(0) - longer as i64));
    let c = &mut wide(longer + 1);
    let odd = done(add(&done(scale(&x, -1, c)).0, &last, c)).0;
    done(round(&odd, &mut wide(longer))).0
}

/// Such a number, or one that is only a hair away.
fn near(random: &mut Random, bits: u64) -> Float {
    let x = target(random, bits);
    if one_in(random, 3) {
        return x;
    }
    let most = if one_in(random, 8) { 2000 } else { 140 };
    let distance = bits as i64 + 1 + random.below(most) as i64;
    let hair =
        done(Float::from_digits(one_in(random, 2), &[1], x.exponent().unwrap_or(0) - distance));
    done(add(&x, &hair, &mut wide(bits + distance as u64 + 3))).0
}

/// An operation that has as many digits as its exact result needs, but not more than some limit.
fn long(
    a: &Float,
    b: &Float,
    operation: fn(&Float, &Float, &mut Context) -> Result<(Float, std::cmp::Ordering)>,
) -> Float {
    let c = &mut wide(a.precision() + b.precision() + 6000);
    let (x, _) = done(operation(a, b, c));
    let bits = x.min_precision().max(1);
    done(round(&x, &mut wide(bits))).0
}

/// A number with few bits, so that products and quotients stay exact.
fn short(random: &mut Random, bits: u64) -> Float {
    let bits = 1 + random.below(bits.min(200) as usize) as u64;
    regular(random, bits)
}

/// Cuts a number off, so that exact inverse operations become ones that are only very close.
fn cut(random: &mut Random, x: Float, bits: u64) -> Float {
    let bits = bits + 1 + random.below(200) as u64;
    if x.precision() <= bits { x } else { done(round(&x, &mut wide(bits))).0 }
}

fn hard_operands(random: &mut Random, name: &str, count: usize, bits: u64) -> Vec<Float> {
    let goal = near(random, bits);
    let a = if one_in(random, 2) { short(random, bits) } else { regular(random, bits) };
    match (name, count) {
        ("add" | "dim", 2) => vec![a.clone(), long(&goal, &a, sub)],
        ("sub", 2) => vec![a.clone(), long(&a, &goal, sub)],
        ("mul", 2) => {
            let b = long(&goal, &a, div);
            vec![a, cut(random, b, bits)]
        }
        ("div", 2) => {
            let b = long(&goal, &a, mul);
            vec![cut(random, b, 2 * bits), a]
        }
        ("sqr", 1) => {
            let root = done(sqrt(&goal.clone().with_plus(), &mut wide(bits + 100))).0;
            vec![cut(random, root, bits)]
        }
        ("sqrt", 1) => vec![long(&goal, &goal, mul)],
        ("rec_sqrt", 1) => {
            let square = long(&goal, &goal, mul);
            let x = done(div(&Float::from(1), &square, &mut wide(2 * bits + 100))).0;
            vec![cut(random, x, bits)]
        }
        ("hypot", 2) if one_in(random, 2) => {
            let [three, four] = [3, 4].map(|n| long(&goal, &Float::from(n), mul));
            vec![three, four]
        }
        ("fma" | "fms", 3) => {
            let b = short(random, bits);
            let product = long(&a, &b, mul);
            let last =
                if name == "fma" { long(&goal, &product, sub) } else { long(&product, &goal, sub) };
            vec![a, b, last]
        }
        ("fmma" | "fmms", 4) => {
            let (b, d) = (short(random, bits), short(random, 60));
            let product = long(&a, &b, mul);
            let left = if name == "fmma" {
                long(&goal, &product, sub)
            } else {
                long(&product, &goal, sub)
            };
            let e = long(&left, &d, div);
            vec![a, b, d, e]
        }
        ("fmod" | "remainder" | "fmodquo" | "remquo", 2) => {
            // A whole multiple of a, or half of one more, and a little beside it.
            let times = Float::from(random.below(1000) as u64);
            let half = done(Float::from_digits(false, &[random.below(4) as u64], -1)).with_plus();
            let multiple = long(&a, &long(&times, &half, add), mul);
            let hair = scale(&goal, a.exponent().unwrap_or(0) - 100, &mut wide(goal.precision()));
            vec![if one_in(random, 2) { multiple } else { long(&multiple, &done(hair).0, add) }, a]
        }
        (_, 2) => {
            // For comparisons: equal numbers of different precisions, or nearly equal ones.
            let hair = long(&goal, &a, sub);
            let bits = goal.precision() + random.below(100) as u64;
            let same = done(round(&goal, &mut wide(bits))).0;
            vec![
                if one_in(random, 2) {
                    same
                } else {
                    long(&goal, &long(&hair, &Float::from(0.0), mul), add)
                },
                goal,
            ]
        }
        (_, count) => (0..count).map(|_| near(random, bits)).collect(),
    }
}

/// A number near a whole one, or near one and a half more.
fn near_whole(random: &mut Random) -> Float {
    let whole = Float::from(random.word() >> random.below(64));
    let half = done(Float::from_digits(false, &[random.below(2) as u64], -1));
    let sum = long(&whole, &half, add);
    let sum = if one_in(random, 2) { sum.negated() } else { sum };
    if one_in(random, 2) {
        return sum;
    }
    let hair = done(Float::from_digits(one_in(random, 2), &[1], -(random.below(200) as i64)));
    let x = long(&sum, &hair, add);
    if x.is_zero() { hair } else { x }
}

trait Plus {
    fn with_plus(self) -> Self;
}

impl Plus for Float {
    fn with_plus(self) -> Float {
        if self.is_negative() { self.negated() } else { self }
    }
}

fn list(random: &mut Random, bits: u64, is_hard: bool, is_dot: bool) -> Vec<Float> {
    let most = if one_in(random, 20) { 100 } else { 8 };
    let count = random.below(most);
    let mut first: Vec<Float> = (0..count).map(|_| number(random)).collect();
    if !is_hard {
        if is_dot {
            first.extend((0..count).map(|_| number(random)).collect::<Vec<_>>());
        }
        return first;
    }
    // All cancel each other, except for the number at the end.
    first.retain(Float::is_regular);
    let goal = near(random, bits);
    let others: Vec<Float> = first.iter().map(|x| x.clone().negated()).collect();
    first.extend(others);
    first.push(goal);
    let place = random.below(first.len());
    let last = first.len() - 1;
    first.swap(place, last);
    if is_dot {
        let factor = short(random, 100);
        let count = first.len();
        first.extend(vec![factor; count]);
    }
    first
}

fn small_integer(random: &mut Random) -> i64 {
    match random.below(8) {
        0 => 0,
        1 => [i64::MIN, i64::MAX, -1, 1][random.below(4)],
        2 => 1 << random.below(63),
        _ => (random.word() as i64) >> random.below(64),
    }
}

fn double(random: &mut Random) -> i64 {
    let bits = match random.below(6) {
        0 => small_integer(random) as f64,
        1 => f64::from_bits(random.word() >> random.below(64)),
        2 => [0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN, f64::MAX][random.below(6)],
        _ => f64::from_bits(random.word()),
    };
    bits.to_bits() as i64
}

fn long_integer(random: &mut Random) -> String {
    let count = 1 + random.below(30);
    let kind = random.below(3);
    let mut text: String =
        random.digits(count, kind).iter().map(|digit| format!("{digit:x}")).collect();
    text.truncate(1 + random.below(text.len()));
    let text = text.trim_start_matches('0');
    if text.is_empty() { "0".into() } else { text.into() }
}

fn a_fraction(random: &mut Random) -> String {
    let sign = if one_in(random, 2) { "-" } else { "" };
    let (above, below) = (long_integer(random), long_integer(random));
    let below = if below == "0" { "1".into() } else { below };
    if above == "0" { "0/1".into() } else { format!("{sign}{above}/{below}") }
}

/// The base and a number as text. A hard one lies near the middle between two numbers.
fn a_text(random: &mut Random, bits: u64, is_hard: bool) -> (i64, String) {
    let base = match random.below(4) {
        0 => 10,
        1 => [0, 2, 3, 8, 16, 32, 36, 37, 62][random.below(9)],
        _ => 2 + random.below(61),
    };
    let x = if is_hard { near(random, bits.min(300)) } else { regular(random, 1 + bits.min(200)) };
    let real = if base == 0 { 10 } else { base as u8 };
    let most = if one_in(random, 4) { 400 } else { 40 };
    let count = 1 + random.below(most);
    let (text, _) = done(to_text(&x, real, Some(count), &mut wide(10)));
    let sign = if text.is_negative { "-" } else { "" };
    let (before, after) = text.digits.split_at(random.below(text.digits.len() + 1));
    let exponent = text.exponent - before.len() as i64;
    let end = ["", "", " ", "z!", "e", "@", ".5", "p3"][random.below(8)];
    let mark = if real <= 10 && one_in(random, 2) { 'e' } else { '@' };
    let line = format!("{sign}{before}.{after}{mark}{exponent}{end}");
    let odd = [
        "nan",
        "-inf",
        "@nan@(x1)",
        "+@inf@",
        "0x",
        "0b1",
        "0x1.8p-3",
        "-0",
        "  .",
        "1e",
        "infinity5",
        "1@99999999999999999999",
        "-1@-99999999999999999999",
        "",
        "0b.1p4",
        "nan(1",
    ];
    let line = if one_in(random, 25) { odd[random.below(odd.len())].into() } else { line };
    (base as i64, line)
}

/// Makes one question about an operation.
#[must_use]
pub fn make(random: &mut Random, operation: usize) -> Made {
    let what = &OPERATIONS[operation];
    let is_hard = one_in(random, 3);
    let mut question = Question {
        operation,
        rounding: Round::ALL[random.below(5)],
        precision: precision(random),
        range: ExponentRange::default(),
        integers: [small_integer(random), exponent(random)],
        floats: Vec::new(),
        text: String::new(),
    };
    let bits = question.precision;
    let one = |random: &mut Random| if is_hard { near(random, bits) } else { number(random) };
    match what.shape {
        Shape::Floats(_)
            if is_hard && matches!(what.area, "round to whole numbers" | "whole numbers") =>
        {
            question.floats = vec![near_whole(random)];
        }
        Shape::Floats(count) if is_hard => {
            question.floats = hard_operands(random, what.name, count, bits);
        }
        Shape::Floats(count) => question.floats = (0..count).map(|_| number(random)).collect(),
        Shape::WithInteger | Shape::ToText => question.floats = vec![one(random)],
        Shape::WithDouble | Shape::Double => {
            question.integers[0] = double(random);
            if what.shape == Shape::WithDouble {
                question.floats = vec![one(random)];
            }
        }
        Shape::Integers | Shape::LongInteger => question.text = long_integer(random),
        Shape::List => question.floats = list(random, bits, is_hard, false),
        Shape::Lists => question.floats = list(random, bits, is_hard, true),
        Shape::Fraction => question.text = a_fraction(random),
        Shape::WithFraction => {
            question.floats = vec![one(random)];
            question.text = a_fraction(random);
        }
        Shape::Text => {
            let (base, text) = a_text(random, bits, is_hard);
            (question.integers[0], question.text) = (base, text);
        }
    }
    if what.shape == Shape::ToText {
        // MPFR wants two digits at least for some bases, and 0 stands for as many as are needed.
        question.integers =
            [2 + random.below(61) as i64, [0, 1 + random.below(40) as i64][random.below(2)]];
        if one_in(random, 2) {
            question.integers[0] = 10;
        }
    }
    if what.name == "set_z_2exp" {
        question.integers[0] = question.integers[1];
    }
    if matches!(what.name, "mul_2si" | "div_2si") && !one_in(random, 20) {
        question.integers[0] = question.integers[1];
    }
    if matches!(what.name, "check_range" | "subnormalize") {
        // The direction so far has to be one that this rounding gives.
        let up = i64::from(question.floats[0].is_negative());
        question.integers[0] = random.below(2) as i64
            * match question.rounding {
                Round::Nearest => [-1, 1][random.below(2)],
                Round::Zero => 2 * up - 1,
                Round::Away => 1 - 2 * up,
                Round::Up => 1,
                Round::Down => -1,
            };
    }
    if one_in(random, 4) {
        narrow(random, &mut question);
    }
    Made { question, is_hard }
}

/// Moves an end of the exponent range close to the result, as far as the operands allow.
fn narrow(random: &mut Random, question: &mut Question) {
    question.range = ExponentRange::WIDEST;
    let operands = question.floats.iter().filter_map(Float::exponent);
    let (mut min, mut max) = (1, 1);
    for exponent in operands {
        (min, max) = (min.min(exponent), max.max(exponent));
    }
    let name = OPERATIONS[question.operation].name;
    if name == "check_range" {
        // Here, the operand is the result.
        (min, max) = (i64::MAX, i64::MIN);
    }
    let widest = ExponentRange::WIDEST;
    let answer = question.answer();
    let result = answer.floats.first().and_then(|(x, _)| x.exponent()).unwrap_or(0);
    let shift = random.below(5) as i64 - 2;
    let far = if one_in(random, 2) { 5000 } else { 1 << 40 };
    let near_min = min.min(result + shift);
    let near_max = max.max(result + shift);
    let (low, high) = if one_in(random, 2) {
        (near_min, max.max(near_min) + far)
    } else {
        (min.min(near_max) - far, near_max)
    };
    let (low, high) = (low.max(widest.min()), high.min(widest.max()));
    if low > high {
        return;
    }
    question.range = done(ExponentRange::new(low, high));
    if name == "subnormalize" {
        let low = (low - random.below(20) as i64).max(widest.min());
        question.range = done(ExponentRange::new(low, high));
        // "If the result cannot be represented in the current exponent range of MPFR (due to a too small emax), the
        // behavior is undefined", says its manual. Plimsoll lets the number overflow. So MPFR gets room for the result.
        if question.answer().floats[0].0.is_infinite() && question.floats[0].is_regular() {
            question.range = done(ExponentRange::new(low, (high + 1).min(widest.max())));
        }
    }
}
