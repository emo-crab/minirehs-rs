# `.rehs` 编译镜像格式

`.rehs` 是 minirehs-rs 自定的纯 Rust 编译镜像格式：保存编译机器态（各后端的
自动机 / 字面量 / 窗口 / NFA 数据）与规则原文，`Group::load_image` 据此重建可扫描
的 `Group`，跳过正则分析与自动机构建。

## 设计原则

- 纯 Rust：格式、编解码、压缩（flate2 miniz_oxide 后端）、校验（CRC-32）全部
  纯 Rust，无 FFI。
- 显式版本化：头部带 `version` 与 `backend` 标签；未知版本 / 未知后端 / 魔数不符
  一律拒绝加载（`Error::ImageIncompatible`），不猜测旧格式。格式变更必须升版本并
  配套 reader 变更。
- 完整性校验：整文件 CRC-32（IEEE）覆盖末尾 4 字节之前的全部字节；长度前缀逐层
  校验。魔数、长度、CRC 任一不符 → `Error::ImageCorrupt`，不 panic。
- 机器态与共享匹配器分离：镜像只保存 minirehs 自己编译的、版本稳定的机器态
  （必需字面量、锚定、邻域窗口、NFA 表）。共享 `regex` 匹配器是依赖黑盒（无稳定
  序列化 API），不进入镜像，加载时按规则原文重建。镜像因此对 `regex` crate 的
  内部实现不敏感，跨构建稳定。
- 身份哈希：头部带 FNV-1a 64 身份（规则原文 + 有效选项 + 版本），用于磁盘缓存键
  与"镜像 ↔ 规则"一致性校验。

## 文件布局

固定宽度整数小端。`payload` 起点为偏移 26。

| 偏移 | 字段 | 类型 | 说明 |
| --- | --- | --- | --- |
| 0 | magic | `[u8;4]` | ASCII `REHS` |
| 4 | version | `u32` | 当前 = 4 |
| 8 | backend | `u8` | `1`=mvs，`2`=engine（per_pattern 不可导出） |
| 9 | flags | `u8` | bit0 case_insensitive / bit1 dot_all / bit2 multiline / bit3 report_location |
| 10 | min_literal_len | `u32` | 最小必需字面量长度 |
| 14 | n_patterns | `u32` | 规则条数 |
| 18 | identity | `u64` | FNV-1a 64（规则原文 + 有效选项 + 版本） |
| 26 | payload | 变长 | flate2(deflate) 压缩的 `payload`（见下） |
| end-4 | crc32 | `u32` | IEEE CRC-32，覆盖其前全部字节 |

`payload`（解压后）布局：

| 顺序 | 内容 |
| --- | --- |
| `u64` machine_len | 机器态字节数 |
| `machine_len` 字节 machine_blob | 后端不透明机器态（mvs / engine 各自编解码） |
| 每条规则：`u32 expr_len` + `expr_len` 字节 expr | 规则原文（按编译序，逐字节，未加任何 flag 前缀） |

machine_blob 必须恰好占满；`payload` 末尾不允许多余字节（否则 `ImageCorrupt`）。

版本历史：v1 为 mvs Glushkov NFA + 字面量预过滤；v2 移除 NFA 验证路径，改为字面量
预过滤 + 共享 `regex` 匹配器窗口验证；v3 把 mvs 字面量由 OR 集合改为 AND 子句
（候选更少、命中集合不变，blob 多一层子句嵌套）；v4 新增可路由模式的位并行 NFA
段。旧版本一律按版本拒绝，不猜测。

### mvs machine_blob

每条规则顺序：

- `u32 n_clauses`，每条子句 `u32 n_literals` + 每条 `u32 len` + `len` 字节
  （已归一化的必需字面量子句；AND-of-clauses 语义：任何匹配都包含每个子句中的
  至少一个字面量，子句内是 OR；空列表 = 常驻模式）
- `u8 anchored_start`，`u8 anchored_end`（顶层文本锚，供元数据）
- `u8 has_window`（1/0）；有窗口时 `u32 head` + `u32 tail`（邻域窗口边界，大小写
  不敏感规则恒为 0）
- `u8 has_nfa`（1/0）；有 NFA 时 `u8 npos`（1..=64）+ `reach[256]`（每行 `u64`，
  匹配单字节的位置位掩码）+ `follow[npos]`（每行 `u64`）+ `u64 first` + `u64
  accept`。可路由模式的位并行 Glushkov NFA 机器态（纯 Rust 分析产物，加载时不
  重建）；`has_nfa=0` 的模式回退共享 `regex` 验证

### engine machine_blob

每条规则顺序：

- `u32 n_literals`，每条 `u32 len` + `len` 字节（已归一化的必需字面量）
- `u8 has_window`；有窗口时 `u32 head` + `u32 tail`（邻域窗口边界）

## 加载与缓存语义

- `Group::load_image`：校验 size → magic → version → CRC → inflate → unframe →
  身份一致性 → 按 backend 重建机器态 → 重建共享匹配器与预过滤器。任一步失败返回
  显式错误（不 panic、不静默改规则、不隐式重编译）。
- `Group::load_or_compile(dir, patterns, options)`：缓存键为 identity 的 16 位
  十六进制文件名 `<identity>.rehs`。命中则 `load_image`；缺失则编译并原子写入；
  命中但损坏/不兼容则删除坏条目、回退重编译并替换（返回的 group 与全新编译
  一致）。规则、顺序或任何有效选项变化都会换键而 miss。
- 写入为同目录临时文件 + fsync + `rename` 覆盖，读者只会看到完整文件；写失败清理
  临时文件并保留原缓存。
- 跨后端/跨版本安全：backend 标签不符或版本不符 → `ImageIncompatible`。

## 工具链

`examples/rehs-image`（argh CLI）：

```sh
# 由 JSON 规则数组生成镜像
rehs-image build --patterns rules.json --out rules.rehs [--backend mvs|engine]
                [--case-insensitive] [--dot-all] [--multiline] [--existence-only]
                [--min-literal-len N]
# 校验已提交镜像与当前编译器一致（过期则非零退出）
rehs-image build --patterns rules.json --out rules.rehs --check
# 用镜像扫描输入
rehs-image scan --image rules.rehs [--input file | stdin] [--matched | --any]
```

`examples/embedded` 展示把生成的 `examples/rules.rehs` 以 `include_bytes!` 内嵌、
启动时 `load_image` 扫描。
