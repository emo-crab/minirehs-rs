//! Criterion benchmark: the per-pattern regex baseline vs the minirehs batch
//! paths.
//!
//! Baseline definition (the "per-pattern regex" naive path): for the same
//! rule set and the same input, every expression is precompiled once with
//! `regex::Regex` (compilation is setup and NOT timed), then each scan runs
//! the rules one by one with no prefiltering — the naive
//! O(N_patterns x N_bytes) cost. Two measures:
//!
//! - `is_match` (existence, primary measure): one `is_match` per rule per
//!   scan, no offset reporting;
//! - `find` (precise, secondary measure): the Go `regexp` non-overlapping
//!   all-matches loop per rule per scan (the same loop the per_pattern backend
//!   uses), so the baseline also carries the exact-hit-reporting cost.
//!
//! Batch paths: the mvs backend (default), the engine backend and the per_pattern
//! backend (a minirehs group over the same rules). The per_pattern backend is
//! deliberately kept as the in-suite control for the raw `regex` baseline.
//!
//! Corpora (committed in this file):
//!
//! - `WAF_83` — the 83-rule WAF-style set from `benches/compile_store.rs`
//!   (the M4 rule set);
//! - `WAF_LARGE` — 339 rules: the 107-rule injected-literal catalog of
//!   `WAF_INJECTS` with each of 3 structural suffixes (one required literal
//!   per rule), plus 18 always-on class/anchor rules (no required literal).
//!
//! Payloads: `PAYLOAD_358KB` reuses `benches/throughput.rs`'s line and build
//! (~358KB); `PAYLOAD_1MB` repeats the same line to ~1MB.
//!
//! The comparison target is the per-pattern `regex` scan only — NOT the Go
//! upstream (whose C99 SIMD kernels are out of scope on this machine).
//!
//! Reproduce: `cargo bench --bench per_pattern_baseline --profile test`.

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use minirehs::{Backend, Group, Options};

/// The 83-rule WAF-style set from `benches/compile_store.rs` (the M4 rule
/// set), committed here so the baseline and the batch paths measure the same
/// committed rules.
const WAF_83: &[&str] = &[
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
  "SELECT .* FROM",
  "UNION .* SELECT",
  "--\\s*SELECT",
  "INSERT INTO",
  "DROP TABLE",
  "ON DUPLICATE KEY",
  "eval\\(",
  "exec\\(",
  "base64_decode",
  "gzinflate",
  "preg_replace",
  "/e flag",
  "assert\\(",
  "system\\(",
  "passthru\\(",
  "shell_exec",
  "proc_open",
  "create_function",
  "preg_match",
  "<script",
  "</script",
  "javascript:",
  "onerror=",
  "onload=",
  "document.cookie",
  "localStorage",
  "innerHTML",
  "window.location",
  "atob\\(",
  "String.fromCharCode",
  "Math.random",
  "XMLHttpRequest",
  "fetch\\(",
  "EventSource",
  "WebSocket",
  "btoa\\(",
  "unescape\\(",
  "encodeURIComponent",
  "decodeURIComponent",
  "\\x00",
  "%00",
  "\\u0000",
  "0x[0-9a-fA-F]+",
  "[+-]Infinity",
  "NaN",
  "undefined",
  "GET /",
  "POST /",
  "Host: ",
  "Cookie: ",
  "Set-Cookie",
  "Authorization: ",
  "Bearer ",
  "Content-Type: ",
  "Transfer-Encoding: ",
  "X-Forwarded-For",
  "User-Agent: ",
  "Accept: ",
];

/// The 107-rule injected WAF-style literal catalog for the large set.
const WAF_INJECTS: &[&str] = &[
  "admin",
  "root",
  "passwd",
  "password",
  "rootkit",
  "backdoor",
  "malware",
  "exploit",
  "payload",
  "inject",
  "union",
  "select",
  "insert",
  "update",
  "delete",
  "drop",
  "create",
  "alter",
  "exec",
  "eval",
  "script",
  "iframe",
  "object",
  "embed",
  "cookie",
  "session",
  "token",
  "secret",
  "apikey",
  "private",
  "credential",
  "shell",
  "cmd",
  "system",
  "proc",
  "pipe",
  "socket",
  "bind",
  "listen",
  "connect",
  "remote",
  "proxy",
  "tunnel",
  "dns",
  "cache",
  "buffer",
  "overflow",
  "heap",
  "stack",
  "pointer",
  "memory",
  "leak",
  "race",
  "condition",
  "lock",
  "deadlock",
  "timeout",
  "retry",
  "abort",
  "kill",
  "signal",
  "fork",
  "spawn",
  "daemon",
  "service",
  "worker",
  "agent",
  "bot",
  "crawler",
  "spider",
  "scraper",
  "harvest",
  "phish",
  "spoof",
  "forge",
  "tamper",
  "steal",
  "exfil",
  "dump",
  "sniff",
  "intercept",
  "eavesdrop",
  "wiretap",
  "probe",
  "scan",
  "sweep",
  "fingerprint",
  "brute",
  "force",
  "crack",
  "encode",
  "decode",
  "encrypt",
  "decrypt",
  "cipher",
  "hash",
  "salt",
  "pepper",
  "key",
  "cert",
  "jwt",
  "oauth",
  "saml",
  "ldap",
  "radius",
  "kerberos",
  "ntlm",
];

/// Always-on rules for the large set: class/anchor rules with no required
/// literal, the same shape the real WAF set carries.
const WAF_ALWAYS_ON: &[&str] = &[
  "\\w+",
  "\\d+",
  "[0-9]{3,}",
  "[a-f]+",
  "[0-9a-fA-F]{8}",
  "[^/]+",
  "[\\w.]+",
  "a+",
  "x*",
  "z?",
  "(ab)+",
  "a{2,3}",
  "^GET ",
  "^POST ",
  "line$",
  "^$",
  "\\buser\\b",
  "\\bfoo\\b",
];

/// Builds the large synthetic WAF rule set (339 rules): every injected
/// literal with each structural suffix (each rule keeps one required
/// literal), plus the always-on class/anchor rules.
fn waf_large() -> Vec<String> {
  const SUFFIXES: [&str; 3] = ["", "\\s*\\(", "{0,3}"];
  let mut rules: Vec<String> = Vec::new();
  for inject in WAF_INJECTS {
    for suffix in SUFFIXES {
      rules.push(format!("{inject}{suffix}"));
    }
  }
  for rule in WAF_ALWAYS_ON {
    rules.push(rule.to_string());
  }
  rules
}

/// The M1 payload line from `benches/throughput.rs`.
const LINE: &str =
  "user admin sees token=abc123 and Password=hunter2 AKIA0123456789ABCDEF the Secret is here";

/// Builds a payload of the `throughput.rs` shape (~358KB for 4000 lines).
fn build_line_payload(lines: usize) -> String {
  let mut payload = String::new();
  for i in 0..lines {
    payload.push_str(LINE);
    if i % 7 == 3 {
      payload.push_str("\nadmin\n\nline2");
    }
    payload.push('\n');
  }
  payload
}

/// The per-pattern baseline: every expression precompiled once (setup, not
/// timed), then one pass over the rules per scan, no prefiltering.
struct PerPattern {
  compiled: Vec<regex::Regex>,
}

impl PerPattern {
  fn new(patterns: &[String]) -> Self {
    let mut compiled = Vec::with_capacity(patterns.len());
    for expression in patterns {
      compiled.push(regex::Regex::new(expression).expect("valid rule set"));
    }
    Self { compiled }
  }

  /// Primary measure: one `is_match` per rule (existence, no offsets).
  fn scan_existence(&self, data: &str) -> usize {
    let mut hits = 0;
    for re in &self.compiled {
      if re.is_match(data) {
        hits += 1;
      }
    }
    hits
  }

  /// Secondary measure: the Go `regexp` non-overlapping all-matches loop per
  /// rule (the exact-hit-reporting path, identical to `minirehs_per_pattern`).
  fn scan_find(&self, data: &str) -> usize {
    let mut hits = 0;
    for re in &self.compiled {
      let mut pos = 0usize;
      let mut prev_match_end: Option<usize> = None;
      while pos <= data.len() {
        let Some(found) = re.find_at(data, pos) else {
          break;
        };
        let (from, to) = (found.start(), found.end());
        let empty = to == from;
        if !(empty && Some(from) == prev_match_end) {
          hits += 1;
        }
        prev_match_end = Some(to);
        if empty {
          // Go advances by one rune width at an empty match.
          pos = if pos >= data.len() {
            data.len() + 1
          } else {
            pos + data[pos..].chars().next().map_or(1, |c| c.len_utf8())
          };
        } else {
          pos = to;
        }
      }
    }
    hits
  }
}

/// Benches one (rules, payload) pair: the per-pattern baseline (is_match and
/// find) plus the mvs / engine / per_pattern group paths (same two modes).
fn bench_pair(c: &mut Criterion, name: &str, patterns: &[String], payload: &str) {
  let kb = payload.len() / 1024;
  let baseline = PerPattern::new(patterns);
  let mvs_exist = Group::build(
    patterns,
    Options::new()
      .existence_only(true)
      .with_backend(Backend::Mvs),
  )
  .expect("build mvs existence group");
  let mvs_find = Group::build(patterns, Options::new().with_backend(Backend::Mvs))
    .expect("build mvs find group");
  let engine_exist = Group::build(
    patterns,
    Options::new()
      .existence_only(true)
      .with_backend(Backend::Engine),
  )
  .expect("build engine existence group");
  let engine_find = Group::build(patterns, Options::new().with_backend(Backend::Engine))
    .expect("build engine find group");
  let per_pattern_exist = Group::build(
    patterns,
    Options::new()
      .existence_only(true)
      .with_backend(Backend::PerPattern),
  )
  .expect("build per_pattern existence group");
  let per_pattern_find = Group::build(patterns, Options::new().with_backend(Backend::PerPattern))
    .expect("build per_pattern find group");

  let id = format!("{name}/{kb}kb");
  c.bench_function(&format!("{id}/baseline_is_match"), |b| {
    b.iter(|| black_box(baseline.scan_existence(payload)))
  });
  c.bench_function(&format!("{id}/baseline_find"), |b| {
    b.iter(|| black_box(baseline.scan_find(payload)))
  });
  c.bench_function(&format!("{id}/mvs_match_any"), |b| {
    b.iter(|| black_box(mvs_exist.match_any(payload)))
  });
  c.bench_function(&format!("{id}/mvs_find"), |b| {
    b.iter(|| black_box(mvs_find.find(payload).len()))
  });
  c.bench_function(&format!("{id}/engine_match_any"), |b| {
    b.iter(|| black_box(engine_exist.match_any(payload)))
  });
  c.bench_function(&format!("{id}/engine_find"), |b| {
    b.iter(|| black_box(engine_find.find(payload).len()))
  });
  c.bench_function(&format!("{id}/per_pattern_match_any"), |b| {
    b.iter(|| black_box(per_pattern_exist.match_any(payload)))
  });
  c.bench_function(&format!("{id}/per_pattern_find"), |b| {
    b.iter(|| black_box(per_pattern_find.find(payload).len()))
  });
}

fn per_pattern_baseline(c: &mut Criterion) {
  let waf83: Vec<String> = WAF_83.iter().map(|s| s.to_string()).collect();
  let waf_large = waf_large();
  let payload_358 = build_line_payload(4000);
  let payload_1mb = build_line_payload(11500);
  println!(
    "[corpus] WAF_83: {} rules; WAF_LARGE: {} rules",
    waf83.len(),
    waf_large.len()
  );
  println!(
    "[payload] ~{}KB ({} bytes) and ~{}KB ({} bytes)",
    payload_358.len() / 1024,
    payload_358.len(),
    payload_1mb.len() / 1024,
    payload_1mb.len()
  );
  bench_pair(c, "waf83", &waf83, &payload_358);
  bench_pair(c, "waf83", &waf83, &payload_1mb);
  bench_pair(c, "waf_large", &waf_large, &payload_358);
  bench_pair(c, "waf_large", &waf_large, &payload_1mb);
}

criterion_group!(benches, per_pattern_baseline);
criterion_main!(benches);
