//! The functions, which are methods of a context.
//!
//! The names are mpmath's. What mpmath doesn't have keeps the name that it has in MPFR.

use crate::arithmetic::{Operation, arithmetic};
use crate::arrays::read_list;
use crate::context::{Answer, Context, LONG, call, is_long, keep};
use crate::number::{Number, floor_remainder};
use crate::read::read_one;
use crate::work::Options;
use plimsoll_number as number;
use plimsoll_number::{Float, Round, Whole};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use std::cmp::Ordering;

/// Turns each line of the table into a method that takes numbers or arrays, and gives a number or an array.
macro_rules! functions {
    ($( $(#[doc = $doc:literal])+ $name:ident($($x:ident),+) = $function:expr; )*) => {
        #[pymethods]
        impl Context {
            $(
                $(#[doc = $doc])+
                #[pyo3(signature = ($($x),+, /, **options))]
                fn $name<'py>(
                    slf: &Bound<'py, Self>,
                    $($x: &Bound<'py, PyAny>,)+
                    options: Option<&Bound<'py, PyDict>>,
                ) -> Answer<'py> {
                    call(slf, [$($x),+], options, &|out, [$($x),+], c| {
                        keep(out, ($function)($($x,)+ c))
                    })
                }
            )*
        }
    };
}

functions! {
    /// -x
    fneg(x) = number::neg;
    /// The size of x, without its sign.
    fabs(x) = number::abs;
    /// x²
    sqr(x) = number::sqr;
    /// The square root of x. It is NaN below zero.
    sqrt(x) = number::sqrt;
    /// 1 / sqrt(x), rounded once.
    rec_sqrt(x) = number::rec_sqrt;
    /// sqrt(x² + y²), rounded once.
    hypot(x, y) = number::hypot;
    /// x * y + z, rounded once.
    fma(x, y, z) = number::fma;
    /// x * y - z, rounded once.
    fms(x, y, z) = number::fms;
    /// a * b + c * d, rounded once.
    fmma(a, b, c, d) = number::fmma;
    /// a * b - c * d, rounded once.
    fmms(a, b, c, d) = number::fmms;
    /// x - y if x is larger, and 0 if not.
    dim(x, y) = number::dim;
    /// The smaller one of two numbers. NaN only counts if both are NaN.
    min(x, y) = number::min;
    /// The larger one of two numbers. NaN only counts if both are NaN.
    max(x, y) = number::max;
    /// x with the sign of y.
    copysign(x, y) = number::copy_sign;
    /// -1, 0 or 1, as x is below, equal to or above zero. The sign of NaN is NaN.
    sign(x) = sign;

    /// What is left of x after y was taken away as often as it goes. The result has the sign of y, as in mpmath and
    /// with Python's x % y. In MPFR and C it has the sign of x: that is fmodquo(x, y)[0].
    fmod(x, y) = floor_remainder;
    /// What is left of x after the nearest multiple of y was taken away, as in IEEE 754.
    remainder(x, y) = number::remainder;

    /// The largest whole number that isn't above x. It is then rounded like every result.
    floor(x) = |x, c| number::to_whole_first(x, Whole::By(Round::Down), c);
    /// The smallest whole number that isn't below x. It is then rounded like every result.
    ceil(x) = |x, c| number::to_whole_first(x, Whole::By(Round::Up), c);
    /// The nearest whole number, with halves going to the even one. It is then rounded like every result.
    nint(x) = |x, c| number::to_whole_first(x, Whole::By(Round::Nearest), c);
    /// The whole number before the point. It is then rounded like every result.
    trunc(x) = |x, c| number::to_whole_first(x, Whole::By(Round::Zero), c);
    /// The nearest whole number, with halves going away from zero, as at school. It is then rounded like every result.
    round(x) = |x, c| number::to_whole_first(x, Whole::HalfAway, c);
    /// The next whole number in the direction of rounding= with as many bits as a result. It is rounded in one step.
    rint(x) = |x, c: &mut number::Context| number::to_whole(x, Whole::By(c.rounding), c);
    /// x - floor(x), which is never negative. What comes after the point, with the sign of x, is modf(x)[0].
    frac(x) = |x, c| floor_remainder(x, &Float::from(1), c);

    /// The next number above x that has as many bits as x. A float has 53 of them, and an int 64 or more. For the next
    /// number of the context, make x one first: c.nextabove(c.mpf(x)).
    nextabove(x) = |x, c| Ok((number::next_above(x, c)?, Ordering::Equal));
    /// The next number below x that has as many bits as x. See nextabove.
    nextbelow(x) = |x, c| Ok((number::next_below(x, c)?, Ordering::Equal));
    /// The next number after x in the direction of y that has as many bits as x. See nextabove.
    nexttoward(x, y) = |x, y, c| Ok((number::next_toward(x, y, c)?, Ordering::Equal));
}

fn sign(x: &Float, c: &mut number::Context) -> number::Result<(Float, Ordering)> {
    if x.is_nan() || x.is_zero() {
        return number::round(x, c);
    }
    number::round(&Float::from(if x.is_negative() { -1 } else { 1 }), c)
}

/// The same for `+`, `-`, `*` and `/`, which also take fractions such as 1/3.
macro_rules! operations {
    ($( $(#[doc = $doc:literal])+ $name:ident = $operation:expr; )*) => {
        #[pymethods]
        impl Context {
            $(
                $(#[doc = $doc])+
                #[pyo3(signature = (x, y, /, **options))]
                fn $name<'py>(
                    slf: &Bound<'py, Self>,
                    x: &Bound<'py, PyAny>,
                    y: &Bound<'py, PyAny>,
                    options: Option<&Bound<'py, PyDict>>,
                ) -> Answer<'py> {
                    arithmetic(slf, $operation, [x, y], options)
                }
            )*
        }
    };
}

operations! {
    /// x + y, rounded once.
    fadd = Operation::Add;
    /// x - y, rounded once.
    fsub = Operation::Subtract;
    /// x * y, rounded once.
    fmul = Operation::Multiply;
    /// x / y, rounded once. Dividing by zero gives an infinity, and raises a flag.
    fdiv = Operation::Divide;
}

/// Turns each line into a method that says something about a number.
macro_rules! questions {
    ($( $(#[doc = $doc:literal])+ $name:ident = $question:expr; )*) => {
        #[pymethods]
        impl Context {
            $(
                $(#[doc = $doc])+
                #[pyo3(signature = (x, /))]
                fn $name(&self, x: &Bound<'_, PyAny>) -> PyResult<bool> {
                    Ok($question(&*read_one(x)?))
                }
            )*
        }
    };
}

questions! {
    /// Whether x is not a number.
    isnan = Float::is_nan;
    /// Whether x is plus or minus infinity.
    isinf = Float::is_infinite;
    /// Whether x is neither NaN nor infinite.
    isfinite = Float::is_finite;
    /// Whether x is neither NaN nor infinite nor zero.
    isnormal = Float::is_regular;
    /// Whether x is a whole number.
    isint = Float::is_whole;
    /// Whether x has a minus sign. Zeros and NaN have signs, too.
    signbit = Float::is_negative;
}

#[pymethods]
impl Context {
    /// The sum of a list or an array, rounded once.
    #[pyo3(signature = (terms, /, **options))]
    fn fsum<'py>(
        slf: &Bound<'py, Self>,
        terms: &Bound<'py, PyAny>,
        options: Option<&Bound<'py, PyDict>>,
    ) -> Answer<'py> {
        let terms = read_list(terms)?;
        let options = Options::read(options)?;
        let is_long = terms.len() > 10_000 || terms.iter().any(is_long);
        Context::number(slf, options.as_ref(), is_long, |out, c| keep(out, number::sum(&terms, c)))
    }

    /// a[0] * b[0] + a[1] * b[1] + ..., rounded once.
    #[pyo3(signature = (a, b, /, **options))]
    fn fdot<'py>(
        slf: &Bound<'py, Self>,
        a: &Bound<'py, PyAny>,
        b: &Bound<'py, PyAny>,
        options: Option<&Bound<'py, PyDict>>,
    ) -> Answer<'py> {
        let (a, b) = (read_list(a)?, read_list(b)?);
        let options = Options::read(options)?;
        let is_long = a.len() > 10_000 || a.iter().chain(&b).any(is_long);
        Context::number(slf, options.as_ref(), is_long, |out, c| keep(out, number::dot(&a, &b, c)))
    }
}

/// A function that gives a number and an int.
fn with_int<'py>(
    context: &Bound<'py, Context>,
    numbers: &[&Float],
    options: Option<&Bound<'py, PyDict>>,
    work: impl FnOnce(&mut number::Context) -> number::Result<(Float, i64, Ordering)> + Send,
) -> PyResult<(Bound<'py, PyAny>, i64)> {
    let options = Options::read(options)?;
    let mut int = 0;
    let is_long = numbers.iter().any(|x| is_long(x));
    let number = Context::number(context, options.as_ref(), is_long, |out, c| {
        let (value, other, direction) = work(c)?;
        int = other;
        *out = value;
        Ok(direction)
    })?;
    Ok((number, int))
}

/// What gives more than one number, or takes something else than numbers.
#[pymethods]
impl Context {
    /// x * 2**n
    #[pyo3(signature = (x, n, /, **options))]
    fn ldexp<'py>(
        slf: &Bound<'py, Self>,
        x: &Bound<'py, PyAny>,
        n: i64,
        options: Option<&Bound<'py, PyDict>>,
    ) -> Answer<'py> {
        call(slf, [x], options, &move |out, [x], c| keep(out, number::scale(x, n, c)))
    }

    /// A number y from 1/2 to 1, with the sign of x, and an int n, so that x = y * 2**n.
    #[pyo3(signature = (x, /, **options))]
    fn frexp<'py>(
        slf: &Bound<'py, Self>,
        x: &Bound<'py, PyAny>,
        options: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<(Bound<'py, PyAny>, i64)> {
        let x = read_one(x)?;
        with_int(slf, &[&x], options, |c| number::fraction_and_exponent(&x, c))
    }

    /// What comes after the point, and the whole number before it, as math.modf gives them. Both have the sign of x.
    #[pyo3(signature = (x, /, **options))]
    fn modf<'py>(
        slf: &Bound<'py, Self>,
        x: &Bound<'py, PyAny>,
        options: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<(Bound<'py, PyAny>, Bound<'py, Number>)> {
        let (x, options) = (read_one(x)?, Options::read(options)?);
        let mut whole = (Float::default(), Ordering::Equal);
        let part = Context::number(slf, options.as_ref(), is_long(&x), |out, c| {
            let [before, after] = number::split(&x, c)?;
            whole = before;
            keep(out, Ok(after))
        })?;
        Ok((part, Bound::new(slf.py(), Number::new(slf, whole.0, whole.1))?))
    }

    /// The remainder of x / y with the sign of x, as in C and MPFR, and the last bits of the quotient as an int.
    #[pyo3(signature = (x, y, /, **options))]
    fn fmodquo<'py>(
        slf: &Bound<'py, Self>,
        x: &Bound<'py, PyAny>,
        y: &Bound<'py, PyAny>,
        options: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<(Bound<'py, PyAny>, i64)> {
        let (x, y) = (read_one(x)?, read_one(y)?);
        with_int(slf, &[&x, &y], options, |c| number::fmod_quotient(&x, &y, c))
    }

    /// The same as remainder(x, y), and the last bits of the quotient as an int.
    #[pyo3(signature = (x, y, /, **options))]
    fn remquo<'py>(
        slf: &Bound<'py, Self>,
        x: &Bound<'py, PyAny>,
        y: &Bound<'py, PyAny>,
        options: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<(Bound<'py, PyAny>, i64)> {
        let (x, y) = (read_one(x)?, read_one(y)?);
        with_int(slf, &[&x, &y], options, |c| number::remainder_quotient(&x, &y, c))
    }

    /// -1, 0 or 1, as x is below, equal to or above y. If one of them is NaN, it is 0 and raises the flag `range`.
    #[pyo3(signature = (x, y, /))]
    fn cmp(slf: &Bound<'_, Self>, x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>) -> PyResult<i8> {
        let (x, y) = (read_one(x)?, read_one(y)?);
        slf.get().compute(slf.py(), None, false, |c| Ok(number::compare(&x, &y, c) as i8))
    }

    /// The same without the signs of x and y.
    #[pyo3(signature = (x, y, /))]
    fn cmpabs(slf: &Bound<'_, Self>, x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>) -> PyResult<i8> {
        let (x, y) = (read_one(x)?, read_one(y)?);
        slf.get().compute(slf.py(), None, false, |c| Ok(number::compare_abs(&x, &y, c) as i8))
    }

    /// Whether x comes before y, or is the same, in an order that has a place for NaN and for the sign of zero.
    #[pyo3(signature = (x, y, /))]
    fn total_order_p(&self, x: &Bound<'_, PyAny>, y: &Bound<'_, PyAny>) -> PyResult<bool> {
        Ok(read_one(x)?.total_cmp(&*read_one(y)?).is_le())
    }

    /// The text of x with n digits, to a base from 2 to 62.
    #[pyo3(signature = (x, /, n = 6, base = 10, **options))]
    fn nstr<'py>(
        slf: &Bound<'py, Self>,
        x: &Bound<'py, PyAny>,
        n: usize,
        base: u8,
        options: Option<&Bound<'py, PyDict>>,
    ) -> PyResult<String> {
        let (x, options) = (read_one(x)?, Options::read(options)?);
        let is_long = is_long(&x) || n as u64 > LONG / 4;
        slf.get().compute(slf.py(), options.as_ref(), is_long, |c| {
            Ok(number::to_text(&x, base, Some(n), c)?.0.to_string())
        })
    }

    /// Takes the bits away from x that a tiny number of an IEEE format doesn't have. It looks at x.direction, so that
    /// nothing is rounded twice. The exponent range is that of the context.
    #[pyo3(signature = (x, /, **options))]
    fn subnormalize<'py>(
        slf: &Bound<'py, Self>,
        x: &Bound<'py, Number>,
        options: Option<&Bound<'py, PyDict>>,
    ) -> Answer<'py> {
        let (x, options) = (x.get(), Options::read(options)?);
        Context::number(slf, options.as_ref(), is_long(&x.value), |out, c| {
            keep(out, number::subnormalize(&x.value, x.direction, c))
        })
    }

    /// Brings x into the exponent range of this context. It looks at x.direction, and raises the flags again.
    #[pyo3(signature = (x, /, **options))]
    fn check_range<'py>(
        slf: &Bound<'py, Self>,
        x: &Bound<'py, Number>,
        options: Option<&Bound<'py, PyDict>>,
    ) -> Answer<'py> {
        let (x, options) = (x.get(), Options::read(options)?);
        Context::number(slf, options.as_ref(), is_long(&x.value), |out, c| {
            keep(out, number::check_range(&x.value, x.direction, c))
        })
    }
}
