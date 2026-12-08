use crate::Group;

/// A single pattern hit reported by a scan.
///
/// `from`/`to` are byte offsets into the scanned input, half-open
/// `[from, to)`. They are `None` for existence-only groups (and for hits the
/// backend cannot locate): the Go upstream reports the same hits with
/// `From`/`To` equal to `-1`, so `None` and `-1` are the same sentinel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
  /// Zero-based index of the hit pattern within the compile input.
  pub pattern: usize,
  /// Hit start byte offset, or `None` when only existence is reported.
  pub from: Option<usize>,
  /// Hit end byte offset (exclusive), or `None` when only existence is
  /// reported.
  pub to: Option<usize>,
}

impl Match {
  /// The pattern's expression, resolved by the group that reported this hit.
  pub fn pattern_str<'g>(&self, group: &'g Group) -> &'g str {
    &group.patterns()[self.pattern]
  }

  /// The matched slice of the scanned input.
  ///
  /// Returns the empty string for existence-only hits, which carry no
  /// offsets: the Go upstream reports `Value: ""` for the same hits.
  pub fn value<'i>(&self, input: &'i str) -> &'i str {
    match (self.from, self.to) {
      (Some(from), Some(to)) if from <= to && to <= input.len() => &input[from..to],
      _ => "",
    }
  }
}
