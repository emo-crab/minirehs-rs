//! 预过滤事件 → 候选模式标记。
//!
//! 事件流（字面量 id, 结束偏移）来自 aho-corasick 或 Teddy SIMD 内核
//! 之一（`mark_prefilter` 分派；内核池即全量字面量表，id 无需映射），
//! 事件集与单一全量 AC 逐字节一致，共用同一套簿记：
//! - `cand`/`present`：候选 = 每个 AND 子句都已有字面量出现的模式
//!   （子句内字面量是 OR，子句间是 AND——任何真实匹配都包含每个子句
//!   的至少一个字面量，故候选裁剪不改变命中集合，只减少验证数）；
//! - 字面量结束偏移区间（min/max，扫描代数区分新旧）：供可窗口化模式
//!   合并出覆盖其全部命中的验证窗口；
//! - 高共享字面量的重复出现不重复展开：每个字面量本扫只触发一次子句
//!   展开，每个模式只标记一次候选。
//!
//! 簿记状态（候选标记、子句触发、字面量偏移区间、可窗口化候选收集器）
//! 放在**线程本地 scratch** 里跨扫描复用：连续扫描落在同一线程时不重
//! 新分配，触发/候选数组按扫描重置，字面量区间用扫描代数（epoch）区分
//! 新旧，避免整段清零。
//!
//! `find_overlapping_iter`（及 Teddy 内核）报告每一次出现（允许重叠），
//! 因此与更长匹配共享起点的字面量也能被看到；非重叠的 `find_iter` 会
//! 丢掉它，错误地剪掉该模式。

use std::cell::RefCell;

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
/// （区间有效）；`windowed_cand` 收集本扫新成候选的可窗口化模式。
struct Scratch {
  epoch: usize,
  cand: Vec<bool>,
  clause_fired: Vec<bool>,
  lits: LitEnds,
  windowed_cand: Vec<usize>,
}

thread_local! {
  static SCRATCH: RefCell<Scratch> = RefCell::new(Scratch {
    epoch: 0,
    cand: Vec::new(),
    clause_fired: Vec::new(),
    lits: LitEnds::default(),
    windowed_cand: Vec::new(),
  });
}

impl Scratch {
  /// 开始一次扫描：代数自增、缓冲按需重建（计划变化时）、触发/候选
  /// 数组清零。
  fn begin(&mut self, plan: &MvsPlan) {
    let n = plan.patterns.len();
    let nlits = plan.lit_to_clauses.len();
    self.epoch = self.epoch.wrapping_add(1);
    if self.cand.len() != n || self.clause_fired.len() != plan.clause_count {
      self.cand = vec![false; n];
      self.clause_fired = vec![false; plan.clause_count];
    }
    if plan.has_windowed && self.lits.seen.len() != nlits {
      self.lits.seen = vec![0; nlits];
      self.lits.min = vec![0; nlits];
      self.lits.max = vec![0; nlits];
    }
    for b in self.cand.iter_mut() {
      *b = false;
    }
    for b in self.clause_fired.iter_mut() {
      *b = false;
    }
    self.windowed_cand.clear();
  }

  /// 处理一个预过滤事件（字面量 `lit_id` 在偏移 `end` 结束）。
  fn handle_event(&mut self, plan: &MvsPlan, lit_id: usize, end: usize, present: &mut [bool]) {
    let nlits = plan.lit_to_clauses.len();
    if lit_id >= nlits {
      return;
    }
    if plan.has_windowed {
      if self.lits.seen[lit_id] != self.epoch {
        self.lits.seen[lit_id] = self.epoch;
        self.lits.min[lit_id] = end;
        self.lits.max[lit_id] = end;
      } else {
        if end < self.lits.min[lit_id] {
          self.lits.min[lit_id] = end;
        }
        if end > self.lits.max[lit_id] {
          self.lits.max[lit_id] = end;
        }
      }
    }
    for &clause in &plan.lit_to_clauses[lit_id] {
      if self.clause_fired[clause] {
        continue;
      }
      self.clause_fired[clause] = true;
      for &pattern in &plan.clause_to_patterns[clause] {
        if self.cand[pattern] {
          continue;
        }
        let clauses = &plan.pattern_clauses[pattern];
        let complete = clauses.iter().all(|&c| self.clause_fired[c]);
        if !complete {
          continue;
        }
        self.cand[pattern] = true;
        present[pattern] = true;
        if plan.has_windowed && plan.patterns[pattern].window.is_some() {
          self.windowed_cand.push(pattern);
        }
      }
    }
  }

  /// 收尾一次扫描：把新成候选的可窗口化模式的偏移区间合并进输出。
  fn finish(&self, plan: &MvsPlan, min_end: &mut [Option<usize>], max_end: &mut [Option<usize>]) {
    if !plan.has_windowed {
      return;
    }
    for &pattern in &self.windowed_cand {
      merge_offsets(plan, pattern, &self.lits, self.epoch, min_end, max_end);
    }
  }
}

/// 在 `present`/`min_end`/`max_end` 上累积预过滤结果（`always_on` 模式
/// 由调用方预先置位）：事件源二选一——aho-corasick（覆盖全部字面量）
/// 或 Teddy SIMD 内核（池即全量字面量表，id 与 `lit_to_clauses` 同序，
/// 无需映射）；子句触发按字面量去重，候选集合与单一全量 aho-corasick
/// 逐字节一致。
pub(crate) fn mark_prefilter(
  plan: &MvsPlan,
  prefilter: &[u8],
  present: &mut [bool],
  min_end: &mut [Option<usize>],
  max_end: &mut [Option<usize>],
) {
  SCRATCH.with(|cell| {
    let mut scratch = cell.borrow_mut();
    scratch.begin(plan);
    // AC 事件流（与内核互斥；AC 池即全量字面量表，id 与
    // `lit_to_clauses` 同序，无需映射）：逐事件簿记内联在循环里（与
    // M8 热路径同构）。方法调用形态在高事件量规则集（如 Zero16K 单扫
    // 16k 事件）有逐事件开销，故不用。
    if let Some(ac) = &plan.ac {
      let nlits = plan.lit_to_clauses.len();
      let windowed = plan.has_windowed;
      let epoch = scratch.epoch;
      let Scratch {
        cand,
        clause_fired,
        lits,
        windowed_cand,
        ..
      } = &mut *scratch;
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
    }
    // 内核事件流（与 AC 互斥；池即全量字面量表，id 无需映射；事件数
    // = 精确命中，稀疏，走方法调用形态足够）。
    if let Some(teddy) = &plan.teddy {
      let mut mark = |lit_id: usize, end: usize| {
        scratch.handle_event(plan, lit_id, end, present);
      };
      crate::teddy_scan::scan(teddy, prefilter, &mut mark);
    }
    scratch.finish(plan, min_end, max_end);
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
