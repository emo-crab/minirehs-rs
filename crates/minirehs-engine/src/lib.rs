//! minirehs 的 engine 后端：Teddy 风格多字面量预过滤 + 邻域窗口验证，
//! 附标量 Aho-Corasick 参考路径。
//!
//! 每条模式都被分析出必需字面量（OR 语义），并在可能时分析出有界邻域
//! 窗口。Teddy 位并行多字面量扫描一次定位候选模式；必需字面量从不出现
//! 的模式绝不被验证，可窗口化的模式只在其字面量命中周围的小窗口内
//! 验证。共享的 `regex` 匹配器提供精确命中集，因此该后端与 per_pattern
//! oracle 逐字节一致。
//!
//! 两档预过滤与 Go 上游对应：
//! - tier 2：Teddy 位并行扫描（运行路径，纯 Rust u64 位并行，无 FFI）；
//! - tier 3：标量 Aho-Corasick 参考执行器（兜底，兼作 Teddy 路径的
//!   交叉校验 oracle）。

mod aho;
mod build;
mod errors;
mod literals;
mod machine;
mod pattern;
mod plan;
mod teddy;
mod width;
mod windows;

#[cfg(test)]
mod tests;

pub use errors::EngineError;
pub use machine::load_machines;
pub use plan::EnginePlan;
