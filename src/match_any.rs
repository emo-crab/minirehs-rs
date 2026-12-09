use crate::errors::Result;
use crate::{Group, Options};

/// 一次性存在性检查：`patterns` 中是否有任何一条在 `data` 中命中。
///
/// 编译一个临时的仅存在性 group，扫描后丢弃。同一规则集要反复扫描
/// 时请改用 [`Group::build`]。
pub fn match_any(patterns: impl IntoIterator<Item = impl AsRef<str>>, data: &str) -> Result<bool> {
  let group = Group::build(patterns, Options::new().existence_only(true))?;
  Ok(group.match_any(data))
}
