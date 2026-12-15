//! Teddy 内核差分测试：SIMD 路径 vs 标量孪生 vs aho-corasick vs
//! 暴力逐字节参考，覆盖重叠、低熵、块边界、尾部与折叠哈希确认路径。

use crate::teddy::Teddy;
use crate::teddy_scan::{confirm_at, scan_scalar};
use aho_corasick::AhoCorasick;

/// 收集 Teddy 扫描事件（字面量 id, 结束偏移），按发生序。
fn events(teddy: &Teddy, data: &[u8]) -> Vec<(usize, usize)> {
  let mut out = Vec::new();
  crate::teddy_scan::scan(teddy, data, &mut |id, end| out.push((id, end)));
  out
}

/// 标量孪生事件（SIMD 差分参照）。
fn scalar_events(teddy: &Teddy, data: &[u8]) -> Vec<(usize, usize)> {
  let mut out = Vec::new();
  scan_scalar(teddy, data, &mut |id, end| out.push((id, end)));
  out
}

/// aho-corasick 事件（同字面量集）。
fn ac_events(literals: &[Vec<u8>], data: &[u8]) -> Vec<(usize, usize)> {
  let ac = AhoCorasick::builder()
    .match_kind(aho_corasick::MatchKind::Standard)
    .build(literals)
    .expect("ac build");
  let mut out = Vec::new();
  for mat in ac.find_overlapping_iter(data) {
    out.push((mat.pattern().as_usize(), mat.end()));
  }
  out
}

/// 暴力逐字节参考：每个字面量在 data 的每个起始位置精确比较。
fn brute(literals: &[Vec<u8>], data: &[u8]) -> Vec<(usize, usize)> {
  let mut out = Vec::new();
  for pos in 0..data.len() {
    for (id, lit) in literals.iter().enumerate() {
      if data.len() - pos >= lit.len() && data[pos..pos + lit.len()] == lit[..] {
        out.push((id, pos + lit.len()));
      }
    }
  }
  out
}

/// 混合长度、共享前缀、重叠出现、全同字节前缀的字面量集。
fn tricky_literals() -> Vec<Vec<u8>> {
  [
    b"ab".to_vec(),
    b"aba".to_vec(),
    b"abab".to_vec(),
    b"aab".to_vec(),
    b"aaab".to_vec(),
    b"xyz".to_vec(),
    b"xyza".to_vec(),
    b"zzz".to_vec(),
    b"zzzz".to_vec(),
    b"to".to_vec(),
    b"tok".to_vec(),
    b"token".to_vec(),
  ]
  .to_vec()
}

#[test]
fn events_match_aho_corasick() {
  let literals = tricky_literals();
  let teddy = Teddy::build(&literals).expect("teddy applies");
  for data in [
    "",
    "a",
    "ab",
    "aba",
    "abab",
    "ababa",
    "aab",
    "aaab",
    "xyz",
    "xyza",
    "zzz",
    "zzzz",
    "to",
    "tok",
    "token",
    "toabtoab",
    "ababaab",
    "zzzzababa",
    "aabababaabaaab",
  ] {
    let d = data.as_bytes();
    assert_eq!(events(&teddy, d), ac_events(&literals, d), "data {data:?}");
    assert_eq!(events(&teddy, d), brute(&literals, d), "data {data:?}");
  }
}

#[test]
fn simd_matches_scalar_twin() {
  // 伪随机语料：覆盖 16/32 块边界、低熵段、重叠段、尾部各长。
  let literals = tricky_literals();
  let teddy = Teddy::build(&literals).expect("teddy");
  let mut data = Vec::new();
  let mut x: u64 = 0x243f6a8885a308d3;
  for _ in 0..2000 {
    let r = (x % 10) as usize;
    x = x
      .wrapping_mul(6364136223846793005)
      .wrapping_add(1442695040888963407);
    match r {
      0..=4 => data.push(b"abcdefghijklmnopqrstuvwxyz"[r * 3 % 26]),
      5 => data.extend_from_slice(b"ababab"),
      6 => data.extend_from_slice(b"zzzzzz"),
      7 => data.extend_from_slice(b"tok"),
      8 => data.extend_from_slice(b"xyza"),
      _ => data.extend_from_slice(b"aab"),
    }
  }
  // 尾部长度从 0 到 17 逐一切片，覆盖 SIMD 尾部路径与块边界。
  for tail in 0..18 {
    let len = data.len() - tail;
    assert_eq!(
      events(&teddy, &data[..len]),
      scalar_events(&teddy, &data[..len]),
      "tail {tail}"
    );
  }
  assert_eq!(events(&teddy, &data), ac_events(&literals, &data));
}

#[test]
fn random_diff_vs_ac_and_brute() {
  let mut literals = tricky_literals();
  // 追加共享 4 字节前缀的长字面量组（合成规模同构）。
  for i in 0..40u32 {
    literals.push(format!("tok{i:04}z[deadbeef]").bytes().take(14).collect());
  }
  let teddy = Teddy::build(&literals).expect("teddy");
  let mut x: u64 = 0x9e3779b97f4a7c15;
  let alphabet = b"abcdefghijklmnopqrstuvwxyz0123456789";
  for trial in 0..60 {
    let len = (x % 300) as usize;
    x = x
      .wrapping_mul(6364136223846793005)
      .wrapping_add(1442695040888963407);
    let mut data = Vec::with_capacity(len);
    for _ in 0..len {
      let r = x % 14;
      x = x
        .wrapping_mul(6364136223846793005)
        .wrapping_add(1442695040888963407);
      if r < 12 {
        data.push(alphabet[(x % 36) as usize]);
      } else {
        let lit = &literals[(x % literals.len() as u64) as usize];
        data.extend_from_slice(&lit[..lit.len().min(6)]);
      }
    }
    assert_eq!(
      events(&teddy, &data),
      ac_events(&literals, &data),
      "trial {trial} (len {})",
      data.len()
    );
    assert_eq!(
      events(&teddy, &data),
      brute(&literals, &data),
      "trial {trial} (len {})",
      data.len()
    );
  }
}

#[test]
fn low_entropy_and_degenerate_inputs() {
  // 全部字面量共享 2 字节前缀 + 全同字节输入：nibble 门恒亮，
  // 必须由 prefix2 位图 + 精确确认压住（事件数与 AC 一致且有限）。
  let literals: Vec<Vec<u8>> = (0..100u32)
    .map(|i| format!("tok{i:03}z").into_bytes())
    .collect();
  let teddy = Teddy::build(&literals).expect("teddy");
  let cases: Vec<String> = vec![
    "aaaaaa".to_owned(),
    "toktoktok".to_owned(),
    "tok000zdeadbeef".to_owned(),
    "tok123z".repeat(50),
    "tok999z".to_owned(),
  ];
  for data in cases {
    let d = data.as_bytes();
    assert_eq!(events(&teddy, d), ac_events(&literals, d), "data {data:?}");
    assert_eq!(events(&teddy, d), brute(&literals, d), "data {data:?}");
  }
}

#[test]
fn confirm_hash_path_matches_ac() {
  // > 256 字面量启用折叠哈希确认路径；共享 2 字节前缀制造同桶压力。
  let literals: Vec<Vec<u8>> = (0..600u32)
    .map(|i| format!("aa{i:04}xyz").into_bytes())
    .collect();
  let teddy = Teddy::build(&literals).expect("teddy");
  let data = format!(
    "noise aa0001xyz tail aa0599xyz aa0300xyz {} filler",
    "aa0042xyz".repeat(20)
  )
  .into_bytes();
  assert_eq!(events(&teddy, &data), ac_events(&literals, &data));
  assert_eq!(events(&teddy, &data), brute(&literals, &data));
}

#[test]
fn short_input_and_tail_edges() {
  let literals = tricky_literals();
  let teddy = Teddy::build(&literals).expect("teddy");
  // 空与极短输入（小于最短字面量、小于 M、小于 SIMD 块）。
  for len in 0..24 {
    let data = "ababaabzzzxyztok".as_bytes()[..len.min(16)].to_vec();
    assert_eq!(
      events(&teddy, &data),
      ac_events(&literals, &data),
      "len {len}"
    );
  }
  // 字面量恰在数据末尾结束（end == data.len()）。
  let data = b"x y ab";
  assert_eq!(events(&teddy, data), ac_events(&literals, data));
  // 尾部单字面量跨 16 字节块边界。
  let mut data = vec![0u8; 15];
  data.extend_from_slice(b"zzzz");
  assert_eq!(events(&teddy, &data), ac_events(&literals, &data));
}

#[test]
fn short_literals_fall_back_to_ac() {
  // 存在长度 1 字面量：Teddy 不适用，构建返回 None（回退 AC）。
  let literals = vec![b"a".to_vec(), b"bc".to_vec()];
  assert!(Teddy::build(&literals).is_none());
  assert!(Teddy::build(&[]).is_none());
}

#[test]
fn long_literal_pool_gates_kernel_off() {
  // 长字面量为主的池（平均长度 > KERNEL_MAX_AVG_LEN）：内核不适用，
  // 构建返回 None，调用方回落 aho-corasick（见 prefilter 分池回退）。
  let mut literals: Vec<Vec<u8>> = Vec::new();
  for i in 0..8u32 {
    literals.push(format!("{}lit{i}", "x".repeat(40)).into_bytes());
  }
  assert!(Teddy::build(&literals).is_none(), "avg len 44 > gate");
  // 平均长度恰在门槛内：内核适用。
  let literals: Vec<Vec<u8>> = (0..8u32)
    .map(|i| format!("tok{i:04}z").into_bytes())
    .collect();
  assert!(Teddy::build(&literals).is_some());
}

#[test]
fn mixed_length_group_falls_back_to_ac() {
  // 长短共存的组（存在 < MIN_LEN 字面量）：prefilter 门控不构建内核，
  // 整体回退全量 aho-corasick（双趟扫描固定成本净负，见门槛文档）。
  let patterns: Vec<String> = vec!["ab".to_string(), "admin".to_string(), "xyzlong".to_string()];
  let plan =
    crate::plan::MvsPlan::compile(&patterns, false, false, false, 2, false).expect("compile");
  assert!(plan.teddy.is_none(), "short literals present -> kernel off");
  assert!(plan.ac.is_some(), "full AC pool covers all literals");
  let data = "ab admin xyzlong";
  let mut got: Vec<usize> = Vec::new();
  plan.scan(data, &mut |h| {
    got.push(h.pattern);
    true
  });
  got.sort_unstable();
  assert_eq!(got, vec![0, 1, 2], "all literals found via AC: {got:?}");
}

#[test]
fn confirm_at_matches_full_scan() {
  // confirm_at（标量门 + 确认）逐位置拼起来应等于整段扫描。
  let literals = tricky_literals();
  let teddy = Teddy::build(&literals).expect("teddy");
  let data = "ababaabzzzxyztok".as_bytes();
  let mut out = Vec::new();
  for pos in 0..=data.len() - teddy.m {
    confirm_at(&teddy, data, pos, &mut |id, end| out.push((id, end)));
  }
  assert_eq!(out, events(&teddy, data));
}
