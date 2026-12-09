use std::sync::Arc;

use crate::Match;
use crate::Options;
use crate::errors::Error;
use crate::pattern_info::Anchor;

/// 匹配后端实现的内部契约。
///
/// 后端把一个 group 的模式一次编译为不可变的 `Send + Sync` 计划，随后供
/// 任意多个对同一 group 的并发扫描共享。
pub(crate) trait Backend: Send + Sync {
  /// 把 group 的模式编译为可直接扫描的计划。
  ///
  /// `pattern_index` 随错误转发，以便在编译输入中定位失败的表达式。
  fn compile(
    &self,
    options: &Options,
    patterns: &[String],
    pattern_index: usize,
  ) -> std::result::Result<CompiledPlan, Error>;
}

/// [`Backend::compile`] 的产物：可扫描计划、常驻模式数、逐模式锚定标志。
pub(crate) type CompiledPlan = (Arc<dyn ScanPlan>, usize, Vec<Anchor>);

/// 由 [`Backend`] 产出的已编译 group 计划。
pub(crate) trait ScanPlan: Send + Sync {
  /// 扫描 `data`，把每条命中转发给 `handler`。
  ///
  /// `handler` 请求提前终止时返回 `false`，扫描完整跑完返回 `true`。
  fn scan(&self, data: &str, handler: &mut dyn FnMut(Match) -> bool) -> bool;

  /// 镜像机器 blob 形式的编译机器态；无法导出镜像的后端（per_pattern
  /// oracle）返回 `None`。
  fn machines(&self) -> Option<Vec<u8>>;
}
