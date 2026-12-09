//! Internal differential tests for the engine backend:
//! - the Teddy path and the scalar Aho-Corasick path must report the same
//!   `(literal, start)` occurrence set (cross-path differential);
//! - the engine plan must report the same hits as the per_pattern oracle for a
//!   range of windowed, non-windowed, case-insensitive, multiline and
//!   anchored patterns, in both precise-offset and existence-only modes.

use std::collections::BTreeSet;

use minirehs_per_pattern::{Hit, Plan as PerPatternPlan};

use crate::aho::ScalarAc;
use crate::teddy::Teddy;

fn occurrences(lits: &[Vec<u8>], data: &str) -> BTreeSet<(usize, usize)> {
  let mut out = BTreeSet::new();
  let bytes = data.as_bytes();
  for (id, lit) in lits.iter().enumerate() {
    let len = lit.len();
    if len > bytes.len() {
      continue;
    }
    for i in 0..=bytes.len() - len {
      if &bytes[i..i + len] == lit.as_slice() {
        out.insert((id, i));
      }
    }
  }
  out
}

fn teddy_hits(t: &Teddy, data: &str) -> BTreeSet<(usize, usize)> {
  let mut out = BTreeSet::new();
  t.scan(data, |id, start| {
    out.insert((id, start));
    true
  });
  out
}

fn scalar_hits(ac: &ScalarAc, data: &str) -> BTreeSet<(usize, usize)> {
  let mut out = BTreeSet::new();
  ac.scan(data, |id, start| {
    out.insert((id, start));
    true
  });
  out
}

/// The Teddy and scalar AC paths must report identical occurrence sets, and
/// both must be exact (equal to the ground-truth occurrences).
#[test]
fn teddy_matches_scalar_ac_and_truth() {
  let sets: &[&[&[u8]]] = &[
    &[
      b"ab".as_slice(),
      b"ba".as_slice(),
      b"a".as_slice(),
      b"abc".as_slice(),
    ],
    &[b"token=".as_slice(), b"user".as_slice(), b"x".as_slice()],
    &["cafe".as_bytes(), "café".as_bytes(), "一".as_bytes()],
    &[
      b"abcd".as_slice(),
      b"bcde".as_slice(),
      b"ab".as_slice(),
      b"abcd".as_slice(),
    ],
  ];
  let data = "ab ba a abc token=user x abcd bcde abcafé一 café abcabcab";
  for raw in sets {
    let lits: Vec<Vec<u8>> = raw.iter().map(|s| s.to_vec()).collect();
    let t = Teddy::build(&lits);
    let ac = ScalarAc::build(&lits).unwrap();
    let truth = occurrences(&lits, data);
    assert_eq!(teddy_hits(&t, data), truth, "teddy exact");
    assert_eq!(scalar_hits(&ac, data), truth, "scalar exact");
    assert_eq!(
      teddy_hits(&t, data),
      scalar_hits(&ac, data),
      "cross-path identical"
    );
  }
}

/// One oracle-differential case: patterns, data and the group flags.
#[derive(Debug)]
struct OCase {
  patterns: &'static [&'static str],
  data: &'static str,
  ci: bool,
  dot: bool,
  multi: bool,
  exist: bool,
}

/// The engine plan must be byte-identical to the per_pattern oracle.
#[test]
fn engine_matches_per_pattern_oracle() {
  let cases = [
    OCase {
      patterns: &["admin", "token=\\w{1,8}", "user", "cafe"],
      data: "user admin token=abc123 café sees token=xy and user again",
      ci: false,
      dot: false,
      multi: false,
      exist: false,
    },
    OCase {
      patterns: &["a[0-9]{1,3}b", "x{0,2}ab", "key=\"[^\"]{1,2}\""],
      data: "z a123b a1b key=\"ab\" x ab a1234b",
      ci: false,
      dot: false,
      multi: false,
      exist: false,
    },
    OCase {
      patterns: &["\\bfoo\\b", "foo", "fo+o"],
      data: "foo foobar xfoo foo.",
      ci: false,
      dot: false,
      multi: false,
      exist: false,
    },
    OCase {
      patterns: &["^user", "admin$", "line$", "^$"],
      data: "user admin\nadmin\n\nline2",
      ci: false,
      dot: false,
      multi: true,
      exist: false,
    },
    OCase {
      patterns: &["password", "Token", "SECRET"],
      data: "PASSWORD Token SECRET token secret TokenX",
      ci: true,
      dot: false,
      multi: false,
      exist: false,
    },
    OCase {
      patterns: &["admin", "token=\\w+", "nope", "\\buser\\b"],
      data: "user admin token=xyz",
      ci: false,
      dot: false,
      multi: false,
      exist: true,
    },
  ];
  for case in cases {
    let owned: Vec<String> = case.patterns.iter().map(|s| s.to_string()).collect();
    let plan =
      crate::EnginePlan::compile(&owned, case.ci, case.dot, case.multi, 2, !case.exist).unwrap();
    let prefixed: Vec<String> = owned
      .iter()
      .map(|p| {
        let mut prefix = String::new();
        if case.ci {
          prefix.push('i');
        }
        if case.dot {
          prefix.push('s');
        }
        if case.multi {
          prefix.push('m');
        }
        if prefix.is_empty() {
          p.clone()
        } else {
          format!("(?{prefix}){p}")
        }
      })
      .collect();
    let per_pattern = PerPatternPlan::compile(&prefixed, case.exist).unwrap();
    let mut eng: Vec<(usize, Option<usize>, Option<usize>)> = Vec::new();
    plan.scan(case.data, &mut |h: Hit| {
      eng.push((h.pattern, h.from, h.to));
      true
    });
    let mut std: Vec<(usize, Option<usize>, Option<usize>)> = Vec::new();
    minirehs_per_pattern::run(&per_pattern, case.data, &mut |h: Hit| {
      std.push((h.pattern, h.from, h.to));
      true
    });
    assert_eq!(eng, std, "engine vs per_pattern for case {case:?}");
  }
}

/// A windowable pattern with a literal at the very edge of the input must
/// still be verified correctly (window clamped to `[0, n]`).
#[test]
fn window_clamped_at_edges() {
  let owned = vec!["a[0-9]{1,3}b".to_string()];
  let plan = crate::EnginePlan::compile(&owned, false, false, false, 2, true).unwrap();
  let re = regex::Regex::new("a[0-9]{1,3}b").unwrap();
  for data in ["a1b", "xxxa123b", "a123bxxx", "a1b a123b", "no match here"] {
    let mut got = Vec::new();
    plan.scan(data, &mut |h: Hit| {
      got.push((h.pattern, h.from, h.to));
      true
    });
    let mut want = Vec::new();
    for m in re.find_iter(data) {
      want.push((0, Some(m.start()), Some(m.end())));
    }
    assert_eq!(got, want, "data {data:?}");
  }
}

/// The Teddy (tier 2) and scalar Aho-Corasick (tier 3) plan paths must forward
/// the identical hit set for the same patterns and input (the cross-path
/// differential acceptance).
#[test]
fn teddy_path_matches_scalar_path_at_plan_level() {
  let patterns = [
    "admin",
    "token=\\w{1,8}",
    "user",
    "cafe",
    "a[0-9]{1,3}b",
    "key=\"[^\"]{1,2}\"",
    "x{0,2}ab",
  ];
  let owned: Vec<String> = patterns.iter().map(|s| s.to_string()).collect();
  let data = "user admin token=abc123 cafe a123b key=\"ab\" x ab a1b token=xy user";
  for report_location in [true, false] {
    let plan = crate::EnginePlan::compile(&owned, false, false, false, 2, report_location).unwrap();
    let mut via_teddy: Vec<(usize, Option<usize>, Option<usize>)> = Vec::new();
    plan.scan(data, &mut |h: Hit| {
      via_teddy.push((h.pattern, h.from, h.to));
      true
    });
    let mut via_scalar: Vec<(usize, Option<usize>, Option<usize>)> = Vec::new();
    plan.scan_scalar(data, &mut |h: Hit| {
      via_scalar.push((h.pattern, h.from, h.to));
      true
    });
    assert_eq!(
      via_teddy, via_scalar,
      "cross-path differential (report_location = {report_location})"
    );
  }
}
