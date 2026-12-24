# `SpecDraw` 项目工程规范与协作指南 (`AGENTS.md`)

> 本文件是 `SpecDraw` (`github.com/specdraw/specdraw`) 仓库的唯一工程约定入口。所有设计、编码、测试、上游反哺与提交均须遵守本规范。

---

## 1. 项目定位与文档索引（Document-First）

本项目采用**方案 A**：以**单一声明式 IR（YAML / JSON 无损双编码）**为唯一真相源，向上提供面向 AI Agent 的 **Skill + CLI / MCP + 确定性几何质检闭环**，向下以**纯 Rust 审美渲染引擎**驱动无头导出（SVG / PNG / PDF）与 **Dioxus 0.7 + `dioxus-ui` 桌面 Studio**。

动手改代码前先查阅以下真相源文档：
- 目标、架构决策与演进边界：[docs/vision-and-roadmap.md](docs/vision-and-roadmap.md)
- 系统架构、IR 分层与阶段规划：[docs/architecture-and-phases.md](docs/architecture-and-phases.md)
- `dioxus-ui` 上游反馈台账：[docs/DIOXUS_UI_FEEDBACK.md](docs/DIOXUS_UI_FEEDBACK.md)
- 当前任务进度清单：[TODOs.md](TODOs.md)

---

## 2. Workspace 架构边界（CRITICAL）

仓库采用最小三 Crate 布局，严禁破坏单向依赖关系：

| Crate / 目录 | 职责 | 硬性边界 |
| :--- | :--- | :--- |
| `crates/specdraw-core` | 声明式 IR、文本测量、多图种布局、A* 正交路由、几何质检、SVG/PNG/PDF/RGBA 渲染 | **零 Dioxus / 零桌面依赖**；必须保持可编译至 `wasm32-unknown-unknown`（光栅/PDF 可放 feature gate） |
| `crates/specdraw-cli` | 单文件 `specdraw` CLI（`init`/`import`/`validate`/`render`/`schema`）与 stdio MCP Server（`mcp`） | 不依赖 GUI / WebView / Node.js / Chromium；所有诊断支持机器可读 JSON 输出 |
| `crates/specdraw-studio` | Dioxus 0.7 Desktop 工作台，基于 `dioxus-shadcn` 渲染预览与交互微调 | 只读/编辑同一份 IR，人工微调仅写 `overrides`，不破坏 `diagram` 语义层 |
| `skills/specdraw` | 开源 AI Agent Skill（`SKILL.md` + 精炼语法参考 + 标准样例） | 与 `specdraw-core` Schema 和 `specdraw` CLI 子命令保持严格同步 |

---

## 3. 核心工程红线与代码规范

### 通用与 Rust 铁律
- **缩进**：全仓库默认使用 **2 空格缩进、禁用 Tab**（已在 `rustfmt.toml` / `.editorconfig` 中显式固化）。
- **生产代码禁 `unwrap()` / `expect()`**：必须使用 `?`、`match`、`if let`、`.ok_or*()` 或类型设计消除非法状态；仅测试代码与一次性原型/示例允许例外。
- **核心逻辑优先，拒绝过度抽象**：不为一个实现抽 trait/注册表/工厂；新增代码主体必须是直接产出功能的实现，不写空壳框架。
- **本地 HTTP 测试**：涉及 `reqwest` 访问本地测试端口时，测试客户端必须启用 `.no_proxy()`。

### 渲染与桌面交互红线
- **禁 `<foreignObject>`**：`specdraw-core` 输出的 SVG 必须为纯标准 SVG 图元，文本换行与定位由 `cosmic-text` + `fontdb` 统一计算，确保 CLI 导出（`resvg`/`svg2pdf`）与 Desktop `WKWebView` 像素误差 `< 4px`。
- **禁高频帧 Rust IPC**：`specdraw-studio` 画布的平移、缩放、节点与拐点拖拽过程必须在薄 WebView JS 视口控制器内通过 `setPointerCapture` + `requestAnimationFrame` + CSS `transform: matrix(...)` 执行，仅在 `pointerup` / 交互结束时向 Rust 发送一次语义提交。
- **无 Portal 与 `overflow-hidden` 适配**：`dioxus-ui` 的 `ResizablePanel` 使用 `overflow-hidden` 且无 DOM Portal；画布上下文 `ContextMenu` / `Popover` 必须挂载在 Transform 容器外，按视口坐标定位。
- **Dioxus 0.7 & CSP 纪律**：仅使用 Dioxus 0.7 API（严禁 0.5/0.6 旧 API）；Web/WASM 路径严禁依赖 `'unsafe-eval'`；优先复用 `dioxus-shadcn` 组件而非手写基础控件。

### 质检门禁纪律
- 每一条新增的几何/排版质检规则（`specdraw-core::lint`）都必须具备**反向验证测试**：构造必定违规的输入验证其报红，修复后验证其报绿。

---

## 4. 上游 `dioxus-ui` 协同与反哺规范

- 上游组件库：[github.com/dioxuspress/dioxus-ui](https://github.com/dioxuspress/dioxus-ui)（`dioxus-shadcn`）。
- **发现通用组件缺陷或缺失时**：
  1. 先在 [docs/DIOXUS_UI_FEEDBACK.md](docs/DIOXUS_UI_FEEDBACK.md) 登记 `FB-diagram-NNN` 并附最小复现证据。
  2. 确认属于通用 UI 能力（而非图表专属业务）后，集中在上游 `dioxus-ui` 走独立分支修复，并跑通其质量门禁（`cargo fmt --check`、`cargo clippy --workspace --all-targets --all-features -- -D warnings`、`cargo test --workspace --all-features`、`template_parity`、`npm run verify`）。
  3. 注意：公开仓 `dioxus-ui` 的 Commit 标题、正文与 PR 均使用**英文**，且严禁包含 `Co-Authored-By:`。
- **绝不**把图表画布、布局器、节点连线渲染器等业务组件放入 `dioxus-ui`。

---

## 5. 验证门禁（代码变更提交前必跑）

所有代码提交前必须通过：

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo check -p specdraw-core --target wasm32-unknown-unknown
cargo check -p specdraw-core --no-default-features --features wasm --target wasm32-unknown-unknown
node crates/specdraw-studio/tests/viewport_js_test.mjs
```

---

## 6. Git 分支、Commit 与 TODO 驱动纪律

- **分支策略**：严禁直接在 `main` 分支开发；每次任务从最新 `main` 切出 `feat/<kebab-case>` 或 `fix/<kebab-case>`。
- **Commit 格式**（严禁附带 `Co-Authored-By:`）：
  - 首行：英文 Conventional Commit 祈使句（`<type>(<scope>): <desc>`，≤72 字符，句尾无句号）。
  - 空行 + 中文 `- ` 逐条改动列表；使用 `HEREDOC` 传参防换行丢失。
- **TODO 驱动节奏**：
  - 严格按 `TODOs.md` 顺序推进；使用平铺复选框 `- [ ]` / `- [x]`，禁止嵌套子复选框，细节用无 `[ ]` 的缩进条目说明。
  - 每个任务完成并通过验证门禁后：先做原子 `git commit`，再将 `TODOs.md` 对应项更新为 `- [x] **ID** *(DONE)*: ...`。
  - `git push`、合并主干及破坏性 Git 操作须经用户明确确认。
