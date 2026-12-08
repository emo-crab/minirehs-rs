use thiserror::Error;

/// Error type of the stdlib backend.
#[derive(Debug, Error)]
pub enum StdlibError {
  /// A pattern failed to compile by the `regex` crate.
  ///
  /// `index` is the position of the pattern within the compile input.
  #[error("pattern {index}: failed to compile regex: {message}")]
  Compile {
    /// Zero-based index of the failing pattern.
    index: usize,
    /// Underlying compiler message.
    message: String,
  },
}
