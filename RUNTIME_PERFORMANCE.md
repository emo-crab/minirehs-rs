# minirehs-rs 运行期性能

数据来自 `benches/`（criterion），在 `--profile test`（opt-level 3 / lto thin）下
采集，100 采样，单机 8 核（`.cargo` 限 4 并发 rustc，`~/.cargo` 同样限 4）。
release 档（opt-level=z / lto）另行采集。所有数据均可用文末命令复现。

## 扫描吞吐（M1 规则集，~358KB）

见 `RUNTIME.md` 的 M1/M3 吞吐表（`benches/throughput.rs`）：三后端
（mvs 默认 / engine / stdlib oracle）的 `match_any`（存在性）与 `find`（精确偏移）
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

### 复现

```sh
# M1/M3 扫描吞吐
cargo bench --bench throughput --profile test
# M4 编译镜像 / 缓存耗时 + 镜像大小
cargo bench --bench compile_store --profile test
```
