//! minirehs：minirehs（mini Regex Hyperscan）的纯 Rust 重写。
//!
//! 实现 Hyperscan 风格 "compile then scan"（统一编译，一次扫描）模型：成百上千
//! 条正则统一编译一次为不可变 group，一条输入只扫描一次，报告哪些模式命中——
//! 避免 O(N_patterns x N_bytes) 的逐条全量匹配开销。
//!
//! 三个后端共享同一条精确的 `regex` 命中上报路径，因此任意模式集/任意输入
//! 下命中集合逐字节一致：
//!
//! - `mvs`（默认）：字面量预过滤 + 共享 `regex` 匹配器（邻域窗口验证）；
//! - `engine`：Teddy 风格多字面量预过滤 + 邻域窗口验证；
//! - `per_pattern`：逐条 `regex` 匹配（RE2 语义，无回溯），正确性 oracle
//!   与性能基线。
//!
//! # 示例
//!
//! ```
//! use minirehs::{Group, Options};
//!
//! let group = Group::build(
//!   ["admin", "token=\\w+", "(?i)password"],
//!   Options::new(),
//! ).unwrap();
//! let data = "user admin token=abc123 sees Password=xyz";
//! assert!(group.match_any(data));
//! assert_eq!(group.matched_patterns(data), ["admin", "token=\\w+", "(?i)password"]);
//! ```

mod backend;
mod backends;
mod errors;
mod group;
mod image;
mod info;
mod r#match;
mod match_any;
mod options;
mod pattern_info;

pub use errors::{Error, Result};
pub use group::Group;
pub use info::GroupInfo;
pub use r#match::Match;
pub use match_any::match_any;
pub use options::{Backend, Options};
pub use pattern_info::{Anchor, PatternInfo};
