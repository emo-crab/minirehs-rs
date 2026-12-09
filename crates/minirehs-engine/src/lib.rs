//! engine backend of minirehs: Teddy-style multi-literal prefilter plus
//! neighborhood-window verification, with a scalar Aho-Corasick reference
//! path.
//!
//! Every pattern is analyzed for its required literals (OR semantics) and,
//! when possible, a bounded neighborhood window. A Teddy bit-parallel
//! multi-literal scan locates candidate patterns in one pass; a pattern whose
//! required literal never occurs is never verified, and a windowable pattern
//! is verified only inside the small window around its literal hits. The
//! shared `regex`-based matcher supplies the exact hit set, so the backend is
//! byte-identical to the per_pattern oracle.
//!
//! Two prefilter tiers mirror the Go upstream:
//! - tier 2: the Teddy bit-parallel scan (the runtime path, pure Rust u64
//!   bit-parallel, no FFI);
//! - tier 3: the scalar Aho-Corasick reference executor (fallback and the
//!   cross-check oracle for the Teddy path).

mod aho;
mod build;
mod errors;
mod literals;
mod machine;
mod pattern;
mod plan;
mod teddy;
mod width;
mod windows;

#[cfg(test)]
mod tests;

pub use errors::EngineError;
pub use machine::load_machines;
pub use plan::EnginePlan;
