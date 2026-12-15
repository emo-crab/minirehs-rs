//! 位并行 NFA 路由判据用到的字节区间辅助（纯函数，不依赖 Glushkov 状态）：
//! 字面量/字符类的 ASCII 字节区间提取，以及"大小写折叠字面量"类识别。
//! 均只按 `nfa` 模块判据做保守判断，判据外一律返回 `None` 使调用方回退
//! 共享 `regex`。

use regex_syntax::hir::{Class, Literal};

/// 判断一个类区间集是否为"大小写折叠字面量"类：全部区间为单字节
/// （`lo==hi`）且其中存在一对 ASCII 大小写互为折叠的字节（如 `[uU]`）。
/// 这是 `(?i)` 把单个 ASCII 字母折叠后产生的类；共享 `regex` 对这类
/// 模式有 SIMD 大小写不敏感字面量快路径，标量位并行 NFA 更慢，故不路由。
pub(crate) fn is_case_pair_class(ranges: &[(u8, u8)]) -> bool {
  if ranges.iter().any(|&(lo, hi)| lo != hi) {
    return false;
  }
  let set = ranges
    .iter()
    .map(|&(lo, _)| lo)
    .collect::<std::collections::HashSet<_>>();
  ranges.iter().any(|&(lo, _)| {
    let up = lo.to_ascii_uppercase();
    up != lo && set.contains(&up)
  })
}

/// 字面量节点的 ASCII 字节区间；含非 ASCII 码点时 `None`（回退）。
pub(crate) fn ascii_ranges_of(lit: &Literal) -> Option<Vec<(u8, u8)>> {
  let mut ranges: Vec<(u8, u8)> = Vec::new();
  for &b in lit.0.as_ref() {
    if b >= 0x80 {
      return None;
    }
    ranges.push((b, b));
  }
  Some(ranges)
}

/// 字符类节点的 ASCII 字节区间；类为空或含 ≥ 0x80 码点时 `None`（回退）。
/// 仅 `Class::Unicode`（码点集）可路由；`Class::Bytes` 依赖字节解码，
/// 与 `regex::bytes` 的非法字节处理不一致，保守回退。
pub(crate) fn ascii_ranges_of_class(class: &Class) -> Option<Vec<(u8, u8)>> {
  let Class::Unicode(u) = class else {
    return None;
  };
  if u.ranges().is_empty() {
    return None;
  }
  let mut ranges: Vec<(u8, u8)> = Vec::new();
  for r in u.ranges() {
    let lo = u32::from(r.start());
    let hi = u32::from(r.end());
    if hi >= 0x80 {
      return None;
    }
    ranges.push((lo as u8, hi as u8));
  }
  Some(ranges)
}
