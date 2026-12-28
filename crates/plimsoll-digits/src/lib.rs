//! Fast loops over lists of 64-bit digits. A list stands for a whole number, its lowest digit first.
//!
//! Nothing here knows about exponents, signs or rounding. The lengths that a function wants are part of
//! its description, and a caller has to keep to them.
#![deny(unsafe_code)]

mod basic;
mod columns;
mod convolution;
mod divide;
mod divisor;
mod fixed;
mod high;
mod multiply;
mod radix;
mod root;
#[cfg(all(target_arch = "x86_64", target_feature = "adx", target_feature = "bmi2"))]
mod rows_x86;
#[cfg(all(target_arch = "x86_64", target_feature = "adx", target_feature = "bmi2"))]
mod square_x86;
mod switch;
mod transform;

pub use basic::{
    add, add_one, add_to, bits, combine_shifted, compare, multiply_digit, shift_left,
    shift_left_in, shift_right, subtract, subtract_from, subtract_one, trim, trim_list,
};
#[cfg(not(all(target_arch = "x86_64", target_feature = "adx", target_feature = "bmi2")))]
pub use basic::{add_multiple, subtract_multiple};
pub use divide::{divide, divide_digit, quotient_high};
pub use fixed::{
    divide_fixed, divide_pair, quotient_below, root_below, root_fixed, subtract_fixed,
};
pub use high::{multiply_high, square_high};
#[cfg(all(target_arch = "x86_64", target_feature = "adx", target_feature = "bmi2"))]
pub use rows_x86::{add_multiple, subtract_multiple};

/// Whether one row at a time is the fastest way. The safe loops are faster with two.
pub(crate) const ONE_ROW: bool =
    cfg!(all(target_arch = "x86_64", target_feature = "adx", target_feature = "bmi2"));

#[cfg(not(all(target_arch = "x86_64", target_feature = "adx", target_feature = "bmi2")))]
pub(crate) use basic::add_rows;
#[cfg(all(target_arch = "x86_64", target_feature = "adx", target_feature = "bmi2"))]
pub(crate) use rows_x86::add_rows;

pub(crate) use divisor::DigitDivisor;
pub use multiply::{multiply, square};
pub use radix::{Places, add_one_place, fraction_digits, fraction_places, from_radix, to_radix};
pub use root::{inverse_root_high, root_high, square_root};
