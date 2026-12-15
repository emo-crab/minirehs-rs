//! 针对 Go 上游（yaklang/minirehs）stdlib 后端的差分测试。
//!
//! `gooracle_data.rs` 保存由 Go 上游 `BuildGroup` +
//! `Find`/`MatchedIndexes`/`MatchedPatterns`/`Count` 配合
//! `WithGroupBackend("stdlib")` 生成的期望命中，生成脚本是本机专用、
//! 不在本仓库内的 driver。本测试把相同用例在 Rust per_pattern 后端
//! 上重跑一次，要求命中集逐字节一致（模式序号、from、to、value、
//! 去重顺序与计数）。
//!
//! 重新生成期望数据需要 Go 上游 checkout，因此刻意不纳入
//! `cargo test`。

mod gooracle_data;

use gooracle_data::{CASES, Case};
use minirehs::{Backend, Group, Options};

/// 一个可运行用例：名称、模式、输入与 group 选项。
type Runner = (
  &'static str,
  &'static [&'static str],
  &'static str,
  bool,
  bool,
  bool,
  bool,
);

const RUNNERS: &[Runner] = &[
  (
    "basic_multi_hit_dedup",
    &["admin", "token=\\w+", "user", "user"],
    "user admin sees user token=abc123 and user again",
    false,
    false,
    false,
    false,
  ),
  (
    "case_insensitive_option",
    &["password", "AKIA[0-9A-Z]{16}", "(?i)secret"],
    "PASSWORD=hunter2; key akiaABCDEFGHIJKLMNOPQRSTUVWXYZ; the Secret is here",
    true,
    false,
    false,
    false,
  ),
  (
    "anchors_plain",
    &["^user", "admin$", "line$", "^$", "nohit"],
    "user admin\nadmin\n\nline2",
    false,
    false,
    false,
    false,
  ),
  (
    "anchors_multiline",
    &["^user", "admin$", "line$", "^$", "nohit"],
    "user admin\nadmin\n\nline2",
    false,
    false,
    true,
    false,
  ),
  (
    "word_and_alternation",
    &["\\w+", "a+", "a+|aa", "[0-9]{3,}", "a*c"],
    "aaa 12345 aac x",
    false,
    false,
    false,
    false,
  ),
  (
    "always_on_classes",
    &["[0-9]{3,}", "[a-f]+", "[0-9a-fA-F]{8}"],
    "beef1234cafe 99",
    false,
    false,
    false,
    false,
  ),
  (
    "existence_patterns",
    &["\\bfoo\\b", "bar", "baz+"],
    "a foo b bar bazbaz",
    false,
    false,
    false,
    false,
  ),
  (
    "dot_all",
    &["a.b", "^a", "b$"],
    "a\nb",
    false,
    true,
    false,
    false,
  ),
  (
    "unicode_literals",
    &["[0-9A-Za-z_]+", "café", "[一-龥]+", "w+r+d"],
    "café 123 你好 world w+r+d",
    false,
    false,
    false,
    false,
  ),
  (
    "empty_matches",
    &["x*", "x", "^$", "z?"],
    "aaxb",
    false,
    false,
    false,
    false,
  ),
  (
    "empty_input",
    &["^$", "a", "^a$"],
    "",
    false,
    false,
    false,
    false,
  ),
  (
    "bounded_repeat",
    &["a{2,3}", "a{1,2}b", "(ab)+", "ab|ab"],
    "aaabaab ababab",
    false,
    false,
    false,
    false,
  ),
];

fn options_for(ci: bool, dot: bool, multi: bool, exist: bool) -> Options {
  Options::new()
    .case_insensitive(ci)
    .dot_all(dot)
    .multiline(multi)
    .existence_only(exist)
    .with_backend(Backend::PerPattern)
}

fn build_and_expect(run: &Runner, exp: &Case) {
  let (name, patterns, data, ci, dot, multi, exist) = run;
  assert_eq!(*name, exp.name, "runner list and expected data out of sync");

  let group = Group::build(*patterns, options_for(*ci, *dot, *multi, *exist))
    .unwrap_or_else(|err| panic!("case {name}: build failed: {err}"));

  let got = group.find(data);
  assert_eq!(
    got.len(),
    exp.matches.len(),
    "case {name}: hit count differs"
  );
  for (i, (g, e)) in got.iter().zip(exp.matches.iter()).enumerate() {
    assert_eq!(g.pattern, e.pattern, "case {name}: hit {i} pattern index");
    assert_eq!(g.from, e.from, "case {name}: hit {i} from");
    assert_eq!(g.to, e.to, "case {name}: hit {i} to");
    assert_eq!(g.value(data), e.value, "case {name}: hit {i} value");
  }
  assert_eq!(
    group.matched_indexes(data),
    exp.matched_indexes,
    "case {name}: matched_indexes dedup differs"
  );
  assert_eq!(
    group.matched_patterns(data),
    exp.matched_patterns,
    "case {name}: matched_patterns dedup differs"
  );
  assert_eq!(group.count(data), exp.count, "case {name}: count differs");
  assert_eq!(group.len(), patterns.len(), "case {name}: len");
  let got_patterns: Vec<&str> = group.patterns().iter().map(String::as_str).collect();
  assert_eq!(got_patterns, patterns.to_vec(), "case {name}: patterns");

  assert_eq!(
    group.match_any(data),
    !exp.matches.is_empty(),
    "case {name}: match_any"
  );

  let mut streamed: Vec<minirehs::Match> = Vec::new();
  group.scan(data, |m| {
    streamed.push(*m);
    true
  });
  assert_eq!(
    streamed,
    group.find(data),
    "case {name}: scan stream must equal find"
  );
}

#[test]
fn go_oracle_differential() {
  assert_eq!(
    RUNNERS.len(),
    CASES.len(),
    "runner/expected case counts differ"
  );
  for (run, exp) in RUNNERS.iter().zip(CASES.iter()) {
    build_and_expect(run, exp);
  }
}
