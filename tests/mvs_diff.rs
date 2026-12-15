//! 差分测试：mvs 后端在相同模式与输入上必须报告与 per_pattern oracle
//! 逐字节一致的命中集。
//!
//! 这是 M2 的验收标准。每个用例都在 mvs 后端（默认）与显式指定的
//! per_pattern 后端、精确偏移与仅存在性两种模式下运行，完整报告
//! （模式序号、`from`、`to`、value、去重顺序、计数、`match_any` 与
//! `scan` 流）逐字段对比。

use minirehs::{Backend, Group, Match, Options};

type Flags = (bool, bool, bool, bool); // 字段：ci, dot_all, multiline, existence_only

struct Case {
  name: &'static str,
  patterns: &'static [&'static str],
  data: &'static str,
  flags: Flags,
}

const CASES: &[Case] = &[
  // M1 规则集（承接）。
  Case {
    name: "basic_multi_hit_dedup",
    patterns: &["admin", "token=\\w+", "user", "user"],
    data: "user admin sees user token=abc123 and user again",
    flags: (false, false, false, false),
  },
  Case {
    name: "case_insensitive_option",
    patterns: &["password", "AKIA[0-9A-Z]{16}", "(?i)secret"],
    data: "PASSWORD=hunter2; key akiaABCDEFGHIJKLMNOPQRSTUVWXYZ; the Secret is here",
    flags: (true, false, false, false),
  },
  Case {
    name: "anchors_plain",
    patterns: &["^user", "admin$", "line$", "^$", "nohit"],
    data: "user admin\nadmin\n\nline2",
    flags: (false, false, false, false),
  },
  Case {
    name: "anchors_multiline",
    patterns: &["^user", "admin$", "line$", "^$", "nohit"],
    data: "user admin\nadmin\n\nline2",
    flags: (false, false, true, false),
  },
  Case {
    name: "word_and_alternation",
    patterns: &["\\w+", "a+", "a+|aa", "[0-9]{3,}", "a*c"],
    data: "aaa 12345 aac x",
    flags: (false, false, false, false),
  },
  Case {
    name: "always_on_classes",
    patterns: &["[0-9]{3,}", "[a-f]+", "[0-9a-fA-F]{8}"],
    data: "beef1234cafe 99",
    flags: (false, false, false, false),
  },
  Case {
    name: "existence_patterns",
    patterns: &["\\bfoo\\b", "bar", "baz+"],
    data: "a foo b bar bazbaz",
    flags: (false, false, false, false),
  },
  Case {
    name: "dot_all",
    patterns: &["a.b", "^a", "b$"],
    data: "a\nb",
    flags: (false, true, false, false),
  },
  Case {
    name: "unicode_literals",
    patterns: &["[0-9A-Za-z_]+", "café", "[一-龥]+", "w+r+d"],
    data: "café 123 你好 world w+r+d",
    flags: (false, false, false, false),
  },
  Case {
    name: "empty_matches",
    patterns: &["x*", "x", "^$", "z?"],
    data: "aaxb",
    flags: (false, false, false, false),
  },
  Case {
    name: "empty_input",
    patterns: &["^$", "a", "^a$"],
    data: "",
    flags: (false, false, false, false),
  },
  Case {
    name: "bounded_repeat",
    patterns: &["a{2,3}", "a{1,2}b", "(ab)+", "ab|ab"],
    data: "aaabaab ababab",
    flags: (false, false, false, false),
  },
  // M2 新增：锚定 / 宽度 / 大小写 / 无字面量规则。
  Case {
    name: "anchored_start_end",
    patterns: &["^a", "z$", "^a$", "^", "a|b", "aa|a"],
    data: "axz",
    flags: (false, false, false, false),
  },
  Case {
    name: "multiline_anchors",
    patterns: &["^m", "end$", "^m.*end$", "^$"],
    data: "mm\nmid\nend end\n\nx",
    flags: (false, false, true, false),
  },
  Case {
    name: "unbounded_tail",
    patterns: &["token=\\w+", "key:\"[^\"]+\"", "[0-9]+"],
    data: "x token=abc y key:\"value\" z 12345",
    flags: (false, false, false, false),
  },
  Case {
    name: "case_fold_classes",
    patterns: &["[A-Z]+", "Token", "SECRET"],
    data: "Token SECRET token secret TokenX",
    flags: (true, false, false, false),
  },
  Case {
    name: "no_literal_patterns",
    patterns: &["\\d+", ".*", "a?", "[\\w\\s]+"],
    data: "hello 123 world",
    flags: (false, false, false, false),
  },
  Case {
    name: "alternation_lengths",
    patterns: &["a|aa|aaa", "x+x", "fo+|f"],
    data: "aaaaa xx xxxx foo fo f",
    flags: (false, false, false, false),
  },
  Case {
    name: "existence_only_mode",
    patterns: &["admin", "token=\\w+", "nope", "\\buser\\b"],
    data: "user admin token=xyz",
    flags: (false, false, false, true),
  },
  Case {
    name: "existence_only_multiline",
    patterns: &["^admin", "line$", "mid"],
    data: "x admin\nline\nmid",
    flags: (false, false, true, true),
  },
  Case {
    name: "word_boundary_degrade",
    patterns: &["\\bfoo\\b", "foo", "fo+o"],
    data: "foo foobar xfoo foo.",
    flags: (false, false, false, false),
  },
];

fn options(flags: Flags, backend: Backend) -> Options {
  let (ci, dot, multi, exist) = flags;
  Options::new()
    .case_insensitive(ci)
    .dot_all(dot)
    .multiline(multi)
    .existence_only(exist)
    .with_backend(backend)
}

/// group 扫描的完整报告，按公共 API 的规范顺序。
fn report<'g>(group: &'g Group, data: &str) -> (Vec<Match>, Vec<usize>, Vec<&'g str>, usize, bool) {
  let hits = group.find(data);
  (
    hits,
    group.matched_indexes(data),
    group.matched_patterns(data),
    group.count(data),
    group.match_any(data),
  )
}

fn compare(c: &Case) {
  let mvs = Group::build(c.patterns, options(c.flags, Backend::Mvs))
    .unwrap_or_else(|err| panic!("case {}: mvs build failed: {err}", c.name));
  let per_pattern = Group::build(c.patterns, options(c.flags, Backend::PerPattern))
    .unwrap_or_else(|err| panic!("case {}: per_pattern build failed: {err}", c.name));

  let (m_hits, m_idx, m_pat, m_count, m_any) = report(&mvs, c.data);
  let (s_hits, s_idx, s_pat, s_count, s_any) = report(&per_pattern, c.data);

  assert_eq!(m_hits.len(), s_hits.len(), "case {}: hit count", c.name);
  for (i, (m, s)) in m_hits.iter().zip(s_hits.iter()).enumerate() {
    assert_eq!(m.pattern, s.pattern, "case {}: hit {i} pattern", c.name);
    assert_eq!(m.from, s.from, "case {}: hit {i} from", c.name);
    assert_eq!(m.to, s.to, "case {}: hit {i} to", c.name);
    assert_eq!(
      m.value(c.data),
      s.value(c.data),
      "case {}: hit {i} value",
      c.name
    );
  }
  assert_eq!(m_idx, s_idx, "case {}: matched_indexes", c.name);
  assert_eq!(m_pat, s_pat, "case {}: matched_patterns", c.name);
  assert_eq!(m_count, s_count, "case {}: count", c.name);
  assert_eq!(m_any, s_any, "case {}: match_any", c.name);

  // 流式扫描也必须一致。
  let mut m_stream: Vec<Match> = Vec::new();
  mvs.scan(c.data, |m| {
    m_stream.push(*m);
    true
  });
  let mut s_stream: Vec<Match> = Vec::new();
  per_pattern.scan(c.data, |m| {
    s_stream.push(*m);
    true
  });
  assert_eq!(m_stream, s_stream, "case {}: scan stream", c.name);
}

#[test]
fn mvs_matches_per_pattern_oracle() {
  for c in CASES {
    compare(c);
  }
}

/// 仅存在性模式的命中必须携带哨兵值（无偏移）。
#[test]
fn mvs_existence_only_sentinels() {
  let c = CASES
    .iter()
    .find(|c| c.name == "existence_only_mode")
    .expect("case");
  let group = Group::build(c.patterns, options(c.flags, Backend::Mvs)).unwrap();
  let hits = group.find(c.data);
  assert!(!hits.is_empty(), "existence case must hit");
  for h in &hits {
    assert_eq!(h.from, None, "existence hit has no from");
    assert_eq!(h.to, None, "existence hit has no to");
    assert_eq!(h.value(c.data), "", "existence hit has empty value");
  }
}
