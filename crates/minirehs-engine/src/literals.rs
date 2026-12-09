use regex_syntax::hir::{Class, Hir, HirKind};

/// 提取 `hir` 的必需字面量（OR 语义）：模式的任何匹配都至少包含
/// 返回字面量中的一个。
///
/// 提取是保守的、正确性优先的：
/// - 字面量节点产出其字节（长度至少 `min_len` 时）；
/// - 字符类在其恰能匹配单个码点时产出该码点（长度至少 `min_len` 时）；
/// - 连接产出每个元素的字面量（任何匹配都包含它们全部，因此其中任意
///   一个都是必需的）；
/// - 交替仅在其每个分支都至少供给一个字面量时产出各分支的字面量
///   （否则该交替没有必需字面量）；
/// - `min >= 1` 的重复产出子式的字面量；`min == 0` 不产出；
/// - 捕获直接透传；其余（断言、空、`*`/`?`）不贡献。
///
/// 结果为空的模式是常驻模式：每次扫描都验证，而不是走预过滤。
pub(crate) fn required_literals(hir: &Hir, min_len: usize) -> Vec<Vec<u8>> {
  let mut out: Vec<Vec<u8>> = Vec::new();
  collect(hir, min_len, &mut out);
  out
}

/// 递归收集必需字面量到 `out`（允许重复；预过滤在构建时去重）。
fn collect(node: &Hir, min_len: usize, out: &mut Vec<Vec<u8>>) {
  match node.kind() {
    HirKind::Literal(lit) => push_if_long(lit.0.as_ref(), min_len, out),
    HirKind::Class(class) => {
      if let Some(single) = single_class_literal(class) {
        push_if_long(&single, min_len, out);
      }
    }
    HirKind::Empty | HirKind::Look(_) => {}
    HirKind::Capture(capture) => collect(&capture.sub, min_len, out),
    HirKind::Concat(subs) => {
      for sub in subs {
        collect(sub, min_len, out);
      }
    }
    HirKind::Alternation(subs) => {
      // 交替要有必需字面量，必须每个分支都至少供给一个。
      let mut all = true;
      let mut branch_lits: Vec<Vec<Vec<u8>>> = Vec::with_capacity(subs.len());
      for sub in subs {
        let mut branch: Vec<Vec<u8>> = Vec::new();
        collect(sub, min_len, &mut branch);
        if branch.is_empty() {
          all = false;
        }
        branch_lits.push(branch);
      }
      if all {
        for branch in branch_lits {
          for lit in branch {
            out.push(lit);
          }
        }
      }
    }
    HirKind::Repetition(rep) => {
      if rep.min >= 1 {
        collect(&rep.sub, min_len, out);
      }
    }
  }
}

/// 字符类恰能匹配的单个码点；类匹配零个或多个多于一个的码点时
/// 为 `None`。
fn single_class_literal(class: &Class) -> Option<Vec<u8>> {
  let unicode = match class {
    Class::Unicode(c) => c,
    Class::Bytes(_) => return None,
  };
  let ranges = unicode.ranges();
  let [range] = ranges else {
    return None;
  };
  let lo = u32::from(range.start());
  let hi = u32::from(range.end());
  if lo != hi {
    return None;
  }
  let c = char::from_u32(lo)?;
  let mut buf = [0u8; 4];
  Some(c.encode_utf8(&mut buf).as_bytes().to_vec())
}

/// `lit` 长度至少 `min_len` 字节时压入 `out`。
fn push_if_long(lit: &[u8], min_len: usize, out: &mut Vec<Vec<u8>>) {
  if lit.len() >= min_len {
    out.push(lit.to_vec());
  }
}

/// 只保留纯 ASCII 字面量并做 ASCII 小写化，供大小写不敏感 group
/// 的预过滤使用。
///
/// 非 ASCII 字面量被丢弃（该模式对预过滤而言降级为常驻）：其大小写
/// 折叠按字节不同，ASCII 小写化扫描可能漏掉它们。ASCII 字面量在数据
/// 做 ASCII 小写化后的匹配结果与折叠后的匹配器完全一致。
pub(crate) fn ascii_safe_literals(literals: &[Vec<u8>]) -> Vec<Vec<u8>> {
  let mut out = Vec::with_capacity(literals.len());
  for lit in literals {
    if lit.iter().any(|&b| b >= 0x80) {
      continue;
    }
    let mut lowered = lit.clone();
    for b in lowered.iter_mut() {
      *b = b.to_ascii_lowercase();
    }
    out.push(lowered);
  }
  out
}

/// 对 `data` 做 ASCII 小写化（非 ASCII 码点原样通过）。
///
/// 长度保持不变，因此字节偏移对原始数据仍然有效。按码点构建，结果
/// 恒为合法 UTF-8。
pub(crate) fn ascii_lower_of(data: &str) -> String {
  let mut out = String::with_capacity(data.len());
  for c in data.chars() {
    if c.is_ascii_uppercase() {
      out.push(c.to_ascii_lowercase());
    } else {
      out.push(c);
    }
  }
  out
}
