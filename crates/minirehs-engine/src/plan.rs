use std::borrow::Cow;
use std::sync::Arc;

use minirehs_per_pattern::{Hit, Plan as PerPatternPlan, find_hits, is_match};

use crate::build::build_plan;
use crate::errors::EngineError;
use crate::literals::ascii_lower_of;
use crate::pattern::Pattern;

/// The compiled plan of the engine backend.
///
/// Every pattern is analyzed for its required literals (OR semantics) and, when
/// possible, a bounded neighborhood window. The group-wide literal set feeds a
/// Teddy bit-parallel prefilter (tier 2) with a scalar Aho-Corasick reference
/// executor (tier 3); a pattern whose required literal never occurs is never
/// verified, and a windowable pattern is verified only inside the small window
/// around its literal hits. The shared `regex`-based matcher supplies the exact
/// hit set, so the engine backend is byte-identical to the per_pattern oracle.
pub struct EnginePlan {
  /// The shared per-pattern matcher (the per_pattern oracle), used for precise hit
  /// reporting and for the non-windowed / always-on patterns.
  pub(crate) per_pattern: PerPatternPlan,
  /// The compiled state of every pattern, in compile order.
  pub(crate) patterns: Vec<Pattern>,
  /// The de-duplicated, normalized literal set shared by the prefilter paths.
  pub(crate) literals: Vec<Vec<u8>>,
  /// For each literal, the patterns it belongs to.
  pub(crate) lit_to_patterns: Vec<Vec<usize>>,
  /// Patterns verified on every scan (no usable literal).
  pub(crate) always_on: Vec<usize>,
  /// The Teddy bit-parallel prefilter (tier 2, the runtime path).
  pub(crate) teddy: crate::teddy::Teddy,
  /// The scalar Aho-Corasick reference executor (tier 3, the fallback).
  pub(crate) scalar: Option<crate::aho::ScalarAc>,
  /// Whether the group is case-insensitive (the prefilter ASCII-lower-cases).
  pub(crate) case_insensitive: bool,
  /// Whether hits report precise offsets (`false` means existence only).
  pub(crate) report_location: bool,
}

impl EnginePlan {
  /// Compiles `patterns` into an engine plan.
  pub fn compile(
    patterns: &[String],
    case_insensitive: bool,
    dot_all: bool,
    multiline: bool,
    min_literal_len: usize,
    report_location: bool,
  ) -> Result<Arc<Self>, EngineError> {
    build_plan(
      patterns,
      case_insensitive,
      dot_all,
      multiline,
      min_literal_len,
      report_location,
    )
  }

  /// Scans `data`, forwarding every hit to `handler`.
  ///
  /// This is the runtime path (tier 2): the Teddy bit-parallel prefilter
  /// locates the candidates, which are then verified. Returns `false` when
  /// `handler` requested early termination.
  pub fn scan(&self, data: &str, handler: &mut dyn FnMut(Hit) -> bool) -> bool {
    let prefilter_data = prefilter_text(self.case_insensitive, data);
    let n = self.patterns.len();
    let mut had_hit = vec![false; n];
    let mut min_end = vec![None; n];
    let mut max_end = vec![None; n];
    self.teddy.scan(&prefilter_data, |lit_id, start| {
      note_hit(
        self,
        lit_id,
        start,
        &mut had_hit,
        &mut min_end,
        &mut max_end,
      );
      true
    });
    self.verify_all(data, &had_hit, &min_end, &max_end, handler)
  }

  /// Scans `data` through the tier-3 scalar Aho-Corasick reference path.
  ///
  /// It is the fallback for a runtime whose bit-parallel path is unavailable,
  /// and the independent reference against which the Teddy path is
  /// cross-checked: for the same input it must forward the same hits as
  /// [`EnginePlan::scan`]. Verification is shared with the runtime path.
  pub fn scan_scalar(&self, data: &str, handler: &mut dyn FnMut(Hit) -> bool) -> bool {
    let prefilter_data = prefilter_text(self.case_insensitive, data);
    let n = self.patterns.len();
    let mut had_hit = vec![false; n];
    let mut min_end = vec![None; n];
    let mut max_end = vec![None; n];
    if let Some(scalar) = &self.scalar {
      scalar.scan(&prefilter_data, |lit_id, start| {
        note_hit(
          self,
          lit_id,
          start,
          &mut had_hit,
          &mut min_end,
          &mut max_end,
        );
        true
      });
    }
    self.verify_all(data, &had_hit, &min_end, &max_end, handler)
  }

  /// Verifies every candidate (literal hit or always-on) in pattern order,
  /// forwarding its hits to `handler`.
  ///
  /// Returns `false` when `handler` requested early termination.
  fn verify_all(
    &self,
    data: &str,
    had_hit: &[bool],
    min_end: &[Option<usize>],
    max_end: &[Option<usize>],
    handler: &mut dyn FnMut(Hit) -> bool,
  ) -> bool {
    for (index, pattern) in self.patterns.iter().enumerate() {
      let present = had_hit[index] || self.always_on.contains(&index);
      if !present {
        continue;
      }
      if self
        .verify(
          index,
          pattern,
          min_end[index],
          max_end[index],
          data,
          handler,
        )
        .is_err()
      {
        return false;
      }
    }
    true
  }

  /// Verifies one candidate pattern and forwards its hits to `handler`.
  ///
  /// `min_end`/`max_end` are the pattern's literal hit end offsets (for a
  /// windowable pattern). A windowable pattern is verified inside the window
  /// covering all its hits, every other pattern over the whole input.
  /// Returns `Err(())` when `handler` requested early termination.
  fn verify(
    &self,
    index: usize,
    pattern: &Pattern,
    min_end: Option<usize>,
    max_end: Option<usize>,
    data: &str,
    handler: &mut dyn FnMut(Hit) -> bool,
  ) -> Result<(), ()> {
    // For a windowable pattern with hits, the union window
    // `[min_end - head, max_end + tail]` contains every match: a window match
    // cannot straddle an edge (its required literal end would then lie outside
    // the window), and windowable patterns match no empty string. The shared
    // matcher's result over that window is therefore byte-identical to its
    // whole-input result. Non-windowable patterns verify over all of `data`.
    let (lo, hi) = match pattern.window {
      Some(window) => match (min_end, max_end) {
        (Some(min), Some(max)) => (
          min.saturating_sub(window.head),
          max.saturating_add(window.tail).min(data.len()),
        ),
        _ => (0, data.len()),
      },
      None => (0, data.len()),
    };
    let window = &data[lo..hi];
    if self.report_location {
      for hit in find_hits(&self.per_pattern, index, window) {
        // Precise mode always reports byte offsets; the `None` fallback is
        // unreachable but kept so the offset shift stays total.
        let (from, to) = match (hit.from, hit.to) {
          (Some(from), Some(to)) => (from + lo, to + lo),
          _ => (0, 0),
        };
        if !handler(Hit {
          pattern: index,
          from: Some(from),
          to: Some(to),
        }) {
          return Err(());
        }
      }
      return Ok(());
    }
    if is_match(&self.per_pattern, index, window)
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

  /// The number of patterns verified on every scan (no usable literal), for
  /// group metadata.
  pub fn num_always_on(&self) -> usize {
    self.always_on.len()
  }

  /// The compiled machine state in the image machine-blob form (each
  /// pattern's normalized literals and, when windowable, its neighborhood
  /// window).
  ///
  /// This is the opaque per-backend payload the `.rehs` image carries: it
  /// holds no regex-matcher or prefilter state, both of which are rebuilt at
  /// load.
  pub fn machines(&self) -> Vec<u8> {
    crate::machine::encode(&self.patterns)
  }
}

/// Records one literal hit into the owning patterns' running bounds.
fn note_hit(
  plan: &EnginePlan,
  lit_id: usize,
  start: usize,
  had_hit: &mut [bool],
  min_end: &mut [Option<usize>],
  max_end: &mut [Option<usize>],
) {
  let end = start + plan.literals[lit_id].len();
  for &pattern in &plan.lit_to_patterns[lit_id] {
    had_hit[pattern] = true;
    min_end[pattern] = match min_end[pattern] {
      Some(cur) => Some(cur.min(end)),
      None => Some(end),
    };
    max_end[pattern] = match max_end[pattern] {
      Some(cur) => Some(cur.max(end)),
      None => Some(end),
    };
  }
}

/// Builds the prefilter text for `data` under the group's case flag: the
/// ASCII-lower-cased copy for a case-insensitive group (length-preserving, so
/// byte offsets stay valid), else `data` itself.
fn prefilter_text<'a>(case_insensitive: bool, data: &'a str) -> Cow<'a, str> {
  if case_insensitive {
    Cow::Owned(ascii_lower_of(data))
  } else {
    Cow::Borrowed(data)
  }
}
