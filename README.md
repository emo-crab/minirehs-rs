# minirehs-rs

minirehs-rs 是 [minirehs](https://github.com/yaklang/minirehs)（Go + C99 SIMD
多正则批量匹配引擎）的纯 Rust 重写，实现 Hyperscan 风格 "统一编译, 一次扫描"
（compile then scan）模型：

- 几百上千条正则统一编译一次，得到不可变的 group（一个数据库）；
- 一条输入只扫描一次，报告哪些 pattern 命中（命中集合与逐条匹配逐字节一致）；
- 命中定位靠预过滤：有必需字面量的规则只在字面量出现的位置验证，避免
  O(N_patterns x N_bytes) 的逐条全量匹配开销。

无 cgo、不链接 C 库、不引入外部 SIMD 内核，纯 Rust 实现（`regex` crate
负责最终命中判定，RE2 语义）。

## 后端

| 后端 | 默认 | 镜像 | 策略 |
|---|---|---|---|
| `mvs` | 是 | 支持 | Aho-Corasick 字面量预过滤 + 共享 `regex` 匹配器邻域窗口验证；无候选规则不验证 |
| `engine` | 否 | 支持 | Teddy 风格位并行多字面量预过滤 + 邻域窗口验证（标量 Aho-Corasick 兜底） |
| `per_pattern` | 否 | 不支持 | 逐条 `regex` 全量扫描；差分测试 oracle 与逐条基线 |

三后端共享同一条 `regex` 命中上报路径，任意规则集/任意输入下命中集合逐字节
一致（`tests/mvs_diff.rs`、`tests/engine_diff.rs` 差分保证）。
`Options::with_backend(Backend::Mvs | Engine | PerPattern)` 选择，默认 `mvs`。

命名对照：Rust `Backend::PerPattern`（crate `minirehs-per-pattern`）=
Go 上游 `stdlibBackend`（Tier 4，逐条匹配 / 无预过滤）。

## 快速开始

```rust
use minirehs::{Group, Options};

// 编译一次……
let group = Group::build(
  ["admin", "token=\\w+", "(?i)password"],
  Options::new(),
)?;

// ……反复扫描。
let data = "user admin token=abc123 sees Password=xyz";
group.match_any(data);        // 存在性判断，首个命中即停
for m in group.find(data) {   // 全部命中，带字节偏移 [from, to)
  println!("{} at {:?}: {:?}", m.pattern_str(&group), m.from, m.value(data));
}
group.matched_indexes(data);  // 去重后的命中 pattern 下标
group.matched_patterns(data); // 去重后的命中 pattern 表达式
group.count(data);            // 命中总数（每条 pattern 的每次命中都计）
group.scan(data, |m| true);   // 流式命中，handler 返回 false 即停

// 一次性检查（临时编译 + 扫描 + 丢弃）。
minirehs::match_any(["\\bfoo\\b", "bar"], "a foo b")?;
```

`Options` 为 builder 风格，全部可选，默认与 Go 上游一致：

- `case_insensitive(bool)` — 等价于给每条 pattern 加 `(?i)` 前缀
- `dot_all(bool)` — `.` 匹配换行，等价 `(?s)`
- `multiline(bool)` — `^`/`$` 匹配行边界，等价 `(?m)`
- `existence_only(bool)` — 只报命中不报偏移（`from`/`to` 为 `None`，
  对应 Go 上游的 `From`/`To == -1` 哨兵；存在性模式下 mvs 跳过偏移构造）
- `with_min_literal_len(usize)` — 预过滤字面量最小长度（只影响预过滤精度，
  per_pattern 忽略）
- `with_backend(Backend)` — 选择后端，默认 `mvs`

可运行示例（`cargo run --example <name>`）：

- `examples/example.rs` — 上面的 build/find 用法；
- `examples/embedded.rs` — `include_bytes!` 嵌入 `.rehs` 镜像启动即扫；
- `examples/rehs-image/` — 镜像 CLI（argh），用法：

```sh
# 由 JSON 规则数组生成镜像；--check 校验已提交镜像与当前编译器一致
cargo run --example rehs-image -- build \
  --patterns rules.json --out rules.rehs \
  [--backend mvs|engine] [--case-insensitive] [--dot-all] [--multiline] \
  [--existence-only] [--min-literal-len N] [--check]

# 用镜像扫描输入（缺省读 stdin）；--matched 只打下标，--any 只判存在
cargo run --example rehs-image -- scan --image rules.rehs [--input file] [--matched | --any]
```

### `.rehs` 镜像与磁盘缓存

镜像是版本化、CRC 校验、deflate 压缩（纯 Rust flate2 miniz 后端 +
crc32fast）的编译产物容器，保存后端机器态 + 规则原文；字节布局见
[IMAGE_FORMAT.md](IMAGE_FORMAT.md)：

```rust
// 导出（mvs / engine；per_pattern 无机器态，报 Error::ImageUnsupported）。
let image: Vec<u8> = group.marshal_image()?;

// 从内存镜像加载，跳过纯 Rust 分析（字面量/锚定/窗口提取），
// 命中集合与全新 build 相同。
let group = Group::load_image(&image)?;

// 磁盘缓存：按编译身份哈希键控；未命中则编译并原子写入，
// 损坏条目自动回退重编译并替换。
let group = Group::load_or_compile(
  std::path::Path::new(".cache"),
  ["admin", "token=\\w+"],
  Options::new(),
)?;
```

校验全部显式报 `Error`、不 panic：magic/版本/backend 不符 →
`ImageIncompatible`；CRC/长度/机器块损坏 → `ImageCorrupt`；缓存 I/O 错误 →
`ImageIo`。换过格式或后端/版本的旧镜像一律明确拒绝。镜像**不**序列化共享
`regex` 匹配器（该 crate 无稳定的自动机序列化 API），加载时按规则原文重建；
由此决定的编译/加载耗时与成本地板分析见
[RUNTIME_PERFORMANCE.md](RUNTIME_PERFORMANCE.md)。

## 性能

数据均为 `--profile test`（opt-level 3 / lto thin，criterion 100 采样，单机）
实采，复现命令见各文档节末；release 档（opt-level=z / lto）数据另行采集。

扫描吞吐（M1 规则集 25 条，~358KB 负载，`benches/throughput.rs`）：

| 操作 | mvs（默认） | per_pattern（oracle） | engine |
|---|---|---|---|
| `match_any`（存在性） | 1.15 ms | 0.76 ms | 1.77 ms |
| `find`（精确偏移） | 102.9 ms | 87.5 ms | 102.3 ms |

engine 的相对加速在多字面量 + 有界宽度负载（预过滤定位候选、邻域窗口把验证
收窄到命中点附近），如 WAF 字面量密集负载（300 条字面量规则，~312KB）：
engine `find` 2.6 ms / `match_any` 2.4 ms，低于 per_pattern 的 4.8 ms / 3.8 ms。
M1 负载含大量 always-on 规则（`\w+`、`a+` 等无必需字面量），三后端对它们都
走共享匹配器，故不是 engine 的甜点——详见 [RUNTIME.md](RUNTIME.md)。

编译镜像 / 磁盘缓存（83 条 WAF 规则集，`benches/compile_store.rs`，M7 后
并行编译 + 无 NFA 镜像）：`compile` 3.27 ms、`load_image` 3.01 ms、
`cache_hit` 3.01 ms（mvs，镜像 1190 B）；`load_image` 相对 `compile` 约降
8%，下降幅度受共享 `regex` 匹配器重建的成本地板限制（M4 时代含 NFA 时
mvs 为 `compile` 5.22 ms / 镜像 8961 B），分析见
[RUNTIME_PERFORMANCE.md](RUNTIME_PERFORMANCE.md)。

逐条正则基线对比（`benches/per_pattern_baseline.rs`）：同一规则集同一输入，
`regex::Regex` 逐条预编译（编译不计入扫描计时）后逐条扫描，无预过滤，纯
O(N_patterns x N_bytes)；主口径 `is_match`（存在性）、次口径 `find`（精确
偏移），对比 mvs / engine / per_pattern 批量路径。83 条 WAF 规则集（与 M4 同
源）与 339 条合成 WAF 规则集两档规模、~359KB 与 ~1.03MB 两档负载，
`--profile test` 实采（2026-12-09）：

- 存在性（主口径）：mvs 1.96x / 1.90x（83 条）、**4.18x / 4.17x**
  （339 条，规则越多跳过越多、加速比越高）；engine 该负载收益弱
  （1.08-0.22x，非其设计甜点）；per_pattern 后端与裸基线同档（~0.97-0.99x），
  确认 group 框架无额外扫描开销；
- 精确偏移（次口径）：三后端与基线同档或更慢（0.44-0.81x）——精确命中
  经共享 `regex` 匹配器整段上报，预过滤不改变验证范围（成本地板，同 M4
  分析）。

完整数据表、规模曲线与解读见
[RUNTIME_PERFORMANCE.md](RUNTIME_PERFORMANCE.md) 的"逐条正则基线对比"节；
基线与 per_pattern 的命中集合差分测试见 `tests/baseline_diff.rs`。该节边界：
对比对象是"逐条 regex 扫描"，不是 Go 上游。

对比 Go 上游（`benches/go_compare.rs`，M7+M8+M9）：规则集、payload 与 Go
上游 benchmark 同源（MITM 81 条 / GetRequest 4265 条取两侧可编译交集，全量
语料 + Go 场景 payload），先过命中集合差分（`tests/godiff.rs`，Go stdlib
RE2 oracle）再进 bench。主口径 `match_any`（早停存在性）Rust mvs 两档
profile 均反超 Go mvs（test 3.95x，release 1.84x 量级），`exist` 与
`located` 同向反超；密集大规则集 GetRequest4265 的 located 四档全部反超或
持平 Go（test 档 HTTP912 2.93x、DenseHTTP16K 2.57x、Zero16K 1.13x、
Sparse16K 在 Go 噪声区间内）。M8 把可路由模式（含字符类、宽度有界、非
大小写折叠字面量）的验证改为自研位并行 NFA 全匹配枚举（镜像 v4），对两个
回归防护档是结构 no-op（零回归）。M9 交付自研 Teddy 风格 SIMD 多字面量
预过滤内核（`std::arch` SSSE3/AVX2 + 运行期 cpuid + 标量孪生兜底，
feature `simd` 默认开），与 aho-corasick 长短分池（长池平均字面量长 > 32B
的规则集自动整体回退 AC）：合成规模 located N≥300 硬指标闭合（test 档
同会话 A/B Rust 224–345 MB/s ≥ Go 222–236 MB/s，1.46×/1.22×/1.01×，
M8 档为 0.29–0.35×），既有反超档零回归。完整表、成本分解与结论见
[RUNTIME_PERFORMANCE.md](RUNTIME_PERFORMANCE.md) 的"对比 Go 上游"节。

复现：

```sh
cargo bench --bench throughput --profile test          # 三后端扫描吞吐
cargo bench --bench compile_store --profile test       # 镜像编译/加载/缓存
cargo bench --bench per_pattern_baseline --profile test # 逐条正则基线对比
cargo bench --bench go_compare --profile test          # 对比 Go 上游（M7）
```

## 语义

- 匹配语义跟 RE2：leftmost、无回溯；命中偏移为输入字节偏移，半开
  `[from, to)`，与 Go 上游一致。
- 存在性模式（`existence_only`）哨兵语义：命中只报 pattern，`from`/`to`
  为 `None`，`Match::value()` 返回空串；与 Go 上游 `From`/`To == -1`、
  `Value: ""` 对应。
- unicode 类差异：Go 上游用 `regexp.FindAllIndex([]byte)` 校验，其
  `\w`/`\d`/`\s`/`\b` 是 ASCII 类、`.` 与否定类是 rune 感知（字节偏移）。
  Rust `regex` 字符串引擎在纯 ASCII 输入以及 `.`/区间/字面量/大小写折叠上
  与 Go oracle 逐字节一致，**仅**在非 ASCII 文本上 `\w`/`\d`/`\s`/`\b` 的
  Unicode 与 ASCII 成员资格有差异（如 `\w+` 扫 `"café"`：这里得 `café`，
  Go 得 `caf`）。单一 Rust 引擎模式无法复现 Go 的混合行为，该差异为已知
  并固定（`tests/tests.rs::document_unicode_class_divergence`）；M1 差分
  语料为 ASCII，不受影响。

## 工程

布局（workspace）：

```text
src/                        公共 API：Group、Options、Match、错误
src/image/                  .rehs 镜像：format（头/压缩/CRC）+ 磁盘缓存
crates/minirehs-per-pattern/     per_pattern 后端（regex crate，逐条）
crates/minirehs-mvs/        mvs 后端（Aho-Corasick 字面量预过滤 + 共享匹配器窗口验证）
crates/minirehs-engine/     engine 后端（Teddy 预过滤 + 邻域窗口）
tests/                      集成测试与差分基线
benches/                    criterion 基准
examples/                   可运行示例（example / embedded / rehs-image CLI）
```

差分测试（双 oracle）：

- 内部：per_pattern 后端（逐条 `regex`）作 oracle，`tests/mvs_diff.rs`、
  `tests/engine_diff.rs` 断言三后端逐字段一致（命中集合、去重顺序、计数、
  `match_any`、流式 `scan`），`existence_only` 与精确偏移两种模式都覆盖；
- 外部：Go 上游（yaklang/minirehs，stdlib 后端）同输入期望输出，
  `tests/gooracle.rs` + `tests/gooracle_data.rs` 固定 12 组期望命中集合
  （大小写折叠、锚定、交替、重复、空匹配、unicode、存在性语义）；期望数据
  由本地 Go 工具链 + 上游 checkout 生成，不属于 `cargo test`。
- 外部（全量语料，M7）：`tests/godiff.rs` 对公共 81 规则 × 全量 MITM 语料
  1332 条记录与 Go stdlib（RE2）导出比对：合法 UTF-8 记录 81 条规则逐字节
  一致；非法 UTF-8 记录除规则 26/70（RE2 与 `regex` 的引擎语义差异，已
  文档化）外逐字节一致。语料读取 Go 上游 checkout，缺失时跳过。

质量红线：单 `.rs` 文件（src/crates 内）≤300 行，按域职责拆分；
lib.rs/mod.rs 只做模块装配；公共 trait 带 rustdoc；生产代码禁用
`expect()`/`unwrap()`/`panic!`（Result/Option 显式处理）；禁用显式
`drop()`（资源靠作用域释放）；禁止 FFI（不新增 `extern "C"`、不链接 C 库）；
PCRE 兼容能力如需要走 fancy-regex（feature gate 兜底）。本地检查：

```sh
cargo build --workspace
cargo test --workspace      # 单测 + 差分 + 镜像往返/缓存
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo fmt --all --check
```

## License

MIT，见 `LICENSE`。

## 致谢

- [minirehs](https://github.com/yaklang/minirehs) — Go 实现，本项目的 API 语义与 compile-then-scan 模型对标对象；
- [Hyperscan](https://github.com/intel/hyperscan) — compile-then-scan 模型；
- [regex](https://crates.io/crates/regex) — RE2 兼容匹配引擎。
