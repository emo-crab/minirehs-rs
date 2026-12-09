use regex_syntax::hir::{Class, Hir, HirKind};

use crate::width::{MAX_WINDOW_WIDTH, can_match_empty, has_assertion, max_width};

/// The neighborhood-window bounds of one pattern: `head` is the maximum
/// number of bytes a match start can sit to the left of a required-literal
/// end, and `tail` the maximum a match end can sit to its right.
///
/// Both are conservative over-approximations, so verifying inside the window
/// never misses a match (no false negatives).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LitWindow {
  pub head: usize,
  pub tail: usize,
}

/// Computes the neighborhood-window bounds for `hir`, or `None` when the
/// pattern cannot be safely windowed.
///
/// A pattern is windowable when it is bounded-width, has no zero-width
/// assertion (which would misbehave at the window edges) and cannot match
/// the empty string. The bounds are the maximum over every literal-like node
/// (a superset of the required literals, so conservative): for a literal at
/// the end of a match `e`, every match containing it lies in `[e - head,
/// e + tail]`.
pub(crate) fn compute_window(hir: &Hir) -> Option<LitWindow> {
  if has_assertion(hir) || can_match_empty(hir) {
    return None;
  }
  let width = max_width(hir)?;
  if width == 0 || width > MAX_WINDOW_WIDTH {
    return None;
  }
  let acc = WindowAcc {
    head: 0,
    tail: 0,
    head_bounded: true,
    tail_bounded: true,
    seen: false,
  };
  let acc = walk(hir, 0, true, 0, true, acc);
  if !acc.seen || !acc.head_bounded || !acc.tail_bounded {
    return None;
  }
  Some(LitWindow {
    head: acc.head,
    tail: acc.tail,
  })
}

/// The accumulator of literal-like node bounds found during the walk.
#[derive(Clone, Copy)]
struct WindowAcc {
  head: usize,
  tail: usize,
  head_bounded: bool,
  tail_bounded: bool,
  seen: bool,
}

/// Walks the HIR, threading the inherited context widths: `pre`/`pre_bounded`
/// is the maximum width (and boundedness) from the match start to this node's
/// start, and `suf`/`suf_bounded` the mirror toward the match end.
fn walk(
  node: &Hir,
  pre: usize,
  pre_bounded: bool,
  suf: usize,
  suf_bounded: bool,
  acc: WindowAcc,
) -> WindowAcc {
  match node.kind() {
    HirKind::Literal(lit) => record(lit.0.len(), pre, pre_bounded, suf, suf_bounded, acc),
    HirKind::Class(class) => {
      if let Some(len) = single_class_len(class) {
        record(len, pre, pre_bounded, suf, suf_bounded, acc)
      } else {
        acc
      }
    }
    HirKind::Capture(capture) => walk(&capture.sub, pre, pre_bounded, suf, suf_bounded, acc),
    HirKind::Concat(subs) => {
      let mut acc = acc;
      for (i, sub) in subs.iter().enumerate() {
        let (lw, lb) = sum_width(&subs[..i]);
        let (rw, rb) = sum_width(&subs[i + 1..]);
        acc = walk(
          sub,
          pre.saturating_add(lw),
          pre_bounded && lb,
          suf.saturating_add(rw),
          suf_bounded && rb,
          acc,
        );
      }
      acc
    }
    HirKind::Alternation(subs) => {
      let mut acc = acc;
      for sub in subs {
        // A match takes exactly one branch; the outer context is shared.
        acc = walk(sub, pre, pre_bounded, suf, suf_bounded, acc);
      }
      acc
    }
    // A repetition (star/plus/bounded) wraps its sub any number of times, so
    // the context on both sides of a nested literal is unbounded.
    HirKind::Repetition(rep) => walk(&rep.sub, pre, false, suf, false, acc),
    _ => acc,
  }
}

/// Records one literal-like node's bounds into the accumulator.
fn record(
  len: usize,
  pre: usize,
  pre_bounded: bool,
  suf: usize,
  suf_bounded: bool,
  mut acc: WindowAcc,
) -> WindowAcc {
  acc.seen = true;
  if pre_bounded {
    acc.head = acc.head.max(pre.saturating_add(len));
  } else {
    acc.head_bounded = false;
  }
  if suf_bounded {
    acc.tail = acc.tail.max(suf);
  } else {
    acc.tail_bounded = false;
  }
  acc
}

/// The maximum byte width of `subs` and whether it is bounded.
fn sum_width(subs: &[Hir]) -> (usize, bool) {
  let mut total = 0usize;
  for sub in subs {
    match max_width(sub) {
      Some(w) => total = total.saturating_add(w),
      None => return (0, false),
    }
  }
  (total, true)
}

/// The byte length of a class that matches exactly one code point.
fn single_class_len(class: &Class) -> Option<usize> {
  let unicode = match class {
    Class::Unicode(c) => c,
    Class::Bytes(_) => return None,
  };
  let ranges = unicode.ranges();
  let [range] = ranges else {
    return None;
  };
  let lo = u32::from(range.start());
  if lo != u32::from(range.end()) {
    return None;
  }
  char::from_u32(lo).map(|c| c.len_utf8())
}
