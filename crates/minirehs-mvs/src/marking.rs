//! mvs 扫描的字面量预过滤标记：把 Aho-Corasick 出现转换为候选模式
//! 集合（`present`）与可窗口化模式的最小/最大字面量结束偏移
//! （`min_end`/`max_end`），供邻域窗口验证使用。
//!
//! 两档实现：默认逐事件直接标记；仅当规则集大（>256 条模式）且存在
//! 高共享字面量（fan-out ≥ 8）时改走"按字面量去重再展开"（密集负载上
//! 避免"每出现 × 每模式"的重复写，GetRequest 规模实测该趟耗时降一个
//! 量级；字面量独享的规则集无此收益，保持逐事件不回归）。
//! 两档对 `(present, min_end, max_end)` 的观测值逐字节一致：候选标记
//! 语义是"模式任一必需字面量出现即候选"，偏移区间是"可窗口化模式全部
//! 必需字面量出现的最小/最大结束"。

use crate::plan::MvsPlan;

/// 在 `present`/`min_end`/`max_end` 上累积 `prefilter` 的字面量预过滤
/// 结果（`always_on` 模式由调用方预先置位）。
pub(crate) fn mark_prefilter(
  plan: &MvsPlan,
  prefilter: &[u8],
  present: &mut [bool],
  min_end: &mut [Option<usize>],
  max_end: &mut [Option<usize>],
) {
  let Some(ac) = &plan.ac else {
    return;
  };
  let n = plan.patterns.len();
  let nlits = plan.lit_to_patterns.len();
  // 偏移追踪只对可窗口化模式有意义（verify 仅在窗口化时读取区间）。
  let track_offsets = plan.has_windowed;
  // 去重档的展开成本与逐事件档相同（每个触发的字面量仍要展开其模式），
  // 额外收益是"每字面量只展开一次"：收益 = (出现次数 - 1) × fan-out。
  // 因此仅当规则集大且存在高共享字面量（fan-out ≥ 8）时启用；字面量
  // 基本独享的规则集（如合成规模负载）走逐事件档，无簿记回归。
  if n <= 256 || plan.max_fanout < 8 {
    // `find_overlapping_iter` 报告每一次出现（允许重叠），因此与更长
    // 匹配共享起点的字面量也能被看到；非重叠的 `find_iter` 会丢掉它，
    // 错误地剪掉该模式。
    for mat in ac.find_overlapping_iter(prefilter) {
      let lit_id = mat.pattern().as_usize();
      if lit_id >= nlits {
        continue;
      }
      let end = mat.end();
      for &pattern in &plan.lit_to_patterns[lit_id] {
        present[pattern] = true;
      }
      if track_offsets {
        for &pattern in &plan.window_lits[lit_id] {
          min_end[pattern] = match min_end[pattern] {
            Some(cur) => Some(cur.min(end)),
            None => Some(end),
          };
          max_end[pattern] = match max_end[pattern] {
            Some(cur) => Some(cur.max(end)),
            None => Some(end),
          };
        }
      }
    }
    return;
  }
  let mut lit_fired = vec![false; nlits];
  let mut fired_lits: Vec<usize> = Vec::new();
  // 无窗口模式时不需要最小/最大结束偏移，省去分配与合并。
  let mut lit_min_end: Vec<Option<usize>> = if track_offsets {
    vec![None; nlits]
  } else {
    Vec::new()
  };
  let mut lit_max_end: Vec<Option<usize>> = if track_offsets {
    vec![None; nlits]
  } else {
    Vec::new()
  };
  for mat in ac.find_overlapping_iter(prefilter) {
    let lit_id = mat.pattern().as_usize();
    if lit_id >= nlits {
      continue;
    }
    let end = mat.end();
    if !lit_fired[lit_id] {
      lit_fired[lit_id] = true;
      fired_lits.push(lit_id);
      if track_offsets {
        lit_min_end[lit_id] = Some(end);
        lit_max_end[lit_id] = Some(end);
      }
      continue;
    }
    // 非窗口字面量不需要最小/最大结束偏移，跳过合并。
    if !track_offsets || plan.window_lits[lit_id].is_empty() {
      continue;
    }
    if let (Some(cur_min), Some(cur_max)) = (lit_min_end[lit_id], lit_max_end[lit_id]) {
      lit_min_end[lit_id] = Some(cur_min.min(end));
      lit_max_end[lit_id] = Some(cur_max.max(end));
    }
  }
  // 每个触发的字面量展开其候选模式（某模式任一必需字面量出现即候选）；
  // 可窗口化模式再合并该字面量的结束偏移区间。
  for lit_id in fired_lits {
    for &pattern in &plan.lit_to_patterns[lit_id] {
      present[pattern] = true;
    }
    if track_offsets && let (Some(min), Some(max)) = (lit_min_end[lit_id], lit_max_end[lit_id]) {
      for &pattern in &plan.window_lits[lit_id] {
        min_end[pattern] = match min_end[pattern] {
          Some(cur) => Some(cur.min(min)),
          None => Some(min),
        };
        max_end[pattern] = match max_end[pattern] {
          Some(cur) => Some(cur.max(max)),
          None => Some(max),
        };
      }
    }
  }
}
