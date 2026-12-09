//! minirehs: a pure-Rust rewrite of minirehs (mini Regex Hyperscan).
//!
//! Implements the Hyperscan-style "compile then scan" model: hundreds of
//! regular expressions are compiled once into an immutable group, and one
//! input is scanned once to report which patterns hit — avoiding the
//! O(N_patterns x N_bytes) cost of matching every pattern over the whole
//! input.
//!
//! Three backends share one exact `regex`-based hit reporting path, so they
//! agree byte-for-byte on the hit set for any pattern and input:
//!
//! - `mvs` (default): a Glushkov bit-parallel NFA with a literal prefilter;
//! - `engine`: a Teddy-style multi-literal prefilter plus neighborhood-window
//!   verification;
//! - `per_pattern`: per-pattern matching with the `regex` crate (RE2 semantics, no
//!   backtracking), the correctness oracle and the performance baseline.
//!
//! # Example
//!
//! ```
//! use minirehs::{Group, Options};
//!
//! let group = Group::build(
//!   ["admin", "token=\\w+", "(?i)password"],
//!   Options::new(),
//! ).unwrap();
//! let data = "user admin token=abc123 sees Password=xyz";
//! assert!(group.match_any(data));
//! assert_eq!(group.matched_patterns(data), ["admin", "token=\\w+", "(?i)password"]);
//! ```

mod backend;
mod backends;
mod errors;
mod group;
mod image;
mod info;
mod r#match;
mod match_any;
mod options;
mod pattern_info;

pub use errors::{Error, Result};
pub use group::Group;
pub use info::GroupInfo;
pub use r#match::Match;
pub use match_any::match_any;
pub use options::{Backend, Options};
pub use pattern_info::{Anchor, PatternInfo};
