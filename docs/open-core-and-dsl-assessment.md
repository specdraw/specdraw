# Open-Core 演进与可选 DSL 评估报告 (`v0.3`)

> 本文档依据 [vision-and-roadmap.md](vision-and-roadmap.md) 与工程规范的“**评估先于动手、结论带当前版本限定、不做须给可执行重估条件**”原则，对 `SpecDraw` 完成 Stage 0–3 全部能力后的两项关键战略问题给出实证评估：
> 1. 是否在当前版本（`v0.3`）引入自研文本 DSL 语法糖？
> 2. 开源核心（MIT）与未来商业化（Pro / Team）的清晰边界与触发条件是什么？

---

## 1. 当前版本（`v0.3`）能力基线（已验证实测数据）

| 维度 | 当前状态（`v0.3`） | 验证依据 |
| :--- | :--- | :--- |
| **图种覆盖** | 7 类核心工程图：`arch`、`mindmap`、`sequence`、`flowchart`、`class`、`er`、`state` | 7 份黄金样例 + 7 份 CLI 模板均 0 错误/0 告警/0 交叉 |
| **视觉主题** | 5 套出版级主题：`editorial-light`、`editorial-dark`、`blueprint`、`academic`、`sketch` | 5 × 8 语义色板 × 4 连线全量通过 WCAG-AA 数学校验；35 组全量渲染通过 |
| **存量导入入口** | 单向 `import --from mermaid`（支持主流 `flowchart`/`graph` 与 `sequenceDiagram`） | CLI + MCP + WASM 均已打通，`fixtures/mermaid/` 语料 0 质检错误 |
| **交付形态** | 单文件 `specdraw`（含 stdio MCP）、Dioxus 0.7 Desktop Studio（零高频帧 IPC、内联 IR 编辑与原生文件/Mermaid 弹窗）、零后端 WASM Playground | 全仓 82 项自动化测试 + Node.js 零 IPC 仿真 + `wasm32` 编译门禁全绿 |
| **上游组件反哺** | `dioxus-ui` RFC 0085 落地，PR [#35](https://github.com/dioxuspress/dioxus-ui/pull/35) 已合入 `main` 并随 `dioxus-shadcn 0.10.0` 发版 | 上游 `npm run verify` + 480+ 测试 + `template_parity` 全绿，本仓已切回正式版 `0.10` |

---

## 2. 评估一：当前版本（`v0.3`）是否引入自研文本 DSL 语法糖？

### 结论（限定于 `v0.3`）：**不做自研文本 DSL**

#### 为什么在 `v0.3` 不需要
1. **核心消费者痛点已被更低成本方案解决**：
   - **AI Agent 路径**：强类型 `.specdraw.yaml` + `schemars` JSON Schema + `deny_unknown_fields` + 8 项确定性几何质检已实现 1–2 轮自愈零瑕疵成图；自造非标准 DSL 反而会在 LLM 预训练分布外引入语法幻觉，降低一次性合法率。
   - **存量手写用户路径**：`S3.1` 落地的 `specdraw import --from mermaid`（及 Playground 一键导入）已承接最广泛的存量手写图表习惯，无需用户学习新语法。
   - **可视化微调路径**：Desktop Studio 的拖拽坐标增量仅写入 `overrides`，与 `diagram` 语义层完全解耦；若引入文本 DSL，要么放弃无损双向写回，要么被迫维护完整的保格式 CST（Concrete Syntax Tree）解析与重构器，工程复杂度上升一个数量级却不增加渲染表现力。
2. **没有观察到 YAML 书写冗长阻碍采用的一手社区证据**：仓库尚未对外首发收集真实 Issue 反馈，此时提前投入 Lexer/Parser/Formatter/LSP 属于典型前期过早抽象。

#### 可执行重估条件（满足以下任一组合即启动单向编译 DSL Spike）
以下重估条件均可通过公开仓库统计命令量化检验，而非主观猜测：
1. **社区真实痛点门槛**：开源发布后，`gh issue list --label "syntax-ergonomics" --state all --json number | jq length` 达到 **`>= 20`** 个独立用户反馈，明确指出“手写 `.specdraw.yaml` 冗长”为主要采用阻力，**且**其中过半场景无法由 `import --from mermaid` 或 AI Agent 生成覆盖；
2. **形态约束（防掉入 CST 泥潭）**：即便触发重估，新 DSL 亦仅作为**单向编译至 IR 的前端语法糖**（类似 TypeScript → JS），人工微调始终落盘独立的 `.overrides.yaml` sidecar 文件，严禁在核心引擎中引入保格式双向回写负担。

---

## 3. 评估二：开源协议决策更新（`v0.11.x` 全仓统一 MIT）

> **协议更新（2026-12-28，Stage 21）**：早期 `v0.3` 曾评估将可编辑 PPTX 导出、语义架构 Diff 与桌面批量对齐分布留作未来商业 Pro 候选；在 `v0.5`–`v0.11.1` 迭代中，上述能力已全部直接落地在 MIT 开源主干内。经明确确认，**SpecDraw 全仓所有自研产出统一采用 [MIT License](../LICENSE)**（不设闭源商业版/付费墙）：

- **全部 MIT 覆盖范围**：
  - **`specdraw-core`**：统一声明式 IR v0.1 规范、JSON Schema、9 类核心工程图布局器、33 枚纯 SVG 技术栈矢量图标、8px A* 正交避障路由器、21 项语义与几何质检门禁、5 套主题、6 类确定性导入器（Mermaid / SQL / Prisma / Docker Compose / Cargo / OpenAPI）、语义架构 Diff、SVG / PNG / PDF / 原生可编辑 PPTX 导出与 WASM 编译目标。
  - **`specdraw-cli` & `skills/specdraw`**：单二进制 CLI、8 工具 stdio MCP Server 与开源 AI Agent Skill。
  - **`specdraw-studio`**：原生中英双语 Dioxus 0.7 桌面工作台（含多选批量对齐分布、交互拐点、设置中心与全量导出）。
  - **`playground/` & `editors/vscode/`**：零后端 WASM 在线体验站与 VS Code / Cursor 扩展。
- **第三方内置字体**：4 套开源内置字体（`Inter`、`JetBrains Mono`、`Noto Sans SC`、`Maple Mono CN`）保持上游 **SIL Open Font License 1.1**，完整声明随所有分发包附带于 [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)。

---

## 4. 与 `dioxuspress.dev` 生态的联动分发路径

1. **组件库反哺闭环（已完成）**：`dioxus-ui` PR [#35](https://github.com/dioxuspress/dioxus-ui/pull/35) 已合入 `main` 并随 `dioxus-shadcn 0.10.0` 发布至 crates.io；`crates/specdraw-studio/Cargo.toml` 已升级至 `dioxus-shadcn = "0.10"`，全面落地原生 `ContextMenuContent { anchor_point }`、`NumberInputSize::Sm` + `on_value_commit`、`command_fuzzy_score` 模糊排序与 `..attributes` 透传。
2. **在线体验与内容获客**：将 `playground/build-wasm.sh` 产出的纯静态包挂载至 `dioxuspress.dev` 独立演示页（零后端、无 `'unsafe-eval'` CSP 全兼容），配合 Mermaid 对比案例文章作为首批开发者流量入口。
