/// mvs 后端的 group 级预过滤构建：从各模式字面量子句生成 Aho-Corasick
/// 自动机，以及带标志前缀表达式构造。
use aho_corasick::AhoCorasick;

use crate::pattern::Pattern;
use crate::teddy::{MIN_LEN as TEDDY_MIN_LEN, Teddy};

/// 由各模式的必需字面量**子句**构建 group 级预过滤。
///
/// 返回的 `GroupPrefilter` 字段：
/// - `ac`：覆盖全部字面量的预过滤（内核启用或无字面量时 `None`）；
/// - `lit_to_clauses[lit]`：该字面量所属的条款 id 列表；
/// - `clause_count`：全部条款数（一条模式每个 AND 子句一个条款）；
/// - `clause_to_patterns[clause]`：该条款所属的模式；
/// - `pattern_clauses[pattern]`：该模式的条款 id 列表（常驻模式为空）；
/// - `pattern_lits[pattern]`：该模式全部必需字面量（跨子句并集，去重），
///   供可窗口化模式合并字面量结束偏移区间；
/// - `always_on`：无可用子句、每次扫描都验证的模式。
///
/// 语义为 AND-of-clauses：模式候选当且仅当它的**每个**子句都有字面量出现
/// （子句内字面量是 OR）。任何真实匹配都包含每个子句的至少一个字面量，
/// 故命中集合与 OR 预过滤逐字节一致，而候选更少（`a.*b` 类规则在 `a` 或
/// `b` 单独出现时不再被验证）。字面量全局去重；完全没有字面量时 `ac` 为
/// `None`。
/// group 级预过滤的构建结果（一条模式的 AND 子句结构 + Aho-Corasick）。
#[derive(Default)]
pub(crate) struct GroupPrefilter {
  pub(crate) ac: Option<AhoCorasick>,
  pub(crate) lit_to_clauses: Vec<Vec<usize>>,
  pub(crate) clause_count: usize,
  pub(crate) clause_to_patterns: Vec<Vec<usize>>,
  pub(crate) pattern_clauses: Vec<Vec<usize>>,
  pub(crate) pattern_lits: Vec<Vec<usize>>,
  pub(crate) always_on: Vec<usize>,
  /// Teddy SIMD 多字面量预过滤（字面量表全 >= [`TEDDY_MIN_LEN`] 且平均
  /// 长度在门槛内时启用，池即全量字面量表；否则 `None`，`ac` 覆盖全部
  /// 字面量，两者互斥）。
  pub(crate) teddy: Option<Teddy>,
}

pub(crate) fn build_prefilter(patterns: &[Pattern]) -> GroupPrefilter {
  let mut literals: Vec<Vec<u8>> = Vec::new();
  let mut lit_to_clauses: Vec<Vec<usize>> = Vec::new();
  let mut pattern_clauses: Vec<Vec<usize>> = Vec::with_capacity(patterns.len());
  let mut pattern_lits: Vec<Vec<usize>> = Vec::with_capacity(patterns.len());
  let mut always_on = Vec::new();
  let mut clause_count = 0usize;
  for (index, pattern) in patterns.iter().enumerate() {
    if pattern.clauses.is_empty() {
      pattern_clauses.push(Vec::new());
      pattern_lits.push(Vec::new());
      always_on.push(index);
      continue;
    }
    let start = clause_count;
    let mut lits: Vec<usize> = Vec::new();
    for clause in &pattern.clauses {
      for lit in clause {
        let lit_id = match literals.iter().position(|existing| existing == lit) {
          Some(existing) => existing,
          None => {
            literals.push(lit.clone());
            lit_to_clauses.push(Vec::new());
            literals.len() - 1
          }
        };
        if !lit_to_clauses[lit_id].contains(&clause_count) {
          lit_to_clauses[lit_id].push(clause_count);
        }
        if !lits.contains(&lit_id) {
          lits.push(lit_id);
        }
      }
      clause_count += 1;
    }
    pattern_clauses.push((start..clause_count).collect());
    pattern_lits.push(lits);
  }
  // 预过滤双路径（互斥，只选路径不影响语义）：字面量表**全部** >=
  // TEDDY_MIN_LEN 且平均长度在 `teddy::KERNEL_MAX_AVG_LEN` 门槛内时走
  // 自研 SIMD 内核（池即全量字面量表，事件 id 与 `lit_to_clauses` 同
  // 序，无需映射）；否则（存在短字面量或长字面量为主）走全量
  // aho-corasick。长短共存时内核 + AC 双趟扫描的固定成本净负（真实
  // 规则集实测 1.5–3.4%），长字面量为主的规则集上内核每门通过位置的
  // 折叠哈希确认同样是纯成本（见 `teddy::KERNEL_MAX_AVG_LEN` 文档）。
  let all_long = !literals.is_empty() && literals.iter().all(|l| l.len() >= TEDDY_MIN_LEN);
  let teddy = if all_long {
    Teddy::build(&literals)
  } else {
    None
  };
  let ac = match &teddy {
    Some(_) => None,
    None if literals.is_empty() => None,
    None => AhoCorasick::builder()
      .match_kind(aho_corasick::MatchKind::Standard)
      .build(&literals)
      .ok(),
  };
  let clause_to_patterns = build_clause_to_patterns(&pattern_clauses, clause_count);
  GroupPrefilter {
    ac,
    lit_to_clauses,
    clause_count,
    clause_to_patterns,
    pattern_clauses,
    pattern_lits,
    always_on,
    teddy,
  }
}

/// 由每条模式的条款列表反查每个条款所属的模式。
fn build_clause_to_patterns(
  pattern_clauses: &[Vec<usize>],
  clause_count: usize,
) -> Vec<Vec<usize>> {
  let mut out: Vec<Vec<usize>> = vec![Vec::new(); clause_count];
  for (pattern_index, clauses) in pattern_clauses.iter().enumerate() {
    for &clause in clauses {
      out[clause].push(pattern_index);
    }
  }
  out
}

/// 构造一条模式的带标志前缀表达式。
///
/// 前缀按 Go 上游顺序 `i`、`s`、`m` 发出；其余情况下模式按原样编译。
pub(crate) fn prefix_flags(
  expr: &str,
  case_insensitive: bool,
  dot_all: bool,
  multiline: bool,
) -> String {
  let mut prefix = String::new();
  if case_insensitive {
    prefix.push('i');
  }
  if dot_all {
    prefix.push('s');
  }
  if multiline {
    prefix.push('m');
  }
  if prefix.is_empty() {
    expr.to_owned()
  } else {
    format!("(?{prefix}){expr}")
  }
}
