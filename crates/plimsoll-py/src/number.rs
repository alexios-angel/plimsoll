//! `mpf`: a number, the direction in which it was rounded, and the context that it belongs to.

use crate::arithmetic::{Operation, of_pair};
use crate::context::{Answer, Context, is_long, keep};
use crate::errors::{Failure, Unsupported};
use crate::read::{Exact, read, read_float};
use crate::work::run;
use crate::write::write_integer;
use plimsoll_number as number;
use plimsoll_number::{Float, Result, Round};
use pyo3::basic::CompareOp;
use pyo3::exceptions::PyValueError;
use pyo3::prelude::*;
use pyo3::types::PyBool;
use std::cmp::Ordering;

/// A binary floating-point number. A context makes it: Context(prec=53).mpf("0.1").
///
/// Its operators round as that context says. The other number has to belong to the same context, or be exact, such as
/// an int, a float or a Fraction. Only % takes no Fraction such as 1/3, which has no end in binary.
///
/// Formatting such as f"{x:.3f}" is not supported yet. Context.nstr writes a number with so many digits.
#[pyclass(frozen, module = "plimsoll", name = "mpf")]
pub struct Number {
    pub value: Float,
    pub direction: Ordering,
    context: Py<Context>,
}

impl Number {
    #[inline(always)]
    pub fn new(context: &Bound<'_, Context>, value: Float, direction: Ordering) -> Number {
        Number { value, direction, context: context.clone().unbind() }
    }

    /// Something that has nothing to do with the context, such as a comparison or the way to an `int`.
    fn exactly<T: Send>(
        &self,
        py: Python<'_>,
        rounding: Round,
        work: impl FnOnce(&Float, &mut number::Context) -> Result<T> + Send,
    ) -> PyResult<T> {
        let mut c = number::Context::new(1).map_err(Failure)?;
        c.rounding = rounding;
        if is_long(&self.value) {
            return run(py, &mut c, |c| work(&self.value, c));
        }
        Ok(work(&self.value, &mut c).map_err(Failure)?)
    }

    fn to_int<'py>(&self, py: Python<'py>, rounding: Round) -> Answer<'py> {
        let (whole, _) = self.exactly(py, rounding, number::to_integer)?;
        write_integer(py, &whole)
    }

    /// Works out a function of this number, rounded as its context says.
    fn call<'py>(
        &self,
        py: Python<'py>,
        function: fn(&Float, &mut number::Context) -> Result<(Float, Ordering)>,
    ) -> Answer<'py> {
        Context::number(self.context.bind(py), None, is_long(&self.value), |out, c| {
            keep(out, function(&self.value, c))
        })
    }
}

/// `x + y` and so on, where `own` is one of them. If the other one is not a number, Python tries that object's own
/// operator.
#[inline(always)]
fn operator<'py>(
    operation: Operation,
    own: &Bound<'py, Number>,
    other: &Bound<'py, PyAny>,
    is_swapped: bool,
) -> Answer<'py> {
    let (py, x) = (own.py(), own.get());
    let context = x.context.bind(py);
    let Ok(y) = other.cast::<Number>() else {
        let pair = if is_swapped { [other, own.as_any()] } else { [own.as_any(), other] };
        let answer = of_pair(context, operation, pair, None)?;
        return Ok(answer.unwrap_or_else(|| py.NotImplemented().into_bound(py)));
    };
    let y = y.get();
    if !y.context.is(&x.context) {
        return Err(mixed());
    }
    let is_long = is_long(&x.value) || is_long(&y.value);
    Context::number(context, None, is_long, |out, c| {
        operation.of_floats(out, &x.value, &y.value, c)
    })
}

#[cold]
fn mixed() -> PyErr {
    PyValueError::new_err(
        "these numbers belong to different contexts. Write c.fadd(a, b), c.fmul(a, b) and so on with \
         the context c that says how to round",
    )
}

/// `x % y` as in Python: the result has the sign of y, or is zero.
///
/// The remainder with the sign of x is a multiple of the last place of x or of y, and it is no larger than either of
/// them. So it fits into as many bits as the longer one has, and y is added to it exactly before anything is rounded.
pub(crate) fn floor_remainder(
    x: &Float,
    y: &Float,
    c: &mut number::Context,
) -> Result<(Float, Ordering)> {
    let mut wide = c.clone();
    wide.precision = x.precision().max(y.precision());
    wide.exponents = number::ExponentRange::WIDEST;
    let (rest, _) = number::fmod(x, y, &mut wide)?;
    if rest.is_regular() && rest.is_negative() != y.is_negative() {
        return number::add(&rest, y, c);
    }
    if rest.is_zero() {
        return number::with_sign(&rest, y.is_negative(), c);
    }
    number::round(&rest, c)
}

/// `x % y`, where `own` is one of them.
fn remainder<'py>(
    own: &Bound<'py, Number>,
    other: &Bound<'py, PyAny>,
    is_swapped: bool,
) -> Answer<'py> {
    let py = own.py();
    let Number { value, context, .. } = own.get();
    if other.cast::<Number>().is_ok_and(|other| !other.get().context.is(context)) {
        return Err(mixed());
    }
    let Some(other) = read_float(other)? else { return Ok(py.NotImplemented().into_bound(py)) };
    let (x, y) = if is_swapped { (&*other, value) } else { (value, &*other) };
    let is_long = is_long(x) || is_long(y);
    Context::number(context.bind(py), None, is_long, |out, c| keep(out, floor_remainder(x, y, c)))
}

/// Python's rule for all numbers: those that are equal have the same hash, whatever their type. It is described in its
/// manual under "Hashing of numeric types".
fn hash(x: &Float) -> isize {
    // 2^BITS - 1 is a prime number, and all calculations are modulo that. So 2^BITS counts as 1.
    const BITS: u32 = if isize::BITS == 64 { 61 } else { 31 };
    const PRIME: u128 = (1 << BITS) - 1;
    let size = match x.exponent() {
        None if x.is_infinite() => 314_159,
        None => 0,
        Some(exponent) => {
            let digits = x.digits();
            let sum = digits
                .iter()
                .rev()
                .fold(0, |sum, &digit| ((sum << (64 % BITS)) + u128::from(digit)) % PRIME);
            let twos = exponent - 64 * digits.len() as i64;
            (sum << twos.rem_euclid(i64::from(BITS))) % PRIME
        }
    };
    if x.is_negative() { -(size as isize) } else { size as isize }
}

#[pymethods]
impl Number {
    /// How many bits it has.
    #[getter]
    fn prec(&self) -> u64 {
        self.value.precision()
    }

    /// Whether it is below (-1), equal to (0) or above (1) the true value that it was rounded from.
    #[getter]
    fn direction(&self) -> i8 {
        self.direction as i8
    }

    /// The context that it belongs to.
    #[getter]
    fn context<'py>(&self, py: Python<'py>) -> Bound<'py, Context> {
        self.context.bind(py).clone()
    }

    /// An odd whole number and an exponent of 2 that give it exactly. For zero, both are 0.
    #[getter]
    fn man_exp<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyAny>, i64)> {
        let bits = self.value.min_precision();
        let (whole, exponent) = self.exactly(py, Round::Nearest, |x, c| {
            c.precision = bits.max(1);
            c.exponents = number::ExponentRange::WIDEST;
            let (x, _) = number::round(x, c)?;
            number::to_integer_and_exponent(&x, c)
        })?;
        Ok((write_integer(py, &whole)?, if self.value.is_zero() { 0 } else { exponent }))
    }

    /// The fraction that it is exactly, as a pair of ints.
    fn as_integer_ratio<'py>(
        &self,
        py: Python<'py>,
    ) -> PyResult<(Bound<'py, PyAny>, Bound<'py, PyAny>)> {
        let (sign, above, below) = self.exactly(py, Round::Nearest, number::to_fraction)?;
        Ok((write_integer(py, &(sign, above))?, write_integer(py, &(false, below))?))
    }

    fn __add__<'py>(slf: &Bound<'py, Self>, other: &Bound<'py, PyAny>) -> Answer<'py> {
        operator(Operation::Add, slf, other, false)
    }

    fn __radd__<'py>(slf: &Bound<'py, Self>, other: &Bound<'py, PyAny>) -> Answer<'py> {
        operator(Operation::Add, slf, other, true)
    }

    fn __sub__<'py>(slf: &Bound<'py, Self>, other: &Bound<'py, PyAny>) -> Answer<'py> {
        operator(Operation::Subtract, slf, other, false)
    }

    fn __rsub__<'py>(slf: &Bound<'py, Self>, other: &Bound<'py, PyAny>) -> Answer<'py> {
        operator(Operation::Subtract, slf, other, true)
    }

    fn __mul__<'py>(slf: &Bound<'py, Self>, other: &Bound<'py, PyAny>) -> Answer<'py> {
        operator(Operation::Multiply, slf, other, false)
    }

    fn __rmul__<'py>(slf: &Bound<'py, Self>, other: &Bound<'py, PyAny>) -> Answer<'py> {
        operator(Operation::Multiply, slf, other, true)
    }

    fn __truediv__<'py>(slf: &Bound<'py, Self>, other: &Bound<'py, PyAny>) -> Answer<'py> {
        operator(Operation::Divide, slf, other, false)
    }

    fn __rtruediv__<'py>(slf: &Bound<'py, Self>, other: &Bound<'py, PyAny>) -> Answer<'py> {
        operator(Operation::Divide, slf, other, true)
    }

    fn __mod__<'py>(slf: &Bound<'py, Self>, other: &Bound<'py, PyAny>) -> Answer<'py> {
        remainder(slf, other, false)
    }

    fn __rmod__<'py>(slf: &Bound<'py, Self>, other: &Bound<'py, PyAny>) -> Answer<'py> {
        remainder(slf, other, true)
    }

    fn __neg__<'py>(&self, py: Python<'py>) -> Answer<'py> {
        self.call(py, number::neg)
    }

    fn __pos__<'py>(&self, py: Python<'py>) -> Answer<'py> {
        self.call(py, number::round)
    }

    fn __abs__<'py>(&self, py: Python<'py>) -> Answer<'py> {
        self.call(py, number::abs)
    }

    /// Comparisons are exact, so the other number may belong to any context.
    fn __richcmp__<'py>(
        &self,
        py: Python<'py>,
        other: &Bound<'py, PyAny>,
        how: CompareOp,
    ) -> Answer<'py> {
        let order = match read(other)? {
            None => return Ok(py.NotImplemented().into_bound(py)),
            Some(Exact::Float(other)) => self.value.partial_cmp(&*other),
            Some(Exact::Fraction(_)) if self.value.is_nan() => None,
            Some(Exact::Fraction(other)) => Some(
                self.exactly(py, Round::Nearest, |x, c| number::compare_fraction(x, &other, c))?,
            ),
        };
        // NaN is different from everything.
        let answer = order.map_or(matches!(how, CompareOp::Ne), |order| how.matches(order));
        Ok(PyBool::new(py, answer).to_owned().into_any())
    }

    fn __hash__(slf: &Bound<'_, Self>) -> isize {
        let x = &slf.get().value;
        // Every NaN is a value of its own.
        if x.is_nan() { slf.as_ptr() as isize >> 4 } else { hash(x) }
    }

    fn __bool__(&self) -> bool {
        !self.value.is_zero()
    }

    fn __float__(&self, py: Python<'_>) -> f64 {
        self.value.to_f64(self.context.bind(py).get().rounding)
    }

    /// Without what comes after the point.
    fn __int__<'py>(&self, py: Python<'py>) -> Answer<'py> {
        self.to_int(py, Round::Zero)
    }

    fn __trunc__<'py>(&self, py: Python<'py>) -> Answer<'py> {
        self.to_int(py, Round::Zero)
    }

    fn __floor__<'py>(&self, py: Python<'py>) -> Answer<'py> {
        self.to_int(py, Round::Down)
    }

    fn __ceil__<'py>(&self, py: Python<'py>) -> Answer<'py> {
        self.to_int(py, Round::Up)
    }

    /// The nearest int. Halves go to the even one.
    #[pyo3(signature = (ndigits = None))]
    fn __round__<'py>(&self, py: Python<'py>, ndigits: Option<&Bound<'py, PyAny>>) -> Answer<'py> {
        if ndigits.is_some() {
            return Err(Unsupported::new_err("not supported yet: rounding to decimal places"));
        }
        self.to_int(py, Round::Nearest)
    }

    fn __format__(&self, py: Python<'_>, spec: &str) -> PyResult<String> {
        if !spec.is_empty() {
            return Err(Unsupported::new_err(
                "not supported yet: format specifications. nstr writes a number with so many digits",
            ));
        }
        self.__str__(py)
    }

    /// Numbers never change, so a copy is the number itself.
    fn __copy__(slf: Py<Self>) -> Py<Self> {
        slf
    }

    fn __deepcopy__(slf: Py<Self>, _memo: &Bound<'_, PyAny>) -> Py<Self> {
        slf
    }

    /// For pickle: a text to the base 16 holds all bits.
    fn __reduce__<'py>(&self, py: Python<'py>) -> PyResult<(Bound<'py, PyAny>, (String, u64, i8))> {
        let write = |x: &Float, c: &mut number::Context| number::to_text(x, 16, None, c);
        let (text, _) = self.exactly(py, Round::Nearest, write)?;
        let restore = self.context.bind(py).getattr("_restore")?;
        Ok((restore, (text.to_string(), self.prec(), self.direction())))
    }

    /// The shortest text that gives the same number back.
    fn __str__(&self, py: Python<'_>) -> PyResult<String> {
        let shortest = |x: &Float, c: &mut number::Context| number::to_shortest_text(x, 10, c);
        Ok(self.exactly(py, Round::Nearest, shortest)?.to_string())
    }

    fn __repr__(&self, py: Python<'_>) -> PyResult<String> {
        Ok(format!("mpf('{}')", self.__str__(py)?))
    }
}
