use crate::options::Backend;

/// Compile-time metadata of a group.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupInfo {
  /// The backend the group was compiled with.
  pub backend: Backend,
  /// Number of patterns in the group.
  pub num_patterns: usize,
  /// Patterns that run on every scan without prefiltering.
  ///
  /// The per_pattern backend pre-filters nothing, so every pattern counts as
  /// always-on.
  pub num_always_on: usize,
}
