use std::sync::Arc;

use minirehs_per_pattern::{
  Hit, Plan as PerPatternPlan, ascii_lower, find_all_hits_bytes, has_match_bytes,
};

use crate::errors::MvsError;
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
    Ok(Arc::new(Self {
      per_pattern,
      anchors,
      patterns: compiled,
      ac,
      always_on,
      lit_to_patterns,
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
    let mut min_end: Vec<Option<usize>> = vec![None; n];
    let mut max_end: Vec<Option<usize>> = vec![None; n];
    for &index in &self.always_on {
      present[index] = true;
    }
    if let Some(ac) = &self.ac {
      // 某模式有任一必需字面量在任意位置出现即为候选。
      // `find_overlapping_iter` 报告每一次出现（允许重叠），因此与更长
      // 匹配共享起点的字面量也能被看到；非重叠的 `find_iter` 会丢掉它，
      // 错误地剪掉该模式。
      for mat in ac.find_overlapping_iter(prefilter) {
        let lit_id = mat.pattern().as_usize();
        if lit_id >= self.lit_to_patterns.len() {
          continue;
        }
        let end = mat.end();
        for &pattern in &self.lit_to_patterns[lit_id] {
          present[pattern] = true;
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
    for (index, pattern) in self.patterns.iter().enumerate() {
      if !present[index] {
        continue;
      }
      if self
        .verify(
          index,
          pattern,
          min_end[index],
          max_end[index],
          data,
          handler,
        )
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
