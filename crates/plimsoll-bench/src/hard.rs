//! Questions that look random. One in three is built to be hard: the result is exact, halfway between two
//! numbers or extremely close to one of those, or at the end of the exponent range.

use crate::Question;
use crate::operations::{OPERATIONS, Shape, given, hex};
use plimsoll_base::Random;
use plimsoll_number::*;

/// What was asked, and whether it was built to be hard.
pub struct Made {
    /// The question.
    pub question: Question,
    /// Whether it is one of the hard ones.
    pub is_hard: bool,
}

/// Numbers in the questions have at most this many bits, except for a few.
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
    if one_in(random, 2) || x.min_precision() == longer {
        return x;
    }
    // Setting the last bit makes sure that it is halfway.
    let place = x.exponent().unwrap_or(0) - longer as i64;
    let last = done(Float::from_digits(x.is_negative(), &[1], place));
    done(add(&x, &last, &mut wide(longer))).0
}

/// A single bit with any sign, this far behind the first bit of x.
fn hair(random: &mut Random, x: &Float, distance: u64) -> Float {
    let place = x.exponent().unwrap_or(0) - distance as i64;
    done(Float::from_digits(one_in(random, 2), &[1], place))
}

/// Such a number, or one that is only a hair away.
fn near(random: &mut Random, bits: u64) -> Float {
    let x = target(random, bits);
    if one_in(random, 3) {
        return x;
    }
    let most = if one_in(random, 8) { 2000 } else { 140 };
    let distance = bits + 1 + random.below(most) as u64;
    let hair = hair(random, &x, distance);
    done(add(&x, &hair, &mut wide(bits + distance + 3))).0
}

/// The same number with more bits, or one that differs only behind its last bit.
fn beside(random: &mut Random, x: &Float) -> Float {
    let longer = x.precision() + random.below(100) as u64;
    if one_in(random, 2) || !x.is_regular() {
        return done(round(x, &mut wide(longer))).0;
    }
    let hair = hair(random, x, longer);
    long(x, &hair, add)
}

type Step = fn(&Float, &Float, &mut Context) -> Result<(Float, std::cmp::Ordering)>;

/// An operation that has as many digits as its exact result needs, but not more than some limit.
fn long(a: &Float, b: &Float, operation: Step) -> Float {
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
            let goal = done(abs(&goal, &mut wide(goal.precision()))).0;
            let root = done(sqrt(&goal, &mut wide(bits + 100))).0;
            vec![cut(random, root, bits)]
        }
        ("sqrt", 1) => vec![long(&goal, &goal, mul)],
        ("rec_sqrt", 1) => {
            let square = long(&goal, &goal, mul);
            let x = done(div(&Float::from(1), &square, &mut wide(2 * bits + 100))).0;
            vec![cut(random, x, bits)]
        }
        ("hypot", 2) if one_in(random, 2) => {
            // 3, 4 and 5 times a number that is three bits shorter.
            let unit = near(random, bits.saturating_sub(3).max(1));
            [3, 4].map(|n| long(&unit, &Float::from(n), mul)).into()
        }
        ("hypot", 2) => {
            // The other number is so small that the result lies just above the goal.
            let distance = (bits / 2) as i64 + 2 + random.below(100) as i64;
            let shift = goal.exponent().unwrap_or(0) - a.exponent().unwrap_or(0) - distance;
            let small = done(scale(&a, shift, &mut wide(a.precision()))).0;
            vec![goal, small]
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
            vec![near_multiple(random, &a, &goal), a]
        }
        // For comparisons: equal numbers of different precisions, or nearly equal ones.
        (_, 2) => vec![beside(random, &goal), goal],
        (_, count) => (0..count).map(|_| near(random, bits)).collect(),
    }
}

/// A whole multiple of a, or half of one more, and perhaps a little beside it.
fn near_multiple(random: &mut Random, a: &Float, goal: &Float) -> Float {
    let times = Float::from(random.below(1000) as u64);
    let half = done(Float::from_digits(false, &[random.below(4) as u64], -1));
    let multiple = long(a, &long(&times, &half, add), mul);
    if one_in(random, 2) {
        return multiple;
    }
    let hair = scale(goal, a.exponent().unwrap_or(0) - 100, &mut wide(goal.precision()));
    long(&multiple, &done(hair).0, add)
}

/// The operand that brings the result to a goal or close to it, if the other operand is there already.
fn partner(random: &mut Random, question: &Question) -> Float {
    let (name, bits) = (OPERATIONS[question.operation].name, question.precision);
    let is_sum = name.contains("add") || name.contains("sub");
    let goal = near(random, bits);
    // This is how far behind the first bit of the result a fraction is cut off, because it has no end.
    let distance = bits + 1 + random.below(200) as u64;
    let other = done(given(question, if is_sum { 5000 } else { distance }));
    let (a, b, step): (_, _, Step) = match name {
        "add_ui" | "add_si" | "add_d" | "add_q" => (&goal, &other, sub),
        "sub_ui" | "sub_si" | "sub_d" | "sub_q" => (&goal, &other, add),
        "ui_sub" | "si_sub" | "d_sub" => (&other, &goal, sub),
        "mul_ui" | "mul_si" | "mul_d" | "mul_q" => (&goal, &other, div),
        "div_ui" | "div_si" | "div_d" | "div_q" => (&goal, &other, mul),
        "ui_div" | "si_div" | "d_div" => (&other, &goal, div),
        "fmod_ui" => return near_multiple(random, &other, &goal),
        _ if name.starts_with("cmp") => return beside(random, &other),
        // What is left changes only the sign or the exponent.
        _ => return goal,
    };
    let x = long(a, b, step);
    let Some(exponent) = x.exponent() else { return goal };
    if !is_sum {
        return cut(random, x, bits);
    }
    let longer = exponent - goal.exponent().unwrap_or(0) + distance as i64;
    if name.ends_with('q') && longer > 0 { done(round(&x, &mut wide(longer as u64))).0 } else { x }
}

/// A whole number of up to 63 bits that starts like a hard number. For a root, it is the square of one, or beside it.
fn hard_integer(random: &mut Random, name: &str, bits: u64) -> i64 {
    let size = if name == "sqrt_ui" { 32 } else { 63 };
    let x = near(random, bits.min(size - 1));
    let c = &mut wide(x.precision());
    c.rounding = Round::Zero;
    let whole = done(scale(&x, size as i64 - x.exponent().unwrap_or(0), c)).0;
    let whole = to_i64(&whole, c);
    if name != "sqrt_ui" {
        return whole;
    }
    // The root of k * k + 1 begins with 64 bits of k. For a longer result, that isn't close enough.
    let square = whole.unsigned_abs().pow(2);
    let step = if bits > 30 { 0 } else { random.below(3) as i64 - 1 };
    square.wrapping_add_signed(step) as i64
}

fn whole_hex(x: &Float) -> String {
    let ((is_negative, digits), _) = done(to_integer(x, &mut wide(1)));
    hex(is_negative, &digits)
}

/// The digits of a hard number without its exponent, as a whole number.
fn hard_whole(random: &mut Random, bits: u64) -> Float {
    let x = near(random, bits);
    let shift = x.precision() as i64 - x.exponent().unwrap_or(0);
    done(scale(&x, shift, &mut wide(x.precision()))).0
}

/// A fraction that is a hard number, or that differs from one by 1 above the line.
fn hard_fraction(random: &mut Random, bits: u64) -> String {
    let below = Float::from(random.word() >> random.below(64) | 1);
    let above = long(&hard_whole(random, bits), &below, mul);
    let above = long(&above, &Float::from(random.below(3) as i64 - 1), add);
    format!("{}/{}", whole_hex(&above), whole_hex(&below))
}

/// A number that takes exactly so many digits to a base, or one half more in the last place, or that is close to one of
/// these.
fn near_text(random: &mut Random, base: i64, count: i64, bits: u64) -> Float {
    let size = (count as f64 * (base as f64).log2()).max(1.0) as u64;
    let x = regular(random, size);
    let whole = done(scale(&x, size as i64 - x.exponent().unwrap_or(0), &mut wide(size))).0;
    let half = Float::from_digits(whole.is_negative(), &[random.below(2) as u64], -1);
    let x = long(&whole, &done(half), add);
    let power = Float::from((base as u64).pow(random.below(11) as u32));
    let x = match random.below(4) {
        0 => cut(random, long(&x, &power, div), bits),
        1 => long(&x, &power, mul),
        _ => x,
    };
    beside(random, &x)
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
    // All cancel each other, except for the number or the product at the end.
    first.retain(Float::is_regular);
    let others: Vec<Float> = first.iter().map(|x| x.clone().negated()).collect();
    first.extend(others);
    let mut second = vec![short(random, 100); first.len()];
    let goal = near(random, bits);
    let factor = short(random, bits);
    first.push(if is_dot { cut(random, long(&goal, &factor, div), bits) } else { goal });
    second.push(factor);
    let (place, last) = (random.below(first.len()), first.len() - 1);
    first.swap(place, last);
    second.swap(place, last);
    if is_dot {
        first.extend(second);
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
    let x = match random.below(6) {
        0 => small_integer(random) as f64,
        1 => f64::from_bits(random.word() >> random.below(64)),
        2 => [0.0, -0.0, f64::INFINITY, f64::NEG_INFINITY, f64::NAN, f64::MAX][random.below(6)],
        _ => f64::from_bits(random.word()),
    };
    x.to_bits() as i64
}

/// A double that is neither zero nor infinite nor NaN.
fn regular_double(random: &mut Random) -> i64 {
    let x = (random.word() >> random.below(64) | 1) as i64;
    let power = 2f64.powi(random.below(200) as i32 - 100);
    (x as f64 * power).to_bits() as i64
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
    // The precision of the result.
    let bits = match what.name {
        "get_d" | "get_d_2exp" => 53,
        "get_flt" => 24,
        _ => question.precision,
    };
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
        Shape::WithInteger | Shape::WithDouble | Shape::WithFraction => {
            if what.shape == Shape::WithFraction {
                question.text = a_fraction(random);
            } else if what.shape == Shape::WithDouble {
                question.integers[0] =
                    if is_hard { regular_double(random) } else { double(random) };
            }
            let x = if is_hard { partner(random, &question) } else { number(random) };
            question.floats = vec![x];
        }
        Shape::Double if is_hard => {
            let x = near(random, bits).to_f64(Round::Nearest);
            question.integers[0] = x.to_bits() as i64;
        }
        Shape::Double => question.integers[0] = double(random),
        Shape::Integers if is_hard => {
            question.integers[0] = hard_integer(random, what.name, bits);
        }
        Shape::Integers => {}
        Shape::LongInteger if is_hard => question.text = whole_hex(&hard_whole(random, bits)),
        Shape::LongInteger => question.text = long_integer(random),
        Shape::List => question.floats = list(random, bits, is_hard, false),
        Shape::Lists => question.floats = list(random, bits, is_hard, true),
        Shape::Fraction if is_hard => question.text = hard_fraction(random, bits),
        Shape::Fraction => question.text = a_fraction(random),
        Shape::ToText => {
            // MPFR wants two digits at least for some bases, and 0 stands for as many as are needed.
            let base = if one_in(random, 2) { 10 } else { 2 + random.below(61) as i64 };
            let count = [0, 1 + random.below(40) as i64][random.below(2)];
            question.integers = [base, count];
            question.floats = vec![match is_hard {
                true if count > 0 => near_text(random, base, count, bits),
                true => near(random, bits),
                false => number(random),
            }];
        }
        Shape::Text => {
            let (base, text) = a_text(random, bits, is_hard);
            (question.integers[0], question.text) = (base, text);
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
