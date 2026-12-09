use thiserror::Error;

/// Error type of the engine backend.
#[derive(Debug, Error)]
pub enum EngineError {
  /// A pattern could not be parsed into HIR by the engine compiler.
  #[error("pattern {index}: {message}")]
  Parse {
    /// Zero-based index of the failing pattern.
    index: usize,
    /// Underlying parser message.
    message: String,
  },

  /// A pattern could not be compiled by the shared `regex` matcher.
  #[error("pattern {index}: failed to compile regex: {message}")]
  Regex {
    /// Zero-based index of the failing pattern.
    index: usize,
    /// Underlying regex compiler message.
    message: String,
  },
}
