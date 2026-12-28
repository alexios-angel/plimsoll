//! Questions about numbers, their answers by Plimsoll, and the form in which both are sent to a judge.
//!
//! This crate is a tool for developers. It is not part of what users install.
#![forbid(unsafe_code)]

pub mod faults;
pub mod hard;
pub mod operations;
pub mod wire;

use plimsoll_number::{Context, ExponentRange, Float, Kind, Round};

/// One operation with its operands.
#[derive(Clone, Debug)]
pub struct Question {
    /// The place in [`operations::OPERATIONS`].
    pub operation: usize,
    /// The direction of rounding.
    pub rounding: Round,
    /// The precision of the result.
    pub precision: u64,
    /// The exponents that the result may have.
    pub range: ExponentRange,
    /// Whole numbers, for the operations that take some. A double is given by its bits.
    pub integers: [i64; 2],
    /// The operands.
    pub floats: Vec<Float>,
    /// Text, for the operations that read some.
    pub text: String,
}

/// Everything that an operation gives back.
#[derive(Clone, Debug, Default)]
pub struct Answer {
    /// The results, with their directions as -1, 0 or 1.
    pub floats: Vec<(Float, i64)>,
    /// The flags as MPFR numbers them.
    pub flags: u64,
    /// A result that is a whole number, or the bits of a double.
    pub integer: i64,
    /// A result that is text, or a long whole number to the base 16.
    pub text: String,
}

/// Whether both are the same number with the same precision. All NaN are alike, but zeros have signs.
#[must_use]
pub fn is_same(a: &Float, b: &Float) -> bool {
    if a.is_nan() && b.is_nan() {
        return a.precision() == b.precision();
    }
    a.kind() == b.kind()
        && a.is_negative() == b.is_negative()
        && a.precision() == b.precision()
        && a.exponent() == b.exponent()
        && a.digits() == b.digits()
}

impl PartialEq for Answer {
    fn eq(&self, other: &Answer) -> bool {
        self.floats.len() == other.floats.len()
            && self.flags == other.flags
            && self.integer == other.integer
            && self.text == other.text
            && self.floats.iter().zip(&other.floats).all(|(a, b)| a.1 == b.1 && is_same(&a.0, &b.0))
    }
}

/// A number as text that shows every bit.
#[must_use]
pub fn show(x: &Float) -> String {
    let sign = if x.is_negative() { "-" } else { "" };
    let size = match x.kind() {
        Kind::Nan => "nan".into(),
        Kind::Infinite => "inf".into(),
        Kind::Zero => "0".into(),
        Kind::Regular => {
            let digits: String =
                x.digits().iter().rev().map(|digit| format!("{digit:016x}")).collect();
            format!("0x.{}p{}", digits.trim_end_matches('0'), x.exponent().unwrap_or(0))
        }
    };
    format!("{sign}{size} ({} bits)", x.precision())
}

impl Question {
    /// The context in which the question is asked.
    ///
    /// # Panics
    ///
    /// If the precision is 0.
    #[must_use]
    pub fn context(&self) -> Context {
        let mut c = Context::new(self.precision).expect("questions have a precision");
        (c.rounding, c.exponents) = (self.rounding, self.range);
        c
    }

    /// What Plimsoll says.
    ///
    /// # Panics
    ///
    /// If Plimsoll refuses to answer, which must not happen for these questions.
    #[must_use]
    pub fn answer(&self) -> Answer {
        let mut c = self.context();
        let work = operations::OPERATIONS[self.operation].work;
        let mut answer = match work(self, &mut c) {
            Ok(answer) => answer,
            Err(error) => panic!("{self}: {error}"),
        };
        let flags = [
            c.flags.underflow,
            c.flags.overflow,
            c.flags.nan,
            c.flags.inexact,
            c.flags.range,
            c.flags.divide_by_zero,
        ];
        answer.flags = flags.iter().enumerate().map(|(i, &flag)| u64::from(flag) << i).sum();
        answer
    }
}

impl std::fmt::Display for Question {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let name = operations::OPERATIONS[self.operation].name;
        let (min, max) = (self.range.min(), self.range.max());
        write!(
            f,
            "{name} to {} bits, {:?}, exponents {min} to {max}",
            self.precision, self.rounding
        )?;
        write!(f, ", integers {:?}, text {:?}", self.integers, self.text)?;
        self.floats.iter().try_for_each(|x| write!(f, "\n    {}", show(x)))
    }
}

impl std::fmt::Display for Answer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "flags {:06b}, integer {}, text {:?}", self.flags, self.integer, self.text)?;
        self.floats.iter().try_for_each(|(x, d)| write!(f, "\n    {}, direction {d}", show(x)))
    }
}
