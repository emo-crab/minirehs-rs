use std::sync::Arc;

use crate::backend::ScanPlan;
use crate::errors::Result;

use crate::Match;
use crate::info::GroupInfo;
use crate::options::Options;
use crate::pattern_info::PatternInfo;

/// 一次编译、一起扫描的正则集合。
///
/// group 是 Go 上游 `BuildGroup` 产物的 Rust 对应物：成百上千条模式
/// 统一为不可变数据库，一条输入扫描一次，报告哪些模式命中。group
/// 构建后不可变，可安全跨线程共享。
#[derive(Clone)]
pub struct Group {
  patterns: Vec<String>,
  pattern_infos: Vec<PatternInfo>,
  options: Options,
  /// 每次扫描都需验证的模式数（无可用字面量）；`num_always_on`。
  always_on: usize,
  plan: Arc<dyn ScanPlan>,
}

impl Group {
  /// 把 `patterns` 编译为可复用的 group。
  ///
  /// 未给模式时失败于 [`Error::EmptyPatterns`](crate::Error)；选中的后端
  /// 无法编译第一条模式时失败于后端编译错误（携带零基索引）。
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

  /// 从已编译的各部件重组 group（镜像加载路径使用，跳过重新运行后端
  /// 编译器）。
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

  /// group 的编译选项（生效值，即构建时传入的）。
  pub(crate) fn options(&self) -> &Options {
    &self.options
  }

  /// group 已编译的扫描计划。
  pub(crate) fn plan(&self) -> &Arc<dyn ScanPlan> {
    &self.plan
  }

  /// 把本 group 的编译状态导出为 `.rehs` 镜像。
  ///
  /// 镜像携带后端的机器态（`mvs` 为每条模式的 NFA、必需字面量与锚定；
  /// `engine` 为字面量与窗口）以及逐字保留的表达式。per_pattern 后端
  /// 没有可导出的机器态，失败于 [`Error::ImageUnsupported`](crate::Error)。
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

  /// 把 `.rehs` 镜像加载为 group，跳过纯 Rust 分析。
  ///
  /// 损坏或不兼容的镜像是显式 [`Error`](crate::Error)（`ImageCorrupt` /
  /// `ImageIncompatible`），绝不 panic。共享 regex 匹配器在加载时重建。
  pub fn load_image(data: &[u8]) -> crate::Result<Self> {
    let (header, patterns, machines) = crate::image::decode(data)?;
    let options = header.options();
    if patterns.is_empty() {
      return Err(crate::Error::EmptyPatterns);
    }
    // 记录的 identity 必须与解码出的表达式和选项一致；否则机器 blob
    // 与本次输入不对应。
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

  /// 从磁盘缓存加载 group；未命中时编译并写入缓存。
  ///
  /// 缓存文件以编译 identity 为键：任何表达式、模式顺序或任何生效选项
  /// 变化都会未命中。损坏或不兼容的缓存文件回退为重新编译（并替换该
  /// 文件）；返回的 group 与全新构建完全一致。文件布局与原子性保证见
  /// `IMAGE_FORMAT.md`。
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
      // 存在但无法加载的缓存条目已被 `cache::read` 删除；
      // 落到重新编译。
      if let Ok(group) = Self::load_image(&bytes) {
        return Ok(group);
      }
    }
    let group = Self::build(patterns.clone(), options.clone())?;
    let image = group.marshal_image()?;
    crate::image::cache::write(cache_dir, identity, &image)?;
    Ok(group)
  }

  /// 是否有任何模式在 `data` 中命中（存在性；首个命中即停）。
  pub fn match_any(&self, data: &str) -> bool {
    // 扫描在 handler 停止（即首个命中）时报告 `false`。
    !self.plan.scan(data, &mut |_| false)
  }

  /// `data` 的全部命中，按模式顺序、再按偏移升序。
  pub fn find(&self, data: &str) -> Vec<Match> {
    let mut out = Vec::new();
    self.plan.scan(data, &mut |m| {
      out.push(m);
      true
    });
    out
  }

  /// 命中模式的索引，按首次命中顺序去重。
  pub fn matched_indexes(&self, data: &str) -> Vec<usize> {
    dedup_indexes(&self.find(data))
  }

  /// 命中模式的表达式，按首次命中顺序去重。
  pub fn matched_patterns(&self, data: &str) -> Vec<&str> {
    self
      .matched_indexes(data)
      .into_iter()
      .map(|i| self.patterns[i].as_str())
      .collect()
  }

  /// 命中总数，统计每条模式的每一条命中。
  pub fn count(&self, data: &str) -> usize {
    self.find(data).len()
  }

  /// 把 `data` 的命中流式交给 `handler`。
  ///
  /// `handler` 返回 `false` 时扫描立即停止。
  pub fn scan(&self, data: &str, mut handler: impl FnMut(&Match) -> bool) {
    self.plan.scan(data, &mut |m| handler(&m));
  }

  /// 全部已编译模式表达式，按编译顺序。
  pub fn patterns(&self) -> &[String] {
    &self.patterns
  }

  /// 每条模式的编译期信息，按编译顺序。
  pub fn patterns_info(&self) -> &[PatternInfo] {
    &self.pattern_infos
  }

  /// 零基 `index` 处模式的编译期信息。
  pub fn pattern_info(&self, index: usize) -> &PatternInfo {
    &self.pattern_infos[index]
  }

  /// 本 group 的模式数量。
  pub fn len(&self) -> usize {
    self.patterns.len()
  }

  /// 本 group 是否不含任何模式。
  pub fn is_empty(&self) -> bool {
    self.patterns.is_empty()
  }

  /// 本 group 的编译期元数据。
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

/// `hits` 去重后的命中模式索引，按首次命中顺序。
fn dedup_indexes(hits: &[Match]) -> Vec<usize> {
  let mut out = Vec::new();
  for m in hits {
    if !out.contains(&m.pattern) {
      out.push(m.pattern);
    }
  }
  out
}
