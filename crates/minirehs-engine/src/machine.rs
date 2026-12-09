//! engine 机器编解码器：把编译机器态编/解码为 `.rehs` 镜像携带的
//! 不透明机器 blob，并从中重建计划。
//!
//! blob 保存每条模式归一化后的必需字面量，以及模式可窗口化时的邻域
//! 窗口边界。它不携带 regex 匹配器或预过滤状态：匹配器是依赖黑盒，
//! Teddy / 标量 Aho-Corasick 预过滤可由字面量廉价重建。

use std::sync::Arc;

use minirehs_per_pattern::{Plan as PerPatternPlan, Reader, Writer};

use crate::aho::ScalarAc;
use crate::build::{build_literal_index, prefix_flags};
use crate::pattern::Pattern;
use crate::plan::EnginePlan;
use crate::teddy::Teddy;
use crate::windows::LitWindow;

/// 把 `patterns` 编码为机器 blob。
pub fn encode(patterns: &[Pattern]) -> Vec<u8> {
  let mut w = Writer::new();
  for pattern in patterns {
    w.u32(pattern.literals.len() as u32);
    for lit in &pattern.literals {
      w.bytes_len(lit);
    }
    match &pattern.window {
      Some(window) => {
        w.u8(1);
        w.u32(window.head as u32);
        w.u32(window.tail as u32);
      }
      None => w.u8(0),
    }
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
    out.push(read_pattern(&mut r)?);
  }
  Some(out)
}

fn read_pattern(r: &mut Reader) -> Option<Pattern> {
  let n_literals = r.u32()? as usize;
  let mut literals = Vec::with_capacity(n_literals);
  for _ in 0..n_literals {
    literals.push(r.bytes()?.to_vec());
  }
  let window = match r.u8()? {
    1 => Some(LitWindow {
      head: r.u32()? as usize,
      tail: r.u32()? as usize,
    }),
    _ => None,
  };
  Some(Pattern { literals, window })
}

/// 从镜像机器 blob 及其表达式重建 engine 计划。
///
/// 昂贵的纯 Rust 分析（字面量提取与窗口计算）来自 blob；只重建共享
/// regex 匹配器与 Teddy / 标量预过滤。blob 截断/格式错误、或匹配器
/// 无法重建时返回带消息的 `Err`。
pub fn load_machines(
  patterns: &[String],
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
  report_location: bool,
  machines: &[u8],
) -> Result<Arc<EnginePlan>, String> {
  let compiled = decode(machines).ok_or_else(|| {
    "machine blob does not decode to a valid engine plan (truncated or malformed)".to_owned()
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
  let (literals, lit_to_patterns, always_on) = build_literal_index(&compiled);
  let teddy = Teddy::build(&literals);
  let scalar = ScalarAc::build(&literals);
  Ok(Arc::new(EnginePlan {
    per_pattern,
    patterns: compiled,
    literals,
    lit_to_patterns,
    always_on,
    teddy,
    scalar,
    case_insensitive,
    report_location,
  }))
}
