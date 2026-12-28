//! Makes the Python object of a short number, and lets the result be written straight into it.
//!
//! PyO3 makes an object out of a finished value. For a sum of two short numbers, that takes longer than the sum: it
//! looks up how to make an object, calls that with an empty tuple, and copies the value into its place, for which the
//! processor has to wait. Here, the object comes first. This is the only file of the bindings with unsafe code.

#![allow(unsafe_code)]

use crate::context::{Answer, Context};
use crate::number::Number;
use plimsoll_number::Float;
use pyo3::exceptions::PyImportError;
use pyo3::prelude::*;
use pyo3::{PyTypeInfo, ffi};
use std::cmp::Ordering;
use std::mem::{align_of, size_of};

/// Where the value begins in an object: right behind what every object of Python has.
const START: usize = size_of::<ffi::PyObject>();
const _: () = assert!(START.is_multiple_of(align_of::<Number>()));

/// Refuses to start if PyO3 keeps anything in an object besides Python's own part and the value. [`create`] would have
/// to fill that in, too.
pub(crate) fn check_layout(py: Python<'_>) -> PyResult<()> {
    let size: usize = py.get_type::<Number>().getattr("__basicsize__")?.extract()?;
    if size == START + size_of::<Number>() {
        return Ok(());
    }
    Err(PyImportError::new_err(
        "this version of PyO3 stores objects in another way than object.rs expects",
    ))
}

/// A new number, which `fill` gets to see as a zero, and turns into the result. It must not run any code of Python.
#[inline(always)]
pub(crate) fn create<'py>(
    context: &Bound<'py, Context>,
    fill: impl FnOnce(&mut Float) -> PyResult<Ordering>,
) -> Answer<'py> {
    let py = context.py();
    // Python's garbage collector doesn't get to know the object, which saves time. It looks for objects that keep each
    // other alive. A number refers only to its context, and that refers to nothing.
    //
    // SAFETY: this is the type of the class, PyO3 makes all classes with support for the collector, and the thread is
    // attached to Python, as `py` proves. The function gives a new object that belongs to us, or null with an exception,
    // and the last call takes care of both.
    let object = unsafe {
        let object = ffi::PyObject_GC_New::<ffi::PyObject>(Number::type_object_raw(py));
        Bound::from_owned_ptr_or_err(py, object)?
    };
    // SAFETY: check_layout has seen that the value lies START bytes behind the start of the object, and that nothing
    // else has to be filled in. The memory is new, so there is no old value to drop. Nothing can fail before the value
    // is written. From here on, the object is complete, and dropping it is fine even if `fill` fails.
    //
    // Nobody else can look at the object while `number` lives: no other thread is attached to Python before `fill`
    // returns, as it runs no code of Python and doesn't detach.
    let number = unsafe {
        let place = object.as_ptr().byte_add(START).cast::<Number>();
        place.write(Number::new(context, Float::default(), Ordering::Equal));
        &mut *place
    };
    number.direction = fill(&mut number.value)?;
    Ok(object)
}
