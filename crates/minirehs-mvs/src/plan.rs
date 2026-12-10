use std::sync::Arc;

use minirehs_per_pattern::{
  Hit, Plan as PerPatternPlan, ascii_lower, find_all_hits_bytes, has_match_bytes,
};

use crate::errors::MvsError;
use crate::marking::mark_prefilter;
use crate::pattern::Pattern;
use crate::prefilter::{build_prefilter, prefix_flags};
use aho_corasick::AhoCorasick;

/// mvs 后端的编译计划：覆盖各模式必需字面量的 group 级 Aho-Corasick
/// 预过滤，命中模式在邻域窗口内由共享 `regex` 匹配器验证。
///
/// 计划构建后不可变，可安全跨线程共享。
pub struct MvsPlan {
  /// 共享逐条匹配器（per_pattern oracle），用于精确偏移上报与常驻/降级
  /// 模式。
  pub(crate) per_pattern: PerPatternPlan,
  /// 每条模式的编译状态，按编译顺序。
  pub(crate) patterns: Vec<Pattern>,
  /// 覆盖所有可预过滤字面量的预过滤；没有任何模式有可用字面量时为
  /// `None`（无可预过滤者）。
  pub(crate) ac: Option<AhoCorasick>,
  /// 每次扫描都运行的模式（无可用字面量，或已降级）。
  pub(crate) always_on: Vec<usize>,
  /// 每个预过滤字面量所属的模式。
  pub(crate) lit_to_patterns: Vec<Vec<usize>>,
  /// 可窗口化模式所用的字面量（按字面量 id 索引，值为空表示该字面量
  /// 不属于任何可窗口化模式）。扫描时只为这些字面量维护最小/最大结束
  /// 偏移，避免对无窗口模式做无谓的逐事件合并。
  pub(crate) window_lits: Vec<Vec<usize>>,
  /// group 是否含可窗口化模式（无则可跳过偏移追踪分配与合并）。
  pub(crate) has_windowed: bool,
  /// 预过滤字面量的最大模式 fan-out（一个必需字面量被多少条模式共享）。
  /// 大 fan-out 的字面量出现时逐事件展开成本高，扫描走字面量去重档。
  pub(crate) max_fanout: usize,
  /// 每条模式的文本锚点标志 `(start, end)`，按编译顺序。
  pub(crate) anchors: Vec<(bool, bool)>,
  /// group 是否大小写不敏感（是则预过滤对数据做 ASCII 小写化）。
  pub(crate) case_insensitive: bool,
  /// 命中是否上报精确偏移（`false` 表示仅存在性）。
  pub(crate) report_location: bool,
}

impl MvsPlan {
  /// 把 `patterns` 编译为 mvs 计划。
  pub fn compile(
    patterns: &[String],
    case_insensitive: bool,
    dot_all: bool,
    multiline: bool,
    min_literal_len: usize,
    report_location: bool,
  ) -> Result<Arc<Self>, MvsError> {
    let prefixed: Vec<String> = patterns
      .iter()
      .map(|p| prefix_flags(p, case_insensitive, dot_all, multiline))
      .collect();
    let per_pattern =
      PerPatternPlan::compile(&prefixed, !report_location).map_err(|err| MvsError::Regex {
        index: err.pattern_index(),
        message: err.message().to_owned(),
      })?;
    let mut compiled: Vec<Pattern> = Vec::with_capacity(patterns.len());
    for (index, expression) in patterns.iter().enumerate() {
      let pattern = Pattern::compile(
        expression,
        case_insensitive,
        dot_all,
        multiline,
        min_literal_len,
        index,
      )?;
      compiled.push(pattern);
    }
    let (ac, lit_to_patterns, always_on) = build_prefilter(&compiled);
    let anchors = compiled.iter().map(|pat| pat.anchors).collect();
    let window_lits = build_window_lits(&compiled, &lit_to_patterns);
    // 只要有任何可窗口化模式就分配结束偏移区间（窗口化但无可预过滤
    // 字面量的模式区间恒为 None，但 verify 仍会按索引读取）；偏移合并
    // 本身只发生在可窗口化模式拥有字面量的字面量上（mark_prefilter）。
    let has_windowed = compiled.iter().any(|p| p.window.is_some());
    let max_fanout = lit_to_patterns.iter().map(|v| v.len()).max().unwrap_or(0);
    Ok(Arc::new(Self {
      per_pattern,
      anchors,
      patterns: compiled,
      ac,
      always_on,
      lit_to_patterns,
      window_lits,
      has_windowed,
      max_fanout,
      case_insensitive,
      report_location,
    }))
  }

  /// 扫描 `data`，把每条命中转发给 `handler`。
  ///
  /// `handler` 请求提前终止时返回 `false`。
  pub fn scan(&self, data: &str, handler: &mut dyn FnMut(Hit) -> bool) -> bool {
    self.scan_bytes(data.as_bytes(), handler)
  }

  /// 在字节 `data` 上扫描（`&[u8]` 入口）：字面量预过滤定位候选，再用
  /// 共享 `regex` 匹配器验证。命中集合与 `&str` 入口在合法 UTF-8 上逐字节
  /// 一致，非法 UTF-8 字节按 Go `regexp` 字节模式解码。
  ///
  /// `handler` 请求提前终止时返回 `false`。
  pub fn scan_bytes(&self, data: &[u8], handler: &mut dyn FnMut(Hit) -> bool) -> bool {
    // 预过滤数据：大小写不敏感 group 对 ASCII 小写化（字节级，非 ASCII
    // 原样），与字面量归一化一致。
    let owned_lower = if self.case_insensitive {
      Some(ascii_lower(data))
    } else {
      None
    };
    let prefilter = owned_lower.as_deref().unwrap_or(data);
    let n = self.patterns.len();
    // 候选 = 常驻模式 ∪ 有字面量被预过滤触发的模式。可窗口化模式的
    // 字面量命中同时累积最小/最大结束偏移，供窗口验证。
    let mut present: Vec<bool> = vec![false; n];
    // 字面量结束偏移区间只对可窗口化模式有意义：无窗口模式时不分配
    // （大规则集上每扫一次省 2×n×16B 的零化开销）。
    let mut min_end: Vec<Option<usize>> = if self.has_windowed {
      vec![None; n]
    } else {
      Vec::new()
    };
    let mut max_end: Vec<Option<usize>> = if self.has_windowed {
      vec![None; n]
    } else {
      Vec::new()
    };
    for &index in &self.always_on {
      present[index] = true;
    }
    mark_prefilter(self, prefilter, &mut present, &mut min_end, &mut max_end);
    for (index, pattern) in self.patterns.iter().enumerate() {
      if !present[index] {
        continue;
      }
      // 仅可窗口化模式读取字面量结束偏移区间；无窗口模式跳过索引。
      let (min_end_i, max_end_i) = match pattern.window {
        Some(_) => (min_end[index], max_end[index]),
        None => (None, None),
      };
      if self
        .verify(index, pattern, min_end_i, max_end_i, data, handler)
        .is_err()
      {
        return false;
      }
    }
    true
  }

  /// 验证一条候选模式并把其命中转发给 `handler`。
  ///
  /// 精确偏移与存在性都由共享 `regex` 匹配器提供（字节语义）：AC 预过滤
  /// 只决定"要不要验证"，验证本身用与 per_pattern oracle 同一引擎（精确
  /// 模式直接跑全匹配循环，不做存在性预检——候选已预过滤，省一次整段
  /// 扫描），因此命中集合构造上与 oracle 逐字节一致。可窗口化且有字面量命中的模式在
  /// 覆盖其全部命中的窗口内验证（窗口内匹配不可能跨越边缘，且可窗口化
  /// 模式不匹配空串，故结果与全段验证逐字节一致），其余模式在整个输入
  /// 上验证。
  ///
  /// `handler` 请求提前终止时返回 `Err(())`。
  fn verify(
    &self,
    index: usize,
    pattern: &Pattern,
    min_end: Option<usize>,
    max_end: Option<usize>,
    data: &[u8],
    handler: &mut dyn FnMut(Hit) -> bool,
  ) -> Result<(), ()> {
    let (lo, hi) = match pattern.window {
      Some(window) => match (min_end, max_end) {
        (Some(min), Some(max)) => (
          min.saturating_sub(window.head),
          max.saturating_add(window.tail).min(data.len()),
        ),
        _ => (0, data.len()),
      },
      None => (0, data.len()),
    };
    let window = &data[lo..hi];
    if self.report_location {
      for hit in find_all_hits_bytes(&self.per_pattern, index, window) {
        // 精确模式恒上报字节偏移；`None` 兜底不可达，但保留它使
        // 偏移平移保持全函数。
        let (from, to) = match (hit.from, hit.to) {
          (Some(from), Some(to)) => (from + lo, to + lo),
          _ => (0, 0),
        };
        if !handler(Hit {
          pattern: index,
          from: Some(from),
          to: Some(to),
        }) {
          return Err(());
        }
      }
      return Ok(());
    }
    // 存在性用 find 快路径（与 is_match 判定相同，实测更快）。
    if has_match_bytes(&self.per_pattern, index, window)
      && !handler(Hit {
        pattern: index,
        from: None,
        to: None,
      })
    {
      return Err(());
    }
    Ok(())
  }

  /// 镜像机器 blob 形式的编译机器态（每条模式归一化字面量、锚点与可
  /// 窗口化时的邻域窗口）。
  ///
  /// 这就是 `.rehs` 镜像携带的、每个后端不透明的 payload：不含 regex
  /// 匹配器或预过滤状态，两者都在加载时重建。
  pub fn machines(&self) -> Vec<u8> {
    crate::machine::encode(&self.patterns)
  }

  /// 每次扫描都验证的模式数（无可用字面量或已降级），供 group 元数据。
  pub fn num_always_on(&self) -> usize {
    self.always_on.len()
  }

  /// 每条模式的文本锚点标志 `(start, end)`，按编译顺序。
  pub fn pattern_anchors(&self) -> &[(bool, bool)] {
    &self.anchors
  }
}

/// 计算每个字面量 id 是否属于某可窗口化模式（值为该模式的索引列表，
/// 空表示不属于）。可窗口化模式必然携带字面量（窗口分析要求非空宽度），
/// 故其字面量一定在 `lit_to_patterns` 中。
pub(crate) fn build_window_lits(
  patterns: &[crate::pattern::Pattern],
  lit_to_patterns: &[Vec<usize>],
) -> Vec<Vec<usize>> {
  let mut out: Vec<Vec<usize>> = vec![Vec::new(); lit_to_patterns.len()];
  for (pattern_index, pattern) in patterns.iter().enumerate() {
    if pattern.window.is_none() {
      continue;
    }
    for (lit_id, pats) in lit_to_patterns.iter().enumerate() {
      if pats.contains(&pattern_index) {
        out[lit_id].push(pattern_index);
      }
    }
  }
  out
}
