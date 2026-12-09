# minirehs-rs 运行期性能

> 状态：M3 基准。数据来自 `benches/throughput.rs`（criterion），在
> `--profile test`（opt-level 3 / lto thin）下采集，100 采样，~358KB 负载、25 条
> M1 规则集（混合字面量类/类/锚定/空匹配/降级词边界）。release 档（opt-level=z /
> lto）数据另采。

## 吞吐（M1 规则集，~358KB）

| 操作 | mvs（默认） | per_pattern（oracle） | engine |
|---|---|---|---|
| `match_any`（存在性） | 1.15 ms | 0.76 ms | 1.77 ms |
| `find`（精确偏移） | 102.9 ms | 87.5 ms | 102.3 ms |

说明：
- 正确性契约（任意后端命中集合逐字节一致）由 `tests/mvs_diff.rs`、`tests/engine_diff.rs`
  三后端差分保证，与性能无关。
- M1 规则集含大量 always-on 规则（`\w+`、`a+`、`x*` 等无必需字面量），三后端对它们
  都走共享 `regex` 匹配器，故 `find` 同档；`match_any` 上 mvs 的纯位运算存在性快路径
  略快于 engine 的"预过滤 + 共享匹配器存在性检查"。该负载不是 engine 的设计甜点。
- engine 的相对加速体现在"多字面量 + 有界宽度"负载（预过滤定位候选 + 邻域窗口把验证
  从整段收窄到命中点附近）：
  - 宽有界上下文（每条规则一个稀有字面量 + 宽类上下文，命中 50 处，~706KB）：
    engine `find` 2.0ms < mvs 3.1ms < per_pattern 6.1ms；
  - WAF 字面量密集（300 条字面量规则、仅 30 条出现，~312KB）：engine `find` 2.6ms、
    `match_any` 2.4ms，均低于 per_pattern（4.8ms / 3.8ms）。
  - 无命中有界负载：engine 最快（预过滤把无候选规则整体跳过）。
- 上述相对加速为方向性观测（release 档、单机、负载相关），非硬性阈值；记录供后续
  调优与对比。

## 后端与降级

- 默认后端 `mvs`；`Options::with_backend(Backend::{PerPattern,Engine})` 显式选择。
- **mvs**：Aho-Corasick 字面量预过滤 + 共享 `regex` 匹配器邻域窗口验证；
  规则只在其必需字面量命中（或本身常驻）时验证，可窗口化规则在字面量命中
  周围的有界窗口内验证；命中由与 per_pattern 同一匹配器上报（逐字节一致）。
- **engine**：Teddy 风格 u64 位并行多字面量预过滤（单趟、首字节快速过滤 + 逐字节短路）
  + 标量 Aho-Corasick 参考执行器（tier 3 兜底 / 跨路径差分 oracle）；有界宽度且无位置锚、
  无零宽断言、不可空匹配的规则只在字面量命中点邻域窗口内验证（邻域锚定），其余规则与
  无字面量规则整段验证。命中集由共享 `regex` 匹配器给出，与 per_pattern 逐字节一致。
  - 邻域窗口正确性：窗口 `[min_end - head, max_end + tail]` 覆盖全部命中（窗口命中不可
    跨越边界，且可窗口化规则不可空匹配），故窗口内 `regex` 结果与整段一致；含 `\b`、
    `^`/`$`（行/文本锚）等零宽断言、或无界宽度、或大小写折叠（折叠可能改变匹配字节宽）
    的规则退化为整段验证。
- 三后端对同规则集/同输入命中集合逐字节一致（`tests/engine_diff.rs` 17 组、
  `tests/mvs_diff.rs`、`tests/gooracle.rs` 差分）。
- 存在性模式（`existence_only`）命中上报哨兵（`from`/`to` 为 `None`）。

## 复现

```sh
cargo bench --bench throughput --profile test
```
