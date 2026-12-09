//! M4 acceptance: MarshalImage -> LoadImage round-trip must be byte-identical
//! to a fresh build (same hit set, same metadata) for the image-capable
//! backends, in both reporting modes.

use minirehs::{Backend, Group, Options};

fn compare(a: &Group, b: &Group, data: &str) {
  assert_eq!(a.find(data), b.find(data), "find must match");
  assert_eq!(a.matched_patterns(data), b.matched_patterns(data));
  assert_eq!(a.count(data), b.count(data));
  assert_eq!(a.match_any(data), b.match_any(data));
}

fn roundtrip(backend: Backend, patterns: &[&str], flags: (bool, bool, bool, bool), data: &str) {
  let (ci, dot, ml, exist) = flags;
  let options = Options::new()
    .case_insensitive(ci)
    .dot_all(dot)
    .multiline(ml)
    .existence_only(exist)
    .with_backend(backend);
  let original = Group::build(patterns, options.clone()).expect("build");
  let image = original.marshal_image().expect("marshal");
  let loaded = Group::load_image(&image).expect("load");
  assert_eq!(loaded.len(), original.len());
  assert_eq!(loaded.patterns(), original.patterns());
  assert_eq!(loaded.info().num_patterns, original.info().num_patterns);
  assert_eq!(loaded.info().num_always_on, original.info().num_always_on);
  compare(&original, &loaded, data);
  // Round-trip the loaded group again (idempotent re-export).
  let image2 = loaded.marshal_image().expect("re-marshal");
  let loaded2 = Group::load_image(&image2).expect("re-load");
  compare(&original, &loaded2, data);
}

const PATTERNS: &[&str] = &[
  "admin",
  "token=\\w+",
  "user",
  "password",
  "AKIA[0-9A-Z]{16}",
  "(?i)secret",
  "^user",
  "admin$",
  "line$",
  "\\w+",
  "a+",
  "a+|aa",
  "[0-9]{3,}",
  "[a-f]+",
  "[0-9a-fA-F]{8}",
  "\\bfoo\\b",
  "bar",
  "baz+",
  "a.b",
  "café",
  "w+r+d",
  "x*",
  "z?",
  "a{2,3}",
  "(ab)+",
];
const DATA: &str = "user admin sees token=abc123 and Password=hunter2 AKIA0123456789ABCDEF the Secret is here café\nadmin\nline2 12345 w+r+d xz (abab) foo";

#[test]
fn mvs_precise_offsets_roundtrip() {
  roundtrip(Backend::Mvs, PATTERNS, (false, false, false, false), DATA);
}

#[test]
fn mvs_existence_roundtrip() {
  roundtrip(Backend::Mvs, PATTERNS, (false, false, false, true), DATA);
}

#[test]
fn mvs_case_insensitive_roundtrip() {
  roundtrip(Backend::Mvs, PATTERNS, (true, false, false, false), DATA);
}

#[test]
fn mvs_multiline_roundtrip() {
  roundtrip(Backend::Mvs, PATTERNS, (false, false, true, false), DATA);
}

#[test]
fn mvs_dot_all_roundtrip() {
  roundtrip(Backend::Mvs, PATTERNS, (false, true, false, false), DATA);
}

#[test]
fn engine_precise_offsets_roundtrip() {
  roundtrip(
    Backend::Engine,
    PATTERNS,
    (false, false, false, false),
    DATA,
  );
}

#[test]
fn engine_existence_roundtrip() {
  roundtrip(Backend::Engine, PATTERNS, (false, false, false, true), DATA);
}

#[test]
fn engine_case_insensitive_roundtrip() {
  roundtrip(Backend::Engine, PATTERNS, (true, false, false, false), DATA);
}

#[test]
fn per_pattern_backend_rejects_image() {
  let options = Options::new().with_backend(Backend::PerPattern);
  let group = Group::build(["admin", "token=\\w+"], options).expect("build");
  let err = group.marshal_image().unwrap_err();
  assert!(
    matches!(err, minirehs::Error::ImageUnsupported { .. }),
    "{err:?}"
  );
}
