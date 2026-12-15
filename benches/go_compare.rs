//! Criterion 基准：对标 Go 上游的扫描吞吐与编译时间（M7）。
//!
//! 规则集与 payload 与 Go 上游 benchmark 同源：公共 81 规则（两侧可
//! 编译规则集的交集）x 全量 MITM 语料（1332 条记录，5,247,590 字节，
//! 其中 128 条非法 UTF-8 记录按 `&[u8]` 字节入口扫描）。Go 侧同口径
//! 数据由本机 driver 采集（命令见 RUNTIME_PERFORMANCE.md「对比 Go
//! 上游」节）。
//!
//! 语义档：
//! - `match_any`：早停存在性（主口径，对应 Go 存在性早停扫描）；
//! - `exist`：存在性全报（对应 Go MVS 存在性上报全部命中）；
//! - `located`：精确偏移（次口径）。
//!
//! 后端：`mvs` 为主行（默认后端），`engine` / `per_pattern` 为附档；
//! 编译时间单列（81 规则与 GetRequest 4941 规则）。
//!
//! 复现：`cargo bench --bench go_compare --profile test`（另用
//! `--release` 取 release 档）。
//!
//! GetRequest 规则集取两侧可编译交集 4265 条（Go RE2 可编译 4321/4941，
//! Rust `regex` 可编译其中 4265 条；56 条 Rust 解析失败——含
//! `\d\d\d` 类转义差异等）。payload 用 Go driver 导出的
//! `RuntimeScenarios` 四档（HTTP912 / Sparse16K / DenseHTTP16K / Zero16K），
//! 字节精确同源。
//!
//! 合成规模负载（`synth_N50..1000`）由 Go driver 以固定种子（seed 42）
//! 导出为字节精确文件（`tests/data/synth_N*.json` / `.bin`），与 Go
//! 上游 `BenchmarkSyntheticScale` 输入完全一致。

use criterion::{Criterion, criterion_group, criterion_main};
use minirehs::{Backend, Group, Options};

const CORPUS: &str = "tests/data/traffic_corpus.bin";
const RULES_81: &str = "tests/data/mitm_common81.json";
const RULES_GETREQUEST: &str = "tests/data/getrequest_common.json";
const GR_PAYLOADS: &[&str] = &["HTTP912", "Sparse16K", "DenseHTTP16K", "Zero16K"];
const SYNTH_NS: [usize; 5] = [50, 100, 300, 500, 1000];

/// 读 `len: u32 LE` 分帧的二进制语料。
fn load_records(path: &str) -> Vec<Vec<u8>> {
  let raw = std::fs::read(path).expect("read corpus");
  let mut out = Vec::new();
  let mut i = 0usize;
  while i + 4 <= raw.len() {
    let len = u32::from_le_bytes(raw[i..i + 4].try_into().expect("u32 frame")) as usize;
    i += 4;
    out.push(raw[i..i + len].to_vec());
    i += len;
  }
  out
}

fn load_rules(path: &str) -> Vec<String> {
  let raw = std::fs::read_to_string(path).expect("read rules");
  // 两种形态：裸字符串数组，或 Go driver 导出的 {exprs:[...],flags:[...]}
  // （flags 已内联进 exprs 的 (?...)? 前缀）。
  match serde_json::from_str::<Vec<String>>(&raw) {
    Ok(v) => v,
    Err(_) => serde_json::from_str::<serde_json::Value>(&raw)
      .expect("rules json")
      .get("exprs")
      .and_then(|v| v.as_array())
      .expect("rules exprs array")
      .iter()
      .map(|v| v.as_str().expect("expr str").to_owned())
      .collect(),
  }
}

fn mitm81(c: &mut Criterion) {
  let records = load_records(CORPUS);
  let rules = load_rules(RULES_81);
  // 三后端 x（located / 仅存在性）两种 group
  let mvs = Group::build(&rules, Options::new()).expect("mvs");
  let mvs_exist = Group::build(&rules, Options::new().existence_only(true)).expect("mvs-exist");
  let engine = Group::build(&rules, Options::new().with_backend(Backend::Engine)).expect("engine");
  let engine_exist = Group::build(
    &rules,
    Options::new()
      .existence_only(true)
      .with_backend(Backend::Engine),
  )
  .expect("engine-exist");
  let per_pattern =
    Group::build(&rules, Options::new().with_backend(Backend::PerPattern)).expect("per_pattern");
  let per_pattern_exist = Group::build(
    &rules,
    Options::new()
      .existence_only(true)
      .with_backend(Backend::PerPattern),
  )
  .expect("per_pattern-exist");

  for (name, located, exist) in [
    ("mvs", &mvs, &mvs_exist),
    ("engine", &engine, &engine_exist),
    ("per_pattern", &per_pattern, &per_pattern_exist),
  ] {
    // 早停存在性（主口径）
    let id = format!("mitm81/{name}/match_any");
    c.bench_function(&id, |b| {
      b.iter(|| {
        let mut hits = 0usize;
        for r in &records {
          if exist.match_any_bytes(r) {
            hits += 1;
          }
        }
        hits
      })
    });
    // 存在性全报（每条命中模式一条哨兵命中）
    let id = format!("mitm81/{name}/exist");
    c.bench_function(&id, |b| {
      b.iter(|| {
        let mut hits = 0usize;
        for r in &records {
          hits += exist.find_bytes(r).len();
        }
        hits
      })
    });
    // 精确偏移（次口径）
    let id = format!("mitm81/{name}/located");
    c.bench_function(&id, |b| {
      b.iter(|| {
        let mut hits = 0usize;
        for r in &records {
          hits += located.find_bytes(r).len();
        }
        hits
      })
    });
  }
}

fn compile(c: &mut Criterion) {
  let rules = load_rules(RULES_81);
  let getrequest = load_rules(RULES_GETREQUEST);
  c.bench_function("compile/mitm81", |b| {
    b.iter(|| Group::build(&rules, Options::new()).expect("build"))
  });
  c.bench_function("compile/getrequest4265", |b| {
    b.iter(|| Group::build(&getrequest, Options::new()).expect("build"))
  });
}

/// GetRequest 4265 规则 x Go `RuntimeScenarios` 四档 payload（字节
/// 精确同源）。
fn getrequest(c: &mut Criterion) {
  let rules = load_rules(RULES_GETREQUEST);
  let group = Group::build(&rules, Options::new()).expect("build");
  let group_exist = Group::build(&rules, Options::new().existence_only(true)).expect("build-exist");
  for name in GR_PAYLOADS {
    let payload = std::fs::read(format!("tests/data/gr_payload_{name}.bin")).expect("read payload");
    let id = format!("getrequest4265/mvs/located/{name}");
    c.bench_function(&id, |b| b.iter(|| group.find_bytes(&payload).len()));
  }
  // 早停存在性：Sparse16K 档（Go GR_MATCHANY 同档）
  let payload = std::fs::read("tests/data/gr_payload_Sparse16K.bin").expect("read payload");
  c.bench_function("getrequest4265/mvs/match_any/Sparse16K", |b| {
    b.iter(|| usize::from(group_exist.match_any_bytes(&payload)))
  });
}

/// 合成规模：Go `BenchmarkSyntheticScale` 同输入（seed 42 导出）。
fn synth(c: &mut Criterion) {
  for n in SYNTH_NS {
    let path = format!("tests/data/synth_N{n}.bin");
    let rules_path = format!("tests/data/synth_N{n}.json");
    if !std::path::Path::new(&path).exists() || !std::path::Path::new(&rules_path).exists() {
      eprintln!("skip synth_N{n}: data files missing");
      continue;
    }
    let records = load_records(&path);
    let rules = load_rules(&rules_path);
    let group = Group::build(&rules, Options::new()).expect("build");
    let id = format!("synth/N{n}/mvs/located");
    c.bench_function(&id, |b| {
      b.iter(|| {
        let mut hits = 0usize;
        for r in &records {
          hits += group.find_bytes(r).len();
        }
        hits
      })
    });
  }
}

criterion_group!(
  name = go_compare;
  config = Criterion::default().sample_size(20);
  targets = mitm81, compile, getrequest, synth
);
criterion_main!(go_compare);
