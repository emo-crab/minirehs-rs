//! 位并行 NFA 内核：把可路由的 HIR 子集编译为 u64 状态向量的 Glushkov
//! 位置自动机，供 mvs 验证路径直接枚举命中（clean-room 参考 hyperscan
//! LimEx 的状态向量递推 `active = ((∇prev-follow) ∪ first) & reach[byte]`
//! 与 Go 上游 `nfa_find_loc` 的左最定位器；仅理解设计，独立实现，不复制
//! 源码）。执行器见 `nfa_run` 模块。
//!
//! 语义契约（硬约束）：被路由模式的命中序列（from/to 序列）与共享
//! `regex` 匹配器 `find_iter` 逐字节一致（RE2 左最非重叠口径，与现有
//! godiff 基线一致）。为此路由是**保守**的：只把语义可证明等价的模式
//! 交给 NFA，拿不准的一律回退共享 `regex`（`Pattern::nfa == None`）。
//!
//! 可路由判据（`Nfa::build` 内实现，见 `nfa_build` 模块）——满足全部才
//! 产出 NFA：
//! - 不含 `Alternation`（无 `|`）：无交替分支时左最-first 与左最-longest
//!   恒等，NFA 的左最-longest 枚举即 `find_iter` 结果；
//! - 不含 `Look`（零宽断言：锚点/词边界/行锚）与 `Empty`（零长节点）；
//! - 每个原子（`Literal` 或 `Class`）匹配的码点集非空且全部 `< 0x80`
//!   （单字节）：使 reach 表按字节精确，且与 `regex::bytes` 对非法
//!   UTF-8（解码为 U+FFFD）的判定一致；
//! - 每个 `Repetition` 的 `sub` 为可路由且不可空的单元、`greedy` 为真；
//!   有界重复展开为必选 + 可选副本，星号/加号为必选副本 + 自环；
//! - 位置数 ≤ 64（u64 状态向量）。
//!
//! 路由仅覆盖"含字符类（宽度可变）、宽度有界、非大小写折叠字面量"的
//! 模式，如合成规模负载 `tok%05dz[0-9a-f]{4,8}`。纯字面量（含 `foo{2}`
//! 这类字面量有界重复）、无界重复（`*`/`+`/`{n,}`）、大小写折叠字面量
//! 类（`(?i)` 单字母的 `[uU]`）、以及含 `.`/`\d`/`\w`/Unicode/否定到
//! Unicode 类/交替/断言的模式一律回退共享 `regex`（正确性优先，且这些
//! 档 `regex` 快路径比标量 NFA 更快，性能不劣于 M7）。

use regex_syntax::hir::Hir;

/// 单条模式的位并行 NFA（u64 状态向量，位置数 ≤ 64）。
///
/// 编译产物不可变，供任意并发扫描只读复用；存于镜像机器 blob（v4）。
pub struct Nfa {
  /// `reach[b]`：匹配单字节 `b` 的位置位掩码。
  pub(crate) reach: [u64; 256],
  /// `follow[p]`：位置 `p` 的后继位置位掩码（Glushkov follow 边）。
  pub(crate) follow: Vec<u64>,
  /// 起始位置位掩码（可作匹配起点）。
  pub(crate) first: u64,
  /// 接受位置位掩码（可作匹配终点）。
  pub(crate) accept: u64,
  /// 位置总数（≤ 64）。
  pub(crate) npos: usize,
}

impl Nfa {
  /// 从精确解析的 HIR 构造可路由模式的 NFA；不满足路由判据时返回
  /// `None`（调用方回退共享 `regex`）。
  pub fn build(hir: &Hir) -> Option<Self> {
    let mut g = crate::nfa_build::Glushkov::new();
    let (nullable, first, last) = g.visit(hir);
    if g.over() || nullable || first.is_empty() {
      return None;
    }
    // 保守路由判据（性能 + 语义）——仅当"含字符类、宽度有界、非大小写
    // 折叠字面量"才路由：
    // - 纯字面量（含 `foo{2}` 字面量有界重复）不路由：匹配宽度固定，共享
    //   `regex` 的字面量快路径（SIMD 定位）比标量位并行 NFA 更快；
    // - 含无界重复（`*`/`+`/`{n,}`）不路由：宽度无界，NFA 活跃态不消亡、
    //   整段扫描，比共享 `regex` 慢（M7 实测 Glushkov NFA 比共享 `regex`
    //   慢 ~4.4×）。只路由宽度有界的字符类模式（如 `[0-9a-f]{4,8}`）；
    // - 含"大小写折叠字面量"类（`(?i)` 单字母折叠成的 `[uU]` 等）不路由：
    //   共享 `regex` 走 SIMD 大小写不敏感字面量快路径，标量 NFA 更慢。
    if !g.has_non_literal() || g.has_unbounded() || g.has_case_pair_class() {
      return None;
    }
    let npos = g.num_positions();
    if npos == 0 || npos > 64 {
      return None;
    }
    let mut reach = [0u64; 256];
    for (p, ranges) in g.position_ranges().iter().enumerate() {
      let bit = 1u64 << p;
      for &(lo, hi) in ranges {
        for b in lo..=hi {
          reach[b as usize] |= bit;
        }
      }
    }
    let mut follow = vec![0u64; npos];
    for (slot, qs) in follow.iter_mut().zip(0..npos) {
      for &q in &g.follow_of(qs) {
        *slot |= 1u64 << q;
      }
    }
    Some(Self {
      reach,
      follow,
      first: mask_of(&first, npos),
      accept: mask_of(&last, npos),
      npos,
    })
  }

  /// 由已解码的机器态直接重建（镜像加载路径），跳过 HIR 构造。
  pub fn from_parts(
    reach: [u64; 256],
    follow: Vec<u64>,
    first: u64,
    accept: u64,
    npos: usize,
  ) -> Self {
    Self {
      reach,
      follow,
      first,
      accept,
      npos,
    }
  }
}

/// 把位置集折成 u64 位掩码（越界位置忽略，构造时已保证 ≤ 64）。
fn mask_of(positions: &[usize], npos: usize) -> u64 {
  let mut mask = 0u64;
  for &p in positions {
    if p < npos {
      mask |= 1u64 << p;
    }
  }
  mask
}
