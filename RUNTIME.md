# minirehs-rs 运行期性能（草稿）

> 状态：M2 首版基准。数据来自 `benches/throughput.rs`（criterion），在
> `--profile test`（opt-level 3 / lto thin）下采集，100 采样，~358KB 负载、25 条
> M1 规则集（混合字面量类/类/锚定/空匹配/降级词边界）。release 档（opt-level=z /
> lto）与 M3（Teddy SIMD 预过滤 + SIMD NFA）落地后本表将更新。

## 吞吐基线（M1 规则集）

| 操作 | mvs（默认） | stdlib（oracle） |
|---|---|---|
| `match_any`（存在性） | 1.14 ms | 0.74 ms |
| `find`（精确偏移） | 86.6 ms | 74.6 ms |

说明：
- 正确性契约（任意后端命中集合逐字节一致）由 `tests/mvs_diff.rs` 保证，与性能无关。
- M2 的 mvs 内核是纯 Rust 位并行（无 SIMD）；本负载含大量 always-on 规则
  （`\w+`、`a+`、`x*` 等无必需字面量），mvs 对其走共享 `regex` 匹配器（与 stdlib
  同路径），叠加 AC 预过滤 + NFA 存在性开销，故与 stdlib 基本同档（find 相差 ~15%）。
- 字面量类规则（`admin`、`token=\w+` 等）在 mvs 下只在字面量出现处验证，预过滤生效
  由 `mvs_diff` 的全组一致（含 always-on / 无字面量规则）证明无假阴。
- 吞吐超 stdlib 的目标押在 M3（Teddy 多字面量位并行 / SIMD 预过滤 + SIMD NFA），
  与上游实测（SIMD 预过滤是主要收益来源）一致。

## 复现

```sh
cargo bench --bench throughput --profile test
```

## 后端与降级

- 默认后端 `mvs`；`Options::with_backend(Backend::Stdlib)` 显式选择 oracle。
- mvs 对无法用 lean NFA 表达的规则（词边界 `\b`、纯锚点 `^`/`$`、可空根 `x*`/`a?`、
  行锚（multiline `^`/`$`）、超大展开）降级为共享 `regex` 匹配器并始终验证，命中集合不变。
- 存在性模式（`existence_only`）命中上报哨兵（`from`/`to` 为 `None`），走纯位运算快路径。
