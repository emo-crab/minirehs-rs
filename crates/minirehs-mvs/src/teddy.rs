//! Teddy 风格位并行多字面量预过滤内核（clean-room 自研，无 FFI）。
//!
//! 取每条字面量前 M 个字节（M = min(最短字面量, 4)，要求最短 >= 2）作
//! 指纹，字面量按首 2 字节哈希分到 16 个桶（2 平面 x 8 桶，同前缀字面
//! 量落同桶）。扫描对每个起始位置用 nibble 查表并行算出"该位置可能命
//! 中的桶位图"：每个指纹位置的字节分别查低/高半字节表（8 位桶掩码），
//! 两个平面按位与、各指纹位置再按位与；位图非零才做精确确认。
//!
//! 确认两级：
//! - 前 2 字节精确位图（65536 位）+ M >= 3 时前 3 字节哈希位图，先排
//!   除低熵退化输入（连续同字节让 nibble 指纹全亮、桶位图恒非零）；
//! - 字面量 <= 256 条时按桶内精确比对（前 2 字节预检 + 全字节比较）；
//!   更多时走折叠哈希索引（前 min(16, len) 字节 FNV-1a 折叠混入长度，
//!   开址线性探测），哈希命中后再全字节精确比较。
//!
//! 内核是**精确**多字面量匹配器：确认即全字节比较，无虚报也无漏报，
//! 事件流（字面量 id, 结束偏移）与 aho-corasick 在同一（数据, 字面
//! 量）对上逐字节一致。大小写语义由调用方归一化承担（大小写不敏感
//! group 在计划层已对数据做 ASCII 小写化、字面量已预小写化），内核
//! 本身不做任何折叠。
//!
//! 分工：短字面量（< [`MIN_LEN`]）的选择性由 aho-corasick 承担（其
//! 稀疏转移表对 2-3 字节前缀的跳过成本天然低）；内核只吃 >= [`MIN_LEN`]
//! 的字面量——指纹门至少 3 字节，门通过率与确认成本随输入熵可控。两
//! 者事件在标记层合并（按字面量去重，见 `marking`），命中集合与单一
//! aho-corasick 逐字节一致。构建不适用（无可用字面量）时返回 `None`。

/// 指纹最大长度。
pub(crate) const MAX_M: usize = 4;
/// 桶平面数（2 平面 x 8 桶 = 16 桶）。
pub(crate) const PLANE: usize = 2;
/// 每平面桶数。
const BUCKET: usize = 8;
/// 总桶数。
const BUCKETS: usize = PLANE * BUCKET;
/// 前缀位图词数（65536 位 = 1024 x u64）。
const PREFIX_WORDS: usize = 1024;
/// 启用折叠哈希索引的最小字面量数（更少时桶内精确比对更省）。
const CONFIRM_MIN: usize = 256;
/// 进入内核的最小字面量长度（短字面量由 aho-corasick 覆盖）。
pub const MIN_LEN: usize = 4;
/// 内核启用门槛：长字面量池的平均长度上限（字节）。
///
/// 调用方（`prefilter`）仅在长池**独占**全部字面量（无短字面量）时
/// 构建内核；平均长度 > [`KERNEL_MAX_AVG_LEN`] 时本函数返回 `None`，
/// 整体回退 aho-corasick（与单池行为逐字节一致）。
///
/// 分档依据（本机实测，`--profile test`）：
/// - 合成规模（1000 条等长 9B，AC 稀疏）：内核 +3.6x（预过滤主路径）；
/// - GetRequest4265（平均 62.2B、4507/7265 条 >= 32B）：内核 -5x——
///   结构化 WAF payload 上 AC 单趟稀疏跳本就高效，内核对每个门通过
///   位置的 16 字节折叠哈希确认是纯成本（DenseHTTP16K 实测 31.7ms vs
///   AC ~0ms，事件几乎全为 AC 冗余子集）；
/// - MITM81（平均 6.7B，长短共存）：内核 +1.6% 但双趟扫描固定成本
///   -1.5%~-3.4%，净负——长短共存组不启用内核（见 prefilter 门控）。
pub const KERNEL_MAX_AVG_LEN: usize = 32;
/// FNV-1a 偏移量。
pub(crate) const FNV_OFFSET: u64 = 0xcbf29ce484222325;
/// FNV-1a 质数。
pub(crate) const FNV_PRIME: u64 = 0x100000001b3;

/// 一个指纹位置 x 一个平面的 nibble 查表：低/高半字节各一张 16 项表，
/// 每项 8 位桶掩码；后 16 项是 AVX2 32 路扫描的镜像副本。
#[derive(Clone, Copy, Default)]
pub(crate) struct NibTables {
  /// 低半字节表（`[0..16]` 供 SSE，`[16..32]` 供 AVX2）。
  pub(crate) lo: [u8; 32],
  /// 高半字节表（同上）。
  pub(crate) hi: [u8; 32],
}

/// 折叠哈希确认索引：键 = 字面量前 min(16, len) 字节 FNV-1a 折叠混入
/// 长度，开址线性探测；同键候选串成链，扫描时链上再全字节比较。
pub(crate) struct Confirm {
  /// 槽位掩码（槽位数为 2 的幂，size - 1）。
  pub(crate) mask: usize,
  /// 每槽哈希键（未占用的槽保持 0，占用以 heads 为准）。
  pub(crate) keys: Vec<u64>,
  /// 每槽头候选（字面量 id + 1，0 为空槽）。
  pub(crate) heads: Vec<i32>,
  /// 每字面量链下一项（id + 1，0 为链尾）。
  pub(crate) next: Vec<i32>,
}

/// 编译后的 Teddy 预过滤（不可变，跨线程共享）。
pub struct Teddy {
  /// 指纹长度 M（2..=4）。
  pub(crate) m: usize,
  /// 每指纹位置 x 每平面的 nibble 表（`[q][plane]`）。
  pub(crate) tables: [[NibTables; PLANE]; MAX_M],
  /// 前 2 字节精确位图（键 = 首 2 字节大端拼 u16）。
  pub(crate) prefix2: [u64; PREFIX_WORDS],
  /// 前 3 字节哈希位图（M >= 3 时有效，键 = 折叠 u16）。
  pub(crate) prefix3: [u64; PREFIX_WORDS],
  /// 字面量字节池（按全球 id 顺序拼接）。
  pub(crate) pool: Vec<u8>,
  /// 每字面量长度。
  pub(crate) lens: Vec<usize>,
  /// 每字面量池内起点。
  pub(crate) start: Vec<usize>,
  /// 按桶分组的成员 id（桶 b 占 `bucket[off[b]..off[b+1]]`）。
  pub(crate) bucket: Vec<usize>,
  /// 桶区间边界（长度 BUCKETS + 1）。
  pub(crate) bucket_off: [usize; BUCKETS + 1],
  /// 折叠哈希确认索引（字面量数 <= CONFIRM_MIN 时为 None）。
  pub(crate) confirm: Option<Confirm>,
  /// 本内核存在的字面量长度（降序去重，确认折叠只跑这些长度）。
  pub(crate) lens_sorted: Vec<usize>,
}

impl Confirm {
  /// 由字面量池构建索引。
  fn build(start: &[usize], lens: &[usize], pool: &[u8]) -> Self {
    let n = lens.len();
    let mut size = 1usize;
    while size < n * 2 {
      size <<= 1;
    }
    let mut keys = vec![0u64; size];
    let mut heads = vec![0i32; size];
    let mut next = vec![0i32; n];
    for id in 0..n {
      let k = lens[id].min(16);
      let mut h = FNV_OFFSET;
      for b in &pool[start[id]..start[id] + k] {
        h = (h ^ u64::from(*b)).wrapping_mul(FNV_PRIME);
      }
      let key = h ^ (k as u64).wrapping_mul(FNV_OFFSET);
      let mut slot = ((key ^ (key >> 32)) & (size - 1) as u64) as usize;
      while heads[slot] != 0 && keys[slot] != key {
        slot = (slot + 1) & (size - 1);
      }
      if heads[slot] == 0 {
        keys[slot] = key;
      }
      next[id] = heads[slot];
      heads[slot] = (id + 1) as i32;
    }
    Self {
      mask: size - 1,
      keys,
      heads,
      next,
    }
  }
}

impl Teddy {
  /// 由去重后的字面量构建预过滤（池即调用方的全量字面量表，事件 id
  /// 与调用方字面量表同序）；存在长度 < 2 的字面量或平均长度超
  /// [`KERNEL_MAX_AVG_LEN`] 时返回 `None`（回退 aho-corasick）。
  pub fn build(literals: &[Vec<u8>]) -> Option<Self> {
    if literals.is_empty() {
      return None;
    }
    let mut min_len = usize::MAX;
    let mut total_len = 0usize;
    for lit in literals {
      min_len = min_len.min(lit.len());
      total_len += lit.len();
    }
    if min_len < 2 {
      return None;
    }
    // 长字面量为主的规则集回退 aho-corasick（见 `KERNEL_MAX_AVG_LEN`
    // 的成本分析：此类数据上内核对每个门通过位置的折叠哈希确认是纯
    // 净负，AC 单趟稀疏转移更优）。
    if total_len / literals.len() > KERNEL_MAX_AVG_LEN {
      return None;
    }
    let m = min_len.min(MAX_M);
    let n = literals.len();
    let total: usize = literals.iter().map(|l| l.len()).sum();
    let mut pool = Vec::with_capacity(total);
    let mut lens = Vec::with_capacity(n);
    let mut start = Vec::with_capacity(n);
    for lit in literals {
      start.push(pool.len());
      lens.push(lit.len());
      pool.extend_from_slice(lit);
    }
    let mut tables: [[NibTables; PLANE]; MAX_M] = [[NibTables::default(); PLANE]; MAX_M];
    let mut prefix2 = [0u64; PREFIX_WORDS];
    let mut prefix3 = [0u64; PREFIX_WORDS];
    let mut bucket_cnt = [0usize; BUCKETS];
    for (id, lit) in literals.iter().enumerate() {
      let b = bucket_of(lit) as usize;
      bucket_cnt[b] += 1;
      let bit = 1u8 << (b & (BUCKET - 1));
      let plane = b / BUCKET;
      for q in 0..m {
        // 低半字节表按字面量字节的低 4 位、高半字节表按高 4 位分槽：
        // 扫描侧对数据字节 b 查 tLo[b&0xf] & tHi[b>>4]（PSHUFB 索引只
        // 取低 4 位，高半字节表查前先把数据右移 4 位），两半字节都等
        // 于字面量字节才保留桶位，任一不同则被置零。跨指纹位置按位与
        // 后，非零桶位即指纹全位置一致的候选字面量集合。
        let byte = lit[q];
        let tbl = &mut tables[q][plane];
        tbl.lo[(byte & 0xf) as usize] |= bit;
        tbl.hi[(byte >> 4) as usize] |= bit;
      }
      let p2 = ((lit[0] as u16) << 8) | lit[1] as u16;
      prefix2[p2 as usize >> 6] |= 1u64 << (p2 & 63);
      if m >= 3 {
        let p3 = p3_hash(lit);
        prefix3[p3 as usize >> 6] |= 1u64 << (p3 & 63);
      }
      let _ = id;
    }
    let mut bucket_off = [0usize; BUCKETS + 1];
    for b in 0..BUCKETS {
      bucket_off[b + 1] = bucket_off[b] + bucket_cnt[b];
    }
    let mut bucket = vec![0usize; n];
    let mut fill = bucket_off[..BUCKETS].to_vec();
    for (id, lit) in literals.iter().enumerate() {
      let b = bucket_of(lit) as usize;
      bucket[fill[b]] = id;
      fill[b] += 1;
    }
    let confirm = if n > CONFIRM_MIN {
      Some(Confirm::build(&start, &lens, &pool))
    } else {
      None
    };
    let mut lens_sorted: Vec<usize> = lens.to_vec();
    lens_sorted.sort_unstable();
    lens_sorted.dedup();
    lens_sorted.reverse();
    Some(Self {
      m,
      tables,
      prefix2,
      prefix3,
      pool,
      lens,
      start,
      bucket,
      bucket_off,
      confirm,
      lens_sorted,
    })
  }
}

/// 字面量桶号：首 2 字节的仿射哈希（同前缀字面量落同桶）。
fn bucket_of(lit: &[u8]) -> u32 {
  (((lit[0] as u32).wrapping_mul(31)) ^ (lit[1] as u32).wrapping_mul(17)) & ((BUCKETS - 1) as u32)
}

/// 前 3 字节折叠哈希（与扫描侧同一表达式，结果取 16 位）。
pub(crate) fn p3_hash(lit: &[u8]) -> u16 {
  ((lit[0] as u32)
    .wrapping_mul(131)
    .wrapping_add(lit[1] as u32))
  .wrapping_mul(131)
  .wrapping_add(lit[2] as u32) as u16
}
