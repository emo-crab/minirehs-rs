//! 位并行 NFA 执行器：存在性判定与命中枚举（clean-room）。
//!
//! 递推与 hyperscan LimEx 的状态向量形式同构（独立实现）：
//! `active = ((∇prev-follow) ∪ first) & reach[byte]`，其中 `∇prev-follow`
//! 是 `prev` 各活跃位置的 follow 后继并集。存在性直接判
//! `active & accept != 0`；命中枚举在此基础上为每个活跃位置携带最小
//! 起点，命中取最小起点（左最）、同起点取最大终点（最长），一个匹配
//! 确定后从其终点继续（非重叠）。
//!
//! 语义口径：被路由模式（无交替、无断言、单字节原子，见 `nfa` 模块判
//! 据）上 leftmost-first 与 leftmost-longest 恒等，故本执行器输出与共享
//! `regex` 匹配器 `find_iter` 的非重叠全匹配序列逐字节一致。

use crate::nfa::Nfa;

/// `Nfa` 在 `data` 上是否存在匹配（存在性快门，首个命中即停）。
pub fn exists(nfa: &Nfa, data: &[u8]) -> bool {
  let reach = &nfa.reach;
  let follow = &nfa.follow;
  let first = nfa.first;
  let accept = nfa.accept;
  // 从空状态起步；first 在循环内每步注入（`succ | first`），与
  // `find_loc_from` 同构。若误以 first 起步，会把首位置提前推进一位
  // （如 `[0-9]{3,}` 误判 2 位数字命中）。
  let mut prev = 0u64;
  for &byte in data {
    let mut succ = 0u64;
    let mut bits = prev;
    while bits != 0 {
      let p = bits.trailing_zeros() as usize;
      succ |= follow[p];
      bits &= bits - 1;
    }
    let active = (succ | first) & reach[byte as usize];
    if active & accept != 0 {
      return true;
    }
    prev = active;
  }
  false
}

/// 枚举 `Nfa` 在 `data` 上的全部非重叠命中（左最、同起点最长），每条
/// 命中调 `handler(from, to)`；`handler` 返回 `false` 时停止。
pub fn find_all(nfa: &Nfa, data: &[u8], handler: &mut dyn FnMut(usize, usize) -> bool) {
  let mut cand_start = [0usize; 64];
  let mut prev_start = [0usize; 64];
  let mut pos = 0usize;
  let end = data.len();
  while pos <= end {
    let Some((from, to)) = find_loc_from(nfa, data, pos, &mut cand_start, &mut prev_start) else {
      return;
    };
    if !handler(from, to) {
      return;
    }
    // 本核拒绝可空模式，恒 `to > from`；兜底推进防死循环。
    pos = to.max(pos + 1);
  }
}

/// 从 `data[search_from..]` 找最靠左（同起点最长）的一个匹配，返回绝
/// 对字节区间 `[from, to)`。`cand_start`/`prev_start` 按位置携带最小起
/// 点，在非重叠续扫间复用。
fn find_loc_from(
  nfa: &Nfa,
  data: &[u8],
  search_from: usize,
  cand_start: &mut [usize; 64],
  prev_start: &mut [usize; 64],
) -> Option<(usize, usize)> {
  let reach = &nfa.reach;
  let follow = &nfa.follow;
  let first = nfa.first;
  let accept = nfa.accept;
  let end = data.len();
  let mut prev = 0u64;
  let mut best_start = usize::MAX;
  let mut best_end = 0usize;
  let mut i = search_from;
  while i < end {
    // 被路由模式的原子恒为单字节（见 `nfa` 模块判据），故"rune"即 1 字节；
    // 与 Go `nfa_find_loc_1` 同构：先消费当前字节，`i` 前移为排他终点。
    let rune_start = i;
    let byte = data[i];
    i += 1;
    // 后继继承前驱起点；同位置多路汇聚保留最小起点（leftmost 优先）。
    let mut cand = 0u64;
    let mut bits = prev;
    while bits != 0 {
      let p = bits.trailing_zeros() as usize;
      let start = prev_start[p];
      let mut fbits = follow[p];
      while fbits != 0 {
        let q = fbits.trailing_zeros() as usize;
        let bit = 1u64 << q;
        if cand & bit == 0 || start < cand_start[q] {
          cand |= bit;
          cand_start[q] = start;
        }
        fbits &= fbits - 1;
      }
      bits &= bits - 1;
    }
    // 无锚时每步在当前起点注入 first，其起点为当前字节。
    let mut fbits = first;
    while fbits != 0 {
      let q = fbits.trailing_zeros() as usize;
      let bit = 1u64 << q;
      if cand & bit == 0 || rune_start < cand_start[q] {
        cand |= bit;
        cand_start[q] = rune_start;
      }
      fbits &= fbits - 1;
    }
    let active = cand & reach[byte as usize];
    let mut min_active_start = usize::MAX;
    let mut min_accept_start = usize::MAX;
    let mut abits = active;
    while abits != 0 {
      let q = abits.trailing_zeros() as usize;
      prev_start[q] = cand_start[q];
      if cand_start[q] < min_active_start {
        min_active_start = cand_start[q];
      }
      abits &= abits - 1;
    }
    let mut acc = active & accept;
    while acc != 0 {
      let q = acc.trailing_zeros() as usize;
      if cand_start[q] < min_accept_start {
        min_accept_start = cand_start[q];
      }
      acc &= acc - 1;
    }
    prev = active;
    if min_accept_start != usize::MAX
      && (min_accept_start < best_start || (min_accept_start == best_start && i > best_end))
    {
      best_start = min_accept_start;
      best_end = i;
    }
    // 无活跃线程：已找到 best 时后续注入起点只会更右（可停），否则继续
    // 扫描以启动新匹配（与 Go `nfa_find_loc_1` 的 `!hasPrev` 分支一致）。
    if active == 0 {
      if best_start != usize::MAX {
        break;
      }
    } else if best_start != usize::MAX && min_active_start > best_start {
      // 所有起点不晚于 best 的线程都消亡后，后续注入起点只会更大。
      break;
    }
  }
  if best_start == usize::MAX {
    None
  } else {
    Some((best_start, best_end))
  }
}
