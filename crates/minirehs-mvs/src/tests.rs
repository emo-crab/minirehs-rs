//! mvs 后端构建块的单元测试。
//!
//! 覆盖字面量提取（含大小写折叠的 ASCII 安全过滤）与顶层锚定分类。
//! 命中判定本身与 per_pattern oracle 共享同一 `regex` 匹配器，由
//! `tests/mvs_diff.rs` 与 `tests/gooracle.rs` 逐字节差分覆盖。

use crate::literal::required_literals;
use crate::pattern::{anchoring_of, ascii_safe_clauses};
use regex_syntax::ParserBuilder;

/// 把 `expression` 解析为精确 HIR（禁用大小写折叠）。
fn hir(expression: &str) -> regex_syntax::hir::Hir {
  ParserBuilder::new()
    .build()
    .parse(expression)
    .expect("parse")
}

/// 提取 `expression` 的必需字面量（`min_len`），按序返回。
fn literals_of(expression: &str, min_len: usize) -> Vec<Vec<u8>> {
  required_literals(&hir(expression), min_len)
}

#[test]
fn literal_extraction() {
  assert_eq!(literals_of("admin", 2), vec![b"admin".to_vec()]);
  assert_eq!(
    literals_of("a", 2),
    Vec::<Vec<u8>>::new(),
    "short literal dropped"
  );
  assert_eq!(
    literals_of("token=\\w+", 2),
    vec![b"token=".to_vec()],
    "only the literal prefix is required"
  );
  assert_eq!(
    literals_of("[0-9]{3,}", 2),
    Vec::<Vec<u8>>::new(),
    "no literal"
  );
  // 交替：每个分支都供给字面量才产出。
  assert_eq!(
    literals_of("abc|def", 2),
    vec![b"abc".to_vec(), b"def".to_vec()]
  );
  assert_eq!(
    literals_of("abc|\\d+", 2),
    Vec::<Vec<u8>>::new(),
    "a branch without a literal voids the alternation"
  );
}

#[test]
fn ascii_safe_clauses_drop_non_ascii() {
  // 非 ASCII 字面量被丢弃（大小写折叠按字节不同，会造成漏报）。
  let out = ascii_safe_clauses(&[vec![b"abc".to_vec(), "café".as_bytes().to_vec()]]);
  assert_eq!(out, vec![vec![b"abc".to_vec()]]);
  // ASCII 字面量做小写化。
  let out = ascii_safe_clauses(&[vec![b"AbC".to_vec()]]);
  assert_eq!(out, vec![vec![b"abc".to_vec()]]);
  // 子句内全部非 ASCII 时整条子句丢弃（模式降级为常驻）。
  let out = ascii_safe_clauses(&[vec!["café".as_bytes().to_vec()]]);
  assert_eq!(out, Vec::<Vec<Vec<u8>>>::new());
}

#[test]
fn anchoring_classification() {
  assert_eq!(anchoring_of(&hir("admin")), (false, false));
  assert_eq!(anchoring_of(&hir("^user")), (true, false));
  assert_eq!(anchoring_of(&hir("admin$")), (false, true));
  assert_eq!(anchoring_of(&hir("^admin$")), (true, true));
  assert_eq!(
    anchoring_of(&hir(r"^a\z")),
    (true, true),
    "\\z is a text-end anchor"
  );
  // 非顶层锚点不计入（只检查顶层连接的首/尾）。
  assert_eq!(anchoring_of(&hir("x^y")), (false, false));
}

#[test]
fn window_classification() {
  use minirehs_per_pattern::LitWindow;
  let p = crate::pattern::Pattern::compile("admin", false, false, false, 1, 0).expect("compile");
  assert_eq!(p.window, Some(LitWindow { head: 5, tail: 0 }));
  // 相邻 ASCII 字符被解析器合并为单个字面量节点。
  let p = crate::pattern::Pattern::compile("abx", false, false, false, 1, 0).expect("compile");
  assert_eq!(p.window, Some(LitWindow { head: 3, tail: 0 }));
  // `.` 按每字符最多 4 字节的保守宽度计，窗口因此过近似（只过欠近似
  // 不允许）：`a` 的 head=1/tail=41，`b` 的 head=42/tail=0，取 max。
  let p =
    crate::pattern::Pattern::compile("a.{0,10}b", false, false, false, 1, 0).expect("compile");
  assert_eq!(p.window, Some(LitWindow { head: 42, tail: 41 }));
  // 大小写不敏感绝不窗口化（折叠可能改变匹配字节宽度）。
  let p = crate::pattern::Pattern::compile("admin", true, false, false, 1, 0).expect("compile");
  assert!(p.window.is_none());
  // 零宽断言不可窗口化（锚点/词边界依赖窗口边缘之外的文本）。
  let p = crate::pattern::Pattern::compile("^admin", false, false, false, 1, 0).expect("compile");
  assert!(p.window.is_none());
  let p =
    crate::pattern::Pattern::compile("\\bword\\b", false, false, false, 1, 0).expect("compile");
  assert!(p.window.is_none());
  // 无界宽度不可窗口化。
  let p = crate::pattern::Pattern::compile("a.*b", false, false, false, 1, 0).expect("compile");
  assert!(p.window.is_none());
}

#[test]
fn windowed_scan_matches_oracle() {
  // 窗口化路径（含命中贴近输入头/尾的边界情形）必须与 per_pattern
  // oracle 逐字节一致：精确偏移与仅存在性两种模式都验证。
  let patterns: Vec<String> = vec![
    "a.{0,10}b".to_string(),
    "admin".to_string(),
    "token=\\w+".to_string(),
    "^user".to_string(),
    "\\bword\\b".to_string(),
  ];
  let cases = [
    "noise a b admin token=abc",
    "a b admin token=abc",
    "user a b word admin token=zz9",
    "xx a b",
  ];
  for (existence_only, data) in [
    (false, cases[0]),
    (true, cases[0]),
    (false, cases[1]),
    (true, cases[1]),
    (false, cases[2]),
    (true, cases[2]),
    (false, cases[3]),
  ] {
    let oracle =
      minirehs_per_pattern::Plan::compile(&patterns, existence_only).expect("oracle compile");
    let mut expected = Vec::new();
    minirehs_per_pattern::run_bytes(&oracle, data.as_bytes(), &mut |h| {
      expected.push(h);
      true
    });
    let plan = crate::plan::MvsPlan::compile(&patterns, false, false, false, 1, !existence_only)
      .expect("compile");
    let mut got = Vec::new();
    plan.scan_bytes(data.as_bytes(), &mut |h| {
      got.push(h);
      true
    });
    assert_eq!(
      got, expected,
      "data: {data:?} existence_only={existence_only}"
    );
  }
}
