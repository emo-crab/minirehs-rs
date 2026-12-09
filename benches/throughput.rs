//! Criterion benchmark: M1 rule-set throughput across the backends.
//!
//! Measures scan throughput of the mvs backend (the default), the engine
//! backend (Teddy multi-literal prefilter plus neighborhood verification) and
//! the per_pattern oracle over the M1 rule sets and a large synthetic payload. The
//! prefiltering backends' expected advantage: literal-bearing patterns are
//! only verified where their literal occurs; the per_pattern backend scans every
//! pattern over the whole input.

use criterion::{Criterion, criterion_group, criterion_main};
use minirehs::{Backend, Group, Options};

/// The M1 rule sets, flattened into one group (the "compile then scan" case).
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

const LINE: &str =
  "user admin sees token=abc123 and Password=hunter2 AKIA0123456789ABCDEF the Secret is here";

/// A payload of several hundred kilobytes so per-scan overhead is amortized.
fn build_payload() -> String {
  let mut payload = String::new();
  for i in 0..4000 {
    payload.push_str(LINE);
    if i % 7 == 3 {
      payload.push_str("\nadmin\n\nline2");
    }
    payload.push('\n');
  }
  payload
}

fn bench_backend(c: &mut Criterion, backend: Backend, name: &str, payload: &str) {
  let group = Group::build(PATTERNS, Options::new().with_backend(backend)).expect("build group");
  let exist_group = Group::build(
    PATTERNS,
    Options::new().existence_only(true).with_backend(backend),
  )
  .expect("build existence group");
  let kb = payload.len() / 1024;
  let id1 = format!("{name}/match_any_{kb}kb");
  c.bench_function(&id1, |b| {
    b.iter(|| usize::from(exist_group.match_any(payload)));
  });
  let id2 = format!("{name}/find_{kb}kb");
  c.bench_function(&id2, |b| {
    b.iter(|| group.find(payload).len());
  });
}

fn throughput(c: &mut Criterion) {
  let payload = build_payload();
  bench_backend(c, Backend::Mvs, "mvs", &payload);
  bench_backend(c, Backend::PerPattern, "per_pattern", &payload);
  bench_backend(c, Backend::Engine, "engine", &payload);
}

criterion_group!(benches, throughput);
criterion_main!(benches);
