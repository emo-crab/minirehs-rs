use std::sync::Arc;

use crate::Match;
use crate::Options;
use crate::errors::Error;
use crate::pattern_info::Anchor;

/// The internal contract a matching backend implements.
///
/// A backend compiles the patterns of one group, once, into an immutable
/// `Send + Sync` plan that is then shared across any number of concurrent
/// scans of the same group.
pub(crate) trait Backend: Send + Sync {
  /// Compiles the group's patterns into a scan-ready plan.
  ///
  /// `pattern_index` is forwarded into errors so a failing expression can be
  /// located in the compile input.
  fn compile(
    &self,
    options: &Options,
    patterns: &[String],
    pattern_index: usize,
  ) -> std::result::Result<CompiledPlan, Error>;
}

/// The product of [`Backend::compile`]: the scan-ready plan, the number of
/// always-on patterns and the per-pattern anchoring flags.
pub(crate) type CompiledPlan = (Arc<dyn ScanPlan>, usize, Vec<Anchor>);

/// A compiled group plan produced by a [`Backend`].
pub(crate) trait ScanPlan: Send + Sync {
  /// Scans `data`, forwarding every hit to `handler`.
  ///
  /// Returns `false` when `handler` requested early termination, `true` when
  /// the scan ran to completion.
  fn scan(&self, data: &str, handler: &mut dyn FnMut(Match) -> bool) -> bool;

  /// The compiled machine state in the image machine-blob form, or `None` for
  /// a backend that cannot be exported to an image (the per_pattern oracle).
  fn machines(&self) -> Option<Vec<u8>>;
}
