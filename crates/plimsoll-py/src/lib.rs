//! What Python sees of Plimsoll. This is the only crate that knows Python.

mod arithmetic;
mod arrays;
mod context;
mod errors;
mod flags;
mod functions;
mod number;
mod object;
mod processor;
mod read;
mod work;
mod write;

use pyo3::prelude::*;

/// The compiled half of the package.
#[pymodule]
mod _native {
    use pyo3::prelude::*;

    #[pymodule_export]
    use crate::context::Context;
    #[pymodule_export]
    use crate::errors::{LimitReached, Unsupported};
    #[pymodule_export]
    use crate::flags::Flags;
    #[pymodule_export]
    use crate::number::Number;
    #[pymodule_export]
    use crate::processor::{best_build, build};

    #[pymodule_init]
    fn start(module: &Bound<'_, PyModule>) -> PyResult<()> {
        crate::object::check_layout(module.py())
    }
}
