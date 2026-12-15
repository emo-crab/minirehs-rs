//! group 的扫描 API：存在性与命中收集，`&str` 与 `&[u8]` 双入口。
//!
//! 字节入口的非法 UTF-8 字节按 Go `regexp` 字节模式解码（与 Go oracle
//! 逐字节一致）。
use crate::Match;

use super::Group;

impl Group {
  /// 是否有任何模式在字节 `data` 中命中（存在性；首个命中即停）。
  ///
  /// [`match_any`](Self::match_any) 的 `&[u8]` 入口：非法 UTF-8 字节按
  /// Go `regexp` 字节模式解码（与 Go oracle 逐字节一致）。
  pub fn match_any_bytes(&self, data: &[u8]) -> bool {
    !self.plan.scan_bytes(data, &mut |_| false)
  }

  /// 是否有任何模式在 `data` 中命中（存在性；首个命中即停）。
  pub fn match_any(&self, data: &str) -> bool {
    // 扫描在 handler 停止（即首个命中）时报告 `false`。
    !self.plan.scan(data, &mut |_| false)
  }

  /// 字节 `data` 的全部命中，按模式顺序、再按偏移升序。
  ///
  /// [`find`](Self::find) 的 `&[u8]` 入口。
  pub fn find_bytes(&self, data: &[u8]) -> Vec<Match> {
    let mut out = Vec::new();
    self.plan.scan_bytes(data, &mut |m| {
      out.push(m);
      true
    });
    out
  }

  /// `data` 的全部命中，按模式顺序、再按偏移升序。
  pub fn find(&self, data: &str) -> Vec<Match> {
    let mut out = Vec::new();
    self.plan.scan(data, &mut |m| {
      out.push(m);
      true
    });
    out
  }

  /// 字节 `data` 的命中模式索引，按首次命中顺序去重。
  ///
  /// [`matched_indexes`](Self::matched_indexes) 的 `&[u8]` 入口。
  pub fn matched_indexes_bytes(&self, data: &[u8]) -> Vec<usize> {
    dedup_indexes(&self.find_bytes(data))
  }

  /// 命中模式的索引，按首次命中顺序去重。
  pub fn matched_indexes(&self, data: &str) -> Vec<usize> {
    dedup_indexes(&self.find(data))
  }

  /// 命中模式的表达式，按首次命中顺序去重。
  pub fn matched_patterns(&self, data: &str) -> Vec<&str> {
    self
      .matched_indexes(data)
      .into_iter()
      .map(|i| self.patterns[i].as_str())
      .collect()
  }

  /// 字节 `data` 的命中总数，统计每条模式的每一条命中。
  ///
  /// [`count`](Self::count) 的 `&[u8]` 入口。
  pub fn count_bytes(&self, data: &[u8]) -> usize {
    self.find_bytes(data).len()
  }

  /// 命中总数，统计每条模式的每一条命中。
  pub fn count(&self, data: &str) -> usize {
    self.find(data).len()
  }

  /// 把 `data` 的命中流式交给 `handler`。
  ///
  /// `handler` 返回 `false` 时扫描立即停止。
  pub fn scan(&self, data: &str, mut handler: impl FnMut(&Match) -> bool) {
    self.plan.scan(data, &mut |m| handler(&m));
  }

  /// 把字节 `data` 的命中流式交给 `handler`。
  ///
  /// [`scan`](Self::scan) 的 `&[u8]` 入口；`handler` 返回 `false` 时
  /// 扫描立即停止。
  pub fn scan_bytes(&self, data: &[u8], mut handler: impl FnMut(&Match) -> bool) {
    self.plan.scan_bytes(data, &mut |m| handler(&m));
  }
}

/// `hits` 去重后的命中模式索引，按首次命中顺序。
fn dedup_indexes(hits: &[Match]) -> Vec<usize> {
  let mut out = Vec::new();
  for m in hits {
    if !out.contains(&m.pattern) {
      out.push(m.pattern);
    }
  }
  out
}
