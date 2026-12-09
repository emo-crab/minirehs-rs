use regex_syntax::hir::{Hir, HirKind};

use crate::errors::MvsError;
use crate::nfa::Nfa;

/// mvs 计划中一条模式的编译形式。
///
/// 要么是一个 `nfa`（Glushkov 位并行自动机，用于存在性快路径）；要么
/// 在模式过大或用了不支持的构造时为 `None`，此时该模式通过共享逐条
/// 匹配器验证。`literals` 喂给 group 级 Aho-Corasick 预过滤，已归一化
/// （大小写不敏感 group 做了 ASCII 小写化）；`literals` 为空的模式是
/// 常驻模式，每次扫描都验证。
pub(crate) struct Pattern {
  /// 位并行 NFA（该模式可构建时）。
  pub(crate) nfa: Option<Nfa>,
  /// 供预过滤的必需字面量（OR 语义），已归一化。
  pub(crate) literals: Vec<Vec<u8>>,
  /// 供 group 元数据的顶层锚定 `(start, end)`（文本与行锚点）。
  pub(crate) anchors: (bool, bool),
}

impl Pattern {
  /// 构建一条模式的编译期状态。
  ///
  /// 使用两次 HIR 解析：带 group 标志（`case_insensitive` 时大小写折叠）
  /// 的 HIR 驱动 NFA；精确（绝不折叠）的 HIR 驱动字面量提取，这样大小写
  /// 不敏感模式中的 ASCII 字面量仍可恢复，且只有纯 ASCII 字面量参与
  /// 预过滤（非 ASCII 的大小写折叠按字节不同，会造成漏报）。
  pub(crate) fn compile(
    expression: &str,
    case_insensitive: bool,
    dot_all: bool,
    multiline: bool,
    min_literal_len: usize,
    index: usize,
  ) -> Result<Self, MvsError> {
    let folded = parse(expression, case_insensitive, dot_all, multiline, index)?;
    let exact = parse(expression, false, dot_all, multiline, index)?;
    let nfa = crate::nfa::build(&folded, MAX_POSITIONS);
    let raw_literals = crate::literal::required_literals(&exact, min_literal_len);
    let literals = if case_insensitive {
      ascii_safe_literals(&raw_literals)
    } else {
      raw_literals
    };
    let anchors = anchoring_of(&folded);
    Ok(Self {
      nfa,
      literals,
      anchors,
    })
  }
}

/// 单条模式 NFA 的编译期位置上限。
pub(crate) const MAX_POSITIONS: usize = 4096;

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
/// 字面量在数据做 ASCII 小写化后的匹配结果与折叠后的 NFA 完全一致。
fn ascii_safe_literals(literals: &[Vec<u8>]) -> Vec<Vec<u8>> {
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

pub(crate) fn is_start_text_look(node: &Hir) -> bool {
  matches!(node.kind(), HirKind::Look(regex_syntax::hir::Look::Start))
}

pub(crate) fn is_end_text_look(node: &Hir) -> bool {
  matches!(node.kind(), HirKind::Look(regex_syntax::hir::Look::End))
}

/// 为上报目的分类 HIR 树的顶层锚定。
///
/// 比 NFA 自身的锚点处理更宽：文本锚点（总是）与行锚点（multiline 下）
/// 都计入。只检查顶层连接的首/尾节点。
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
