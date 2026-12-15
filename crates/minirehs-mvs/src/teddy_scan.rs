//! Teddy 扫描执行：标量孪生 + x86 SIMD，运行期 cpuid 分发。
//!
//! 三档路径产出**同一事件流**（字面量 id, 结束偏移）：SIMD 只对
//! 16/32 字节窗口并行算桶位图（nibble 指纹门），精确确认与尾部（不足
//! 一块的位置）一律走与标量孪生同一的确认函数，故命中集合在任意
//! 平台、任意路径下逐字节一致。标量孪生既是无 SIMD 平台（含 feature
//! 关闭）的实现，也是 SIMD 路径的差分参照（见测试）。

use crate::teddy::{Confirm, FNV_OFFSET, FNV_PRIME, PLANE, Teddy, p3_hash};

/// 扫描 `data`，每个字面量出现调用一次 `mark(字面量 id, 结束偏移)`
/// （重叠出现全部报告，顺序与起始位置一致）。
///
/// 运行期按 CPU 能力选择 AVX2（32 路）/ SSSE3（16 路，SSE2 平台无
/// pshufb）/ 标量孪生（feature 关闭或非 x86_64）。
pub fn scan(teddy: &Teddy, data: &[u8], mark: &mut dyn FnMut(usize, usize)) {
  #[cfg(all(feature = "simd", target_arch = "x86_64"))]
  {
    // 运行期探测通过（x86_64 最低 SSE2；此处探测 ssse3/avx2）后调用
    // 带目标特性注解的路径，探测与调用一一对应。
    if is_x86_feature_detected!("avx2") {
      unsafe { crate::teddy_simd::scan_avx2(teddy, data, mark) };
      return;
    }
    if is_x86_feature_detected!("ssse3") {
      unsafe { crate::teddy_simd::scan_ssse3(teddy, data, mark) };
      return;
    }
  }
  scan_scalar(teddy, data, mark);
}

/// 标量孪生：逐起始位置 nibble 查表取 16 位桶位图，非零则精确确认。
pub(crate) fn scan_scalar(teddy: &Teddy, data: &[u8], mark: &mut dyn FnMut(usize, usize)) {
  let n = data.len();
  if n < teddy.m {
    return;
  }
  for pos in 0..=n - teddy.m {
    confirm_at(teddy, data, pos, mark);
  }
}

/// 单个起始位置的 16 位桶位图：各指纹位置字节分别查低/高半字节表
/// （8 位桶掩码），两平面各自跨位置按位与；全零表示无可确认桶。
fn gate_scalar(teddy: &Teddy, data: &[u8], pos: usize) -> u16 {
  let mut plane = [0xffu8; PLANE];
  for q in 0..teddy.m {
    let byte = data[pos + q];
    let lo = (byte & 0xf) as usize;
    let hi = (byte >> 4) as usize;
    for (slot, tbl) in plane.iter_mut().zip(teddy.tables[q].iter()) {
      *slot &= tbl.lo[lo] & tbl.hi[hi];
    }
    if (plane[0] | plane[1]) == 0 {
      return 0;
    }
  }
  (plane[0] as u16) | ((plane[1] as u16) << 8)
}

/// 精确确认：前 2 字节精确位图（+M >= 3 前 3 字节哈希位图）先排除
/// 低熵退化位置，再按字面量规模走折叠哈希索引或桶内精确比对，全字
/// 节比较通过后上报 `mark(id, pos + len)`。
pub(crate) fn confirm(
  teddy: &Teddy,
  data: &[u8],
  pos: usize,
  mask: u16,
  mark: &mut dyn FnMut(usize, usize),
) {
  let n = data.len();
  let p2 = ((data[pos] as u16) << 8) | data[pos + 1] as u16;
  if teddy.prefix2[p2 as usize >> 6] & (1u64 << (p2 & 63)) == 0 {
    return;
  }
  if teddy.m >= 3 {
    let p3 = p3_hash(&data[pos..pos + 3]);
    if teddy.prefix3[p3 as usize >> 6] & (1u64 << (p3 & 63)) == 0 {
      return;
    }
  }
  match &teddy.confirm {
    Some(confirm) => confirm_hash(teddy, confirm, data, pos, mark),
    None => {
      // 桶内精确比对：只遍历该位置位图中的桶（通常 1-2 个）。
      let mut bm = mask;
      while bm != 0 {
        let b = bm.trailing_zeros() as usize;
        bm &= bm - 1;
        for &id in &teddy.bucket[teddy.bucket_off[b]..teddy.bucket_off[b + 1]] {
          let len = teddy.lens[id];
          let off = teddy.start[id];
          if pos + len <= n && teddy.pool[off..off + len] == data[pos..pos + len] {
            mark(id, pos + len);
          }
        }
      }
    }
  }
}

/// 折叠哈希确认（大字面量集）：对 `pos` 起至多 16 字节逐长度折叠
/// FNV-1a（混入长度）查开址索引，命中链上全字节精确比较。
fn confirm_hash(
  teddy: &Teddy,
  confirm: &Confirm,
  data: &[u8],
  pos: usize,
  mark: &mut dyn FnMut(usize, usize),
) {
  let n = data.len();
  let maxk = 16.min(n - pos);
  let mut h = FNV_OFFSET;
  let mut filled = 0usize;
  // 只折叠本内核实际存在的长度（`lens_sorted`，降序）：合成规模全部
  // 字面量同长时折叠只跑一次而不是 16 次。
  for &k in &teddy.lens_sorted {
    if k > maxk {
      continue;
    }
    while filled < k {
      h = (h ^ u64::from(data[pos + filled])).wrapping_mul(FNV_PRIME);
      filled += 1;
    }
    let key = h ^ (k as u64).wrapping_mul(FNV_OFFSET);
    let mut slot = ((key ^ (key >> 32)) & confirm.mask as u64) as usize;
    while confirm.heads[slot] != 0 && confirm.keys[slot] != key {
      slot = (slot + 1) & confirm.mask;
    }
    let mut entry = confirm.heads[slot];
    while entry != 0 {
      let id = (entry - 1) as usize;
      let len = teddy.lens[id];
      if pos + len <= n
        && teddy.pool[teddy.start[id]..teddy.start[id] + len] == data[pos..pos + len]
      {
        mark(id, pos + len);
      }
      entry = confirm.next[id];
    }
  }
}

/// 单个位置的标量确认入口（测试与尾部共用，语义同 `confirm`）。
pub(crate) fn confirm_at(
  teddy: &Teddy,
  data: &[u8],
  pos: usize,
  mark: &mut dyn FnMut(usize, usize),
) {
  let mask = gate_scalar(teddy, data, pos);
  if mask != 0 {
    confirm(teddy, data, pos, mask, mark);
  }
}
