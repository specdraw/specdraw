# Mermaid vs `SpecDraw` 工程对比与迁移实战

> 本文基于仓库内真实黄金样例（[order-flow.mmd](../../fixtures/mermaid/order-flow.mmd) 与 [oauth-sequence.mmd](../../fixtures/mermaid/oauth-sequence.mmd)）与 Release 版 `specdraw` CLI（~15 MB 单文件、零外部运行时依赖）实测数据，展示 `SpecDraw` 相比传统 Mermaid 渲染管线在**出版级审美、AI 自检自愈闭环、人机分离微调与无头导出性能**上的核心差异。

---

## 1. 一条命令迁移存量 Mermaid 图

无需重写现有文档里的 Mermaid 流程图或时序图，`specdraw import --from mermaid` 会自动将其转为强类型 `.specdraw.yaml` 并立刻运行全部 **8 项确定性几何质检门禁**：

```bash
# 1. 将 Mermaid 流程图一键转为 .specdraw.yaml 并执行严格几何质检
specdraw import fixtures/mermaid/order-flow.mmd \
  --from mermaid \
  --out order-flow.specdraw.yaml \
  --strict

# 2. 一次导出 Light / Dark / Blueprint / Academic / Sketch 多主题 SVG + 2x PNG + 矢量 PDF
specdraw render order-flow.specdraw.yaml \
  --out-dir ./exports \
  --formats svg,png,pdf \
  --themes both
```

AI Agent 亦可通过 stdio MCP 直接调用 `specdraw_import(from="mermaid", source=...)`，在一轮内拿到标准 `.specdraw.yaml` 与 8 项几何质检报告。

---

## 2. 真实导入效果展示（纯标准 SVG，零 `<foreignObject>`）

### 案例 A：复杂嵌套子图 + 支付重试环路流程图 (`order-flow.mmd`)

输入 Mermaid 源包含 2 个子图、8 类语义节点形状、HTML `<br/>` 换行、`&` 扇出/扇入语法与幂等重试环路：

![Mermaid Imported Flowchart](svg/mermaid-imported-flow.light.svg)

- **转换结果**：自动识别 2 个语义分组、8 类形状（起止胶囊、菱形决策、数据库圆柱、队列旗帜、人工复核平行四边形、子流程双框）与全部重试边，经 8px 网格 A* 正交路由实现 **0 边穿节点、0 标签碰撞、0 文本裁切**。

### 案例 B：OAuth2 PKCE 授权与令牌交换时序图 (`oauth-sequence.mmd`)

输入 Mermaid `sequenceDiagram` 包含 `autonumber`、`actor`、Mermaid v11 `@{ "type": "database" | "queue" }` 角色标注、`loop` 内嵌 `alt/else` 组合片段、激活条、`== 分隔线 ==` 与跨参与者注释：

![Mermaid Imported Sequence Dark](svg/mermaid-imported-sequence.dark.svg)

- **转换结果**：一键升级为 Editorial Dark 出版级主题，自动分配高对比度语义色板（WCAG-AA 校验通过）、角色图标与无重叠注释块。

---

## 3. 八维工程对比：Mermaid (`mmdc` / 浏览器渲染) vs `SpecDraw`

| 工程维度 | 传统 Mermaid (`mmdc` / Browser) | `SpecDraw` |
| :--- | :--- | :--- |
| **文本排版与跨端一致** | 依赖 `<foreignObject>` + 浏览器/系统字体；无头导出 PNG/PDF 与不同 OS 浏览器常出现中文裁切与换行偏移 | **禁用 `<foreignObject>`**；内置 5 款 SIL OFL 1.1 中英/等宽字体，由 `cosmic-text` 精确测量，CLI `resvg`/`svg2pdf` 与 macOS `WKWebView` 误差 `<= 1.06px` |
| **连线避障与标签放置** | 常规曲线/折线常穿节点或压住边标签；复杂环路与跨层边易缠绕 | 自研 **8px 网格 A* 正交避障路由器** + 端口自动分散 + 圆角折线 + 跨线桥（line-jump）+ 避障胶囊标签 |
| **AI Agent 自愈闭环** | 仅语法解析报错，无法检测文本溢出、节点碰撞、穿节点、长宽比失衡 | **8 项确定性几何质检门禁**，返回含 `target_id` 与修复建议的 JSON 报告，驱动 AI Agent 1–2 轮收敛至 0 错误 |
| **人机协作精修** | 改代码无法保留人工拖拽微调；拖拽工具又脱离纯文本源码 | **语义层 (`diagram`) 与微调层 (`overrides`) 物理分离**；Desktop Studio 拖拽写 `overrides`，AI 重写结构后自动保留有效覆写 |
| **运行依赖与体积** | `mermaid-cli` (`mmdc`) 依赖 Node.js + Puppeteer + 数百 MB Headless Chromium | **~15 MB 单二进制**（含全部字体与 SVG/PNG/PDF 导出），零外部运行时依赖 |
| **视觉主题与对比度** | 需手写 CSS/`classDef`，暗色模式与印刷场景易出现低对比度 | 内置 **5 套 WCAG-AA 数学验证主题**（`editorial-light` / `editorial-dark` / `blueprint` / `academic` / `sketch`），支持一键批量导出 |
| **桌面工作台流畅度** | 浏览器重渲染整棵 DOM，节点增多易卡顿 | Dioxus 0.7 + `dioxus-shadcn` 桌面 Studio，薄 JS 视口控制器（`rAF` + CSS `matrix`）实现 500 节点 0 高频 IPC 丝滑平移缩放 |
| **网页零后端预览** | 依赖 JS Bundle + DOM 测量 | 同一份 Rust 核心编译为 **4.84 MiB (`< 5 MiB`) 纯 WASM**，零 host import、零 `'unsafe-eval'` CSP 兼容 |

---

## 4. Release 实测性能基准（9 类核心图种）

测试环境：本地 `cargo build --release -p specdraw-cli`（~15 MB 单二进制），每张图完整执行 **IR 解析 → 校验 → `cosmic-text` 排版 → 布局 + 8px A* 路由 → 8 项几何质检 → 纯 SVG 输出 → 共享 `usvg` 树导出 2x PNG + 矢量 PDF**。

| 图种 | 黄金样例 | 规模（节点 / 边） | 画布尺寸 | 交叉数 | 质检错误 / 告警 | 纯 SVG 耗时 | 2x PNG + PDF 导出 |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| `arch` | `arch-engine.specdraw.yaml` | 15 / 10 | 1440 × 876 | **0** | 0 / 0 | **2.72 ms** | 114.28 ms |
| `c4` | `c4-ecommerce-containers.specdraw.yaml` | 8 / 7（2 边界） | 1173 × 1380 | **0** | 0 / 0 | **3.98 ms** | 144.08 ms |
| `gantt` | `gantt-release-roadmap.specdraw.yaml` | 9 / 7（3 泳道） | 1344 × 776 | 1 | 0 / 0 | **2.04 ms** | 493.21 ms |
| `mindmap` | `mindmap-roadmap.specdraw.yaml` | 21 / 21 | 1394 × 727 | **0** | 0 / 0 | **4.05 ms** | 53.44 ms |
| `sequence` | `sequence-self-heal.specdraw.yaml` | 5 参与者 / 13 消息 | 1461 × 1208 | **0** | 0 / 0 | **1.59 ms** | 71.20 ms |
| `flowchart` | `flowchart-ecommerce.specdraw.yaml` | 15 / 20（3 嵌套子图） | 1408 × 1972 | **0** | 0 / 0 | **13.93 ms** | 138.00 ms |
| `class` | `class-order-domain.specdraw.yaml` | 6 / 5（2 包） | 1321 × 998 | **0** | 0 / 0 | **3.72 ms** | 146.95 ms |
| `er` | `er-saas-billing.specdraw.yaml` | 5 / 4（2 域） | 770 × 1342 | **0** | 0 / 0 | **2.90 ms** | 127.99 ms |
| `state` | `state-order-lifecycle.specdraw.yaml` | 8 / 10（复合态 + 自环） | 929 × 1228 | **0** | 0 / 0 | **3.68 ms** | 66.42 ms |

> 所有 9 类图的纯 SVG 渲染耗时均在 **1.6–14 ms** 之间，远低于 50 ms 工程目标，且全量达成 **0 错误、0 告警**。

---

## 5. 五套主题风格一览

| Blueprint（技术蓝图风） | Academic（学术论文风） | Sketch（手绘笔记风） |
| :---: | :---: | :---: |
| ![Blueprint](svg/arch-engine.blueprint.svg) | ![Academic](svg/class-order-domain.academic.svg) | ![Sketch](svg/mindmap-roadmap.sketch.svg) |

> 复现上述全部展示图：运行 `./scripts/generate-showcase.sh`。
