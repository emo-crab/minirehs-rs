//! Teddy 风格位并行多字面量过滤器。
//!
//! 每个字面量按其字节长度分组。每组构建一组 256 项表，字面量的每个
//! 字节位置一张表：`tables[j][b]` 是一个 64 位掩码，当组内第 `k` 个
//! 字面量在位置 `j` 上有字节 `b` 时置第 `k` 位。扫描按每组一个滑动
//! 窗口遍历输入；窗口在每个字节位置都与对应表匹配时，该位置就是
//! （该组的）字面量命中：
//!
//! ```text
//! hits = AND over j of tables[j][window_byte(j)]
//! ```
//!
//! 结果是精确的（无虚报、无漏报），且组内字面量按字并行。这是纯 Rust
//! u64 位并行实现，无 FFI；标量 Aho-Corasick 路径（`aho.rs`）是同一
//! 字面量集上的另一个参考执行器。
//!
//! 组内字面量从零重新编号（位索引），因此组还记录每个成员的全球字面量
//! id；命中的上报是 `ids[bit]`，而不是位本身。

/// 一个长度组最多容纳的字面量数（每位一个）。
const GROUP_CAPACITY: usize = 64;

/// 一个长度组的表族与成员 id。
#[derive(Clone)]
struct Group {
  /// 本组扫描的字面量长度。
  len: usize,
  /// 每个成员的全球字面量 id，按位位置索引。
  ids: Vec<usize>,
  /// 字面量的每个字节位置一张 256 项表。
  tables: Vec<[u64; 256]>,
}

impl Group {
  fn new(len: usize) -> Self {
    Self {
      len,
      ids: Vec::new(),
      tables: (0..len).map(|_| [0u64; 256]).collect(),
    }
  }

  /// 把字面量 `lit`（全球 id `id`）加为本组下一个成员。
  fn push(&mut self, id: usize, lit: &[u8]) {
    debug_assert_eq!(lit.len(), self.len);
    let bit = 1u64 << self.ids.len();
    for (j, &b) in lit.iter().enumerate() {
      self.tables[j][b as usize] |= bit;
    }
    self.ids.push(id);
  }
}

/// 编译后的多字面量过滤器，按长度分组。
#[derive(Clone)]
pub(crate) struct Teddy {
  groups: Vec<Group>,
  /// 各组首字节表的 OR：字节不在此掩码中的位置不可能开始任何字面量，
  /// 跳过它而无需触及各组。过滤器不含字面量时全为 `0`。
  first_byte: [u64; 256],
}

impl Default for Teddy {
  fn default() -> Self {
    Self {
      groups: Vec::new(),
      first_byte: [0u64; 256],
    }
  }
}

impl Teddy {
  /// 在 `literals`（已去重并归一化）上构建过滤器。
  ///
  /// 没有字面量时返回空过滤器。字面量按长度分桶；某长度的字面量超过
  /// `GROUP_CAPACITY` 时拆到多个组（每组持有一组互不相交的字面量），
  /// 这保持精确性，因为每个字面量仍然恰好出现在一个表集中，其全球 id
  /// 由所在组携带。
  pub(crate) fn build(literals: &[Vec<u8>]) -> Self {
    if literals.is_empty() {
      return Self::default();
    }
    let mut groups: Vec<Group> = Vec::new();
    for (id, lit) in literals.iter().enumerate() {
      let len = lit.len();
      match groups
        .iter_mut()
        .find(|g| g.len == len && g.ids.len() < GROUP_CAPACITY)
      {
        Some(group) => group.push(id, lit),
        None => {
          let mut group = Group::new(len);
          group.push(id, lit);
          groups.push(group);
        }
      }
    }
    let mut first_byte = [0u64; 256];
    for group in &groups {
      for (byte, table_entry) in first_byte.iter_mut().zip(group.tables[0].iter()) {
        *byte |= *table_entry;
      }
    }
    Self { groups, first_byte }
  }

  /// 扫描 `data`，每个字面量出现调用一次 `on_hit(全球字面量 id, start)`
  /// （重叠出现全部报告）。
  ///
  /// `on_hit` 可返回 `false` 提前终止扫描。
  pub(crate) fn scan(&self, data: &[u8], mut on_hit: impl FnMut(usize, usize) -> bool) -> bool {
    let bytes = data;
    let n = bytes.len();
    for i in 0..n {
      // 快速检查：跳过任何组的字面量都不可能起始的位置（常见情况），
      // 使开销跟随匹配数，而不是输入长度乘以组数。
      if self.first_byte[bytes[i] as usize] == 0 {
        continue;
      }
      for group in &self.groups {
        if i + group.len > n {
          continue;
        }
        // 从本组首字节表开始（仅当某组字面量在位置 0 上有该字节
        // 时才非零）。
        let mut mask: u64 = group.tables[0][bytes[i] as usize];
        if mask == 0 {
          continue;
        }
        for j in 1..group.len {
          mask &= group.tables[j][bytes[i + j] as usize];
          // 短路：一旦没有任何组字面量能在该位置匹配，剩余字节位置
          // 无法使其复活，提前停止。
          if mask == 0 {
            break;
          }
        }
        let valid = u64::MAX >> (64 - group.ids.len());
        let mut lit_bits = mask & valid;
        while lit_bits != 0 {
          let k = lit_bits.trailing_zeros() as usize;
          lit_bits &= lit_bits - 1;
          if !on_hit(group.ids[k], i) {
            return false;
          }
        }
      }
    }
    true
  }
}

#[cfg(test)]
mod tests {
  use super::Teddy;
  use std::collections::BTreeSet;

  fn hits(t: &Teddy, data: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    t.scan(data.as_bytes(), |id, start| {
      out.push((id, start));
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
    // 混合长度，以覆盖组 id 映射（组内位不是全球 id）。
    let lits: Vec<Vec<u8>> = ["ab", "ba", "a", "abc", "abcabc"]
      .iter()
      .map(|s| s.as_bytes().to_vec())
      .collect();
    let t = Teddy::build(&lits);
    for data in ["", "a", "ab", "ababcab", "abcabcabc", "xxabxbaxx", "ababab"] {
      assert_eq!(
        hits(&t, data).into_iter().collect::<BTreeSet<_>>(),
        occurrences(&lits, data),
        "data {data:?}"
      );
    }
  }

  #[test]
  fn capacity_split_preserves_ids() {
    // 强制某长度组超过 64 个字面量，以覆盖拆分路径。
    let mut lits: Vec<Vec<u8>> = Vec::new();
    for i in 0..70u32 {
      lits.push(vec![b'a', b'b', b'c', (i % 26) as u8 + b'a']);
    }
    let t = Teddy::build(&lits);
    let data = "abca abcabcabca";
    assert_eq!(
      hits(&t, data).into_iter().collect::<BTreeSet<_>>(),
      occurrences(&lits, data),
      "capacity split must preserve literal ids and positions"
    );
  }
}
