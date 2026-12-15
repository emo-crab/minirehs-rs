//! Teddy 扫描的 x86 SIMD 执行：SSSE3 16 路与 AVX2 32 路（运行期 cpuid
//! 分发，见 `teddy_scan::scan`）。
//!
//! 两路结构相同：每 16/32 字节窗口并行算两平面"跨指纹位置按位与"的
//! 桶掩码，非零 lane 走与标量孪生**同一**的精确确认（`confirm`），
//! 尾部不足一块的位置也走标量路径——事件流与 `teddy_scan::scan_scalar`
//! 逐字节一致。
//!
//! 高半字节查表注意：PSHUFB 索引只取低 4 位，且 `_mm_srli_epi16` 按
//! 16 位通道移位会让奇数字节借入相邻字节的高位，故取高半字节必须先
//! 屏蔽低 4 位再右移 4 位。

#[cfg(target_arch = "x86_64")]
use std::arch::x86_64::*;

use crate::teddy::{MAX_M, PLANE, Teddy};
use crate::teddy_scan::{confirm, confirm_at};

/// SSSE3 16 路：每 16 字节窗口并行算两平面桶位图，非零 lane 走
/// 共享精确确认；尾部（最后不足 16 个起始位置）走标量孪生。
#[target_feature(enable = "ssse3")]
pub(crate) fn scan_ssse3(teddy: &Teddy, data: &[u8], mark: &mut dyn FnMut(usize, usize)) {
  let n = data.len();
  if n < teddy.m {
    return;
  }
  let body = (n - teddy.m + 1) & !15;
  let zero = _mm_setzero_si128();
  // 表向量按指纹位置 x 平面预载（lane = 字节值 → 8 位桶掩码）。
  let mut tlo: [[__m128i; PLANE]; MAX_M] = [[_mm_setzero_si128(); PLANE]; MAX_M];
  let mut thi: [[__m128i; PLANE]; MAX_M] = [[_mm_setzero_si128(); PLANE]; MAX_M];
  for q in 0..MAX_M {
    for p in 0..PLANE {
      tlo[q][p] = unsafe { _mm_loadu_si128(teddy.tables[q][p].lo.as_ptr() as *const __m128i) };
      thi[q][p] = unsafe { _mm_loadu_si128(teddy.tables[q][p].hi.as_ptr() as *const __m128i) };
    }
  }
  for base in (0..body).step_by(16) {
    let mut g0 = _mm_set1_epi8(-1);
    let mut g1 = _mm_set1_epi8(-1);
    for q in 0..teddy.m {
      let vq = unsafe { _mm_loadu_si128(data[base + q..].as_ptr() as *const __m128i) };
      // 高半字节表按字节高 4 位查：数据先右移 4 位（PSHUFB 索引只
      // 取低 4 位，移位后恰为高半字节）。
      // 高半字节 = 先屏蔽低 4 位再右移：直接 srli_epi16 会让奇数
      // 字节借入相邻字节的位（16 位通道移位），半字节表查错槽。
      let vq_hi = _mm_srli_epi16(_mm_and_si128(vq, _mm_set1_epi8(-16)), 4);
      g0 = _mm_and_si128(
        g0,
        _mm_and_si128(
          _mm_shuffle_epi8(tlo[q][0], vq),
          _mm_shuffle_epi8(thi[q][0], vq_hi),
        ),
      );
      g1 = _mm_and_si128(
        g1,
        _mm_and_si128(
          _mm_shuffle_epi8(tlo[q][1], vq),
          _mm_shuffle_epi8(thi[q][1], vq_hi),
        ),
      );
    }
    // 桶位图非零的 lane：cmpeq 给出 g==0 的 lane（0xff），按位取反
    // （xor 全 1）得到 g!=0 的 lane，movemask 逐 lane 取高位。
    let g = _mm_or_si128(g0, g1);
    let mask = _mm_movemask_epi8(_mm_xor_si128(_mm_cmpeq_epi8(g, zero), _mm_set1_epi8(-1))) as u16;
    if mask == 0 {
      continue;
    }
    let mut a0 = [0u8; 16];
    let mut a1 = [0u8; 16];
    unsafe {
      _mm_storeu_si128(a0.as_mut_ptr() as *mut __m128i, g0);
      _mm_storeu_si128(a1.as_mut_ptr() as *mut __m128i, g1);
    }
    let mut bm = mask;
    while bm != 0 {
      let lane = bm.trailing_zeros() as usize;
      bm &= bm - 1;
      confirm(
        teddy,
        data,
        base + lane,
        (a0[lane] as u16) | ((a1[lane] as u16) << 8),
        mark,
      );
    }
  }
  for pos in body..=n - teddy.m {
    confirm_at(teddy, data, pos, mark);
  }
}

/// AVX2 32 路：同 SSSE3 结构，每窗口 32 lane；表取各 nibble 表的后
/// 16 项镜像（SSE 表与 AVX2 表内容相同，只是 lane 宽度翻倍）。
#[target_feature(enable = "avx2")]
pub(crate) fn scan_avx2(teddy: &Teddy, data: &[u8], mark: &mut dyn FnMut(usize, usize)) {
  let n = data.len();
  if n < teddy.m {
    return;
  }
  let body = (n - teddy.m + 1) & !31;
  let zero = _mm256_setzero_si256();
  let mut tlo: [[__m256i; PLANE]; MAX_M] = [[_mm256_setzero_si256(); PLANE]; MAX_M];
  let mut thi: [[__m256i; PLANE]; MAX_M] = [[_mm256_setzero_si256(); PLANE]; MAX_M];
  for q in 0..MAX_M {
    for p in 0..PLANE {
      // PSHUFB 按 128 位半各自查表：16 项表必须复制到高半，否则
      // 数据 lane 16-31 的索引落在零填充区、掩码恒零（漏报）。
      let lo = unsafe { _mm_loadu_si128(teddy.tables[q][p].lo.as_ptr() as *const __m128i) };
      let hi = unsafe { _mm_loadu_si128(teddy.tables[q][p].hi.as_ptr() as *const __m128i) };
      tlo[q][p] = _mm256_inserti128_si256(_mm256_castsi128_si256(lo), lo, 1);
      thi[q][p] = _mm256_inserti128_si256(_mm256_castsi128_si256(hi), hi, 1);
    }
  }
  for base in (0..body).step_by(32) {
    let mut g0 = _mm256_set1_epi8(-1);
    let mut g1 = _mm256_set1_epi8(-1);
    for q in 0..teddy.m {
      let vq = unsafe { _mm256_loadu_si256(data[base + q..].as_ptr() as *const __m256i) };
      let vq_hi = _mm256_srli_epi16(_mm256_and_si256(vq, _mm256_set1_epi8(-16)), 4);
      g0 = _mm256_and_si256(
        g0,
        _mm256_and_si256(
          _mm256_shuffle_epi8(tlo[q][0], vq),
          _mm256_shuffle_epi8(thi[q][0], vq_hi),
        ),
      );
      g1 = _mm256_and_si256(
        g1,
        _mm256_and_si256(
          _mm256_shuffle_epi8(tlo[q][1], vq),
          _mm256_shuffle_epi8(thi[q][1], vq_hi),
        ),
      );
    }
    let g = _mm256_or_si256(g0, g1);
    let mask = _mm256_movemask_epi8(_mm256_xor_si256(
      _mm256_cmpeq_epi8(g, zero),
      _mm256_set1_epi8(-1),
    )) as u32;

    if mask == 0 {
      continue;
    }
    let mut a0 = [0u8; 32];
    let mut a1 = [0u8; 32];
    unsafe {
      _mm256_storeu_si256(a0.as_mut_ptr() as *mut __m256i, g0);
      _mm256_storeu_si256(a1.as_mut_ptr() as *mut __m256i, g1);
    }
    let mut bm = mask;
    while bm != 0 {
      let lane = bm.trailing_zeros() as usize;
      bm &= bm - 1;
      confirm(
        teddy,
        data,
        base + lane,
        (a0[lane] as u16) | ((a1[lane] as u16) << 8),
        mark,
      );
    }
  }
  for pos in body..=n - teddy.m {
    confirm_at(teddy, data, pos, mark);
  }
}
