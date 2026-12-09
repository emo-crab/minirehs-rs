/// mvs 后端的 group 级预过滤构建：从各模式字面量生成 Aho-Corasick
/// 自动机，以及带标志前缀表达式构造。
use aho_corasick::AhoCorasick;

use crate::pattern::Pattern;

/// 由各模式的字面量构建 group 级预过滤。
///
/// 字面量去重（一条模式可贡献多个）；完全没有字面量时 `ac` 为 `None`。
pub(crate) fn build_prefilter(
  patterns: &[Pattern],
) -> (Option<AhoCorasick>, Vec<Vec<usize>>, Vec<usize>) {
  let mut literals: Vec<Vec<u8>> = Vec::new();
  let mut lit_to_patterns: Vec<Vec<usize>> = Vec::new();
  let mut always_on = Vec::new();
  for (index, pattern) in patterns.iter().enumerate() {
    if pattern.literals.is_empty() {
      always_on.push(index);
      continue;
    }
    for lit in &pattern.literals {
      let lit_id = match literals.iter().position(|existing| *existing == *lit) {
        Some(existing) => existing,
        None => {
          literals.push(lit.clone());
          lit_to_patterns.push(Vec::new());
          literals.len() - 1
        }
      };
      if !lit_to_patterns[lit_id].contains(&index) {
        lit_to_patterns[lit_id].push(index);
      }
    }
  }
  if literals.is_empty() {
    return (None, lit_to_patterns, always_on);
  }
  let ac = AhoCorasick::builder()
    .match_kind(aho_corasick::MatchKind::Standard)
    .build(literals)
    .ok();
  (ac, lit_to_patterns, always_on)
}

/// 构造一条模式的带标志前缀表达式。
///
/// 前缀按 Go 上游顺序 `i`、`s`、`m` 发出；其余情况下模式按原样编译。
pub(crate) fn prefix_flags(
  expr: &str,
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
) -> String {
  let mut prefix = String::new();
  if case_insensitive {
    prefix.push('i');
  }
  if dot_all {
    prefix.push('s');
  }
  if multiline {
    prefix.push('m');
  }
  if prefix.is_empty() {
    expr.to_owned()
  } else {
    format!("(?{prefix}){expr}")
  }
}
