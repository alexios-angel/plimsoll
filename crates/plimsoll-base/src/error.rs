//! The one error type of all crates.
//!
//! From Sorrel, crates/sorrel-base/src/error.rs (Alexios Angel, 2026, LGPL-3.0-or-later), without
//! the errors that only exact numbers need.

use crate::Stop;
use std::fmt;

/// What every function gives that can fail.
pub type Result<T> = std::result::Result<T, Error>;

/// Why there is no answer. A function gives one of these, and never a guess or a panic.
///
/// ```
/// use plimsoll_base::Error;
/// let error = Error::Stopped(plimsoll_base::Stop::Time);
/// assert_eq!(error.to_string(), "the time limit was reached");
/// ```
///
/// It is small, because every operation gives back room for one.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Error {
    /// An argument makes no sense here. The text says why.
    Invalid(Box<String>),
    /// Plimsoll can't do this yet. The text names what is missing.
    Unsupported(Box<String>),
    /// A limit was reached, or somebody asked to stop.
    Stopped(Stop),
}

impl Error {
    /// An argument that makes no sense.
    ///
    /// ```
    /// use plimsoll_base::Error;
    /// assert_eq!(Error::invalid("a precision can't be 0").to_string(), "a precision can't be 0");
    /// ```
    pub fn invalid(why: impl Into<String>) -> Error {
        Error::Invalid(Box::new(why.into()))
    }

    /// A feature that is missing, by its name.
    ///
    /// ```
    /// use plimsoll_base::Error;
    /// let error = Error::unsupported("faithful rounding");
    /// assert_eq!(error.to_string(), "not supported: faithful rounding");
    /// ```
    pub fn unsupported(what: impl Into<String>) -> Error {
        Error::Unsupported(Box::new(what.into()))
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Invalid(why) => f.write_str(why),
            Error::Unsupported(what) => write!(f, "not supported: {what}"),
            Error::Stopped(stop) => stop.fmt(f),
        }
    }
}

impl std::error::Error for Error {}
