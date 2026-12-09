use thiserror::Error;

use minirehs_engine::EngineError;
use minirehs_mvs::MvsError;
use minirehs_per_pattern::PerPatternError;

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
  Backend(#[from] PerPatternError),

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

  /// The selected backend cannot produce or consume a compile image.
  #[error("image: backend '{backend}' does not support compile images")]
  ImageUnsupported {
    /// The backend's canonical name.
    backend: String,
  },

  /// The image's version or feature bits are not supported by this build.
  #[error("image: incompatible: {reason}")]
  ImageIncompatible {
    /// A human-readable explanation of the incompatibility.
    reason: String,
  },

  /// The image failed an integrity check (magic, length, or CRC).
  #[error("image: corrupt: {reason}")]
  ImageCorrupt {
    /// A human-readable explanation of the integrity failure.
    reason: String,
  },

  /// A disk-cache file could not be read or written.
  #[error("image cache I/O: {reason}")]
  ImageIo {
    /// The underlying I/O message.
    reason: String,
  },
}

/// Convenience result type alias for the public API.
pub type Result<T> = std::result::Result<T, Error>;
