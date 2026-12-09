//! minirehs 的 per_pattern 后端：用 `regex` crate 逐条匹配。
//!
//! 每条已编译模式都在整个输入上全量扫描，无预过滤；名字即描述该行为
//! （Go 上游的 Tier 4 逐条匹配后端——本后端是 Rust 的 `Backend::PerPattern`，
//! 对应 Go 上游的 `stdlibBackend`）。
//!
//! 承担预过滤后端的正确性兜底、差分测试 oracle 与性能基线三个角色。

mod errors;
mod io;
mod lower;
mod plan;
mod windows;

#[cfg(test)]
mod tests;

pub use errors::PerPatternError;
pub use io::{Reader, Writer};
pub use lower::ascii_lower;
pub use plan::{
  Hit, Plan, find_all_hits_bytes, find_hits, find_hits_bytes, has_match_bytes, is_match, run,
  run_bytes,
};
pub use windows::{LitWindow, compute_window};
