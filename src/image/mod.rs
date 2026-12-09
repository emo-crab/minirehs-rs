//! The `.rehs` compile-image API: a versioned, CRC-checked, deflated
//! container of the compiled machine state.
//!
//! The image holds the compiled *machine* state (each backend's NFA / literal
//! / window data, plus the pattern expressions verbatim) but not the shared
//! regex matcher — that is a dependency black box with no stable
//! serialization and is rebuilt on load, which is a small fraction of the
//! compile cost. The disk cache keys a file by the compile-input identity so
//! a hit skips the pure-Rust analysis entirely.
//!
//! The byte layout is documented in `IMAGE_FORMAT.md`.

pub(crate) mod cache;
pub(crate) mod format;

use crate::errors::{Error, Result};

/// Encodes a header, machine blob and expressions into a full `.rehs` image.
pub(crate) fn encode(
  header: &format::Header,
  machines: &[u8],
  patterns: &[String],
) -> Result<Vec<u8>> {
  let payload = frame(machines, patterns);
  let compressed = format::deflate(&payload)?;
  let mut out = Vec::with_capacity(format::HEADER_SIZE + compressed.len() + 4);
  header.append(&mut out);
  out.extend_from_slice(&compressed);
  out.extend_from_slice(&format::crc32(&out).to_le_bytes());
  Ok(out)
}

/// Decodes a full `.rehs` image into its header, expressions and machine blob.
///
/// Validates the size, magic, version and CRC, then inflates and unframes the
/// payload. A corrupt or incompatible image is an explicit error.
pub(crate) fn decode(data: &[u8]) -> Result<(format::Header, Vec<String>, Vec<u8>)> {
  if data.len() < format::HEADER_SIZE + 4 {
    return Err(Error::ImageCorrupt {
      reason: format!("image is {} bytes, smaller than the minimum", data.len()),
    });
  }
  let header = format::Header::decode(data)?;
  let (body, crc_bytes) = data.split_at(data.len() - 4);
  let crc = u32::from_le_bytes(crc_bytes.try_into().map_err(|_| corrupt("crc"))?);
  if format::crc32(body) != crc {
    return Err(Error::ImageCorrupt {
      reason: "crc mismatch".to_owned(),
    });
  }
  let compressed = &data[format::HEADER_SIZE..data.len() - 4];
  let payload = format::inflate(compressed)?;
  let (patterns, machines) = unframe(&payload, header.n_patterns as usize)?;
  Ok((header, patterns, machines))
}

/// A cheap integrity check: size, magic, version, backend tag and CRC.
///
/// Unlike [`decode`], this does not inflate or unframe the payload, so it is
/// fast enough to run on every cache read to decide whether a present entry
/// is worth loading (a corrupt entry is dropped and the caller recompiles).
/// A `true` result means the entry is *structurally* sound; the full decode
/// (identity, lengths, machine blob) still happens in `load_image`.
pub(crate) fn cheap_valid(data: &[u8]) -> bool {
  if data.len() < format::HEADER_SIZE + 4 {
    return false;
  }
  if data[..4] != format::MAGIC {
    return false;
  }
  let version = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
  if version != format::IMAGE_VERSION {
    return false;
  }
  if format::backend_from_byte(data[8]).is_none() {
    return false;
  }
  let (body, crc_bytes) = data.split_at(data.len() - 4);
  let crc = match crc_bytes {
    [a, b, c, d] => u32::from_le_bytes([*a, *b, *c, *d]),
    _ => return false,
  };
  format::crc32(body) == crc
}

/// Frames `machines` and `patterns` into the payload bytes:
/// `u64 machine_len | machine_blob | per pattern: u32 expr_len | expr bytes`.
fn frame(machines: &[u8], patterns: &[String]) -> Vec<u8> {
  let mut w = minirehs_per_pattern::Writer::new();
  w.u64(machines.len() as u64);
  w.bytes(machines);
  for pattern in patterns {
    w.string(pattern);
  }
  w.into_inner()
}

/// Reads the payload bytes, or an [`Error::ImageCorrupt`] when the payload is
/// truncated, malformed, or longer than its header claims.
fn unframe(buf: &[u8], n_patterns: usize) -> Result<(Vec<String>, Vec<u8>)> {
  let mut r = minirehs_per_pattern::Reader::new(buf);
  let machine_len = r.u64().ok_or_else(|| corrupt("machine length"))? as usize;
  let machines = r
    .take(machine_len)
    .ok_or_else(|| corrupt("machine blob"))?
    .to_vec();
  let mut patterns = Vec::with_capacity(n_patterns);
  for _ in 0..n_patterns {
    patterns.push(r.string().ok_or_else(|| corrupt("pattern expression"))?);
  }
  if r.remaining() != 0 {
    return Err(corrupt("trailing payload bytes"));
  }
  Ok((patterns, machines))
}

fn corrupt(what: &str) -> Error {
  Error::ImageCorrupt {
    reason: format!("truncated payload: {what}"),
  }
}
