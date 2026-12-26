# 目标、方案决策与演进路线 (`vision-and-roadmap`)

> 本文档定义 `SpecDraw` 项目的产品定位、架构选型决策（方案 A）、开源与商业化边界以及分阶段演进路线，是后续设计文档与 `TODOs.md` 的上游依据。

---

## 1. 项目定位与核心目标

### 一句话定位
面向 AI Agent 与工程师的 **AI-Native 统一声明式工程图引擎（Pure Rust）+ 出版级审美渲染器 + Dioxus Desktop 精修工作台**。

### 四大核心目标
1. **同一份声明式 IR（Single Source of Truth）**
   - 统一承载多类工程图（架构分层图、思维导图、流程图、UML 时序图，及后续 UML 类图/ER 图/状态图）。
   - **语义层与人工微调层物理分离**：`diagram`（纯语义拓扑，由 AI Agent 或人类编写）与 `overrides`（可选坐标偏移、端口偏好、局部样式，由 Desktop 交互精修写入）解耦，避免 AI 重写结构时破坏人工排布。
   - **YAML / JSON 无损双编码**：默认 `.specdraw.yaml`（给 AI Skill 与人类阅读，省 token、无括号负担）与 `.specdraw.json`（给 MCP Tool 严格 Schema 校验），反序列化至完全一致的 Rust 强类型 IR。
2. **AI Agent 原生闭环（Skill + CLI + MCP + 几何质检）**
   - 提供一份结构精炼、开箱即用的开源 **AI Agent Skill**（规范、语法、反模式清单与典型样例），适配 Claude Code / Cursor / Antigravity / Codex 等主流 Agent。
   - 提供单文件零依赖 CLI 与 stdio MCP Server：除了渲染导出（SVG / PNG / PDF），还输出**确定性几何质检诊断 JSON**（文本溢出余量、节点重叠、穿节点连线、标签碰撞、画布长宽比失衡），让 AI Agent 在 1–2 轮内自动修复至 0 瑕疵。
3. **出版级视觉美学（对 Mermaid 默认效果降维打击）**
   - 借鉴并升维已有 `svg-arch-diagram` 技能验证过的视觉方法论：Design-System 级 Light/Dark 双主题、语义节点形状、主链路高亮（hot-path）、圆角正交避障路由 + 跨线桥（line-jump）+ 无碰撞胶囊标签、真实字体测量驱动的精确中英文（CJK+Latin）排版。
   - **Desktop 与 CLI 像素一致**：输出纯标准 SVG 图元（禁用 `<foreignObject>`），由纯 Rust 文本排版引擎统一计算换行与包围盒，保证桌面预览、CLI 导出 PNG/PDF 与文档嵌入效果一致。
4. **开源生态贡献 + 双向反哺 `dioxus-ui` + 稳健 Open-Core**
   - 现成成熟的基础库直接复用；在 Rust 开源生态真正薄弱的环节（高审美多图种渲染、正交避障路由/标签放置、思维导图/时序图布局、AI 几何质检）做出干净独立的可复用 crate，贡献开源社区并建立技术知名度。
   - 桌面端基于 Dioxus 0.7 与自研组件库 [dioxus-ui](https://github.com/dioxuspress/dioxus-ui)（`dioxus-shadcn`）构建，真实工程场景反向打磨并向其上游回馈通用能力。
   - 不急于求成：先把开源内核、审美标杆与基础工作台打磨扎实，待具备稳定基础能力后再按 Open-Core 路径推进商业化。

---

## 2. 方案选型决策（采用方案 A）

### 为什么选择方案 A（统一 YAML/JSON IR + Pure-Rust 审美引擎 + Dioxus Studio）
- **不选“以 Mermaid 为内核”（方案 B）**：纯 Rust Mermaid 渲染赛道已有 `mermaid-rs-renderer` (`mmdr`, ~1.9k★)、`oxdraw` (~2.4k★)、`ferrigura` 等成熟项目；正面重复既难建立差异化心智，又会被 Mermaid 分裂的语法与偏低的美学表达上限锁死。
- **不在第一天自造全新 DSL 语言（方案 C）**：在 IR 表达力与多图种审美尚未经过实战定型前，过早投入 Lexer/Parser/LSP/无损 CST 双向回写属于典型前期错配。
- **方案 A 的两阶段演进优势**：v0.x 用强类型 YAML/JSON IR 跑通最高 AI 准确率与无损双向微调；待核心引擎与审美口碑立住后，再在 IR 上方叠加增长入口（Mermaid 单向导入）与可选语法糖。

### 复用 vs 自研边界

| 类别 | 组件 / 能力 | 策略 | 理由 |
| :--- | :--- | :--- | :--- |
| **直接复用** | SVG → PNG / PDF | `resvg` + `usvg`、`svg2pdf` | 纯 Rust 事实标准，零 Chromium/Node 依赖，毫秒级导出 |
| **直接复用** | 中英文文本整形与测量 | `cosmic-text`（或 `parley`）+ `fontdb` | 彻底解决 CJK 排版溢出与跨端误差 |
| **直接复用** | 图结构 / Schema / CLI / MCP / 文件监听 | `petgraph`、`serde`、`schemars`、`clap`、`notify` | 成熟稳定，减少胶水代码 |
| **直接复用** | 桌面端 UI 壳与主题底座 | Dioxus 0.7 + `dioxus-shadcn` | 复用已有组件并双向反哺 |
| **Spike 验证后决策** | 通用有向图分层拓扑（Flowchart/UML Class） | 先测 `dagre` crate（Apache-2.0），按实测结果定夺 | 避免凭猜测重写 Sugiyama；若子图/排布不达标再自研精简版 |
| **核心自研（开源资产）** | 统一声明式 IR + 出版级主题渲染器 + 几何质检闭环 | 自研并保持 `specdraw-core` 零 UI 依赖 | 核心差异化壁垒，可编译 WASM 做在线 Playground |
| **核心自研（开源资产）** | 8px 网格 A* 正交避障路由 / 跨线桥 / 胶囊标签放置 | 自研（从 Python 工程化迁移至 Rust） | 填补现有 Rust layout crate 缺乏工程级正交路由的空白 |
| **核心自研（开源资产）** | 思维导图双向 Tidy Tree + UML 时序图 + 架构泳道布局 | 自研 | Rust 生态高质量专用布局稀缺，且视觉反差最大 |

### 当前版本（v0.x）明确不做与可执行重估条件

| 当前版本不做 | 为什么现在不做 | 可执行重估条件 |
| :--- | :--- | :--- |
| 自定义图表 DSL 与 CST 双向回写 | YAML + JSON Schema 已覆盖 AI 高准确率与人类可读性，避免陷入无损格式化回写黑洞 | 当 IR 稳定覆盖 ≥3 类图表，且收集到 ≥20 条真实使用/Issue 反馈明确指出 YAML 书写冗长为主要痛点时，仅增加单向编译 DSL（微调存 sidecar） |
| 以 Mermaid 作为核心 IR | 避免与 `mmdr`/`oxdraw` 同质竞争并被 Mermaid 表达力束缚 | Stage 1 三类图审美与质检稳定后，在 Stage 3 仅作为增长入口提供单向 `import --from mermaid` |
| ProcessOn 全功能自由矢量画笔（自由画框、贝塞尔锚点编辑、多用户实时协同） | 80% 精力会被画布底层吞噬且与 AI-First 声明式定位冲突 | Stage 2 桌面精修工作台交付并沉淀真实用户高频编辑需求清单后再评估 |
| Studio 界面中英文双语切换（UI i18n） | 图内文字已通过内置 `Noto Sans SC` 完整支持中英文混排；当前阶段聚焦核心画布编图与全图种语义交互打磨，过早抽词会引入高频维护摩擦 | 待 Stage 9 核心编图与检查器面板结构定型后，以零外部依赖静态双语字典（`en` / `zh-CN`）统一落地，并同步打磨明暗 5 套主题细节 |
| 商业化付费墙 / 账号体系 / 云端存储 | 雏形期优先建立开源口碑、审美标杆与 IR 标准 | 当核心引擎达到 v0.3+、具备 ≥5 类高频工程图与稳定桌面体验后启动 Open-Core 规划 |

---

## 3. 四阶段演进路线

| 阶段 | 版本里程碑 | 核心目标 | 关键交付物 | 退出门禁（可验证） |
| :--- | :--- | :--- | :--- | :--- |
| **Stage 0** | 选型与蓝图 | 用低成本实测消除高风险假设，锁定 IR v0.1 规格 | 字体/SVG  parity Spike、`dagre` 实测报告、IR v0.1 规格、Cargo 3-crate 脚手架 | 两个 Spike 产出量化数据结论；Workspace `cargo check/test` 绿灯 |
| **Stage 1** | `v0.1` 开源首版 | 打造纯 Rust 审美核心 + AI Skill 闭环，形成首波开源传播力 | `specdraw-core`、`specdraw`（含 MCP）、开源 `SKILL.md`、架构分层图/思维导图/时序图/流程图、WASM Playground Demo | 4 类图均通过 0 碰撞几何质检；CLI 渲染 `< 50ms`；AI Agent 按 Skill 1–2 轮生成零瑕疵图 |
| **Stage 2** | `v0.2` 桌面 Studio | 落地 Dioxus 0.7 + `dioxus-ui` 桌面精修工作台并反哺上游组件库 | `specdraw-studio`（监听热重载、平滑视口、拖拽写 `overrides`、大纲/属性/主题/质检面板、导出）+ `dioxus-ui` 上游 RFC/PR | 500 节点平移/缩放流畅无卡顿；拖拽微调后 AI 更新结构不丢有效覆盖；至少 1 批通用增强回馈 `dioxus-ui` |
| **Stage 3** | `v0.3+` 生态与 Open-Core | 扩张高频工程图与存量导入入口，沉淀开源生态与商业化切口 | `import --from mermaid`、UML 类图/ER 图/状态图、多套高阶出版风格、Open-Core 边界方案 | Mermaid 常见流程图/时序图一键导入通过质检；多风格主题一键切换无溢出 |

---

## 4. Open-Core 远期边界（先明确原则，不提前实现）

- **永久开源核心（建立生态标准与开发者口碑）**：
  - `specdraw-core` 引擎 crate、统一声明式 IR 规范与 JSON Schema
  - `specdraw` 单文件 CLI 与 MCP Server
  - AI Agent Skill 规范包与核心基础主题（Light / Dark）
  - 基础桌面预览/轻量微调/导出器与 WASM 在线 Playground
- **未来商业化方向（Pro / Team，v0.3+ 后启动）**：
  - 出版级 / 咨询风 / 手绘风 / 演示文稿高阶主题与组件样式库
  - 桌面端深度交互编辑、团队设计规范校验与自定义主题编辑器
  - 多工具生态互导（PPTX / Figma / Excalidraw / Confluence / Notion 同步）
  - 团队图库版本 Diff 与私有化部署能力
