//! Criterion 基准：逐条 regex 基线 vs minirehs 批量路径。
//!
//! 基线定义（"逐条 regex" 朴素路径）：同一规则集、同一输入下，每条表达式
//! 先用 `regex::Regex` 预编译一次（编译属于 setup，不计入耗时），之后每次
//! 扫描逐条执行规则、无预过滤——即朴素的 O(N_patterns x N_bytes) 开销。
//! 两个度量：
//!
//! - `is_match`（存在性，主度量）：每次扫描每条规则一次 `is_match`，
//!   不报告偏移；
//! - `find`（精确，副度量）：每次扫描每条规则走 Go `regexp` 式非重叠
//!   全匹配循环（per_pattern 后端用的是同一个循环），因此基线也承担了
//!   精确命中上报的开销。
//!
//! 批量路径：mvs 后端（默认）、engine 后端与 per_pattern 后端（同一规则集
//! 上的 minirehs group）。per_pattern 后端被刻意保留，作为裸 `regex`
//! 基线在套件内的对照组。
//!
//! 语料（已提交于本文件）：
//!
//! - `WAF_83` — 来自 `benches/compile_store.rs` 的 83 条 WAF 风格规则集
//!   （M4 规则集）；
//! - `WAF_LARGE` — 339 条：`WAF_INJECTS` 的 107 条注入字面量目录各配 3 种
//!   结构后缀（每条规则保留一个必需字面量），再加 18 条无常驻字面量的
//!   常驻字符类/锚定规则。
//!
//! Payload：`PAYLOAD_358KB` 复用 `benches/throughput.rs` 的行与构造方式
//! （约 358KB）；`PAYLOAD_1MB` 把同一行重复到约 1MB。
//!
//! 对比对象仅限逐条 `regex` 扫描——不针对 Go 上游（其 C99 SIMD 内核不在
//! 本机的对比范围内）。
//!
//! 复现：`cargo bench --bench per_pattern_baseline --profile test`。

use std::hint::black_box;

use criterion::{Criterion, criterion_group, criterion_main};
use minirehs::{Backend, Group, Options};

/// 来自 `benches/compile_store.rs` 的 83 条 WAF 风格规则集（M4 规则集），
/// 提交于本文件，保证基线与批量路径测量同一份已提交规则。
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

/// 大规则集所用的 107 条注入字面量 WAF 风格目录。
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

/// 大规则集的常驻规则：无必需字面量的字符类/锚定规则，
/// 与真实 WAF 规则集中的形态一致。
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

/// 构造大型合成 WAF 规则集（339 条）：每条注入字面量各配一种结构
/// 后缀（每条规则保留一个必需字面量），再加常驻字符类/锚定规则。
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

/// 来自 `benches/throughput.rs` 的 M1 payload 行。
const LINE: &str =
  "user admin sees token=abc123 and Password=hunter2 AKIA0123456789ABCDEF the Secret is here";

/// 按 `throughput.rs` 的形态构造 payload（4000 行约 358KB）。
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

/// 逐条基线：每条表达式预编译一次（setup，不计耗时），
/// 每次扫描对规则做一遍逐条执行，无预过滤。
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

  /// 主度量：每条规则一次 `is_match`（存在性，无偏移）。
  fn scan_existence(&self, data: &str) -> usize {
    let mut hits = 0;
    for re in &self.compiled {
      if re.is_match(data) {
        hits += 1;
      }
    }
    hits
  }

  /// 副度量：每条规则走 Go `regexp` 式非重叠全匹配循环（精确命中上报
  /// 路径，与 `minirehs_per_pattern` 相同）。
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
          // Go 在空匹配处按一个 rune 宽度前进。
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

/// 基准一对 (rules, payload)：逐条基线（is_match 与 find）加
/// mvs / engine / per_pattern 三条 group 路径（同样的两种模式）。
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
