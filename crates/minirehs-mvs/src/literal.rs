use regex_syntax::hir::{Class, Hir, HirKind};

/// 提取 `hir` 的必需字面量（OR 语义）：模式的任何匹配都至少包含
/// 返回字面量中的一个。
///
/// 提取是保守的、正确性优先的：
/// - 字面量节点产出其字节（长度至少 `min_len` 时）；
/// - 字符类在其恰能匹配单个码点时产出该码点（长度至少 `min_len` 时）；
/// - 连接产出每个元素的字面量（任何匹配都包含它们全部，因此其中
///   任意子集都是"必需"的）；
/// - 交替仅在其每个分支都至少有一个字面量时产出各分支的字面量
///   （否则该交替没有必需字面量）；
/// - `min >= 1` 的重复产出子式的字面量；`min == 0` 不产出；
/// - 捕获直接透传；其余（断言、空、`*`/`?`）不贡献。
///
/// 结果为空的模式是常驻模式：每次扫描都验证，而不是走预过滤。
#[cfg(test)]
pub(crate) fn required_literals(hir: &Hir, min_len: usize) -> Vec<Vec<u8>> {
  let mut out: Vec<Vec<u8>> = Vec::new();
  collect(hir, min_len, &mut out);
  out
}

/// 提取 `hir` 的必需字面量**子句**（AND 语义）：每个子句是一组"至少需出现
/// 其一"的字面量，模式的任何匹配都包含**每个**非空子句中的至少一个字面量。
///
/// 与 [`required_literals`]（拍平成 OR 集合）相比，这里保留了顶层连接
/// （concat）结构：`abc.*xyz` 的任何匹配必然同时包含 `abc` 段与 `xyz` 段，
/// 拆成两个子句后预过滤可要求两者都满足（AND），候选更少而命中集合不变。
/// 顶层交替（alternation）没有"全部必需"结构，其分支字面量合为单个子句
/// （等价 OR）。提取的保守性规则与 [`required_literals`] 一致。
pub(crate) fn required_clauses(hir: &Hir, min_len: usize) -> Vec<Vec<Vec<u8>>> {
  match hir.kind() {
    HirKind::Alternation(_) => {
      let mut out = Vec::new();
      collect(hir, min_len, &mut out);
      if out.is_empty() {
        Vec::new()
      } else {
        vec![out]
      }
    }
    HirKind::Concat(subs) => {
      // 每个子节点一个子句；无字面量贡献的子节点（断言、`*`、`?`、空等）
      // 匹配不要求其内容，产出空子句时被丢弃。
      let mut clauses: Vec<Vec<Vec<u8>>> = Vec::new();
      for sub in subs {
        let mut clause = Vec::new();
        collect(sub, min_len, &mut clause);
        if !clause.is_empty() {
          clauses.push(clause);
        }
      }
      clauses
    }
    _ => {
      let mut out = Vec::new();
      collect(hir, min_len, &mut out);
      if out.is_empty() {
        Vec::new()
      } else {
        vec![out]
      }
    }
  }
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
      let mut per_branch: Vec<Vec<Vec<u8>>> = Vec::with_capacity(subs.len());
      let mut all = true;
      for sub in subs {
        let mut branch: Vec<Vec<u8>> = Vec::new();
        collect(sub, min_len, &mut branch);
        if branch.is_empty() {
          all = false;
        }
        per_branch.push(branch);
      }
      if all {
        for branch in per_branch {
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
