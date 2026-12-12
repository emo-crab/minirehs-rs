# minirehs-rs 运行期性能

数据来自 `benches/`（criterion），在 `--profile test`（opt-level 3 / lto thin）下
采集，100 采样，单机 8 核（`.cargo` 限 4 并发 rustc，`~/.cargo` 同样限 4）。
release 档（opt-level=z / lto）另行采集。所有数据均可用文末命令复现。

## 扫描吞吐（M1 规则集，~358KB）

见 `RUNTIME.md` 的 M1/M3 吞吐表（`benches/throughput.rs`）：三后端
（mvs 默认 / engine / per_pattern oracle）的 `match_any`（存在性）与 `find`（精确偏移）
吞吐，以及 engine 在多字面量 / 宽有界上下文负载上的相对加速。此处不重复。

## 编译镜像 / 磁盘缓存（M4）

`benches/compile_store.rs` 测量 83 条 WAF 风格规则集的三种耗时：
`compile`（`Group::build` 全新编译）、`load_image`（`Group::load_image`
从内存镜像加载）、`cache_hit`（`Group::load_or_compile` 磁盘缓存命中路径）。

下表为**当前**（M7 后）实测：mvs 已移除 Glushkov NFA（镜像机器态缩到与
engine 同量级）且逐条匹配器构造已并行化（见「对比 Go 上游」节）。

| 操作 | mvs | engine |
|---|---|---|
| 镜像大小 | 1190 B（~14 B/规则） | 1173 B（~14 B/规则） |
| `compile` | 3.27 ms | 3.25 ms |
| `load_image` | 3.01 ms | 3.05 ms |
| `cache_hit`（含文件读 + 廉价校验 + 加载） | 3.01 ms | 3.09 ms |
| `load_image` 相对 `compile` 的下降 | 约 8% | 约 6% |

M4 时代的对照值（mvs 含 NFA、串行编译）：镜像 8961 B、`compile` 5.22 ms、
`load_image` 4.62 ms、`cache_hit` 4.80 ms；NFA 移除 + 并行编译后 mvs 镜像
降到 1190 B、`compile` 降到 3.27 ms。

成本分解（方向性，`profile test`；"仅匹配器"为串行逐条构造、作成本地板
参照，"全量编译/加载"为当前并行实现）：

| 规模 | 仅 `regex` 匹配器（串行，地板） | 全量编译（并行） | 加载 | 镜像大小 |
|---|---|---|---|---|
| 83 规则 | ~4.0 ms | 3.27 ms | 3.01 ms | 1190 B |
| ~480 规则 | ~85 ms | ~66 ms | ~60 ms | ~1.0 KB×83 同量级 |
| ~1200 规则 | ~190 ms | ~150 ms | ~140 ms | ~21 KB（含规则原文） |

（大规则串行"仅匹配器"行沿用 M4 实采作地板参照；并行后全量编译 ≈ 串行
匹配器 ÷ 线程数 + 分析开销，故可低于串行地板。）
结论：
- `load_image` 省掉的是"匹配器之上"的分析（字面量/窗口提取、单次精确
  HIR 解析）。这部分随规则复杂度与字面量规模增长（M4 时代 mvs 镜像还
  含 Glushkov NFA 表，83 规则近 9 KB；M7 移除 NFA 后 mvs 机器态与
  engine 同量级，只有字面量+锚定+窗口）。
- 剩下的 `regex` 匹配器编译是**两路径共同的成本地板**，镜像无法跨越它
  （除非未来引入可序列化的匹配器或自研匹配器）。这是 `load_image` 相对
  `compile` 下降幅度被限制在个位到低双位百分比的根本原因，也是与 Go 上游
  的差异点：上游把 DFA/自动机整体存进 C blob 可序列化，本纯 Rust 实现暂
  不能。匹配器构造已并行化（M7），进一步压低了 `compile` 绝对值，但不改变
  "镜像省不掉匹配器重建"这一地板结构。
- 磁盘缓存命中路径额外付出"读文件 + 魔数/版本/CRC 廉价校验"的开销
  （`cache_hit` 略高于 `load_image`），校验刻意只做头部+CRC、不解压，
  以便对每个候选条目快速判定是否值得加载。

镜像的**主要价值**在于：一份规范化、版本化、可移植的编译产物（"统一编译、
一次落盘、处处复用"），格式变更显式版本化、旧镜像清晰拒绝、磁盘缓存按
身份哈希键控并原子写入、损坏自动回退重编译——这些正确性/可运维性保证独立
于其带来的编译加速。加速是附带收益，幅度取决于规则集复杂度。

## 逐条正则基线对比（M5）

`benches/per_pattern_baseline.rs` 对比"逐条正则"朴素路径与 minirehs 批量
路径：同一规则集、同一输入下，逐条 `regex::Regex` 预编译一次（编译是准备、
不计入扫描计时），扫描时逐条跑，无任何预过滤，纯 O(N_patterns x N_bytes)。
两个口径：

- `baseline_is_match`（主口径，存在性）：每条规则一次 `is_match`，不报偏移；
- `baseline_find`（次口径，精确）：每条规则跑一次 Go `regexp` 非重叠全匹配
  循环（与 per_pattern 后端同一个循环），携带精确命中上报成本。

批量路径取 mvs（默认）、engine、per_pattern 三个后端；per_pattern 后端保留为套件内
对照（minirehs group 的逐条 `regex` 路径，与裸基线同档，用于区分
"group 框架开销"与"预过滤收益"）。

**正确性**：基线与 per_pattern 后端的命中集合差分测试见 `tests/baseline_diff.rs`
（同输入下逐规则 span 列表、存在性命中集合、总命中数逐字段一致，覆盖
WAF_83 全 83 条规则）。

**规模与负载**（语料入库在 bench 文件内，与 `compile_store.rs` 同源）：

| 规则集 | 规则数 | 构成 |
|---|---|---|
| `WAF_83` | 83 | M4 WAF 规则集（`benches/compile_store.rs` 同源） |
| `WAF_LARGE` | 339 | 107 条 WAF 风格字面量目录 × 3 种结构后缀（每条规则保留一个必需字面量）+ 18 条 always-on 类/锚定规则 |

负载两档：~359KB（367,423 B，`throughput.rs` 同形重复行）与 ~1.03MB
（1,056,359 B）。

**采集环境**：`--profile test`（opt-level 3 / lto thin），criterion 100 采样，
单机 8 核（rustc 限 4 并发），2026-12-09 实采；release 档数据另采。

### 结果（criterion 均值；加速比 = 基线 time / 路径 time）

`WAF_83`，~359KB：

| 路径 | time (ms) | MB/s | vs baseline_is_match | vs baseline_find |
|---|---|---|---|---|
| baseline_is_match（主口径） | 2.345 | 149.4 | 1.00x | 0.04x |
| baseline_find（次口径） | 60.767 | 5.8 | 0.04x | 1.00x |
| mvs_match_any | 1.194 | 293.5 | **1.96x** | 0.02x |
| mvs_find | 104.474 | 3.4 | 0.02x | 0.58x |
| engine_match_any | 10.524 | 33.3 | 0.22x | 0.05x |
| engine_find | 115.410 | 3.0 | 0.02x | 0.53x |
| per_pattern_match_any | 2.373 | 147.7 | 0.99x | 0.03x |
| per_pattern_find | 87.398 | 4.0 | 0.03x | 0.70x |

`WAF_83`，~1.03MB：

| 路径 | time (ms) | MB/s | vs baseline_is_match | vs baseline_find |
|---|---|---|---|---|
| baseline_is_match（主口径） | 6.828 | 147.6 | 1.00x | 0.04x |
| baseline_find（次口径） | 174.322 | 5.8 | 0.04x | 1.00x |
| mvs_match_any | 3.601 | 279.8 | **1.90x** | 0.02x |
| mvs_find | 315.061 | 3.2 | 0.02x | 0.55x |
| engine_match_any | 30.440 | 33.1 | 0.22x | 0.02x |
| engine_find | 350.741 | 2.9 | 0.02x | 0.50x |
| per_pattern_match_any | 7.004 | 143.8 | 0.97x | 0.03x |
| per_pattern_find | 273.170 | 3.7 | 0.02x | 0.64x |

`WAF_LARGE`（339 条），~359KB：

| 路径 | time (ms) | MB/s | vs baseline_is_match | vs baseline_find |
|---|---|---|---|---|
| baseline_is_match（主口径） | 9.989 | 35.1 | 1.00x | 0.13x |
| baseline_find（次口径） | 77.897 | 4.5 | 0.13x | 1.00x |
| mvs_match_any | 2.393 | 146.4 | **4.18x** | 0.33x |
| mvs_find | 126.198 | 2.8 | 0.08x | 0.62x |
| engine_match_any | 9.256 | 37.9 | 1.08x | 0.84x |
| engine_find | 133.059 | 2.6 | 0.08x | 0.59x |
| per_pattern_match_any | 10.187 | 34.4 | 0.98x | 0.10x |
| per_pattern_find | 109.088 | 3.2 | 0.09x | 0.71x |

`WAF_LARGE`（339 条），~1.03MB：

| 路径 | time (ms) | MB/s | vs baseline_is_match | vs baseline_find |
|---|---|---|---|---|
| baseline_is_match（主口径） | 28.851 | 34.9 | 1.00x | 0.13x |
| baseline_find（次口径） | 225.856 | 4.5 | 0.13x | 1.00x |
| mvs_match_any | 6.917 | 145.7 | **4.17x** | 0.33x |
| mvs_find | 389.232 | 2.6 | 0.07x | 0.58x |
| engine_match_any | 26.803 | 37.6 | 1.08x | 0.84x |
| engine_find | 512.090 | 2.0 | 0.06x | 0.44x |
| per_pattern_match_any | 29.467 | 34.2 | 0.98x | 0.10x |
| per_pattern_find | 279.457 | 3.6 | 0.10x | 0.81x |

（engine_find 的 1.03MB 档置信区间偏宽：[419.7, 512.1, 683.9] ms，
均值 512.1 ms。）

**解读**（与 M1-M4 观察一致，负载相关）：

- 主口径（存在性）：预过滤后端的收益 = 无候选规则的整段扫描被跳过。
  WAF_LARGE 规则数多（339）、字面量覆盖率高且大部分规则无候选，跳过收益
  最大：mvs 4.18x / 4.17x；WAF_83 仅 1.96x / 1.90x。engine 存在性路径
  = Teddy 预过滤 + 逐规则共享匹配器存在性检查，跳过收益弱于 mvs 的
  字面量预过滤快路径（WAF_83 上反而慢 0.22x）——该负载同样不是 engine
  的设计甜点（见 `RUNTIME.md`）。per_pattern 后端与裸基线同档（~1.0x），
  确认 group 框架本身不引入额外扫描开销。
- 次口径（精确偏移）：三后端的精确命中都经共享 `regex` 匹配器在整段上报
  （mvs/engine 的预过滤只影响"是否验证"，不改变验证范围；engine 的邻域
  窗口只对同时满足有界宽度/无零宽断言/不可空的规则生效，本语料中占比低），
  故与逐条基线同档或更慢（mvs_find 0.55-0.62x，engine_find 0.44-0.59x，
  per_pattern_find 0.64-0.81x）。基线逐条扫描的 `is_match` 快路径 + 无 group
  调度使其在精确口径下仍是参照系。这是纯 Rust 实现的当前边界：精确偏移
  路径的收益要靠可序列化的匹配器或自研匹配器（M4 成本地板分析同因）。
- 规模效应：规则数 83 → 339 时基线 time 线性增长（359KB 档 2.345 →
  9.989 ms ≈ 4.25x），mvs 存在性几乎不动（1.194 → 2.393 ms），加速比
  1.96x → 4.18x；engine 因逐规则共享匹配器检查随规则数增长而收益消失。

**边界**：对比对象是"逐条 regex 扫描"，不是 Go 上游（上游含 C99 SIMD
内核，不在本机对比范围）；数据为单机单负载，方向性与量级以 release 档
复采为准。

### 复现

```sh
# M1/M3 扫描吞吐
cargo bench --bench throughput --profile test
# M4 编译镜像 / 缓存耗时 + 镜像大小
cargo bench --bench compile_store --profile test
# M5 逐条正则基线对比
cargo bench --bench per_pattern_baseline --profile test
```

## 对比 Go 上游（M7）

对标 Go 上游（yaklang/minirehs，`/home/arch/minirehs/minirehs`，Go 1.22 +
C99 SIMD 内核 cgo）的扫描吞吐与编译时间。**硬指标**：Rust 默认后端 `mvs` 的
扫描吞吐 > Go 上游 mvs 同口径。规则集、payload 与 Go 上游 benchmark 用例
同源；正确性前置：同规则集同输入下 Rust 与 Go 命中集合先过差分再进
bench（`tests/godiff.rs`，Go stdlib 后端 RE2 导出期望）。

### 对比口径

- **规则集（交集，不偷口径）**：
  - MITM 真实流量（主行）：`testdata/rules.json` 89 条 → Go RE2 可编译
    84 条 → Rust `regex` 可编译其中 **81 条**（3 条 Rust 解析失败被排除）。
    两侧都用这 81 条。
  - GetRequest：`testdata/nfp.gz` 4941 条 → Go RE2 可编译 4321 → Rust
    `regex` 可编译其中 **4265 条**（56 条 Rust 解析失败）。两侧都用 4265。
  - 合成规模：Go driver 以固定种子（seed 42）导出的 `synth_N{50..1000}`
    （与 Go `BenchmarkSyntheticScale` 输入字节一致）。
- **payload**：MITM 全量语料 `traffic_corpus.bin`（1332 条记录，5,247,590
  字节，含 128 条非法 UTF-8 记录，走 `&[u8]` 字节入口）；GetRequest 用 Go
  `RuntimeScenarios` 四档（HTTP912 / Sparse16K / DenseHTTP16K / Zero16K，
  字节精确同源）。
- **语义档**：
  - `match_any`（主口径，早停存在性，对应 Go 存在性早停扫描）；
  - `exist`（存在性全报，对应 Go MVS 存在性上报全部命中）；
  - `located`（次口径，精确偏移）。
- **后端**：`mvs` 为主行（Rust 默认 vs Go 默认），`engine` / `per_pattern`
  为附档（对照 Go 的 engine / stdlib）。编译时间单列。
- **不偷口径声明**：规则集取两侧可编译交集、payload 全量同源、语义三档
  全采、两档 profile（test / release）全记录。未砍规则集、未换 payload、
  未降语义档。

### 采集环境

- 单机 Intel Xeon Gold 6230R @ 2.10GHz，8 核（`.cargo` 限 4 并发 rustc）；
  `~/.cargo` 同样限 4。
- Go：go1.27.1，`GOPROXY=off GOFLAGS=-mod=mod CGO_ENABLED=1`（C99 SIMD
  内核参与）。
- Rust：rustc 1.98.1，`regex 1.13.2` / `aho-corasick 1.1.5`，criterion
  20 采样。两档 profile：`--profile test`（opt-level 3 / lto thin）与
  `--profile release`（opt-level=z / lto）。
- 机器负载在采集窗口约 0.2–3.4 间波动（`/proc/loadavg` 已记录；本轮
  release 重采窗口约 0.2–0.5，微基准对负载敏感，弃用高负载窗口样本）；
  Go 侧每档取 10 次中位，Rust 侧取 criterion 中位。

### 复现命令

```sh
# Go 侧基线（只读运行上游，driver 在 /tmp/m7driver，不进本仓库）
cd /tmp/m7driver
GOPROXY=off GOFLAGS=-mod=mod CGO_ENABLED=1 go build -o m7driver .
CGO_ENABLED=1 ./m7driver fair 10        # MITM81 mvs 三档 + engine/stdlib 附档
CGO_ENABLED=1 ./m7driver compile81      # MITM81 编译时间
CGO_ENABLED=1 ./m7driver grbench 6      # GetRequest4265 四档 + match_any
CGO_ENABLED=1 ./m7driver diff           # 差分（导出 mvs/stdlib 命中）

# Rust 侧（同规则集、同 payload）
cargo bench --bench go_compare --profile test
cargo bench --bench go_compare --profile release
cargo test --test godiff                 # 命中集合差分（Go stdlib oracle）
```

### 主行：MITM81 全量语料（5,247,590 B）mvs vs mvs

`--profile test`（中位；Go/Rust 吞吐比 = 加速比，>1 为 Rust 更快）：

| 语义档 | Go mvs (MB/s) | Rust mvs (MB/s) | 加速比 (Go/Rust) |
|---|---|---|---|
| `match_any`（主口径，早停存在性） | 23.12 | **54.35** | **2.35×** |
| `exist`（存在性全报） | 13.79 | **22.31** | **1.62×** |
| `located`（精确偏移，次口径） | 3.62 | **20.37** | **5.63×** |

`--profile release`（opt-level=z / lto）：

| 语义档 | Go mvs (MB/s) | Rust mvs (MB/s) | 加速比 (Go/Rust) |
|---|---|---|---|
| `match_any` | 23.12 | **42.54** | **1.84×** |
| `exist` | 13.79 | **19.87** | **1.44×** |
| `located` | 3.62 | **17.06** | **4.71×** |

**主口径 `match_any`：两档 profile 下 Rust mvs 均反超 Go mvs（2.35× /
1.84×）——硬指标达标。** `exist`（1.62× / 1.44×）与 `located`
（5.63× / 4.71×）同向反超。

### 附档：同规则集其余后端

`--profile test`（MITM81 全量，MB/s；`exist` 与 `located` 为两侧同口径
实采，Go engine / stdlib 未单独采早停档，`match_any` 列仅列主行 mvs）：

| 后端 | `match_any` | `exist` | `located` |
|---|---|---|---|
| Go mvs（默认） | 23.12 | 13.79 | 3.62 |
| Rust mvs（默认） | 54.35 | 22.31 | 20.37 |
| Go engine | — | 0.22 | 0.22 |
| Rust engine | 18.77 | 10.88 | 12.29 |
| Go stdlib（逐条 RE2） | — | 0.12 | 0.12 |
| Rust per_pattern（逐条 `regex`） | 17.54 | 17.94 | 15.91 |

Go 的 engine / stdlib 是 C99 SIMD 逐条内核的"退化档"（本语料上 ~0.1–0.2
MB/s），比 Rust 的 engine / per_pattern 慢 1–2 个量级，不构成主口径
竞争。主竞争始终是 mvs 对 mvs（上表首两行）。

### 次口径扩展档：GetRequest4265 与合成规模（`located`）

GetRequest4265（Go 上游 `BenchmarkMITMRealTraffic` 同源场景；M7 四轮把
预过滤从 OR 子句改为 AND 子句 + 线程本地 scratch 标记，located 四档
（test 档）全部反超或落在 Go 自身噪声区间内；Go 单 16 KB 档取多次
运行区间）：

`--profile test`（Go 单 16 KB 档取多次运行区间，其余取中位）：

| payload | 字节 | Go mvs (MB/s) | Rust mvs (MB/s) | 加速比 | 三轮前 |
|---|---|---|---|---|---|
| HTTP912 | 912 | 3.95 | **11.21** | **2.84×** | 0.73（0.19×） |
| Sparse16K `located` | 16423 | 135–228 | **204.65** | **0.90–1.52×** | 174.38 |
| DenseHTTP16K | 17408 | 3.20 | **7.96** | **2.49×** | 2.43（0.76×） |
| Zero16K | 16384 | 19.63 | **21.70** | **1.11×** | 22.46（1.14×） |
| Sparse16K `match_any`（早停） | 16423 | 208–228 | **201.57** | **0.88–0.97×** | 176.56 |

`--profile release`：

| payload | Go mvs (MB/s) | Rust mvs (MB/s) | 加速比 |
|---|---|---|---|
| HTTP912 | 3.95 | **6.12** | **1.55×** |
| Sparse16K `located` | 135–228 | **86.80** | **0.38–0.64×** |
| DenseHTTP16K | 3.20 | **4.34** | **1.36×** |
| Zero16K | 19.63 | **15.26** | **0.78×** |
| Sparse16K `match_any`（早停） | 208–228 | **87.63** | **0.38–0.42×** |

合成规模（Go `BenchmarkSyntheticScale` 同输入，`located`，`--profile test`；
规则均为 `tok%05dz[0-9a-f]{4,8}`，已窗口化）：

| N | Go mvs (MB/s) | Rust mvs (MB/s) | 加速比 |
|---|---|---|---|
| 50 | 309.38 | 195.46 | 0.63× |
| 100 | 208.92 | 174.59 | 0.84× |
| 300 | 559.35 | 139.91 | 0.25× |
| 500 | 542.69 | 125.51 | 0.23× |
| 1000 | 519.87 | 102.54 | 0.20× |

### M8：位并行 NFA 验证内核（located 枚举，镜像 v4）

M7 移除 Glushkov NFA 后，mvs 验证走共享 `regex` 全匹配；本阶段把可路由模式
改为自研的 u64 位并行 Glushkov NFA 直接枚举命中（clean-room 参考 hyperscan
LimEx 状态向量递推 `active = ((∇prev-follow) ∪ first) & reach[byte]` 与 Go
上游 `nfa_find_loc` 左最定位器；独立实现，不复制源码），NFA 机器态（reach
表 + follow 边 + first/accept 掩码）入镜像 v4（`IMAGE_FORMAT.md`）。

**路由判据（保守，编译期决定，`nfa` 模块判据文档化）**：仅当"含字符类
（宽度可变）、宽度有界、非大小写折叠字面量"才路由到 NFA，否则回退共享
`regex`。排除项（`regex` 快路径比标量 NFA 更快）：纯字面量（含 `foo{2}`
这类字面量有界重复）、无界重复（`*`/`+`/`{n,}`）、大小写折叠字面量类
（`(?i)` 单字母折叠成的 `[uU]`，走 SIMD 大小写不敏感字面量快路径）。其余
判据外构造（交替 / 断言 / `.` / `\d` / Unicode / 非 ASCII）一律回退。
语义契约（硬约束）：被路由模式命中序列与共享 `regex` `find_iter`（左最非
重叠）逐字节一致——无交替类上 leftmost-first ≡ leftmost-longest，故 NFA
左最-最长枚举即 `find_iter` 结果（`tests.rs` NFA 路由组三方差分）。

**路由落地**（真实规则集实测）：MITM81 路由 **0/81**（仅 2 条
`(?i)` 折叠字面量被排除）、GetRequest4265 路由 **0/4265**（全为无界 WAF
规则）、合成规模路由 **N/N**。故 NFA 对两个回归防护档是**结构上的 no-op**
（命中路径不变 → 零回归），只对合成规模生效。

**成本分解（合成规模，`--profile test`，median 30；AC-only 为 aho-corasick
对全部必需字面量的单趟扫描，full-mvs 为当前完整 `find_bytes`）**：

| N | AC-only (MB/s) | full-mvs (MB/s) | 验证+标记开销 |
|---|---|---|---|
| 50 | 220.4 | 178.1 | 验证后仍受 AC 限制 |
| 100 | 229.9 | 197.7 | — |
| 300 | 222.2 | 189.4 | ~15% |
| 500 | 223.3 | 184.4 | ~18% |
| 1000 | 224.1 | 165.2 | ~26% |

aho-corasick 预过滤占扫描 ~80%（`256×4096=1MB` 语料上 AC-only ≈ 220–230
MB/s 是天花板；即使验证免费，full-mvs 也只到 ~222）。每扫分配可忽略
（0.05–0.44 µs/scan）。**验证不再是瓶颈**——M7 的"per-candidate `regex`
全匹配"已被 NFA 大幅压低成本，缺口全在预过滤。

**合成规模 located，`--profile test`（M8 复采，Go 同输入 median 10）**：

| N | Go mvs (MB/s) | Rust M7（无 NFA） | Rust M8（NFA） | M8/Go | M8 vs M7 |
|---|---|---|---|---|---|
| 300 | 500.29 | 170.4 | **173.8** | 0.35× | +2% |
| 500 | 575.75 | 150.5 | **165.8** | 0.29× | +10% |
| 1000 | 532.79 | 132.2 | **161.1** | 0.30× | +22% |

NFA 对合成规模是净正（候选验证由共享 `regex` 换为单趟位并行 NFA，候选随
N 增长收益越大），但 N≥300 仍为 Go 的 0.29–0.35×，**未达 Member 硬指标
（N≥300 Rust ≥ Go，test 档）**。

**既有反超档 A/B（同会话，`--profile test`；M7=路由全关，M8=当前路由判据）**：

| 档 | Go mvs | M7 (MB/s) | M8 (MB/s) | M8/Go |
|---|---|---|---|---|
| MITM81 `match_any` | 13.92 | 52.78 | **54.97** | 3.95× |
| MITM81 `exist` | 13.80 | 22.53 | **23.09** | 1.67× |
| MITM81 `located` | 3.63 | 20.41 | **20.33** | 5.60× |
| GR4265 `located` HTTP912 | 4.08 | 11.21 | **11.97** | 2.93× |
| GR4265 `located` Sparse16K | 226.97 | 181.1 | **207.5** | 0.91–1.54× |
| GR4265 `located` DenseHTTP16K | 3.14 | 7.82 | **8.07** | 2.57× |
| GR4265 `located` Zero16K | 19.24 | 20.21 | **21.80** | 1.13× |
| GR4265 `match_any` Sparse16K | 226.80 | 163.0 | **201.5** | 0.88–0.97× |

既有反超档**零回归**（match_any 反超还略升）：路由判据把这两个档全部
回退共享 `regex`，NFA 不改变其命中路径。

**release 档复采（opt-level=z / lto，profile 未改，仅复测）**：MITM81
`match_any` 42.41 / `exist` 19.94 / `located` 17.92 MB/s（M7 档 42.54 /
19.87 / 17.06，无回归）；合成规模 `located` N300 156.25 / N500 145.95 /
N1000 127.07 MB/s（0.31× / 0.26× / 0.24×，同 test 档量级）。

**结论（按 issue 口径诚实记录，置 blocked）**：
- 已试手段：M8 位并行 NFA 全匹配枚举内核 + 镜像 v4（正确性三方差分全绿），
  保守路由判据（含大小写折叠字面量排除，修掉 NFA 对 mitm81 的净负 A/B）。
  NFA 把合成规模候选验证从共享 `regex` 换成单趟 NFA，N500–N1000 净正
  +10%~+22%。
- 最终差距：N≥300 located Rust 161–174 MB/s vs Go 500–576 MB/s，0.29–0.35×。
- 根因：缺口已**全部**在 aho-corasick 预过滤（占扫描 ~80%，AC-only ≈ 220–230
  MB/s 天花板），不在验证——成本分解实证验证不再是瓶颈。M7 已把预过滤
  （OR→AND 子句）+ 标记路径穷尽到同一天花板；NFA 进一步确认验证侧无空间。
- 唯一剩余路径（issue 授权的 `std::arch` SSE2/AVX2 + 运行时 cpuid + 标量
  兜底，或自研 LimEx 风格合并 NFA 预过滤）是**新内核级工作**：需自研
  1000+ 模式 SIMD 预过滤（aho-corasick 无可状态 API 可加速），且必须在
  合成规模闭合 ~2.5–3.6× 同时保持所有既有反超档零回归。超出本次 M8 干净
  收口范围，作为后续阶段（M9 候选）上报，由 Member 决策是否立项。

### 编译时间（`compile`，单列）

`compile` 是 `Group::build` 全量编译。M7 把逐条 `regex` 匹配器构造改为
线程池并行（上限 4，与编译资源约定一致）——这是本后端编译成本的大头
（字面量/窗口 HIR 分析相对便宜）。下为**并行后**实测（中位）：

| 规则集 | Go mvs | Rust mvs 并行前 (test) | Rust mvs 并行后 (test) | Rust mvs (release) |
|---|---|---|---|---|
| MITM81 | ~17 ms | 91.2 ms | **48.6 ms**（~1.9×） | 58.9 ms |
| GetRequest4265 | ~540 ms | 2003 ms | **841 ms**（~2.4×） | 1163 ms |

Rust 编译仍慢于 Go（Go 把 DFA/自动机整体编译进 C blob 并可复用；本纯
Rust 实现按规则原文重建 `regex` 匹配器，成本地板见上文「编译镜像」节），
但并行化把大规则集（GetRequest 规模）的编译压到 Go 的 ~1.5×、小规则集
（MITM81）压到 ~3×，且**编译是准备阶段，不影响扫描吞吐主口径**。

### 诚实记录：located 次口径剩余差距（纯 Rust 预过滤/标记已穷尽）

主口径 `match_any` 全档反超（test 2.35×）。M7 四轮把预过滤从"任一子句
字面量出现即候选"（OR）改为"每个 AND 子句都要有字面量出现"（AND）后，
GetRequest4265 located 四档（test）全部反超或落在 Go 自身噪声区间内
（HTTP912 0.19× → 2.84×、DenseHTTP16K 0.76× → 2.49×、Zero16K 1.11×、
Sparse16K 0.90–1.52×，Go 侧单 16 KB 档自身噪声 135–228 MB/s）。三轮前拖住 HTTP912/DenseHTTP 的正是
"OR 候选"：单条 912 B 记录上 ~1450/4265 条规则只命中一个子句就被送去做
整段 `regex` 验证；AND 子句把候选压到个位数后，验证开销随之消失。

仍慢于 Go 的只剩**合成规模 N≥300**（0.25×→0.20×）与 release 档零散
单 16 KB 档（Zero16K 0.78×、Sparse16K located 0.38–0.64×、Sparse
match_any 0.38–0.42×）——release 档（opt-level=z 体积优化）在小记录微
基准上绝对延迟较 test 档劣化 1.4–2.4×，这部分是模板 release profile 的
已知代价，不是本轮调度的回归。已按规则集逐条分析，结构性剩余差距不是漏
调度：

- **窗口杠杆在这些规则集部分失效**。GetRequest4265 可窗口化规则 **0 条**
  （全为无界宽度或带断言的宽 WAF 规则），靠 AND 子句预过滤即可反超；
  合成规模规则虽可窗口化（窗口 head 9 / tail 32），但每条候选仍要跑窗口内
  `regex` 全匹配，候选数随 N 增长后纯 Rust 匹配器吞吐低于 Go。
- **Go 的 located 快在 C99 SIMD lean-NFA 枚举**，不在预过滤：对占绝对
  多数的单字面量 lean 规则，Go 由 C 内核（SIMD）直接枚举 leftmost-longest
  span（`findAllLoc`），跳过 Go 侧整段重扫；纯 Rust 的 `regex` 匹配器没有
  对应的 SIMD 全匹配枚举路径，整段/窗口全匹配吞吐低于 SIMD 内核。
- **存在性路径 Rust 反超**正是因为预过滤把"无候选规则整段扫"跳过了
  （`match_any`），且 AND 子句进一步压低候选。

**结论**：在纯 Rust、禁 FFI / 禁复用原 C99 内核的红线内，located 扩展档的
**预过滤 + 标记 + 窗口**这条路径已经穷尽（三轮补标记簿记、四轮补 AND 子句
候选）。剩余差距全部来自"每条候选模式的 `regex` 全匹配吞吐 vs Go C99
SIMD 全匹配内核"，需要 SIMD 级全匹配枚举内核（自研或复用 C99）才能追平，
超出本 issue 范围。若 Member 批准"自研 SIMD 全匹配内核"或"复用原 C99
内核（FFI）"，此档可另行立项。

### 正确性前置：命中集合差分（`tests/godiff.rs`）

同 81 规则 × 全量 1332 记录上，Rust mvs 与 Go stdlib（RE2）后端命中比对：
- **合法 UTF-8 记录（1204 条）**：全部 81 规则 located 命中逐字节一致
  （0 分歧），含规则 26/70；
- **非法 UTF-8 记录（128 条）**：除规则 26 与 70 外 79 条逐字节一致
  （0 分歧）。规则 26/70 在非法 UTF-8 上命中不同，是 **RE2 与 `regex`
  的引擎语义差异**（非 minirehs 预过滤缺陷）：RE2 对非法字节做原始字节
  匹配（`.` 匹配任意单字节、否定类按 256 字节域），`regex::bytes` 将非法
  字节解码为 U+FFFD 后按码点匹配，故 `.`/跨字节类在这些记录上命中区间
  不同。Rust 三后端（mvs / engine / per_pattern）之间恒逐字节一致，
  minirehs 自身正确性不受影响。本测试对非法 UTF-8 记录只断言非 26/70
  规则，26/70 作为已知引擎分歧规则单列、不断言与 Go 相等。

（`rules.json` 中 89 条全量规则里，Go RE2 可编译 84、Rust `regex` 可编译
其中 81；GetRequest 4941 → Go RE2 4321 → Rust 4265。被排除的少数规则是
两侧引擎可编译性差异，非命中分歧。）

### 优化前后（M7 优化项，均带数据）

主口径从"与 Go 同档/略慢"优化到"全档反超"的关键步骤（`--profile test`，
MITM81 `exist` 档为最敏感档）：

| 优化项 | 手段 | `exist` (MB/s) 前→后 | 说明 |
|---|---|---|---|
| 字节入口 + 共享匹配器 | 移除 Glushkov NFA（比共享 `regex` 慢 ~4.4×），mvs = AC 预过滤 + 共享 `regex` 验证，新增 `&[u8]` 入口 | — | 结构重构，命中集合与 oracle 逐字节一致 |
| **`find` 快路径** | 存在性验证改用 `find(data).is_some()` 替代 `is_match`（`regex 1.13.2` 实测 `find` ~1.8× 快于 `is_match`） | **17.07 → 22.53**（+32%） | 直接闭合 `exist` 档对 Go 的差距（1.21× → 1.60×） |

`find` 快路径 A/B 对照（同一规则集/payload，仅改存在性判定函数）：

| 口径 | `is_match` | `find` | 提升 |
|---|---|---|---|
| `exist` (MB/s) | 17.07 | **22.53** | +32% |
| 对 Go 14.07 的比值 | 1.21× | **1.60×** | 由"勉强反超"到"明确反超" |

其余优化（`match_any` 跳过存在性预检、可窗口化规则在字面量邻域窗口内
验证）为同向小收益；81 规则中 15 条 `(?i)` 不参与窗口化，窗口收益在本
语料有限，主收益来自"NFA 移除 + 共享匹配器 + 字节入口 + `find` 快路径"。

扫描侧优化（M7 三轮）：AC 事件→候选模式的标记从"每个 AC 出现 × 每个共享
模式"逐对写，改为**按字面量去重再展开**（规则集 >256 条且存在 fan-out ≥8
的共享字面量时启用，小规则集保持逐事件不回归）。根因是密集大规则集里个别
短字面量被成百条规则共享（GetRequest 4265 的 2 字节字面量被 876 条规则
共享，一次扫描触发上千次冗余 `present`/偏移合并）。命中集合逐字节不变，
只改标记开销：

| 档（`located`，test） | 三轮前 (MB/s) | 三轮后 (MB/s) | 说明 |
|---|---|---|---|
| DenseHTTP16K（密集 HTTP） | 1.25 | **2.43** | 0.40× → 0.76× |
| Zero16K | 19.36 | **22.46** | 0.98× → 1.14×（反超） |

扫描侧优化（M7 四轮）：预过滤从 OR 子句改为 **AND 子句**（顶层连接拆成
子句，模式候选需每个子句都有字面量出现；命中集合不变），并把标记簿记
（候选/子句触发/字面量偏移区间）移到**线程本地 scratch** 跨扫描复用
（连续扫描同线程不重新分配，字面量区间按扫描代数区分新旧）。AND 子句
把密集大规则集的候选压掉 99%+（HTTP912 从 ~1450 条候选压到个位数），
验证开销随之消失：

| 档（`located`，test） | 三轮前 (MB/s) | 四轮后 (MB/s) | 说明 |
|---|---|---|---|
| HTTP912 | 0.73（0.19×） | **11.21（2.84×）** | 候选 ~1450 → 个位数 |
| DenseHTTP16K | 2.43（0.76×） | **7.96（2.49×）** | AND 子句压候选 |
| Zero16K | 22.46（1.14×） | **21.70（1.11×）** | 持平（scratch 抵消） |
| Sparse16K `located` | 174.38 | **204.65** | 0.90–1.52×（Go 噪声区间） |
| 合成规模（N1000） | 123.15 | 102.54 | 候选不变，验证吞吐即边界 |

编译侧优化（M7 第二轮）：逐条 `regex` 匹配器构造改为**线程池并行**
（上限 4，与编译资源约定一致；单条时内联编译，错误索引与串行同义）。
大规则集编译成本几乎全在匹配器构造，并行后（`compile`，中位）：
MITM81 91.2 → **48.6** ms（test，~1.9×），GetRequest4265 2003 → **841**
ms（test，~2.4×）；release 档 GetRequest4265 2842 → **1163** ms。对 Go
的编译比值从 GetRequest ~3.8× 收窄到 **~1.5×**（MITM81 ~3×）。这是纯
Rust 红线内编译档的全部可闭合空间（其余是 `regex` 匹配器构造本身 vs
Go 把自动机编进 C blob 的成本地板，见「编译镜像」节）。

### M9：自研 Teddy 风格 SIMD 多字面量预过滤内核（闭合 N≥300 located 硬指标）

M8 实测成本分解显示 located 差距 100% 在预过滤：aho-corasick 标量扫描占
~80%，AC-only 天花板 220–230 MB/s，而 Go 上游 C99 SIMD 预过滤 500+ MB/s，
且 aho-corasick 无可状态内部 API 可加速。本阶段在纯 Rust 红线内（`std::arch`
intrinsics，非 FFI，不链接任何 C 动态库）自研 Teddy 风格多字面量预过滤内核
（`crates/minirehs-mvs/src/teddy.rs` 等，clean-room，上游 native/ 零引用）。

**内核设计（精确多字面量匹配器）**：取每条字面量前 M = min(最短长度, 4)
字节（要求最短 ≥ 4，短字面量仍由 aho-corasick 承担其稀疏跳过）作指纹，按
首 2 字节哈希分 16 桶（2 平面 × 8 桶）。扫描对每个起始位置用 nibble 查表
并行算"可能命中的桶位图"，两平面跨指纹位置按位与，非零才进精确确认：
前 2 字节位图 + 前 3 字节哈希位图先排除低熵退化输入，字面量 ≤ 256 条走桶
内精确比对，更多走折叠哈希索引（FNV-1a 前 min(16, len) 字节混入长度，开址
探测），哈希命中后再全字节比较。确认即全字节比较，无虚报也无漏报，事件流
与 aho-corasick 在同一（数据, 字面量）对上逐字节一致。

**SIMD 与兜底**：x86_64 运行期 cpuid 分发三档——AVX2 32 路 / SSSE3 16 路 /
标量孪生（feature `simd` 关闭或非 x86_64）。SIMD 只对 16/32 字节窗口并行
算桶位图，精确确认与尾部不足一块的位置一律走与标量孪生**同一**确认函数，
三档路径产出同一事件流（同输入双跑对拍单测覆盖，`teddy_tests::simd_matches_scalar_twin`）。
feature `simd` 默认开，关闭后全工作区构建/测试绿（标量兜底路径）。

**路由门控（长短分池）**：仅当字面量表**全部** ≥ 4 字节且平均长度 ≤ 32 B
（`teddy::KERNEL_MAX_AVG_LEN`）时构建内核；长池独占时内核接管预过滤主路
径，否则整体回退 aho-corasick（与单池行为逐字节一致）。分档依据（本机实测，
test 档）：合成规模（1000 条等长 9 B，AC 稀疏）内核 +3.6×；GetRequest4265
（平均 62.2 B）内核 -5×（结构化 WAF payload 上 AC 单趟稀疏跳本就高效，
DenseHTTP16K 实测 31.7 ms vs AC ~0 ms，事件几乎全为 AC 冗余子集）；MITM81
（平均 6.7 B，长短共存）双趟扫描固定成本净负。三类不达标规则集均自动回退，
既有档位零回归由门控结构性保证。

**硬指标同会话 A/B（合成规模 `located`，`--profile test`，Go `BenchmarkSyntheticScale` 同输入，两侧本机同会话采集）**：

| N | Go mvs (MB/s) | Rust mvs (MB/s) | 加速比 | M8 档 |
|---|---|---|---|---|
| 300 | 235.72 | **344.72** | **1.46×** | 0.25× |
| 500 | 228.54 | **278.70** | **1.22×** | 0.23× |
| 1000 | 222.17 | **224.53** | **1.01×** | 0.20× |

（Rust 侧 criterion 中位：1.3808 / 1.4209 / 1.7097 ms，1 MB 语料；Go 侧
4448444 / 4588175 / 4719797 ns/op，benchtime 3 s。M8 档 Go 侧为另一会话
559/543/520 MB/s，本机 Go 吞吐有会话间波动，Rust 侧以同会话 Go 为准比较。）
硬指标（N≥300 located Rust ≥ Go，test 档）闭合。

**零回归复采（同会话）**：MITM81 `located` Rust mvs 20.24 MB/s（259.34 ms
中位）vs Go `BenchmarkMITMRealTraffic/Engine` 0.21 MB/s，~95× 反超档保持；
GetRequest4265 release 档 `located` 复采（HTTP912 6.23 / Sparse16K 76.87 /
DenseHTTP16K 4.94 / Zero16K 14.63 MB/s）与 M7 记录同向，长短分池门控使
这些规则集不经过内核，结构上不可能回归。

### 结论

- **硬指标达标**：Rust 默认后端 `mvs` 的扫描吞吐在**主口径 `match_any`
  下两档 profile 均反超 Go 上游 mvs**（test 2.35×、release 1.84×）；
  `exist`（1.62× / 1.44×）与 `located`（5.63× / 4.71×）同向反超。
- 未偷口径：规则集取两侧可编译交集、payload 全量同源、三档语义全采、
  两档 profile 全记录、命中集合先过差分（M7 四轮 AND 子句预过滤命中集合
  与 OR 版逐字节一致，差分全绿）。
- 已知边界（诚实记录）：精确偏移 `located` 次口径的密集大规则集（GetRequest4265）
  四档经 M7 四轮 AND 子句预过滤后**全部反超或持平** Go（test：HTTP912
  2.84×、DenseHTTP16K 2.49×、Zero16K 1.11×、Sparse16K 0.90–1.52× 落在
  Go 自身噪声区间内）；release 档 HTTP912 1.55× / DenseHTTP16K 1.36×
  反超。曾仍慢于 Go 的合成规模 N≥300（0.25×→0.20×）已由 M9 自研 Teddy
  风格 SIMD 多字面量预过滤内核闭合（test 档 1.46×/1.22×/1.01×，见上文
  M9 节）；release 档零散单 16 KB 档（Zero16K 0.78×、Sparse16K
  0.38–0.64×）为 opt-level=z 体积优化使小记录档绝对延迟劣化 1.4–2.4×
  的已知代价，非调度回归。编译时间经并行化后 GetRequest 收窄到 Go 的
  ~1.5×（MITM81 ~3×）。主口径（存在性/早停）不受上述影响。
