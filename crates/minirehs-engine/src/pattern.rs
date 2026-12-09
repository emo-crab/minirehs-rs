use regex_syntax::hir::Hir;

use crate::errors::EngineError;
use crate::literals::ascii_safe_literals;
use crate::literals::required_literals;
use crate::windows::LitWindow;
use crate::windows::compute_window;

/// engine 计划中一条模式的编译期状态。
///
/// `literals` 是必需字面量（OR 语义），已归一化（大小写不敏感 group
/// 做 ASCII 小写化）并在模式内去重；它们喂给 group 级预过滤。`window`
/// 只在模式可在有界邻域窗口内验证时为 `Some`（绝不大小写不敏感、
/// 宽度有界、无零宽断言、不能匹配空串）；否则为 `None`，模式在整个
/// 输入上验证。`literals` 为空的模式是常驻模式，每次扫描都验证。
pub(crate) struct Pattern {
  /// 必需字面量（OR 语义），已归一化。
  pub(crate) literals: Vec<Vec<u8>>,
  /// 邻域窗口边界（模式可窗口化时）。
  pub(crate) window: Option<LitWindow>,
}

impl Pattern {
  /// 构建一条模式的编译期状态。
  ///
  /// 单次精确（绝不折叠）的 HIR 解析驱动全部分析：字面量提取、宽度与
  /// 窗口。大小写不敏感 group 的字面量保留精确解析（随后 ASCII 小写化），
  /// 但绝不窗口化：折叠可能改变匹配的字节宽度（如非 ASCII rune 折叠成
  /// 更长的形式），因此这类模式改为在整个输入上验证。
  pub(crate) fn compile(
    expression: &str,
    case_insensitive: bool,
    dot_all: bool,
    multiline: bool,
    min_literal_len: usize,
    index: usize,
  ) -> Result<Self, EngineError> {
    let hir = parse(expression, false, dot_all, multiline, index)?;
    let raw_literals = required_literals(&hir, min_literal_len);
    let literals = if case_insensitive {
      ascii_safe_literals(&raw_literals)
    } else {
      raw_literals
    };
    let window = if case_insensitive {
      None
    } else {
      compute_window(&hir)
    };
    Ok(Self { literals, window })
  }
}

/// 在给定 group 标志下把 `expression` 解析为 HIR（禁用大小写折叠，
/// 因此该树是用于字面量提取的精确形式）。
fn parse(
  expression: &str,
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
  index: usize,
) -> Result<Hir, EngineError> {
  let mut builder = regex_syntax::ParserBuilder::new();
  builder.case_insensitive(case_insensitive);
  builder.dot_matches_new_line(dot_all);
  builder.multi_line(multiline);
  let mut parser = builder.build();
  parser.parse(expression).map_err(|err| EngineError::Parse {
    index,
    message: err.to_string(),
  })
}
