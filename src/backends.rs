//! 公共 `Group` API 的后端适配器。
//!
//! 每个后端是一个薄适配器：把 group 的模式编译为共享的 [`ScanPlan`]，并
//! 上报模式锚定元数据。后端本体位于各自的 crate；本模块只负责把它们接
//! 进 `Group` 的构建路径。

use std::sync::Arc;

use minirehs_engine::EnginePlan;
use minirehs_mvs::MvsPlan;
use minirehs_per_pattern::Plan;

use crate::backend::{Backend, ScanPlan};
use crate::errors::{Error, Result};

use crate::Match;
use crate::options::Options;
use crate::pattern_info::{Anchor, PatternInfo};

/// 校验编译输入并用选中的后端编译。
///
/// 返回扫描计划、常驻模式数与逐模式锚定元数据。可能失败于
/// [`Error::EmptyPatterns`]、[`Error::EmptyExpression`] 或所选后端的
/// 编译错误。
pub(crate) fn compile_group(
  patterns: &[String],
  options: &Options,
) -> Result<(Arc<dyn ScanPlan>, usize, Vec<PatternInfo>)> {
  if patterns.is_empty() {
    return Err(Error::EmptyPatterns);
  }
  for (index, p) in patterns.iter().enumerate() {
    if p.is_empty() {
      return Err(Error::EmptyExpression { index });
    }
  }
  let backend: Arc<dyn Backend> = match options.backend() {
    crate::Backend::PerPattern => Arc::new(PerPatternBackend),
    crate::Backend::Mvs => Arc::new(MvsBackend),
    crate::Backend::Engine => Arc::new(EngineBackend),
  };
  let (plan, always_on, anchors) = backend.compile(options, patterns, 0)?;
  let pattern_infos = patterns
    .iter()
    .zip(anchors.iter())
    .map(|(expression, &anchored)| PatternInfo {
      expression: expression.clone(),
      case_insensitive: options.case_insensitive_enabled(),
      dot_all: options.dot_all_enabled(),
      multiline: options.multiline_enabled(),
      anchored,
    })
    .collect();
  Ok((plan, always_on, pattern_infos))
}

struct EngineBackend;

impl Backend for EngineBackend {
  fn compile(
    &self,
    options: &Options,
    patterns: &[String],
    _pattern_index: usize,
  ) -> std::result::Result<(Arc<dyn ScanPlan>, usize, Vec<Anchor>), Error> {
    let plan = EnginePlan::compile(
      patterns,
      options.case_insensitive_enabled(),
      options.dot_all_enabled(),
      options.multiline_enabled(),
      options.min_literal_len(),
      !options.existence_only_enabled(),
    )
    .map_err(Error::Engine)?;
    let always_on = plan.num_always_on();
    // engine 计划把不可窗口化的模式降级为全量验证；锚定元数据保持
    // 保守的顶层分类。
    let anchors = patterns
      .iter()
      .map(|expression| PatternInfo::from_expression(expression))
      .collect();
    Ok((Arc::new(EnginePlanWrapper { plan }), always_on, anchors))
  }
}

struct EnginePlanWrapper {
  plan: Arc<EnginePlan>,
}

impl ScanPlan for EnginePlanWrapper {
  fn scan(&self, data: &str, handler: &mut dyn FnMut(Match) -> bool) -> bool {
    self.plan.scan(data, &mut |hit| {
      handler(Match {
        pattern: hit.pattern,
        from: hit.from,
        to: hit.to,
      })
    })
  }

  fn machines(&self) -> Option<Vec<u8>> {
    Some(self.plan.machines())
  }
}

struct MvsBackend;

impl Backend for MvsBackend {
  fn compile(
    &self,
    options: &Options,
    patterns: &[String],
    _pattern_index: usize,
  ) -> std::result::Result<(Arc<dyn ScanPlan>, usize, Vec<Anchor>), Error> {
    let plan = MvsPlan::compile(
      patterns,
      options.case_insensitive_enabled(),
      options.dot_all_enabled(),
      options.multiline_enabled(),
      options.min_literal_len(),
      !options.existence_only_enabled(),
    )
    .map_err(Error::Mvs)?;
    let always_on = plan.num_always_on();
    let anchors = plan
      .pattern_anchors()
      .iter()
      .map(|&(start, end)| Anchor::from_parts(start, end))
      .collect();
    Ok((Arc::new(MvsPlanWrapper { plan }), always_on, anchors))
  }
}

struct MvsPlanWrapper {
  plan: Arc<MvsPlan>,
}

impl ScanPlan for MvsPlanWrapper {
  fn scan(&self, data: &str, handler: &mut dyn FnMut(Match) -> bool) -> bool {
    self.plan.scan(data, &mut |hit| {
      handler(Match {
        pattern: hit.pattern,
        from: hit.from,
        to: hit.to,
      })
    })
  }

  fn scan_bytes(&self, data: &[u8], handler: &mut dyn FnMut(Match) -> bool) -> bool {
    self.plan.scan_bytes(data, &mut |hit| {
      handler(Match {
        pattern: hit.pattern,
        from: hit.from,
        to: hit.to,
      })
    })
  }

  fn machines(&self) -> Option<Vec<u8>> {
    Some(self.plan.machines())
  }
}

struct PerPatternBackend;

impl Backend for PerPatternBackend {
  fn compile(
    &self,
    options: &Options,
    patterns: &[String],
    _pattern_index: usize,
  ) -> std::result::Result<(Arc<dyn ScanPlan>, usize, Vec<Anchor>), Error> {
    // 用 group 级标志前缀重新编译每条模式（Go 上游 buildExprWithFlags
    // 顺序：(?i)(?s)(?m)）。per_pattern 错误已携带失败模式的索引。
    let prefixed = patterns
      .iter()
      .map(|p| prefix_flags(p, options))
      .collect::<Vec<_>>();
    let plan = Plan::compile(&prefixed, options.existence_only_enabled())?;
    // per_pattern 后端不做任何预过滤：所有模式都是常驻，锚定保持
    // 保守的顶层分类。
    let anchors = patterns
      .iter()
      .map(|expression| PatternInfo::from_expression(expression))
      .collect();
    Ok((Arc::new(PerPatternPlan(plan)), patterns.len(), anchors))
  }
}

struct PerPatternPlan(Plan);

impl ScanPlan for PerPatternPlan {
  fn scan(&self, data: &str, handler: &mut dyn FnMut(Match) -> bool) -> bool {
    minirehs_per_pattern::run(&self.0, data, &mut |hit| {
      handler(Match {
        pattern: hit.pattern,
        from: hit.from,
        to: hit.to,
      })
    })
  }

  fn scan_bytes(&self, data: &[u8], handler: &mut dyn FnMut(Match) -> bool) -> bool {
    minirehs_per_pattern::run_bytes(&self.0, data, &mut |hit| {
      handler(Match {
        pattern: hit.pattern,
        from: hit.from,
        to: hit.to,
      })
    })
  }

  fn machines(&self) -> Option<Vec<u8>> {
    // per_pattern oracle 没有可导出的自编译机器态。
    None
  }
}

/// 构造一条模式的带标志前缀表达式。
///
/// 前缀按 Go 上游顺序 `i`、`s`、`m` 发出；其余情况下模式按原样编译。
fn prefix_flags(expr: &str, options: &Options) -> String {
  let mut prefix = String::new();
  if options.case_insensitive_enabled() {
    prefix.push('i');
  }
  if options.dot_all_enabled() {
    prefix.push('s');
  }
  if options.multiline_enabled() {
    prefix.push('m');
  }
  if prefix.is_empty() {
    expr.to_owned()
  } else {
    format!("(?{prefix}){expr}")
  }
}

/// 从镜像机器 blob 及其表达式重建扫描计划，按镜像记录的后端分派。
pub(crate) fn load_plan(
  patterns: &[String],
  options: &Options,
  machines: &[u8],
) -> Result<(Arc<dyn ScanPlan>, usize, Vec<Anchor>)> {
  match options.backend() {
    crate::Backend::Mvs => {
      let plan = minirehs_mvs::load_machines(
        patterns,
        options.case_insensitive_enabled(),
        options.dot_all_enabled(),
        options.multiline_enabled(),
        !options.existence_only_enabled(),
        machines,
      )
      .map_err(|reason| Error::ImageCorrupt { reason })?;
      let always_on = plan.num_always_on();
      let anchors = plan
        .pattern_anchors()
        .iter()
        .map(|&(start, end)| Anchor::from_parts(start, end))
        .collect();
      Ok((Arc::new(MvsPlanWrapper { plan }), always_on, anchors))
    }
    crate::Backend::Engine => {
      let plan = minirehs_engine::load_machines(
        patterns,
        options.case_insensitive_enabled(),
        options.dot_all_enabled(),
        options.multiline_enabled(),
        !options.existence_only_enabled(),
        machines,
      )
      .map_err(|reason| Error::ImageCorrupt { reason })?;
      let always_on = plan.num_always_on();
      let anchors = patterns
        .iter()
        .map(|expression| PatternInfo::from_expression(expression))
        .collect();
      Ok((Arc::new(EnginePlanWrapper { plan }), always_on, anchors))
    }
    crate::Backend::PerPattern => Err(Error::ImageUnsupported {
      backend: crate::Backend::PerPattern.to_string(),
    }),
  }
}
