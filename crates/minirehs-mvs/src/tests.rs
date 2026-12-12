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

/// 长池独占（无短字面量）且平均长度在门槛内：内核启用（`ac` 为空），
/// 命中集合与 oracle 一致——任一子句/字面量映射错位都会漏报或串子句。
#[test]
fn long_only_pool_engages_kernel() {
  let patterns: Vec<String> = vec![
    "tok00000z[0-9a-f]{4,8}".to_string(),
    "admin".to_string(),
    "xyzlong".to_string(),
  ];
  let plan =
    crate::plan::MvsPlan::compile(&patterns, false, false, false, 2, true).expect("compile");
  assert!(plan.teddy.is_some(), "long-only pool engages kernel");
  assert!(plan.ac.is_none(), "no short literals -> AC pool empty");
  let data = "tok00000zabcd tok00000z0123 admin xyzlong";
  let mut got: Vec<(usize, usize, usize)> = Vec::new();
  plan.scan(data, &mut |h| {
    got.push((h.pattern, h.from.unwrap(), h.to.unwrap()));
    true
  });
  got.sort_unstable();
  assert_eq!(
    got,
    vec![(0, 0, 13), (0, 14, 27), (1, 28, 33), (2, 34, 41)],
    "hits {got:?}"
  );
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

// ---- NFA 内核差分：被路由模式与 `regex` oracle 逐字节一致 + 保守路由 ----

/// 被路由模式（NFA 可构造）的命中序列必须与 `regex::bytes` 的
/// `find_iter`（左最非重叠全匹配）逐字节一致。
#[test]
fn nfa_routed_matches_regex_oracle() {
  // (表达式, 输入)：覆盖多字节字面量、单字节类、有界重复、星号/加号、
  // 连接、嵌套捕获、多次出现与边界。
  let cases: &[(&str, &str)] = &[
    // 全部为"含字符类且宽度有界"的可路由模式：
    (
      "tok[0-9a-f]{4,8}",
      "tok00001zabcd1234 tokdeadbeef tok12 tokabcd",
    ),
    ("[0-9]{3}", "12 12345 999 123 123456"),
    ("[a-f]{2}", "beef1234cafe 99"),
    ("[0-9a-f]{4,8}", "abcd1234 99 abc"),
    ("[ab]{2,3}", "ababa ab a aa ababab"),
    ("[0-9][a-f]", "1a 2b x1 a2 1g"),
    ("cafe[0-9]{2,4}", "cafe12 cafe1234 cafe1 cafe cafe12345"),
    ("x[y-z]{3}", "xyzz x yz xyzq xzzz"),
    ("[0-9a-f]{1,3}g", "ag b2g abcdefg g abc"),
  ];
  for (expr, data) in cases {
    let Some(nfa) = crate::nfa::Nfa::build(&hir(expr)) else {
      panic!("pattern {expr:?} should be NFA-routable");
    };
    let mut got: Vec<(usize, usize)> = Vec::new();
    crate::nfa_run::find_all(&nfa, data.as_bytes(), &mut |f, t| {
      got.push((f, t));
      true
    });
    let re = regex::bytes::Regex::new(expr).expect("regex compile");
    let want: Vec<(usize, usize)> = re
      .find_iter(data.as_bytes())
      .map(|m| (m.start(), m.end()))
      .collect();
    assert_eq!(got, want, "pattern {expr:?} data {data:?}: NFA != regex");
  }
}

/// 存在性快门：被路由模式 `nfa_run::exists` 与 `regex::is_match` 一致。
#[test]
fn nfa_routed_exists_matches_regex() {
  // 被路由者（含字符类且宽度有界）：NFA 存在性判定与 `regex::is_match` 一致。
  let routed: &[(&str, &str)] = &[
    ("tok[0-9a-f]{4,8}", "tok12"),
    ("tok[0-9a-f]{4,8}", "tokabcd"),
    ("[0-9]{3}", "12"),
    ("[0-9]{3}", "12345"),
    ("[ab]{2,3}", "a"),
    ("cafe[0-9]{2,4}", "cafe12"),
  ];
  for (expr, data) in routed {
    let nfa = crate::nfa::Nfa::build(&hir(expr)).expect("routable");
    let re = regex::bytes::Regex::new(expr).expect("regex compile");
    assert_eq!(
      crate::nfa_run::exists(&nfa, data.as_bytes()),
      re.is_match(data.as_bytes()),
      "routed pattern {expr:?} data {data:?}: exists mismatch"
    );
  }
  // 不可路由者：Nfa::build 返回 None（回退共享 regex），这里核对判据本身。
  let fallback: &[&str] = &["admin", "[0-9]{3,}", "a*", "x", "foo{2}", "a{2,3}"];
  for expr in fallback {
    assert!(
      crate::nfa::Nfa::build(&hir(expr)).is_none(),
      "pattern {expr:?} must fall back to regex"
    );
  }
}

/// 保守路由判据：判据外的构造一律回退（`Nfa::build` 返回 `None`），
/// 绝不改变语义。
#[test]
fn nfa_routing_is_conservative() {
  // 这些模式含判据外构造，必须回退共享 `regex`。
  let non_routable: &[&str] = &[
    "admin",     // 纯字面量（regex 字面量快路径更快，不路由）
    "token=abc", // 纯字面量
    "x",         // 纯字面量（单字符）
    "[a-f]+",    // 无界重复
    "[0-9]{3,}", // 无界重复
    "(ab)+",     // 无界重复
    "ab{1,2}c",  // 无界重复（末位字面量 {1,2}）
    "foo{2}",    // 字面量有界重复（纯字面量，宽度固定，不路由）
    "a{2,3}",    // 字面量有界重复（纯字面量，不路由）
    "a{1,2}b",   // 字面量有界重复（纯字面量，不路由）
    "a?a",       // 字面量可选（纯字面量，不路由）
    "ab?c",      // 字面量可选（纯字面量，不路由）
    "a+|aa",     // 交替（不同长度，不并入类）
    "a|ab",      // 交替（不同长度）
    "ab|ba",     // 交替
    "^admin",    // 前锚
    "admin$",    // 后锚
    "\\bfoo\\b", // 词边界
    "[^a]",      // 否定到 Unicode
    ".",         // 任意（Unicode）
    "\\d",       // Unicode 数字
    "\\w+",      // Unicode 词
    "café",      // 非 ASCII 字面量
    "a*",        // 可空（min=0 无必选）
    "a?",        // 可空
    "a*?",       // 非贪心
    "x{0,2}",    // 可空重复
    "a\\bc",     // 中缀断言
  ];
  for expr in non_routable {
    assert!(
      crate::nfa::Nfa::build(&hir(expr)).is_none(),
      "pattern {expr:?} must be NON-routable (fallback to regex)"
    );
  }
}
