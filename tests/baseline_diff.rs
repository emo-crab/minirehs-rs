//! Differential test: the per-pattern regex baseline (one precompiled
//! `regex::Regex` per rule, no prefiltering) must report a hit set
//! byte-for-byte identical to the per_pattern backend over the same rule set and
//! input.
//!
//! This is the M5 acceptance criterion for `benches/per_pattern_baseline.rs`
//! — the bench measures the baseline against the batch paths, and this test
//! pins the baseline's correctness contract against the internal oracle. The
//! baseline is rebuilt here (same definition as the bench: existence measure
//! = one `is_match` per rule; precise measure = the Go `regexp`
//! non-overlapping all-matches loop per rule), over the committed WAF_83 rule
//! set and a mixed payload.

use minirehs::{Backend, Group, Options};

/// The 83-rule WAF-style set from `benches/compile_store.rs`, shared verbatim
/// with `benches/per_pattern_baseline.rs`.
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

/// The M1 payload line from `benches/throughput.rs`.
const LINE: &str =
  "user admin sees token=abc123 and Password=hunter2 AKIA0123456789ABCDEF the Secret is here";

/// A mixed payload: the repeated WAF line plus WAF attack shapes that only a
/// few rules hit (and most rules do not), so both "many rules hit" and "most
/// rules miss" are exercised.
fn build_payload() -> String {
  let mut payload = String::new();
  for i in 0..4000 {
    payload.push_str(LINE);
    if i % 7 == 3 {
      payload.push_str("\nadmin\n\nline2");
    }
    payload.push('\n');
  }
  payload.push_str("GET /index.php?id=1 UNION SELECT password FROM users --\n");
  payload.push_str("Host: evil.example  X-Forwarded-For: 1.2.3.4  User-Agent: Mozilla\n");
  payload.push_str("Authorization: Bearer eyJhbGciOiJIUzI1NiJ9\n");
  payload.push_str("<script>document.cookie</script> onerror=alert(1) eval(atob(\"x\"))\n");
  payload.push_str("shell_exec('id') system('ls') 0xdeadbeef NaN undefined\n");
  payload
}

/// The baseline's existence measure: one `is_match` per rule (same as the
/// bench's `PerPattern::scan_existence`).
fn baseline_existence(re: &regex::Regex, data: &str) -> bool {
  re.is_match(data)
}

/// The baseline's precise measure: the Go `regexp` non-overlapping
/// all-matches loop (same as the bench's `PerPattern::scan_find`).
fn baseline_find_all(re: &regex::Regex, data: &str) -> Vec<(usize, usize)> {
  let mut out = Vec::new();
  let mut pos = 0usize;
  let mut prev_match_end: Option<usize> = None;
  while pos <= data.len() {
    let Some(found) = re.find_at(data, pos) else {
      break;
    };
    let (from, to) = (found.start(), found.end());
    let empty = to == from;
    if !(empty && Some(from) == prev_match_end) {
      out.push((from, to));
    }
    prev_match_end = Some(to);
    if empty {
      pos = if pos >= data.len() {
        data.len() + 1
      } else {
        pos + data[pos..].chars().next().map_or(1, |c| c.len_utf8())
      };
    } else {
      pos = to;
    }
  }
  out
}

#[test]
fn baseline_existence_matches_per_pattern() {
  let patterns: Vec<String> = WAF_83.iter().map(|s| s.to_string()).collect();
  let data = build_payload();
  let compiled: Vec<regex::Regex> = WAF_83
    .iter()
    .map(|e| regex::Regex::new(e).unwrap_or_else(|err| panic!("compile {e}: {err}")))
    .collect();
  let group = Group::build(
    &patterns,
    Options::new()
      .existence_only(true)
      .with_backend(Backend::PerPattern),
  )
  .expect("build per_pattern group");
  let per_pattern_hits: Vec<usize> = group
    .find(&data)
    .iter()
    .map(|m| m.pattern)
    .collect::<std::collections::BTreeSet<_>>()
    .into_iter()
    .collect();
  let baseline_hits: Vec<usize> = (0..compiled.len())
    .filter(|i| baseline_existence(&compiled[*i], &data))
    .collect();
  assert_eq!(
    baseline_hits, per_pattern_hits,
    "existence hit sets must agree rule by rule"
  );
  assert!(
    !per_pattern_hits.is_empty(),
    "the payload must hit at least one rule"
  );
}

#[test]
fn baseline_find_matches_per_pattern() {
  let patterns: Vec<String> = WAF_83.iter().map(|s| s.to_string()).collect();
  let data = build_payload();
  let compiled: Vec<regex::Regex> = WAF_83
    .iter()
    .map(|e| regex::Regex::new(e).unwrap_or_else(|err| panic!("compile {e}: {err}")))
    .collect();
  let group = Group::build(&patterns, Options::new().with_backend(Backend::PerPattern))
    .expect("build per_pattern group");
  let per_pattern_hits = group.find(&data);
  let mut baseline_count = 0usize;
  for (index, expr) in WAF_83.iter().enumerate() {
    let baseline: Vec<(usize, usize)> = baseline_find_all(&compiled[index], &data);
    let per_pattern: Vec<(usize, usize)> = per_pattern_hits
      .iter()
      .filter(|m| m.pattern == index)
      .map(|m| {
        (
          m.from.expect("per_pattern precise offsets"),
          m.to.expect("per_pattern precise offsets"),
        )
      })
      .collect();
    assert_eq!(
      baseline, per_pattern,
      "rule {index} ({expr}): per-rule hit spans must agree"
    );
    baseline_count += baseline.len();
  }
  assert_eq!(
    baseline_count,
    group.count(&data),
    "total hit count must agree"
  );
}
