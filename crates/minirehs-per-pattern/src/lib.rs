//! per_pattern backend of minirehs: per-pattern matching with the `regex` crate.
//!
//! Every compiled pattern is scanned fully over the whole input with no
//! prefiltering; the name describes that behavior (the Go upstream's Tier 4
//! per-pattern matching backend — this backend is the Rust `Backend::PerPattern`
//! and corresponds to the Go upstream's `stdlibBackend`).
//!
//! It serves as the correctness fallback, the differential-test oracle and
//! the performance baseline for the prefiltering backends.

mod errors;
mod io;
mod plan;

#[cfg(test)]
mod tests;

pub use errors::PerPatternError;
pub use io::{Reader, Writer};
pub use plan::{Hit, Plan, find_hits, is_match, run};
