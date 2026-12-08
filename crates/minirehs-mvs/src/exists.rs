use crate::nfa::Nfa;
use crate::nfa_alphabet::sym_index;

/// Whether `nfa` matches anywhere in `data` (existence semantics).
///
/// The scan decodes `data` rune by rune (invalid bytes decode as the
/// replacement rune, exactly like the `regex` crate's byte decoder), maps
/// each rune to the NFA's compressed symbol and advances the bit-parallel
/// state:
///
/// ```text
/// cand   = first (or empty when anchored and not at offset zero)
///          union follow[p] for every active position p
/// active = cand & reach[sym]
/// hit    <=> active & last_any != 0, or (require_end and at input end)
///            active & last_end != 0
/// ```
///
/// An anchored scan bails out as soon as the active set empties: no new
/// start can be injected after offset zero, so no hit can follow.
pub(crate) fn exists(nfa: &Nfa, data: &str) -> bool {
  if nfa.first_is_zero() {
    return false;
  }
  let n = data.len();
  if n == 0 {
    // No rune to consume; a non-empty language cannot match.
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

/// Decodes the rune at byte offset `offset` and maps it to the NFA symbol.
///
/// Returns the symbol id and the number of bytes consumed. Invalid UTF-8
/// bytes decode as the replacement rune (one byte), mirroring the `regex`
/// crate's byte-oriented decoder.
fn decode_symbol(nfa: &Nfa, data: &str, offset: usize) -> (usize, usize) {
  let b = data.as_bytes()[offset];
  if b < 0x80 {
    (nfa.ascii_sym[b as usize] as usize, 1)
  } else {
    let (rune, size) = decode_rune_at(data, offset);
    (sym_index(&nfa.cuts, rune as u32), size)
  }
}

/// The replacement rune for invalid UTF-8 sequences.
const RUNE_ERROR: char = '\u{FFFD}';

/// Decodes the next rune at byte `offset`, invalid bytes as `RUNE_ERROR`.
///
/// `data` is always valid UTF-8 (a `&str`); the `RUNE_ERROR` branch is kept
/// defensive and mirrors the `regex` crate's byte decoder.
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

/// The expected byte width of the UTF-8 sequence starting with `b0`.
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
  /// Whether the NFA has no start position (pure assertion; never matches).
  pub(crate) fn first_is_zero(&self) -> bool {
    self.first.iter().all(|&word| word == 0)
  }
}
