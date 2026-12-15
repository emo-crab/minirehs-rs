use thiserror::Error;

/// per_pattern 后端的错误类型。
#[derive(Debug, Error)]
pub enum PerPatternError {
  /// 某个模式被 `regex` crate 编译失败。
  ///
  /// `index` 是该模式在编译输入中的位置。
  #[error("pattern {index}: failed to compile regex: {message}")]
  Compile {
    /// 失败模式的零基索引。
    index: usize,
    /// 底层编译器消息。
    message: String,
  },
}

impl PerPatternError {
  /// 失败模式的零基索引。
  pub fn pattern_index(&self) -> usize {
    match self {
      Self::Compile { index, .. } => *index,
    }
  }

  /// 底层编译器消息。
  pub fn message(&self) -> &str {
    match self {
      Self::Compile { message, .. } => message,
    }
  }
}
