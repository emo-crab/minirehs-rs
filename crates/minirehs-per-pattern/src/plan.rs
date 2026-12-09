use regex::Regex;
use std::sync::Arc;

use crate::errors::PerPatternError;

/// One hit reported by the per_pattern backend.
///
/// `from`/`to` are byte offsets into the scanned input, half-open
/// `[from, to)`; both are `None` for existence-only hits (the Go upstream
/// reports the same hits with `From`/`To` equal to `-1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
  /// Zero-based index of the hit pattern within the compile input.
  pub pattern: usize,
  /// Hit start byte offset, or `None` in existence-only mode.
  pub from: Option<usize>,
  /// Hit end byte offset (exclusive), or `None` in existence-only mode.
  pub to: Option<usize>,
}

/// A compiled group of the per_pattern backend: one compiled regex per pattern.
///
/// The regexes are `Arc`-shared so the compiled machines are allocated once
/// at build time and reused (read-only) by any number of concurrent scans.
#[derive(Clone)]
pub struct Plan {
  patterns: Vec<Arc<Regex>>,
  existence_only: bool,
}

impl Plan {
  /// Compiles all expressions (already carrying group-level flag prefixes).
  ///
  /// The error carries the zero-based index of the first expression that
  /// fails to compile.
  /// Whether the pattern at `index` matches anywhere in `data`.
  pub fn is_match_at(&self, index: usize, data: &str) -> bool {
    self.patterns[index].is_match(data)
  }

  pub fn compile(expressions: &[String], existence_only: bool) -> Result<Self, PerPatternError> {
    let mut patterns = Vec::with_capacity(expressions.len());
    for (index, expr) in expressions.iter().enumerate() {
      match Regex::new(expr) {
        Ok(re) => patterns.push(Arc::new(re)),
        Err(err) => {
          return Err(PerPatternError::Compile {
            index,
            message: err.to_string(),
          });
        }
      }
    }
    Ok(Self {
      patterns,
      existence_only,
    })
  }
}

/// The Go `regexp` non-overlapping all-matches loop, in byte offsets.
///
/// `find_iter` differs from it at one edge: Go reports a final empty match at
/// end of input when the pattern can match empty, and Go skips an empty match
/// that starts exactly where the previous match ended (Rust does not skip
/// it). The loop is reproduced 1:1 so the per_pattern backend stays byte-for-byte
/// identical to the Go oracle on every input, including empty matches.
fn go_find_all(re: &Regex, data: &str, out: &mut Vec<(usize, usize)>) {
  let end = data.len();
  let mut pos = 0usize;
  let mut prev_match_end: Option<usize> = None;
  while pos <= end {
    let Some(found) = re.find_at(data, pos) else {
      break;
    };
    let (from, to) = (found.start(), found.end());
    let empty = to == from;
    if !(empty && Some(from) == prev_match_end) {
      out.push((from, to));
    }
    prev_match_end = Some(to);
    if empty {
      // Go advances by one rune width at an empty match; end of input
      // terminates the loop.
      pos = if pos >= end {
        end + 1
      } else {
        pos + data[pos..].chars().next().map_or(1, |c| c.len_utf8())
      };
    } else {
      pos = to;
    }
  }
}

/// Runs the per_pattern backend over `data` and forwards every hit to `handler`.
///
/// Emits hits pattern by pattern in input order, each pattern's hits in
/// ascending offset order. In `existence_only` mode a matching pattern yields
/// exactly one sentinel hit without offsets; otherwise each hit carries its
/// exact `[from, to)` span.
///
/// Returns `false` when `handler` requested early termination.
pub fn run(plan: &Plan, data: &str, handler: &mut dyn FnMut(Hit) -> bool) -> bool {
  let exists = plan
    .patterns
    .iter()
    .map(|re| re.is_match(data))
    .collect::<Vec<_>>();
  for (pattern, re) in plan.patterns.iter().enumerate() {
    if !exists[pattern] {
      continue;
    }
    if plan.existence_only {
      if !handler(Hit {
        pattern,
        from: None,
        to: None,
      }) {
        return false;
      }
      continue;
    }
    let mut spans = Vec::new();
    go_find_all(re, data, &mut spans);
    for (from, to) in spans {
      if !handler(Hit {
        pattern,
        from: Some(from),
        to: Some(to),
      }) {
        return false;
      }
    }
  }
  true
}

/// All hits of the pattern at `index` over `data`, in ascending offset
/// order (the Go `regexp` non-overlapping all-matches semantics).
pub fn find_hits(plan: &Plan, index: usize, data: &str) -> Vec<Hit> {
  if !plan.is_match_at(index, data) {
    return Vec::new();
  }
  if plan.existence_only {
    return vec![Hit {
      pattern: index,
      from: None,
      to: None,
    }];
  }
  let re = &plan.patterns[index];
  let mut spans = Vec::new();
  go_find_all(re, data, &mut spans);
  spans
    .into_iter()
    .map(|(from, to)| Hit {
      pattern: index,
      from: Some(from),
      to: Some(to),
    })
    .collect()
}

/// Whether the pattern at `index` matches anywhere in `data`.
pub fn is_match(plan: &Plan, index: usize, data: &str) -> bool {
  plan.is_match_at(index, data)
}
