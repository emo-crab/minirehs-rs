mod image;
mod scan;

use std::sync::Arc;

use crate::backend::ScanPlan;
use crate::errors::Result;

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
