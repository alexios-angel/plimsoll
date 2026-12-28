//! What happened since somebody last looked.

use plimsoll_number as number;
use pyo3::prelude::*;

/// What happened in a context, up to the moment when it was asked for.
#[pyclass(frozen, eq, get_all, module = "plimsoll")]
#[derive(PartialEq)]
pub(crate) struct Flags {
    /// A result was too small for the exponent range.
    underflow: bool,
    /// A result was too large for the exponent range.
    overflow: bool,
    /// A finite number was divided by zero, or a function has a pole there.
    divide_by_zero: bool,
    /// A result is not a number.
    nan: bool,
    /// A result had to be rounded.
    inexact: bool,
    /// A conversion or a comparison made no sense, such as NaN to an int.
    range: bool,
}

const NAMES: [&str; 6] = ["underflow", "overflow", "divide_by_zero", "nan", "inexact", "range"];

/// One bit for each flag, in the order of their names.
pub(crate) fn bits(flags: number::Flags) -> u8 {
    let number::Flags { underflow, overflow, divide_by_zero, nan, inexact, range } = flags;
    let all = [underflow, overflow, divide_by_zero, nan, inexact, range];
    all.iter().rev().fold(0, |bits, &flag| bits << 1 | u8::from(flag))
}

impl Flags {
    pub(crate) fn from_bits(bits: u8) -> Flags {
        let [underflow, overflow, divide_by_zero, nan, inexact, range] =
            [0, 1, 2, 3, 4, 5].map(|place| bits >> place & 1 == 1);
        Flags { underflow, overflow, divide_by_zero, nan, inexact, range }
    }

    pub(crate) fn to_bits(&self) -> u8 {
        let Flags { underflow, overflow, divide_by_zero, nan, inexact, range } = *self;
        bits(number::Flags { underflow, overflow, divide_by_zero, nan, inexact, range })
    }
}

#[pymethods]
impl Flags {
    #[new]
    #[pyo3(signature = (*, underflow = false, overflow = false, divide_by_zero = false, nan = false,
                        inexact = false, range = false))]
    fn new(
        underflow: bool,
        overflow: bool,
        divide_by_zero: bool,
        nan: bool,
        inexact: bool,
        range: bool,
    ) -> Flags {
        Flags { underflow, overflow, divide_by_zero, nan, inexact, range }
    }

    fn __repr__(&self) -> String {
        let bits = self.to_bits();
        let raised = NAMES.iter().enumerate().filter(|(place, _)| bits >> place & 1 == 1);
        let raised: Vec<_> = raised.map(|(_, name)| format!("{name}=True")).collect();
        format!("Flags({})", raised.join(", "))
    }
}
