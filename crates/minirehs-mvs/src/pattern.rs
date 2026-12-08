use regex_syntax::hir::{Hir, HirKind};

use crate::errors::MvsError;
use crate::nfa::Nfa;

/// The compiled form of one pattern inside the mvs plan.
///
/// Either an `nfa` (the Glushkov bit-parallel automaton, used for the
/// existence fast-path) or, when the pattern is too large or uses an
/// unsupported construct, `None`, in which case the pattern is verified
/// through the shared per-pattern matcher. `literals` feed the group-wide
/// Aho-Corasick prefilter and are already normalized (ASCII lower-cased for
/// case-insensitive groups); a pattern whose `literals` is empty is always-on
/// and is verified on every scan.
pub(crate) struct Pattern {
  /// The bit-parallel NFA, when one could be built for this pattern.
  pub(crate) nfa: Option<Nfa>,
  /// Required literals (OR semantics) for the prefilter, normalized.
  pub(crate) literals: Vec<Vec<u8>>,
  /// Top-level anchoring `(start, end)` for group metadata (text and line
  /// anchors).
  pub(crate) anchors: (bool, bool),
}

impl Pattern {
  /// Builds the compile-time state of one pattern.
  ///
  /// Two HIR parses are used: the group-flagged (case-folded when
  /// `case_insensitive`) HIR drives the NFA, and the exact (never
  /// case-folded) HIR drives literal extraction, so case-insensitive ASCII
  /// literals are still recoverable and only pure-ASCII ones are prefiltered
  /// (non-ASCII case folds differ by bytes and would cause false negatives).
  pub(crate) fn compile(
    expression: &str,
    case_insensitive: bool,
    dot_all: bool,
    multiline: bool,
    min_literal_len: usize,
    index: usize,
  ) -> Result<Self, MvsError> {
    let folded = parse(expression, case_insensitive, dot_all, multiline, index)?;
    let exact = parse(expression, false, dot_all, multiline, index)?;
    let nfa = crate::nfa::build(&folded, MAX_POSITIONS);
    let raw_literals = crate::literal::required_literals(&exact, min_literal_len);
    let literals = if case_insensitive {
      ascii_safe_literals(&raw_literals)
    } else {
      raw_literals
    };
    let anchors = anchoring_of(&folded);
    Ok(Self {
      nfa,
      literals,
      anchors,
    })
  }
}

/// The compile-time position limit for a single pattern's NFA.
pub(crate) const MAX_POSITIONS: usize = 4096;

/// Parses `expression` into HIR under the given group flags.
fn parse(
  expression: &str,
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
  index: usize,
) -> Result<Hir, MvsError> {
  let mut builder = regex_syntax::ParserBuilder::new();
  builder.case_insensitive(case_insensitive);
  builder.dot_matches_new_line(dot_all);
  builder.multi_line(multiline);
  let mut parser = builder.build();
  parser.parse(expression).map_err(|err| MvsError::Parse {
    index,
    message: err.to_string(),
  })
}

/// Keeps only pure-ASCII literals and ASCII-lower-cases them, for use in a
/// case-insensitive group's prefilter.
///
/// A non-ASCII literal is dropped (the pattern degrades to always-on for the
/// prefilter): its case folds differ by bytes (e.g. `e`/`E`), so an
/// ASCII-lower-cased scan could miss them. ASCII literals match under
/// ASCII-lower-casing of the data exactly as the case-folded NFA does.
fn ascii_safe_literals(literals: &[Vec<u8>]) -> Vec<Vec<u8>> {
  let mut out = Vec::with_capacity(literals.len());
  for lit in literals {
    if lit.iter().any(|&b| b >= 0x80) {
      continue;
    }
    let mut lowered = lit.clone();
    for b in lowered.iter_mut() {
      if (*b as char).is_ascii_uppercase() {
        *b = b.to_ascii_lowercase();
      }
    }
    out.push(lowered);
  }
  out
}

pub(crate) fn is_start_text_look(node: &Hir) -> bool {
  matches!(node.kind(), HirKind::Look(regex_syntax::hir::Look::Start))
}

pub(crate) fn is_end_text_look(node: &Hir) -> bool {
  matches!(node.kind(), HirKind::Look(regex_syntax::hir::Look::End))
}

/// Classifies the top-level anchoring of a HIR tree for reporting.
///
/// Broader than the NFA's own anchor handling: both text anchors (always) and
/// line anchors (under multiline) count. Only the leading/trailing nodes of a
/// top-level concatenation are inspected.
pub(crate) fn anchoring_of(hir: &Hir) -> (bool, bool) {
  use regex_syntax::hir::Look;
  let (head, tail) = match hir.kind() {
    HirKind::Concat(subs) if subs.len() >= 2 => (subs.first(), subs.last()),
    HirKind::Concat(subs) => (subs.first(), subs.first()),
    _ => (Some(hir), Some(hir)),
  };
  let start = head.is_some_and(|n| {
    matches!(
      n.kind(),
      HirKind::Look(look) if matches!(look, Look::Start | Look::StartLF | Look::StartCRLF)
    )
  });
  let end = tail.is_some_and(|n| {
    matches!(
      n.kind(),
      HirKind::Look(look) if matches!(look, Look::End | Look::EndLF | Look::EndCRLF)
    )
  });
  (start, end)
}
