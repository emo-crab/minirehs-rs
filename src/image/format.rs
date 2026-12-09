//! `.rehs` 编译镜像格式：版本化、CRC 校验、deflate 压缩的编译机器态容器。
//!
//! ```text
//! 偏移    字段
//! 0       magic  [u8;4]  b"REHS"
//! 4       version    u32 LE   (IMAGE_VERSION)
//! 8       backend    u8       (Backend as u8)
//! 9       flags      u8       (位: ci | dot_all | multiline | report_location)
//! 10      min_literal_len u32 LE
//! 14      n_patterns u32 LE
//! 18      identity   u64 LE   (编译输入 + 选项上的 FNV-1a 64)
//! 26      payload    flate2(deflate) 压缩的 `payload`（见 `crate::image::machines`）
//! 末尾    crc32      u32 LE   (IEEE，覆盖此前全部字节)
//! ```
//!
//! payload 逐字携带表达式与每个后端一个不透明机器 blob；头部不携带任何
//! 逐模式数据，因此所有完整性检查（magic、版本、CRC、长度）都可以在
//! 解码任何机器之前执行。

use crate::Backend;
use crate::errors::{Error, Result};
use crate::options::Options;

/// 镜像格式 magic，ASCII `REHS`。
pub(crate) const MAGIC: [u8; 4] = *b"REHS";

/// 当前镜像格式版本。
///
/// 提升版本必须与读取端改动配套：旧版本的镜像以
/// [`Error::ImageIncompatible`] 拒绝，而不是猜测解读。
pub(crate) const IMAGE_VERSION: u32 = 2;

/// 头部总字节数（`payload` 从此处开始）：magic(4) + version(4)
/// + backend(1) + flags(1) + min_literal_len(4) + n_patterns(4) + identity(8)。
pub(crate) const HEADER_SIZE: usize = 26;

/// `flags` 位：模式大小写不敏感匹配。
pub(crate) const FLAG_CASE_INSENSITIVE: u8 = 1 << 0;
/// `flags` 位：`.` 匹配换行。
pub(crate) const FLAG_DOT_ALL: u8 = 1 << 1;
/// `flags` 位：`^`/`$` 匹配行边界。
pub(crate) const FLAG_MULTILINE: u8 = 1 << 2;
/// `flags` 位：命中上报精确偏移（`false` = 仅存在性）。
pub(crate) const FLAG_REPORT_LOCATION: u8 = 1 << 3;

/// 版本化镜像头部。
#[derive(Debug, Clone, Copy)]
pub(crate) struct Header {
  /// 产出（并能消费）机器 blob 的后端。
  pub backend: Backend,
  /// flags 字节。
  pub flags: u8,
  /// 必需字面量最小长度。
  pub min_literal_len: u32,
  /// 模式数量。
  pub n_patterns: u32,
  /// 编译输入 identity 哈希（FNV-1a 64）。
  pub identity: u64,
}

impl Header {
  /// 把头部编码进 `out`（追加 26 字节）。
  pub fn append(&self, out: &mut Vec<u8>) {
    out.extend_from_slice(&MAGIC);
    out.extend_from_slice(&IMAGE_VERSION.to_le_bytes());
    out.push(backend_byte(self.backend));
    out.push(self.flags);
    out.extend_from_slice(&self.min_literal_len.to_le_bytes());
    out.extend_from_slice(&self.n_patterns.to_le_bytes());
    out.extend_from_slice(&self.identity.to_le_bytes());
  }

  /// 解码并校验 `data` 的头部（`data` 必须是完整镜像）。
  ///
  /// 只检查 magic 与最小尺寸；CRC 由调用方对照完整镜像检查。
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

  /// 把 flags 解码为生效 [`Options`] 的构建器。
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

/// 把后端映射为其单字节镜像标签。
pub(crate) fn backend_byte(backend: Backend) -> u8 {
  match backend {
    Backend::Mvs => 1,
    Backend::Engine => 2,
    Backend::PerPattern => 0,
  }
}

/// 把镜像标签映射回后端（未知标签为 `None`）。
pub(crate) fn backend_from_byte(byte: u8) -> Option<Backend> {
  match byte {
    1 => Some(Backend::Mvs),
    2 => Some(Backend::Engine),
    _ => None,
  }
}

/// 由 [`Options`] 构造 `flags` 字节。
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

/// deflate 压缩 `payload`（纯 Rust miniz 后端，固定配置）。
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

/// inflate 解压 `payload` 到新缓冲。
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

/// `data` 的 IEEE CRC-32。
pub(crate) fn crc32(data: &[u8]) -> u32 {
  crc32fast::hash(data)
}

/// FNV-1a 64 位偏移基。
const FNV_OFFSET: u64 = 0xcb_f2_9c_e4_84_22_23_25;
/// FNV-1a 64 位质数。
const FNV_PRIME: u64 = 0x00_00_01_00_00_00_01_b3;

/// 编译输入加生效选项的 FNV-1a 64 位 identity，顺序与上游一致：
/// 每条模式（先字节长度，再原始表达式字节），然后生效选项（flags 字节、
/// `min_literal_len`），最后镜像版本。改动任何表达式、模式顺序或任何
/// 生效选项都会改变 identity，从而使磁盘缓存失效。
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

/// 把 `chunk` 折进 FNV-1a `state`。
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
