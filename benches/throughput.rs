//! Criterion 基准：各后端在 M1 规则集上的扫描吞吐。
//!
//! 测量 mvs 后端（默认）、engine 后端（Teddy 多字面量预过滤 +
//! 邻域窗口验证）与 per_pattern oracle 在 M1 规则集和一个大型合成
//! payload 上的扫描吞吐。预过滤后端的预期优势：含字面量的模式只在其
//! 字面量出现处被验证；per_pattern 后端则对每条模式做全输入扫描。

use criterion::{Criterion, criterion_group, criterion_main};
use minirehs::{Backend, Group, Options};

/// M1 规则集，平铺为一个 group（"统一编译, 一次扫描" 场景）。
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

/// 数百 KB 的 payload，摊薄每次扫描的固定开销。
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
