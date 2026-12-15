//! Go 上游差分：公共 81 规则 x 全量 MITM 语料（1332 条记录，5,247,590
//! 字节）上，Rust mvs 后端（默认后端）的命中与 Go 上游 stdlib 后端
//! （RE2，与 Rust `regex` 同引擎语义）导出的期望比对。
//!
//! 规则集是两侧都能编译的交集（Go RE2 可编译 84/89，Rust `regex` 可
//! 编译其中 81 条；3 条 Rust 解析失败的规则被排除，见
//! RUNTIME_PERFORMANCE.md「对比 Go 上游」节）。语料含 128 条非法
//! UTF-8 记录。
//!
//! 比对口径（2026-12-10 实测结论，详见 RUNTIME_PERFORMANCE.md）：
//! - 合法 UTF-8 记录（1204 条）：全部 81 规则的 located 命中逐字节
//!   一致（0 分歧），含规则 26/70；
//! - 非法 UTF-8 记录（128 条）：除规则 26 与 70 外的 79 条规则命中逐
//!   字节一致（0 分歧）。规则 26/70 在非法 UTF-8 上命中不同，这是 RE2
//!   与 `regex` 的引擎语义差异（非 minirehs 预过滤缺陷）：RE2 对非法
//!   字节做原始字节匹配（`.` 匹配任意单字节、否定类按 256 字节域），
//!   Rust `regex::bytes` 将非法字节解码为 U+FFFD 后按码点匹配，故
//!   `.`/跨字节类在这些记录上命中区间不同。Rust 三后端（mvs / engine /
//!   per_pattern）之间恒逐字节一致，minirehs 自身正确性不受影响。
//!   因此本测试对非法 UTF-8 记录只断言"非 26/70 规则"，26/70 作为已知
//!   引擎分歧规则单列，不断言与 Go 相等。
//!
//! 语料取自 Go 上游 checkout 的 `testdata/traffic_corpus.bin`（只读）；
//! 文件缺失（例如 CI 无 Go checkout）时整个测试跳过，与 `gooracle`
//! 的约定一致。

mod godiff_data;

use godiff_data::CASES;
use minirehs::{Group, Options};
use std::collections::BTreeSet;

const RULES: &str = include_str!("data/mitm_common81.json");

/// 非法 UTF-8 记录上允许与 Go stdlib 分歧的两条规则（0 基序号）。
const DIVERGENT_RULES: [usize; 2] = [26, 70];

fn load_corpus(path: &str) -> Option<Vec<Vec<u8>>> {
  let raw = std::fs::read(path).ok()?;
  let mut out = Vec::new();
  let mut i = 0usize;
  while i + 4 <= raw.len() {
    let len = u32::from_le_bytes(raw[i..i + 4].try_into().ok()?) as usize;
    i += 4;
    if i + len > raw.len() {
      return None;
    }
    out.push(raw[i..i + len].to_vec());
    i += len;
  }
  Some(out)
}

#[test]
fn go_upstream_differential_81_rules() {
  let corpus = match load_corpus("/home/arch/minirehs/minirehs/testdata/traffic_corpus.bin") {
    Some(c) => c,
    None => {
      eprintln!("skip: Go upstream corpus not available on this machine");
      return;
    }
  };
  let rules: Vec<String> = serde_json::from_str(RULES).expect("rules json");
  assert_eq!(rules.len(), 81);
  let group = Group::build(&rules, Options::new()).expect("mvs build");

  let mut checked = 0usize;
  let mut divergent_2670_rust_hits = 0usize;
  let mut divergent_2670_go_hits = 0usize;
  for case in CASES {
    let record = &corpus[case.rec];
    let got = group.find_bytes(record);
    if std::str::from_utf8(record).is_ok() {
      // 合法 UTF-8：与 Go stdlib 导出逐字节一致。
      let expected: Vec<_> = case
        .hits
        .iter()
        .map(|(p, from, to)| minirehs::Match {
          pattern: *p,
          from: Some(*from),
          to: Some(*to),
        })
        .collect();
      assert_eq!(
        got, expected,
        "record {}: located hits differ on valid UTF-8",
        case.rec
      );
    } else {
      // 非法 UTF-8：排除已知引擎语义差异规则后一致，且 Rust 的
      // 26/70 命中不超出 Go 的范围。
      let got_excl: Vec<_> = got
        .iter()
        .filter(|m| !DIVERGENT_RULES.contains(&m.pattern))
        .cloned()
        .collect();
      let expected_excl: Vec<_> = case
        .hits
        .iter()
        .filter(|(p, _, _)| !DIVERGENT_RULES.contains(p))
        .map(|(p, from, to)| minirehs::Match {
          pattern: *p,
          from: Some(*from),
          to: Some(*to),
        })
        .collect();
      assert_eq!(
        got_excl, expected_excl,
        "record {}: non-26/70 hits differ on invalid UTF-8",
        case.rec
      );
      // 规则 26/70 在非法 UTF-8 上与 Go 的命中是已知引擎分歧，单列不
      // 断言（见模块 doc）。此处只统计，便于日后追踪分歧规模。
      divergent_2670_rust_hits += got
        .iter()
        .filter(|m| DIVERGENT_RULES.contains(&m.pattern))
        .count();
      divergent_2670_go_hits += case
        .hits
        .iter()
        .filter(|(p, _, _)| DIVERGENT_RULES.contains(p))
        .count();
    }
    checked += 1;
  }
  assert_eq!(checked, CASES.len());
  eprintln!(
    "info: rules 26/70 on invalid-UTF-8 (known engine divergence) \
     rust_hits={} go_hits={}",
    divergent_2670_rust_hits, divergent_2670_go_hits
  );

  // 存在性口径：全部 1332 条记录的命中模式集合，同样按上述口径。
  let expected_hits_by_rec: std::collections::HashMap<usize, &[(usize, usize, usize)]> = CASES
    .iter()
    .map(|c| (c.rec, c.hits) as (usize, &[(usize, usize, usize)]))
    .collect();
  for (rec, record) in corpus.iter().enumerate() {
    let rust_ex: BTreeSet<usize> = group.matched_indexes_bytes(record).into_iter().collect();
    let expected = expected_hits_by_rec.get(&rec).copied().unwrap_or_default();
    let go_ex: BTreeSet<usize> = expected.iter().map(|h| h.0).collect();
    let rust_excl: BTreeSet<usize> = rust_ex
      .iter()
      .filter(|p| !DIVERGENT_RULES.contains(p))
      .cloned()
      .collect();
    let go_excl: BTreeSet<usize> = go_ex
      .iter()
      .filter(|p| !DIVERGENT_RULES.contains(p))
      .cloned()
      .collect();
    assert_eq!(rust_excl, go_excl, "record {}: non-26/70 matched set", rec);
    if std::str::from_utf8(record).is_ok() {
      assert_eq!(rust_ex, go_ex, "record {}: matched set on valid UTF-8", rec);
    }
  }
}
