//! Binary floating-point numbers of any precision, and everything that can be computed exactly before it
//! is rounded once: sums, products, quotients, square roots, comparisons and conversions.
//!
//! Every operation takes a [`Context`] that says how to round. It gives the result and the direction in
//! which it was rounded: `Less` if the result is below the true value, `Equal` if it is exact, and
//! `Greater` if it is above.
//!
//! ```
//! use plimsoll_number::{Context, Float, Round, div};
//! use std::cmp::Ordering;
//!
//! let mut c = Context::new(53)?;
//! let (one, three) = (Float::from(1), Float::from(3));
//! let (third, direction) = div(&one, &three, &mut c)?;
//! assert_eq!(third.to_string(), "0.3333333333333333");
//! assert_eq!(direction, Ordering::Less);
//!
//! c.rounding = Round::Up;
//! assert_eq!(div(&one, &three, &mut c)?.0.to_string(), "0.33333333333333337");
//! assert!(c.flags.inexact);
//! # plimsoll_number::Result::Ok(())
//! ```
//!
//! # Errors
//!
//! A function returns an [`Error`] in three cases, and never panics:
//!
//! - an argument makes no sense, such as a precision of 0 or a text that is no number,
//! - a feature is missing, and the error names it,
//! - the call would exceed one of the [`Limits`] of its context, or was told to stop.
//!
//! NaN, infinities, overflow and underflow are results and not errors. The [`Flags`] of the context
//! record them.
#![forbid(unsafe_code)]

mod add;
mod approximation;
mod compare;
mod context;
mod convert;
mod divide;
mod float;
mod fraction;
mod multiply;
mod neighbour;
mod remainder;
mod root;
mod round;
mod short;
mod short_divide;
mod short_fuse;
mod sum;
mod text;
mod whole;

pub use add::{add, add_exact, add_to, exact_sub, sub, sub_exact, sub_to};
pub use compare::{compare, compare_abs, dim, max, min, total_order};
pub use context::{Context, ExponentRange, Flags, Round};
pub use convert::*;
pub use divide::{div, div_to};
pub use float::{Float, Kind};
pub use fraction::{
    Fraction, add_fraction, compare_fraction, div_fraction, fraction_div, mul_fraction,
    sub_fraction,
};
pub use multiply::{fma, fma_to, fmma, fmms, fms, mul, mul_to, sqr, sqr_to};
pub use neighbour::{next_above, next_below, next_toward};
pub use plimsoll_base::{Error, Limits, Result, Stop};
pub use remainder::{fmod, fmod_quotient, remainder, remainder_quotient};
pub use root::{hypot, rec_sqrt, rec_sqrt_to, sqrt, sqrt_to};
pub use round::{check_range, subnormalize};
pub use sum::{dot, sum};
pub use text::{Text, digits_needed, from_text, from_text_start, to_shortest_text, to_text};
pub use whole::{Whole, fraction_of, is_whole, split, to_whole, to_whole_first, to_whole_to};

/// The examples in the README run as tests.
#[cfg(doctest)]
#[doc = include_str!("../../../README.md")]
struct Readme;
