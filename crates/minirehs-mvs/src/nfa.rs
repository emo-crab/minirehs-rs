use regex_syntax::hir::{Hir, HirKind};

use crate::nfa_alphabet::{build_alphabet, positions_to_bits};
use crate::nfa_build::Builder;
use crate::pattern::{is_end_text_look, is_start_text_look};

/// 一条模式的 Glushkov（位置）自动机，编译为压缩 rune 字母表上的
/// 位并行形式。
///
/// 自动机恰好识别其 HIR 的语言（就它支持的构造而言）：一个输入 rune
/// 用 `first`、`follow`、`reach` 配合少量 64 位字操作推进全部活跃位置。
/// 文本锚点从树上剥离，保留为 `anchored_start`/`require_end`，使存在性
/// 扫描在不扩大字母表的前提下遵守 `^`/`$`/`\A`/`\z`。
pub(crate) struct Nfa {
  /// 每个位集行的 64 位字数。
  pub nword: usize,
  /// 匹配起点位置（每个 rune 注入；`anchored_start` 时仅在偏移零处注入）。
  pub first: Vec<u64>,
  /// 可在任意结束位置接受匹配的位置。
  pub last_any: Vec<u64>,
  /// 仅在输入末尾接受匹配的位置（`$`/`\z`）。
  pub last_end: Vec<u64>,
  /// 每个位置的后续集（第 `p` 行）。
  pub follow: Vec<Vec<u64>>,
  /// 排序的字母表切分点；符号 `i` 覆盖 `[cuts[i], cuts[i + 1])`。
  pub cuts: Vec<u32>,
  /// 每个 ASCII 字节的符号 id（`rune < 128` 快路径）。
  pub ascii_sym: [u32; 128],
  /// `reach[sym]`：接受该符号的位置。
  pub reach: Vec<Vec<u64>>,
  /// 模式是否锚定在输入起点。
  pub anchored_start: bool,
  /// 模式是否要求匹配在输入末尾结束。
  pub require_end: bool,
}

/// 剥离顶层文本锚点后的模式核心。
enum Core<'a> {
  /// 单个 HIR 节点。
  Node(&'a Hir),
  /// 连接子表达式的切片。
  Concat(&'a [Hir]),
  /// 空核心（如 `^$`）。
  Empty,
}

/// 把 `root` 编译为位并行 NFA。
///
/// 模式无法表达为精简 NFA（空类、非顶层零宽断言、字节定向字符类、
/// 或位置超过 `max_positions`）时返回 `None`；调用方随后把该模式降级到
/// 共享逐条匹配器。
pub(crate) fn build(root: &Hir, max_positions: usize) -> Option<Nfa> {
  let (anchored_start, require_end, core) = strip_anchors(root);
  let mut builder = Builder::new(max_positions);
  let (nullable, first, last) = match core {
    Core::Node(node) => builder.visit(node)?,
    Core::Concat(subs) => builder.visit_concat(subs)?,
    Core::Empty => (true, Vec::new(), Vec::new()),
  };
  // 可空根（匹配空串）或空 `first` 集（纯断言）交给兜底匹配器，
  // 以保持存在性边界语义无歧义。
  if nullable || first.is_empty() {
    return None;
  }
  let nword = builder.pos_class().len().div_ceil(64);
  let follow = builder
    .follow_rows()
    .iter()
    .map(|positions| positions_to_bits(positions, nword))
    .collect::<Vec<_>>();
  let last_bits = positions_to_bits(&last, nword);
  let (last_any, last_end) = if require_end {
    (vec![0u64; nword], last_bits)
  } else {
    (last_bits, vec![0u64; nword])
  };
  let alphabet = build_alphabet(builder.pos_class(), nword);
  Some(Nfa {
    nword,
    first: positions_to_bits(&first, nword),
    last_any,
    last_end,
    follow,
    cuts: alphabet.cuts,
    ascii_sym: alphabet.ascii_sym,
    reach: alphabet.reach,
    anchored_start,
    require_end,
  })
}

/// 从顶层连接中剥离前导起点锚点与末尾终点锚点，返回其标志与剩余核心。
fn strip_anchors(root: &Hir) -> (bool, bool, Core<'_>) {
  let subs = match root.kind() {
    HirKind::Concat(subs) if subs.len() >= 2 => subs,
    _ => return (false, false, Core::Node(root)),
  };
  let mut anchored_start = false;
  let mut require_end = false;
  let mut lo = 0usize;
  let mut hi = subs.len();
  if is_start_text_look(&subs[0]) {
    anchored_start = true;
    lo = 1;
  }
  if is_end_text_look(&subs[hi - 1]) {
    require_end = true;
    hi -= 1;
  }
  if !anchored_start && !require_end {
    return (false, false, Core::Node(root));
  }
  if lo == hi {
    (anchored_start, require_end, Core::Empty)
  } else if hi - lo == 1 {
    (anchored_start, require_end, Core::Node(&subs[lo]))
  } else {
    (anchored_start, require_end, Core::Concat(&subs[lo..hi]))
  }
}
