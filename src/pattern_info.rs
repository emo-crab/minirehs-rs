/// The effective compile attributes and a conservative anchoring classification
/// of one pattern in a group.
///
/// Built once at [`Group::build`](crate::Group::build). The group options
/// are applied uniformly, so the flag fields report those effective options.
/// The mvs backend derives anchoring from the parsed HIR (top-level text and
/// line anchors); the per_pattern backend keeps the conservative top-level string
/// classification.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternInfo {
  /// The pattern expression exactly as supplied to the group.
  pub expression: String,
  /// Whether the pattern compiles case-insensitively (group `case_insensitive`).
  pub case_insensitive: bool,
  /// Whether `.` matches newlines (group `dot_all`).
  pub dot_all: bool,
  /// Whether `^`/`$` match line boundaries (group `multiline`).
  pub multiline: bool,
  /// Conservative anchoring classification of the pattern.
  pub anchored: Anchor,
}

/// An anchoring classification of a pattern.
///
/// `Start` means the pattern cannot match before the input (or a line, under
/// multiline), `End` means it cannot match past the end, `Both` means it is
/// pinned to the whole input (or line). The mvs backend derives it from the
/// parsed HIR; the per_pattern backend approximates it from the top-level string.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
  /// No top-level anchor; the pattern may match anywhere.
  #[default]
  None,
  /// Anchored at the start (`^` or `\A`).
  Start,
  /// Anchored at the end (`$` or `\z`).
  End,
  /// Anchored at both start and end.
  Both,
}

impl Anchor {
  /// Builds the classification from the `(anchored_at_start, anchored_at_end)`
  /// flags computed by a backend.
  pub(crate) fn from_parts(start: bool, end: bool) -> Self {
    match (start, end) {
      (true, true) => Self::Both,
      (true, false) => Self::Start,
      (false, true) => Self::End,
      (false, false) => Self::None,
    }
  }
}

impl PatternInfo {
  /// Classifies the top-level anchoring of `expression`.
  ///
  /// A leading `(?...)` flags group (e.g. `(?i)`, `(?ism)`) is ignored before
  /// inspecting the first/last significant character.
  pub(crate) fn from_expression(expression: &str) -> Anchor {
    let body = skip_flags_group(expression);
    let start = body.starts_with('^') || body.starts_with(r"\A");
    let end = body.ends_with('$') || body.ends_with(r"\z");
    Anchor::from_parts(start, end)
  }
}

/// Skips a single leading `(?...)` flags group, returning the rest.
fn skip_flags_group(expression: &str) -> &str {
  let Some(close) = expression
    .strip_prefix("(?")
    .and_then(|rest| rest.find(')'))
  else {
    return expression;
  };
  let inner = &expression[2..2 + close];
  // A pure flags group contains only flag letters (and `?`/`-` for inline
  // negation); otherwise it is a sub-expression, not a flags group.
  let is_flags = !inner.is_empty()
    && inner
      .bytes()
      .all(|b| b.is_ascii_alphanumeric() || b == b'?' || b == b'-');
  if is_flags {
    return &expression[2 + close + 1..];
  }
  expression
}
