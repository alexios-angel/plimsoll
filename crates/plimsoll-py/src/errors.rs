//! Python's exceptions for Plimsoll's errors.

use plimsoll_number::{Error, Stop};
use pyo3::exceptions::{PyException, PyKeyboardInterrupt, PyValueError};
use pyo3::prelude::*;

pyo3::create_exception!(
    plimsoll,
    Unsupported,
    pyo3::exceptions::PyNotImplementedError,
    "Plimsoll can't do this yet. The message names what is missing."
);
pyo3::create_exception!(
    plimsoll,
    LimitReached,
    PyException,
    "A limit on time or memory was reached before there was an answer."
);

/// An error on its way to Python.
pub struct Failure(pub Error);

impl From<Error> for Failure {
    fn from(error: Error) -> Failure {
        Failure(error)
    }
}

impl From<Failure> for PyErr {
    fn from(Failure(error): Failure) -> PyErr {
        let text = error.to_string();
        match error {
            Error::Invalid(_) => PyValueError::new_err(text),
            Error::Unsupported(_) => Unsupported::new_err(text),
            Error::Stopped(Stop::Interrupted) => PyKeyboardInterrupt::new_err(()),
            Error::Stopped(Stop::Time | Stop::Memory) => LimitReached::new_err(text),
        }
    }
}
