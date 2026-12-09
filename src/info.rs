use crate::options::Backend;

/// group 的编译期元数据。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupInfo {
  /// group 编译所用的后端。
  pub backend: Backend,
  /// group 中的模式数量。
  pub num_patterns: usize,
  /// 每次扫描都要运行、不经预过滤的模式数。
  ///
  /// per_pattern 后端不做任何预过滤，所有模式都计入常驻。
  pub num_always_on: usize,
}
