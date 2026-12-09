/// 一条模式在 group 中的生效编译属性与保守锚定分类。
///
/// 在 [`Group::build`](crate::Group::build) 时构建一次。group 选项
/// 统一生效，因此标志字段报告的是生效选项。mvs 后端从解析出的 HIR
/// 推导锚定（顶层文本与行锚点）；per_pattern 后端保持保守的顶层
/// 字符串分类。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PatternInfo {
  /// 模式表达式，与传入 group 的原文一致。
  pub expression: String,
  /// 模式是否按大小写不敏感编译（group `case_insensitive`）。
  pub case_insensitive: bool,
  /// `.` 是否匹配换行（group `dot_all`）。
  pub dot_all: bool,
  /// `^`/`$` 是否匹配行边界（group `multiline`）。
  pub multiline: bool,
  /// 模式的保守锚定分类。
  pub anchored: Anchor,
}

/// 模式的锚定分类。
///
/// `Start` 表示模式不可能匹配在输入起点之前（multiline 下为行起点
/// 之前），`End` 表示不可能越过输入终点，`Both` 表示钉死在整个输入
/// （或整行）上。mvs 后端从解析出的 HIR 推导；per_pattern 后端从
/// 顶层字符串近似。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
  /// 无顶层锚点；模式可在任意位置匹配。
  #[default]
  None,
  /// 起点锚定（`^` 或 `\A`）。
  Start,
  /// 终点锚定（`$` 或 `\z`）。
  End,
  /// 起点与终点均锚定。
  Both,
}

impl Anchor {
  /// 由后端计算出的 `(anchored_at_start, anchored_at_end)` 标志构建
  /// 分类。
  pub(crate) fn from_parts(start: bool, end: bool) -> Self {
    match (start, end) {
      (true, true) => Self::Both,
      (true, false) => Self::Start,
      (false, true) => Self::End,
      (false, false) => Self::None,
    }
  }
}

impl PatternInfo {
  /// 分类 `expression` 的顶层锚定。
  ///
  /// 检查首/末个实质字符之前，先忽略前导的 `(?...)` 标志组（如
  /// `(?i)`、`(?ism)`）。
  pub(crate) fn from_expression(expression: &str) -> Anchor {
    let body = skip_flags_group(expression);
    let start = body.starts_with('^') || body.starts_with(r"\A");
    let end = body.ends_with('$') || body.ends_with(r"\z");
    Anchor::from_parts(start, end)
  }
}

/// 跳过单个前导 `(?...)` 标志组，返回其余部分。
fn skip_flags_group(expression: &str) -> &str {
  let Some(close) = expression
    .strip_prefix("(?")
    .and_then(|rest| rest.find(')'))
  else {
    return expression;
  };
  let inner = &expression[2..2 + close];
  // 纯标志组只含标志字母（以及内联取反用的 `?`/`-`）；否则它是子
  // 表达式，不是标志组。
  let is_flags = !inner.is_empty()
    && inner
      .bytes()
      .all(|b| b.is_ascii_alphanumeric() || b == b'?' || b == b'-');
  if is_flags {
    return &expression[2 + close + 1..];
  }
  expression
}
