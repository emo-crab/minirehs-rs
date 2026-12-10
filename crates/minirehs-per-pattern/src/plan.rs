use regex::bytes::Regex;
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
/// 匹配器以字节语义（`regex::bytes::Regex`）编译：非法 UTF-8 字节按
/// Go `regexp` 字节模式一致地解码为替换字符，使 `&[u8]` 入口与 Go
/// oracle 逐字节一致；`&str` 入口在合法 UTF-8 上与字节路径完全等价。
/// regex 以 `Arc` 共享：编译机器在构建期一次性分配，供任意多个并发
/// 扫描只读复用。
#[derive(Clone)]
pub struct Plan {
  patterns: Vec<Arc<Regex>>,
  existence_only: bool,
}

impl Plan {
  /// 判断 `index` 处模式是否在 `data` 中任意位置匹配。
  pub fn is_match_at(&self, index: usize, data: &str) -> bool {
    self.patterns[index].is_match(data.as_bytes())
  }

  /// 判断 `index` 处模式是否在字节 `data` 中任意位置匹配。
  pub fn is_match_at_bytes(&self, index: usize, data: &[u8]) -> bool {
    self.patterns[index].is_match(data)
  }

  /// 编译全部表达式（已携带 group 级标志前缀）。
  ///
  /// 规则数 >1 时按线程池并行编译（上限 4，与编译资源约定一致）：编译
  /// 成本几乎全在逐条 `regex` 匹配器构造上，GetRequest 规模（4265 条）
  /// 实测约 2.6 倍加速；单条时直接内联编译。
  ///
  /// 错误携带第一条编译失败表达式的零基索引（与串行同义）。
  pub fn compile(expressions: &[String], existence_only: bool) -> Result<Self, PerPatternError> {
    let workers = compile_worker_count(expressions.len());
    let results: Vec<WorkerResult> = if workers <= 1 {
      vec![compile_worker(expressions)]
    } else {
      let mut results = Vec::with_capacity(workers);
      let handles: Vec<_> = (0..workers)
        .map(|worker| {
          let per = expressions.len().div_ceil(workers);
          let start = (worker * per).min(expressions.len());
          let end = (start + per).min(expressions.len());
          let slice = expressions[start..end].to_vec();
          std::thread::spawn(move || compile_worker(&slice))
        })
        .collect();
      for handle in handles {
        // 池内线程只处理本库构造的表达式切片，不会 panic；join 失败
        // 按内部错误处理，保持本函数不 panic 的约定。
        results.push(handle.join().unwrap_or_else(|_| internal_compile_error()));
      }
      results
    };
    let mut patterns = Vec::with_capacity(expressions.len());
    for res in results {
      for item in res {
        match item {
          Ok(re) => patterns.push(re),
          Err((offset, message)) => {
            return Err(PerPatternError::Compile {
              index: patterns.len() + offset,
              message,
            });
          }
        }
      }
    }
    Ok(Self {
      patterns,
      existence_only,
    })
  }
}

/// 并行编译的线程数：规则数不足时无并行收益，上限 4（编译资源约定）。
fn compile_worker_count(len: usize) -> usize {
  std::thread::available_parallelism()
    .map(|n| n.get())
    .unwrap_or(4)
    .min(4)
    .min(len)
    .max(1)
}

/// 单个 worker 的编译结果：每条表达式的匹配器，或（切片内偏移 + 消息）。
type WorkerResult = Vec<Result<Arc<Regex>, (usize, String)>>;

/// 编译一个连续表达式切片；错误记录为（切片内偏移 + 消息）。
fn compile_worker(slice: &[String]) -> WorkerResult {
  slice
    .iter()
    .enumerate()
    .map(|(offset, expr)| {
      Regex::new(expr)
        .map(Arc::new)
        .map_err(|err| (offset, err.to_string()))
    })
    .collect()
}

/// 线程池 join 失败的兜底错误（内部状态异常，非用户表达式问题）。
fn internal_compile_error() -> WorkerResult {
  vec![Err((0, "regex compile worker failed".to_owned()))]
}

/// 单个匹配器上的 Go `regexp` 非重叠全匹配循环（字节语义）。
///
/// 与 Go `regexp` 字节模式在边界上 1:1 一致：空匹配处按一个字节前进，
/// 且跳过起点恰好落在上一个匹配结束处的空匹配；输入末尾额外报告最后一个
/// 空匹配。`&str` 入口在合法 UTF-8 上与其历史 rune 前进行为等价（无
/// 空匹配规则时完全相同）。
fn go_find_all_bytes(re: &Regex, data: &[u8], out: &mut Vec<(usize, usize)>) {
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
      // Go 字节模式在空匹配处按一个字节前进；输入末尾终止循环。
      pos = if pos >= end { end + 1 } else { pos + 1 };
    } else {
      pos = to;
    }
  }
}

/// 用 per_pattern 后端扫描 `data`，把每条命中转发给 `handler`。
///
/// 按输入顺序逐模式发出命中，单条模式的命中按偏移升序。`existence_only`
/// 模式下命中模式恰好产出一条无偏移哨兵命中；否则每条命中携带精确的
/// `[from, to)` 区间。`handler` 请求提前终止时返回 `false`。
pub fn run(plan: &Plan, data: &str, handler: &mut dyn FnMut(Hit) -> bool) -> bool {
  run_bytes(plan, data.as_bytes(), handler)
}

/// [`run`] 的字节入口：在 `&[u8]` 上扫描（非法 UTF-8 字节按 Go `regexp`
/// 字节模式解码）。其余语义与 [`run`] 相同。
pub fn run_bytes(plan: &Plan, data: &[u8], handler: &mut dyn FnMut(Hit) -> bool) -> bool {
  // 仅存在性模式需要先行整段 `is_match`（它本身就是存在性判定）；
  // 精确模式直接跑全匹配循环（候选=全部模式，一次整段扫描而非
  // 存在性预检 + 全匹配两次）。
  let exists = if plan.existence_only {
    // 存在性用 find 快路径（与 is_match 判定相同，实测更快）。
    plan
      .patterns
      .iter()
      .map(|re| re.find(data).is_some())
      .collect::<Vec<_>>()
  } else {
    vec![true; plan.patterns.len()]
  };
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
    go_find_all_bytes(re, data, &mut spans);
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
  find_hits_bytes(plan, index, data.as_bytes())
}

/// [`find_hits`] 的字节入口。
pub fn find_hits_bytes(plan: &Plan, index: usize, data: &[u8]) -> Vec<Hit> {
  if !plan.patterns[index].is_match(data) {
    return Vec::new();
  }
  find_all_hits_bytes(plan, index, data)
}

/// `index` 处模式在 `data` 上的全部命中，不做存在性预检。
///
/// 与 [`find_hits_bytes`] 结果相同，但省去先行的整段 `is_match` 扫描。
/// 供预过滤后端（mvs / engine）的验证路径使用：候选模式已经过预过滤，
/// 直接跑全匹配循环，命中即报、未命中返回空（一次整段扫描而非两次）。
/// `existence_only` 计划下与 [`find_hits_bytes`] 一致地返回哨兵命中。
pub fn find_all_hits_bytes(plan: &Plan, index: usize, data: &[u8]) -> Vec<Hit> {
  if plan.existence_only {
    return vec![Hit {
      pattern: index,
      from: None,
      to: None,
    }];
  }
  let re = &plan.patterns[index];
  let mut spans = Vec::new();
  go_find_all_bytes(re, data, &mut spans);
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
  plan.patterns[index].is_match(data.as_bytes())
}

/// `index` 处模式是否在字节 `data` 中任意位置匹配（存在性）。
///
/// 用 `find(..).is_some()` 而非 `is_match`：两者判定完全相同，但
/// `regex` crate 在 1.13 上 `find` 路径实测显著快于 `is_match`
/// （MITM 81 规则 x 全量语料约 1.8x，见 RUNTIME_PERFORMANCE.md「对比
/// Go 上游」节的成本分解）。
pub fn has_match_bytes(plan: &Plan, index: usize, data: &[u8]) -> bool {
  plan.patterns[index].find(data).is_some()
}
