use std::sync::Arc;

use crate::backend::ScanPlan;
use crate::errors::Result;

use crate::Match;
use crate::info::GroupInfo;
use crate::options::Options;
use crate::pattern_info::PatternInfo;

/// A set of regular expressions compiled once and scanned together.
///
/// The group is the Rust counterpart of the Go upstream `BuildGroup` product:
/// hundreds or thousands of patterns are unified into an immutable database,
/// and one input is scanned once to report which patterns hit. The group is
/// immutable after build and safe to share across threads.
#[derive(Clone)]
pub struct Group {
  patterns: Vec<String>,
  pattern_infos: Vec<PatternInfo>,
  options: Options,
  /// Patterns verified on every scan (no usable literal); `num_always_on`.
  always_on: usize,
  plan: Arc<dyn ScanPlan>,
}

impl Group {
  /// Compiles `patterns` into a reusable group.
  ///
  /// Fails with [`Error::EmptyPatterns`](crate::Error) when no pattern is
  /// given and with a backend compile error (carrying the zero-based index)
  /// for the first pattern the selected backend cannot compile.
  pub fn build(
    patterns: impl IntoIterator<Item = impl AsRef<str>>,
    options: Options,
  ) -> Result<Self> {
    let patterns: Vec<String> = patterns
      .into_iter()
      .map(|p| p.as_ref().to_owned())
      .collect();
    let (plan, always_on, pattern_infos) = crate::backends::compile_group(&patterns, &options)?;
    Ok(Self {
      patterns,
      pattern_infos,
      options,
      always_on,
      plan,
    })
  }

  /// Whether any pattern hits in `data` (existence; stops at the first hit).
  pub fn match_any(&self, data: &str) -> bool {
    // The scan reports `false` when the handler stops, i.e. on the first hit.
    !self.plan.scan(data, &mut |_| false)
  }

  /// All hits of `data`, in pattern order then ascending offset order.
  pub fn find(&self, data: &str) -> Vec<Match> {
    let mut out = Vec::new();
    self.plan.scan(data, &mut |m| {
      out.push(m);
      true
    });
    out
  }

  /// Indices of the patterns that hit, deduplicated in first-hit order.
  pub fn matched_indexes(&self, data: &str) -> Vec<usize> {
    dedup_indexes(&self.find(data))
  }

  /// Expressions of the patterns that hit, deduplicated in first-hit order.
  pub fn matched_patterns(&self, data: &str) -> Vec<&str> {
    self
      .matched_indexes(data)
      .into_iter()
      .map(|i| self.patterns[i].as_str())
      .collect()
  }

  /// Total number of hits, counting every hit of every pattern.
  pub fn count(&self, data: &str) -> usize {
    self.find(data).len()
  }

  /// Streams hits of `data` into `handler`.
  ///
  /// The scan stops as soon as `handler` returns `false`.
  pub fn scan(&self, data: &str, mut handler: impl FnMut(&Match) -> bool) {
    self.plan.scan(data, &mut |m| handler(&m));
  }

  /// All compiled pattern expressions, in compile order.
  pub fn patterns(&self) -> &[String] {
    &self.patterns
  }

  /// Compile-time information for every pattern, in compile order.
  pub fn patterns_info(&self) -> &[PatternInfo] {
    &self.pattern_infos
  }

  /// Compile-time information for the pattern at zero-based `index`.
  pub fn pattern_info(&self, index: usize) -> &PatternInfo {
    &self.pattern_infos[index]
  }

  /// The number of patterns in this group.
  pub fn len(&self) -> usize {
    self.patterns.len()
  }

  /// Whether this group holds no pattern.
  pub fn is_empty(&self) -> bool {
    self.patterns.is_empty()
  }

  /// Compile-time metadata of this group.
  pub fn info(&self) -> GroupInfo {
    GroupInfo {
      backend: self.options.backend(),
      num_patterns: self.len(),
      num_always_on: self.always_on,
    }
  }
}

impl std::fmt::Debug for Group {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("Group")
      .field("patterns", &self.patterns)
      .field("options", &self.options)
      .finish()
  }
}

/// The deduplicated hit-pattern indices of `hits`, in first-hit order.
fn dedup_indexes(hits: &[Match]) -> Vec<usize> {
  let mut out = Vec::new();
  for m in hits {
    if !out.contains(&m.pattern) {
      out.push(m.pattern);
    }
  }
  out
}
