use minirehs_per_pattern::{LitWindow, compute_window};
use regex_syntax::hir::{Hir, HirKind};

use crate::errors::MvsError;

/// mvs 计划中一条模式的编译形式。
///
/// `literals` 是必需字面量（OR 语义），喂给 group 级 Aho-Corasick
/// 预过滤，已归一化（大小写不敏感 group 做了 ASCII 小写化）；`literals`
/// 为空的模式是常驻模式，每次扫描都验证。命中判定与精确偏移由共享
/// `regex` 匹配器提供。`window` 只在模式可窗口化时（绝不大小写不敏感、
/// 宽度有界、无零宽断言、不能匹配空串）为 `Some`。
pub(crate) struct Pattern {
  /// 供预过滤的必需字面量（OR 语义），已归一化。
  pub(crate) literals: Vec<Vec<u8>>,
  /// 供 group 元数据的顶层锚定 `(start, end)`（文本与行锚点）。
  pub(crate) anchors: (bool, bool),
  /// 邻域窗口边界（模式可窗口化时）。
  pub(crate) window: Option<LitWindow>,
}

impl Pattern {
  /// 构建一条模式的编译期状态。
  ///
  /// 单次精确（绝不折叠）的 HIR 解析驱动字面量提取与锚定分类：大小写
  /// 不敏感模式中的 ASCII 字面量仍可恢复，且只有纯 ASCII 字面量参与
  /// 预过滤（非 ASCII 的大小写折叠按字节不同，会造成漏报）。锚点
  /// （`^`/`$`/`\A`/`\z` 等 Look 节点）不受大小写折叠影响，故精确
  /// 解析即可分类。
  pub(crate) fn compile(
    expression: &str,
    case_insensitive: bool,
    dot_all: bool,
    multiline: bool,
    min_literal_len: usize,
    index: usize,
  ) -> Result<Self, MvsError> {
    let exact = parse(expression, false, dot_all, multiline, index)?;
    let raw_literals = crate::literal::required_literals(&exact, min_literal_len);
    let literals = if case_insensitive {
      ascii_safe_literals(&raw_literals)
    } else {
      raw_literals
    };
    let anchors = anchoring_of(&exact);
    // 折叠可能改变匹配字节宽度，因此大小写不敏感模式不窗口化。
    let window = if case_insensitive {
      None
    } else {
      compute_window(&exact)
    };
    Ok(Self {
      literals,
      anchors,
      window,
    })
  }
}

/// 在给定 group 标志下把 `expression` 解析为 HIR。
fn parse(
  expression: &str,
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
  index: usize,
) -> Result<Hir, MvsError> {
  let mut builder = regex_syntax::ParserBuilder::new();
  builder.case_insensitive(case_insensitive);
  builder.dot_matches_new_line(dot_all);
  builder.multi_line(multiline);
  let mut parser = builder.build();
  parser.parse(expression).map_err(|err| MvsError::Parse {
    index,
    message: err.to_string(),
  })
}

/// 只保留纯 ASCII 字面量并做 ASCII 小写化，供大小写不敏感 group
/// 的预过滤使用。
///
/// 非 ASCII 字面量被丢弃（该模式对预过滤而言降级为常驻）：其大小写
/// 折叠按字节不同（如 `e`/`E`），ASCII 小写化扫描可能漏掉它们。ASCII
/// 字面量在数据做 ASCII 小写化后的匹配结果与折叠后的匹配完全一致。
pub(crate) fn ascii_safe_literals(literals: &[Vec<u8>]) -> Vec<Vec<u8>> {
  let mut out = Vec::with_capacity(literals.len());
  for lit in literals {
    if lit.iter().any(|&b| b >= 0x80) {
      continue;
    }
    let mut lowered = lit.clone();
    for b in lowered.iter_mut() {
      if (*b as char).is_ascii_uppercase() {
        *b = b.to_ascii_lowercase();
      }
    }
    out.push(lowered);
  }
  out
}

/// 为上报目的分类 HIR 树的顶层锚定。
///
/// 文本锚点（总是）与行锚点（multiline 下）都计入。只检查顶层连接的
/// 首/尾节点。
pub(crate) fn anchoring_of(hir: &Hir) -> (bool, bool) {
  use regex_syntax::hir::Look;
  let (head, tail) = match hir.kind() {
    HirKind::Concat(subs) if subs.len() >= 2 => (subs.first(), subs.last()),
    HirKind::Concat(subs) => (subs.first(), subs.first()),
    _ => (Some(hir), Some(hir)),
  };
  let start = head.is_some_and(|n| {
    matches!(
      n.kind(),
      HirKind::Look(look) if matches!(look, Look::Start | Look::StartLF | Look::StartCRLF)
    )
  });
  let end = tail.is_some_and(|n| {
    matches!(
      n.kind(),
      HirKind::Look(look) if matches!(look, Look::End | Look::EndLF | Look::EndCRLF)
    )
  });
  (start, end)
}
