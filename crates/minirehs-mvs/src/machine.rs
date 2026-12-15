//! mvs 机器编解码器：把编译机器态编/解码为 `.rehs` 镜像携带的不透明
//! 机器 blob，并从中重建计划。
//!
//! blob 保存加载从镜像恢复的全部内容：每条模式归一化后的必需字面量子句
//! （AND 语义，见 `literal::required_clauses`）、文本锚点与可窗口化时的邻域窗口。它有意不保存 `regex` 匹配器或预过滤
//! 状态——那些在加载时重建（匹配器是依赖黑盒，Aho-Corasick 预过滤可由
//! 字面量廉价重建）。

use std::sync::Arc;

use minirehs_per_pattern::{LitWindow, Plan as PerPatternPlan, Reader, Writer};

use crate::pattern::Pattern;
use crate::plan::MvsPlan;
use crate::prefilter::{build_prefilter, prefix_flags};

/// 把 `patterns` 编码为机器 blob。
pub fn encode(patterns: &[Pattern]) -> Vec<u8> {
  let mut w = Writer::new();
  for pattern in patterns {
    write_pattern(&mut w, pattern);
  }
  w.into_inner()
}

/// 把机器 blob 解码回编译后的模式状态。
///
/// blob 截断或格式错误（损坏镜像）时返回 `None`。
pub fn decode(buf: &[u8]) -> Option<Vec<Pattern>> {
  let mut r = Reader::new(buf);
  let mut out = Vec::new();
  loop {
    if r.remaining() == 0 {
      break;
    }
    let pat = read_pattern(&mut r)?;
    out.push(pat);
  }
  Some(out)
}

fn write_pattern(w: &mut Writer, pattern: &Pattern) {
  w.u32(pattern.clauses.len() as u32);
  for clause in &pattern.clauses {
    w.u32(clause.len() as u32);
    for lit in clause {
      w.bytes_len(lit);
    }
  }
  w.u8(pattern.anchors.0 as u8);
  w.u8(pattern.anchors.1 as u8);
  match &pattern.window {
    Some(window) => {
      w.u8(1);
      w.u32(window.head as u32);
      w.u32(window.tail as u32);
    }
    None => w.u8(0),
  };
  write_nfa(w, pattern.nfa.as_ref());
}

/// 写出可路由模式的 NFA 机器态（无则 `u8 0`）：
/// `u8 1 | u8 npos | reach[256] | follow[npos] | u64 first | u64 accept`。
fn write_nfa(w: &mut Writer, nfa: Option<&crate::nfa::Nfa>) {
  let Some(nfa) = nfa else {
    w.u8(0);
    return;
  };
  w.u8(1);
  w.u8(nfa.npos as u8);
  for &row in &nfa.reach {
    w.u64(row);
  }
  for &row in &nfa.follow {
    w.u64(row);
  }
  w.u64(nfa.first);
  w.u64(nfa.accept);
}

fn read_pattern(r: &mut Reader) -> Option<Pattern> {
  let n_clauses = r.u32()? as usize;
  let mut clauses: Vec<Vec<Vec<u8>>> = Vec::with_capacity(n_clauses);
  for _ in 0..n_clauses {
    let n_lits = r.u32()? as usize;
    let mut clause: Vec<Vec<u8>> = Vec::with_capacity(n_lits);
    for _ in 0..n_lits {
      clause.push(r.bytes()?.to_vec());
    }
    clauses.push(clause);
  }
  let anchor_start = r.u8()? != 0;
  let anchor_end = r.u8()? != 0;
  let window = match r.u8()? {
    1 => Some(LitWindow {
      head: r.u32()? as usize,
      tail: r.u32()? as usize,
    }),
    _ => None,
  };
  let nfa = read_nfa(r)?;
  Some(Pattern {
    clauses,
    anchors: (anchor_start, anchor_end),
    window,
    nfa,
  })
}

/// 解析 NFA 机器态；缺省 `u8 0` 表示无 NFA（回退共享 `regex`）。
fn read_nfa(r: &mut Reader) -> Option<Option<crate::nfa::Nfa>> {
  let has = r.u8()?;
  if has != 1 {
    return Some(None);
  }
  let npos = r.u8()? as usize;
  if npos == 0 || npos > 64 {
    return None;
  }
  let mut reach = [0u64; 256];
  for row in reach.iter_mut() {
    *row = r.u64()?;
  }
  let mut follow = Vec::with_capacity(npos);
  for _ in 0..npos {
    follow.push(r.u64()?);
  }
  let first = r.u64()?;
  let accept = r.u64()?;
  Some(Some(crate::nfa::Nfa::from_parts(
    reach, follow, first, accept, npos,
  )))
}

/// 从镜像机器 blob 及其表达式重建 mvs 计划。
///
/// 纯 Rust 分析（字面量提取、锚定与窗口）来自 blob；只重建共享
/// `regex` 匹配器与 Aho-Corasick 预过滤（匹配器是依赖黑盒，预过滤可由
/// 字面量廉价重建）。blob 截断/格式错误、或匹配器无法重建时返回带
/// 消息的 `Err`。
pub fn load_machines(
  patterns: &[String],
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
  report_location: bool,
  machines: &[u8],
) -> Result<Arc<MvsPlan>, String> {
  let compiled = decode(machines).ok_or_else(|| {
    "machine blob does not decode to a valid mvs plan (truncated or malformed)".to_owned()
  })?;
  if compiled.len() != patterns.len() {
    return Err(format!(
      "machine blob holds {} patterns, expected {}",
      compiled.len(),
      patterns.len()
    ));
  }
  let prefixed: Vec<String> = patterns
    .iter()
    .map(|p| prefix_flags(p, case_insensitive, dot_all, multiline))
    .collect();
  let per_pattern = PerPatternPlan::compile(&prefixed, !report_location).map_err(|err| {
    format!(
      "pattern {}: failed to rebuild regex matcher: {}",
      err.pattern_index(),
      err.message()
    )
  })?;
  let prefilter = build_prefilter(&compiled);
  let anchors = compiled.iter().map(|pat| pat.anchors).collect();
  // 与编译路径一致：任何可窗口化模式都分配区间（见 plan::compile 注释）。
  let has_windowed = compiled.iter().any(|p| p.window.is_some());
  Ok(Arc::new(MvsPlan {
    per_pattern,
    anchors,
    patterns: compiled,
    ac: prefilter.ac,
    always_on: prefilter.always_on,
    lit_to_clauses: prefilter.lit_to_clauses,
    teddy: prefilter.teddy,
    clause_count: prefilter.clause_count,
    clause_to_patterns: prefilter.clause_to_patterns,
    pattern_clauses: prefilter.pattern_clauses,
    pattern_lits: prefilter.pattern_lits,
    has_windowed,
    case_insensitive,
    report_location,
  }))
}
