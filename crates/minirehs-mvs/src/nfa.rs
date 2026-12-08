use regex_syntax::hir::{Hir, HirKind};

use crate::nfa_alphabet::{build_alphabet, positions_to_bits};
use crate::nfa_build::Builder;
use crate::pattern::{is_end_text_look, is_start_text_look};

/// A Glushkov (position) automaton of one pattern, compiled to bit-parallel
/// form over a compressed rune alphabet.
///
/// The automaton recognizes exactly the language of its HIR (for the
/// constructs it supports): one input rune advances the whole set of active
/// positions with a handful of 64-bit word operations using `first`,
/// `follow` and `reach`. Text anchors are stripped from the tree and kept as
/// `anchored_start`/`require_end` so the existence scan honors `^`/`$`/`\A`/
/// `\z` without widening the alphabet.
pub(crate) struct Nfa {
  /// Number of 64-bit words in every bitset row.
  pub nword: usize,
  /// Positions that start a match (injected at every rune, or only at offset
  /// zero when `anchored_start`).
  pub first: Vec<u64>,
  /// Positions that accept a match at any end position.
  pub last_any: Vec<u64>,
  /// Positions that accept only at the end of the input (`$`/`\z`).
  pub last_end: Vec<u64>,
  /// Successor set of every position (row `p`).
  pub follow: Vec<Vec<u64>>,
  /// Sorted alphabet cut points; symbol `i` covers `[cuts[i], cuts[i + 1])`.
  pub cuts: Vec<u32>,
  /// Symbol id of each ASCII byte (fast path for `rune < 128`).
  pub ascii_sym: [u32; 128],
  /// `reach[sym]`: positions that accept that symbol.
  pub reach: Vec<Vec<u64>>,
  /// Whether the pattern is anchored at the start of the input.
  pub anchored_start: bool,
  /// Whether the pattern requires a match to end at the input end.
  pub require_end: bool,
}

/// The core of a pattern after top-level text anchors were stripped.
enum Core<'a> {
  /// A single HIR node.
  Node(&'a Hir),
  /// A slice of concatenation sub-expressions.
  Concat(&'a [Hir]),
  /// The empty core (e.g. `^$`).
  Empty,
}

/// Compiles `root` into a bit-parallel NFA.
///
/// Returns `None` when the pattern is not expressible as a lean NFA (empty
/// class, non-top-level zero-width assertion, byte-oriented class, or more
/// than `max_positions` positions); the caller then degrades the pattern to
/// the shared per-pattern matcher.
pub(crate) fn build(root: &Hir, max_positions: usize) -> Option<Nfa> {
  let (anchored_start, require_end, core) = strip_anchors(root);
  let mut builder = Builder::new(max_positions);
  let (nullable, first, last) = match core {
    Core::Node(node) => builder.visit(node)?,
    Core::Concat(subs) => builder.visit_concat(subs)?,
    Core::Empty => (true, Vec::new(), Vec::new()),
  };
  // A nullable root (matches the empty string) or an empty `first` set (pure
  // assertion) is delegated to the fallback matcher to keep the existence
  // boundary semantics unambiguous.
  if nullable || first.is_empty() {
    return None;
  }
  let nword = builder.pos_class().len().div_ceil(64);
  let follow = builder
    .follow_rows()
    .iter()
    .map(|positions| positions_to_bits(positions, nword))
    .collect::<Vec<_>>();
  let last_bits = positions_to_bits(&last, nword);
  let (last_any, last_end) = if require_end {
    (vec![0u64; nword], last_bits)
  } else {
    (last_bits, vec![0u64; nword])
  };
  let alphabet = build_alphabet(builder.pos_class(), nword);
  Some(Nfa {
    nword,
    first: positions_to_bits(&first, nword),
    last_any,
    last_end,
    follow,
    cuts: alphabet.cuts,
    ascii_sym: alphabet.ascii_sym,
    reach: alphabet.reach,
    anchored_start,
    require_end,
  })
}

/// Strips a leading start anchor and a trailing end anchor from a top-level
/// concatenation, returning their flags and the remaining core.
fn strip_anchors(root: &Hir) -> (bool, bool, Core<'_>) {
  let subs = match root.kind() {
    HirKind::Concat(subs) if subs.len() >= 2 => subs,
    _ => return (false, false, Core::Node(root)),
  };
  let mut anchored_start = false;
  let mut require_end = false;
  let mut lo = 0usize;
  let mut hi = subs.len();
  if is_start_text_look(&subs[0]) {
    anchored_start = true;
    lo = 1;
  }
  if is_end_text_look(&subs[hi - 1]) {
    require_end = true;
    hi -= 1;
  }
  if !anchored_start && !require_end {
    return (false, false, Core::Node(root));
  }
  if lo == hi {
    (anchored_start, require_end, Core::Empty)
  } else if hi - lo == 1 {
    (anchored_start, require_end, Core::Node(&subs[lo]))
  } else {
    (anchored_start, require_end, Core::Concat(&subs[lo..hi]))
  }
}
