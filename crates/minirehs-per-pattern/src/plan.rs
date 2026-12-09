use regex::Regex;
use std::sync::Arc;

use crate::errors::PerPatternError;

/// per_pattern 后端报告的一条命中。
///
/// `from`/`to` 是输入中的字节偏移，半开区间 `[from, to)`；仅存在性
/// 命中两者均为 `None`（Go 上游对同一批命中报告 `From`/`To` 等于
/// `-1`）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hit {
  /// 命中模式在编译输入中的零基索引。
  pub pattern: usize,
  /// 命中起始字节偏移；仅存在性模式下为 `None`。
  pub from: Option<usize>,
  /// 命中结束字节偏移（不含）；仅存在性模式下为 `None`。
  pub to: Option<usize>,
}

/// per_pattern 后端编译后的 group：每条模式一个已编译 regex。
///
/// regex 以 `Arc` 共享：编译机器在构建期一次性分配，供任意多个
/// 并发扫描只读复用。
#[derive(Clone)]
pub struct Plan {
  patterns: Vec<Arc<Regex>>,
  existence_only: bool,
}

impl Plan {
  /// 判断 `index` 处模式是否在 `data` 中任意位置匹配。
  pub fn is_match_at(&self, index: usize, data: &str) -> bool {
    self.patterns[index].is_match(data)
  }

  /// 编译全部表达式（已携带 group 级标志前缀）。
  ///
  /// 错误携带第一条编译失败表达式的零基索引。
  pub fn compile(expressions: &[String], existence_only: bool) -> Result<Self, PerPatternError> {
    let mut patterns = Vec::with_capacity(expressions.len());
    for (index, expr) in expressions.iter().enumerate() {
      match Regex::new(expr) {
        Ok(re) => patterns.push(Arc::new(re)),
        Err(err) => {
          return Err(PerPatternError::Compile {
            index,
            message: err.to_string(),
          });
        }
      }
    }
    Ok(Self {
      patterns,
      existence_only,
    })
  }
}

/// Go `regexp` 非重叠全匹配循环，字节偏移版。
///
/// `find_iter` 与它在边界上有一处不同：当模式可匹配空串时，Go 会
/// 在输入末尾报告最后一个空匹配；Go 还会跳过起点恰好落在上一个
/// 匹配结束处的空匹配（Rust 不跳过）。循环按 1:1 复刻，使 per_pattern
/// 后端在任意输入（含空匹配）上都与 Go oracle 逐字节一致。
fn go_find_all(re: &Regex, data: &str, out: &mut Vec<(usize, usize)>) {
  let end = data.len();
  let mut pos = 0usize;
  let mut prev_match_end: Option<usize> = None;
  while pos <= end {
    let Some(found) = re.find_at(data, pos) else {
      break;
    };
    let (from, to) = (found.start(), found.end());
    let empty = to == from;
    if !(empty && Some(from) == prev_match_end) {
      out.push((from, to));
    }
    prev_match_end = Some(to);
    if empty {
      // Go 在空匹配处按一个 rune 宽度前进；输入末尾终止循环。
      pos = if pos >= end {
        end + 1
      } else {
        pos + data[pos..].chars().next().map_or(1, |c| c.len_utf8())
      };
    } else {
      pos = to;
    }
  }
}

/// 用 per_pattern 后端扫描 `data`，把每条命中转发给 `handler`。
///
/// 按输入顺序逐模式发出命中，单条模式的命中按偏移升序。`existence_only`
/// 模式下命中模式恰好产出一条无偏移哨兵命中；否则每条命中携带精确的
/// `[from, to)` 区间。
///
/// `handler` 请求提前终止时返回 `false`。
pub fn run(plan: &Plan, data: &str, handler: &mut dyn FnMut(Hit) -> bool) -> bool {
  let exists = plan
    .patterns
    .iter()
    .map(|re| re.is_match(data))
    .collect::<Vec<_>>();
  for (pattern, re) in plan.patterns.iter().enumerate() {
    if !exists[pattern] {
      continue;
    }
    if plan.existence_only {
      if !handler(Hit {
        pattern,
        from: None,
        to: None,
      }) {
        return false;
      }
      continue;
    }
    let mut spans = Vec::new();
    go_find_all(re, data, &mut spans);
    for (from, to) in spans {
      if !handler(Hit {
        pattern,
        from: Some(from),
        to: Some(to),
      }) {
        return false;
      }
    }
  }
  true
}

/// `index` 处模式在 `data` 上的全部命中，按偏移升序（Go `regexp` 非重叠
/// 全匹配语义）。
pub fn find_hits(plan: &Plan, index: usize, data: &str) -> Vec<Hit> {
  if !plan.is_match_at(index, data) {
    return Vec::new();
  }
  if plan.existence_only {
    return vec![Hit {
      pattern: index,
      from: None,
      to: None,
    }];
  }
  let re = &plan.patterns[index];
  let mut spans = Vec::new();
  go_find_all(re, data, &mut spans);
  spans
    .into_iter()
    .map(|(from, to)| Hit {
      pattern: index,
      from: Some(from),
      to: Some(to),
    })
    .collect()
}

/// `index` 处模式是否在 `data` 中任意位置匹配。
pub fn is_match(plan: &Plan, index: usize, data: &str) -> bool {
  plan.is_match_at(index, data)
}
