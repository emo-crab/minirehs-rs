use crate::Group;

/// 一次扫描报告的一条模式命中。
///
/// `from`/`to` 是输入中的字节偏移，半开区间 `[from, to)`。仅存在性
/// group（以及后端无法定位的命中）为 `None`：Go 上游对同一批命中
/// 报告 `From`/`To` 等于 `-1`，因此 `None` 与 `-1` 是同一哨兵。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Match {
  /// 命中模式在编译输入中的零基索引。
  pub pattern: usize,
  /// 命中起始字节偏移；仅上报存在性时为 `None`。
  pub from: Option<usize>,
  /// 命中结束字节偏移（不含）；仅上报存在性时为 `None`。
  pub to: Option<usize>,
}

impl Match {
  /// 命中模式的表达式，由报告该命中的 group 解析。
  pub fn pattern_str<'g>(&self, group: &'g Group) -> &'g str {
    &group.patterns()[self.pattern]
  }

  /// 命中的输入切片。
  ///
  /// 仅存在性的命中不携带偏移，返回空串：Go 上游对同一批命中报告
  /// `Value: ""`。
  pub fn value<'i>(&self, input: &'i str) -> &'i str {
    match (self.from, self.to) {
      (Some(from), Some(to)) if from <= to && to <= input.len() => &input[from..to],
      _ => "",
    }
  }
}
