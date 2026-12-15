//! 位并行 NFA 的 Glushkov 位置自动机构造器（`nfa` 模块判据的子集）。
//!
//! 每次访问为每个原子分配独立位置（字面量按字节拆链、字符类单位置），
//! 返回 `(nullable, first 位置集, last 位置集)`；`last` 是"可作匹配终点"
//! 的位置集（可空子式并入，使重复的提前终止与最小次数被正确表达）。
//! 遇到判据外的构造时置 `over`，整体回退共享 `regex`。

use regex_syntax::hir::{Hir, HirKind, Repetition};

/// Glushkov 位置自动机构造器（受限 HIR 子集）。
pub(crate) struct Glushkov {
  /// `follow[p]`：位置 p 的后继位置（去重）。
  follow: Vec<Vec<usize>>,
  /// 每个位置原子匹配的字节区间（升序，均 < 0x80）。
  position_ranges: Vec<Vec<(u8, u8)>>,
  /// 位置数超 64 上限或遇到判据外构造。
  over: bool,
  /// 是否含非字面量原子（字符类，或子式为字符类的重复——使匹配宽度可变）。
  /// 纯字面量（含字面量的有界重复如 `foo{2}`）为 `false`，不路由。
  has_non_literal: bool,
  /// 是否含无界重复（`max=None` 的 `*`/`+`/`{n,}`）。
  has_unbounded: bool,
  /// 是否含"大小写折叠字面量"类（单字节大小写互为折叠的类，如 `(?i)`
  /// 把单个字母折叠成的 `[uU]`）。这类模式共享 `regex` 走 SIMD 大小写
  /// 不敏感字面量快路径，标量 NFA 更慢，不路由。
  has_case_pair_class: bool,
}

impl Glushkov {
  /// 新建构造器。
  pub(crate) fn new() -> Self {
    Self {
      follow: Vec::new(),
      position_ranges: Vec::new(),
      over: false,
      has_non_literal: false,
      has_unbounded: false,
      has_case_pair_class: false,
    }
  }

  /// 是否超限/遇到判据外构造。
  pub(crate) fn over(&self) -> bool {
    self.over
  }

  /// 位置总数。
  pub(crate) fn num_positions(&self) -> usize {
    self.position_ranges.len()
  }

  /// 是否含非字面量原子（字符类，或子式为字符类的重复）；纯字面量
  /// （含字面量的有界重复）为 `false`。
  pub(crate) fn has_non_literal(&self) -> bool {
    self.has_non_literal
  }

  /// 是否含无界重复（`*`/`+`/`{n,}`）。
  pub(crate) fn has_unbounded(&self) -> bool {
    self.has_unbounded
  }

  /// 是否含"大小写折叠字面量"类（见字段注释）。
  pub(crate) fn has_case_pair_class(&self) -> bool {
    self.has_case_pair_class
  }

  /// 位置 p 的字节区间。
  pub(crate) fn position_ranges(&self) -> &Vec<Vec<(u8, u8)>> {
    &self.position_ranges
  }

  /// 位置 p 的后继位置。
  pub(crate) fn follow_of(&self, p: usize) -> Vec<usize> {
    self.follow[p].clone()
  }

  /// 新位置（携带原子字节区间）；超 64 位置时置 `over`。
  fn new_pos(&mut self, ranges: Vec<(u8, u8)>) -> usize {
    if self.position_ranges.len() >= 64 {
      self.over = true;
      return 0;
    }
    self.position_ranges.push(ranges);
    self.follow.push(Vec::new());
    self.position_ranges.len() - 1
  }

  fn add_follow(&mut self, from: usize, to: &[usize]) {
    for &q in to {
      if !self.follow[from].contains(&q) {
        self.follow[from].push(q);
      }
    }
  }

  /// 访问受限 HIR，返回 `(nullable, first, last)`。
  pub(crate) fn visit(&mut self, node: &Hir) -> (bool, Vec<usize>, Vec<usize>) {
    match node.kind() {
      HirKind::Literal(lit) => {
        // 多字节字面量按字节拆成链（每字节一个位置），与 Go `OpLiteral`
        // 逐码点建位一致；单字节即单位置。
        let Some(mut ranges) = crate::nfa_ranges::ascii_ranges_of(lit) else {
          self.over = true;
          return (true, Vec::new(), Vec::new());
        };
        let count = ranges.len();
        let mut positions: Vec<usize> = Vec::with_capacity(count);
        for range in ranges.drain(..) {
          positions.push(self.new_pos(vec![range]));
        }
        if positions.is_empty() || self.over {
          return (true, Vec::new(), Vec::new());
        }
        for p in 0..positions.len() - 1 {
          self.add_follow(positions[p], &positions[p + 1..p + 2]);
        }
        (false, vec![positions[0]], vec![positions[count - 1]])
      }
      HirKind::Class(class) => {
        // 字符类是单个位置，匹配类内任一字节（reach 覆盖全部字节）；
        // 与 Go `bClass` 单位置一致。绝不可按字节拆位（会把 `[a-f]`
        // 变成 6 个互斥位置，改变重复/连接的语义）。
        let Some(ranges) = crate::nfa_ranges::ascii_ranges_of_class(class) else {
          self.over = true;
          return (true, Vec::new(), Vec::new());
        };
        self.has_non_literal = true;
        if crate::nfa_ranges::is_case_pair_class(&ranges) {
          self.has_case_pair_class = true;
        }
        let p = self.new_pos(ranges);
        (false, vec![p], vec![p])
      }
      HirKind::Capture(capture) => self.visit(&capture.sub),
      HirKind::Concat(subs) => concat_nodes(self, subs),
      HirKind::Repetition(rep) => self.visit_rep(rep),
      HirKind::Alternation(_) | HirKind::Look(_) | HirKind::Empty => {
        self.over = true;
        (true, Vec::new(), Vec::new())
      }
    }
  }

  /// 受限重复：`greedy` 为真，`sub` 为可路由且**不可空**的单元（字符类
  /// 或字面量，含多字节字面量链）。展开与 Go `repeatNode` 同构：有界
  /// （`max` 有值）为 `min` 个必选副本 + `(max-min)` 个可选副本（quest，
  /// 可空）；无界（`max` 无值）为 `min` 个必选副本 + 1 个星号副本（可空、
  /// 末位自环）。副本间按 Glushkov 连接，可空副本并入尾位集，使"提前
  /// 终止"与"最小次数"都被正确表达。
  fn visit_rep(&mut self, rep: &Repetition) -> (bool, Vec<usize>, Vec<usize>) {
    if !rep.greedy {
      self.over = true;
      return (true, Vec::new(), Vec::new());
    }
    // has_non_literal 由递归 `unit` -> `visit(rep.sub)` 依子式是否含字符类
    // 置位；字面量子式（如 `foo{2}`）不置位，使其不路由（regex 字面量快路径更快）。
    if rep.max.is_none() {
      self.has_unbounded = true;
    }
    let min = rep.min as usize;
    let is_star = rep.max.is_none();
    let count = if is_star {
      min + 1
    } else {
      rep.max.unwrap_or(min as u32) as usize
    };
    if !is_star && count < min {
      self.over = true;
      return (true, Vec::new(), Vec::new());
    }
    let mut copies: Vec<(bool, Vec<usize>, Vec<usize>)> = Vec::with_capacity(count);
    for i in 0..count {
      let nullable = if is_star { i == count - 1 } else { i >= min };
      if push_unit(self, &rep.sub, nullable, &mut copies).is_err() {
        return (true, Vec::new(), Vec::new());
      }
      // 星号副本：末位自环（可任意重复）。
      if is_star && i == count - 1 {
        let last = &copies[copies.len() - 1];
        for &p in &last.2 {
          self.add_follow(p, &last.1);
        }
      }
    }
    concat_copies(self, copies)
  }
}

/// 把 `sub` 展开为一个单元副本（`nullable` 标记其可空性）并入 `copies`。
fn push_unit(
  g: &mut Glushkov,
  sub: &Hir,
  nullable: bool,
  copies: &mut Vec<(bool, Vec<usize>, Vec<usize>)>,
) -> Result<(), ()> {
  let (first, last) = unit(g, sub)?;
  copies.push((nullable, first, last));
  Ok(())
}

/// 把 `sub` 作一个可路由、不可空的单元展开（每次调用分配新位置），返回
/// 其 first/last 位置集；不可路由时置 `over`。
fn unit(g: &mut Glushkov, sub: &Hir) -> Result<(Vec<usize>, Vec<usize>), ()> {
  let (nullable, first, last) = g.visit(sub);
  if g.over || nullable || first.is_empty() || last.is_empty() {
    g.over = true;
    return Err(());
  }
  Ok((first, last))
}

/// 按 Glushkov 连接把一组节点串成整体，返回 `(nullable, first, last)`。
fn concat_nodes(g: &mut Glushkov, subs: &[Hir]) -> (bool, Vec<usize>, Vec<usize>) {
  let mut first = Vec::new();
  let mut tail = Vec::new();
  let mut all_nullable = true;
  let mut nullable_prefix = true;
  for sub in subs {
    let (sn, sf, sl) = g.visit(sub);
    for &p in &tail {
      g.add_follow(p, &sf);
    }
    if nullable_prefix {
      first.extend_from_slice(&sf);
      if !sn {
        nullable_prefix = false;
      }
    }
    if sn {
      tail.extend_from_slice(&sl);
    } else {
      tail = sl;
    }
    all_nullable = all_nullable && sn;
  }
  (all_nullable, first, tail)
}

/// 按 Glushkov 连接把单元副本串成整体，返回 `(nullable, first, last)`。
fn concat_copies(
  g: &mut Glushkov,
  copies: Vec<(bool, Vec<usize>, Vec<usize>)>,
) -> (bool, Vec<usize>, Vec<usize>) {
  let mut first = Vec::new();
  let mut tail = Vec::new();
  let mut all_nullable = true;
  let mut nullable_prefix = true;
  for (nullable, f, l) in copies {
    for &p in &tail {
      g.add_follow(p, &f);
    }
    if nullable_prefix {
      first.extend_from_slice(&f);
      if !nullable {
        nullable_prefix = false;
      }
    }
    if nullable {
      tail.extend_from_slice(&l);
    } else {
      tail = l;
    }
    all_nullable = all_nullable && nullable;
  }
  (all_nullable, first, tail)
}
