use crate::errors::Result;
use crate::{Group, Options};

/// One-shot existence check: whether any of `patterns` hits in `data`.
///
/// Compiles a temporary existence-only group, scans, then drops it. Use
/// [`Group::build`] instead when the same rule set is scanned repeatedly.
pub fn match_any(patterns: impl IntoIterator<Item = impl AsRef<str>>, data: &str) -> Result<bool> {
  let group = Group::build(patterns, Options::new().existence_only(true))?;
  Ok(group.match_any(data))
}
