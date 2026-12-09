//! `.rehs` 编译镜像 API：版本化、CRC 校验、deflate 压缩的编译机器态容器。
//!
//! 镜像保存编译后的*机器*态（各后端的 NFA / 字面量 / 窗口数据，外加逐字
//! 保留的模式表达式），但不保存共享 regex 匹配器——那是无稳定序列化的
//! 依赖黑盒，加载时重建，其成本只占编译成本的一小部分。磁盘缓存以编译
//! 输入 identity 为文件名，命中即完全跳过纯 Rust 分析。
//!
//! 字节布局见 `IMAGE_FORMAT.md`。

pub(crate) mod cache;
pub(crate) mod format;

use crate::errors::{Error, Result};

/// 把头部、机器 blob 与表达式编码为完整 `.rehs` 镜像。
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

/// 把完整 `.rehs` 镜像解码为头部、表达式与机器 blob。
///
/// 校验尺寸、magic、版本与 CRC，然后解压并解帧 payload。损坏或
/// 不兼容的镜像是显式错误。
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

/// 廉价的完整性检查：尺寸、magic、版本、后端标签与 CRC。
///
/// 与 [`decode`] 不同，这里不解压、不解帧 payload，因此足够快，可以在
/// 每次缓存读取时运行，以判断现存条目是否值得加载（损坏条目被丢弃，
/// 调用方重新编译）。`true` 表示条目*结构*上完好；完整解码（identity、
/// 长度、机器 blob）仍发生在 `load_image`。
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

/// 把 `machines` 与 `patterns` 帧化为 payload 字节：
/// `u64 machine_len | machine_blob | 逐模式: u32 expr_len | expr 字节`。
fn frame(machines: &[u8], patterns: &[String]) -> Vec<u8> {
  let mut w = minirehs_per_pattern::Writer::new();
  w.u64(machines.len() as u64);
  w.bytes(machines);
  for pattern in patterns {
    w.string(pattern);
  }
  w.into_inner()
}

/// 读取 payload 字节；payload 截断、格式错误、或比头部声明更长时返回
/// [`Error::ImageCorrupt`]。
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
