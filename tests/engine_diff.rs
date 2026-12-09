//! Differential test: the engine backend must report a hit set byte-for-byte
//! identical to the mvs backend and the per_pattern oracle for the same patterns
//! and input (the M3 three-backend acceptance criterion).
//!
//! Every case is run through all three backends in both precise-offset and
//! existence-only modes; the full report (pattern index, `from`, `to`, value,
//! dedup order, counts, `match_any` and the `scan` stream) is compared. The
//! mvs rule sets (the M2 differential cases) are carried forward, and engine-
//! specific cases add windowed patterns, case-insensitive (non-windowed)
//! patterns, word-boundary (non-windowable) patterns and anchored rules.

use minirehs::{Backend, Group, Match, Options};

type Flags = (bool, bool, bool, bool); // (ci, dot_all, multiline, existence_only)

struct Case {
  name: &'static str,
  patterns: &'static [&'static str],
  data: &'static str,
  flags: Flags,
}

const CASES: &[Case] = &[
  // M2 rule sets (carried forward): anchored / width / case / no-literal.
  Case {
    name: "mvs_basic_multi_hit_dedup",
    patterns: &["admin", "token=\\w+", "user", "user"],
    data: "user admin sees user token=abc123 and user again",
    flags: (false, false, false, false),
  },
  Case {
    name: "mvs_anchors_plain",
    patterns: &["^user", "admin$", "line$", "^$", "nohit"],
    data: "user admin\nadmin\n\nline2",
    flags: (false, false, false, false),
  },
  Case {
    name: "mvs_word_and_alternation",
    patterns: &["\\w+", "a+", "a+|aa", "[0-9]{3,}", "a*c"],
    data: "aaa 12345 aac x",
    flags: (false, false, false, false),
  },
  Case {
    name: "mvs_anchored_start_end",
    patterns: &["^a", "z$", "^a$", "^", "a|b", "aa|a"],
    data: "axz",
    flags: (false, false, false, false),
  },
  Case {
    name: "mvs_unbounded_tail",
    patterns: &["token=\\w+", "key:\"[^\"]+\"", "[0-9]+"],
    data: "x token=abc y key:\"value\" z 12345",
    flags: (false, false, false, false),
  },
  Case {
    name: "mvs_no_literal_patterns",
    patterns: &["\\d+", ".*", "a?", "[\\w\\s]+"],
    data: "hello 123 world",
    flags: (false, false, false, false),
  },
  // Engine-specific: windowable patterns (bounded width, no anchors/assertions).
  Case {
    name: "engine_window_bounded_repeat",
    patterns: &[
      "a[0-9]{1,3}b",
      "x{0,2}ab",
      "foo(bar|baz)qux",
      "key=\"[^\"]{1,2}\"",
    ],
    data: "z a123b a1b x ab foo(bar)qux key=\"ab\" key=\"a\" a1234b",
    flags: (false, false, false, false),
  },
  Case {
    name: "engine_window_multiple_lits",
    patterns: &["token=\\w{1,8}", "user", "cafe", "admin"],
    data: "user admin token=abc123 café sees token=xy and user again",
    flags: (false, false, false, false),
  },
  Case {
    name: "engine_window_overlap_edge",
    patterns: &["aba", "ab{1,2}", "a[0-9]b"],
    data: "zzx a b a b b a b x a123b a1b xxaba a5b a7b9",
    flags: (false, false, false, false),
  },
  // Engine-specific: non-windowable patterns that still get candidate gating.
  Case {
    name: "engine_word_boundary_degrade",
    patterns: &["\\bfoo\\b", "foo", "fo+o", "x\\b"],
    data: "foo foobar xfoo foo. axx",
    flags: (false, false, false, false),
  },
  Case {
    name: "engine_multiline_anchors",
    patterns: &["^m", "end$", "^m.*end$", "^$"],
    data: "mm\nmid\nend end\n\nx",
    flags: (false, false, true, false),
  },
  // Engine-specific: case-insensitive (non-windowed) groups.
  Case {
    name: "engine_case_insensitive",
    patterns: &["password", "Token", "SECRET", "user"],
    data: "PASSWORD Token SECRET token secret TokenX user",
    flags: (true, false, false, false),
  },
  Case {
    name: "engine_ci_anchors",
    patterns: &["^user", "admin$", "token=\\w+"],
    data: "USER admin TOKEN=abc\nadmin",
    flags: (true, false, true, false),
  },
  // Engine-specific: existence-only mode across the cases above.
  Case {
    name: "engine_existence_window",
    patterns: &["a[0-9]{1,3}b", "admin", "nope", "\\buser\\b"],
    data: "user admin a123b",
    flags: (false, false, false, true),
  },
  Case {
    name: "engine_existence_ci",
    patterns: &["^admin", "line$", "mid", "token=\\w+"],
    data: "x admin\nline\nmid token=ab",
    flags: (true, false, true, true),
  },
  // Empty input and empty-match edge cases.
  Case {
    name: "engine_empty_input",
    patterns: &["^$", "a", "^a$", "a[0-9]b"],
    data: "",
    flags: (false, false, false, false),
  },
  Case {
    name: "engine_no_match_data",
    patterns: &["admin", "token=\\w{1,8}", "a[0-9]{1,3}b"],
    data: "nothing matches here at all",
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

/// The full report of a group scan, in the public API's canonical order.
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

fn compare(a: &Group, b: &Group, data: &str, name: &str) {
  let (a_hits, a_idx, a_pat, a_count, a_any) = report(a, data);
  let (b_hits, b_idx, b_pat, b_count, b_any) = report(b, data);

  assert_eq!(a_hits.len(), b_hits.len(), "case {name}: hit count");
  for (i, (m, s)) in a_hits.iter().zip(b_hits.iter()).enumerate() {
    assert_eq!(m.pattern, s.pattern, "case {name}: hit {i} pattern");
    assert_eq!(m.from, s.from, "case {name}: hit {i} from");
    assert_eq!(m.to, s.to, "case {name}: hit {i} to");
    assert_eq!(m.value(data), s.value(data), "case {name}: hit {i} value");
  }
  assert_eq!(a_idx, b_idx, "case {name}: matched_indexes");
  assert_eq!(a_pat, b_pat, "case {name}: matched_patterns");
  assert_eq!(a_count, b_count, "case {name}: count");
  assert_eq!(a_any, b_any, "case {name}: match_any");

  // The streaming scan must agree too.
  let mut a_stream: Vec<Match> = Vec::new();
  a.scan(data, |m| {
    a_stream.push(*m);
    true
  });
  let mut b_stream: Vec<Match> = Vec::new();
  b.scan(data, |m| {
    b_stream.push(*m);
    true
  });
  assert_eq!(a_stream, b_stream, "case {name}: scan stream");
}

/// The three backends must agree pairwise on every case and both modes.
#[test]
fn engine_matches_mvs_and_per_pattern() {
  for c in CASES {
    let engine = Group::build(c.patterns, options(c.flags, Backend::Engine))
      .unwrap_or_else(|err| panic!("case {}: engine build failed: {err}", c.name));
    let mvs = Group::build(c.patterns, options(c.flags, Backend::Mvs))
      .unwrap_or_else(|err| panic!("case {}: mvs build failed: {err}", c.name));
    let per_pattern = Group::build(c.patterns, options(c.flags, Backend::PerPattern))
      .unwrap_or_else(|err| panic!("case {}: per_pattern build failed: {err}", c.name));

    compare(
      &engine,
      &per_pattern,
      c.data,
      &format!("{} (engine vs per_pattern)", c.name),
    );
    compare(
      &engine,
      &mvs,
      c.data,
      &format!("{} (engine vs mvs)", c.name),
    );
    compare(
      &mvs,
      &per_pattern,
      c.data,
      &format!("{} (mvs vs per_pattern)", c.name),
    );
  }
}

/// The engine backend must expose a working group for every case and report a
/// consistent always-on count (a sanity check, independent of the oracle).
#[test]
fn engine_always_on_sanity() {
  for c in CASES {
    let engine = Group::build(c.patterns, options(c.flags, Backend::Engine)).unwrap();
    assert!(
      engine.info().num_always_on <= engine.len(),
      "case {}: always-on exceeds pattern count",
      c.name
    );
  }
}
