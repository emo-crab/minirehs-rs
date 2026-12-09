use regex_syntax::hir::{Hir, HirKind};

/// The neighborhood-window width cap (bytes); a pattern whose bounded width
/// exceeds it degrades to full-segment verification.
pub(crate) const MAX_WINDOW_WIDTH: usize = 1 << 20;

/// The one-based maximum byte width of a match of `node`, or `None` when the
/// width is unbounded (an unbounded repetition, an alternation with an
/// unbounded branch, or a repetition whose bound cannot be computed).
///
/// The bound is deliberately conservative (every character counts at most 4
/// bytes, the longest UTF-8 sequence), so it only over-approximates the
/// verification window, never under-approximates it.
pub(crate) fn max_width(node: &Hir) -> Option<usize> {
  match node.kind() {
    HirKind::Literal(lit) => Some(lit.0.len()),
    HirKind::Class(class) => Some(if class.is_empty() { 0 } else { 4 }),
    HirKind::Empty | HirKind::Look(_) => Some(0),
    HirKind::Capture(capture) => max_width(&capture.sub),
    HirKind::Concat(subs) => {
      let mut total = 0usize;
      for sub in subs {
        total = total.checked_add(max_width(sub)?)?;
      }
      Some(total)
    }
    HirKind::Alternation(subs) => {
      let mut widest = 0usize;
      for sub in subs {
        widest = widest.max(max_width(sub)?);
      }
      Some(widest)
    }
    HirKind::Repetition(rep) => {
      let sub = max_width(&rep.sub)?;
      let max = rep.max? as usize;
      max.checked_sub(1).and_then(|k| sub.checked_mul(k + 1))
    }
  }
}

/// Whether `node` (anywhere in the tree) contains a zero-width assertion:
/// text anchors (`\A`/`\z`/`^`/`$`), line anchors, or word boundaries.
///
/// Such an assertion depends on the surrounding text, so the pattern cannot
/// be verified inside a bounded window: at the window edges the engine
/// misclassifies "start of substring" as a boundary/anchor, and a match whose
/// required literal ends exactly on the edge can be missed.
pub(crate) fn has_assertion(node: &Hir) -> bool {
  match node.kind() {
    HirKind::Look(_) => true,
    HirKind::Capture(capture) => has_assertion(&capture.sub),
    HirKind::Concat(subs) => subs.iter().any(has_assertion),
    HirKind::Alternation(subs) => subs.iter().any(has_assertion),
    HirKind::Repetition(rep) => has_assertion(&rep.sub),
    _ => false,
  }
}

/// Whether `node` can match the empty string.
///
/// Used as an explicit safety net in the window gate: a pattern that carries
/// a required literal cannot match empty (a match would have to contain the
/// non-empty literal), so this returns `false` for every windowed pattern;
/// it guards the invariant should literal extraction ever change.
pub(crate) fn can_match_empty(node: &Hir) -> bool {
  match node.kind() {
    HirKind::Empty | HirKind::Look(_) => true,
    HirKind::Literal(_) => false,
    HirKind::Class(class) => class.is_empty(),
    HirKind::Capture(capture) => can_match_empty(&capture.sub),
    HirKind::Concat(subs) => subs.iter().all(can_match_empty),
    HirKind::Alternation(subs) => subs.iter().any(can_match_empty),
    HirKind::Repetition(rep) => rep.min == 0,
  }
}
