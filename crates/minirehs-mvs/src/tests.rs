//! Unit tests of the mvs backend building blocks.
//!
//! The NFA existence scan is checked against the `regex` crate (the same
//! engine the per_pattern oracle uses) on a battery of pattern/input pairs.
//! Patterns the lean NFA cannot express are separately pinned to degrade.

use regex::Regex;
use regex_syntax::ParserBuilder;

use crate::exists::exists;
use crate::nfa::build;
use crate::pattern::MAX_POSITIONS;

/// Compiles `expression` to an NFA, or `None` when it degrades.
fn nfa_for(
  expression: &str,
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
) -> Option<crate::nfa::Nfa> {
  let mut builder = ParserBuilder::new();
  builder.case_insensitive(case_insensitive);
  builder.dot_matches_new_line(dot_all);
  builder.multi_line(multiline);
  let mut parser = builder.build();
  let hir = parser.parse(expression).ok()?;
  build(&hir, MAX_POSITIONS)
}

/// The pattern must compile to an NFA and its existence must equal the
/// `regex` crate's `is_match` on every input.
fn check_existence(expression: &str, flags: (bool, bool, bool), inputs: &[&str]) {
  let (ci, da, ml) = flags;
  let nfa = nfa_for(expression, ci, da, ml)
    .unwrap_or_else(|| panic!("pattern {expression:?} has no NFA; move it to the degrade list"));
  let mut prefix = String::new();
  if ci {
    prefix.push('i');
  }
  if da {
    prefix.push('s');
  }
  if ml {
    prefix.push('m');
  }
  let expr = if prefix.is_empty() {
    expression.to_owned()
  } else {
    format!("(?{prefix}){expression}")
  };
  let re = Regex::new(&expr).expect("compile oracle");
  for input in inputs {
    let got = exists(&nfa, input);
    let want = re.is_match(input);
    assert_eq!(got, want, "{expr} on {input:?}: nfa={got} regex={want}");
  }
}

#[test]
fn literals_and_classes() {
  let inputs = [
    "",
    "x",
    "admin",
    "user admin",
    "ADMIN admin",
    "adm",
    "admin123",
  ];
  check_existence("admin", (false, false, false), &inputs);
  check_existence(
    "token=\\w+",
    (false, false, false),
    &["a token=abc b", "token=", "nope", "token=x"],
  );
  check_existence(
    "[0-9]{3,}",
    (false, false, false),
    &["123", "12", "a123b9", "999x", ""],
  );
  check_existence(
    "[a-f]+",
    (false, false, false),
    &["beef", "xyz", "Beef", "beeZ", ""],
  );
}

#[test]
fn alternation_and_repetition() {
  check_existence("a|aa", (false, false, false), &["a", "aa", "b", ""]);
  check_existence("a{2,}", (false, false, false), &["a", "aa", "aaa", ""]);
  check_existence(
    "a{1,2}b",
    (false, false, false),
    &["ab", "aab", "aaab", "b", ""],
  );
  check_existence(
    "(ab)+",
    (false, false, false),
    &["ab", "abab", "a", "aba", ""],
  );
  check_existence("a*c", (false, false, false), &["c", "ac", "aaac", "d", ""]);
}

#[test]
fn text_anchors() {
  // Absolute text anchors (\A/\z and the non-multiline ^/$) are handled by
  // the NFA itself; line anchors (multiline ^/$) degrade to the fallback.
  let inputs = ["user admin", "admin", "xadmin", "adminx", "user", "u", ""];
  check_existence("^user", (false, false, false), &inputs);
  check_existence("admin$", (false, false, false), &inputs);
  check_existence("^admin$", (false, false, false), &inputs);
  check_existence(r"^a\z", (false, false, false), &["az", "a", "azb", "xaz"]);
}

#[test]
fn case_insensitive_dot_all() {
  check_existence(
    "password",
    (true, false, false),
    &["PASSWORD=x", "Password", "passwprd"],
  );
  check_existence("a.b", (false, true, false), &["a\nb", "axb", "a\n\nb", "a"]);
  check_existence("a.b", (false, false, false), &["a\nb", "axb"]);
}

#[test]
fn unsupported_constructs_degrade() {
  // Word boundaries, pure anchors, nullable roots, `^$` (empty core) and
  // huge expansions all degrade to the shared per-pattern matcher.
  for expression in [r"\bfoo\b", "a\\b", "^", "$", "^$", "x*", "a?", "a{100000}"] {
    let nfa = nfa_for(expression, false, false, false);
    assert!(nfa.is_none(), "{expression:?} should degrade, got an NFA");
  }
  // Line anchors degrade only under multiline (a line anchor is not expressible
  // in the NFA, which handles absolute text anchors only).
  for expression in ["^m", "end$", "^m.*end$"] {
    let nfa = nfa_for(expression, false, false, true);
    assert!(
      nfa.is_none(),
      "multiline {expression:?} should degrade, got an NFA"
    );
  }
}
