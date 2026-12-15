//! minirehs 的 mvs 后端：字面量预过滤 + 共享 `regex` 匹配器验证。
//!
//! 每条模式分析出必需字面量（OR 语义）喂给 group 级 Aho-Corasick
//! 预过滤：模式只在其字面量实际出现（或本身常驻）时，才交给共享
//! `regex` 匹配器验证；没有可用字面量的模式每次扫描都验证。
//!
//! 两种上报模式与 Go 上游对应：
//! - 仅存在性：匹配器判定存在，报告哨兵命中（`from`/`to` 为 `None`）；
//! - 精确偏移：命中区间来自同一匹配器（与 per_pattern oracle 同一
//!   引擎），命中集合构造上逐字节一致。
//!
//! 匹配器按字节语义编译（`regex::bytes::Regex`）：非法 UTF-8 字节按
//! Go `regexp` 字节模式解码，`&[u8]` 入口与 Go oracle 逐字节一致。

mod errors;
mod literal;
mod machine;
mod marking;
mod nfa;
mod nfa_build;
mod nfa_ranges;
mod nfa_run;
mod pattern;
mod plan;
mod prefilter;
mod teddy;
mod teddy_scan;
#[cfg(all(feature = "simd", target_arch = "x86_64"))]
mod teddy_simd;

#[cfg(test)]
mod teddy_tests;

#[cfg(test)]
mod tests;

pub use errors::MvsError;
pub use machine::load_machines;
pub use plan::MvsPlan;
