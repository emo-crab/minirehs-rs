use regex_syntax::hir::{Class, Hir, HirKind};

use crate::width::{MAX_WINDOW_WIDTH, can_match_empty, has_assertion, max_width};

/// 一条模式的邻域窗口边界：`head` 是匹配起点最多可位于必需字面量
/// 终点左侧的字节数，`tail` 是匹配终点最多可位于其右侧的字节数。
///
/// 两者都是保守的过近似，因此窗口内验证绝不漏匹配（无漏报）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LitWindow {
  pub head: usize,
  pub tail: usize,
}

/// 计算 `hir` 的邻域窗口边界；模式不能安全窗口化时返回 `None`。
///
/// 模式可窗口化的条件是：宽度有界、无零宽断言（在窗口边缘会
/// 出错）、不能匹配空串。边界取所有字面量类节点（必需字面量的超集，
/// 因此保守）的最大值：对结束于 `e` 的字面量，包含它的任何匹配都落在
/// `[e - head, e + tail]` 内。
pub(crate) fn compute_window(hir: &Hir) -> Option<LitWindow> {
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
