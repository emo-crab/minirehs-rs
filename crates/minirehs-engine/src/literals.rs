use regex_syntax::hir::{Class, Hir, HirKind};

/// Extracts the required literals of `hir` (OR semantics): any match of the
/// pattern contains at least one of the returned literals.
///
/// The extraction is conservative and correct-first:
/// - a literal node yields its bytes (when at least `min_len` long);
/// - a character class yields the single code point it can match, if exactly
///   one (when at least `min_len` long);
/// - a concatenation yields the literals of every element (a match contains
///   all of them, so any of them is required);
/// - an alternation yields its branches' literals only when every branch
///   supplies at least one (otherwise the alternation has no required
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
      let mut all = true;
      let mut branch_lits: Vec<Vec<Vec<u8>>> = Vec::with_capacity(subs.len());
      for sub in subs {
        let mut branch: Vec<Vec<u8>> = Vec::new();
        collect(sub, min_len, &mut branch);
        if branch.is_empty() {
          all = false;
        }
        branch_lits.push(branch);
      }
      if all {
        for branch in branch_lits {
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

/// Keeps only pure-ASCII literals and ASCII-lower-cases them, for use in a
/// case-insensitive group's prefilter.
///
/// A non-ASCII literal is dropped (the pattern degrades to always-on for the
/// prefilter): its case folds differ by bytes, so an ASCII-lower-cased scan
/// could miss them. ASCII literals match under ASCII-lower-casing of the
/// data exactly as the case-folded matcher does.
pub(crate) fn ascii_safe_literals(literals: &[Vec<u8>]) -> Vec<Vec<u8>> {
  let mut out = Vec::with_capacity(literals.len());
  for lit in literals {
    if lit.iter().any(|&b| b >= 0x80) {
      continue;
    }
    let mut lowered = lit.clone();
    for b in lowered.iter_mut() {
      *b = b.to_ascii_lowercase();
    }
    out.push(lowered);
  }
  out
}

/// ASCII-lower-cases `data` (non-ASCII code points pass through unchanged).
///
/// Length-preserving, so byte offsets stay valid against the original data.
/// Built by code point so the result is always valid UTF-8.
pub(crate) fn ascii_lower_of(data: &str) -> String {
  let mut out = String::with_capacity(data.len());
  for c in data.chars() {
    if c.is_ascii_uppercase() {
      out.push(c.to_ascii_lowercase());
    } else {
      out.push(c);
    }
  }
  out
}
