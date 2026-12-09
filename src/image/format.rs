//! The `.rehs` compile-image format: a versioned, CRC-checked, deflated
//! container of the compiled machine state.
//!
//! ```text
//! offset  field
//! 0       magic  [u8;4]  b"REHS"
//! 4       version    u32 LE   (IMAGE_VERSION)
//! 8       backend    u8       (Backend as u8)
//! 9       flags      u8       (bits: ci | dot_all | multiline | report_location)
//! 10      min_literal_len u32 LE
//! 14      n_patterns u32 LE
//! 18      identity   u64 LE   (FNV-1a 64 over the compile input + options)
//! 26      payload    flate2(deflate) of `payload` (see `crate::image::machines`)
//! end     crc32      u32 LE   (IEEE, over all preceding bytes)
//! ```
//!
//! The payload carries the expressions verbatim and one opaque per-backend
//! machine blob; the header carries no per-pattern data, so every integrity
//! check (magic, version, CRC, lengths) can run before any machine is
//! decoded.

use crate::Backend;
use crate::errors::{Error, Result};
use crate::options::Options;

/// The image-format magic, ASCII `REHS`.
pub(crate) const MAGIC: [u8; 4] = *b"REHS";

/// The current image-format version.
///
/// Bumping it must be paired with a reader change: images of an older version
/// are refused with [`Error::ImageIncompatible`] rather than guessed at.
pub(crate) const IMAGE_VERSION: u32 = 1;

/// Total header size in bytes (`payload` starts here): magic(4) + version(4)
/// + backend(1) + flags(1) + min_literal_len(4) + n_patterns(4) + identity(8).
pub(crate) const HEADER_SIZE: usize = 26;

/// `flags` bit: patterns match case-insensitively.
pub(crate) const FLAG_CASE_INSENSITIVE: u8 = 1 << 0;
/// `flags` bit: `.` matches newlines.
pub(crate) const FLAG_DOT_ALL: u8 = 1 << 1;
/// `flags` bit: `^`/`$` match line boundaries.
pub(crate) const FLAG_MULTILINE: u8 = 1 << 2;
/// `flags` bit: hits report precise offsets (`false` = existence only).
pub(crate) const FLAG_REPORT_LOCATION: u8 = 1 << 3;

/// The versioned image header.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Header {
  /// The backend that produced (and can consume) the machine blob.
  pub backend: Backend,
  /// The flags byte.
  pub flags: u8,
  /// The minimum required-literal length.
  pub min_literal_len: u32,
  /// The number of patterns.
  pub n_patterns: u32,
  /// The compile-input identity hash (FNV-1a 64).
  pub identity: u64,
}

impl Header {
  /// Encodes the header into `out` (appends 26 bytes).
  pub fn append(&self, out: &mut Vec<u8>) {
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&IMAGE_VERSION.to_le_bytes());
    out.push(backend_byte(self.backend));
    out.push(self.flags);
    out.extend_from_slice(&self.min_literal_len.to_le_bytes());
    out.extend_from_slice(&self.n_patterns.to_le_bytes());
    out.extend_from_slice(&self.identity.to_le_bytes());
  }

  /// Decodes and validates the header of `data` (which must be the whole image).
  ///
  /// Checks the magic and the minimum size only; the CRC is checked by the
  /// caller against the full image.
  pub fn decode(data: &[u8]) -> Result<Self> {
    if data.len() < HEADER_SIZE {
      return Err(Error::ImageCorrupt {
        reason: format!(
          "image is {} bytes, smaller than the {}-byte header",
          data.len(),
          HEADER_SIZE
        ),
      });
    }
    if data[..4] != MAGIC {
      return Err(Error::ImageIncompatible {
        reason: format!("bad magic {:?} (expected {:?})", &data[..4], MAGIC),
      });
    }
    let version = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    if version != IMAGE_VERSION {
      return Err(Error::ImageIncompatible {
        reason: format!(
          "image version {version} not supported by this build (has {IMAGE_VERSION})"
        ),
      });
    }
    let backend = match backend_from_byte(data[8]) {
      Some(backend) => backend,
      None => {
        return Err(Error::ImageIncompatible {
          reason: format!("unknown backend tag {}", data[8]),
        });
      }
    };
    let flags = data[9];
    let min_literal_len = u32::from_le_bytes([data[10], data[11], data[12], data[13]]);
    let n_patterns = u32::from_le_bytes([data[14], data[15], data[16], data[17]]);
    let identity_bytes: [u8; 8] = data[18..26].try_into().map_err(|_| Error::ImageCorrupt {
      reason: "identity too short".to_owned(),
    })?;
    let identity = u64::from_le_bytes(identity_bytes);
    Ok(Self {
      backend,
      flags,
      min_literal_len,
      n_patterns,
      identity,
    })
  }

  /// The flags decoded as a builder of the effective [`Options`].
  pub fn options(&self) -> Options {
    let mut options = Options::new();
    if self.flags & FLAG_CASE_INSENSITIVE != 0 {
      options = options.case_insensitive(true);
    }
    if self.flags & FLAG_DOT_ALL != 0 {
      options = options.dot_all(true);
    }
    if self.flags & FLAG_MULTILINE != 0 {
      options = options.multiline(true);
    }
    if self.flags & FLAG_REPORT_LOCATION == 0 {
      options = options.existence_only(true);
    }
    options = options.with_min_literal_len(self.min_literal_len as usize);
    options.with_backend(self.backend)
  }
}

/// Maps a backend to its one-byte image tag.
pub(crate) fn backend_byte(backend: Backend) -> u8 {
  match backend {
    Backend::Mvs => 1,
    Backend::Engine => 2,
    Backend::PerPattern => 0,
  }
}

/// Maps an image tag back to a backend (`None` for an unknown tag).
pub(crate) fn backend_from_byte(byte: u8) -> Option<Backend> {
  match byte {
    1 => Some(Backend::Mvs),
    2 => Some(Backend::Engine),
    _ => None,
  }
}

/// Builds the `flags` byte from [`Options`].
pub(crate) fn flags_of(options: &Options) -> u8 {
  let mut flags = 0u8;
  if options.case_insensitive_enabled() {
    flags |= FLAG_CASE_INSENSITIVE;
  }
  if options.dot_all_enabled() {
    flags |= FLAG_DOT_ALL;
  }
  if options.multiline_enabled() {
    flags |= FLAG_MULTILINE;
  }
  if !options.existence_only_enabled() {
    flags |= FLAG_REPORT_LOCATION;
  }
  flags
}

/// Deflate-compresses `payload` (pure-Rust miniz backend, fixed setting).
pub(crate) fn deflate(payload: &[u8]) -> Result<Vec<u8>> {
  use flate2::Compression;
  use flate2::write::DeflateEncoder;
  use std::io::Write;
  let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
  encoder
    .write_all(payload)
    .and_then(|()| encoder.finish())
    .map_err(|err| Error::ImageCorrupt {
      reason: format!("compression failed: {err}"),
    })
}

/// Inflate-decompresses `payload` into a fresh buffer.
pub(crate) fn inflate(payload: &[u8]) -> Result<Vec<u8>> {
  use flate2::read::DeflateDecoder;
  use std::io::Read;
  let mut decoder = DeflateDecoder::new(payload);
  let mut out = Vec::new();
  decoder
    .read_to_end(&mut out)
    .map_err(|err| Error::ImageCorrupt {
      reason: format!("decompression failed: {err}"),
    })?;
  Ok(out)
}

/// The IEEE CRC-32 of `data`.
pub(crate) fn crc32(data: &[u8]) -> u32 {
  crc32fast::hash(data)
}

/// The FNV-1a 64-bit offset basis.
const FNV_OFFSET: u64 = 0xcb_f2_9c_e4_84_22_23_25;
/// The FNV-1a 64-bit prime.
const FNV_PRIME: u64 = 0x00_00_01_00_00_00_01_b3;

/// The FNV-1a 64-bit identity of the compile input plus the effective
/// options, in the upstream order: every pattern (its byte length, then its
/// raw expression bytes), then the effective options (flags byte,
/// `min_literal_len`), then the image version. Changing an expression, the
/// pattern order, or any effective option changes the identity, which
/// invalidates the disk cache.
pub(crate) fn identity_of(patterns: &[String], options: &Options) -> u64 {
  let mut state = FNV_OFFSET;
  for pattern in patterns {
    update(&mut state, &(pattern.len() as u32).to_le_bytes());
    update(&mut state, pattern.as_bytes());
  }
  update(&mut state, &flags_of(options).to_le_bytes());
  update(
    &mut state,
    &(options.min_literal_len() as u32).to_le_bytes(),
  );
  update(&mut state, &IMAGE_VERSION.to_le_bytes());
  state
}

/// Folds `chunk` into the FNV-1a `state`.
fn update(state: &mut u64, chunk: &[u8]) {
  for &byte in chunk {
    *state ^= u64::from(byte);
    *state = state.wrapping_mul(FNV_PRIME);
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn deflate_roundtrip() {
    let payload: Vec<u8> = (0..=255u8).cycle().take(10000).collect();
    let enc = deflate(&payload).unwrap();
    let dec = inflate(&enc).unwrap();
    assert_eq!(dec, payload);
  }
}
