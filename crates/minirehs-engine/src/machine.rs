//! The engine machine codec: encodes/decodes the compiled machine state into
//! the opaque machine blob the `.rehs` image carries, and rebuilds a plan from it.
//!
//! The blob holds each pattern's normalized required literals and, when the
//! pattern is windowable, its neighborhood-window bounds. It carries no
//! regex-matcher or prefilter state: the matcher is a dependency black box
//! and the Teddy / scalar Aho-Corasick prefilters are rebuilt cheaply from
//! the literals.

use std::sync::Arc;

use minirehs_per_pattern::{Plan as PerPatternPlan, Reader, Writer};

use crate::aho::ScalarAc;
use crate::build::{build_literal_index, prefix_flags};
use crate::pattern::Pattern;
use crate::plan::EnginePlan;
use crate::teddy::Teddy;
use crate::windows::LitWindow;

/// Encodes `patterns` into the machine blob.
pub fn encode(patterns: &[Pattern]) -> Vec<u8> {
  let mut w = Writer::new();
  for pattern in patterns {
    w.u32(pattern.literals.len() as u32);
    for lit in &pattern.literals {
      w.bytes_len(lit);
    }
    match &pattern.window {
      Some(window) => {
        w.u8(1);
        w.u32(window.head as u32);
        w.u32(window.tail as u32);
      }
      None => w.u8(0),
    }
  }
  w.into_inner()
}

/// Decodes the machine blob back into compiled pattern states.
///
/// Returns `None` when the blob is truncated or malformed (a corrupt image).
pub fn decode(buf: &[u8]) -> Option<Vec<Pattern>> {
  let mut r = Reader::new(buf);
  let mut out = Vec::new();
  loop {
    if r.remaining() == 0 {
      break;
    }
    out.push(read_pattern(&mut r)?);
  }
  Some(out)
}

fn read_pattern(r: &mut Reader) -> Option<Pattern> {
  let n_literals = r.u32()? as usize;
  let mut literals = Vec::with_capacity(n_literals);
  for _ in 0..n_literals {
    literals.push(r.bytes()?.to_vec());
  }
  let window = match r.u8()? {
    1 => Some(LitWindow {
      head: r.u32()? as usize,
      tail: r.u32()? as usize,
    }),
    _ => None,
  };
  Some(Pattern { literals, window })
}

/// Rebuilds an engine plan from an image machine blob and its expressions.
///
/// The expensive pure-Rust analysis (literal extraction and window
/// computation) comes from the blob; only the shared regex matcher and the
/// Teddy / scalar prefilters are rebuilt. Returns `Err` with a message when
/// the blob is truncated/malformed or the matcher cannot be rebuilt.
pub fn load_machines(
  patterns: &[String],
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
  report_location: bool,
  machines: &[u8],
) -> Result<Arc<EnginePlan>, String> {
  let compiled = decode(machines).ok_or_else(|| {
    "machine blob does not decode to a valid engine plan (truncated or malformed)".to_owned()
  })?;
  if compiled.len() != patterns.len() {
    return Err(format!(
      "machine blob holds {} patterns, expected {}",
      compiled.len(),
      patterns.len()
    ));
  }
  let prefixed: Vec<String> = patterns
    .iter()
    .map(|p| prefix_flags(p, case_insensitive, dot_all, multiline))
    .collect();
  let per_pattern = PerPatternPlan::compile(&prefixed, !report_location).map_err(|err| {
    format!(
      "pattern {}: failed to rebuild regex matcher: {}",
      err.pattern_index(),
      err.message()
    )
  })?;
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
