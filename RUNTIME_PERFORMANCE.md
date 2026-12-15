# 运行期性能

数据来自 `benches/`（criterion）：Go 对比主表 20 采样（`--profile test` /
`--profile release` 两档），编译镜像与逐条基线 100 采样（`--profile test`）。采集
机器 8 核，rustc 限 4 并发（`.cargo` 与 `~/.cargo` 同限）；Go 侧 go1.27.1、
`CGO_ENABLED=1`（C99 SIMD 内核参与），每档取 10 次中位；Rust 侧 rustc 1.98.1，
`regex 1.13.2` / `aho-corasick 1.1.5`，取 criterion 中位。

## 对比 Go 上游（主表）

规则集与 payload 与 Go 上游 benchmark 同源，不偷口径：MITM 81 条（89 条中 Go RE2
可编译 84、Rust `regex` 可编译其中 81）x 全量 MITM 语料（1332 条记录，5,247,590
字节，含 128 条非法 UTF-8 记录，走 `&[u8]` 字节入口）；GetRequest 4265 条（4941
条中 Go 可编译 4321、Rust 可编译其中 4265）x Go `RuntimeScenarios` 四档 payload
（HTTP912 / Sparse16K / DenseHTTP16K / Zero16K，字节精确同源）；合成规模 N
50–1000 条（Go driver 固定种子 seed 42 导出，与 Go `BenchmarkSyntheticScale`
输入字节一致）。命中集合先过差分（`tests/godiff.rs`，Go stdlib RE2 oracle）再进
bench。语义档：`match_any`（早停存在性，主口径）、`exist`（存在性全报）、
`located`（精确偏移，次口径）。

### MITM 81 规则 x 全量语料（5,247,590 B），mvs vs mvs

`--profile test`（中位）：

| 语义档 | Go mvs (MB/s) | Rust mvs (MB/s) | 加速比 |
|---|---|---|---|
| `match_any`（主口径） | 22.92 | **55.43** | **2.43x** |
| `exist` | 14.07 | **22.46** | **1.61x** |
| `located` | 3.65 | **20.36** | **5.58x** |

`--profile release`（opt-level=z / lto，同轮 Go 侧复采）：

| 语义档 | Go mvs (MB/s) | Rust mvs (MB/s) | 加速比 |
|---|---|---|---|
| `match_any` | 22.92 | **42.54** | **1.86x** |
| `exist` | 14.07 | **19.87** | **1.41x** |
| `located` | 3.65 | **17.06** | **4.67x** |

同规则集其余后端（`--profile test`，MB/s）：

| 后端 | `match_any` | `exist` | `located` |
|---|---|---|---|
| Go mvs（默认） | 22.92 | 14.07 | 3.65 |
| Rust mvs（默认） | 55.43 | 22.46 | 20.36 |
| Go engine | — | 0.21 | 0.21 |
| Rust engine | 17.04 | 10.51 | 11.37 |
| Go stdlib（逐条 RE2） | — | 0.12 | 0.12 |
| Rust per_pattern（逐条 `regex`） | 17.04 | 17.47 | 15.67 |

Go 的 engine / stdlib 在本语料上是 ~0.1–0.2 MB/s 的退化档，不构成主口径竞争；
主竞争始终是 mvs 对 mvs。

### GetRequest 4265 规则，`located`（Go 侧多次运行区间）

`--profile test`：

| payload | 字节 | Go mvs (MB/s) | Rust mvs (MB/s) | 加速比 |
|---|---|---|---|---|
| HTTP912 | 912 | 3.91–4.15 | **11.21** | **2.70–2.87x** |
| Sparse16K | 16423 | 135–228 | **204.65** | **0.90–1.52x**（Go 噪声区间内） |
| DenseHTTP16K | 17408 | 3.12–3.20 | **7.96** | **2.49–2.55x** |
| Zero16K | 16384 | 15.49–19.70 | **21.70** | **1.10–1.40x** |
| Sparse16K `match_any`（早停） | 16423 | 207–228 | **201.57** | **0.88–0.97x** |

`--profile release`（Go 侧复采区间与 test 同轮；Rust 侧为 release 档复测）：

| payload | Go mvs (MB/s) | Rust mvs (MB/s) | 加速比 |
|---|---|---|---|
| HTTP912 | 3.91–4.15 | **6.12** | **1.47–1.57x** |
| Sparse16K `located` | 135–228 | **86.80** | **0.38–0.64x** |
| DenseHTTP16K | 3.12–3.20 | **4.34** | **1.36–1.39x** |
| Zero16K | 15.49–19.70 | **15.26** | **0.77–0.99x** |
| Sparse16K `match_any`（早停） | 207–228 | **87.63** | **0.38–0.42x** |

release 档（opt-level=z 体积优化）在小记录微基准上绝对延迟较 test 档劣化
1.4–2.4x，是模板 release profile 的已知代价，不是调度回归。

### 合成规模（Go `BenchmarkSyntheticScale` 同输入，`located`，`--profile test`）

规则均为 `tok%05dz[0-9a-f]{4,8}`，已窗口化；1 MB 语料（256 x 4KB 记录）：

| N | Go mvs (MB/s) | Rust mvs (MB/s) | 加速比 |
|---|---|---|---|
| 50 | — | 548.3 | — |
| 100 | — | 461.1 | — |
| 300 | 235.72 | 367.6 | **1.56x** |
| 500 | 228.54 | 347.0 | **1.52x** |
| 1000 | 222.17 | 286.8 | **1.29x** |

N≥300 的硬指标（Rust ≥ Go，test 档）闭合；N50/N100 的 Go 侧数字因本机 Go 会话
间波动（208–309 MB/s）不列入主表。

### 编译时间（`Group::build` 全量，中位）

| 规则集 | Go mvs | Rust mvs（并行前，test） | Rust mvs（test） | Rust mvs（release） |
|---|---|---|---|---|
| MITM 81 | ~17–21 ms | 91.2 ms | **62.8 ms** | 58.9 ms |
| GetRequest 4265 | ~495–540 ms | 2003 ms | **1073 ms** | 1163 ms |

逐条 `regex` 匹配器构造已线程池并行（上限 4，与编译资源约定一致），是大规则集
编译成本的大头。Rust 编译仍慢于 Go：Go 把 DFA/自动机整体编译进 C blob 可复用，
本纯 Rust 实现按规则原文重建 `regex` 匹配器（成本地板见下节）。编译是准备阶段，
不影响扫描吞吐主口径。

## 编译镜像 / 磁盘缓存

`benches/compile_store.rs`：83 条 WAF 风格规则集，`compile`（全新编译）、
`load_image`（内存镜像加载）、`cache_hit`（磁盘缓存命中，含文件读 + 头部+CRC
廉价校验 + 加载）：

| 操作 | mvs | engine |
|---|---|---|
| 镜像大小 | 1407 B（~17 B/规则） | 1173 B（~14 B/规则） |
| `compile` | 3.55 ms | 3.53 ms |
| `load_image` | 3.31 ms | 3.20 ms |
| `cache_hit` | 4.18 ms | 3.41 ms |

`load_image` 相对 `compile` 只降 ~7%：镜像省掉的是"匹配器之上"的分析（字面量/
锚定/窗口提取），剩下的 `regex` 匹配器重建是两条路径共同的成本地板，镜像跨不过
去（`regex` crate 无可序列化 API；Go 上游可把自动机整体存进可序列化 C blob，这是
两侧的结构差异点）。磁盘缓存命中路径额外付出文件读 + 廉价校验（刻意只做头部+CRC、
不解压，以便快速判定候选条目是否值得加载）。

镜像的主要价值在于正确性/可运维性保证：版本化格式、旧镜像清晰拒绝、身份哈希键控、
原子写入、损坏自动回退重编译；编译加速是附带收益，幅度取决于规则集复杂度。

## 逐条正则基线对比

`benches/per_pattern_baseline.rs`：同一规则集、同一输入下，逐条 `regex::Regex`
预编译一次（编译不计入扫描计时）后逐条扫描，无预过滤，纯 `O(N_patterns x
N_bytes)`。主口径 `baseline_is_match`（存在性）、次口径 `baseline_find`（每条一次
非重叠全匹配循环，携带精确命中上报成本）。批量路径取 mvs / engine / per_pattern
三后端；per_pattern 后端保留为套件内对照，用于区分"group 框架开销"与"预过滤收益"。
规则集 `WAF_83`（83 条）与 `WAF_LARGE`（339 条），负载 ~359KB 与 ~1.03MB。
`--profile test`，100 采样（加速比 = 基线 time / 路径 time）：

`WAF_83`，~359KB：

| 路径 | time (ms) | MB/s | vs baseline_is_match |
|---|---|---|---|
| baseline_is_match（主口径） | 2.320 | 149.8 | 1.00x |
| mvs_match_any | 1.286 | 270.9 | **1.80x** |
| engine_match_any | 11.998 | 29.1 | 0.19x |
| per_pattern_match_any | 2.348 | 148.5 | 0.99x |
| baseline_find（次口径） | 60.279 | 5.8 | 0.04x |
| mvs_find | 96.593 | 3.6 | 0.02x |
| engine_find | 112.240 | 3.1 | 0.02x |
| per_pattern_find | 73.774 | 4.7 | 0.03x |

`WAF_LARGE`（339 条），~359KB：

| 路径 | time (ms) | MB/s | vs baseline_is_match |
|---|---|---|---|
| baseline_is_match（主口径） | 12.650 | 27.7 | 1.00x |
| mvs_match_any | 2.467 | 142.2 | **5.13x** |
| engine_match_any | 9.758 | 36.0 | 1.30x |
| per_pattern_match_any | 13.400 | 26.2 | 0.94x |
| baseline_find（次口径） | 106.130 | 3.3 | 0.12x |
| mvs_find | 101.210 | 3.5 | 0.12x |
| engine_find | 103.560 | 3.4 | 0.12x |
| per_pattern_find | 91.302 | 3.8 | 0.14x |

~1.03MB 档（两规则集）：mvs_match_any 3.61 ms / 7.09 ms（对基线 1.00x 分别
1.79x / 4.01x）；mvs_find 305.13 ms / 295.49 ms；engine_match_any 33.88 ms /
28.23 ms；per_pattern_match_any 7.70 ms / 39.52 ms。

解读：主口径收益 = 无候选规则的整段扫描被跳过，规则数越多、字面量覆盖率越高收益
越大（WAF_LARGE 上 mvs 5x+）；次口径（精确偏移）三后端与逐条基线同档或更慢——精确
命中经共享 `regex` 匹配器整段上报，预过滤只影响"是否验证"、不改变验证范围（成本
地板同上节）。对比对象是"逐条 regex 扫描"，不是 Go 上游。

## 正确性契约

- 三后端（mvs / engine / per_pattern）对同规则集/同输入命中集合逐字节一致：
  `tests/mvs_diff.rs`、`tests/engine_diff.rs` 三后端差分，`tests/baseline_diff.rs`
  基线差分（WAF_83 全 83 条逐字段一致）。
- 对 Go 上游 stdlib（RE2）oracle：`tests/godiff.rs` 公共 81 规则 x 全量 MITM 语料
  1332 条记录，合法 UTF-8 记录逐字节一致（0 分歧）；非法 UTF-8 记录除规则 26/70
  外逐字节一致。规则 26/70 在非法 UTF-8 上命中不同，是 RE2 与 Rust `regex` 的引擎
  语义差异（`.`/跨字节类在非法 UTF-8 上的解码行为），单列不断言相等。
- `tests/gooracle.rs` 固定 12 组 Go 上游期望命中集合（大小写折叠、锚定、交替、
  重复、空匹配、unicode、存在性语义），期望数据由本地 Go 工具链 + 上游 checkout
  生成，不属于 `cargo test`。
- 存在性模式（`existence_only`）哨兵语义：命中只报 pattern，`from`/`to` 为 `None`，
  对应 Go 上游 `From`/`To == -1`。

## 复现

```sh
# Go 侧基线（只读运行上游；driver 在 /tmp/m7driver，不进本仓库）
cd /tmp/m7driver
GOPROXY=off GOFLAGS=-mod=mod CGO_ENABLED=1 go build -o m7driver .
CGO_ENABLED=1 ./m7driver fair 10        # MITM81 mvs 三档 + engine/stdlib 附档
CGO_ENABLED=1 ./m7driver grbench 6      # GetRequest4265 四档 + match_any
CGO_ENABLED=1 ./m7driver compile81      # MITM81 编译时间
CGO_ENABLED=1 ./m7driver diff           # 差分（导出 mvs/stdlib 命中）

# Rust 侧（同规则集、同 payload）
cargo bench --bench go_compare --profile test
cargo bench --bench go_compare --profile release
cargo test --test godiff                 # 命中集合差分（Go stdlib oracle）

# 编译镜像 / 逐条基线 / 三后端吞吐
cargo bench --bench compile_store --profile test
cargo bench --bench per_pattern_baseline --profile test
cargo bench --bench throughput --profile test
```

## 结论

- 主口径 `match_any` 两档 profile 均反超 Go 上游 mvs（test 2.42x、release
  1.86x）；`exist` 与 `located`（MITM81）同向反超。
- 未偷口径：规则集取两侧可编译交集、payload 全量同源、三档语义全采、两档 profile
  全记录、命中集合先过差分再进 bench。
- 已知边界：GetRequest 密集大规则集 `located` 四档 test 档全部反超或落在 Go 噪声
  区间内；release 档零散单 16KB 档（Zero16K、Sparse16K）受 opt-level=z 小记录劣化
  影响。合成规模 N≥300 `located` 硬指标已由 Teddy 风格 SIMD 预过滤内核闭合
  （test 档 1.29–1.56x）。
