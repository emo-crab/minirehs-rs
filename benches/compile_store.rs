//! M4 performance program: compile vs image-load vs disk-cache timing.
//!
//! Measures, for a realistic WAF-style rule set, the wall time of (a) a fresh
//! compile (`Group::build`), (b) loading the same group from an in-memory
//! `.rehs` image (`Group::load_image`), and (c) the disk-cache hit path of
//! `Group::load_or_compile` — and records the image size. This is the data
//! source for `RUNTIME_PERFORMANCE.md`.
//!
//! Each iteration runs the whole operation (build / load / cache hit) and
//! black-boxes the result, so the reported time is the true per-call cost,
//! not an amortized fraction.

use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use minirehs::{Backend, Group, Options};
use std::hint::black_box;

/// A realistic WAF-style rule set: many literal-bearing rules plus some
/// always-on classes/anchors (the "compile then scan" case).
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

fn options(backend: Backend) -> Options {
  Options::new().with_backend(backend)
}

fn measure(c: &mut Criterion, backend: Backend) {
  let patterns: Vec<String> = PATTERNS.iter().map(|s| s.to_string()).collect();
  let group = Group::build(&patterns, options(backend)).expect("build");
  let image: Arc<Vec<u8>> = Arc::new(group.marshal_image().expect("marshal"));
  let cache_dir = std::env::temp_dir().join(format!(
    "minirehs_m4_bench_cache_{}_{}",
    backend,
    std::process::id()
  ));
  let _ = std::fs::remove_dir_all(&cache_dir);
  let _ = Group::load_or_compile(&cache_dir, &patterns, options(backend));

  let compile = format!("m4/{backend}/compile");
  c.bench_function(&compile, |b| {
    b.iter(|| {
      black_box(
        Group::build(&patterns, options(backend))
          .expect("build")
          .len(),
      )
    });
  });

  let load = format!("m4/{backend}/load_image");
  c.bench_function(&load, |b| {
    b.iter(|| black_box(Group::load_image(&image).expect("load").len()));
  });

  let cache = format!("m4/{backend}/cache_hit");
  c.bench_function(&cache, |b| {
    b.iter(|| {
      black_box(
        Group::load_or_compile(&cache_dir, &patterns, options(backend))
          .expect("load")
          .len(),
      )
    });
  });
  let _ = std::fs::remove_dir_all(&cache_dir);
}

fn sizes() {
  for backend in [Backend::Mvs, Backend::Engine] {
    let patterns: Vec<String> = PATTERNS.iter().map(|s| s.to_string()).collect();
    let group = Group::build(&patterns, options(backend)).expect("build");
    let image = group.marshal_image().expect("marshal");
    println!(
      "[size] {backend}: {} patterns, image {} bytes (avg {} bytes/pattern)",
      patterns.len(),
      image.len(),
      image.len() / patterns.len()
    );
  }
}

fn compile_store(c: &mut Criterion) {
  sizes();
  measure(c, Backend::Mvs);
  measure(c, Backend::Engine);
}

criterion_group!(benches, compile_store);
criterion_main!(benches);
