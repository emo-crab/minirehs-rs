use aho_corasick::AhoCorasick;

/// 标量 Aho-Corasick 参考执行器（后端 tier 3）。
///
/// 用 `aho-corasick` 自动机扫描与 Teddy 路径（`teddy.rs`）相同的字面量
/// 集。承担两个角色：可移植的标量兜底；以及 Teddy 路径的独立参照（两者
/// 对同一输入必须报告相同的 `(literal, start)` 出现集）。它报告每一次
/// 重叠出现，因此它喂出的候选集绝不比 Teddy 路径的少。
pub(crate) struct ScalarAc {
  ac: AhoCorasick,
  count: usize,
}

impl ScalarAc {
  /// 在 `literals`（已去重并归一化）上构建自动机；没有字面量时为空。
  pub(crate) fn build(literals: &[Vec<u8>]) -> Option<Self> {
    if literals.is_empty() {
      return None;
    }
    let ac = AhoCorasick::builder().build(literals).ok()?;
    let count = ac.patterns_len();
    Some(Self { ac, count })
  }

  /// 扫描 `data`，每个字面量出现调用一次 `on_hit(lit_id, start)`
  /// （重叠出现全部报告）。
  ///
  /// `on_hit` 可返回 `false` 提前终止扫描。
  pub(crate) fn scan(&self, data: &[u8], mut on_hit: impl FnMut(usize, usize) -> bool) -> bool {
    for mat in self.ac.find_overlapping_iter(data) {
      if !on_hit(mat.pattern().as_usize(), mat.start()) {
        return false;
      }
    }
    true
  }
}

impl std::fmt::Debug for ScalarAc {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("ScalarAc")
      .field("patterns", &self.count)
      .finish()
  }
}

#[cfg(test)]
mod tests {
  use super::ScalarAc;
  use std::collections::BTreeSet;

  fn hits(ac: &ScalarAc, data: &str) -> BTreeSet<(usize, usize)> {
    let mut out = BTreeSet::new();
    ac.scan(data.as_bytes(), |id, start| {
      out.insert((id, start));
      true
    });
    out
  }

  fn occurrences(lits: &[Vec<u8>], data: &str) -> BTreeSet<(usize, usize)> {
    let mut out = BTreeSet::new();
    let bytes = data.as_bytes();
    for (id, lit) in lits.iter().enumerate() {
      let l = lit.len();
      if l > bytes.len() {
        continue;
      }
      for i in 0..=bytes.len() - l {
        if &bytes[i..i + l] == lit.as_slice() {
          out.insert((id, i));
        }
      }
    }
    out
  }

  #[test]
  fn exact_and_overlapping() {
    let lits: Vec<Vec<u8>> = ["ab", "ba", "a", "abc"]
      .iter()
      .map(|s| s.as_bytes().to_vec())
      .collect();
    let ac = ScalarAc::build(&lits).unwrap();
    for data in ["", "a", "ab", "ababcab", "abcabcabc", "xxabxbaxx"] {
      assert_eq!(hits(&ac, data), occurrences(&lits, data), "data {data:?}");
    }
  }
}
