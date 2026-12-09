use std::fmt;

/// The matching backends.
///
/// `Mvs` is the default: a Glushkov bit-parallel NFA with a literal
/// prefilter. `Engine` (Teddy-style multi-literal prefilter plus
/// neighborhood-window verification) is the scan-path backend; it shares the
/// exact `regex`-based hit reporting, so all backends agree byte-for-byte.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backend {
  /// Per-pattern matching with the `regex` crate (RE2 semantics): every
  /// pattern is scanned fully over the whole input with no prefiltering —
  /// the name describes that behavior.
  ///
  /// Corresponds to the Go upstream's `stdlibBackend` (Tier 4 per-pattern
  /// matching backend). Serves as the correctness fallback,
  /// differential-test oracle and performance baseline.
  PerPattern,
  /// Glushkov bit-parallel NFA with literal prefiltering (default).
  #[default]
  Mvs,
  /// Teddy-style multi-literal prefilter plus neighborhood-window
  /// verification (with a scalar Aho-Corasick reference path).
  Engine,
}

impl fmt::Display for Backend {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(self.as_str())
  }
}

impl Backend {
  /// The backend's canonical name.
  pub fn as_str(&self) -> &'static str {
    match self {
      Self::PerPattern => "per_pattern",
      Self::Mvs => "mvs",
      Self::Engine => "engine",
    }
  }
}

/// Options for [`Group::build`](crate::Group::build).
///
/// All fields default to the Go upstream defaults: no flag overrides,
/// precise offset reporting, `min_literal_len` of 2 and the mvs backend.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
  existence_only: bool,
  min_literal_len: usize,
  backend: Backend,
}

impl Default for Options {
  fn default() -> Self {
    Self {
      case_insensitive: false,
      dot_all: false,
      multiline: false,
      existence_only: false,
      min_literal_len: 2,
      backend: Backend::default(),
    }
  }
}

impl Options {
  /// Creates options with all defaults.
  pub fn new() -> Self {
    Self::default()
  }

  /// Matches case-insensitively; equivalent to prefixing every pattern with
  /// `(?i)`.
  pub fn case_insensitive(mut self, enable: bool) -> Self {
    self.case_insensitive = enable;
    self
  }

  /// Lets `.` match newlines; equivalent to prefixing every pattern with
  /// `(?s)`.
  pub fn dot_all(mut self, enable: bool) -> Self {
    self.dot_all = enable;
    self
  }

  /// Lets `^` and `$` match line starts/ends, not just text ends; equivalent
  /// to prefixing every pattern with `(?m)`.
  pub fn multiline(mut self, enable: bool) -> Self {
    self.multiline = enable;
    self
  }

  /// Reports only which patterns hit, without precise offsets.
  ///
  /// Hits of matching patterns carry no offsets (`from`/`to` are `None`, the
  /// Go upstream reports `From`/`To` as `-1`).
  pub fn existence_only(mut self, enable: bool) -> Self {
    self.existence_only = enable;
    self
  }

  /// Minimum required-literal length for the prefiltering backends.
  ///
  /// Affects prefilter precision only; the per_pattern backend ignores it.
  pub fn with_min_literal_len(mut self, len: usize) -> Self {
    self.min_literal_len = len;
    self
  }

  /// Selects the matching backend.
  pub fn with_backend(mut self, backend: Backend) -> Self {
    self.backend = backend;
    self
  }

  /// Whether patterns match case-insensitively.
  pub fn case_insensitive_enabled(&self) -> bool {
    self.case_insensitive
  }

  /// Whether `.` matches newlines.
  pub fn dot_all_enabled(&self) -> bool {
    self.dot_all
  }

  /// Whether `^`/`$` match line boundaries.
  pub fn multiline_enabled(&self) -> bool {
    self.multiline
  }

  /// Whether hits report existence only, without offsets.
  pub fn existence_only_enabled(&self) -> bool {
    self.existence_only
  }

  /// The minimum required-literal length.
  pub fn min_literal_len(&self) -> usize {
    self.min_literal_len
  }

  /// The selected backend.
  pub fn backend(&self) -> Backend {
    self.backend
  }
}
