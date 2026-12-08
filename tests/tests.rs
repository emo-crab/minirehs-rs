//! Integration tests of the public API (stdlib backend).

use minirehs::{Backend, Error, Group, Options, match_any};

const DATA: &str = "user admin sees token=abc123 and Password=hunter2";

fn group() -> Group {
  Group::build(["admin", "token=\\w+", "(?i)password"], Options::new()).expect("build")
}

#[test]
fn build_and_find() {
  let group = group();
  let hits = group.find(DATA);
  assert_eq!(hits.len(), 3);
  assert_eq!(
    (hits[0].pattern, hits[0].from, hits[0].to),
    (0, Some(5), Some(10))
  );
  assert_eq!(
    (hits[1].pattern, hits[1].from, hits[1].to),
    (1, Some(16), Some(28))
  );
  assert_eq!(
    (hits[2].pattern, hits[2].from, hits[2].to),
    (2, Some(33), Some(41))
  );
  assert_eq!(hits[1].value(DATA), "token=abc123");
  assert_eq!(hits[0].pattern_str(&group), "admin");
}

#[test]
fn dedup_and_counts() {
  let group = group();
  assert_eq!(group.matched_indexes(DATA), vec![0, 1, 2]);
  assert_eq!(
    group.matched_patterns(DATA),
    vec!["admin", "token=\\w+", "(?i)password"]
  );
  assert_eq!(group.count(DATA), 3);
  assert_eq!(group.len(), 3);
  assert_eq!(group.patterns(), &["admin", "token=\\w+", "(?i)password"]);
  assert!(!group.is_empty());
}

#[test]
fn match_any_semantics() {
  let group = group();
  assert!(group.match_any(DATA));
  assert!(!group.match_any("nothing relevant here"));
  assert!(match_any(["zzz", "token="], DATA).expect("match_any"));
  assert!(!match_any(["zzz"], DATA).expect("match_any"));
}

#[test]
fn scan_stops_early() {
  let group = group();
  let mut seen = Vec::new();
  group.scan(DATA, |m| {
    seen.push(m.pattern);
    seen.len() < 2
  });
  assert_eq!(seen, vec![0, 1]);
}

#[test]
fn group_level_flags_prefix_every_pattern() {
  let group = Group::build(["token="], Options::new().case_insensitive(true)).expect("build");
  assert!(
    group.match_any("TOKEN=abc"),
    "(?i) must be applied to the pattern"
  );
  let plain = Group::build(["token="], Options::new()).expect("build");
  assert!(
    !plain.match_any("TOKEN=abc"),
    "no case folding without the option"
  );
}

#[test]
fn existence_only_reports_sentinels() {
  let group = Group::build(["token="], Options::new().existence_only(true)).expect("build");
  let hits = group.find(DATA);
  assert_eq!(hits.len(), 1);
  assert_eq!(hits[0].from, None);
  assert_eq!(hits[0].to, None);
  assert_eq!(hits[0].value(DATA), "");
  assert!(group.match_any(DATA));
  assert_eq!(group.matched_indexes(DATA), vec![0]);
}

#[test]
fn multiline_and_dot_all() {
  let multi = Group::build(["^b$", "a.b"], Options::new().multiline(true)).expect("build");
  assert_eq!(multi.matched_indexes("a\nb"), vec![0]);
  assert_eq!(multi.matched_indexes("aXb"), vec![1]);

  let plain = Group::build(["^b$", "a.b"], Options::new()).expect("build");
  assert!(
    plain.matched_indexes("a\nb").is_empty(),
    "without (?m) neither ^b$ nor a.b hits across the newline"
  );

  let dot = Group::build(["a.b"], Options::new().dot_all(true)).expect("build");
  assert!(dot.match_any("a\nb"));
}

#[test]
fn build_errors() {
  let empty: &[&str] = &[];
  let err = Group::build(empty, Options::new()).unwrap_err();
  assert!(matches!(err, Error::EmptyPatterns));

  let err = Group::build(["", "ok"], Options::new()).unwrap_err();
  assert!(matches!(err, Error::EmptyExpression { index: 0 }));

  let err = Group::build(["ok", "["], Options::new()).unwrap_err();
  match &err {
    Error::Backend(e) => assert!(e.to_string().starts_with("pattern 1:"), "{}", e),
    other => panic!("expected backend error, got {other:?}"),
  }

  let err = Group::build(["ok"], Options::new().with_backend(Backend::Mvs)).unwrap_err();
  assert!(matches!(err, Error::BackendNotImplemented { backend } if backend == "mvs"));
  let err = Group::build(["ok"], Options::new().with_backend(Backend::Engine)).unwrap_err();
  assert!(matches!(err, Error::BackendNotImplemented { backend } if backend == "engine"));
}

#[test]
fn duplicate_patterns_each_report_hits() {
  let group = Group::build(["a", "a"], Options::new()).expect("build");
  assert_eq!(group.find("a").len(), 2);
  assert_eq!(group.matched_indexes("a"), vec![0, 1]);
  assert_eq!(group.count("a"), 2);
}

#[test]
fn group_is_shareable() {
  let group = group().clone();
  let group2 = group.clone();
  std::thread::scope(|scope| {
    for g in [&group, &group2] {
      scope.spawn(|| {
        assert_eq!(g.count(DATA), 3);
      });
    }
  });
}
