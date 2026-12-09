//! stdlib backend of minirehs: per-pattern matching with the `regex` crate.
//!
//! Scans every compiled pattern over the whole input with no prefiltering. It
//! serves as the correctness fallback, the differential-test oracle and the
//! performance baseline for the prefiltering backends.

mod errors;
mod io;
mod plan;

#[cfg(test)]
mod tests;

pub use errors::StdlibError;
pub use io::{Reader, Writer};
pub use plan::{Hit, Plan, find_hits, is_match, run};
