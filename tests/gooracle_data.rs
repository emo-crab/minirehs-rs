//! Go 上游差分测试的自动生成期望数据。
//!
//! 由 Go 上游（yaklang/minirehs）stdlib 后端经本机专用 driver（不在
//! 本仓库内）生成。`gooracle.rs` 中的 runner 列表须与本文件保持同步
//! （按名称对应）。
//!
//! 注意：Go stdlib 后端对所有用例都报告精确 span（不理会仅存在性
//! 标志）；仅存在性契约（无偏移）由 Rust 单元测试单独断言。

/// 一条期望命中：(模式序号, from, to, value)。
pub struct Hit {
  pub pattern: usize,
  pub from: Option<usize>,
  pub to: Option<usize>,
  pub value: &'static str,
}

/// 一个期望用例。
pub struct Case {
  pub name: &'static str,
  pub matches: &'static [Hit],
  pub matched_indexes: &'static [usize],
  pub matched_patterns: &'static [&'static str],
  pub count: usize,
}

pub static CASES: &[Case] = &[
  Case {
    name: "basic_multi_hit_dedup",
    matches: &[
      Hit {
        pattern: 0,
        from: Some(5),
        to: Some(10),
        value: "admin",
      },
      Hit {
        pattern: 1,
        from: Some(21),
        to: Some(33),
        value: "token=abc123",
      },
      Hit {
        pattern: 2,
        from: Some(0),
        to: Some(4),
        value: "user",
      },
      Hit {
        pattern: 2,
        from: Some(16),
        to: Some(20),
        value: "user",
      },
      Hit {
        pattern: 2,
        from: Some(38),
        to: Some(42),
        value: "user",
      },
      Hit {
        pattern: 3,
        from: Some(0),
        to: Some(4),
        value: "user",
      },
      Hit {
        pattern: 3,
        from: Some(16),
        to: Some(20),
        value: "user",
      },
      Hit {
        pattern: 3,
        from: Some(38),
        to: Some(42),
        value: "user",
      },
    ],
    matched_indexes: &[0, 1, 2, 3],
    matched_patterns: &["admin", "token=\\w+", "user", "user"],
    count: 8,
  },
  Case {
    name: "case_insensitive_option",
    matches: &[
      Hit {
        pattern: 0,
        from: Some(0),
        to: Some(8),
        value: "PASSWORD",
      },
      Hit {
        pattern: 1,
        from: Some(22),
        to: Some(42),
        value: "akiaABCDEFGHIJKLMNOP",
      },
      Hit {
        pattern: 2,
        from: Some(58),
        to: Some(64),
        value: "Secret",
      },
    ],
    matched_indexes: &[0, 1, 2],
    matched_patterns: &["password", "AKIA[0-9A-Z]{16}", "(?i)secret"],
    count: 3,
  },
  Case {
    name: "anchors_plain",
    matches: &[Hit {
      pattern: 0,
      from: Some(0),
      to: Some(4),
      value: "user",
    }],
    matched_indexes: &[0],
    matched_patterns: &["^user"],
    count: 1,
  },
  Case {
    name: "anchors_multiline",
    matches: &[
      Hit {
        pattern: 0,
        from: Some(0),
        to: Some(4),
        value: "user",
      },
      Hit {
        pattern: 1,
        from: Some(5),
        to: Some(10),
        value: "admin",
      },
      Hit {
        pattern: 1,
        from: Some(11),
        to: Some(16),
        value: "admin",
      },
      Hit {
        pattern: 3,
        from: Some(17),
        to: Some(17),
        value: "",
      },
    ],
    matched_indexes: &[0, 1, 3],
    matched_patterns: &["^user", "admin$", "^$"],
    count: 4,
  },
  Case {
    name: "word_and_alternation",
    matches: &[
      Hit {
        pattern: 0,
        from: Some(0),
        to: Some(3),
        value: "aaa",
      },
      Hit {
        pattern: 0,
        from: Some(4),
        to: Some(9),
        value: "12345",
      },
      Hit {
        pattern: 0,
        from: Some(10),
        to: Some(13),
        value: "aac",
      },
      Hit {
        pattern: 0,
        from: Some(14),
        to: Some(15),
        value: "x",
      },
      Hit {
        pattern: 1,
        from: Some(0),
        to: Some(3),
        value: "aaa",
      },
      Hit {
        pattern: 1,
        from: Some(10),
        to: Some(12),
        value: "aa",
      },
      Hit {
        pattern: 2,
        from: Some(0),
        to: Some(3),
        value: "aaa",
      },
      Hit {
        pattern: 2,
        from: Some(10),
        to: Some(12),
        value: "aa",
      },
      Hit {
        pattern: 3,
        from: Some(4),
        to: Some(9),
        value: "12345",
      },
      Hit {
        pattern: 4,
        from: Some(10),
        to: Some(13),
        value: "aac",
      },
    ],
    matched_indexes: &[0, 1, 2, 3, 4],
    matched_patterns: &["\\w+", "a+", "a+|aa", "[0-9]{3,}", "a*c"],
    count: 10,
  },
  Case {
    name: "always_on_classes",
    matches: &[
      Hit {
        pattern: 0,
        from: Some(4),
        to: Some(8),
        value: "1234",
      },
      Hit {
        pattern: 1,
        from: Some(0),
        to: Some(4),
        value: "beef",
      },
      Hit {
        pattern: 1,
        from: Some(8),
        to: Some(12),
        value: "cafe",
      },
      Hit {
        pattern: 2,
        from: Some(0),
        to: Some(8),
        value: "beef1234",
      },
    ],
    matched_indexes: &[0, 1, 2],
    matched_patterns: &["[0-9]{3,}", "[a-f]+", "[0-9a-fA-F]{8}"],
    count: 4,
  },
  Case {
    name: "existence_patterns",
    matches: &[
      Hit {
        pattern: 0,
        from: Some(2),
        to: Some(5),
        value: "foo",
      },
      Hit {
        pattern: 1,
        from: Some(8),
        to: Some(11),
        value: "bar",
      },
      Hit {
        pattern: 2,
        from: Some(12),
        to: Some(15),
        value: "baz",
      },
      Hit {
        pattern: 2,
        from: Some(15),
        to: Some(18),
        value: "baz",
      },
    ],
    matched_indexes: &[0, 1, 2],
    matched_patterns: &["\\bfoo\\b", "bar", "baz+"],
    count: 4,
  },
  Case {
    name: "dot_all",
    matches: &[
      Hit {
        pattern: 0,
        from: Some(0),
        to: Some(3),
        value: "a\nb",
      },
      Hit {
        pattern: 1,
        from: Some(0),
        to: Some(1),
        value: "a",
      },
      Hit {
        pattern: 2,
        from: Some(2),
        to: Some(3),
        value: "b",
      },
    ],
    matched_indexes: &[0, 1, 2],
    matched_patterns: &["a.b", "^a", "b$"],
    count: 3,
  },
  Case {
    name: "unicode_literals",
    matches: &[
      Hit {
        pattern: 0,
        from: Some(0),
        to: Some(3),
        value: "caf",
      },
      Hit {
        pattern: 0,
        from: Some(6),
        to: Some(9),
        value: "123",
      },
      Hit {
        pattern: 0,
        from: Some(17),
        to: Some(22),
        value: "world",
      },
      Hit {
        pattern: 0,
        from: Some(23),
        to: Some(24),
        value: "w",
      },
      Hit {
        pattern: 0,
        from: Some(25),
        to: Some(26),
        value: "r",
      },
      Hit {
        pattern: 0,
        from: Some(27),
        to: Some(28),
        value: "d",
      },
      Hit {
        pattern: 1,
        from: Some(0),
        to: Some(5),
        value: "café",
      },
      Hit {
        pattern: 2,
        from: Some(10),
        to: Some(16),
        value: "你好",
      },
    ],
    matched_indexes: &[0, 1, 2],
    matched_patterns: &["[0-9A-Za-z_]+", "café", "[一-龥]+"],
    count: 8,
  },
  Case {
    name: "empty_matches",
    matches: &[
      Hit {
        pattern: 0,
        from: Some(0),
        to: Some(0),
        value: "",
      },
      Hit {
        pattern: 0,
        from: Some(1),
        to: Some(1),
        value: "",
      },
      Hit {
        pattern: 0,
        from: Some(2),
        to: Some(3),
        value: "x",
      },
      Hit {
        pattern: 0,
        from: Some(4),
        to: Some(4),
        value: "",
      },
      Hit {
        pattern: 1,
        from: Some(2),
        to: Some(3),
        value: "x",
      },
      Hit {
        pattern: 3,
        from: Some(0),
        to: Some(0),
        value: "",
      },
      Hit {
        pattern: 3,
        from: Some(1),
        to: Some(1),
        value: "",
      },
      Hit {
        pattern: 3,
        from: Some(2),
        to: Some(2),
        value: "",
      },
      Hit {
        pattern: 3,
        from: Some(3),
        to: Some(3),
        value: "",
      },
      Hit {
        pattern: 3,
        from: Some(4),
        to: Some(4),
        value: "",
      },
    ],
    matched_indexes: &[0, 1, 3],
    matched_patterns: &["x*", "x", "z?"],
    count: 10,
  },
  Case {
    name: "empty_input",
    matches: &[Hit {
      pattern: 0,
      from: Some(0),
      to: Some(0),
      value: "",
    }],
    matched_indexes: &[0],
    matched_patterns: &["^$"],
    count: 1,
  },
  Case {
    name: "bounded_repeat",
    matches: &[
      Hit {
        pattern: 0,
        from: Some(0),
        to: Some(3),
        value: "aaa",
      },
      Hit {
        pattern: 0,
        from: Some(4),
        to: Some(6),
        value: "aa",
      },
      Hit {
        pattern: 1,
        from: Some(1),
        to: Some(4),
        value: "aab",
      },
      Hit {
        pattern: 1,
        from: Some(4),
        to: Some(7),
        value: "aab",
      },
      Hit {
        pattern: 1,
        from: Some(8),
        to: Some(10),
        value: "ab",
      },
      Hit {
        pattern: 1,
        from: Some(10),
        to: Some(12),
        value: "ab",
      },
      Hit {
        pattern: 1,
        from: Some(12),
        to: Some(14),
        value: "ab",
      },
      Hit {
        pattern: 2,
        from: Some(2),
        to: Some(4),
        value: "ab",
      },
      Hit {
        pattern: 2,
        from: Some(5),
        to: Some(7),
        value: "ab",
      },
      Hit {
        pattern: 2,
        from: Some(8),
        to: Some(14),
        value: "ababab",
      },
      Hit {
        pattern: 3,
        from: Some(2),
        to: Some(4),
        value: "ab",
      },
      Hit {
        pattern: 3,
        from: Some(5),
        to: Some(7),
        value: "ab",
      },
      Hit {
        pattern: 3,
        from: Some(8),
        to: Some(10),
        value: "ab",
      },
      Hit {
        pattern: 3,
        from: Some(10),
        to: Some(12),
        value: "ab",
      },
      Hit {
        pattern: 3,
        from: Some(12),
        to: Some(14),
        value: "ab",
      },
    ],
    matched_indexes: &[0, 1, 2, 3],
    matched_patterns: &["a{2,3}", "a{1,2}b", "(ab)+", "ab|ab"],
    count: 15,
  },
];
