<p align="left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/specdraw-logo-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/specdraw-logo-light.svg" />
    <img alt="SpecDraw — 声明式 IR · 纯 Rust 工程图引擎" src="assets/brand/specdraw-logo-light.svg" width="380" />
  </picture>
</p>

[English](README.md) | **简体中文**

[![CI](https://github.com/specdraw/specdraw/actions/workflows/ci.yml/badge.svg)](https://github.com/specdraw/specdraw/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.89%2B-orange.svg)](Cargo.toml)
[![Built with dioxus-ui](https://img.shields.io/badge/Desktop%20UI-dioxus--shadcn-0f172a.svg)](https://github.com/dioxuspress/dioxus-ui)

**AI-Native 统一声明式工程图引擎（纯 Rust）+ 单二进制 CLI 与 MCP Server + 原生 Dioxus 0.7 桌面端 + 零后端 WASM Playground**

只需在 `.specdraw.yaml` 或 `.specdraw.json` 中描述**纯语义拓扑**，彻底告别手算像素坐标。**SpecDraw** 将同一份声明式 IR 编译为出版级 **SVG、2× PNG 与矢量 PDF**，内置 **7 大核心工程图种**、**5 套 WCAG-AA 数学校验主题**与 **8 项确定性几何质检门禁**——让 AI Agent（通过 `specdraw` CLI / `specdraw mcp` 搭配 Skill）在 1–2 轮内自动修复至零碰撞、零溢出，同时让工程师在原生 **SpecDraw** 桌面应用中自由拖拽节点与连线拐点，且人工微调严格隔离在 `overrides`，与 AI 语义改写互不覆盖。

![SpecDraw 蓝图风架构图示例](docs/showcase/svg/arch-engine.blueprint.svg)

| 流程图（Mermaid 导入 · 浅色主题） | UML 类图（学术论文风） | 思维导图（手绘笔记风） |
| :---: | :---: | :---: |
| ![Flowchart](docs/showcase/svg/mermaid-imported-flow.light.svg) | ![Class](docs/showcase/svg/class-order-domain.academic.svg) | ![Mindmap](docs/showcase/svg/mindmap-roadmap.sketch.svg) |

---

## 核心特性

- **单一真相源（IR v0.1）**：YAML（`.specdraw.yaml`）与 JSON（`.specdraw.json`）无损双编码，全量启用 `deny_unknown_fields` 与 Draft 2020-12 JSON Schema 导出（`schemars`）；语义拓扑层（`diagram`）与交互微调层（`overrides`）物理分离。
- **7 大高频工程图种**：
  - `arch` — 12 列水平分层架构泳道，支持 `card` / `queue` / `macro` / `kernel` / `database` / `container` 语义形状与主链路高亮
  - `mindmap` — 双向平衡 Tidy Tree、渐细有机贝塞尔丝带、`+N` 折叠徽标与跨分支 A* 关联线
  - `sequence` — UML 生命线、激活条、自调用、嵌套 `alt`/`opt`/`loop`/`par`/`critical`/`break` 组合片段、注释块与阶段分隔线
  - `flowchart` — `dagre` 复合嵌套子图 + 环路 + 8 类语义形状 + 8px 网格 A* 正交避障路由
  - `class` — 分栏 UML 类 / Trait / 接口 / 枚举卡片、标签式包容器与标准 UML 关系箭头
  - `er` — 数据库表卡片（`PK`/`FK`/`UK` 徽标与斑马纹行）及乌鸦脚（Crow's-Foot）基数标记（`||`、`o|`、`|<`、`o<`）
  - `state` — 有限状态机，支持初始实心点（`●`）、终态牛眼（`◉`）、条件菱形（`◇`）、复合状态区域与右侧自环
- **5 套 WCAG-AA 校验主题**：`editorial-light`、`editorial-dark`、`blueprint`、`academic`、`sketch`，全量 8 色语义调色板与 4 种连线样式均通过对比度数学检验。
- **零 `<foreignObject>` 跨端像素一致**：内置 5 款 SIL OFL 1.1 字体（`Inter`、`JetBrains Mono`、GB2312 子集 `Noto Sans SC`），由 `cosmic-text` 统一测量换行，CLI `resvg` PNG、`svg2pdf` 矢量 PDF、浏览器与 macOS `WKWebView` 实测误差 `<= 1.06px`。
- **8px 网格 A* 正交避障路由与 8 项确定性几何质检**：自动端口分散、圆角折线、跨线桥（line-jump）、避障胶囊标签、多段自定义拐点路由，以及输出结构化修复建议的 8 项质检门禁（`TEXT_OVERFLOW`、`NODE_OVERLAP`、`EDGE_THROUGH_NODE`、`LABEL_COLLISION`、`SUBGRAPH_BOUNDARY_VIOLATION`、`FORBIDDEN_TOKEN`、`ASPECT_RATIO_OUT_OF_RANGE`、`ROUTING_FALLBACK`）。
- **Mermaid 单向导入（`import --from mermaid`）**：一键将主流 Mermaid `flowchart`/`graph`（支持 `classDef`/`class`/`style`/`linkStyle` 语义色彩映射）、`sequenceDiagram`、`mindmap`、`classDiagram`、`erDiagram` 与 `stateDiagram-v2` 转为规范 `.specdraw.yaml` 并自动运行全部 8 项几何质检。
- **连线配色、依赖流向动效与 60fps 交互拐点**：
  - 任意连线可通过语义 `tone` 或 `#RRGGBB` `color` 自定义描边与箭头/UML/ER 标记颜色（同步支持 Mermaid `linkStyle` 导入）。
  - 内置 SVG 依赖流向脉冲动画（流程图与类图默认开启，支持 `Auto / All / Marked / Off` 切换，遵循 `prefers-reduced-motion`，且导出 PNG/PDF 自动保持 100% 静态清晰）。
  - 选中任意正交连线后，可直接以 60fps 拖拽线段中点插入拐点、拖移已有拐点（支持 `Shift` 8px 网格吸附、`Esc` 取消、双击删除），松手后原子写入 `overrides.edges[*].waypoints` 并接入 Undo/Redo。
- **原生 Dioxus 0.7 桌面端与零后端 WASM Playground**：
  - **SpecDraw 桌面端**（`crates/specdraw-studio`，基于 Dioxus 0.7 与 [`dioxus-shadcn`](https://github.com/dioxuspress/dioxus-ui)）提供原生三栏工作台：双侧栏折叠与 Zen 专注模式（`⌘[` / `⌘]` / `⌘\`）、拖拽打开与持久化 Recent Files、文件热重载、IR ↔ 画布行定位与防抖 Auto-Apply、全 7 图种 `+ Node`/快速连线/`⌘D` 复制、`Shift+Click`/`Shift+Drag` 多选批量拖拽与 6 向对齐/等距分布、纯 SVG 缩略导览图（`M`）、系统剪贴板复制（**Copy 2× PNG** `⇧⌘C` / **Copy SVG** `⌥⌘C` / **Copy IR**）、单文件另存为（SVG / PNG / PDF），以及开箱即用的 macOS `.dmg` / Linux `.tar.gz` / Windows `.zip` 原生桌面安装包。
  - `specdraw-core` 无痛编译至 `wasm32-unknown-unknown`（零 host import、零 `'unsafe-eval'`），[playground/](playground/) 开箱支持平移/缩放/自适应预览、流向模式切换、悬停依赖聚焦、复制 IR/SVG、下载 2× PNG/SVG 与实时 Mermaid 导入。

---

## 快速开始

### 1. 编译单二进制 CLI 并渲染图表

```bash
cargo build --release -p specdraw-cli

# 生成零告警起步模板（arch | mindmap | sequence | flowchart | class | er | state）
./target/release/specdraw init --kind arch --slug order-platform --out order.specdraw.yaml

# 执行排版 + A* 路由 + 全部 8 项确定性几何质检
./target/release/specdraw validate order.specdraw.yaml --strict

# 一次导出浅色/深色 SVG + 2x PNG + 矢量 PDF（也支持 --themes blueprint|academic|sketch|all）
./target/release/specdraw render order.specdraw.yaml \
  --out-dir ./exports \
  --formats svg,png,pdf \
  --themes both
```

### 2. 一键导入存量 Mermaid 图表

```bash
./target/release/specdraw import fixtures/mermaid/order-flow.mmd \
  --from mermaid \
  --out order-flow.specdraw.yaml \
  --strict
```

### 3. 通过 Stdio MCP + 开源 Skill 接入 AI Agent

将单文件零依赖的 `specdraw` 注册为 stdio MCP Server（适配 Claude Code / Cursor / Antigravity / Codex）：

```json
{
  "mcpServers": {
    "specdraw": {
      "command": "/path/to/specdraw",
      "args": ["mcp"]
    }
  }
}
```

内置 5 个 MCP 工具：`specdraw_schema`、`specdraw_init`、`specdraw_import`、`specdraw_validate`、`specdraw_render`。  
搭配仓库自带的开源 Agent Skill（[skills/specdraw/SKILL.md](skills/specdraw/SKILL.md)），即可实现 1–2 轮自愈出图闭环。

### 4. 启动 SpecDraw 原生桌面端（Dioxus 0.7）

可直接从 [GitHub Releases](https://github.com/specdraw/specdraw/releases) 下载原生 **SpecDraw** 桌面安装包（macOS Apple Silicon & Intel `SpecDraw-*.dmg`、Linux `SpecDraw-*.tar.gz` + `.desktop`、Windows `SpecDraw-*.zip`）或独立命令行/MCP 二进制（`specdraw-cli-*`），或从源码运行：

```bash
cargo run -p specdraw-studio -- fixtures/arch-engine.specdraw.yaml
```

### 5. 构建零后端浏览器 WASM Playground

```bash
./playground/build-wasm.sh
python3 -m http.server 8080 --directory playground
```

---

## 展示与 Release 实测性能

基于 Release 版 `specdraw`（约 14 MB 瘦身自包含单文件，零 Node.js / Chromium 依赖）实测：

| 图种 | 黄金样例 | 画布尺寸 | 交叉数 | 几何质检 | 纯 SVG 耗时 | 2× PNG + PDF |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| `arch` | [arch-engine.specdraw.yaml](fixtures/arch-engine.specdraw.yaml) | 1440×872 | 0 | 0 错 / 0 警 | **3.27 ms** | 140.47 ms |
| `mindmap` | [mindmap-roadmap.specdraw.yaml](fixtures/mindmap-roadmap.specdraw.yaml) | 1392×720 | 0 | 0 错 / 0 警 | **4.70 ms** | 58.94 ms |
| `sequence` | [sequence-self-heal.specdraw.yaml](fixtures/sequence-self-heal.specdraw.yaml) | 1408×1208 | 0 | 0 错 / 0 警 | **2.72 ms** | 78.57 ms |
| `flowchart` | [flowchart-ecommerce.specdraw.yaml](fixtures/flowchart-ecommerce.specdraw.yaml) | 1408×1960 | 0 | 0 错 / 0 警 | **17.95 ms** | 140.58 ms |
| `class` | [class-order-domain.specdraw.yaml](fixtures/class-order-domain.specdraw.yaml) | 1321×998 | 0 | 0 错 / 0 警 | **4.70 ms** | 156.40 ms |
| `er` | [er-saas-billing.specdraw.yaml](fixtures/er-saas-billing.specdraw.yaml) | 770×1342 | 0 | 0 错 / 0 警 | **4.06 ms** | 139.56 ms |
| `state` | [state-order-lifecycle.specdraw.yaml](fixtures/state-order-lifecycle.specdraw.yaml) | 905×1228 | 0 | 0 错 / 0 警 | **5.14 ms** | 71.57 ms |

完整 Mermaid 迁移对比与 5 套主题效果见 [docs/showcase/mermaid-vs-specdraw.md](docs/showcase/mermaid-vs-specdraw.md)。

---

## Workspace 架构边界

| Crate / 目录 | 职责 | 架构硬边界 |
| :--- | :--- | :--- |
| `crates/specdraw-core` | IR v0.1、Mermaid 导入器、`cosmic-text` 排版、7 图种布局、8px A* 路由与拐点、8 项几何质检、5 套主题、SVG/PNG/PDF/RGBA 渲染与 WASM 桥接 | 零 GUI / Dioxus 依赖；保持 `wasm32-unknown-unknown` 绿灯 |
| `crates/specdraw-cli` | 单二进制 `specdraw` CLI（`init`/`import`/`validate`/`render`/`schema`）与 stdio MCP Server（`mcp`） | 零外部进程 / Node.js / Chromium 依赖 |
| `crates/specdraw-studio` | 原生 **SpecDraw** 桌面端（Dioxus 0.7 + `dioxus-shadcn`，支持文件热重载、系统剪贴板导出、零高频 IPC 60fps JS 视口控制器） | 人工微调只写 `overrides`，不破坏语义层 |
| `skills/specdraw` | 开源 AI Agent Skill（`SKILL.md`、字段速查表与 7 类零告警样例） | 与 `specdraw-core` Schema 严格同步 |
| `playground/` | 零后端浏览器 WASM Playground（7 图种、5 主题、实时 Mermaid 导入、2× PNG 下载） | 严格兼容无 `'unsafe-eval'` CSP |

---

## 文档索引

- 愿景与演进路线：[docs/vision-and-roadmap.md](docs/vision-and-roadmap.md)
- 系统架构与阶段规划：[docs/architecture-and-phases.md](docs/architecture-and-phases.md)
- 统一声明式 IR v0.1 规格：[docs/ir-spec-v0.1.md](docs/ir-spec-v0.1.md)
- Mermaid vs SpecDraw 对比与迁移实战：[docs/showcase/mermaid-vs-specdraw.md](docs/showcase/mermaid-vs-specdraw.md)
- Open-Core 与可选 DSL 评估：[docs/open-core-and-dsl-assessment.md](docs/open-core-and-dsl-assessment.md)
- 上游 `dioxus-ui` 反哺台账：[docs/DIOXUS_UI_FEEDBACK.md](docs/DIOXUS_UI_FEEDBACK.md)
- 技术 Spike 实测报告：[01-text-and-svg-parity.md](docs/spikes/01-text-and-svg-parity.md) · [02-flowchart-layout-eval.md](docs/spikes/02-flowchart-layout-eval.md)

## 生态与致谢

- 桌面端 UI 组件基于开源组件库 [`dioxus-ui`（`dioxus-shadcn`）](https://github.com/dioxuspress/dioxus-ui) 构建；SpecDraw 在真实桌面场景中提炼出的通用工作台原语会持续反向贡献回 `dioxus-ui` 上游。
- 内置字体（`Inter`、`JetBrains Mono`、`Noto Sans SC`）遵循 SIL Open Font License 1.1 分发。

## 开源协议

基于 [MIT License](LICENSE) 开源。
