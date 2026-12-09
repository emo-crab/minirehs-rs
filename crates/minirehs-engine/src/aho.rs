use aho_corasick::AhoCorasick;

/// The scalar Aho-Corasick reference executor (backend tier 3).
///
/// It scans the same literal set as the Teddy path (`teddy.rs`) with the
/// `aho-corasick` automaton. It serves two roles: the portable scalar
/// fallback, and the independent reference against which the Teddy path is
/// cross-checked (both must report the same `(literal, start)` occurrences
/// for the same input). It reports every overlapping occurrence, so the
/// candidate set it feeds is never a subset of the Teddy path's.
pub(crate) struct ScalarAc {
  ac: AhoCorasick,
  count: usize,
}

impl ScalarAc {
  /// Builds the automaton over `literals` (already de-duplicated and
  /// normalized). Empty when there is no literal.
  pub(crate) fn build(literals: &[Vec<u8>]) -> Option<Self> {
    if literals.is_empty() {
      return None;
    }
    let ac = AhoCorasick::builder().build(literals).ok()?;
    let count = ac.patterns_len();
    Some(Self { ac, count })
  }

  /// Scans `data`, invoking `on_hit(lit_id, start)` once per literal
  /// occurrence (overlapping occurrences all reported).
  ///
  /// `on_hit` may return `false` to stop the scan early.
  pub(crate) fn scan(&self, data: &str, mut on_hit: impl FnMut(usize, usize) -> bool) -> bool {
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
    ac.scan(data, |id, start| {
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
