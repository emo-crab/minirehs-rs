//! 供镜像机器编解码器共享的、带边界检查的小端读写助手。
//!
//! `Reader` 的每次读取都带边界检查，缓冲耗尽时返回 `None`（绝不 panic），
//! 因此截断或损坏的镜像会以调用方错误形式浮现，而不是越界访问。

/// 字节切片上带边界检查的小端游标。
#[derive(Debug)]
pub struct Reader<'a> {
  buf: &'a [u8],
  pos: usize,
}

impl<'a> Reader<'a> {
  /// 在 `buf` 起点创建游标。
  pub fn new(buf: &'a [u8]) -> Self {
    Self { buf, pos: 0 }
  }

  /// 尚未读取的字节数。
  pub fn remaining(&self) -> usize {
    self.buf.len() - self.pos
  }

  /// 读取 `n` 字节；剩余不足 `n` 时返回 `None`。
  pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
    let end = self.pos + n;
    if end > self.buf.len() {
      return None;
    }
    let out = &self.buf[self.pos..end];
    self.pos = end;
    Some(out)
  }

  /// 读取一个字节；到末尾时返回 `None`。
  pub fn u8(&mut self) -> Option<u8> {
    Some(self.take(1)?[0])
  }

  /// 读取小端 `u32`；到末尾时返回 `None`。
  pub fn u32(&mut self) -> Option<u32> {
    Some(u32::from_le_bytes(self.take(4)?.try_into().ok()?))
  }

  /// 读取小端 `u64`；到末尾时返回 `None`。
  pub fn u64(&mut self) -> Option<u64> {
    Some(u64::from_le_bytes(self.take(8)?.try_into().ok()?))
  }

  /// 读取带长度前缀的字节串（`u32` 长度 + 字节）；不足时返回 `None`。
  pub fn bytes(&mut self) -> Option<&'a [u8]> {
    let len = self.u32()? as usize;
    self.take(len)
  }

  /// 读取带长度前缀的 UTF-8 字符串（`u32` 长度 + 字节）；字节不是合法
  /// UTF-8 时返回 `None`。
  pub fn string(&mut self) -> Option<String> {
    Some(std::str::from_utf8(self.bytes()?).ok()?.to_owned())
  }
}

/// 写入 `Vec<u8>` 的小端写器。
#[derive(Debug, Default)]
pub struct Writer {
  buf: Vec<u8>,
}

impl Writer {
  /// 创建空写器。
  pub fn new() -> Self {
    Self::default()
  }

  /// 写一个字节。
  pub fn u8(&mut self, value: u8) {
    self.buf.push(value);
  }

  /// 写小端 `u32`。
  pub fn u32(&mut self, value: u32) {
    self.buf.extend_from_slice(&value.to_le_bytes());
  }

  /// 写小端 `u64`。
  pub fn u64(&mut self, value: u64) {
    self.buf.extend_from_slice(&value.to_le_bytes());
  }

  /// 写原始字节。
  pub fn bytes(&mut self, value: &[u8]) {
    self.buf.extend_from_slice(value);
  }

  /// 写带长度前缀的字节串。
  pub fn bytes_len(&mut self, value: &[u8]) {
    self.u32(value.len() as u32);
    self.buf.extend_from_slice(value);
  }

  /// 写带长度前缀的 UTF-8 字符串。
  pub fn string(&mut self, value: &str) {
    self.bytes_len(value.as_bytes());
  }

  /// 消费写器，返回字节。
  pub fn into_inner(self) -> Vec<u8> {
    self.buf
  }
}
