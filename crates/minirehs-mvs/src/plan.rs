use std::sync::Arc;

use aho_corasick::AhoCorasick;
use minirehs_per_pattern::{Hit, Plan as PerPatternPlan};

use crate::errors::MvsError;
use crate::exists::exists;
use crate::pattern::Pattern;

/// The compiled plan of the mvs backend: per-pattern Glushkov NFAs plus a
/// group-wide Aho-Corasick prefilter over the patterns' required literals.
///
/// The plan is immutable after build and safe to share across threads.
pub struct MvsPlan {
  /// The shared per-pattern matcher (the per_pattern oracle), used for precise
  /// offset reporting and for the always-on/degraded patterns.
  pub(crate) per_pattern: PerPatternPlan,
  /// The compiled state of every pattern, in compile order.
  pub(crate) patterns: Vec<Pattern>,
  /// The prefilter over every prefilterable literal; `None` when no pattern
  /// has a usable literal (nothing to prefilter).
  pub(crate) ac: Option<AhoCorasick>,
  /// Patterns that run on every scan (no usable literal, or degraded).
  pub(crate) always_on: Vec<usize>,
  /// For each prefilter literal, the patterns it belongs to.
  pub(crate) lit_to_patterns: Vec<Vec<usize>>,
  /// Text-anchor flags `(start, end)` of every pattern, in compile order.
  pub(crate) anchors: Vec<(bool, bool)>,
  /// Whether the group is case-insensitive (the prefilter then ASCII
  /// lower-cases the data).
  pub(crate) case_insensitive: bool,
  /// Whether hits report precise offsets (`false` means existence only).
  pub(crate) report_location: bool,
}

impl MvsPlan {
  /// Compiles `patterns` into an mvs plan.
  pub fn compile(
    patterns: &[String],
    case_insensitive: bool,
    dot_all: bool,
    multiline: bool,
    min_literal_len: usize,
    report_location: bool,
  ) -> Result<Arc<Self>, MvsError> {
    let prefixed: Vec<String> = patterns
      .iter()
      .map(|p| prefix_flags(p, case_insensitive, dot_all, multiline))
      .collect();
    let per_pattern =
      PerPatternPlan::compile(&prefixed, !report_location).map_err(|err| MvsError::Regex {
        index: err.pattern_index(),
        message: err.message().to_owned(),
      })?;
    let mut compiled: Vec<Pattern> = Vec::with_capacity(patterns.len());
    for (index, expression) in patterns.iter().enumerate() {
      let pattern = Pattern::compile(
        expression,
        case_insensitive,
        dot_all,
        multiline,
        min_literal_len,
        index,
      )?;
      compiled.push(pattern);
    }
    let (ac, lit_to_patterns, always_on) = build_prefilter(&compiled);
    let anchors = compiled.iter().map(|pat| pat.anchors).collect();
    Ok(Arc::new(Self {
      per_pattern,
      anchors,
      patterns: compiled,
      ac,
      always_on,
      lit_to_patterns,
      case_insensitive,
      report_location,
    }))
  }

  /// Scans `data`, forwarding every hit to `handler`.
  ///
  /// Returns `false` when `handler` requested early termination.
  pub fn scan(&self, data: &str, handler: &mut dyn FnMut(Hit) -> bool) -> bool {
    let ascii_lower = if self.case_insensitive {
      Some(ascii_lower_of(data))
    } else {
      None
    };
    let prefilter_data: &str = match &ascii_lower {
      Some(lower) => std::str::from_utf8(lower).map_or(data, |lower| lower),
      None => data,
    };
    let mut candidates: Vec<bool> = vec![false; self.patterns.len()];
    if let Some(ac) = &self.ac {
      // A pattern is a candidate when any of its required literals occurs
      // anywhere. `find_overlapping_iter` reports every occurrence (overlapping
      // allowed), so a literal that shares a start position with a longer
      // match is still seen; the non-overlapping `find_iter` would drop it and
      // wrongly prune the pattern.
      for mat in ac.find_overlapping_iter(prefilter_data) {
        let lit_id = mat.pattern().as_usize();
        if lit_id < self.lit_to_patterns.len() {
          for &pattern in &self.lit_to_patterns[lit_id] {
            candidates[pattern] = true;
          }
        }
      }
    }
    for (index, pattern) in self.patterns.iter().enumerate() {
      let present = candidates[index] || self.always_on.contains(&index);
      if !present {
        continue;
      }
      if self.verify(index, pattern, data, handler).is_err() {
        return false;
      }
    }
    true
  }

  /// Verifies one pattern and forwards its hits to `handler`.
  ///
  /// Returns `Err(())` when `handler` requested early termination.
  fn verify(
    &self,
    index: usize,
    pattern: &Pattern,
    data: &str,
    handler: &mut dyn FnMut(Hit) -> bool,
  ) -> Result<(), ()> {
    if self.report_location {
      // Precise offsets come from the shared per-pattern matcher (the same
      // engine the per_pattern oracle uses), so the hit set is byte-for-byte
      // identical to the oracle by construction.
      for hit in minirehs_per_pattern::find_hits(&self.per_pattern, index, data) {
        if !handler(hit) {
          return Err(());
        }
      }
      return Ok(());
    }
    // Existence fast-path: the Glushkov NFA decides existence with pure
    // bit-parallel arithmetic; only patterns it cannot express are checked
    // through the shared matcher.
    let hit = match &pattern.nfa {
      Some(nfa) => exists(nfa, data),
      None => minirehs_per_pattern::is_match(&self.per_pattern, index, data),
    };
    if hit
      && !handler(Hit {
        pattern: index,
        from: None,
        to: None,
      })
    {
      return Err(());
    }
    Ok(())
  }

  /// The compiled machine state in the image machine-blob form (each
  /// pattern's optional NFA, its normalized literals and its anchors).
  ///
  /// This is the opaque per-backend payload the `.rehs` image carries: it
  /// holds no regex-matcher or prefilter state, both of which are rebuilt at
  /// load.
  pub fn machines(&self) -> Vec<u8> {
    crate::machine::encode(&self.patterns)
  }

  /// The number of patterns verified on every scan (no usable literal or
  /// degraded), for group metadata.
  pub fn num_always_on(&self) -> usize {
    self.always_on.len()
  }

  /// The text-anchor flags `(start, end)` of every pattern, in compile order.
  pub fn pattern_anchors(&self) -> &[(bool, bool)] {
    &self.anchors
  }
}

/// Builds the group-wide prefilter from the patterns' literals.
///
/// Literals are de-duplicated (a pattern can contribute several); `ac` is
/// `None` when there is no literal at all.
pub(crate) fn build_prefilter(
  patterns: &[Pattern],
) -> (Option<AhoCorasick>, Vec<Vec<usize>>, Vec<usize>) {
  let mut literals: Vec<Vec<u8>> = Vec::new();
  let mut lit_to_patterns: Vec<Vec<usize>> = Vec::new();
  let mut always_on = Vec::new();
  for (index, pattern) in patterns.iter().enumerate() {
    if pattern.literals.is_empty() {
      always_on.push(index);
      continue;
    }
    for lit in &pattern.literals {
      let lit_id = match literals.iter().position(|existing| *existing == *lit) {
        Some(existing) => existing,
        None => {
          literals.push(lit.clone());
          lit_to_patterns.push(Vec::new());
          literals.len() - 1
        }
      };
      if !lit_to_patterns[lit_id].contains(&index) {
        lit_to_patterns[lit_id].push(index);
      }
    }
  }
  if literals.is_empty() {
    return (None, lit_to_patterns, always_on);
  }
  let ac = AhoCorasick::builder()
    .match_kind(aho_corasick::MatchKind::Standard)
    .build(literals)
    .ok();
  (ac, lit_to_patterns, always_on)
}

/// Builds the flag-prefixed expression of one pattern.
///
/// Prefixes are emitted in the Go upstream order `i`, `s`, `m`; patterns are
/// compiled exactly as given otherwise.
pub(crate) fn prefix_flags(
  expr: &str,
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
) -> String {
  let mut prefix = String::new();
  if case_insensitive {
    prefix.push('i');
  }
  if dot_all {
    prefix.push('s');
  }
  if multiline {
    prefix.push('m');
  }
  if prefix.is_empty() {
    expr.to_owned()
  } else {
    format!("(?{prefix}){expr}")
  }
}

/// ASCII-lower-cases `data` (non-ASCII bytes pass through unchanged).
fn ascii_lower_of(data: &str) -> Vec<u8> {
  let mut out = Vec::with_capacity(data.len());
  for &b in data.as_bytes() {
    out.push(b.to_ascii_lowercase());
  }
  out
}
