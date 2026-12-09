use regex_syntax::hir::{Hir, HirKind};

/// 邻域窗口宽度上限（字节）；有界宽度超上限的模式降级为全段验证。
pub(crate) const MAX_WINDOW_WIDTH: usize = 1 << 20;

/// `node` 的一个匹配的最大字节宽度，或宽度无界时为 `None`（无界
/// 重复、含无界分支的交替、或上界不可计算的重叠）。
///
/// 边界刻意保守（每个字符最多按 4 字节计，即最长 UTF-8 序列），因此
/// 只过近似验证窗口，绝不欠近似。
pub(crate) fn max_width(node: &Hir) -> Option<usize> {
  match node.kind() {
    HirKind::Literal(lit) => Some(lit.0.len()),
    HirKind::Class(class) => Some(if class.is_empty() { 0 } else { 4 }),
    HirKind::Empty | HirKind::Look(_) => Some(0),
    HirKind::Capture(capture) => max_width(&capture.sub),
    HirKind::Concat(subs) => {
      let mut total = 0usize;
      for sub in subs {
        total = total.checked_add(max_width(sub)?)?;
      }
      Some(total)
    }
    HirKind::Alternation(subs) => {
      let mut widest = 0usize;
      for sub in subs {
        widest = widest.max(max_width(sub)?);
      }
      Some(widest)
    }
    HirKind::Repetition(rep) => {
      let sub = max_width(&rep.sub)?;
      let max = rep.max? as usize;
      max.checked_sub(1).and_then(|k| sub.checked_mul(k + 1))
    }
  }
}

/// `node`（树的任何位置）是否含零宽断言：文本锚点（`\A`/`\z`/`^`/
/// `$`）、行锚点或词边界。
///
/// 这类断言依赖周边文本，因此模式不能在窗口内验证：在窗口边缘引擎
/// 会把"子串起点"误判为边界/锚点，必需字面量恰好结束在边缘上的匹配
/// 可能被漏掉。
pub(crate) fn has_assertion(node: &Hir) -> bool {
  match node.kind() {
    HirKind::Look(_) => true,
    HirKind::Capture(capture) => has_assertion(&capture.sub),
    HirKind::Concat(subs) => subs.iter().any(has_assertion),
    HirKind::Alternation(subs) => subs.iter().any(has_assertion),
    HirKind::Repetition(rep) => has_assertion(&rep.sub),
    _ => false,
  }
}

/// `node` 是否能匹配空串。
///
/// 作为窗口门槛的显式安全网：携带必需字面量的模式不可能匹配空串
/// （匹配必须包含那个非空字面量），因此对所有已窗口化的模式这里都
/// 返回 `false`；万一字面量提取逻辑将来变化，它守住该不变式。
pub(crate) fn can_match_empty(node: &Hir) -> bool {
  match node.kind() {
    HirKind::Empty | HirKind::Look(_) => true,
    HirKind::Literal(_) => false,
    HirKind::Class(class) => class.is_empty(),
    HirKind::Capture(capture) => can_match_empty(&capture.sub),
    HirKind::Concat(subs) => subs.iter().all(can_match_empty),
    HirKind::Alternation(subs) => subs.iter().any(can_match_empty),
    HirKind::Repetition(rep) => rep.min == 0,
  }
}
