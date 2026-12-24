# Open-Core 演进与可选 DSL 评估报告 (`v0.3`)

> 本文档依据 [vision-and-roadmap.md](vision-and-roadmap.md) 与工程规范的“**评估先于动手、结论带当前版本限定、不做须给可执行重估条件**”原则，对 `diagram-arch` 完成 Stage 0–3 全部能力后的两项关键战略问题给出实证评估：
> 1. 是否在当前版本（`v0.3`）引入自研文本 DSL 语法糖？
> 2. 开源核心（MIT）与未来商业化（Pro / Team）的清晰边界与触发条件是什么？

---

## 1. 当前版本（`v0.3`）能力基线（已验证实测数据）

| 维度 | 当前状态（`v0.3`） | 验证依据 |
| :--- | :--- | :--- |
| **图种覆盖** | 7 类核心工程图：`arch`、`mindmap`、`sequence`、`flowchart`、`class`、`er`、`state` | 7 份黄金样例 + 7 份 CLI 模板均 0 错误/0 告警/0 交叉 |
| **视觉主题** | 5 套出版级主题：`editorial-light`、`editorial-dark`、`blueprint`、`academic`、`sketch` | 5 × 8 语义色板 × 4 连线全量通过 WCAG-AA 数学校验；35 组全量渲染通过 |
| **存量导入入口** | 单向 `import --from mermaid`（支持主流 `flowchart`/`graph` 与 `sequenceDiagram`） | CLI + MCP + WASM 均已打通，`fixtures/mermaid/` 语料 0 质检错误 |
| **交付形态** | 单文件 `diagram-cli`（含 stdio MCP）、Dioxus 0.7 Desktop Studio（零高频帧 IPC、内联 IR 编辑与原生文件/Mermaid 弹窗）、零后端 WASM Playground | 全仓 82 项自动化测试 + Node.js 零 IPC 仿真 + `wasm32` 编译门禁全绿 |
| **上游组件反哺** | `dioxus-ui` RFC 0085 落地，PR [#35](https://github.com/dioxuspress/dioxus-ui/pull/35) 已合入 `main` 并随 `dioxus-shadcn 0.10.0` 发版 | 上游 `npm run verify` + 480+ 测试 + `template_parity` 全绿，本仓已切回正式版 `0.10` |

---

## 2. 评估一：当前版本（`v0.3`）是否引入自研文本 DSL 语法糖？

### 结论（限定于 `v0.3`）：**不做自研文本 DSL**

#### 为什么在 `v0.3` 不需要
1. **核心消费者痛点已被更低成本方案解决**：
   - **AI Agent 路径**：强类型 `.darch.yaml` + `schemars` JSON Schema + `deny_unknown_fields` + 8 项确定性几何质检已实现 1–2 轮自愈零瑕疵成图；自造非标准 DSL 反而会在 LLM 预训练分布外引入语法幻觉，降低一次性合法率。
   - **存量手写用户路径**：`S3.1` 落地的 `diagram-cli import --from mermaid`（及 Playground 一键导入）已承接最广泛的存量手写图表习惯，无需用户学习新语法。
   - **可视化微调路径**：Desktop Studio 的拖拽坐标增量仅写入 `overrides`，与 `diagram` 语义层完全解耦；若引入文本 DSL，要么放弃无损双向写回，要么被迫维护完整的保格式 CST（Concrete Syntax Tree）解析与重构器，工程复杂度上升一个数量级却不增加渲染表现力。
2. **没有观察到 YAML 书写冗长阻碍采用的一手社区证据**：仓库尚未对外首发收集真实 Issue 反馈，此时提前投入 Lexer/Parser/Formatter/LSP 属于典型前期过早抽象。

#### 可执行重估条件（满足以下任一组合即启动单向编译 DSL Spike）
以下重估条件均可通过公开仓库统计命令量化检验，而非主观猜测：
1. **社区真实痛点门槛**：开源发布后，`gh issue list --label "syntax-ergonomics" --state all --json number | jq length` 达到 **`>= 20`** 个独立用户反馈，明确指出“手写 `.darch.yaml` 冗长”为主要采用阻力，**且**其中过半场景无法由 `import --from mermaid` 或 AI Agent 生成覆盖；
2. **形态约束（防掉入 CST 泥潭）**：即便触发重估，新 DSL 亦仅作为**单向编译至 IR 的前端语法糖**（类似 TypeScript → JS），人工微调始终落盘独立的 `.overrides.yaml` sidecar 文件，严禁在核心引擎中引入保格式双向回写负担。

---

## 3. 评估二：Open-Core 商业化边界与演进触发条件

### 3.1 永久开源核心（MIT，绝不回撤）
开源核心的目标是建立 **AI-Native 工程图的事实 IR 标准与出版级渲染口碑**：
- **`diagram-core`**：统一声明式 IR v0.1 规范、JSON Schema、7 类核心工程图布局器、8px A* 正交避障路由器、8 项几何质检门禁、5 套基础/扩展主题（Light / Dark / Blueprint / Academic / Sketch）、SVG / PNG / PDF 无头导出与 WASM 编译目标。
- **`diagram-cli` & `skills/diagram-arch`**：单二进制 CLI、stdio MCP Server、`import --from mermaid` 转换器与开源 AI Agent Skill。
- **`diagram-desktop` 基础版**：本地文件监听热重载、平滑画布视口、拖拽写入 `overrides`、大纲/属性/质检定位与单图导出。
- **零后端 WASM Playground**：静态部署至 GitHub Pages 或 `dioxuspress.dev`，零注册零成本体验与分享。

### 3.2 未来 Pro / Team 商业化候选边界（`v0.4+`，当前 `v0.3` 不实现）

| 候选能力 | 面向痛点 | 为何不进 MIT 核心 |
| :--- | :--- | :--- |
| **品牌主题编辑器 & 咨询/PPT 级高阶主题包** | 企业技术白皮书、咨询方案、发布会幻灯片需要统一 VI 色板与品牌字体打包 | 高度贴合商业交付与品牌规范，不阻塞开源工程师日常技术文档绘图 |
| **办公套件高保真双向互导（PPTX / Figma / Confluence / Notion）** | 企业团队将架构图嵌入可二次编辑的 PPT 幻灯片或设计系统 | 维护外部 SaaS/二进制格式协议成本高，典型企业付费场景 |
| **团队架构规范门禁与图库版本 Diff** | 中大型研发团队在 CI 中校验“禁止直连 DB / 必须经过网关”等组织架构红线并可视化架构演进 Diff | 依赖组织级策略引擎与 Git 历史对比工作流 |
| **Desktop 进阶交互编辑（批量对齐分布、局部注释图层、多画板演示模式）** | 高频架构师/布道师的深度精修工作台 | 基础预览+微调已在开源版完整可用，进阶画板效率工具天然适合 Pro 订阅 |

### 3.3 启动商业化开发的量化触发门禁（避免过早分散精力）
在以下**全部三项**可量化里程碑达成前，不开发任何付费墙、账号系统或云端存储：
1. **开源口碑门槛**：GitHub 仓库真实星标 `>= 1,000` 或 `crates.io` (`diagram-core` / `diagram-cli`) 月下载量 `>= 3,000`，且外部社区提交过至少 5 个非作者 PR / Bug 报告；
2. **核心稳定性门槛**：IR v0.1 在 3 个月内无破坏性 Schema 变更，CI 在 macOS/Linux/Windows 三端稳定发版（上游 `dioxus-ui` PR [#35](https://github.com/dioxuspress/dioxus-ui/pull/35) 已合入 `dioxus-shadcn 0.10.0` 并完成桌面端正式版依赖升级）；
3. **付费意愿验证门槛**：通过发布页 / Playground 收集到 `>= 30` 条明确指向上述 Pro 清单（如 PPTX 导出、企业品牌主题或团队架构规范检查）的真实询盘或候补登记。

---

## 4. 与 `dioxuspress.dev` 生态的联动分发路径

1. **组件库反哺闭环（已完成）**：`dioxus-ui` PR [#35](https://github.com/dioxuspress/dioxus-ui/pull/35) 已合入 `main` 并随 `dioxus-shadcn 0.10.0` 发布至 crates.io；`crates/diagram-desktop/Cargo.toml` 已升级至 `dioxus-shadcn = "0.10"`，全面落地原生 `ContextMenuContent { anchor_point }`、`NumberInputSize::Sm` + `on_value_commit`、`command_fuzzy_score` 模糊排序与 `..attributes` 透传。
2. **在线体验与内容获客**：将 `playground/build-wasm.sh` 产出的纯静态包挂载至 `dioxuspress.dev` 独立演示页（零后端、无 `'unsafe-eval'` CSP 全兼容），配合 Mermaid 对比案例文章作为首批开发者流量入口。
