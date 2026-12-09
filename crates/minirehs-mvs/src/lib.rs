//! minirehs 的 mvs 后端：Glushkov 位并行 NFA + 字面量预过滤。
//!
//! 每条模式编译为 rune 级 Glushkov（位置）自动机的位并行形式。必需
//! 字面量喂给 group 级 Aho-Corasick 预过滤，因此模式只在其字面量
//! 实际出现的位置被验证（没有可用字面量的模式则每次扫描都验证）。
//!
//! 两种上报模式与 Go 上游对应：
//! - 仅存在性：NFA 以纯位并行运算判定存在性，报告哨兵命中
//!   （`from`/`to` 为 `None`）；
//! - 精确偏移：命中区间来自共享的 `regex` 匹配器，因此命中集合与
//!   per_pattern oracle 构造上逐字节一致。
//!
//! 精简 NFA 无法表达的模式（词边界、非顶层断言、超大展开）降级到
//! 共享逐条匹配器并变为常驻；这绝不改变哪些模式命中。

mod errors;
mod exists;
mod literal;
mod machine;
mod nfa;
mod nfa_alphabet;
mod nfa_build;
mod pattern;
mod plan;

#[cfg(test)]
mod tests;

pub use errors::MvsError;
pub use machine::load_machines;
pub use plan::MvsPlan;
