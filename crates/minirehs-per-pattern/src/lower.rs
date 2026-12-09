/// 对字节 `data` 做 ASCII 小写化（非 ASCII 字节原样通过）。
///
/// 长度保持不变，字节偏移对原始数据仍有效。预过滤后端（engine/mvs）
/// 大小写不敏感 group 的运行期共享工具。
pub fn ascii_lower(data: &[u8]) -> Vec<u8> {
  let mut out = Vec::with_capacity(data.len());
  for &b in data {
    out.push(b.to_ascii_lowercase());
  }
  out
}
