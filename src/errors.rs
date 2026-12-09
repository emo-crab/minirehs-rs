use thiserror::Error;

use minirehs_engine::EngineError;
use minirehs_mvs::MvsError;
use minirehs_stdlib::StdlibError;

/// The error type of the minirehs public API.
#[derive(Debug, Error)]
pub enum Error {
  /// No pattern was supplied to the group.
  #[error("empty pattern list")]
  EmptyPatterns,

  /// A pattern expression is empty.
  #[error("pattern {index}: empty expression")]
  EmptyExpression {
    /// Zero-based index of the failing pattern.
    index: usize,
  },

  /// A pattern expression could not be compiled by the selected backend.
  #[error(transparent)]
  Backend(#[from] StdlibError),

  /// The requested backend has not been implemented yet.
  #[error("backend '{backend}' is not available in this release")]
  BackendNotImplemented {
    /// The requested backend name.
    backend: String,
  },

  /// A pattern could not be compiled by the mvs backend.
  #[error(transparent)]
  Mvs(#[from] MvsError),

  /// A pattern could not be compiled by the engine backend.
  #[error(transparent)]
  Engine(#[from] EngineError),
}

/// Convenience result type alias for the public API.
pub type Result<T> = std::result::Result<T, Error>;
