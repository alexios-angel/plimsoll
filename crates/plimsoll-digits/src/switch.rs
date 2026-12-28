//! From how many digits on another method is faster. All numbers are measured, and only the speed depends on them.

use crate::ONE_ROW;

/// The first number is for the build with machine code, the second for the one without.
const fn either(fast: usize, plain: usize) -> usize {
    if ONE_ROW { fast } else { plain }
}

/// Karatsuba's method instead of one row for each digit.
pub(crate) const KARATSUBA: usize = either(48, 32);
pub(crate) const SQUARE_KARATSUBA: usize = 48;
/// The transform instead of Karatsuba's method.
pub(crate) const TRANSFORM: usize = either(120, 140);
pub(crate) const SQUARE_TRANSFORM: usize = 160;
/// Upper halves from a shorter product and two short ones, instead of row by row.
pub(crate) const MULDERS: usize = either(120, 64);
pub(crate) const SQUARE_MULDERS: usize = either(24, 16);
/// Division by halves instead of one digit at a time.
pub(crate) const DIVISION: usize = either(112, 20);
pub(crate) const SHORT_DIVISION: usize = either(200, 100);
/// Division through a reciprocal.
pub(crate) const NEWTON: usize = either(144, 176);
/// Reciprocals of roots without a division.
pub(crate) const ROOT_NEWTON: usize = either(192, 208);
/// Text in one go instead of by halves. These count the pieces that fit into one digit.
pub(crate) const WRITE: usize = 100;
pub(crate) const READ: usize = 24;
