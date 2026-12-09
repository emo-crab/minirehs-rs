use regex_syntax::hir::Repetition;
use regex_syntax::hir::{Class, Hir, HirKind};

/// HIR 树上的 Glushkov 构造。
///
/// `visit` 返回所调用节点的 `(nullable, first 位置集, tail 位置集)`，
/// 为每个消费叶（字符类或每个字面量字节）分配一个位置。
pub(crate) struct Builder {
  /// 每个位置的字符类（排序的 rune 区间列表）。
  pos_class: Vec<Vec<(u32, u32)>>,
  /// 每个位置的后续位置（允许重复；位集构造时去重）。
  follow: Vec<Vec<u32>>,
  /// 位置上限；超出则降级该模式。
  max_positions: usize,
}

impl Builder {
  pub(crate) fn new(max_positions: usize) -> Self {
    Self {
      pos_class: Vec::new(),
      follow: Vec::new(),
      max_positions,
    }
  }

  /// 迄今分配的每个位置的字符类。
  pub(crate) fn pos_class(&self) -> &Vec<Vec<(u32, u32)>> {
    &self.pos_class
  }

  /// 迄今分配的每个位置的后续位置列表。
  pub(crate) fn follow_rows(&self) -> &Vec<Vec<u32>> {
    &self.follow
  }

  fn new_position(&mut self, class: &[(u32, u32)]) -> Option<u32> {
    if self.pos_class.len() >= self.max_positions {
      return None;
    }
    let p = self.pos_class.len() as u32;
    self.pos_class.push(class.to_vec());
    self.follow.push(Vec::new());
    Some(p)
  }

  /// 从 `from` 到 `to` 中每个位置追加 follow 边。
  fn add_follow(&mut self, from: u32, to: &[u32]) {
    self.follow[from as usize].extend_from_slice(to);
  }

  /// 构建 `node` 的位置自动机。
  pub(crate) fn visit(&mut self, node: &Hir) -> Option<(bool, Vec<u32>, Vec<u32>)> {
    match node.kind() {
      HirKind::Empty => Some((true, Vec::new(), Vec::new())),
      HirKind::Literal(literal) => {
        // 多字节字面量是单字节串：只有首字节是匹配起点，只有末字节
        // 是终点，每个字节跟随前一个字节。
        let bytes = literal.0.as_ref();
        let mut first = Vec::new();
        let mut last = Vec::new();
        let mut prev: Option<u32> = None;
        for &b in bytes {
          let p = self.new_position(&[(b as u32, b as u32)])?;
          match prev {
            Some(pp) => self.add_follow(pp, &[p]),
            None => first.push(p),
          }
          prev = Some(p);
        }
        if let Some(p) = prev {
          last.push(p);
        }
        Some((false, first, last))
      }
      HirKind::Class(class) => {
        let ranges = class_ranges(class)?;
        let p = self.new_position(&ranges)?;
        Some((false, vec![p], vec![p]))
      }
      // 顶层之外的任何零宽断言都不支持。
      HirKind::Look(_) => None,
      HirKind::Capture(capture) => self.visit(&capture.sub),
      HirKind::Concat(subs) => self.visit_concat(subs),
      HirKind::Alternation(subs) => {
        let mut first = Vec::new();
        let mut last = Vec::new();
        let mut nullable = false;
        for sub in subs {
          let (sn, sf, sl) = self.visit(sub)?;
          first.extend(sf);
          last.extend(sl);
          nullable |= sn;
        }
        Some((nullable, first, last))
      }
      HirKind::Repetition(rep) => self.visit_repetition(rep),
    }
  }

  /// 连接 `subs`，在每元素的 tail 与下一元素的 first 集之间接 follow 边。
  pub(crate) fn visit_concat(&mut self, subs: &[Hir]) -> Option<(bool, Vec<u32>, Vec<u32>)> {
    let mut first = Vec::new();
    let mut tail = Vec::new();
    let mut nullable_prefix = true;
    let mut all_nullable = true;
    for sub in subs {
      let (sn, sf, sl) = self.visit(sub)?;
      for &p in &tail {
        self.add_follow(p, &sf);
      }
      if nullable_prefix {
        first.extend(sf);
        if !sn {
          nullable_prefix = false;
        }
      }
      if sn {
        tail.extend(sl);
      } else {
        tail = sl;
      }
      all_nullable &= sn;
    }
    Some((all_nullable, first, tail))
  }

  /// 展开 `x{min,max}`（`max` 为 `None` 时是 `x{min,}`）：内联基式的
  /// 必选与可选副本，无界情况再加星号回环边。
  fn visit_repetition(&mut self, rep: &Repetition) -> Option<(bool, Vec<u32>, Vec<u32>)> {
    let count = count_positions(&rep.sub).max(1);
    if let Some(max) = rep.max {
      if max.saturating_mul(count as u32) > self.max_positions as u32 {
        return None;
      }
      if rep.min > max {
        // `x{5,2}` 匹配不到任何东西；降级到兜底匹配器。
        return None;
      }
      // `x{min,max}`：内联 `max` 份副本，前 `min` 份必选。只有带可空
      // 前缀的副本才贡献 `first`；tail 被可空副本扩展、被非空副本替换，
      // 与 `visit_concat` 完全一致。
      let mandatory = rep.min as usize;
      let total = max as usize;
      let mut first = Vec::new();
      let mut tail = Vec::new();
      let mut nullable_prefix = true;
      for i in 0..total {
        let (cn, cf, cl) = self.visit(&rep.sub)?;
        for &p in &tail {
          self.add_follow(p, &cf);
        }
        if nullable_prefix {
          first.extend(cf);
        }
        let this_nullable = cn || i >= mandatory;
        if this_nullable {
          tail.extend(cl);
        } else {
          tail = cl;
        }
        nullable_prefix &= this_nullable;
      }
      Some((rep.min == 0, first, tail))
    } else {
      // `x{min,}`：`min` 份必选副本，之后基式自由重复（星号）。基式
      // 自身的 first/tail 携带星号回环边（基式 tail -> 基式 first）；
      // 最后一份必选副本喂入基式 first。整体的 last 是星号可以停下的
      // 地方：最后一份必选副本（`tail`）或基式自身的 last 集。
      let min = rep.min as usize;
      if (min + 1).saturating_mul(count) > self.max_positions {
        return None;
      }
      let (_base_nullable, base_first, base_tail) = self.visit(&rep.sub)?;
      let mut first = Vec::new();
      let mut tail = Vec::new();
      for _ in 0..min {
        let (cn, cf, cl) = self.visit(&rep.sub)?;
        for &p in &tail {
          self.add_follow(p, &cf);
        }
        if first.is_empty() {
          first = cf;
        }
        if cn {
          tail.extend(cl);
        } else {
          tail = cl;
        }
      }
      // min == 0：星号的 first 就是基式的 first（可以立即匹配 x）；
      // 该节点可空。
      if first.is_empty() {
        first = base_first.clone();
      }
      for &p in &tail {
        self.add_follow(p, &base_first);
      }
      let mut last = tail.clone();
      last.extend_from_slice(&base_tail);
      Some((rep.min == 0, first, last))
    }
  }
}

/// HIR 子树消费叶位置数的过近似。
///
/// 只用作 `visit` 之前的廉价预上限；`visit` 是权威来源，独立降级。
fn count_positions(node: &Hir) -> usize {
  match node.kind() {
    HirKind::Empty | HirKind::Look(_) => 0,
    HirKind::Literal(literal) => literal.0.len(),
    HirKind::Class(_) => 1,
    HirKind::Capture(capture) => count_positions(&capture.sub),
    HirKind::Concat(subs) => subs.iter().map(count_positions).sum(),
    HirKind::Alternation(subs) => subs.iter().map(count_positions).sum(),
    HirKind::Repetition(rep) => {
      let inner = count_positions(&rep.sub).max(1);
      let copies = rep.max.unwrap_or(rep.min + 1) as usize;
      copies * inner
    }
  }
}

/// 提取 HIR 字符类的 unicode rune 区间。
///
/// 字节定向字符类（rune 级 NFA 无法复刻其非法 UTF-8 语义）与空类
/// （永不匹配）返回 `None`。
fn class_ranges(class: &Class) -> Option<Vec<(u32, u32)>> {
  let unicode = match class {
    Class::Unicode(c) => c,
    Class::Bytes(_) => return None,
  };
  let mut ranges = Vec::new();
  for range in unicode.ranges() {
    let lo = u32::from(range.start());
    let hi = u32::from(range.end());
    if hi < lo {
      return None;
    }
    ranges.push((lo, hi));
  }
  Some(ranges)
}
