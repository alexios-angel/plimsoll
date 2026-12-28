//! `Context`: precision, rounding, exponent range and flags, and how a function is called with them.

use crate::arrays;
use crate::errors::Failure;
use crate::flags::{Flags, bits};
use crate::number::Number;
use crate::object;
use crate::read::{Exact, is_array, read, read_float};
use crate::work::{Options, read_rounding, rounding_letter, run};
use plimsoll_number as number;
use plimsoll_number::{ExponentRange, Float, Result, Round};
use pyo3::exceptions::PyTypeError;
use pyo3::prelude::*;
use pyo3::types::{IntoPyDict, PyDict, PyString};
use std::borrow::Cow;
use std::cmp::Ordering;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

/// How results are rounded, and what happened on the way. All functions are its methods.
///
/// Each function that returns a number or a text takes four options, which hold for this call: prec= and rounding=
/// replace the settings of the context, and seconds= and megabytes= are limits. A call that would exceed one of them
/// raises LimitReached. For an array, seconds= holds for all entries together, and megabytes= for each one.
///
/// The settings never change, so threads may share a context. Functions only raise its flags. Nothing clears them but
/// you.
///
/// Exponents belong to numbers written as 0.1... * 2**exponent, as in MPFR: 1 has the exponent 1.
#[pyclass(frozen, module = "plimsoll")]
pub struct Context {
    precision: u64,
    pub rounding: Round,
    exponents: ExponentRange,
    flags: AtomicU8,
}

pub(crate) type Answer<'py> = PyResult<Bound<'py, PyAny>>;

/// The same, or nothing if something that was given is not a number.
pub(crate) type Found<'py> = PyResult<Option<Bound<'py, PyAny>>>;

/// Writes what the library makes of numbers that are known exactly, and gives the direction.
pub(crate) type Function<const N: usize> =
    dyn Fn(&mut Float, [&Float; N], &mut number::Context) -> Result<Ordering> + Sync;

/// Work with longer numbers than this lets other threads of Python run. For shorter ones, switching to them and back
/// takes longer than the work.
pub(crate) const LONG: u64 = 1 << 15;

pub(crate) fn is_long(x: &Float) -> bool {
    x.precision() > LONG
}

/// Puts a result where it belongs.
#[inline(always)]
pub(crate) fn keep(out: &mut Float, result: Result<(Float, Ordering)>) -> Result<Ordering> {
    let (value, direction) = result?;
    *out = value;
    Ok(direction)
}

impl Context {
    /// Works with a copy of the settings, and keeps the flags.
    #[inline(always)]
    pub fn compute<T: Send>(
        &self,
        py: Python<'_>,
        options: Option<&Options>,
        is_long: bool,
        work: impl FnOnce(&mut number::Context) -> Result<T> + Send,
    ) -> PyResult<T> {
        let mut c = number::Context::new(self.precision).map_err(Failure)?;
        c.rounding = self.rounding;
        c.exponents = self.exponents;
        if let Some(options) = options {
            options.change(&mut c);
            // Short calculations never look at the clock, but an array can have many of them.
            c.limits.check().map_err(Failure)?;
        }
        let result = if is_long || c.precision > LONG {
            run(py, &mut c, work)
        } else {
            work(&mut c).map_err(|error| Failure(error).into())
        };
        let raised = bits(c.flags);
        // Looking first is much faster than writing each time.
        if self.flags.load(Relaxed) & raised != raised {
            self.flags.fetch_or(raised, Relaxed);
        }
        result
    }

    /// The same for a single number, which then belongs to the context.
    #[inline(always)]
    pub fn number<'py>(
        slf: &Bound<'py, Self>,
        options: Option<&Options>,
        is_long: bool,
        work: impl FnOnce(&mut Float, &mut number::Context) -> Result<Ordering> + Send,
    ) -> Answer<'py> {
        let (py, own) = (slf.py(), slf.get());
        let precision = options.and_then(|options| options.precision).unwrap_or(own.precision);
        if !is_long && precision <= LONG {
            return object::create(slf, |out| own.compute(py, options, false, |c| work(out, c)));
        }
        let mut value = Float::default();
        let direction = own.compute(py, options, true, |c| work(&mut value, c))?;
        Ok(Bound::new(py, Number::new(slf, value, direction))?.into_any())
    }

    /// The number itself, rounded.
    pub fn rounded<'py>(
        slf: &Bound<'py, Self>,
        x: &Bound<'py, PyAny>,
        options: Option<&Options>,
    ) -> Found<'py> {
        let result = match read(x)? {
            None => return Ok(None),
            Some(Exact::Float(x)) => {
                Context::number(slf, options, is_long(&x), |out, c| number::round_to(out, &x, c))
            }
            Some(Exact::Fraction(x)) => Context::number(slf, options, false, |out, c| {
                keep(out, number::add_fraction(&Float::zero(false), &x, c))
            }),
        };
        result.map(Some)
    }
}

/// Calls a function for numbers, or for each entry of arrays. The results belong to the context.
pub(crate) fn call<'py, const N: usize>(
    context: &Bound<'py, Context>,
    arguments: [&Bound<'py, PyAny>; N],
    options: Option<&Bound<'py, PyDict>>,
    function: &Function<N>,
) -> Answer<'py> {
    let options = Options::read(options)?;
    let once = |arguments: [&Bound<'py, PyAny>; N]| -> Found<'py> {
        let mut numbers = std::array::from_fn(|_| Cow::Owned(Float::default()));
        for (number, argument) in numbers.iter_mut().zip(arguments) {
            let Some(x) = read_float(argument)? else { return Ok(None) };
            *number = x;
        }
        let numbers = numbers.each_ref().map(|number| &**number);
        let is_long = numbers.iter().any(|x| is_long(x));
        let work = |out: &mut Float, c: &mut number::Context| function(out, numbers, c);
        Context::number(context, options.as_ref(), is_long, work).map(Some)
    };
    match once(arguments)? {
        Some(answer) => Ok(answer),
        None => arrays::map(arguments, &once),
    }
}

#[pymethods]
impl Context {
    #[new]
    #[pyo3(signature = (prec = 53, rounding = "n", *, emin = None, emax = None))]
    fn new(prec: u64, rounding: &str, emin: Option<i64>, emax: Option<i64>) -> PyResult<Context> {
        let usual = ExponentRange::default();
        let (min, max) = (emin.unwrap_or(usual.min()), emax.unwrap_or(usual.max()));
        Ok(Context {
            precision: number::Context::new(prec).map_err(Failure)?.precision,
            rounding: read_rounding(rounding)?,
            exponents: ExponentRange::new(min, max).map_err(Failure)?,
            flags: AtomicU8::new(0),
        })
    }

    /// How many bits a result has.
    #[getter]
    fn prec(&self) -> u64 {
        self.precision
    }

    /// How a result is rounded: "n" to the nearest number, "f" down, "c" up, "d" towards zero, "u" away from zero.
    #[getter]
    fn rounding(&self) -> &'static str {
        rounding_letter(self.rounding)
    }

    /// The smallest exponent that a result may have.
    #[getter]
    fn emin(&self) -> i64 {
        self.exponents.min()
    }

    /// The largest exponent that a result may have.
    #[getter]
    fn emax(&self) -> i64 {
        self.exponents.max()
    }

    /// What happened so far. Write c.flags = Flags() to forget it.
    #[getter]
    fn flags(&self) -> Flags {
        Flags::from_bits(self.flags.load(Relaxed))
    }

    #[setter]
    fn set_flags(&self, flags: &Bound<'_, Flags>) {
        self.flags.store(flags.get().to_bits(), Relaxed);
    }

    fn __repr__(&self) -> String {
        let (own, usual) = (self.exponents, ExponentRange::default());
        let mut text = format!("Context(prec={}, rounding='{}'", self.precision, self.rounding());
        for (name, own, usual) in
            [("emin", own.min(), usual.min()), ("emax", own.max(), usual.max())]
        {
            if own != usual {
                text += &format!(", {name}={own}");
            }
        }
        text + ")"
    }

    /// A number, rounded once: from an int, a float, a Fraction or a text such as "0.1", or from an array of them. Only
    /// text has a base, from 2 to 62. With base 0, a prefix such as 0x says which one it is.
    #[pyo3(signature = (x, /, base = 10, **options))]
    fn mpf<'py>(
        slf: &Bound<'py, Self>,
        x: &Bound<'py, PyAny>,
        base: u8,
        options: Option<&Bound<'py, PyDict>>,
    ) -> Answer<'py> {
        let options = Options::read(options)?;
        let once = |[x]: [&Bound<'py, PyAny>; 1]| {
            let Ok(text) = x.cast::<PyString>() else {
                if base != 10 && !is_array(x)? {
                    return Err(PyTypeError::new_err("only text has a base"));
                }
                return Context::rounded(slf, x, options.as_ref());
            };
            let text = text.to_cow()?;
            let is_long = text.len() as u64 > LONG / 4;
            // Like Python's float, this allows spaces at both ends.
            let text = text.trim_end();
            let work = |out: &mut Float, c: &mut number::Context| {
                keep(out, number::from_text(text, base, c))
            };
            Context::number(slf, options.as_ref(), is_long, work).map(Some)
        };
        if let Some(number) = once([x])? {
            return Ok(number);
        }
        let doubles =
            if base == 10 { arrays::round_doubles(slf, x, options.as_ref())? } else { None };
        doubles.map_or_else(|| arrays::map([x], &once), Ok)
    }

    /// For copies and for pickle.
    fn __getnewargs_ex__<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<((u64, &'static str), Bound<'py, PyDict>)> {
        let exponents = [("emin", self.emin()), ("emax", self.emax())].into_py_dict(py)?;
        Ok(((self.prec(), self.rounding()), exponents))
    }

    fn __getstate__(&self) -> u8 {
        self.flags.load(Relaxed)
    }

    fn __setstate__(&self, flags: u8) {
        self.flags.store(flags, Relaxed);
    }

    /// Makes a number again that pickle has taken apart.
    #[pyo3(name = "_restore")]
    fn restore(slf: &Bound<'_, Self>, text: &str, prec: u64, direction: i8) -> PyResult<Number> {
        let mut c = number::Context::new(prec).map_err(Failure)?;
        c.exponents = ExponentRange::WIDEST;
        let (value, _) = number::from_text(text, 16, &mut c).map_err(Failure)?;
        Ok(Number::new(slf, value, direction.cmp(&0)))
    }
}
