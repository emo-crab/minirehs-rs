/// The compressed-alphabet tables derived from the per-position classes.
pub(crate) struct Alphabet {
  pub(crate) cuts: Vec<u32>,
  pub(crate) ascii_sym: [u32; 128],
  pub(crate) reach: Vec<Vec<u64>>,
}

/// The upper alphabet bound: one past the largest unicode scalar value.
const MAX_CODE_POINT: u32 = 0x10_FFFF;

/// Partitions the rune space into symbols at every class boundary, then
/// builds the `reach` position set for each symbol.
///
/// Symbol `i` covers `[cuts[i], cuts[i + 1])`; two runes sharing a symbol are
/// indistinguishable to the automaton, so one `active & reach[sym]` per input
/// rune suffices. `ascii_sym` is a direct lookup for `rune < 128`.
pub(crate) fn build_alphabet(pos_class: &[Vec<(u32, u32)>], nword: usize) -> Alphabet {
  let mut cuts: Vec<u32> = vec![0, MAX_CODE_POINT + 1];
  for cls in pos_class {
    for &(lo, hi) in cls {
      cuts.push(lo);
      cuts.push(hi + 1);
    }
  }
  cuts.sort_unstable();
  cuts.dedup();
  let mut reach = vec![vec![0u64; nword]; cuts.len() - 1];
  for (p, cls) in pos_class.iter().enumerate() {
    for &(lo, hi) in cls {
      let s0 = sym_index(&cuts, lo);
      let s1 = sym_index(&cuts, hi);
      let bit = 1u64 << (p & 63);
      for row in reach[s0..=s1].iter_mut() {
        row[p >> 6] |= bit;
      }
    }
  }
  let mut ascii_sym = [0u32; 128];
  for (b, slot) in ascii_sym.iter_mut().enumerate() {
    *slot = sym_index(&cuts, b as u32) as u32;
  }
  Alphabet {
    cuts,
    ascii_sym,
    reach,
  }
}

/// The id of the symbol interval containing code point `rune`.
///
/// Returns the last symbol for code points at or beyond the upper bound.
pub(crate) fn sym_index(cuts: &[u32], rune: u32) -> usize {
  let upper = cuts.partition_point(|&c| c <= rune).saturating_sub(1);
  upper.min(cuts.len() - 2)
}

/// Sets bit `p` for every position in `positions`.
pub(crate) fn positions_to_bits(positions: &[u32], nword: usize) -> Vec<u64> {
  let mut bits = vec![0u64; nword];
  for &p in positions {
    let p = p as usize;
    bits[p >> 6] |= 1u64 << (p & 63);
  }
  bits
}
