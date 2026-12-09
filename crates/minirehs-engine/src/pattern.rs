use regex_syntax::hir::Hir;

use crate::errors::EngineError;
use crate::literals::ascii_safe_literals;
use crate::literals::required_literals;
use crate::windows::LitWindow;
use crate::windows::compute_window;

/// The compile-time state of one pattern inside the engine plan.
///
/// `literals` are the required literals (OR semantics), normalized (ASCII
/// lower-cased for a case-insensitive group) and de-duplicated within the
/// pattern; they feed the group-wide prefilter. `window` is `Some` only for a
/// pattern that can be verified inside a bounded neighborhood window (never
/// case-insensitive, bounded-width, no zero-width assertion, cannot match
/// empty); otherwise it is `None` and the pattern is verified over the whole
/// input. A pattern whose `literals` is empty is always-on and is verified on
/// every scan.
pub(crate) struct Pattern {
  /// The required literals (OR semantics), normalized.
  pub(crate) literals: Vec<Vec<u8>>,
  /// The neighborhood-window bounds, when the pattern is windowable.
  pub(crate) window: Option<LitWindow>,
}

impl Pattern {
  /// Builds the compile-time state of one pattern.
  ///
  /// A single exact (never case-folded) HIR parse drives every analysis:
  /// literal extraction, width and window. Case-insensitive groups keep the
  /// exact parse for literals (ASCII-lower-cased afterwards) but never
  /// window: folding can change the matched byte width (e.g. a non-ASCII
  /// rune folding to a longer form), so such patterns verify over the whole
  /// input instead.
  pub(crate) fn compile(
    expression: &str,
    case_insensitive: bool,
    dot_all: bool,
    multiline: bool,
    min_literal_len: usize,
    index: usize,
  ) -> Result<Self, EngineError> {
    let hir = parse(expression, false, dot_all, multiline, index)?;
    let raw_literals = required_literals(&hir, min_literal_len);
    let literals = if case_insensitive {
      ascii_safe_literals(&raw_literals)
    } else {
      raw_literals
    };
    let window = if case_insensitive {
      None
    } else {
      compute_window(&hir)
    };
    Ok(Self { literals, window })
  }
}

/// Parses `expression` into HIR under the given group flags (case-folding
/// disabled, so the tree is the exact form used for literal extraction).
fn parse(
  expression: &str,
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
  index: usize,
) -> Result<Hir, EngineError> {
  let mut builder = regex_syntax::ParserBuilder::new();
  builder.case_insensitive(case_insensitive);
  builder.dot_matches_new_line(dot_all);
  builder.multi_line(multiline);
  let mut parser = builder.build();
  parser.parse(expression).map_err(|err| EngineError::Parse {
    index,
    message: err.to_string(),
  })
}
