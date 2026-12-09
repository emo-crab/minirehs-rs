//! mvs backend of minirehs: Glushkov bit-parallel NFA with a literal
//! prefilter.
//!
//! Every pattern is compiled into a rune-level Glushkov (position)
//! automaton in bit-parallel form. Required literals feed a group-wide
//! Aho-Corasick prefilter, so a pattern is only verified where its literal
//! actually occurs (or, when it has no usable literal, on every scan).
//!
//! Two reporting modes mirror the Go upstream:
//! - existence-only: the NFA decides existence with pure bit-parallel
//!   arithmetic and reports a sentinel hit (`from`/`to` `None`);
//! - precise offsets: the hit spans come from the shared `regex`-based
//!   matcher, so the hit set is byte-for-byte identical to the per_pattern
//!   oracle by construction.
//!
//! Patterns the lean NFA cannot express (word boundaries, non-top-level
//! assertions, huge expansions) degrade to the shared per-pattern matcher
//! and remain always-on; this never changes which patterns hit.

mod errors;
mod exists;
mod literal;
mod machine;
mod nfa;
mod nfa_alphabet;
mod nfa_build;
mod pattern;
mod plan;

#[cfg(test)]
mod tests;

pub use errors::MvsError;
pub use machine::load_machines;
pub use plan::MvsPlan;
