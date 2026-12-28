# 目标、方案决策与演进路线 (`vision-and-roadmap`)

> 本文档定义 `SpecDraw` 项目的产品定位、架构选型决策（方案 A）、开源与商业化边界以及分阶段演进路线，是后续设计文档与 `TODOs.md` 的上游依据。

---

## 1. 项目定位与核心目标

### 一句话定位
面向 AI Agent 与工程师的 **AI-Native 统一声明式工程图引擎（Pure Rust）+ 出版级审美渲染器 + Dioxus Desktop 精修工作台**。

### 四大核心目标
1. **同一份声明式 IR（Single Source of Truth）**
   - 统一承载 9 大核心工程图种（架构分层图 `arch`、C4 架构模型 `c4`、出版级甘特图 `gantt`、思维导图 `mindmap`、流程图 `flowchart`、UML 时序图 `sequence`、UML 类图 `class`、ER 关系图 `er` 与有限状态机 `state`）。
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

### 当前版本（v0.11.x）明确不做与可执行重估条件

> 注：原列为延期项的 **Studio 界面中英文双语切换（`en` / `zh-CN`）与独立设置中心** 已在 Stage 11 (`v0.6.0`) 完整落地；**Mermaid 单向导入** 已覆盖 8 类主流语法并落地 `--enhance` 与 `--as-arch` 升格。当前仍坚持以下克制边界：

| 当前版本不做 | 为什么现在不做 | 可执行重估条件 |
| :--- | :--- | :--- |
| 自定义图表 DSL 与 CST 双向回写 | YAML + JSON Schema 已覆盖 AI 高准确率与人类可读性，避免陷入无损格式化回写黑洞（详见 [open-core-and-dsl-assessment.md](open-core-and-dsl-assessment.md)） | 当收集到 ≥20 条独立真实 Issue/反馈明确指出 YAML 书写冗长为主要痛点时，仅增加单向编译至 IR 的可选语法糖（微调仍存 sidecar `overrides`） |
| 以 Mermaid 作为核心 IR | 避免与 `mmdr`/`oxdraw` 同质竞争并被 Mermaid 表达力束缚 | 保持 Mermaid 仅作为单向增长导入入口（`import --from mermaid`） |
| ProcessOn 全功能自由矢量画笔（自由画框、贝塞尔锚点编辑、多用户实时协同） | 80% 精力会被画布底层吞噬且与 AI-First 声明式定位冲突 | 桌面端已覆盖空间锁定、端口直连、图形化连线与多选对齐；仅在真实用户高频编辑需求突破现有声明式边界后再评估 |
| 第 10 类以上长尾图种（如独立部署图 / 桑基图 / 柱状图） | 高频云原生节点形态已内聚进 `arch`/`flowchart`（`cloud`/`gateway`/`cache`/`user`），避免新增低复用布局维护面 | 单个新图种在社区收到 ≥10 条独立真实需求且无法被现有 9 大图种覆盖时再立项 |
| 商业化付费墙 / 账号体系 / 云端存储 | 当前优先夯实开源口碑、审美标杆、crates.io/Playground 传播与 IR 标准 | 当开源稳定期后社区自然形成团队协作/企业集成需求（详见 [open-core-and-dsl-assessment.md](open-core-and-dsl-assessment.md)）再启动 Pro / Team |

---

## 3. 演进路线与交付状态

| 阶段 | 版本里程碑 | 核心目标 | 关键交付物 | 状态 |
| :--- | :--- | :--- | :--- | :--- |
| **Stage 0** | 选型与蓝图 | 用低成本实测消除高风险假设，锁定 IR v0.1 规格 | 字体/SVG parity Spike、`dagre` 实测报告、IR v0.1 规格、Cargo 3-crate 脚手架 | 已交付 |
| **Stage 1** | `v0.1` 开源首版 | 打造纯 Rust 审美核心 + AI Skill 闭环 | `specdraw-core`、`specdraw`（含 MCP）、开源 `SKILL.md`、4 类基础图种、WASM Playground | 已交付 |
| **Stage 2** | `v0.2` 桌面 Studio | 落地 Dioxus 0.7 + `dioxus-ui` 桌面精修工作台并反哺上游 | `specdraw-studio`（热重载、60fps JS 视口、拖拽写 `overrides`、检查器、导出）+ 上游 `dioxus-ui` RFC/PR | 已交付 |
| **Stage 3** | `v0.3` 生态增长 | 扩张高频工程图、多主题与 Mermaid 存量导入 | `import --from mermaid`、UML 类图/ER/状态图、5 套 WCAG-AA 主题、开源发布材料 | 已交付 |
| **Stage 4–12** | `v0.4`–`v0.6` 工业化打磨 | 桌面稳定功耗、品牌资产、空间锁定编图、图形化连线、中英双语设置、性能与 CLI/MCP 升级 | macOS `NSPasteboardTypePNG` 零闪退、`0.0%` 空闲 CPU、四端 `.dmg`/`.zip`/`.tar.gz`、全图种内联样式与自动强化、7 工具 MCP、200N 大图 3× 加速、`dioxus-shadcn 0.11.0` 上游闭环 | 已交付 |
| **Stage 13–15** | `v0.7.0` + `v0.8.0` | 补齐 C4/Gantt 与云原生形态，压缩 WASM 体积并上线语法高亮/深色/双语 Live Playground 与零摩擦 CLI 分发 | `c4`/`gantt` 图种与 `cloud`/`gateway`/`cache`/`user` 形态、WASM 瘦身至 `2.87 MiB`（gzip `1.01 MiB`）、GitHub Pages Live Playground + URL 分享与高亮/深色/双语、`cargo-binstall` + `install.sh`、`specdraw watch` / `completions` | 已交付（`v0.8.0`） |
| **Stage 16** | `v0.8.0` 校验护栏与文档/IDE 生态 | 强化 AI 确定性 IR 校验闭环、打通 Markdown/DioxusPress 文档管线与 VS Code 零后端扩展 | IR 校验器 2.0（精准行列/`Did you mean`/语义质量告警/拓扑摘要/`--fix`/`wasm_validate`/Agent Hook）、`.specdraw` 可选别名、`specdraw md`（`--write`/`--check`）、`editors/vscode` 扩展与 `v0.8.0` 全平台发版 | 已交付（`v0.8.0`） |
| **Stage 17** | `v0.9.0` 确定性代码/Schema 转图 | 让真实数据库/代码/接口规格确定性直出零幻觉出版级工程图 | `specdraw import --from auto`、SQL DDL → `er`、`Cargo.toml`/`cargo metadata` → `arch`/`c4`、OpenAPI 3.x → `sequence`/`arch` | 已交付（随 `v0.10.0` 发布） |
| **Stage 18** | `v0.10.0` 审美护城河与高价值导出 | 拉开出版级视觉质感差距并打通汇报级可编辑交付物 | 内置 33 枚纯 SVG `<path>` 技术栈图标库（`icon`）、27 份全 9 图种高压复杂大图回归与路由精修、原生可编辑 DrawingML `.pptx` 矢量导出 | 已交付（`v0.10.0`） |
| **Stage 19** | `v0.11.0` 多源生态闭环与语义架构 Diff | 补齐 Release/桌面/Playground 体验断层，扩展容器与 ORM 转图并落地 Git-Native 架构可视化 Diff | VS Code `.vsix` 自动化 Release + macOS 单机双 target 降并发、Studio/Playground 多源导入与图标样例对齐、`compose`（自动挂载技术栈图标）& `prisma` 导入器、`specdraw diff` + MCP + 三色高亮 Diff SVG | 已交付（`v0.11.0`） |
| **Stage 20** | `v0.11.1` Release `.vsix` 修复与学术/复杂流程图攻坚 | 修复 Release `.vsix` 归档解压缺陷，并基于真实学术论文绘图反馈强化缺字形门禁、子图分离、胶囊文本、CJK 均衡折行与短边标签避让 | `.vsix` CI 修复、`MISSING_GLYPH`（第 21 项诊断码）与 75 枚数学/希腊字形速查表、兄弟子图/外部节点迭代分离、胶囊圆角钳制与弦长内缩、零依赖 `shape_balanced`、短水平边 6px 紧贴标签与 `flowchart.legend` | 就绪待发（`v0.11.1`） |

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
