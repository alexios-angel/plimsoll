//! Python's numbers on their way in, always with their exact value.
//!
//! How whole numbers are read comes from Sorrel, crates/sorrel-py/src/numbers.rs (Alexios Angel, 2026,
//! LGPL-3.0-or-later).

use crate::errors::{Failure, Unsupported};
use crate::number::Number;
use plimsoll_number::{Float, Fraction, Integer};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyComplex, PyFloat, PyInt, PyList, PyString, PyTuple};
use std::borrow::Cow;

/// What a number of Python is exactly.
pub(crate) enum Exact<'a> {
    Float(Cow<'a, Float>),
    /// One that no finite number of bits can hold, such as 1/3.
    Fraction(Fraction),
}

fn made<'a>(x: Float) -> PyResult<Option<Exact<'a>>> {
    Ok(Some(Exact::Float(Cow::Owned(x))))
}

/// Reads one of our own numbers, an `int`, a `float`, or whatever can tell which fraction it is, such as a `Fraction`,
/// a `Decimal` and the numbers of NumPy. Everything else is nothing, and so are arrays.
pub(crate) fn read<'a>(object: &'a Bound<'_, PyAny>) -> PyResult<Option<Exact<'a>>> {
    if let Ok(number) = object.cast::<Number>() {
        Ok(Some(Exact::Float(Cow::Borrowed(&number.get().value))))
    } else if let Ok(x) = object.cast::<PyFloat>() {
        made(x.value().into())
    } else if let Ok(x) = object.cast::<PyInt>() {
        made(read_int(x)?)
    } else {
        read_other(object)
    }
}

fn read_int(x: &Bound<'_, PyInt>) -> PyResult<Float> {
    if let Ok(small) = x.extract::<i64>() {
        return Ok(small.into());
    }
    let (is_negative, digits) = digits_of(x)?;
    Ok(Float::from_digits(is_negative, &digits, 0).map_err(Failure)?)
}

fn digits_of(x: &Bound<'_, PyInt>) -> PyResult<Integer> {
    let bits: usize = x.call_method0("bit_length")?.extract()?;
    let size = x.call_method0("__abs__")?;
    let bytes = size.call_method1("to_bytes", (bits.div_ceil(8), "little"))?;
    let digit =
        |bytes: &[u8]| bytes.iter().rev().fold(0, |digit, &byte| digit << 8 | u64::from(byte));
    let digits = bytes.cast::<PyBytes>()?.as_bytes().chunks(8).map(digit).collect();
    Ok((x.lt(0)?, digits))
}

#[inline(never)]
fn read_other<'a>(object: &Bound<'_, PyAny>) -> PyResult<Option<Exact<'a>>> {
    if let Some(dimensions) = object.getattr_opt("ndim")? {
        if !dimensions.eq(0)? {
            return Ok(None);
        }
        // NumPy turns its numbers into Python's, except for those that Python doesn't have.
        let item = object.call_method0("item")?;
        if !item.get_type().is(object.get_type()) {
            return Ok(match read(&item)? {
                Some(Exact::Float(x)) => Some(Exact::Float(Cow::Owned(x.into_owned()))),
                Some(Exact::Fraction(x)) => Some(Exact::Fraction(x)),
                None => None,
            });
        }
    }
    if object.hasattr("__index__")? {
        return made(read_int(object.call_method0("__index__")?.cast::<PyInt>()?)?);
    }
    if !object.hasattr("as_integer_ratio")? {
        return Ok(None);
    }
    match object.call_method0("as_integer_ratio") {
        Ok(ratio) => read_ratio(&ratio).map(Some),
        // NaN and infinities are not fractions.
        Err(error) => match object.extract::<f64>() {
            Ok(x) if !x.is_finite() => made(x.into()),
            _ => Err(error),
        },
    }
}

/// A pair of whole numbers. The lower one is above zero.
fn read_ratio<'a>(ratio: &Bound<'_, PyAny>) -> PyResult<Exact<'a>> {
    let part = |place: usize| digits_of(ratio.get_item(place)?.cast::<PyInt>()?);
    let ((is_negative, above), (_, below)) = (part(0)?, part(1)?);
    let ones: u32 = below.iter().map(|digit| digit.count_ones()).sum();
    if ones != 1 {
        return Ok(Exact::Fraction(Fraction::new(is_negative, &above, &below).map_err(Failure)?));
    }
    let top = below.last().map_or(0, |digit| i64::from(digit.trailing_zeros()));
    let twos = 64 * (below.len() as i64 - 1) + top;
    let x = Float::from_digits(is_negative, &above, -twos).map_err(Failure)?;
    Ok(Exact::Float(Cow::Owned(x)))
}

/// Whether this is an array, whose entries NumPy has to go through one by one.
pub(crate) fn is_array(object: &Bound<'_, PyAny>) -> PyResult<bool> {
    object.getattr_opt("ndim")?.map_or(Ok(false), |dimensions| dimensions.ne(0))
}

/// The same for a function that needs a binary number. A fraction such as 1/3 is an error.
pub(crate) fn read_float<'a>(object: &'a Bound<'_, PyAny>) -> PyResult<Option<Cow<'a, Float>>> {
    match read(object)? {
        Some(Exact::Float(x)) => Ok(Some(x)),
        Some(Exact::Fraction(_)) => Err(PyTypeError::new_err(format!(
            "{object} would take infinitely many bits. Round it first, with mpf"
        ))),
        None => Ok(None),
    }
}

/// The same for a function that takes no arrays.
pub(crate) fn read_one<'a>(object: &'a Bound<'_, PyAny>) -> PyResult<Cow<'a, Float>> {
    read_float(object)?.ok_or_else(|| no_number(object))
}

/// The error for something that is not a number.
#[cold]
pub(crate) fn no_number(object: &Bound<'_, PyAny>) -> PyErr {
    if object.is_instance_of::<PyComplex>() {
        return Unsupported::new_err("not supported yet: complex numbers");
    }
    let hint = if object.is_instance_of::<PyString>() {
        ". The function mpf turns text into a number"
    } else if object.is_instance_of::<PyList>() || object.is_instance_of::<PyTuple>() {
        ". Many functions take an array, which numpy.array makes of a list"
    } else {
        ""
    };
    match object.get_type().name() {
        Ok(kind) => PyTypeError::new_err(format!("expected a number, not {kind}{hint}")),
        Err(error) => error,
    }
}
