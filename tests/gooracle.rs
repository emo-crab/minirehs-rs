//! Differential test against the Go upstream (yaklang/minirehs) stdlib backend.
//!
//! `gooracle_data.rs` holds expected hits generated from the Go upstream
//! `BuildGroup` + `Find`/`MatchedIndexes`/`MatchedPatterns`/`Count` with
//! `WithGroupBackend("stdlib")`, produced by a local-only driver that is not
//! part of this repository. This test re-runs the same cases through the
//! Rust per_pattern backend and requires byte-for-byte identical hit sets
//! (pattern index, from, to, value, dedup order and counts).
//!
//! Regenerating the expected data requires the Go upstream checkout and is
//! intentionally not part of `cargo test`.

mod gooracle_data;

use gooracle_data::{CASES, Case};
use minirehs::{Backend, Group, Options};

/// One runnable case: name, patterns, input and group options.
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
