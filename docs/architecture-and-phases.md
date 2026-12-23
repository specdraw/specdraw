# 系统架构与阶段任务规划 (`architecture-and-phases`)

> 本文档细化 `diagram-arch` 的系统架构、统一声明式 IR 分层设计、关键工程约束，以及 Stage 0 至 Stage 3 的任务阶段拆解与验收门禁。

---

## 1. Workspace 三 Crate 架构

遵循**高内聚、低耦合、沿真实变化边界切分**原则，仓库初期保持最小三 Crate 结构：

```mermaid
flowchart TD
    AI["AI Agent (Skill + MCP / CLI)"] -->|"YAML / JSON IR"| CLI["diagram-cli (CLI + stdio MCP)"]
    USER["Human Engineer"] -->|"Watch / Theme / Drag Overrides"| DESK["diagram-desktop (Dioxus 0.7 + dioxus-ui)"]
    CLI --> CORE["diagram-core (Pure Rust, Zero UI Dep, WASM-ready)"]
    DESK --> CORE
    CORE -->|"Diagnostics JSON"| AI
    CORE -->|"Pure SVG"| DESK
    CORE -->|"SVG / PNG (resvg) / PDF (svg2pdf)"| OUT["Artifacts & Docs"]
```

### 各 Crate 职责边界
1. **`crates/diagram-core`**（纯 Rust、零 Dioxus 依赖、支持 `wasm32-unknown-unknown`）
   - `ir`：强类型声明式 IR 数据模型、YAML/JSON 编解码、`schemars` 自动导出 JSON Schema、`overrides` 合并与校验。
   - `text`：基于 `cosmic-text` + `fontdb` + 内置轻量 CJK/Latin 字体的真实文本换行与尺寸测量。
   - `layout`：按图种解耦的布局引擎：
     - `arch`：12 列确定性分层泳道布局（继承并升维 `svg-arch-diagram`）。
     - `mindmap`：双向平衡 Tidy Tree（Walker / Reingold-Tilford）+ 有机贝塞尔分支曲线。
     - `sequence`：二维生命线扫描 + 激活条 + `alt`/`loop`/`opt` 组合片段 + 自调用与注释。
     - `flowchart`：Layered 拓扑排布（Stage 0 Spike 验证 `dagre` vs 自研）+ 子图嵌套容器。
   - `routing`：8px 网格 A* 正交避障路由器、端口自动分散、圆角折线、跨线桥（line-jump bridges）、无碰撞胶囊标签与步骤徽章放置。
   - `lint`：确定性几何与语义质检器（溢出余量、节点碰撞、穿节点连线、标签碰撞、禁用词、画布比例），输出结构化修复建议 JSON。
   - `render`：Design-System 级主题 Token 系统、语义节点绘制、纯标准 SVG 输出（禁用 `<foreignObject>`）、`resvg` 光栅化 PNG 与 `svg2pdf` 矢量 PDF 导出。
2. **`crates/diagram-cli`**（单二进制发布）
   - 子命令：`init`（按图种生成起步模板）、`validate`（内存级布局+路由+几何质检 JSON）、`render`（输出 Light/Dark SVG + PNG/PDF）、`schema`（导出 JSON Schema）、`mcp`（轻量 stdio MCP Server，暴露 `schema`/`validate`/`render` 工具）。
   - 仓库配套目录 `skills/diagram-arch/`：开源 AI Agent Skill（`SKILL.md` + 简洁语法速查 + 4 类图高质量样例）。
3. **`crates/diagram-desktop`**（Dioxus 0.7 Desktop + [dioxus-ui](file:///Users/hal/github/dioxuspress.dev/dioxus-ui)）
   - 工作台界面：复用 `dioxus-shadcn` 的 `Menubar`、`Resizable`、`Tree`、`Tabs`、`Command`、`Popover`、`ContextMenu`、`Slider`、`NumberInput`、`NativeSelect`/`Select`、`ThemeController`、`Sonner`。
   - 画布交互层：纯 SVG 渲染 + 薄 WebView JS 视口控制器（平移、滚轮缩放、节点拖拽预览，仅在 `pointerup` 回传语义坐标给 Rust 写入 `overrides`）。
   - 实时工作流：`notify` 监听 `.darch.yaml` / `.darch.json` 变更自动热刷新；质检告警列表点击高亮对应节点/边；一键导出 SVG/PNG/PDF。

---

## 2. 统一声明式 IR v0.1 概念分层

所有图种共享同一顶层契约，仅在 `diagram` 判别联合体中表达各自领域语义：

```yaml
version: "0.1"
meta:
  slug: "order-pipeline"
  title: "订单处理链路架构图"
  subtitle: "API 网关 → 编排服务 → 事务存储"
  caption: "图：订单处理链路架构图（接入层 → 编排层 → 存储层）"
  alt: "订单处理系统架构图，展示客户端请求经网关、编排服务落盘并异步广播的核心主链路"
  forbidden: []

theme:
  preset: "editorial-light"   # 同时支持 light / dark 预设与局部 token 覆盖
  palette: "default"

diagram:
  kind: "arch"                # v0.1 规划：arch | mindmap | sequence | flowchart
  # 各图种专属纯语义结构（仅描述“是什么与怎么连”，原则上不要求 AI 手算像素坐标）

overrides:                    # 可选：由 Desktop 交互精修产生，AI 编辑 diagram 时保留有效项
  nodes:
    order_svc: { dx: 16, dy: 0 }
  edges:
    e_retry: { src_side: "right", dst_side: "right", corridor: "right" }
```

### 设计原则
- **AI 只写语义，不算坐标**：`diagram` 字段默认不需要任何像素坐标；仅 `arch` 可选 `col`/`span` 网格提示用于垂直主链路对齐。
- **`overrides` 容错降级**：若 AI 删除或重命名了某节点，质检器仅发出 `ORPHAN_OVERRIDE` 警告而不报错阻断，Desktop 提供一键清理。
- **双格式等价**：`.darch.yaml` 与 `.darch.json` 互相转换不丢任何字段，MCP Tool 默认接收 JSON Object 并通过 `schemars` 输出严格入参定义。

---

## 3. 关键工程约束（防返工红线）

1. **像素一致性红线（禁 `<foreignObject>`）**
   - 所有输出 SVG 不得依赖浏览器 HTML 排版（`<foreignObject>`），统一由 `diagram-core::text` 计算多行换行与基线偏移后生成标准 `<text>`/`<tspan>`。
   - 打包一套开源无版权风险的轻量拉丁 + CJK 字体（或子集策略在 Spike 确认），确保无头 CLI (`resvg`/`svg2pdf`) 与 Desktop `WKWebView` 偏差 `< 4px`。
2. **Dioxus Desktop 画布性能红线（禁高频帧 IPC）**
   - 严禁在 `onpointermove` / `onwheel` 上逐帧通过 IPC 回调 Rust 触发 VDOM 重绘。
   - 平移、缩放、节点拖拽过程中的临时位移在薄 JS 视口控制器内使用 `setPointerCapture` + `requestAnimationFrame` + CSS `transform: matrix(...)` 完成；仅在 `pointerup` / 缩放结束时发送一次语义事件给 Rust（与 `dioxus-ui` `Resizable` 的 `on_resize_commit` 模式一致）。
3. **`dioxus-ui` 无 Portal 与 `overflow-hidden` 约束**
   - `dioxus-ui` 的 `ResizablePanel` 使用 `overflow-hidden` 且框架无 DOM Portal；画布上的 `Popover` / `ContextMenu` 必须挂载在带 CSS Transform 的画布容器之外，并通过视口绝对坐标锚定。
4. **`dioxus-ui` 双向反哺红线**
   - 凡属通用桌面组件缺陷或缺失（如 `ContextMenu` 坐标锚点、`NumberInput` 紧凑尺寸与 commit 回调、`ColorPicker`、`Toolbar`），先登记至 [DIOXUS_UI_FEEDBACK.md](file:///Users/hal/github/diagram-arch/docs/DIOXUS_UI_FEEDBACK.md)，按批次在上游 [dioxus-ui](file:///Users/hal/github/dioxuspress.dev/dioxus-ui) 修复并过其 `npm run verify`，**禁止在 `diagram-desktop` 中写脆弱的私有 hack 绕过，也禁止将绘图业务组件塞进 `dioxus-ui`**。

---

## 4. 任务阶段详细规划

### Stage 0：技术 Spike 与规格锁定（低成本证伪）
- **目标**：用最小可运行实验验证关键技术假设，再正式落盘核心实现，避免架构返工。
- **工作包**：
  1. **Spike A（文本与渲染一致性）**：用 `cosmic-text` + `fontdb` + `resvg` + `svg2pdf` 渲染含中英混排、代码等宽字、换行的测试 SVG，对比 `resvg` PNG 与 macOS `WKWebView` 渲染宽度误差（门禁：`< 4px` 且 0 裁切）。
  2. **Spike B（Flowchart 拓扑选型）**：用 15 节点含嵌套子图与长中文标签的真实样例实测 `dagre` crate（Apache-2.0），评估节点排布、子图边界与跨层边表现，形成“复用 `dagre` 拓扑 + 自研正交路由”还是“全自研分层布局”的书面结论。
  3. **IR v0.1 规格定稿与 Workspace 初始化**：输出正式 `docs/ir-spec-v0.1.md`、初始化三 Crate Cargo Workspace（配置 `.editorconfig` / `rustfmt.toml` / 开源协议）并跑通空骨架 CI 检查。
- **退出门禁**：两份 Spike 均留存可复现测试样例与量化结论；`cargo test --workspace` 与 `cargo check -p diagram-core --target wasm32-unknown-unknown` 通过。

### Stage 1：Pure-Rust 核心引擎 + CLI / MCP + AI Skill（`v0.1` 开源首版）
- **目标**：打透纯 Rust 渲染内核与 AI Agent 闭环，先拿出视觉上足以“一眼惊艳”的 4 类核心图与开源 Skill。
- **工作包**：
  1. **基础管线**：IR 解析/序列化、`schemars` Schema 导出、Design-System 主题引擎（Light / Dark + 语义色板）、`cosmic-text` 文本排版器、SVG/PNG/PDF 渲染输出。
  2. **正交路由与几何质检核**：8px 网格 A* 避障路由器（端口分散、圆角、跨线桥、胶囊标签、步骤徽章）+ 8 项确定性几何/文本质检门禁（输出结构化诊断 JSON）。
  3. **图种 1 — 架构分层图 (`arch`)**：12 列确定性泳道 + `card`/`queue`/`macro`/`kernel`/`container` 语义形状 + 主路径高亮（直接对标并超越现有 Python 版 `svg-arch-diagram`）。
  4. **图种 2 — 思维导图 (`mindmap`)**：双向平衡 Tidy Tree、渐细有机贝塞尔连线、分支色系自动继承、折叠与备注标签，对标 XMind/ProcessOn 审美水准。
  5. **图种 3 — UML 时序图 (`sequence`)**：生命线、同步/异步/返回消息、激活条、`alt`/`loop`/`opt` 组合框、自调用与便签。
  6. **图种 4 — 流程图 (`flowchart`)**：基于 Stage 0 选型的分层布局 + 嵌套子图 + A* 正交路由（覆盖开始/结束/处理/判断/数据/数据库等节点形状）。
  7. **CLI + MCP + AI Agent Skill + WASM Demo**：完成 `diagram-cli`（含 `mcp` stdio Server）、编写 `skills/diagram-arch/`、端到端实测 AI Agent 按 Skill 自检修复 1–2 轮成图，并验证 `diagram-core` 编译 WASM 浏览器渲染示例。
- **退出门禁**：4 类图标准样例集全部 0 质检告警；单图 SVG+PNG 渲染 `< 50ms`；AI Agent 端到端闭环实测通过。

### Stage 2：Dioxus 0.7 + `dioxus-ui` 桌面 Studio（`v0.2` 交互精修与组件反哺）
- **目标**：交付原生桌面精修工作台，让用户和 AI 围绕同一份 `.darch.yaml` 无缝协作，同时沉淀真实反馈反哺 `dioxus-ui`。
- **工作包**：
  1. **桌面工作台骨架**：用 `dioxus-shadcn` 搭建三栏可调工作台（左侧大纲树/文件切换、中间 SVG 视口、右侧主题/属性/质检面板）、命令面板与 `notify` 文件监听热重载。
  2. **流畅画布交互与 `overrides` 写回**：实现薄 WebView JS 平移/缩放/拖拽控制器 + 网格吸附与对齐参考线，`pointerup` 提交增量坐标写回 `overrides`；支持 Undo/Redo 栈。
  3. **可视化检查与导出工作流**：右键上下文菜单/悬浮属性条（严格位于 Transform 容器外）、点击质检告警自动定位聚焦对应节点/连线、一键导出双主题 SVG / 高清 PNG / 矢量 PDF。
  4. **上游 `dioxus-ui` 集中反哺**：复核 [DIOXUS_UI_FEEDBACK.md](file:///Users/hal/github/diagram-arch/docs/DIOXUS_UI_FEEDBACK.md) 中真实命中的阻塞项，向上游 [dioxus-ui](file:///Users/hal/github/dioxuspress.dev/dioxus-ui) 提交 RFC（如 RFC 0085）与通过 `npm run verify` 的高质量 PR。
- **退出门禁**：500 节点压力测试画布平移缩放流畅无明显掉帧；拖拽微调后外部修改语义文本仍保留有效 `overrides`；至少完成一轮 `dioxus-ui` 上游回馈闭环。

### Stage 3：生态扩展、增长入口与 Open-Core 准备（`v0.3+`）
- **目标**：扩大图种覆盖面与存量用户转化入口，准备对外推广与后续商业化基础设施边界。
- **工作包**：
  1. **Mermaid 单向导入入口 (`import --from mermaid`)**：支持常见 Mermaid 流程图与时序图一键转换为高审美 `.darch.yaml`，作为开源获客钩子。
  2. **扩展工程图种**：复用流程图分层布局核 + 专用卡片组件，低成本扩展 **UML 类图**、**ER 关系图**、**状态图**。
  3. **多风格主题扩展**：在核心 Light/Dark 之上增加蓝图风（Blueprint）、极简论文风（Academic）、手绘草图风（Sketch）验证主题扩展性。
  4. **社区发布与 Open-Core 评估**：整理对比案例（Mermaid vs `diagram-arch`）、WASM 在线体验站挂载方案（可与 `dioxuspress.dev` 联动），基于真实社区反馈评估 Pro 功能清单与是否引入可选 DSL 语法糖。
- **退出门禁**：Mermaid 样例集导入转换率与质检通过率达标；7 类核心工程图共享同一 IR 与主题系统无结构腐化。
