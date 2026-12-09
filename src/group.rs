use std::sync::Arc;

use crate::backend::ScanPlan;
use crate::errors::Result;

use crate::Match;
use crate::info::GroupInfo;
use crate::options::Options;
use crate::pattern_info::PatternInfo;

/// A set of regular expressions compiled once and scanned together.
///
/// The group is the Rust counterpart of the Go upstream `BuildGroup` product:
/// hundreds or thousands of patterns are unified into an immutable database,
/// and one input is scanned once to report which patterns hit. The group is
/// immutable after build and safe to share across threads.
#[derive(Clone)]
pub struct Group {
  patterns: Vec<String>,
  pattern_infos: Vec<PatternInfo>,
  options: Options,
  /// Patterns verified on every scan (no usable literal); `num_always_on`.
  always_on: usize,
  plan: Arc<dyn ScanPlan>,
}

impl Group {
  /// Compiles `patterns` into a reusable group.
  ///
  /// Fails with [`Error::EmptyPatterns`](crate::Error) when no pattern is
  /// given and with a backend compile error (carrying the zero-based index)
  /// for the first pattern the selected backend cannot compile.
  pub fn build(
    patterns: impl IntoIterator<Item = impl AsRef<str>>,
    options: Options,
  ) -> Result<Self> {
    let patterns: Vec<String> = patterns
      .into_iter()
      .map(|p| p.as_ref().to_owned())
      .collect();
    let (plan, always_on, pattern_infos) = crate::backends::compile_group(&patterns, &options)?;
    Ok(Self {
      patterns,
      pattern_infos,
      options,
      always_on,
      plan,
    })
  }

  /// Reassembles a group from already-compiled parts (used by the image load
  /// path, which skips re-running the backend compiler).
  pub(crate) fn from_parts(
    patterns: Vec<String>,
    options: Options,
    always_on: usize,
    pattern_infos: Vec<PatternInfo>,
    plan: Arc<dyn ScanPlan>,
  ) -> Self {
    Self {
      patterns,
      pattern_infos,
      options,
      always_on,
      plan,
    }
  }

  /// The group's compile options (effective, as supplied at build).
  pub(crate) fn options(&self) -> &Options {
    &self.options
  }

  /// The group's compiled scan plan.
  pub(crate) fn plan(&self) -> &Arc<dyn ScanPlan> {
    &self.plan
  }

  /// Exports this group's compiled state into a `.rehs` image.
  ///
  /// The image carries the backend's machine state (each pattern's NFA,
  /// required literals and anchoring for `mvs`; literals and windows for
  /// `engine`) plus the expressions verbatim. The per_pattern backend has no
  /// machine to export and fails with [`Error::ImageUnsupported`](crate::Error).
  pub fn marshal_image(&self) -> crate::Result<Vec<u8>> {
    let options = self.options();
    let machines = self
      .plan()
      .machines()
      .ok_or_else(|| crate::Error::ImageUnsupported {
        backend: options.backend().to_string(),
      })?;
    let header = crate::image::format::Header {
      backend: options.backend(),
      flags: crate::image::format::flags_of(options),
      min_literal_len: options.min_literal_len() as u32,
      n_patterns: self.len() as u32,
      identity: crate::image::format::identity_of(self.patterns(), options),
    };
    crate::image::encode(&header, &machines, self.patterns())
  }

  /// Loads a `.rehs` image into a group, skipping the pure-Rust analysis.
  ///
  /// A corrupt or incompatible image is an explicit
  /// [`Error`](crate::Error) (`ImageCorrupt` / `ImageIncompatible`), never a
  /// panic. The shared regex matcher is rebuilt on load.
  pub fn load_image(data: &[u8]) -> crate::Result<Self> {
    let (header, patterns, machines) = crate::image::decode(data)?;
    let options = header.options();
    if patterns.is_empty() {
      return Err(crate::Error::EmptyPatterns);
    }
    // The recorded identity must match the decoded expressions and options;
    // otherwise the machine blob does not correspond to this input.
    if crate::image::format::identity_of(&patterns, &options) != header.identity {
      return Err(crate::Error::ImageCorrupt {
        reason: "identity mismatch: image does not correspond to its expressions and options"
          .to_owned(),
      });
    }
    let (plan, always_on, anchors) = crate::backends::load_plan(&patterns, &options, &machines)?;
    let pattern_infos = patterns
      .iter()
      .zip(anchors.iter())
      .map(|(expression, anchored)| PatternInfo {
        expression: expression.clone(),
        case_insensitive: options.case_insensitive_enabled(),
        dot_all: options.dot_all_enabled(),
        multiline: options.multiline_enabled(),
        anchored: *anchored,
      })
      .collect();
    Ok(Self::from_parts(
      patterns,
      options,
      always_on,
      pattern_infos,
      plan,
    ))
  }

  /// Loads a group from a disk cache, compiling and writing the cache on a
  /// miss.
  ///
  /// The cache file is keyed by the compile identity, so a change to any
  /// expression, the pattern order, or any effective option misses. A corrupt
  /// or incompatible cache file falls back to a recompile (and is replaced);
  /// the returned group is identical to a fresh build. See `IMAGE_FORMAT.md`
  /// for the file layout and atomicity guarantees.
  pub fn load_or_compile(
    cache_dir: &std::path::Path,
    patterns: impl IntoIterator<Item = impl AsRef<str>>,
    options: Options,
  ) -> crate::Result<Self> {
    let patterns: Vec<String> = patterns
      .into_iter()
      .map(|p| p.as_ref().to_owned())
      .collect();
    let identity = crate::image::format::identity_of(&patterns, &options);
    if let Some(bytes) = crate::image::cache::read(cache_dir, identity)? {
      // A present-but-unloadable cache entry was removed by `cache::read`;
      // fall through to recompile.
      if let Ok(group) = Self::load_image(&bytes) {
        return Ok(group);
      }
    }
    let group = Self::build(patterns.clone(), options.clone())?;
    let image = group.marshal_image()?;
    crate::image::cache::write(cache_dir, identity, &image)?;
    Ok(group)
  }

  /// Whether any pattern hits in `data` (existence; stops at the first hit).
  pub fn match_any(&self, data: &str) -> bool {
    // The scan reports `false` when the handler stops, i.e. on the first hit.
    !self.plan.scan(data, &mut |_| false)
  }

  /// All hits of `data`, in pattern order then ascending offset order.
  pub fn find(&self, data: &str) -> Vec<Match> {
    let mut out = Vec::new();
    self.plan.scan(data, &mut |m| {
      out.push(m);
      true
    });
    out
  }

  /// Indices of the patterns that hit, deduplicated in first-hit order.
  pub fn matched_indexes(&self, data: &str) -> Vec<usize> {
    dedup_indexes(&self.find(data))
  }

  /// Expressions of the patterns that hit, deduplicated in first-hit order.
  pub fn matched_patterns(&self, data: &str) -> Vec<&str> {
    self
      .matched_indexes(data)
      .into_iter()
      .map(|i| self.patterns[i].as_str())
      .collect()
  }

  /// Total number of hits, counting every hit of every pattern.
  pub fn count(&self, data: &str) -> usize {
    self.find(data).len()
  }

  /// Streams hits of `data` into `handler`.
  ///
  /// The scan stops as soon as `handler` returns `false`.
  pub fn scan(&self, data: &str, mut handler: impl FnMut(&Match) -> bool) {
    self.plan.scan(data, &mut |m| handler(&m));
  }

  /// All compiled pattern expressions, in compile order.
  pub fn patterns(&self) -> &[String] {
    &self.patterns
  }

  /// Compile-time information for every pattern, in compile order.
  pub fn patterns_info(&self) -> &[PatternInfo] {
    &self.pattern_infos
  }

  /// Compile-time information for the pattern at zero-based `index`.
  pub fn pattern_info(&self, index: usize) -> &PatternInfo {
    &self.pattern_infos[index]
  }

  /// The number of patterns in this group.
  pub fn len(&self) -> usize {
    self.patterns.len()
  }

  /// Whether this group holds no pattern.
  pub fn is_empty(&self) -> bool {
    self.patterns.is_empty()
  }

  /// Compile-time metadata of this group.
  pub fn info(&self) -> GroupInfo {
    GroupInfo {
      backend: self.options.backend(),
      num_patterns: self.len(),
      num_always_on: self.always_on,
    }
  }
}

impl std::fmt::Debug for Group {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_struct("Group")
      .field("patterns", &self.patterns)
      .field("options", &self.options)
      .finish()
  }
}

/// The deduplicated hit-pattern indices of `hits`, in first-hit order.
fn dedup_indexes(hits: &[Match]) -> Vec<usize> {
  let mut out = Vec::new();
  for m in hits {
    if !out.contains(&m.pattern) {
      out.push(m.pattern);
    }
  }
  out
}
