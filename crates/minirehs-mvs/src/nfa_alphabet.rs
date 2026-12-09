/// 由逐位置字符类推导出的压缩字母表表族。
pub(crate) struct Alphabet {
  pub(crate) cuts: Vec<u32>,
  pub(crate) ascii_sym: [u32; 128],
  pub(crate) reach: Vec<Vec<u64>>,
}

/// 字母表上界：最大 unicode 标量值加一。
const MAX_CODE_POINT: u32 = 0x10_FFFF;

/// 在每个类边界处把 rune 空间划分为符号，然后为每个符号构建
/// `reach` 位置集合。
///
/// 符号 `i` 覆盖 `[cuts[i], cuts[i + 1])`；共享同一符号的两个 rune
/// 在自动机看来不可区分，因此每个输入 rune 只需一次
/// `active & reach[sym]`。`ascii_sym` 是 `rune < 128` 的直接查表。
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

/// 包含码点 `rune` 的符号区间 id。
///
/// 达到或超过上界的码点返回最后一个符号。
pub(crate) fn sym_index(cuts: &[u32], rune: u32) -> usize {
  let upper = cuts.partition_point(|&c| c <= rune).saturating_sub(1);
  upper.min(cuts.len() - 2)
}

/// 为 `positions` 中每个位置置位 `p`。
pub(crate) fn positions_to_bits(positions: &[u32], nword: usize) -> Vec<u64> {
  let mut bits = vec![0u64; nword];
  for &p in positions {
    let p = p as usize;
    bits[p >> 6] |= 1u64 << (p & 63);
  }
  bits
}
