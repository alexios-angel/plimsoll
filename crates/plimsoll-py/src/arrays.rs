//! Arrays of NumPy. The results are arrays of objects, so that everything that NumPy can do still works.
//!
//! NumPy is only imported when somebody brings an array. How numbers get out of one comes from Sorrel,
//! crates/sorrel-py/src/arrays.rs (Alexios Angel, 2026, LGPL-3.0-or-later).

use crate::context::{Answer, Context, Found};
use crate::read::{is_array, no_number, read, read_one};
use crate::work::Options;
use plimsoll_number::{self as number, Float};
use pyo3::buffer::PyBuffer;
use pyo3::prelude::*;
use pyo3::types::{PyList, PyTuple};

/// How many entries are worked out between two looks for signals such as Ctrl-C.
const BETWEEN_LOOKS: usize = 1 << 10;

/// Calls the function for each entry. NumPy brings all arguments to the same shape first, by its own rules. It is an
/// error if an argument is neither a number nor an array, or if the function can't do anything with an entry.
pub(crate) fn map<'py, const N: usize>(
    arguments: [&Bound<'py, PyAny>; N],
    function: &dyn Fn([&Bound<'py, PyAny>; N]) -> Found<'py>,
) -> Answer<'py> {
    for argument in arguments {
        if read(argument)?.is_none() && !is_array(argument)? {
            return Err(no_number(argument));
        }
    }
    let py = arguments[0].py();
    let numpy = py.import("numpy")?;
    let same = numpy.call_method1("broadcast_arrays", PyTuple::new(py, arguments)?)?;
    let same: Vec<Bound<'py, PyAny>> = same.try_iter()?.collect::<PyResult<_>>()?;
    let list = |array: &Bound<'py, PyAny>| -> PyResult<Bound<'py, PyList>> {
        Ok(array.call_method0("ravel")?.call_method0("tolist")?.cast_into()?)
    };
    let lists: Vec<_> = same.iter().map(list).collect::<PyResult<_>>()?;
    let results = for_each(py, lists[0].len(), |place| {
        let entries: Vec<_> =
            lists.iter().map(|list| list.get_item(place)).collect::<PyResult<_>>()?;
        let entries = std::array::from_fn(|i| &entries[i]);
        function(entries)?.ok_or_else(|| {
            let other = entries.iter().find(|entry| !matches!(read(entry), Ok(Some(_))));
            no_number(other.unwrap_or(&entries[0]))
        })
    })?;
    array(py, results, &same[0].getattr("shape")?)
}

/// Calls the function for so many places. Now and then, it looks for signals such as Ctrl-C.
fn for_each<'py>(
    py: Python<'py>,
    count: usize,
    function: impl Fn(usize) -> Answer<'py>,
) -> PyResult<Vec<Bound<'py, PyAny>>> {
    let one = |place: usize| {
        if place.is_multiple_of(BETWEEN_LOOKS) {
            py.check_signals()?;
        }
        function(place)
    };
    (0..count).map(one).collect()
}

/// An array of objects.
fn array<'py>(
    py: Python<'py>,
    numbers: Vec<Bound<'py, PyAny>>,
    shape: &Bound<'py, PyAny>,
) -> Answer<'py> {
    let count = numbers.len();
    let list = PyList::new(py, numbers)?;
    let array = py.import("numpy")?.call_method1("fromiter", (list, "object", count))?;
    array.call_method1("reshape", (shape,))
}

/// The entries of an array of doubles, or of shorter numbers with a point.
pub(crate) fn read_doubles(array: &Bound<'_, PyAny>) -> PyResult<Option<Vec<f64>>> {
    let Some(kind) = array.getattr_opt("dtype")? else { return Ok(None) };
    let size: usize = kind.getattr("itemsize")?.extract()?;
    if !kind.getattr("kind")?.eq("f")? || size > 8 {
        return Ok(None);
    }
    // This also takes what only looks like an array, such as a column of a table in pandas.
    let doubles = array.py().import("numpy")?.call_method1("asarray", (array, "float64"))?;
    Ok(Some(PyBuffer::<f64>::get(&doubles)?.to_vec(array.py())?))
}

/// The numbers in an array of doubles, rounded. This is much faster than going through Python's `float`.
pub(crate) fn round_doubles<'py>(
    context: &Bound<'py, Context>,
    doubles: &Bound<'py, PyAny>,
    options: Option<&Options>,
) -> PyResult<Option<Bound<'py, PyAny>>> {
    let Some(entries) = read_doubles(doubles)? else { return Ok(None) };
    let numbers = for_each(context.py(), entries.len(), |place| {
        let x = entries[place];
        Context::number(context, options, false, |out, c| number::from_f64_to(out, x, c))
    })?;
    array(context.py(), numbers, &doubles.getattr("shape")?).map(Some)
}

/// The entries of a list, an array or anything else that one can go through.
pub(crate) fn read_list(list: &Bound<'_, PyAny>) -> PyResult<Vec<Float>> {
    if let Some(doubles) = read_doubles(list)? {
        return Ok(doubles.into_iter().map(Float::from).collect());
    }
    let py = list.py();
    let entries = if is_array(list)? {
        py.import("numpy")?.call_method1("ravel", (list,))?.try_iter()
    } else {
        list.try_iter()
    }?;
    let read = |(place, x): (usize, PyResult<Bound<'_, PyAny>>)| {
        if place.is_multiple_of(BETWEEN_LOOKS) {
            py.check_signals()?;
        }
        Ok(read_one(&x?)?.into_owned())
    };
    entries.enumerate().map(read).collect()
}
