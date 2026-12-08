use std::sync::Arc;

use minirehs_mvs::MvsPlan;
use minirehs_stdlib::Plan;

use crate::backend::{Backend, ScanPlan};
use crate::errors::{Error, Result};

use crate::Match;
use crate::info::GroupInfo;
use crate::options::Options;
use crate::pattern_info::{Anchor, PatternInfo};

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
  /// Fails with [`Error::EmptyPatterns`] when no pattern is given and with
  /// [`Error::Compile`] (carrying the zero-based index) for the first pattern
  /// the selected backend cannot compile.
  pub fn build(
    patterns: impl IntoIterator<Item = impl AsRef<str>>,
    options: Options,
  ) -> Result<Self> {
    let patterns: Vec<String> = patterns
      .into_iter()
      .map(|p| p.as_ref().to_owned())
      .collect();
    if patterns.is_empty() {
      return Err(Error::EmptyPatterns);
    }
    for (index, p) in patterns.iter().enumerate() {
      if p.is_empty() {
        return Err(Error::EmptyExpression { index });
      }
    }
    let backend: Arc<dyn Backend> = match options.backend() {
      crate::Backend::Stdlib => Arc::new(StdlibBackend),
      crate::Backend::Mvs => Arc::new(MvsBackend),
      crate::Backend::Engine => {
        return Err(Error::BackendNotImplemented {
          backend: "engine".to_owned(),
        });
      }
    };
    let (plan, always_on, anchors) = backend.compile(&options, &patterns, 0)?;
    let pattern_infos = patterns
      .iter()
      .enumerate()
      .map(|(index, expression)| PatternInfo {
        expression: expression.clone(),
        case_insensitive: options.case_insensitive_enabled(),
        dot_all: options.dot_all_enabled(),
        multiline: options.multiline_enabled(),
        anchored: anchors[index],
      })
      .collect();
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

struct MvsBackend;

impl Backend for MvsBackend {
  fn compile(
    &self,
    options: &Options,
    patterns: &[String],
    _pattern_index: usize,
  ) -> std::result::Result<(Arc<dyn ScanPlan>, usize, Vec<Anchor>), Error> {
    let plan = MvsPlan::compile(
      patterns,
      options.case_insensitive_enabled(),
      options.dot_all_enabled(),
      options.multiline_enabled(),
      options.min_literal_len(),
      !options.existence_only_enabled(),
    )
    .map_err(Error::Mvs)?;
    let always_on = plan.num_always_on();
    let anchors = plan
      .pattern_anchors()
      .iter()
      .map(|&(start, end)| Anchor::from_parts(start, end))
      .collect();
    Ok((Arc::new(MvsPlanWrapper { plan }), always_on, anchors))
  }
}

struct MvsPlanWrapper {
  plan: Arc<MvsPlan>,
}

impl ScanPlan for MvsPlanWrapper {
  fn scan(&self, data: &str, handler: &mut dyn FnMut(Match) -> bool) -> bool {
    self.plan.scan(data, &mut |hit| {
      handler(Match {
        pattern: hit.pattern,
        from: hit.from,
        to: hit.to,
      })
    })
  }
}

struct StdlibBackend;

impl Backend for StdlibBackend {
  fn compile(
    &self,
    options: &Options,
    patterns: &[String],
    _pattern_index: usize,
  ) -> std::result::Result<(Arc<dyn ScanPlan>, usize, Vec<Anchor>), Error> {
    // Recompile each pattern with the group-level flag prefix (Go upstream
    // buildExprWithFlags order: (?i)(?s)(?m)). The stdlib error already
    // carries the failing pattern's index.
    let prefixed = patterns
      .iter()
      .map(|p| prefix_flags(p, options))
      .collect::<Vec<_>>();
    let plan = Plan::compile(&prefixed, options.existence_only_enabled())?;
    // The stdlib backend pre-filters nothing: every pattern is always-on, and
    // anchoring stays the conservative top-level classification.
    let anchors = patterns
      .iter()
      .map(|expression| PatternInfo::from_expression(expression))
      .collect();
    Ok((Arc::new(StdlibPlan(plan)), patterns.len(), anchors))
  }
}

struct StdlibPlan(Plan);

impl ScanPlan for StdlibPlan {
  fn scan(&self, data: &str, handler: &mut dyn FnMut(Match) -> bool) -> bool {
    minirehs_stdlib::run(&self.0, data, &mut |hit| {
      handler(Match {
        pattern: hit.pattern,
        from: hit.from,
        to: hit.to,
      })
    })
  }
}

/// Builds the flag-prefixed expression of one pattern.
///
/// Prefixes are emitted in the Go upstream order `i`, `s`, `m`; patterns are
/// compiled exactly as given otherwise.
fn prefix_flags(expr: &str, options: &Options) -> String {
  let mut prefix = String::new();
  if options.case_insensitive_enabled() {
    prefix.push('i');
  }
  if options.dot_all_enabled() {
    prefix.push('s');
  }
  if options.multiline_enabled() {
    prefix.push('m');
  }
  if prefix.is_empty() {
    expr.to_owned()
  } else {
    format!("(?{prefix}){expr}")
  }
}

fn dedup_indexes(hits: &[Match]) -> Vec<usize> {
  let mut out = Vec::new();
  for m in hits {
    if !out.contains(&m.pattern) {
      out.push(m.pattern);
    }
  }
  out
}
