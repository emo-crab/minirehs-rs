use std::sync::Arc;

use minirehs_per_pattern::{Hit, Plan as PerPatternPlan, find_all_hits_bytes};

use crate::build::build_plan;
use crate::errors::EngineError;
use crate::pattern::Pattern;
use minirehs_per_pattern::ascii_lower;

/// engine 后端的编译计划。
///
/// 每条模式都被分析出必需字面量（OR 语义），并在可能时分析出有界邻域
/// 窗口。group 级字面量集喂给 Teddy 位并行预过滤（tier 2），配标量
/// Aho-Corasick 参考执行器（tier 3）；必需字面量从不出现的模式绝不被
/// 验证，可窗口化的模式只在其字面量命中周围的小窗口内验证。共享的
/// `regex` 匹配器提供精确命中集，因此 engine 后端与 per_pattern oracle
/// 逐字节一致。
pub struct EnginePlan {
  /// 共享逐条匹配器（per_pattern oracle），用于精确命中上报与未窗口化
  /// / 常驻模式。
  pub(crate) per_pattern: PerPatternPlan,
  /// 每条模式的编译状态，按编译顺序。
  pub(crate) patterns: Vec<Pattern>,
  /// 预过滤路径共享的、已去重归一化的字面量集。
  pub(crate) literals: Vec<Vec<u8>>,
  /// 每个字面量所属的模式。
  pub(crate) lit_to_patterns: Vec<Vec<usize>>,
  /// 每次扫描都验证的模式（无可用字面量）。
  pub(crate) always_on: Vec<usize>,
  /// Teddy 位并行预过滤（tier 2，运行路径）。
  pub(crate) teddy: crate::teddy::Teddy,
  /// 标量 Aho-Corasick 参考执行器（tier 3，兜底）。
  pub(crate) scalar: Option<crate::aho::ScalarAc>,
  /// group 是否大小写不敏感（是则预过滤做 ASCII 小写化）。
  pub(crate) case_insensitive: bool,
  /// 命中是否上报精确偏移（`false` 表示仅存在性）。
  pub(crate) report_location: bool,
}

impl EnginePlan {
  /// 把 `patterns` 编译为 engine 计划。
  pub fn compile(
    patterns: &[String],
    case_insensitive: bool,
    dot_all: bool,
    multiline: bool,
    min_literal_len: usize,
    report_location: bool,
  ) -> Result<Arc<Self>, EngineError> {
    build_plan(
      patterns,
      case_insensitive,
      dot_all,
      multiline,
      min_literal_len,
      report_location,
    )
  }

  /// 扫描 `data`，把每条命中转发给 `handler`。
  ///
  /// 这是运行路径（tier 2）：Teddy 位并行预过滤定位候选，随后验证。
  /// `handler` 请求提前终止时返回 `false`。
  pub fn scan(&self, data: &str, handler: &mut dyn FnMut(Hit) -> bool) -> bool {
    self.scan_bytes(data.as_bytes(), handler)
  }

  /// 在字节 `data` 上扫描（`&[u8]` 入口）：字面量预过滤定位候选，再在
  /// 邻域窗口内用共享 `regex` 匹配器验证。命中集合与 `&str` 入口在合法
  /// UTF-8 上逐字节一致，非法 UTF-8 字节按 Go `regexp` 字节模式解码。
  ///
  /// `handler` 请求提前终止时返回 `false`。
  pub fn scan_bytes(&self, data: &[u8], handler: &mut dyn FnMut(Hit) -> bool) -> bool {
    let owned_lower = if self.case_insensitive {
      Some(ascii_lower(data))
    } else {
      None
    };
    let prefilter_data = owned_lower.as_deref().unwrap_or(data);
    let n = self.patterns.len();
    let mut had_hit = vec![false; n];
    let mut min_end = vec![None; n];
    let mut max_end = vec![None; n];
    self.teddy.scan(prefilter_data, |lit_id, start| {
      note_hit(
        self,
        lit_id,
        start,
        &mut had_hit,
        &mut min_end,
        &mut max_end,
      );
      true
    });
    self.verify_all(data, &had_hit, &min_end, &max_end, handler)
  }

  /// 通过 tier-3 标量 Aho-Corasick 参考路径扫描 `data`。
  ///
  /// 它是位并行路径不可用时的兜底，也是 Teddy 路径的独立参照：对同一
  /// 输入必须转发与 [`EnginePlan::scan`] 相同的命中。验证与运行路径
  /// 共享。
  pub fn scan_scalar(&self, data: &str, handler: &mut dyn FnMut(Hit) -> bool) -> bool {
    self.scan_scalar_bytes(data.as_bytes(), handler)
  }

  /// [`Self::scan_scalar`] 的字节入口。
  pub fn scan_scalar_bytes(&self, data: &[u8], handler: &mut dyn FnMut(Hit) -> bool) -> bool {
    let owned_lower = if self.case_insensitive {
      Some(ascii_lower(data))
    } else {
      None
    };
    let prefilter_data = owned_lower.as_deref().unwrap_or(data);
    let n = self.patterns.len();
    let mut had_hit = vec![false; n];
    let mut min_end = vec![None; n];
    let mut max_end = vec![None; n];
    if let Some(scalar) = &self.scalar {
      scalar.scan(prefilter_data, |lit_id, start| {
        note_hit(
          self,
          lit_id,
          start,
          &mut had_hit,
          &mut min_end,
          &mut max_end,
        );
        true
      });
    }
    self.verify_all(data, &had_hit, &min_end, &max_end, handler)
  }

  /// 按模式顺序验证每个候选（字面量命中或常驻），把其命中转发给
  /// `handler`。
  ///
  /// `handler` 请求提前终止时返回 `false`。
  fn verify_all(
    &self,
    data: &[u8],
    had_hit: &[bool],
    min_end: &[Option<usize>],
    max_end: &[Option<usize>],
    handler: &mut dyn FnMut(Hit) -> bool,
  ) -> bool {
    for (index, pattern) in self.patterns.iter().enumerate() {
      let present = had_hit[index] || self.always_on.contains(&index);
      if !present {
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

  /// 验证一个候选模式并把其命中转发给 `handler`。
  ///
  /// `min_end`/`max_end` 是该模式字面量命中的结束偏移（针对可窗口化
  /// 模式）。可窗口化模式在覆盖其全部命中的窗口内验证，其余模式在
  /// 整个输入上验证。`handler` 请求提前终止时返回 `Err(())`。
  fn verify(
    &self,
    index: usize,
    pattern: &Pattern,
    min_end: Option<usize>,
    max_end: Option<usize>,
    data: &[u8],
    handler: &mut dyn FnMut(Hit) -> bool,
  ) -> Result<(), ()> {
    // 对可窗口化且有命中的模式，并集窗口
    // `[min_end - head, max_end + tail]` 包含每个匹配：窗口内匹配不可能
    // 跨越边缘（否则其必需字面量终点会落在窗口外），且可窗口化模式
    // 不匹配空串。因此共享匹配器在该窗口上的结果与其在整个输入上的
    // 结果逐字节一致。不可窗口化模式在整个 `data` 上验证。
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
    if self.per_pattern.is_match_at_bytes(index, window)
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

  /// 每次扫描都验证的模式数（无可用字面量），供 group 元数据。
  pub fn num_always_on(&self) -> usize {
    self.always_on.len()
  }

  /// 镜像机器 blob 形式的编译机器态（每条模式的归一化字面量，以及
  /// 可窗口化时的邻域窗口）。
  ///
  /// 这就是 `.rehs` 镜像携带的、每个后端不透明的 payload：不含 regex
  /// 匹配器或预过滤状态，两者都在加载时重建。
  pub fn machines(&self) -> Vec<u8> {
    crate::machine::encode(&self.patterns)
  }
}

/// 把一个字面量命中记入所属模式的运行中边界。
fn note_hit(
  plan: &EnginePlan,
  lit_id: usize,
  start: usize,
  had_hit: &mut [bool],
  min_end: &mut [Option<usize>],
  max_end: &mut [Option<usize>],
) {
  let end = start + plan.literals[lit_id].len();
  for &pattern in &plan.lit_to_patterns[lit_id] {
    had_hit[pattern] = true;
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
