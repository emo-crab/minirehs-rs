use std::sync::Arc;

use minirehs_per_pattern::Plan as PerPatternPlan;

use crate::aho::ScalarAc;
use crate::errors::EngineError;
use crate::pattern::Pattern;
use crate::plan::EnginePlan;
use crate::teddy::Teddy;

/// Compiles `patterns` into an engine plan.
///
/// The group-flagged expressions are compiled into the shared `regex` matcher
/// (the exact hit source), each pattern is analyzed for its required literals
/// and neighborhood window, and the group-wide literal set feeds the Teddy
/// prefilter (tier 2) and the scalar Aho-Corasick reference (tier 3).
pub(crate) fn build_plan(
  patterns: &[String],
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
  min_literal_len: usize,
  report_location: bool,
) -> Result<Arc<EnginePlan>, EngineError> {
  let prefixed: Vec<String> = patterns
    .iter()
    .map(|p| prefix_flags(p, case_insensitive, dot_all, multiline))
    .collect();
  let per_pattern =
    PerPatternPlan::compile(&prefixed, !report_location).map_err(|err| EngineError::Regex {
      index: err.pattern_index(),
      message: err.message().to_owned(),
    })?;
  let mut compiled: Vec<Pattern> = Vec::with_capacity(patterns.len());
  for (index, expression) in patterns.iter().enumerate() {
    compiled.push(Pattern::compile(
      expression,
      case_insensitive,
      dot_all,
      multiline,
      min_literal_len,
      index,
    )?);
  }
  let (literals, lit_to_patterns, always_on) = build_literal_index(&compiled);
  let teddy = Teddy::build(&literals);
  let scalar = ScalarAc::build(&literals);
  Ok(Arc::new(EnginePlan {
    per_pattern,
    patterns: compiled,
    literals,
    lit_to_patterns,
    always_on,
    teddy,
    scalar,
    case_insensitive,
    report_location,
  }))
}

/// Builds the group-wide literal index from the patterns' literals.
///
/// Literals are de-duplicated (a pattern can contribute several); the third
/// return lists the patterns with no usable literal (always-on).
pub(crate) fn build_literal_index(
  patterns: &[Pattern],
) -> (Vec<Vec<u8>>, Vec<Vec<usize>>, Vec<usize>) {
  let mut literals: Vec<Vec<u8>> = Vec::new();
  let mut lit_to_patterns: Vec<Vec<usize>> = Vec::new();
  let mut always_on = Vec::new();
  for (index, pattern) in patterns.iter().enumerate() {
    if pattern.literals.is_empty() {
      always_on.push(index);
      continue;
    }
    for lit in &pattern.literals {
      let lit_id = match literals.iter().position(|existing| existing == lit) {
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
  (literals, lit_to_patterns, always_on)
}

/// Builds the flag-prefixed expression of one pattern (Go upstream order `i`,
/// `s`, `m`).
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
