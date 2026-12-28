//! From how many digits on another method is faster. All numbers are measured, and only the speed depends on them.

/// Karatsuba's method instead of one row for each digit.
pub(crate) const KARATSUBA: usize = 44;
pub(crate) const SQUARE_KARATSUBA: usize = 64;
/// Five products of a third of the length instead of three of half of it.
pub(crate) const TOOM: usize = 160;
pub(crate) const SQUARE_TOOM: usize = 280;
/// The transform instead of that.
pub(crate) const TRANSFORM: usize = 1800;
pub(crate) const SQUARE_TRANSFORM: usize = 1800;
/// Upper halves from a shorter product and two short ones, instead of row by row.
pub(crate) const MULDERS: usize = 140;
pub(crate) const SQUARE_MULDERS: usize = 40;
/// Division by halves instead of one digit at a time.
pub(crate) const DIVISION: usize = 48;
pub(crate) const SHORT_DIVISION: usize = 100;
/// Division through a reciprocal.
pub(crate) const NEWTON: usize = 1500;
/// Reciprocals of roots without a division.
pub(crate) const ROOT_NEWTON: usize = 200;
/// Text in one go instead of by halves. These count the pieces that fit into one digit.
pub(crate) const WRITE: usize = 100;
pub(crate) const READ: usize = 24;
