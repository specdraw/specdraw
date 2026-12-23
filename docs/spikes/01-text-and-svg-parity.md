# Spike 01：字体排版与多端 SVG 渲染一致性实测报告 (`S0.1`)

> 对应任务：`TODOs.md` -> `S0.1`
> 验证日期：2026-12-23
> 测试环境：macOS (arm64), Rust `1.100.1`, `cosmic-text 0.19.0`, `resvg 0.45.1` (`usvg 0.45.1`), `svg2pdf 0.13.0`, 原生 `WebKit.WKWebView`

---

## 1. 实验目标与验收门禁

1. **零 `<foreignObject>` 一致性门禁**：纯 Rust 计算换行与包围盒后输出标准 SVG `<text>`/`<tspan>`，对比 `cosmic-text` 理论宽度与 `resvg (usvg)`、macOS `WKWebView` 实测渲染宽度，偏差必须 **`< 4px`** 且 **0 裁切**。
2. **三格式导出验证**：验证同一份 SVG 在 `resvg` (2x PNG)、`svg2pdf` (矢量 PDF) 与 `WKWebView` 下的视觉、字重、中英文混排一致性，以及 Release 模式端到端耗时（目标 `< 50ms`）。
3. **开源可分发字体选型**：确定 SIL OFL 1.1 无版权风险的中英文 + 代码等宽字体组合、体积与 Native / WASM 分包策略。

---

## 2. 选定的开源字体组合（SIL OFL 1.1）

| 角色 | 字体文件 | 开源协议 | 原始体积 | 用途与覆盖范围 |
| :--- | :--- | :--- | ---: | :--- |
| **拉丁 UI 正文** | `Inter-Regular.ttf` (v4.1) | SIL OFL 1.1 | 402.0 KB | 英文/数字/标点卡片正文与标签 |
| **拉丁 UI 标题** | `Inter-SemiBold.ttf` / `Inter-Bold.ttf` (v4.1) | SIL OFL 1.1 | 409.9 / 410.6 KB | 节点标题、主路径强调（v0.1 可只内嵌 Regular + Bold 共 812.6 KB） |
| **等宽代码/路径** | `JetBrainsMono-Regular.ttf` | SIL OFL 1.1 | 263.9 KB | 代码路径、API 签名、配置键值 |
| **中文正文字体** | `NotoSansSC-Regular.otf` (`notofonts/noto-cjk` SubsetOTF/SC) | SIL OFL 1.1 | 7.9 MB | 简体中文常规字重（全量简中字符与全角标点） |
| **中文粗体标题** | `NotoSansSC-Bold.otf` (`notofonts/noto-cjk` SubsetOTF/SC) | SIL OFL 1.1 | 8.1 MB | 简体中文粗体标题与强调 |

### 体积与分发策略结论
- **Native CLI / Desktop (`bundled-fonts` feature，默认启用)**：
  - 拉丁 + 代码静态 TTF 合计仅 **1.08 MB**（Regular + Bold + Mono）。
  - `NotoSansSC` OTF（CFF）经实测被 `cosmic-text 0.19`、`usvg/resvg 0.45`、`svg2pdf 0.13` 及 macOS `WKWebView` 完整支持，且 `svg2pdf` 会自动做 PDF 字体子集嵌入（10 样本含中英混排整页 PDF 仅 **57.8 KB**）。
  - 后续在 `S1.2` 发布压缩阶段，可用 `fonttools` 对 `NotoSansSC` 按通用规范汉字表（常用 6,500 字 + 全角标点）裁剪为 ~2.2–2.8 MB/权重，运行时允许可选回退系统字体兜底生僻字，实现零外部依赖与体积平衡。
- **WASM 构建 (`diagram-core --no-default-features`)**：
  - `diagram-core::text` 采用外部注入字体字节的 `FontBundle` 构造接口，WASM 侧禁用 `bundled-fonts` feature，由浏览器异步加载 WOFF2/TTF 注入，避免 WASM 体积膨胀。

---

## 3. 关键坑点发现与根治方案（`usvg` 全 Chunk Fallback 覆写陷阱）

### 实测暴露的隐藏缺陷
在最初的朴素输出方案中，我们为每行输出单个 `<text font-family="'Inter', 'Noto Sans SC'" font-weight="700">OAuth2/OIDC 鉴权 (JWT + RBAC)</text>`：
- **`WKWebView` 表现正常**：偏差仅 `+1.06 px`，中英文均正确加粗。
- **`usvg 0.45.1` (`resvg` / `svg2pdf`) 出现高达 `-15.45 px` 的宽度偏差与字重丢失！**

查阅 `usvg-0.45.1/src/text/layout.rs` (`process_chunk` 与 `shape_text`) 定位到两大底层原因：
1. **整行覆写机制**：当主字体 `Inter` 缺失汉字时，`usvg` 会使用回退字体 `Noto Sans SC` 重新 shape **整个 `TextChunk`（整行）**；由于 `Noto Sans SC` 本身包含拉丁字形（`all_matched == true`），`usvg` 直接丢弃整行 `Inter` 字形，全部改用较窄的 `Noto Sans SC` 拉丁字形。
2. **回退丢字重**：`usvg` 默认 `select_fallback(char, used_fonts, fontdb)` 不携带 `font-weight`，导致纯中文或混排 `font-weight="700"` 标题在触发 fallback 时退化回 `NotoSansSC-Regular (400)`。

### 根治方案：基于 `cosmic-text` 真实 `font_id` 的 Font-Run `<tspan>` 切分
利用 `cosmic-text` 已完成的逐字形 shaping 结果，按连续相同 `font_id` 切分出多个 `<tspan font-family="...">`：
- **面向浏览器 / Desktop `WKWebView`（对外标准 SVG）**：输出 `<tspan font-family="'Inter', -apple-system, sans-serif">` 与 `<tspan font-family="'Noto Sans SC', 'PingFang SC', sans-serif">`，**不写死每个 `<tspan>` 的绝对 `x`**，保证文本可自由选中复制，且在未安装内置字体的外部浏览器回退系统字体时零字符重叠风险。
- **面向 `usvg` 内部管线（CLI 导出 PNG / PDF）**：在同一 `LayoutLine` 渲染器中开启 `emit_span_x = true`，给每个 font-run `<tspan>` 写入 `cosmic-text` 算出的精确 `x` 坐标，使 `usvg` 将不同字体 run 拆分为独立 `TextChunk`，彻底绕过 `select_fallback` 覆写与掉字重缺陷。

---

## 4. 全量 10 样本（16 行）实测数据

测试矩阵覆盖纯英文、自动折行、纯中文粗体、中英混排卡片、数字/全角标点、等宽代码路径、胶囊边标签、括号术语、强制换行与长标识符折行：

| LineID | 文本内容 | `cosmic_w` (px) | `usvg` 朴素Δ (px) | **`usvg` 修复后Δ (px)** | **`WKWebView` 同字体Δ (px)** | `WKWebView` 裸回退Δ (px) |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: |
| `T01-L0` | `API Gateway` (Bold 15) | 92.92 | +0.00 | **+0.00** | **+0.64** | -3.27 |
| `T02-L0` | `Distributed Consensus & Event` | 189.35 | +0.00 | **+0.00** | **+0.25** | -15.53 |
| `T02-L1` | `Sourcing Pipeline` | 106.93 | +0.00 | **+0.00** | **+0.22** | -9.84 |
| `T03-L0` | `订单处理核心编排服务` (Bold 15) | 150.00 | +0.00* | **+0.00** | **+0.00** | +1.65 |
| `T04-L0` | `基于 Dioxus 0.7 的 Desktop 工作` | 194.59 | -6.63 | **+0.00** | **+0.93** | -11.56 |
| `T04-L1` | `台，支持 500+ 节点流畅缩放与` | 183.03 | -5.34 | **+0.00** | **+0.00** | -2.51 |
| `T04-L2` | `YAML 双向同步` | 91.58 | -4.44 | **-0.00** | **+0.96** | -2.25 |
| `T05-L0` | `P99 延迟 < 45ms · QPS 12,800（双活集群）` | 264.77 | -2.70 | **+0.00** | **+0.29** | -10.36 |
| `T06-L0` | `crates/diagram-core/src/routing/astar.rs:142` | 316.80 | +0.00 | **+0.00** | **+0.00** | +1.08 |
| `T07-L0` | `HTTP/2 gRPC · 超时重试 3x` | 141.30 | -0.06 | **+0.00** | **-0.00** | -8.86 |
| `T08-L0` | `OAuth2/OIDC 鉴权 (JWT + RBAC)` (Bold 13) | 208.68 | -15.45* | **-0.00** | **+1.06** | -5.32 |
| `T09-L0` | `第一阶段：IR 解析与验证` | 134.32 | -0.50 | **+0.00** | **+0.00** | -1.49 |
| `T09-L1` | `第二阶段：执行 8px 网格 A* 正交路由并` | 218.17 | -7.93 | **+0.00** | **-1.05** | -6.93 |
| `T09-L2` | `输出几何质检报告` | 96.00 | +0.00 | **+0.00** | **+0.00** | +0.00 |
| `T10-L0` | `OrderFulfillmentOrchestratorService:` | 237.60 | +0.00 | **+0.00** | **+0.00** | +0.81 |
| `T10-L1` | `:dispatch_async()` | 112.20 | +0.00 | **+0.00** | **-0.00** | +0.38 |
| **汇总** | **最大绝对偏差** | — | **15.45 px** | **0.00 px** | **1.06 px** | **+1.65 px (正溢出)** |

> `*` 标注项在朴素方案下同时发生了 `font-weight="700"` 退化为 Regular 的字重丢失；采用 Font-Run `<tspan>` 修复后经 PNG & PDF 视觉核验已 100% 恢复真实粗体。
> 注：在外部浏览器裸回退模式中，因为 `Inter` 字宽略大于 macOS `-apple-system (SF Pro)`，英文回退结果普遍为负偏差（留白更宽松，不裁切），正偏差仅出现在中文 `PingFang SC`（最大 `+1.65 px`）与等宽 `Menlo`（`+1.08 px`），在默认卡片水平 padding ≥ 12px 条件下确保 **0 裁切**。

---

## 5. Release 性能与 Crate 版本锁定结论

### Release 模式单图端到端耗时（10 样本画布 `560×786`）

| 管线阶段 | 实测耗时 | 产物规格 |
| :--- | ---: | :--- |
| `cosmic-text 0.19` shaping + 折行 | **1.69 ms** | 10 样本 / 16 行 |
| `usvg 0.45.1` SVG 解析与矢量化 | **5.04 ms** | 单次解析供 PNG+PDF 复用 |
| `resvg 0.45.1` 2x 高清光栅化 | **11.10 ms** | `1120×1572` PNG (290.7 KB) |
| `svg2pdf 0.13.0` 矢量 PDF 导出 | **5.31 ms** | 57.8 KB（自动嵌入字体子集） |
| **三格式全产出合计** | **23.14 ms** | **远优于 Stage 1 `< 50ms` 门禁** |

### 关键工程决策（固化至 Stage 1）
1. **依赖对齐**：锁定 `resvg = "0.45"` + `svg2pdf = "0.13"`，共享同一份 `usvg = "0.45.1"` 与 `usvg::Tree`，禁止混用 `resvg 0.47+` 引发双份 `usvg` 树解析与体积膨胀；`cosmic-text = "0.19"` 使用纯 Rust `harfrust` 引擎，原生适配 WASM。
2. **SVG 文本发射规范**：`diagram-core::render` 必须支持 `TextRenderMode::BrowserClean`（对外 SVG / Desktop `WKWebView`，按 font-run 拆 `<tspan>` 但不写绝对 `x`）与 `TextRenderMode::UsvgExact`（内部送入 `resvg`/`svg2pdf`，附带 `cosmic-text` 计算的精确 `<tspan x>`）。
3. **Desktop 字体同步**：`diagram-desktop` 通过内联 `@font-face` 加载与 `diagram-core` 完全一致的内置字体，确保 `WKWebView` 预览与 CLI 导出最大偏差 **`≤ 1.06 px`**。
4. **门禁结论**：**PASS**（`usvg` 0.00 px，`WKWebView` 1.06 px，远优于 `< 4px` 要求，0 裁切，全管线 23.14 ms）。
