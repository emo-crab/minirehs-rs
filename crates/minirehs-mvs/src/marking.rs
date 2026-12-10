//! mvs 扫描的字面量预过滤标记：把 Aho-Corasick 出现转换为候选模式集合
//! （`present`）与可窗口化模式的最小/最大字面量结束偏移（`min_end`/
//! `max_end`），供邻域窗口验证使用。
//!
//! 语义为 AND-of-clauses：模式候选当且仅当它的每个子句都有字面量出现
//! （子句内字面量是 OR）。任何真实匹配都包含每个子句的至少一个字面量，
//! 故候选集合只比 OR 预过滤小、命中集合不变。
//!
//! 标记一趟完成：AC 事件只维护"子句是否已触发"与每个字面量的结束偏移
//! 区间（min/max）；子句首次触发才展开其模式（高共享字面量的重复出现不
//! 重复展开）；扫描结束后一次性为候选的可窗口化模式合并偏移区间。
//! 不为非候选模式做任何簿记。
//!
//! 簿记状态（候选标记、子句触发、字面量偏移区间）放在**线程本地 scratch**
//! 里跨扫描复用：连续扫描落在同一线程时不重新分配，触发/候选数组按扫
//! 描重置，字面量区间用扫描代数（epoch）区分新旧，避免整段清零。
//!
//! `find_overlapping_iter` 报告每一次出现（允许重叠），因此与更长匹配
//! 共享起点的字面量也能被看到；非重叠的 `find_iter` 会丢掉它，错误地剪
//! 掉该模式。

use std::cell::RefCell;

use aho_corasick::AhoCorasick;

use crate::plan::MvsPlan;

/// 每个字面量本扫结束偏移区间（min/max）与出现代数。
#[derive(Default)]
struct LitEnds {
  seen: Vec<usize>,
  min: Vec<usize>,
  max: Vec<usize>,
}

/// 线程本地标记 scratch：`epoch` 单调递增的扫描代数；`cand`/`clause_fired`
/// 每扫重置；`lits` 里 `seen` 与 `epoch` 相等表示该字面量本扫已出现
/// （区间有效）。
struct Scratch {
  epoch: usize,
  cand: Vec<bool>,
  clause_fired: Vec<bool>,
  lits: LitEnds,
}

thread_local! {
  static SCRATCH: RefCell<Scratch> = RefCell::new(Scratch {
    epoch: 0,
    cand: Vec::new(),
    clause_fired: Vec::new(),
    lits: LitEnds::default(),
  });
}

/// 在 `present`/`min_end`/`max_end` 上累积 `prefilter` 的字面量预过滤
/// 结果（`always_on` 模式由调用方预先置位）。
pub(crate) fn mark_prefilter(
  plan: &MvsPlan,
  ac: &AhoCorasick,
  prefilter: &[u8],
  present: &mut [bool],
  min_end: &mut [Option<usize>],
  max_end: &mut [Option<usize>],
) {
  let n = plan.patterns.len();
  let nlits = plan.lit_to_clauses.len();
  let windowed = plan.has_windowed;
  let mut windowed_cand: Vec<usize> = Vec::new();
  SCRATCH.with(|cell| {
    let mut scratch = cell.borrow_mut();
    scratch.epoch = scratch.epoch.wrapping_add(1);
    // 计划变化（条款/模式/字面量数不同）时重建对应缓冲。
    if scratch.cand.len() != n || scratch.clause_fired.len() != plan.clause_count {
      scratch.cand = vec![false; n];
      scratch.clause_fired = vec![false; plan.clause_count];
    }
    if windowed && scratch.lits.seen.len() != nlits {
      scratch.lits.seen = vec![0; nlits];
      scratch.lits.min = vec![0; nlits];
      scratch.lits.max = vec![0; nlits];
    }
    let epoch = scratch.epoch;
    // 一次性解构为互不相交的可变借用，避免逐字段 `&mut` 的借用冲突。
    let Scratch {
      cand,
      clause_fired,
      lits,
      ..
    } = &mut *scratch;
    for b in cand.iter_mut() {
      *b = false;
    }
    for b in clause_fired.iter_mut() {
      *b = false;
    }
    for mat in ac.find_overlapping_iter(prefilter) {
      let lit_id = mat.pattern().as_usize();
      if lit_id >= nlits {
        continue;
      }
      let end = mat.end();
      if windowed {
        if lits.seen[lit_id] != epoch {
          lits.seen[lit_id] = epoch;
          lits.min[lit_id] = end;
          lits.max[lit_id] = end;
        } else {
          if end < lits.min[lit_id] {
            lits.min[lit_id] = end;
          }
          if end > lits.max[lit_id] {
            lits.max[lit_id] = end;
          }
        }
      }
      for &clause in &plan.lit_to_clauses[lit_id] {
        if clause_fired[clause] {
          continue;
        }
        clause_fired[clause] = true;
        for &pattern in &plan.clause_to_patterns[clause] {
          if cand[pattern] {
            continue;
          }
          let clauses = &plan.pattern_clauses[pattern];
          let complete = clauses.iter().all(|&c| clause_fired[c]);
          if !complete {
            continue;
          }
          cand[pattern] = true;
          present[pattern] = true;
          if windowed && plan.patterns[pattern].window.is_some() {
            windowed_cand.push(pattern);
          }
        }
      }
    }
    if windowed {
      for &pattern in &windowed_cand {
        merge_offsets(plan, pattern, lits, epoch, min_end, max_end);
      }
    }
  });
}

/// 把 `pattern`（已成候选、且可窗口化）的字面量结束偏移区间合并进
/// `min_end`/`max_end`：取其全部必需字面量中本扫已出现者的最小/最大
/// 结束（每字面量至多计一次）。
fn merge_offsets(
  plan: &MvsPlan,
  pattern: usize,
  lits: &LitEnds,
  epoch: usize,
  min_end: &mut [Option<usize>],
  max_end: &mut [Option<usize>],
) {
  let mut min: Option<usize> = None;
  let mut max: Option<usize> = None;
  for &lit_id in &plan.pattern_lits[pattern] {
    if lits.seen[lit_id] == epoch {
      let lo = lits.min[lit_id];
      let hi = lits.max[lit_id];
      min = min.map_or(Some(lo), |m| Some(m.min(lo)));
      max = max.map_or(Some(hi), |m| Some(m.max(hi)));
    }
  }
  min_end[pattern] = min;
  max_end[pattern] = max;
}
