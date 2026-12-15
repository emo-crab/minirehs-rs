//! M4 性能程序：全新编译 vs 镜像加载 vs 磁盘缓存命中 的耗时对比。
//!
//! 对一个真实的 WAF 风格规则集，分别测量 (a) 全新编译（`Group::build`）、
//! (b) 从内存 `.rehs` 镜像加载同一 group（`Group::load_image`）、
//! (c) `Group::load_or_compile` 的磁盘缓存命中路径 的耗时，并记录镜像
//! 大小。本文件是 `RUNTIME_PERFORMANCE.md` 的数据来源。
//!
//! 每次迭代执行完整操作（build / load / 缓存命中）并对结果 black-box，
//! 因此报告的耗时是真实的单次调用成本，而非摊薄值。

use std::sync::Arc;

use criterion::{Criterion, criterion_group, criterion_main};
use minirehs::{Backend, Group, Options};
use std::hint::black_box;

/// 真实的 WAF 风格规则集：大量含字面量的规则 + 若干常驻字符类/锚定
/// 规则（"统一编译, 一次扫描" 场景）。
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
