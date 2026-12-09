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

| 操作 | mvs | engine |
|---|---|---|
| 镜像大小 | 8961 B（~107 B/规则） | 1173 B（~14 B/规则） |
| `compile` | 5.22 ms | 4.27 ms |
| `load_image` | 4.62 ms | 4.09 ms |
| `cache_hit`（含文件读 + 廉价校验 + 加载） | 4.80 ms | 4.14 ms |
| `load_image` 相对 `compile` 的下降 | 约 12% | 约 4% |

### 为什么下降幅度有限（重要）

镜像保存的是 minirehs 自己编译的**机器态**（mvs 的 Glushkov 位并行 NFA、
字面量、锚定；engine 的字面量、邻域窗口）与**规则原文**。它**不含**共享的
`regex` 匹配器：后者是依赖黑盒，纯 Rust 侧没有公开的稳定序列化 API
（`regex-automata` 只暴露 DFA 表序列化，而 `Regex` 搜索走的是 hybrid 自动机，
不对外）。因此 `load_image` 仍需按规则原文**重建共享匹配器**——而这恰恰是
编译成本的大头。

实测成本分解（mvs，`profile test`，单机，方向性数据）：

| 规模 | 仅 `regex` 匹配器 | 全量编译 | 加载（解码+匹配器+预过滤） | 镜像大小 |
|---|---|---|---|---|
| 83 规则 | ~4.0 ms | 5.2 ms | 4.6 ms | 8961 B |
| ~480 规则 | ~85 ms | ~75–90 ms | ~66 ms | 10253 B |
| ~1200 规则 | ~190 ms | ~193 ms | ~164–177 ms | 21404 B |

结论：
- `load_image` 省掉的是"匹配器之上"的分析（Glushkov NFA 构建、字面量/窗口
  提取、双次 HIR 解析）。这部分随规则复杂度与 NFA 规模增长，**对含大量
  复杂 / 大 NFA 规则的规则集收益更大**（上表 mvs 镜像 83 规则即近 9 KB，
  说明 NFA 表体量大；engine 仅 1.2 KB，因其机器态只有字面量+窗口，故
  `load≈compile`）。
- 剩下的 `regex` 匹配器编译是**两路径共同的成本地板**，镜像无法跨越它
  （除非未来引入可序列化的匹配器或自研匹配器）。这是下降幅度被限制在
  个位数到低双位百分比的根本原因，也是与 Go 上游的差异点：上游把 DFA/
  自动机整体存进 C blob 可序列化，本纯 Rust 实现暂不能。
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
  位并行 NFA 快路径（WAF_83 上反而慢 0.22x）——该负载同样不是 engine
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
