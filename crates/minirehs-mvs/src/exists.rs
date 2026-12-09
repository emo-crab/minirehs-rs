use crate::nfa::Nfa;
use crate::nfa_alphabet::sym_index;

/// `nfa` 是否在 `data` 中任意位置匹配（存在性语义）。
///
/// 扫描逐 rune 解码 `data`（非法字节解码为替换字符，与 `regex` crate
/// 的字节解码器一致），把每个 rune 映射到 NFA 的压缩符号并推进位并行
/// 状态：
///
/// ```text
/// cand   = first（锚定且不在偏移零处时为空）
///          对每个活跃位置 p 取 union follow[p]
/// active = cand & reach[sym]
/// hit    <=> active & last_any != 0，或（require_end 且在输入末尾）
///            active & last_end != 0
/// ```
///
/// 锚定扫描在活跃集变空时立即中止：偏移零处之后不会再注入新的起点，
/// 因此不可能再有命中。
pub(crate) fn exists(nfa: &Nfa, data: &str) -> bool {
  if nfa.first_is_zero() {
    return false;
  }
  let n = data.len();
  if n == 0 {
    // 没有可消费的 rune；非空语言不可能匹配。
    return false;
  }
  let nword = nfa.nword;
  let mut prev = vec![0u64; nword];
  let mut cand = vec![0u64; nword];
  let mut active = vec![0u64; nword];
  let mut i = 0usize;
  while i < n {
    let at_start = i == 0;
    let (sym, step) = decode_symbol(nfa, data, i);
    i += step;
    cand.fill(0);
    if !nfa.anchored_start || at_start {
      cand.clone_from(&nfa.first);
    }
    for (word, &pw0) in prev.iter().enumerate() {
      let mut pw = pw0;
      while pw != 0 {
        let p = (word << 6) + pw.trailing_zeros() as usize;
        pw &= pw - 1;
        let follow = &nfa.follow[p];
        for (slot, &follow_word) in cand.iter_mut().zip(follow) {
          *slot |= follow_word;
        }
      }
    }
    let reach = &nfa.reach[sym];
    let mut any_active = 0u64;
    for (word, slot) in active.iter_mut().enumerate() {
      let v = cand[word] & reach[word];
      *slot = v;
      any_active |= v;
      if v & nfa.last_any[word] != 0 {
        return true;
      }
    }
    if nfa.require_end && i == n {
      for (word, &v) in active.iter().enumerate() {
        if v & nfa.last_end[word] != 0 {
          return true;
        }
      }
    }
    if any_active == 0 && nfa.anchored_start {
      return false;
    }
    prev.copy_from_slice(&active);
  }
  false
}

/// 解码字节偏移 `offset` 处的 rune 并映射为 NFA 符号。
///
/// 返回符号 id 与消费的字节数。非法 UTF-8 字节解码为替换字符（一个
/// 字节），与 `regex` crate 的字节解码器一致。
fn decode_symbol(nfa: &Nfa, data: &str, offset: usize) -> (usize, usize) {
  let b = data.as_bytes()[offset];
  if b < 0x80 {
    (nfa.ascii_sym[b as usize] as usize, 1)
  } else {
    let (rune, size) = decode_rune_at(data, offset);
    (sym_index(&nfa.cuts, rune as u32), size)
  }
}

/// 非法 UTF-8 序列的替换字符。
const RUNE_ERROR: char = '\u{FFFD}';

/// 解码字节 `offset` 处的下一个 rune，非法字节记为 `RUNE_ERROR`。
///
/// `data` 恒为合法 UTF-8（`&str`）；`RUNE_ERROR` 分支是防御性保留，
/// 与 `regex` crate 的字节解码器一致。
fn decode_rune_at(data: &str, offset: usize) -> (char, usize) {
  let rest = &data.as_bytes()[offset..];
  let b0 = rest[0];
  if b0 < 0x80 {
    return (b0 as char, 1);
  }
  let width = utf8_width(rest).min(rest.len());
  match std::str::from_utf8(&rest[..width]) {
    Ok(text) => {
      let c = text.chars().next().unwrap_or(RUNE_ERROR);
      (c, c.len_utf8())
    }
    Err(_) => (RUNE_ERROR, 1),
  }
}

/// 以 `b0` 开头的 UTF-8 序列的预期字节宽度。
fn utf8_width(bytes: &[u8]) -> usize {
  let b0 = bytes[0];
  if b0 & 0xE0 == 0xC0 {
    2
  } else if b0 & 0xF0 == 0xE0 {
    3
  } else if b0 & 0xF8 == 0xF0 {
    4
  } else {
    1
  }
}

impl Nfa {
  /// NFA 是否没有起点（纯断言；永不匹配）。
  pub(crate) fn first_is_zero(&self) -> bool {
    self.first.iter().all(|&word| word == 0)
  }
}
