//! Fast loops over lists of 64-bit digits. A list stands for a whole number, its lowest digit first.
//!
//! Nothing here knows about exponents, signs or rounding. The lengths that a function wants are part of
//! its description, and a caller has to keep to them.
#![forbid(unsafe_code)]

mod basic;
mod convolution;
mod divide;
mod fixed;
mod modulus;
mod multiply;
mod radix;
mod root;
mod transform;

pub use basic::{
    add, add_multiple, add_one, add_to, bits, combine_shifted, compare, multiply_digit, shift_left,
    shift_left_in, shift_right, subtract, subtract_from, subtract_multiple, subtract_one, trim,
    trim_list,
};
pub use divide::divide;
pub use fixed::{
    divide_fixed, divide_pair, quotient_below, root_below, root_fixed, subtract_fixed,
};
pub(crate) use modulus::{Fixed, Modulus};
pub use multiply::{multiply, square};
pub use radix::{from_radix, to_radix};
pub use root::square_root;
