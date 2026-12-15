use thiserror::Error;

/// engine 后端的错误类型。
#[derive(Debug, Error)]
pub enum EngineError {
  /// 某个模式无法被 engine 编译器解析为 HIR。
  #[error("pattern {index}: {message}")]
  Parse {
    /// 失败模式的零基索引。
    index: usize,
    /// 底层解析器消息。
    message: String,
  },

  /// 某个模式无法被共享的 `regex` 匹配器编译。
  #[error("pattern {index}: failed to compile regex: {message}")]
  Regex {
    /// 失败模式的零基索引。
    index: usize,
    /// 底层 regex 编译器消息。
    message: String,
  },
}
