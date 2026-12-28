//! What every function takes besides its numbers, and calls that may take long.
//!
//! How other threads of Python run meanwhile, and how Ctrl-C works, comes from Sorrel, crates/sorrel-py/src/work.rs
//! (Alexios Angel, 2026, LGPL-3.0-or-later), which has the idea from Zorn. Here, there are no threads to choose, but a
//! precision and a rounding.

use crate::errors::Failure;
use plimsoll_number::{Context, Limits, Result, Round};
use pyo3::exceptions::{PyTypeError, PyValueError};
use pyo3::prelude::*;
use pyo3::types::PyDict;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Python runs the handlers of signals only when it is asked to. Asking more often than this has no use.
const BETWEEN_LOOKS: Duration = Duration::from_millis(50);

/// `prec=`, `rounding=`, `seconds=` and `megabytes=`, for a single call.
#[derive(Clone, Default)]
pub struct Options {
    pub precision: Option<u64>,
    pub rounding: Option<Round>,
    pub limits: Limits,
}

impl Options {
    pub fn read(given: Option<&Bound<'_, PyDict>>) -> PyResult<Option<Options>> {
        given.map(Options::read_all).transpose()
    }

    /// Changes the settings for this call.
    pub fn change(&self, c: &mut Context) {
        c.precision = self.precision.unwrap_or(c.precision);
        c.rounding = self.rounding.unwrap_or(c.rounding);
        c.limits = self.limits.clone();
    }

    fn read_all(given: &Bound<'_, PyDict>) -> PyResult<Options> {
        let mut options = Options::default();
        for (name, value) in given {
            let limits = std::mem::take(&mut options.limits);
            options.limits = match name.extract::<String>()?.as_str() {
                "prec" => {
                    options.precision = Some(value.extract()?);
                    limits
                }
                "rounding" => {
                    options.rounding = Some(read_rounding(&value.extract::<String>()?)?);
                    limits
                }
                "seconds" => limits.with_seconds(value.extract()?).map_err(Failure)?,
                "megabytes" => {
                    let size: f64 = value.extract()?;
                    if size.is_nan() || size < 0.0 {
                        let why = format!("{size} is not a valid number of megabytes");
                        return Err(PyValueError::new_err(why));
                    }
                    limits.with_bytes((size * 1e6) as usize)
                }
                other => {
                    let why = format!(
                        "there is no option {other:?}. All functions that return a number or a text have the options \
                         prec, rounding, seconds and megabytes"
                    );
                    return Err(PyTypeError::new_err(why));
                }
            };
        }
        Ok(options)
    }
}

/// The letters for rounding are mpmath's. Its `u` goes away from zero, which is not MPFR's `RNDU`.
const LETTERS: [(&str, Round); 5] = [
    ("n", Round::Nearest),
    ("f", Round::Down),
    ("c", Round::Up),
    ("d", Round::Zero),
    ("u", Round::Away),
];

pub(crate) fn read_rounding(letter: &str) -> PyResult<Round> {
    let found = LETTERS.iter().find(|(own, _)| *own == letter);
    found.map(|&(_, rounding)| rounding).ok_or_else(|| {
        PyValueError::new_err(format!(
            "rounding is \"n\" (to the nearest), \"f\" (down), \"c\" (up), \"d\" (towards zero) or \"u\" (away from \
             zero), not {letter:?}"
        ))
    })
}

pub(crate) fn rounding_letter(rounding: Round) -> &'static str {
    LETTERS.iter().find(|(_, own)| *own == rounding).map_or("n", |&(letter, _)| letter)
}

/// Does the work without holding on to Python, so that other threads can go on. It looks for signals now and then, and
/// raises what they raise, such as `KeyboardInterrupt`.
pub(crate) fn run<T: Send>(
    py: Python<'_>,
    c: &mut Context,
    work: impl FnOnce(&mut Context) -> Result<T> + Send,
) -> PyResult<T> {
    let raised = Arc::new(Mutex::new((Instant::now(), None)));
    let shared = Arc::clone(&raised);
    c.limits = std::mem::take(&mut c.limits).with_interrupt(Arc::new(move || {
        let mut state = shared.lock().unwrap_or_else(PoisonError::into_inner);
        if state.1.is_none() && state.0.elapsed() >= BETWEEN_LOOKS {
            state.1 = Python::attach(|py| py.check_signals()).err();
            state.0 = Instant::now();
        }
        state.1.is_some()
    }));
    let result = py.detach(|| work(c));
    match raised.lock().unwrap_or_else(PoisonError::into_inner).1.take() {
        Some(error) => Err(error),
        None => Ok(result.map_err(Failure)?),
    }
}
