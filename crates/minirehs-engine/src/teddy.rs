//! A Teddy-style bit-parallel multi-literal filter.
//!
//! Every literal is grouped by its byte length. For each group a set of
//! 256-entry tables is built, one table per byte position of the literal:
//! `tables[j][b]` is a 64-bit mask whose `k`-th bit is set when the group's
//! `k`-th literal has byte `b` at position `j`. A scan walks the input with one
//! sliding window per group; a position is a literal hit (for the group) when
//! every byte position of the window matches the corresponding table for the
//! window's byte:
//!
//! ```text
//! hits = AND over j of tables[j][window_byte(j)]
//! ```
//!
//! The result is exact (no false positives, no false negatives) and word-
//! parallel across the literals in a group. It is a pure-Rust u64 bit-parallel
//! implementation with no FFI; the scalar Aho-Corasick path (`aho.rs`) is a
//! separate reference executor over the same literal set.
//!
//! A group renumbers its own literals from zero (the bit index), so it also
//! records the global literal id of each member; a hit reports
//! `ids[bit]`, not the bit itself.

/// The maximum number of literals one length group can hold (one per bit).
const GROUP_CAPACITY: usize = 64;

/// One length group's tables and member ids.
#[derive(Clone)]
struct Group {
  /// The literal length this group scans.
  len: usize,
  /// The global literal id of each member, indexed by bit position.
  ids: Vec<usize>,
  /// One 256-entry table per byte position of the literal.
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

  /// Adds literal `lit` (global id `id`) as this group's next member.
  fn push(&mut self, id: usize, lit: &[u8]) {
    debug_assert_eq!(lit.len(), self.len);
    let bit = 1u64 << self.ids.len();
    for (j, &b) in lit.iter().enumerate() {
      self.tables[j][b as usize] |= bit;
    }
    self.ids.push(id);
  }
}

/// The compiled multi-literal filter, split into length groups.
#[derive(Clone)]
pub(crate) struct Teddy {
  groups: Vec<Group>,
  /// OR of every group's first-byte table: a position whose byte is not in
  /// this mask cannot start any literal, so it is skipped without touching the
  /// groups. `0` everywhere when the filter holds no literal.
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
  /// Builds the filter over `literals` (already de-duplicated and normalized).
  ///
  /// Returns an empty filter when there is no literal. Literals are bucketed
  /// by length; a length with more than `GROUP_CAPACITY` literals is split
  /// across several groups (each holding a distinct set of literals), which
  /// preserves exactness because every literal still appears in exactly one
  /// table set and its global id is carried by its group.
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

  /// Scans `data`, invoking `on_hit(global_lit_id, start)` once per literal
  /// occurrence (overlapping occurrences all reported).
  ///
  /// `on_hit` may return `false` to stop the scan early.
  pub(crate) fn scan(&self, data: &str, mut on_hit: impl FnMut(usize, usize) -> bool) -> bool {
    let bytes = data.as_bytes();
    let n = bytes.len();
    for i in 0..n {
      // Quick-check: skip positions that no group's literal can start at
      // (the common case), so the cost tracks the number of matches rather
      // than the input length times the number of groups.
      if self.first_byte[bytes[i] as usize] == 0 {
        continue;
      }
      for group in &self.groups {
        if i + group.len > n {
          continue;
        }
        // Start from this group's first-byte table (non-zero only when some
        // group literal has that byte at position 0).
        let mut mask: u64 = group.tables[0][bytes[i] as usize];
        if mask == 0 {
          continue;
        }
        for j in 1..group.len {
          mask &= group.tables[j][bytes[i + j] as usize];
          // Short-circuit: once no group literal can match at this position
          // the remaining byte positions cannot revive it, so stop early.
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
    t.scan(data, |id, start| {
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
    // Mixed lengths so the group id mapping is exercised (a group's bit is not
    // the global id).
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
    // Force a length group beyond 64 literals to exercise the split path.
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
