//! `+`, `-`, `*` and `/`, which also take fractions that no finite number of bits can hold.

use crate::arrays;
use crate::context::{Answer, Context, Found, is_long, keep};
use crate::read::{Exact, read};
use crate::work::Options;
use plimsoll_number as number;
use plimsoll_number::{Float, Result};
use pyo3::prelude::*;
use pyo3::types::{PyDict, PyTuple};
use std::cmp::Ordering;

#[derive(Clone, Copy)]
pub(crate) enum Operation {
    Add,
    Subtract,
    Multiply,
    Divide,
}
use Operation::{Add, Divide, Multiply, Subtract};

impl Operation {
    #[inline(always)]
    pub(crate) fn of_floats(
        self,
        out: &mut Float,
        x: &Float,
        y: &Float,
        c: &mut number::Context,
    ) -> Result<Ordering> {
        match self {
            Add => number::add_to(out, x, y, c),
            Subtract => number::sub_to(out, x, y, c),
            Multiply => number::mul_to(out, x, y, c),
            Divide => number::div_to(out, x, y, c),
        }
    }

    fn of_objects<'py>(self, x: &Bound<'py, PyAny>, y: &Bound<'py, PyAny>) -> Answer<'py> {
        match self {
            Add => x.add(y),
            Subtract => x.sub(y),
            Multiply => x.mul(y),
            Divide => x.div(y),
        }
    }
}

/// `x + y` and so on for all that [`read`] can read, and for arrays of that.
pub(crate) fn arithmetic<'py>(
    context: &Bound<'py, Context>,
    operation: Operation,
    pair: [&Bound<'py, PyAny>; 2],
    options: Option<&Bound<'py, PyDict>>,
) -> Answer<'py> {
    let options = Options::read(options)?;
    let once = |pair: [&Bound<'py, PyAny>; 2]| of_pair(context, operation, pair, options.as_ref());
    match once(pair)? {
        Some(answer) => Ok(answer),
        None => arrays::map(pair, &once),
    }
}

/// The same for two numbers.
pub(crate) fn of_pair<'py>(
    context: &Bound<'py, Context>,
    operation: Operation,
    [x, y]: [&Bound<'py, PyAny>; 2],
    options: Option<&Options>,
) -> Found<'py> {
    use Exact::{Float as Binary, Fraction as Ratio};
    let (Some(a), Some(b)) = (read(x)?, read(y)?) else { return Ok(None) };
    if let (Ratio(_), Ratio(_)) = (&a, &b) {
        // Python knows how to calculate with fractions, and does so exactly.
        let fraction = operation.of_objects(&as_fraction(x)?, &as_fraction(y)?)?;
        return Context::rounded(context, &fraction, options);
    }
    let is_long = [&a, &b].iter().any(|x| matches!(x, Binary(x) if is_long(x)));
    let work = |out: &mut Float, c: &mut number::Context| {
        let result = match (operation, &a, &b) {
            (_, Binary(x), Binary(y)) => return operation.of_floats(out, x, y, c),
            (Add, Binary(x), Ratio(y)) | (Add, Ratio(y), Binary(x)) => {
                number::add_fraction(x, y, c)
            }
            (Subtract, Binary(x), Ratio(y)) => number::sub_fraction(x, y, c),
            // x - y = -y + x
            (Subtract, Ratio(x), Binary(y)) => {
                number::add_fraction(&Float::clone(y).negated(), x, c)
            }
            (Multiply, Binary(x), Ratio(y)) | (Multiply, Ratio(y), Binary(x)) => {
                number::mul_fraction(x, y, c)
            }
            (Divide, Binary(x), Ratio(y)) => number::div_fraction(x, y, c),
            (Divide, Ratio(x), Binary(y)) => number::fraction_div(x, y, c),
            (_, Ratio(_), Ratio(_)) => unreachable!("Python has done these"),
        };
        keep(out, result)
    };
    Context::number(context, options, is_long, work).map(Some)
}

fn as_fraction<'py>(x: &Bound<'py, PyAny>) -> Answer<'py> {
    let ratio = x.call_method0("as_integer_ratio")?;
    x.py().import("fractions")?.getattr("Fraction")?.call1(ratio.cast::<PyTuple>()?)
}
