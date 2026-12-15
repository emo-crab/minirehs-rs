# minirehs-rs

minirehs-rs 是 [minirehs](https://github.com/yaklang/minirehs)（Go 多正则批量匹配引擎）
的纯 Rust 重写，实现 Hyperscan 风格"统一编译, 一次扫描"模型：成百上千条正则统一编译为
不可变 group，一条输入只扫描一次，报告哪些 pattern 命中。字面量预过滤只把候选送去做正则
验证，避免 `O(N_patterns x N_bytes)` 的逐条全量匹配开销。

纯 Rust 实现：无 cgo、不链接 C 库、不引入外部 SIMD 内核；命中判定由 `regex` crate 给出
（RE2 语义，leftmost、无回溯）。

## 安装 / 依赖

发布到 crates.io 后按工作区四包同版本发布（当前 0.1.0），下游按需引入：

```toml
[dependencies]
minirehs = "0.1"            # 公共 API（Group / Options / Match / .rehs 镜像）
```

- `minirehs`：根包，公共 API 与默认 `mvs` 后端入口；
- `minirehs-mvs` / `minirehs-engine` / `minirehs-per-pattern`：三个后端独立 crate，
  仅在使用根包之外的底层接口或单独做差分基线时才需要直接依赖；
  根包对它们的依赖为 `path + version = "0.1.0"`，发布时 path 声明由 cargo 自动
  剥离、以 crates.io 版本解析。
- 实际 `cargo publish` 动作不在本仓库当前里程碑范围内（发布就绪已验证，
  见 CHANGELOG M11 条目）。

## 快速开始

```rust
use minirehs::{Group, Options};

// 编译一次……
let group = Group::build(["admin", "token=\\w+", "(?i)password"], Options::new())?;

// ……反复扫描。
let data = "user admin token=abc123 sees Password=xyz";
group.match_any(data);        // 存在性判断，首个命中即停
for m in group.find(data) {   // 全部命中，带字节偏移 [from, to)
  println!("{} at {:?}", m.pattern_str(&group), m.from);
}
group.matched_indexes(data);  // 去重后的命中 pattern 下标
group.count(data);            // 命中总数（每条 pattern 的每次命中都计）
group.scan(data, |m| true);   // 流式命中，handler 返回 false 即停

// 一次性检查（临时编译 + 扫描 + 丢弃）。
minirehs::match_any(["\\bfoo\\b", "bar"], "a foo b")?;
```

`Group` 构建后不可变、可安全跨线程共享；`*_bytes` 入口按字节扫描，与 Go 上游字节
模式一致。

## Options

builder 风格，全部可选，默认与 Go 上游一致：`case_insensitive`（等价 `(?i)` 前
缀）、`dot_all`（`.` 匹配换行，等价 `(?s)`）、`multiline`（`^`/`$` 匹配行边界，
等价 `(?m)`）、`existence_only`（只报命中不报偏移，`from`/`to` 为 `None`，对应
Go 上游 `-1` 哨兵）、`with_min_literal_len`（预过滤字面量最小长度，默认 2）、
`with_backend`（默认 `mvs`）。

## 后端

| 后端 | 默认 | 镜像 | 策略 |
|---|---|---|---|
| `mvs` | 是 | 支持 | AND-of-clauses 字面量预过滤（Aho-Corasick，长字面量池经 Teddy 风格 SIMD 内核加速）+ 位并行 NFA / 共享 `regex` 匹配器验证 |
| `engine` | 否 | 支持 | Teddy 风格 u64 位并行多字面量预过滤 + 邻域窗口验证（标量 Aho-Corasick 兜底） |
| `per_pattern` | 否 | 不支持 | 逐条 `regex` 全量扫描；差分测试 oracle 与逐条基线 |

三后端共享同一条 `regex` 命中上报路径，任意规则集/任意输入下命中集合逐字节一致
（`tests/mvs_diff.rs`、`tests/engine_diff.rs` 差分保证）。命名对照：Rust
`Backend::PerPattern` = Go 上游 `stdlibBackend`（Tier 4，逐条匹配 / 无预过滤）。

## `.rehs` 镜像与磁盘缓存

镜像是版本化（当前 v4）、CRC 校验、deflate 压缩（纯 Rust flate2 miniz_oxide 后端 +
crc32fast）的编译产物容器，保存后端机器态 + 规则原文；字节布局见
[IMAGE_FORMAT.md](IMAGE_FORMAT.md)：

```rust
// 导出（mvs / engine；per_pattern 无机器态，报 Error::ImageUnsupported）。
let image: Vec<u8> = group.marshal_image()?;
// 从内存镜像加载，跳过纯 Rust 分析，命中集合与全新 build 相同。
let group = Group::load_image(&image)?;
// 磁盘缓存：按编译身份哈希键控；未命中则编译并原子写入，损坏条目回退重编译。
let group = Group::load_or_compile(
  std::path::Path::new(".cache"),
  ["admin", "token=\\w+"],
  Options::new(),
)?;
```

校验全部显式报 `Error`、不 panic：magic/版本/backend 不符 → `ImageIncompatible`；
损坏 → `ImageCorrupt`；缓存 I/O 错误 → `ImageIo`。镜像不序列化共享 `regex` 匹配器
（无稳定序列化 API），加载时按规则原文重建。

可运行示例（`cargo run --example <name>`）：

- `examples/example.rs` — 上面的 build/find 用法；
- `examples/embedded.rs` — `include_bytes!` 嵌入 `.rehs` 镜像启动即扫；
- `examples/rehs-image/` — 镜像 CLI（argh）：

```sh
# 由 JSON 规则数组生成镜像（--check 校验已提交镜像与当前编译器一致）
cargo run --example rehs-image -- build --patterns rules.json --out rules.rehs \
  [--backend mvs|engine] [--case-insensitive] [--dot-all] [--multiline] \
  [--existence-only] [--min-literal-len N] [--check]
# 用镜像扫描输入（缺省读 stdin）
cargo run --example rehs-image -- scan --image rules.rehs [--input file] [--matched | --any]
```

## 语义

- 匹配语义跟 RE2：leftmost、无回溯；命中偏移为输入字节偏移，半开 `[from, to)`，
  与 Go 上游一致。
- 存在性模式（`existence_only`）哨兵语义：命中只报 pattern，`from`/`to` 为 `None`，
  `Match::value()` 返回空串；与 Go 上游 `From`/`To == -1`、`Value: ""` 对应。
- unicode 类差异：Go 上游用 `regexp.FindAllIndex([]byte)` 校验，其 `\w`/`\d`/`\s`/`\b`
  是 ASCII 类；Rust `regex` 字符串引擎仅在非 ASCII 文本上与 Go oracle 有此类差异
  （`\w+` 扫 `"café"`：这里得 `café`，Go 得 `caf`），纯 ASCII 输入与 `.`/区间/
  字面量/大小写折叠逐字节一致。单一 Rust 引擎无法复现 Go 的混合行为，差异已知并
  固定（`tests/tests.rs::document_unicode_class_divergence`）。

## 性能

主口径 `match_any`（早停存在性）对 Go 上游同规则集（MITM 81 条 / GetRequest 4265
条，取两侧可编译交集）全档反超；密集大规则集 `located` 四档反超或持平；合成规模
`located` N≥300 硬指标闭合。数据、口径与复现命令（`cargo bench --bench go_compare
--profile test` 等）见 [RUNTIME_PERFORMANCE.md](RUNTIME_PERFORMANCE.md)。

## 工程

workspace 布局：

```text
src/ src/image/             公共 API（Group / Options / Match / 错误）与 .rehs 镜像 + 磁盘缓存
crates/minirehs-{per-pattern,mvs,engine}/   三个后端
tests/ benches/ examples/   集成测试与差分基线 / criterion 基准 / 可运行示例
```

差分测试（双 oracle）：内部以 per_pattern 后端（逐条 `regex`）为 oracle，
`tests/mvs_diff.rs`、`tests/engine_diff.rs` 断言三后端逐字段一致（命中集合、去重
顺序、计数、`match_any`、流式 `scan`，存在性与精确偏移两模式都覆盖）；外部以 Go
上游为 oracle，`tests/gooracle.rs` 固定 12 组期望命中集合（期望数据由本地 Go 工具
链生成，不属于 `cargo test`），`tests/godiff.rs` 对公共 81 规则 x 全量 MITM 语料
1332 条记录与 Go stdlib（RE2）导出比对：合法 UTF-8 记录逐字节一致，非法 UTF-8
记录除规则 26/70（已知引擎语义差异）外逐字节一致；语料读取 Go 上游 checkout，
缺失时跳过。

质量红线：单 `.rs` 文件 ≤300 行、按域职责拆分；生产代码禁用 `expect()`/`unwrap()`/
`panic!`；禁止 FFI（不新增 `extern "C"`、不链接 C 库）。本地检查：

```sh
cargo build --workspace
cargo test --workspace
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo fmt --all --check
```

## License 与致谢

见 `LICENSE`。致谢：

[minirehs](https://github.com/yaklang/minirehs)（Go 实现，API 语义与
compile-then-scan 模型对标对象）、[Hyperscan](https://github.com/intel/hyperscan)
（compile-then-scan 模型）、[regex](https://crates.io/crates/regex)（RE2 兼容匹配
引擎）。
