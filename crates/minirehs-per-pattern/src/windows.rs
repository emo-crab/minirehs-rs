//! 邻域窗口分析：把可窗口化模式限制在其必需字面量命中周围的有界窗口内
//! 验证。engine 与 mvs 两个预过滤后端共享该分析。
//!
//! 模块内含宽度/断言/空匹配三个 HIR 分析（`width` 子模块的函数并入本
//! 模块以减少装配层文件数）。
//!

use regex_syntax::hir::{Class, Hir, HirKind};

/// 邻域窗口宽度上限（字节）；有界宽度超上限的模式降级为全段验证。
pub const MAX_WINDOW_WIDTH: usize = 1 << 20;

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

/// 一条模式的邻域窗口边界：`head` 是匹配起点最多可位于必需字面量
/// 终点左侧的字节数，`tail` 是匹配终点最多可位于其右侧的字节数。
///
/// 两者都是保守的过近似，因此窗口内验证绝不漏匹配（无漏报）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LitWindow {
  pub head: usize,
  pub tail: usize,
}

/// 计算 `hir` 的邻域窗口边界；模式不能安全窗口化时返回 `None`。
///
/// 模式可窗口化的条件是：宽度有界、无零宽断言（在窗口边缘会
/// 出错）、不能匹配空串。边界取所有字面量类节点（必需字面量的超集，
/// 因此保守）的最大值：对结束于 `e` 的字面量，包含它的任何匹配都落在
/// `[e - head, e + tail]` 内。
pub fn compute_window(hir: &Hir) -> Option<LitWindow> {
  if has_assertion(hir) || can_match_empty(hir) {
    return None;
  }
  let width = max_width(hir)?;
  if width == 0 || width > MAX_WINDOW_WIDTH {
    return None;
  }
  let acc = WindowAcc {
    head: 0,
    tail: 0,
    head_bounded: true,
    tail_bounded: true,
    seen: false,
  };
  let acc = walk(hir, 0, true, 0, true, acc);
  if !acc.seen || !acc.head_bounded || !acc.tail_bounded {
    return None;
  }
  Some(LitWindow {
    head: acc.head,
    tail: acc.tail,
  })
}

/// 遍历过程中收集到的字面量类节点边界累加器。
#[derive(Clone, Copy)]
struct WindowAcc {
  head: usize,
  tail: usize,
  head_bounded: bool,
  tail_bounded: bool,
  seen: bool,
}

/// 遍历 HIR，传递继承的上下文宽度：`pre`/`pre_bounded` 是从匹配
/// 起点到本节点起点的最大宽度（及是否有界），`suf`/`suf_bounded` 是朝
/// 匹配终点方向的镜像。
fn walk(
  node: &Hir,
  pre: usize,
  pre_bounded: bool,
  suf: usize,
  suf_bounded: bool,
  acc: WindowAcc,
) -> WindowAcc {
  match node.kind() {
    HirKind::Literal(lit) => record(lit.0.len(), pre, pre_bounded, suf, suf_bounded, acc),
    HirKind::Class(class) => {
      if let Some(len) = single_class_len(class) {
        record(len, pre, pre_bounded, suf, suf_bounded, acc)
      } else {
        acc
      }
    }
    HirKind::Capture(capture) => walk(&capture.sub, pre, pre_bounded, suf, suf_bounded, acc),
    HirKind::Concat(subs) => {
      let mut acc = acc;
      for (i, sub) in subs.iter().enumerate() {
        let (lw, lb) = sum_width(&subs[..i]);
        let (rw, rb) = sum_width(&subs[i + 1..]);
        acc = walk(
          sub,
          pre.saturating_add(lw),
          pre_bounded && lb,
          suf.saturating_add(rw),
          suf_bounded && rb,
          acc,
        );
      }
      acc
    }
    HirKind::Alternation(subs) => {
      let mut acc = acc;
      for sub in subs {
        // 匹配恰好走一个分支；外层上下文是共享的。
        acc = walk(sub, pre, pre_bounded, suf, suf_bounded, acc);
      }
      acc
    }
    // 重复（星号/加号/有界）把子式包裹任意多次，因此嵌套字面量两侧
    // 的上下文都是无界的。
    HirKind::Repetition(rep) => walk(&rep.sub, pre, false, suf, false, acc),
    _ => acc,
  }
}

/// 把一个字面量类节点的边界记入累加器。
fn record(
  len: usize,
  pre: usize,
  pre_bounded: bool,
  suf: usize,
  suf_bounded: bool,
  mut acc: WindowAcc,
) -> WindowAcc {
  acc.seen = true;
  if pre_bounded {
    acc.head = acc.head.max(pre.saturating_add(len));
  } else {
    acc.head_bounded = false;
  }
  if suf_bounded {
    acc.tail = acc.tail.max(suf);
  } else {
    acc.tail_bounded = false;
  }
  acc
}

/// `subs` 的最大字节宽度及其是否有界。
fn sum_width(subs: &[Hir]) -> (usize, bool) {
  let mut total = 0usize;
  for sub in subs {
    match max_width(sub) {
      Some(w) => total = total.saturating_add(w),
      None => return (0, false),
    }
  }
  (total, true)
}

/// 恰匹配单个码点的字符类的字节长度。
fn single_class_len(class: &Class) -> Option<usize> {
  let unicode = match class {
    Class::Unicode(c) => c,
    Class::Bytes(_) => return None,
  };
  let ranges = unicode.ranges();
  let [range] = ranges else {
    return None;
  };
  let lo = u32::from(range.start());
  if lo != u32::from(range.end()) {
    return None;
  }
  char::from_u32(lo).map(|c| c.len_utf8())
}
