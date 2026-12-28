//! What all of Plimsoll shares: errors, and limits on time and memory.
#![forbid(unsafe_code)]

mod error;
mod limits;
mod random;

pub use error::{Error, Result};
pub use limits::{Interrupt, Limits, Memory, Room, Stop};
pub use random::Random;
