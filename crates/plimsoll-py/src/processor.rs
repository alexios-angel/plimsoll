//! Which of the two builds this is, and which one suits the processor that is there.
//!
//! From Sorrel, crates/sorrel-py/src/processor.rs (Alexios Angel, 2026, LGPL-3.0-or-later), with other names and
//! one more thing that the processor needs.

use pyo3::prelude::*;

/// Return which build of Plimsoll is in use.
///
/// The package for x86-64 has two. "fast" needs a processor of about 2015 or later, and "plain" runs
/// on all of them. `import plimsoll` takes the faster one that works. Both give the same results. Set
/// PLIMSOLL_BUILD=plain before Python starts to get the plain one anywhere.
#[pyfunction]
pub(crate) fn build() -> &'static str {
    if cfg!(target_feature = "adx") { "fast" } else { "plain" }
}

/// Return the fastest build that can run here.
#[pyfunction]
pub(crate) fn best_build() -> &'static str {
    // All that the compiler may use for x86-64-v3 beyond the features that come with AVX2, and adx.
    #[cfg(target_arch = "x86_64")]
    if is_x86_feature_detected!("avx2")
        && is_x86_feature_detected!("bmi1")
        && is_x86_feature_detected!("bmi2")
        && is_x86_feature_detected!("f16c")
        && is_x86_feature_detected!("fma")
        && is_x86_feature_detected!("lzcnt")
        && is_x86_feature_detected!("movbe")
        && is_x86_feature_detected!("adx")
    {
        return "fast";
    }
    "plain"
}
