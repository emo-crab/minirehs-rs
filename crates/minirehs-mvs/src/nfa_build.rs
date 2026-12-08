use regex_syntax::hir::Repetition;
use regex_syntax::hir::{Class, Hir, HirKind};

/// The Glushkov construction over a HIR tree.
///
/// `visit` returns `(nullable, first positions, tail positions)` for the node
/// it is called on, allocating one position per consuming leaf (a class or
/// each literal byte).
pub(crate) struct Builder {
  /// Character class (sorted rune-range list) of every position.
  pos_class: Vec<Vec<(u32, u32)>>,
  /// Successor positions of every position (duplicates allowed; bit-set
  /// construction dedupes them).
  follow: Vec<Vec<u32>>,
  /// Position cap; exceeding it degrades the pattern.
  max_positions: usize,
}

impl Builder {
  pub(crate) fn new(max_positions: usize) -> Self {
    Self {
      pos_class: Vec::new(),
      follow: Vec::new(),
      max_positions,
    }
  }

  /// The character class of every position allocated so far.
  pub(crate) fn pos_class(&self) -> &Vec<Vec<(u32, u32)>> {
    &self.pos_class
  }

  /// The successor-position list of every position allocated so far.
  pub(crate) fn follow_rows(&self) -> &Vec<Vec<u32>> {
    &self.follow
  }

  fn new_position(&mut self, class: &[(u32, u32)]) -> Option<u32> {
    if self.pos_class.len() >= self.max_positions {
      return None;
    }
    let p = self.pos_class.len() as u32;
    self.pos_class.push(class.to_vec());
    self.follow.push(Vec::new());
    Some(p)
  }

  /// Appends the follow edges from `from` to every position in `to`.
  fn add_follow(&mut self, from: u32, to: &[u32]) {
    self.follow[from as usize].extend_from_slice(to);
  }

  /// Builds the position automaton of `node`.
  pub(crate) fn visit(&mut self, node: &Hir) -> Option<(bool, Vec<u32>, Vec<u32>)> {
    match node.kind() {
      HirKind::Empty => Some((true, Vec::new(), Vec::new())),
      HirKind::Literal(literal) => {
        // A multi-byte literal is a chain of singletons: only the first byte
        // starts a match, only the last ends one, and each byte follows the
        // previous.
        let bytes = literal.0.as_ref();
        let mut first = Vec::new();
        let mut last = Vec::new();
        let mut prev: Option<u32> = None;
        for &b in bytes {
          let p = self.new_position(&[(b as u32, b as u32)])?;
          match prev {
            Some(pp) => self.add_follow(pp, &[p]),
            None => first.push(p),
          }
          prev = Some(p);
        }
        if let Some(p) = prev {
          last.push(p);
        }
        Some((false, first, last))
      }
      HirKind::Class(class) => {
        let ranges = class_ranges(class)?;
        let p = self.new_position(&ranges)?;
        Some((false, vec![p], vec![p]))
      }
      // Any zero-width assertion not at the top level is unsupported.
      HirKind::Look(_) => None,
      HirKind::Capture(capture) => self.visit(&capture.sub),
      HirKind::Concat(subs) => self.visit_concat(subs),
      HirKind::Alternation(subs) => {
        let mut first = Vec::new();
        let mut last = Vec::new();
        let mut nullable = false;
        for sub in subs {
          let (sn, sf, sl) = self.visit(sub)?;
          first.extend(sf);
          last.extend(sl);
          nullable |= sn;
        }
        Some((nullable, first, last))
      }
      HirKind::Repetition(rep) => self.visit_repetition(rep),
    }
  }

  /// Concatenates `subs`, wiring follow edges between the tail of each
  /// element and the first set of the next.
  pub(crate) fn visit_concat(&mut self, subs: &[Hir]) -> Option<(bool, Vec<u32>, Vec<u32>)> {
    let mut first = Vec::new();
    let mut tail = Vec::new();
    let mut nullable_prefix = true;
    let mut all_nullable = true;
    for sub in subs {
      let (sn, sf, sl) = self.visit(sub)?;
      for &p in &tail {
        self.add_follow(p, &sf);
      }
      if nullable_prefix {
        first.extend(sf);
        if !sn {
          nullable_prefix = false;
        }
      }
      if sn {
        tail.extend(sl);
      } else {
        tail = sl;
      }
      all_nullable &= sn;
    }
    Some((all_nullable, first, tail))
  }

  /// Expands `x{min,max}` (or `x{min,}` when `max` is `None`) by inlining
  /// mandatory and optional copies of the base, then adds the star's loop
  /// edge for the unbounded case.
  fn visit_repetition(&mut self, rep: &Repetition) -> Option<(bool, Vec<u32>, Vec<u32>)> {
    let count = count_positions(&rep.sub).max(1);
    if let Some(max) = rep.max {
      if max.saturating_mul(count as u32) > self.max_positions as u32 {
        return None;
      }
      if rep.min > max {
        // `x{5,2}` matches nothing; degrade to the fallback matcher.
        return None;
      }
      // `x{min,max}`: `max` inlined copies, the first `min` of them mandatory.
      // Only copies with a nullable prefix contribute to `first`; the tail is
      // extended by nullable copies and replaced by non-nullable ones, exactly
      // as in `visit_concat`.
      let mandatory = rep.min as usize;
      let total = max as usize;
      let mut first = Vec::new();
      let mut tail = Vec::new();
      let mut nullable_prefix = true;
      for i in 0..total {
        let (cn, cf, cl) = self.visit(&rep.sub)?;
        for &p in &tail {
          self.add_follow(p, &cf);
        }
        if nullable_prefix {
          first.extend(cf);
        }
        let this_nullable = cn || i >= mandatory;
        if this_nullable {
          tail.extend(cl);
        } else {
          tail = cl;
        }
        nullable_prefix &= this_nullable;
      }
      Some((rep.min == 0, first, tail))
    } else {
      // `x{min,}`: `min` mandatory copies followed by the base repeated
      // freely (a star). The base's own first/tail carry the star's loop
      // edge (base tail -> base first); the last mandatory copy feeds the
      // base first. The overall last is where the star can stop: the last
      // mandatory copy (`tail`) or the base's own last set.
      let min = rep.min as usize;
      if (min + 1).saturating_mul(count) > self.max_positions {
        return None;
      }
      let (_base_nullable, base_first, base_tail) = self.visit(&rep.sub)?;
      let mut first = Vec::new();
      let mut tail = Vec::new();
      for _ in 0..min {
        let (cn, cf, cl) = self.visit(&rep.sub)?;
        for &p in &tail {
          self.add_follow(p, &cf);
        }
        if first.is_empty() {
          first = cf;
        }
        if cn {
          tail.extend(cl);
        } else {
          tail = cl;
        }
      }
      // min == 0: the star's first is the base's first (you can match x right
      // away); the node is nullable.
      if first.is_empty() {
        first = base_first.clone();
      }
      for &p in &tail {
        self.add_follow(p, &base_first);
      }
      let mut last = tail.clone();
      last.extend_from_slice(&base_tail);
      Some((rep.min == 0, first, last))
    }
  }
}

/// Over-approximate count of the consuming leaf positions of a HIR subtree.
///
/// Used only as a cheap pre-cap before `visit`; `visit` is the source of
/// truth and degrades independently.
fn count_positions(node: &Hir) -> usize {
  match node.kind() {
    HirKind::Empty | HirKind::Look(_) => 0,
    HirKind::Literal(literal) => literal.0.len(),
    HirKind::Class(_) => 1,
    HirKind::Capture(capture) => count_positions(&capture.sub),
    HirKind::Concat(subs) => subs.iter().map(count_positions).sum(),
    HirKind::Alternation(subs) => subs.iter().map(count_positions).sum(),
    HirKind::Repetition(rep) => {
      let inner = count_positions(&rep.sub).max(1);
      let copies = rep.max.unwrap_or(rep.min + 1) as usize;
      copies * inner
    }
  }
}

/// Extracts the unicode rune ranges of a HIR class.
///
/// Returns `None` for byte-oriented classes (invalid-UTF-8 semantics the
/// rune-level NFA cannot reproduce) and for empty classes (never match).
fn class_ranges(class: &Class) -> Option<Vec<(u32, u32)>> {
  let unicode = match class {
    Class::Unicode(c) => c,
    Class::Bytes(_) => return None,
  };
  let mut ranges = Vec::new();
  for range in unicode.ranges() {
    let lo = u32::from(range.start());
    let hi = u32::from(range.end());
    if hi < lo {
      return None;
    }
    ranges.push((lo, hi));
  }
  Some(ranges)
}
