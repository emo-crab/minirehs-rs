use std::sync::Arc;

use aho_corasick::AhoCorasick;
use minirehs_per_pattern::{Hit, Plan as PerPatternPlan};

use crate::errors::MvsError;
use crate::exists::exists;
use crate::pattern::Pattern;

/// mvs 后端的编译计划：逐模式 Glushkov NFA，外加覆盖各模式必需字面量
/// 的 group 级 Aho-Corasick 预过滤。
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
    let ascii_lower = if self.case_insensitive {
      Some(ascii_lower_of(data))
    } else {
      None
    };
    let prefilter_data: &str = match &ascii_lower {
      Some(lower) => std::str::from_utf8(lower).map_or(data, |lower| lower),
      None => data,
    };
    let mut candidates: Vec<bool> = vec![false; self.patterns.len()];
    if let Some(ac) = &self.ac {
      // 某模式有任一必需字面量在任意位置出现即为候选。
      // `find_overlapping_iter` 报告每一次出现（允许重叠），因此与更长
      // 匹配共享起点的字面量也能被看到；非重叠的 `find_iter` 会丢掉它，
      // 错误地剪掉该模式。
      for mat in ac.find_overlapping_iter(prefilter_data) {
        let lit_id = mat.pattern().as_usize();
        if lit_id < self.lit_to_patterns.len() {
          for &pattern in &self.lit_to_patterns[lit_id] {
            candidates[pattern] = true;
          }
        }
      }
    }
    for (index, pattern) in self.patterns.iter().enumerate() {
      let present = candidates[index] || self.always_on.contains(&index);
      if !present {
        continue;
      }
      if self.verify(index, pattern, data, handler).is_err() {
        return false;
      }
    }
    true
  }

  /// 验证一条模式并把其命中转发给 `handler`。
  ///
  /// `handler` 请求提前终止时返回 `Err(())`。
  fn verify(
    &self,
    index: usize,
    pattern: &Pattern,
    data: &str,
    handler: &mut dyn FnMut(Hit) -> bool,
  ) -> Result<(), ()> {
    if self.report_location {
      // 精确偏移来自共享逐条匹配器（与 per_pattern oracle 同一引擎），
      // 因此命中集合构造上与 oracle 逐字节一致。
      for hit in minirehs_per_pattern::find_hits(&self.per_pattern, index, data) {
        if !handler(hit) {
          return Err(());
        }
      }
      return Ok(());
    }
    // 存在性快路径：Glushkov NFA 以纯位并行运算判定存在性；只有它无法
    // 表达的模式才走共享匹配器。
    let hit = match &pattern.nfa {
      Some(nfa) => exists(nfa, data),
      None => minirehs_per_pattern::is_match(&self.per_pattern, index, data),
    };
    if hit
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

  /// 镜像机器 blob 形式的编译机器态（每条模式可选的 NFA、其归一化
  /// 字面量与锚点）。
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

/// 由各模式的字面量构建 group 级预过滤。
///
/// 字面量去重（一条模式可贡献多个）；完全没有字面量时 `ac` 为 `None`。
pub(crate) fn build_prefilter(
  patterns: &[Pattern],
) -> (Option<AhoCorasick>, Vec<Vec<usize>>, Vec<usize>) {
  let mut literals: Vec<Vec<u8>> = Vec::new();
  let mut lit_to_patterns: Vec<Vec<usize>> = Vec::new();
  let mut always_on = Vec::new();
  for (index, pattern) in patterns.iter().enumerate() {
    if pattern.literals.is_empty() {
      always_on.push(index);
      continue;
    }
    for lit in &pattern.literals {
      let lit_id = match literals.iter().position(|existing| *existing == *lit) {
        Some(existing) => existing,
        None => {
          literals.push(lit.clone());
          lit_to_patterns.push(Vec::new());
          literals.len() - 1
        }
      };
      if !lit_to_patterns[lit_id].contains(&index) {
        lit_to_patterns[lit_id].push(index);
      }
    }
  }
  if literals.is_empty() {
    return (None, lit_to_patterns, always_on);
  }
  let ac = AhoCorasick::builder()
    .match_kind(aho_corasick::MatchKind::Standard)
    .build(literals)
    .ok();
  (ac, lit_to_patterns, always_on)
}

/// 构造一条模式的带标志前缀表达式。
///
/// 前缀按 Go 上游顺序 `i`、`s`、`m` 发出；其余情况下模式按原样编译。
pub(crate) fn prefix_flags(
  expr: &str,
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
) -> String {
  let mut prefix = String::new();
  if case_insensitive {
    prefix.push('i');
  }
  if dot_all {
    prefix.push('s');
  }
  if multiline {
    prefix.push('m');
  }
  if prefix.is_empty() {
    expr.to_owned()
  } else {
    format!("(?{prefix}){expr}")
  }
}

/// 对 `data` 做 ASCII 小写化（非 ASCII 字节原样通过）。
fn ascii_lower_of(data: &str) -> Vec<u8> {
  let mut out = Vec::with_capacity(data.len());
  for &b in data.as_bytes() {
    out.push(b.to_ascii_lowercase());
  }
  out
}
