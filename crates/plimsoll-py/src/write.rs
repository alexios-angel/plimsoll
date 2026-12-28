//! Python's own numbers on their way out.
//!
//! From Sorrel, crates/sorrel-py/src/numbers.rs (Alexios Angel, 2026, LGPL-3.0-or-later).

use plimsoll_number::Integer;
use pyo3::prelude::*;
use pyo3::types::{PyBytes, PyInt};

/// An `int` with this value.
pub(crate) fn write_integer<'py>(
    py: Python<'py>,
    (is_negative, digits): &Integer,
) -> PyResult<Bound<'py, PyAny>> {
    let bytes: Vec<u8> = digits.iter().flat_map(|digit| digit.to_le_bytes()).collect();
    let bytes = PyBytes::new(py, &bytes);
    let size = py.get_type::<PyInt>().call_method1("from_bytes", (bytes, "little"))?;
    if *is_negative { size.neg() } else { Ok(size) }
}
