use regex_syntax::hir::{Class, Hir, HirKind};

/// Extracts the required literals of `hir` (OR semantics): any match of the
/// pattern contains at least one of the returned literals.
///
/// The extraction is conservative and correct-first:
/// - a literal node yields its bytes (when at least `min_len` long);
/// - a character class yields the only element it can match, if it is a
///   single code point (when at least `min_len` long);
/// - a concatenation yields the literals of each element (every match
///   contains all of them, so any subset is "required");
/// - an alternation yields the literals of its branches only when every
///   branch has at least one (otherwise the alternation has no required
///   literal);
/// - a repetition with `min >= 1` yields its sub's literals; `min == 0`
///   yields none;
/// - captures pass through; anything else (assertions, empty, `*`/`?`)
///   contributes nothing.
///
/// A pattern whose result is empty is always-on: it is verified on every
/// scan instead of being prefiltered.
pub(crate) fn required_literals(hir: &Hir, min_len: usize) -> Vec<Vec<u8>> {
  let mut out: Vec<Vec<u8>> = Vec::new();
  collect(hir, min_len, &mut out);
  out
}

/// Recursive collection of required literals into `out` (duplicates allowed;
/// the prefilter de-dupes them at build time).
fn collect(node: &Hir, min_len: usize, out: &mut Vec<Vec<u8>>) {
  match node.kind() {
    HirKind::Literal(lit) => push_if_long(lit.0.as_ref(), min_len, out),
    HirKind::Class(class) => {
      if let Some(single) = single_class_literal(class) {
        push_if_long(&single, min_len, out);
      }
    }
    HirKind::Empty | HirKind::Look(_) => {}
    HirKind::Capture(capture) => collect(&capture.sub, min_len, out),
    HirKind::Concat(subs) => {
      for sub in subs {
        collect(sub, min_len, out);
      }
    }
    HirKind::Alternation(subs) => {
      // Every branch must supply at least one literal for the alternation to
      // have a required literal.
      let mut per_branch: Vec<Vec<Vec<u8>>> = Vec::with_capacity(subs.len());
      let mut all = true;
      for sub in subs {
        let mut branch: Vec<Vec<u8>> = Vec::new();
        collect(sub, min_len, &mut branch);
        if branch.is_empty() {
          all = false;
        }
        per_branch.push(branch);
      }
      if all {
        for branch in per_branch {
          for lit in branch {
            out.push(lit);
          }
        }
      }
    }
    HirKind::Repetition(rep) => {
      if rep.min >= 1 {
        collect(&rep.sub, min_len, out);
      }
    }
  }
}

/// The single code point a class matches, if it is exactly one; `None` when
/// the class matches zero or more than one code point.
fn single_class_literal(class: &Class) -> Option<Vec<u8>> {
  let unicode = match class {
    Class::Unicode(c) => c,
    Class::Bytes(_) => return None,
  };
  let ranges = unicode.ranges();
  let [range] = ranges else {
    return None;
  };
  let lo = u32::from(range.start());
  let hi = u32::from(range.end());
  if lo != hi {
    return None;
  }
  let c = char::from_u32(lo)?;
  let mut buf = [0u8; 4];
  Some(c.encode_utf8(&mut buf).as_bytes().to_vec())
}

/// Pushes `lit` into `out` when it is at least `min_len` bytes long.
fn push_if_long(lit: &[u8], min_len: usize, out: &mut Vec<Vec<u8>>) {
  if lit.len() >= min_len {
    out.push(lit.to_vec());
  }
}
