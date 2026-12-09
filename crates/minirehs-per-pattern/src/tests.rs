use super::{Hit, Plan, run};

fn plan(exprs: &[&str], existence_only: bool) -> Plan {
  let owned: Vec<String> = exprs.iter().map(|s| s.to_string()).collect();
  match Plan::compile(&owned, existence_only) {
    Ok(p) => p,
    Err(err) => panic!("compile failed: {err}"),
  }
}

fn hits(plan: &Plan, data: &str) -> Vec<Hit> {
  let mut out = Vec::new();
  run(plan, data, &mut |h| {
    out.push(h);
    true
  });
  out
}

#[test]
fn exact_spans_pattern_order() {
  let p = plan(&["admin", "token=\\w+", "user", "user"], false);
  let data = "user admin token=abc123 user";
  let got = hits(&p, data);
  let expected = vec![
    Hit {
      pattern: 0,
      from: Some(5),
      to: Some(10),
    },
    Hit {
      pattern: 1,
      from: Some(11),
      to: Some(23),
    },
    Hit {
      pattern: 2,
      from: Some(0),
      to: Some(4),
    },
    Hit {
      pattern: 2,
      from: Some(24),
      to: Some(28),
    },
    Hit {
      pattern: 3,
      from: Some(0),
      to: Some(4),
    },
    Hit {
      pattern: 3,
      from: Some(24),
      to: Some(28),
    },
  ];
  assert_eq!(got, expected);
}

#[test]
fn existence_only_reports_one_sentinel_per_matching_pattern() {
  let p = plan(&["\\bfoo\\b", "bar", "baz+"], true);
  let data = "a foo b bar bazbaz";
  let got = hits(&p, data);
  let expected = vec![
    Hit {
      pattern: 0,
      from: None,
      to: None,
    },
    Hit {
      pattern: 1,
      from: None,
      to: None,
    },
    Hit {
      pattern: 2,
      from: None,
      to: None,
    },
  ];
  assert_eq!(got, expected);
}

#[test]
fn early_termination_stops_scan() {
  let p = plan(&["a", "a"], false);
  let mut seen = 0usize;
  let stopped = run(&p, "aaa", &mut |_| {
    seen += 1;
    false
  });
  assert!(!stopped);
  assert_eq!(seen, 1);
}

#[test]
fn no_match_yields_nothing() {
  let p = plan(&["nope"], false);
  assert!(hits(&p, "nothing here").is_empty());
}

#[test]
fn empty_matches_are_reported() {
  let p = plan(&["x*", "x"], false);
  let got = hits(&p, "aaxb");
  assert_eq!(
    got.iter().filter(|h| h.pattern == 0).count(),
    4,
    "x* yields one empty hit at each of 4 positions plus overlap-free continuation"
  );
  assert_eq!(
    got
      .iter()
      .filter(|h| h.pattern == 1)
      .map(|h| (h.from, h.to))
      .collect::<Vec<_>>(),
    vec![(Some(2), Some(3))]
  );
}

#[test]
fn unicode_offsets_are_byte_based() {
  let p = plan(&["café"], false);
  let data = "x café";
  let got = hits(&p, data);
  assert_eq!(
    got,
    vec![Hit {
      pattern: 0,
      from: Some(2),
      to: Some(7)
    }],
    "café is 5 bytes: c, a, f, é (2 bytes)"
  );
}

#[test]
fn compile_error_carries_index() {
  let owned = vec!["ok".to_owned(), "[".to_owned()];
  let err = match Plan::compile(&owned, false) {
    Ok(_) => panic!("expected compile error"),
    Err(err) => err,
  };
  let msg = err.to_string();
  assert!(
    msg.contains("1"),
    "error should name pattern index 1: {msg}"
  );
  assert!(msg.contains("failed to compile regex"), "{msg}");
}
