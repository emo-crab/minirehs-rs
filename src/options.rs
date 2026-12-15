use std::fmt;

/// 匹配后端。
///
/// `Mvs` 为默认：Glushkov 位并行 NFA + 字面量预过滤。`Engine`（Teddy
/// 风格多字面量预过滤 + 邻域窗口验证）是扫描路径后端；它共享同一条
/// 精确的 `regex` 命中上报路径，因此所有后端的命中集合逐字节一致。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Backend {
  /// 用 `regex` crate 逐条匹配（RE2 语义）：每条模式都在整个输入上
  /// 全量扫描，无预过滤——名字即描述该行为。
  ///
  /// 对应 Go 上游的 `stdlibBackend`（Tier 4 逐条匹配后端）。承担正确性
  /// 兜底、差分测试 oracle 与性能基线三个角色。
  PerPattern,
  /// Glushkov 位并行 NFA + 字面量预过滤（默认）。
  #[default]
  Mvs,
  /// Teddy 风格多字面量预过滤 + 邻域窗口验证（附标量 Aho-Corasick
  /// 参考路径）。
  Engine,
}

impl fmt::Display for Backend {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    f.write_str(self.as_str())
  }
}

impl Backend {
  /// 后端的规范名。
  pub fn as_str(&self) -> &'static str {
    match self {
      Self::PerPattern => "per_pattern",
      Self::Mvs => "mvs",
      Self::Engine => "engine",
    }
  }
}

/// [`Group::build`](crate::Group::build) 的选项。
///
/// 所有字段的默认值均与 Go 上游一致：不覆盖任何标志、精确偏移上
/// 报、`min_literal_len` 为 2、mvs 后端。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
  existence_only: bool,
  min_literal_len: usize,
  backend: Backend,
}

impl Default for Options {
  fn default() -> Self {
    Self {
      case_insensitive: false,
      dot_all: false,
      multiline: false,
      existence_only: false,
      min_literal_len: 2,
      backend: Backend::default(),
    }
  }
}

impl Options {
  /// 以全部默认值创建选项。
  pub fn new() -> Self {
    Self::default()
  }

  /// 大小写不敏感匹配；等价于给每条模式加 `(?i)` 前缀。
  pub fn case_insensitive(mut self, enable: bool) -> Self {
    self.case_insensitive = enable;
    self
  }

  /// 让 `.` 匹配换行；等价于给每条模式加 `(?s)` 前缀。
  pub fn dot_all(mut self, enable: bool) -> Self {
    self.dot_all = enable;
    self
  }

  /// 让 `^`/`$` 匹配行首/行尾而非仅文本两端；等价于给每条模式加
  /// `(?m)` 前缀。
  pub fn multiline(mut self, enable: bool) -> Self {
    self.multiline = enable;
    self
  }

  /// 仅报告哪些模式命中，不带精确偏移。
  ///
  /// 命中模式的命中不携带偏移（`from`/`to` 为 `None`；Go 上游对同一
  /// 批命中报告 `From`/`To` 为 `-1`）。
  pub fn existence_only(mut self, enable: bool) -> Self {
    self.existence_only = enable;
    self
  }

  /// 预过滤后端的必需字面量最小长度。
  ///
  /// 只影响预过滤精度；per_pattern 后端忽略该值。
  pub fn with_min_literal_len(mut self, len: usize) -> Self {
    self.min_literal_len = len;
    self
  }

  /// 选择匹配后端。
  pub fn with_backend(mut self, backend: Backend) -> Self {
    self.backend = backend;
    self
  }

  /// 模式是否大小写不敏感匹配。
  pub fn case_insensitive_enabled(&self) -> bool {
    self.case_insensitive
  }

  /// `.` 是否匹配换行。
  pub fn dot_all_enabled(&self) -> bool {
    self.dot_all
  }

  /// `^`/`$` 是否匹配行边界。
  pub fn multiline_enabled(&self) -> bool {
    self.multiline
  }

  /// 命中是否仅上报存在性（无偏移）。
  pub fn existence_only_enabled(&self) -> bool {
    self.existence_only
  }

  /// 必需字面量最小长度。
  pub fn min_literal_len(&self) -> usize {
    self.min_literal_len
  }

  /// 选中的后端。
  pub fn backend(&self) -> Backend {
    self.backend
  }
}
