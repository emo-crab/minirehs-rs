//! Backend adapters for the public `Group` API.
//!
//! Each backend is a thin adapter that compiles the group's patterns into a
//! shared [`ScanPlan`] and reports the pattern anchoring for metadata. The
//! backends themselves live in their own crates; this module only wires them
//! into the `Group` build path.

use std::sync::Arc;

use minirehs_engine::EnginePlan;
use minirehs_mvs::MvsPlan;
use minirehs_per_pattern::Plan;

use crate::backend::{Backend, ScanPlan};
use crate::errors::{Error, Result};

use crate::Match;
use crate::options::Options;
use crate::pattern_info::{Anchor, PatternInfo};

/// Validates the compile input and compiles it with the selected backend.
///
/// Returns the scan plan, the always-on pattern count and the per-pattern
/// anchoring metadata. Fails with [`Error::EmptyPatterns`],
/// [`Error::EmptyExpression`] or the selected backend's compile error.
pub(crate) fn compile_group(
  patterns: &[String],
  options: &Options,
) -> Result<(Arc<dyn ScanPlan>, usize, Vec<PatternInfo>)> {
  if patterns.is_empty() {
    return Err(Error::EmptyPatterns);
  }
  for (index, p) in patterns.iter().enumerate() {
    if p.is_empty() {
      return Err(Error::EmptyExpression { index });
    }
  }
  let backend: Arc<dyn Backend> = match options.backend() {
    crate::Backend::PerPattern => Arc::new(PerPatternBackend),
    crate::Backend::Mvs => Arc::new(MvsBackend),
    crate::Backend::Engine => Arc::new(EngineBackend),
  };
  let (plan, always_on, anchors) = backend.compile(options, patterns, 0)?;
  let pattern_infos = patterns
    .iter()
    .zip(anchors.iter())
    .map(|(expression, &anchored)| PatternInfo {
      expression: expression.clone(),
      case_insensitive: options.case_insensitive_enabled(),
      dot_all: options.dot_all_enabled(),
      multiline: options.multiline_enabled(),
      anchored,
    })
    .collect();
  Ok((plan, always_on, pattern_infos))
}

struct EngineBackend;

impl Backend for EngineBackend {
  fn compile(
    &self,
    options: &Options,
    patterns: &[String],
    _pattern_index: usize,
  ) -> std::result::Result<(Arc<dyn ScanPlan>, usize, Vec<Anchor>), Error> {
    let plan = EnginePlan::compile(
      patterns,
      options.case_insensitive_enabled(),
      options.dot_all_enabled(),
      options.multiline_enabled(),
      options.min_literal_len(),
      !options.existence_only_enabled(),
    )
    .map_err(Error::Engine)?;
    let always_on = plan.num_always_on();
    // The engine plan degrades non-windowable patterns to full verification;
    // anchoring metadata keeps the conservative top-level classification.
    let anchors = patterns
      .iter()
      .map(|expression| PatternInfo::from_expression(expression))
      .collect();
    Ok((Arc::new(EnginePlanWrapper { plan }), always_on, anchors))
  }
}

struct EnginePlanWrapper {
  plan: Arc<EnginePlan>,
}

impl ScanPlan for EnginePlanWrapper {
  fn scan(&self, data: &str, handler: &mut dyn FnMut(Match) -> bool) -> bool {
    self.plan.scan(data, &mut |hit| {
      handler(Match {
        pattern: hit.pattern,
        from: hit.from,
        to: hit.to,
      })
    })
  }

  fn machines(&self) -> Option<Vec<u8>> {
    Some(self.plan.machines())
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

  fn machines(&self) -> Option<Vec<u8>> {
    Some(self.plan.machines())
  }
}

struct PerPatternBackend;

impl Backend for PerPatternBackend {
  fn compile(
    &self,
    options: &Options,
    patterns: &[String],
    _pattern_index: usize,
  ) -> std::result::Result<(Arc<dyn ScanPlan>, usize, Vec<Anchor>), Error> {
    // Recompile each pattern with the group-level flag prefix (Go upstream
    // buildExprWithFlags order: (?i)(?s)(?m)). The per_pattern error already
    // carries the failing pattern's index.
    let prefixed = patterns
      .iter()
      .map(|p| prefix_flags(p, options))
      .collect::<Vec<_>>();
    let plan = Plan::compile(&prefixed, options.existence_only_enabled())?;
    // The per_pattern backend pre-filters nothing: every pattern is always-on, and
    // anchoring stays the conservative top-level classification.
    let anchors = patterns
      .iter()
      .map(|expression| PatternInfo::from_expression(expression))
      .collect();
    Ok((Arc::new(PerPatternPlan(plan)), patterns.len(), anchors))
  }
}

struct PerPatternPlan(Plan);

impl ScanPlan for PerPatternPlan {
  fn scan(&self, data: &str, handler: &mut dyn FnMut(Match) -> bool) -> bool {
    minirehs_per_pattern::run(&self.0, data, &mut |hit| {
      handler(Match {
        pattern: hit.pattern,
        from: hit.from,
        to: hit.to,
      })
    })
  }

  fn machines(&self) -> Option<Vec<u8>> {
    // The per_pattern oracle has no compiled machine of its own to export.
    None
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

/// Rebuilds a scan plan from an image machine blob and its expressions,
/// dispatching on the backend recorded in the image.
pub(crate) fn load_plan(
  patterns: &[String],
  options: &Options,
  machines: &[u8],
) -> Result<(Arc<dyn ScanPlan>, usize, Vec<Anchor>)> {
  match options.backend() {
    crate::Backend::Mvs => {
      let plan = minirehs_mvs::load_machines(
        patterns,
        options.case_insensitive_enabled(),
        options.dot_all_enabled(),
        options.multiline_enabled(),
        !options.existence_only_enabled(),
        machines,
      )
      .map_err(|reason| Error::ImageCorrupt { reason })?;
      let always_on = plan.num_always_on();
      let anchors = plan
        .pattern_anchors()
        .iter()
        .map(|&(start, end)| Anchor::from_parts(start, end))
        .collect();
      Ok((Arc::new(MvsPlanWrapper { plan }), always_on, anchors))
    }
    crate::Backend::Engine => {
      let plan = minirehs_engine::load_machines(
        patterns,
        options.case_insensitive_enabled(),
        options.dot_all_enabled(),
        options.multiline_enabled(),
        !options.existence_only_enabled(),
        machines,
      )
      .map_err(|reason| Error::ImageCorrupt { reason })?;
      let always_on = plan.num_always_on();
      let anchors = patterns
        .iter()
        .map(|expression| PatternInfo::from_expression(expression))
        .collect();
      Ok((Arc::new(EnginePlanWrapper { plan }), always_on, anchors))
    }
    crate::Backend::PerPattern => Err(Error::ImageUnsupported {
      backend: crate::Backend::PerPattern.to_string(),
    }),
  }
}
