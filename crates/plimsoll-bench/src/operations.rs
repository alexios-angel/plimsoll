//! What is compared. The names are MPFR's, because they also choose the function in the judge.

use crate::{Answer, Question};
use plimsoll_number::Whole::{By, HalfAway};
use plimsoll_number::*;
use std::cmp::Ordering;

/// What operands a function takes, so that questions can be made.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shape {
    /// This many numbers.
    Floats(usize),
    /// One number and two whole ones.
    WithInteger,
    /// One number and a double.
    WithDouble,
    /// Only whole numbers.
    Integers,
    /// Only a double.
    Double,
    /// A list of numbers.
    List,
    /// Two lists of the same length, one after the other.
    Lists,
    /// A long whole number to the base 16, and an exponent.
    LongInteger,
    /// Two of them with a slash.
    Fraction,
    /// A number and such a fraction.
    WithFraction,
    /// Text, and its base.
    Text,
    /// A number, and a base and a number of digits.
    ToText,
}

/// One function of MPFR, and what Plimsoll has in its place.
pub struct Operation {
    /// MPFR's name for it.
    pub name: &'static str,
    /// The line in the table to which it counts.
    pub area: &'static str,
    /// Its operands.
    pub shape: Shape,
    /// Plimsoll's answer.
    pub work: fn(&Question, &mut Context) -> Result<Answer>,
}

type Rounded = (Float, Ordering);

fn sign(direction: Ordering) -> i64 {
    direction as i64
}

fn rounded(result: Result<Rounded>) -> Result<Answer> {
    let (x, direction) = result?;
    Ok(Answer { floats: vec![(x, sign(direction))], ..Answer::default() })
}

fn plain(result: Result<Float>) -> Result<Answer> {
    rounded(result.map(|x| (x, Ordering::Equal)))
}

fn integer(integer: i64) -> Result<Answer> {
    Ok(Answer { integer, ..Answer::default() })
}

/// The digits of a whole number, the lowest first, to the base 16.
pub(crate) fn hex(is_negative: bool, digits: &[u64]) -> String {
    let text: String = digits.iter().rev().map(|digit| format!("{digit:016x}")).collect();
    let text = text.trim_start_matches('0');
    let sign = if is_negative && !text.is_empty() { "-" } else { "" };
    format!("{sign}{}", if text.is_empty() { "0" } else { text })
}

fn unhex(text: &str) -> (bool, Vec<u64>) {
    let size = text.trim_start_matches('-');
    let read = |part: &[u8]| {
        part.iter()
            .fold(0, |x, &letter| 16 * x + u64::from(char::from(letter).to_digit(16).unwrap_or(0)))
    };
    (size.len() < text.len(), size.as_bytes().rchunks(16).map(read).collect())
}

fn fraction(text: &str) -> (bool, Vec<u64>, Vec<u64>) {
    let (above, below) = text.split_once('/').unwrap_or((text, "1"));
    let (is_negative, above) = unhex(above);
    (is_negative, above, unhex(below).1)
}

fn given_fraction(q: &Question) -> Result<Fraction> {
    let (is_negative, above, below) = fraction(&q.text);
    Fraction::new(is_negative, &above, &below)
}

/// The bits of a double. All NaN count as one.
fn double_bits(x: f64) -> i64 {
    if x.is_nan() { 0x7ff8 << 48 } else { x.to_bits() as i64 }
}

fn given_double(q: &Question) -> Float {
    Float::from(f64::from_bits(q.integers[0] as u64))
}

/// The operand that isn't one of our numbers. A fraction is rounded to so many bits.
pub(crate) fn given(q: &Question, bits: u64) -> Result<Float> {
    let what = &OPERATIONS[q.operation];
    let is_unsigned = what.name.contains("ui");
    match what.shape {
        Shape::WithFraction => {
            let (is_negative, above, below) = fraction(&q.text);
            Ok(from_fraction(is_negative, &above, &below, &mut Context::new(bits)?)?.0)
        }
        Shape::WithDouble => Ok(given_double(q)),
        _ if what.name.ends_with("_2exp") => {
            power_of_two(q.integers[1], q.integers[0], is_unsigned)
        }
        _ => Ok(if is_unsigned { unsigned(q) } else { signed(q) }),
    }
}

fn unsigned(q: &Question) -> Float {
    Float::from(q.integers[0] as u64)
}

fn signed(q: &Question) -> Float {
    Float::from(q.integers[0])
}

/// The quotient of a remainder is only defined if the remainder is a number.
fn with_quotient(result: Result<(Float, i64, Ordering)>) -> Result<Answer> {
    let (x, quotient, direction) = result?;
    let quotient = if x.is_nan() { 0 } else { quotient };
    Ok(Answer { integer: quotient, ..rounded(Ok((x, direction)))? })
}

fn long_integer(result: Result<(Integer, Ordering)>) -> Result<Answer> {
    let Ok(((is_negative, digits), direction)) = result else {
        return Ok(Answer { text: "0".into(), ..Answer::default() });
    };
    Ok(Answer { text: hex(is_negative, &digits), integer: sign(direction), ..Answer::default() })
}

fn truth(is_true: bool) -> Result<Answer> {
    integer(is_true.into())
}

/// Whether two numbers are in this order. It is never true for NaN.
fn test(q: &Question, wanted: fn(Ordering) -> bool) -> Result<Answer> {
    truth(q.floats[0].partial_cmp(&q.floats[1]).is_some_and(wanted))
}

fn order(order: Ordering) -> Result<Answer> {
    integer(order as i64)
}

fn power_of_two(exponent: i64, integer: i64, is_unsigned: bool) -> Result<Float> {
    let size = if is_unsigned { integer as u64 } else { integer.unsigned_abs() };
    let is_negative = !is_unsigned && integer < 0;
    if size == 0 {
        Ok(Float::zero(false))
    } else {
        Float::from_digits(is_negative, &[size], exponent)
    }
}

macro_rules! operations {
    ($($area:literal { $($name:ident $shape:expr, |$q:ident, $c:ident| $work:expr;)* })*) => {
        /// Everything that is compared.
        pub const OPERATIONS: &[Operation] = &[$($(Operation {
            name: stringify!($name),
            area: $area,
            shape: $shape,
            work: |$q: &Question, $c: &mut Context| $work,
        }),*),*];
    };
}

use Shape::{
    Double, Floats, Integers, List, Lists, LongInteger, Text, ToText, WithDouble, WithFraction,
    WithInteger,
};

operations! {
    "add and subtract" {
        add Floats(2), |q, c| rounded(add(&q.floats[0], &q.floats[1], c));
        sub Floats(2), |q, c| rounded(sub(&q.floats[0], &q.floats[1], c));
        dim Floats(2), |q, c| rounded(dim(&q.floats[0], &q.floats[1], c));
        add_ui WithInteger, |q, c| rounded(add_whole(&q.floats[0], &unsigned(q), c));
        add_si WithInteger, |q, c| rounded(add_whole(&q.floats[0], &signed(q), c));
        sub_ui WithInteger, |q, c| rounded(sub_whole(&q.floats[0], &unsigned(q), c));
        sub_si WithInteger, |q, c| rounded(sub_whole(&q.floats[0], &signed(q), c));
        ui_sub WithInteger, |q, c| rounded(whole_sub(&unsigned(q), &q.floats[0], c));
        si_sub WithInteger, |q, c| rounded(whole_sub(&signed(q), &q.floats[0], c));
        add_d WithDouble, |q, c| rounded(add(&q.floats[0], &given_double(q), c));
        sub_d WithDouble, |q, c| rounded(sub(&q.floats[0], &given_double(q), c));
        d_sub WithDouble, |q, c| rounded(sub(&given_double(q), &q.floats[0], c));
    }
    "multiply" {
        mul Floats(2), |q, c| rounded(mul(&q.floats[0], &q.floats[1], c));
        sqr Floats(1), |q, c| rounded(sqr(&q.floats[0], c));
        mul_ui WithInteger, |q, c| rounded(mul(&q.floats[0], &unsigned(q), c));
        mul_si WithInteger, |q, c| rounded(mul(&q.floats[0], &signed(q), c));
        mul_d WithDouble, |q, c| rounded(mul(&q.floats[0], &given_double(q), c));
        mul_2si WithInteger, |q, c| rounded(scale(&q.floats[0], q.integers[0], c));
    }
    "divide" {
        div Floats(2), |q, c| rounded(div(&q.floats[0], &q.floats[1], c));
        div_ui WithInteger, |q, c| rounded(div(&q.floats[0], &unsigned(q), c));
        div_si WithInteger, |q, c| rounded(div(&q.floats[0], &signed(q), c));
        ui_div WithInteger, |q, c| rounded(div(&unsigned(q), &q.floats[0], c));
        si_div WithInteger, |q, c| rounded(div(&signed(q), &q.floats[0], c));
        div_d WithDouble, |q, c| rounded(div(&q.floats[0], &given_double(q), c));
        d_div WithDouble, |q, c| rounded(div(&given_double(q), &q.floats[0], c));
        div_2si WithInteger, |q, c| rounded(scale(&q.floats[0], q.integers[0].saturating_neg(), c));
    }
    "roots" {
        sqrt Floats(1), |q, c| rounded(sqrt(&q.floats[0], c));
        rec_sqrt Floats(1), |q, c| rounded(rec_sqrt(&q.floats[0], c));
        sqrt_ui Integers, |q, c| rounded(sqrt(&unsigned(q), c));
        hypot Floats(2), |q, c| rounded(hypot(&q.floats[0], &q.floats[1], c));
    }
    "fused multiply-add" {
        fma Floats(3), |q, c| rounded(fma(&q.floats[0], &q.floats[1], &q.floats[2], c));
        fms Floats(3), |q, c| rounded(fms(&q.floats[0], &q.floats[1], &q.floats[2], c));
        fmma Floats(4), |q, c| rounded(fmma(&q.floats[0], &q.floats[1], &q.floats[2], &q.floats[3], c));
        fmms Floats(4), |q, c| rounded(fmms(&q.floats[0], &q.floats[1], &q.floats[2], &q.floats[3], c));
    }
    "lists" {
        sum List, |q, c| rounded(sum(&q.floats, c));
        dot Lists, |q, c| {
            let (a, b) = q.floats.split_at(q.floats.len() / 2);
            rounded(dot(a, b, c))
        };
    }
    "precision, sign and exponent" {
        set Floats(1), |q, c| rounded(round(&q.floats[0], c));
        neg Floats(1), |q, c| rounded(neg(&q.floats[0], c));
        abs Floats(1), |q, c| rounded(abs(&q.floats[0], c));
        copysign Floats(2), |q, c| rounded(copy_sign(&q.floats[0], &q.floats[1], c));
        setsign WithInteger, |q, c| rounded(with_sign(&q.floats[0], q.integers[0] & 1 == 1, c));
        min_prec Floats(1), |q, _c| integer(q.floats[0].min_precision() as i64);
        frexp Floats(1), |q, c| {
            let (x, exponent, direction) = fraction_and_exponent(&q.floats[0], c)?;
            let exponent = if x.is_finite() { exponent } else { 0 };
            Ok(Answer { integer: exponent, ..rounded(Ok((x, direction)))? })
        };
        nextabove Floats(1), |q, c| plain(next_above(&q.floats[0], c));
        nextbelow Floats(1), |q, c| plain(next_below(&q.floats[0], c));
        nexttoward Floats(2), |q, c| plain(next_toward(&q.floats[0], &q.floats[1], c));
        check_range WithInteger, |q, c| rounded(check_range(&q.floats[0], (q.integers[0] % 2).cmp(&0), c));
        subnormalize WithInteger, |q, c| rounded(subnormalize(&q.floats[0], (q.integers[0] % 2).cmp(&0), c));
    }
    "doubles" {
        set_d Double, |q, c| rounded(from_f64(f64::from_bits(q.integers[0] as u64), c));
        set_flt Double, |q, c| rounded(round(&Float::from(f64::from_bits(q.integers[0] as u64) as f32), c));
        get_d Floats(1), |q, c| integer(double_bits(q.floats[0].to_f64(c.rounding)));
        get_flt Floats(1), |q, c| integer(double_bits(f64::from(q.floats[0].to_f32(c.rounding))));
        get_d_2exp Floats(1), |q, c| {
            let (x, exponent) = q.floats[0].to_f64_and_exponent(c.rounding);
            Ok(Answer { text: exponent.to_string(), ..integer(double_bits(x))? })
        };
    }
    "whole numbers" {
        set_ui Integers, |q, c| rounded(round(&unsigned(q), c));
        set_si Integers, |q, c| rounded(round(&signed(q), c));
        set_ui_2exp Integers, |q, c| rounded(from_integer(false, &[q.integers[0] as u64], q.integers[1], c));
        set_si_2exp Integers, |q, c| {
            let digits = [q.integers[0].unsigned_abs()];
            rounded(from_integer(q.integers[0] < 0, &digits, q.integers[1], c))
        };
        set_z_2exp LongInteger, |q, c| {
            let (is_negative, digits) = unhex(&q.text);
            rounded(from_integer(is_negative, &digits, q.integers[0], c))
        };
        get_z Floats(1), |q, c| long_integer(to_integer(&q.floats[0], c));
        get_z_2exp Floats(1), |q, c| {
            let ((is_negative, digits), exponent) =
                to_integer_and_exponent(&q.floats[0], c).unwrap_or(((false, vec![]), c.exponents.min()));
            Ok(Answer { text: hex(is_negative, &digits), ..integer(exponent)? })
        };
        get_ui Floats(1), |q, c| integer(to_u64(&q.floats[0], c) as i64);
        get_si Floats(1), |q, c| integer(to_i64(&q.floats[0], c));
        fits_ulong_p Floats(1), |q, c| truth(fits_u64(&q.floats[0], c));
        fits_slong_p Floats(1), |q, c| truth(fits_i64(&q.floats[0], c));
        fits_uint_p Floats(1), |q, c| truth(fits_u32(&q.floats[0], c));
        fits_sint_p Floats(1), |q, c| truth(fits_i32(&q.floats[0], c));
        fits_ushort_p Floats(1), |q, c| truth(fits_u16(&q.floats[0], c));
        fits_sshort_p Floats(1), |q, c| truth(fits_i16(&q.floats[0], c));
    }
    "fractions" {
        add_q WithFraction, |q, c| rounded(add_fraction(&q.floats[0], &given_fraction(q)?, c));
        sub_q WithFraction, |q, c| rounded(sub_fraction(&q.floats[0], &given_fraction(q)?, c));
        mul_q WithFraction, |q, c| rounded(mul_fraction(&q.floats[0], &given_fraction(q)?, c));
        div_q WithFraction, |q, c| rounded(div_fraction(&q.floats[0], &given_fraction(q)?, c));
        cmp_q WithFraction, |q, c| order(compare_fraction(&q.floats[0], &given_fraction(q)?, c)?);
        set_q Shape::Fraction, |q, c| {
            let (is_negative, above, below) = fraction(&q.text);
            rounded(from_fraction(is_negative, &above, &below, c))
        };
        get_q Floats(1), |q, c| {
            let (is_negative, above, below) = to_fraction(&q.floats[0], c).unwrap_or((false, vec![], vec![1]));
            Ok(Answer { text: format!("{}/{}", hex(is_negative, &above), hex(false, &below)), ..Answer::default() })
        };
    }
    "round to whole numbers" {
        rint Floats(1), |q, c| rounded(to_whole(&q.floats[0], By(c.rounding), c));
        ceil Floats(1), |q, c| rounded(to_whole(&q.floats[0], By(Round::Up), c));
        floor Floats(1), |q, c| rounded(to_whole(&q.floats[0], By(Round::Down), c));
        trunc Floats(1), |q, c| rounded(to_whole(&q.floats[0], By(Round::Zero), c));
        round Floats(1), |q, c| rounded(to_whole(&q.floats[0], HalfAway, c));
        roundeven Floats(1), |q, c| rounded(to_whole(&q.floats[0], By(Round::Nearest), c));
        rint_ceil Floats(1), |q, c| rounded(to_whole_first(&q.floats[0], By(Round::Up), c));
        rint_floor Floats(1), |q, c| rounded(to_whole_first(&q.floats[0], By(Round::Down), c));
        rint_trunc Floats(1), |q, c| rounded(to_whole_first(&q.floats[0], By(Round::Zero), c));
        rint_round Floats(1), |q, c| rounded(to_whole_first(&q.floats[0], HalfAway, c));
        rint_roundeven Floats(1), |q, c| rounded(to_whole_first(&q.floats[0], By(Round::Nearest), c));
        frac Floats(1), |q, c| rounded(fraction_of(&q.floats[0], c));
        modf Floats(1), |q, c| {
            let parts = split(&q.floats[0], c)?;
            Ok(Answer { floats: parts.map(|(x, d)| (x, sign(d))).into(), ..Answer::default() })
        };
        integer_p Floats(1), |q, _c| truth(q.floats[0].is_whole());
    }
    "remainders" {
        fmod Floats(2), |q, c| rounded(fmod(&q.floats[0], &q.floats[1], c));
        fmod_ui WithInteger, |q, c| rounded(fmod(&q.floats[0], &unsigned(q), c));
        fmodquo Floats(2), |q, c| with_quotient(fmod_quotient(&q.floats[0], &q.floats[1], c));
        remainder Floats(2), |q, c| rounded(remainder(&q.floats[0], &q.floats[1], c));
        remquo Floats(2), |q, c| with_quotient(remainder_quotient(&q.floats[0], &q.floats[1], c));
    }
    "compare" {
        cmp Floats(2), |q, c| order(compare(&q.floats[0], &q.floats[1], c));
        cmpabs Floats(2), |q, c| order(compare_abs(&q.floats[0], &q.floats[1], c));
        cmp_ui WithInteger, |q, c| order(compare(&q.floats[0], &unsigned(q), c));
        cmp_si WithInteger, |q, c| order(compare(&q.floats[0], &signed(q), c));
        cmpabs_ui WithInteger, |q, c| order(compare_abs(&q.floats[0], &unsigned(q), c));
        cmp_d WithDouble, |q, c| order(compare(&q.floats[0], &given_double(q), c));
        cmp_ui_2exp WithInteger, |q, c| {
            order(compare(&q.floats[0], &power_of_two(q.integers[1], q.integers[0], true)?, c))
        };
        cmp_si_2exp WithInteger, |q, c| {
            order(compare(&q.floats[0], &power_of_two(q.integers[1], q.integers[0], false)?, c))
        };
        min Floats(2), |q, c| rounded(min(&q.floats[0], &q.floats[1], c));
        max Floats(2), |q, c| rounded(max(&q.floats[0], &q.floats[1], c));
        total_order_p Floats(2), |q, _c| truth(q.floats[0].total_cmp(&q.floats[1]).is_le());
        equal_p Floats(2), |q, _c| test(q, Ordering::is_eq);
        less_p Floats(2), |q, _c| test(q, Ordering::is_lt);
        lessequal_p Floats(2), |q, _c| test(q, Ordering::is_le);
        greater_p Floats(2), |q, _c| test(q, Ordering::is_gt);
        greaterequal_p Floats(2), |q, _c| test(q, Ordering::is_ge);
        lessgreater_p Floats(2), |q, _c| test(q, Ordering::is_ne);
        unordered_p Floats(2), |q, _c| truth(q.floats[0].partial_cmp(&q.floats[1]).is_none());
        sgn Floats(1), |q, c| order(compare(&q.floats[0], &Float::zero(false), c));
    }
    "text" {
        get_str ToText, |q, c| {
            let count = usize::try_from(q.integers[1]).ok().filter(|&count| count > 0);
            let (text, _) = to_text(&q.floats[0], q.integers[0] as u8, count, c)?;
            let sign = if text.is_negative { "-" } else { "" };
            let digits = match text.kind {
                Kind::Nan => "nan",
                Kind::Infinite => "inf",
                _ => &text.digits,
            };
            Ok(Answer { text: format!("{sign}{digits}"), ..integer(text.exponent)? })
        };
        strtofr Text, |q, c| {
            let (x, direction, used) = from_text_start(&q.text, q.integers[0] as u8, c)?;
            Ok(Answer { integer: used as i64, ..rounded(Ok((x, direction)))? })
        };
    }
}
