//! Bounded little-endian read/write helpers shared by the image machine
//! codecs.
//!
//! Every `Reader` read is bounds-checked and returns `None` (never panics)
//! when the buffer is exhausted, so a truncated or corrupt image surfaces as
//! a caller error instead of an out-of-bounds access.

/// A bounds-checked little-endian cursor over a byte slice.
#[derive(Debug)]
pub struct Reader<'a> {
  buf: &'a [u8],
  pos: usize,
}

impl<'a> Reader<'a> {
  /// Creates a cursor at the start of `buf`.
  pub fn new(buf: &'a [u8]) -> Self {
    Self { buf, pos: 0 }
  }

  /// The number of bytes not yet read.
  pub fn remaining(&self) -> usize {
    self.buf.len() - self.pos
  }

  /// Reads `n` bytes, or `None` when fewer than `n` remain.
  pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
    let end = self.pos + n;
    if end > self.buf.len() {
      return None;
    }
    let out = &self.buf[self.pos..end];
    self.pos = end;
    Some(out)
  }

  /// Reads one byte, or `None` at the end.
  pub fn u8(&mut self) -> Option<u8> {
    Some(self.take(1)?[0])
  }

  /// Reads a little-endian `u32`, or `None` at the end.
  pub fn u32(&mut self) -> Option<u32> {
    Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
  }

  /// Reads a little-endian `u64`, or `None` at the end.
  pub fn u64(&mut self) -> Option<u64> {
    Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
  }

  /// Reads a length-prefixed byte string (`u32` length + bytes), or `None`.
  pub fn bytes(&mut self) -> Option<&'a [u8]> {
    let len = self.u32()? as usize;
    self.take(len)
  }

  /// Reads a length-prefixed UTF-8 string (`u32` length + bytes), or `None`
  /// when the bytes are not valid UTF-8.
  pub fn string(&mut self) -> Option<String> {
    Some(std::str::from_utf8(self.bytes()?).ok()?.to_owned())
  }
}

/// A little-endian writer into a `Vec<u8>`.
#[derive(Debug, Default)]
pub struct Writer {
  buf: Vec<u8>,
}

impl Writer {
  /// Creates an empty writer.
  pub fn new() -> Self {
    Self::default()
  }

  /// Writes one byte.
  pub fn u8(&mut self, value: u8) {
    self.buf.push(value);
  }

  /// Writes a little-endian `u32`.
  pub fn u32(&mut self, value: u32) {
    self.buf.extend_from_slice(&value.to_le_bytes());
  }

  /// Writes a little-endian `u64`.
  pub fn u64(&mut self, value: u64) {
    self.buf.extend_from_slice(&value.to_le_bytes());
  }

  /// Writes raw bytes.
  pub fn bytes(&mut self, value: &[u8]) {
    self.buf.extend_from_slice(value);
  }

  /// Writes a length-prefixed byte string.
  pub fn bytes_len(&mut self, value: &[u8]) {
    self.u32(value.len() as u32);
    self.buf.extend_from_slice(value);
  }

  /// Writes a length-prefixed UTF-8 string.
  pub fn string(&mut self, value: &str) {
    self.bytes_len(value.as_bytes());
  }

  /// Consumes the writer, returning the bytes.
  pub fn into_inner(self) -> Vec<u8> {
    self.buf
  }
}
