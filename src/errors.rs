use thiserror::Error;

use minirehs_engine::EngineError;
use minirehs_mvs::MvsError;
use minirehs_per_pattern::PerPatternError;

/// minirehs 公共 API 的错误类型。
#[derive(Debug, Error)]
pub enum Error {
  /// group 未提供任何模式。
  #[error("empty pattern list")]
  EmptyPatterns,

  /// 某个模式表达式为空。
  #[error("pattern {index}: empty expression")]
  EmptyExpression {
    /// 失败模式的零基索引。
    index: usize,
  },

  /// 某个模式表达式无法被选中的后端编译。
  #[error(transparent)]
  Backend(#[from] PerPatternError),

  /// 请求的后端尚未实现。
  #[error("backend '{backend}' is not available in this release")]
  BackendNotImplemented {
    /// 请求的后端名。
    backend: String,
  },

  /// 某个模式无法被 mvs 后端编译。
  #[error(transparent)]
  Mvs(#[from] MvsError),

  /// 某个模式无法被 engine 后端编译。
  #[error(transparent)]
  Engine(#[from] EngineError),

  /// 选中的后端无法产出或消费编译镜像。
  #[error("image: backend '{backend}' does not support compile images")]
  ImageUnsupported {
    /// 后端的规范名。
    backend: String,
  },

  /// 镜像的版本或特性位不受本构建支持。
  #[error("image: incompatible: {reason}")]
  ImageIncompatible {
    /// 不兼容原因的人类可读说明。
    reason: String,
  },

  /// 镜像未通过完整性检查（magic、长度或 CRC）。
  #[error("image: corrupt: {reason}")]
  ImageCorrupt {
    /// 完整性失败原因的人类可读说明。
    reason: String,
  },

  /// 磁盘缓存文件无法读取或写入。
  #[error("image cache I/O: {reason}")]
  ImageIo {
    /// 底层 I/O 消息。
    reason: String,
  },
}

/// 公共 API 的便捷结果类型别名。
pub type Result<T> = std::result::Result<T, Error>;
