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
  - **`specdraw-core`**：统一声明式 IR v1.0 规范（全周期兼容 v0.1）、JSON Schema、9 类核心工程图布局器、33 枚纯 SVG 技术栈矢量图标、8px A* 正交避障路由器、21 项语义与几何质检门禁、5 套主题、11 类确定性导入器（Mermaid / Terraform / GitHub Actions / K8s / Protobuf / GraphQL / Docker Compose / Prisma / SQL / Cargo / OpenAPI）、语义与契约级 Diff、渐进演示导出、架构规则门禁、SVG / PNG / PDF / 原生可编辑 PPTX 导出与 WASM / Typst WASM 编译目标。
  - **`specdraw-cli` & `skills/specdraw`**：单二进制 CLI、9 工具 stdio MCP Server 与开源 AI Agent Skill。
  - **`specdraw-studio`**：原生中英双语 Dioxus 0.7 桌面工作台（含多选批量对齐分布、交互拐点、设置中心与全量导出）。
  - **`playground/` & `editors/vscode/`**：零后端 WASM 在线体验站与 VS Code / Cursor 扩展。
- **第三方内置字体**：4 套开源内置字体（`Inter`、`JetBrains Mono`、`Noto Sans SC`、`Maple Mono CN`）保持上游 **SIL Open Font License 1.1**，完整声明随所有分发包附带于 [THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)。

---

## 4. 与 `dioxuspress.dev` 生态的联动分发路径

1. **组件库反哺闭环（已完成）**：`dioxus-ui` PR [#35](https://github.com/dioxuspress/dioxus-ui/pull/35) 已合入 `main` 并随 `dioxus-shadcn 0.10.0` 发布至 crates.io；`crates/specdraw-studio/Cargo.toml` 已升级至 `dioxus-shadcn = "0.10"`，全面落地原生 `ContextMenuContent { anchor_point }`、`NumberInputSize::Sm` + `on_value_commit`、`command_fuzzy_score` 模糊排序与 `..attributes` 透传。
2. **在线体验与内容获客**：将 `playground/build-wasm.sh` 产出的纯静态包挂载至 `dioxuspress.dev` 独立演示页（零后端、无 `'unsafe-eval'` CSP 全兼容），配合 Mermaid 对比案例文章与 [docs/ecosystem-integrations.md](ecosystem-integrations.md) 实战链路作为开发者生态流量入口。

---

## 5. 商业化跃迁与企业集成信号门槛台账（`v1.x` 零后端评估契约）

### 结论（限定于 `v1.0.x`–`v1.2.x`）：**暂不自建账号、计费或托管后端**

- **当前定位**：SpecDraw 全套核心引擎、CLI、9 工具 MCP、Desktop Studio、VS Code 扩展、Typst / Obsidian 插件与 WASM Playground 永久保持 **MIT 开源免费**；自服务数字资产（`$9` Supporter Pack / `$19` Pro Template & Theme Pack）已由 Creem Merchant of Record 无后端承接，企业/团队集成意向由 `https://specdraw.dev/#enterprise`、`.github/ISSUE_TEMPLATE/integration_request.yml` 与 `support@specdraw.dev` 零追踪收集。
- **不在当前版本自建后端的原因**：在尚未观察到达到可执行门槛的真实外部付费/集成信号前，提前引入登录态、数据库、Webhook 或多租户后端会显著抬高维护成本与安全攻击面，却无法替代真实需求验证。

### 可执行周度信号核验台账

每周基于公开 GitHub Issues（标签 `integration-request`）、GitHub Discussions 与 `support@specdraw.dev` 邮件记录核验一次；统计时须遵守**数据去噪纪律**：按独立提交者账号 / 独立组织去重，严格剔除维护者自身创建的测试记录。

| 候选方向 | 对应阶段 | 最低启动门槛（全项满足才立项） | 架构底线 |
| :--- | :---: | :--- | :--- |
| **Confluence Cloud Forge 宏** | `S31.3` | 累计 `>= 10` 条独立用户/组织的 Confluence/Jira 嵌入诉求（或首轮推广收口后定向立项 2 周纯前端验证） | 直接复用 `specdraw_core.wasm`，零外部服务端渲染，图数据不出租户 |
| **SpecDraw Slides（品牌 `.pptx`）** | `S31.4` | `specdraw.dev` 月独立访客 `>= 5,000` **且** 累计 `>= 25` 条独立品牌幻灯片留资/询盘 | 优先无服务器极简形态，核心本地 `--progressive --formats pptx` 永久 MIT 免费 |
| **SpecDraw Cloud（免配 GitHub App）** | `S31.4` | `.github/actions/pr-diff` 获真实外部公开仓采纳 **且** 累计 `>= 15` 条独立托管 GitHub App 诉求 | 零向 `specdraw-core`/`cli`/`studio` 引入账号绑定或遥测 |
| **定制品牌主题与私有图标包** | 随需承接 | 单笔明确企业邮件询盘（`support@specdraw.dev`） | 仅交付合规静态 `specdraw.toml`、主题 Token 与安全清洗 SVG 图标包，不改开源核心协议 |

#### 可执行门槛校验命令（退出码 `0` 表示达标可重估，`1` 表示维持零后端）

```bash
# 统计公开仓去重后的独立外部提交者诉求数（自动剔除维护者账号，并按方向关键字分类）
gh issue list --repo specdraw/specdraw \
  --label integration-request --state all --limit 200 \
  --json number,title,body,author \
| jq -e '
  map(select(.author.login != "yuxuetr" and .author.login != "specdraw"))
  | {
      confluence: ([.[] | select((.title + "\n" + .body) | test("Confluence"; "i")) | .author.login] | unique | length),
      slides:     ([.[] | select((.title + "\n" + .body) | test("Slides|pptx"; "i")) | .author.login] | unique | length),
      cloud_app:  ([.[] | select((.title + "\n" + .body) | test("SpecDraw Cloud|GitHub App"; "i")) | .author.login] | unique | length),
      custom_kit: ([.[] | select((.title + "\n" + .body) | test("Custom Brand|Private.*Icon"; "i")) | .author.login] | unique | length)
    }
  | . as $counts
  | ($counts | debug)
  | ($counts.confluence >= 10) or ($counts.slides >= 25) or ($counts.cloud_app >= 15)
'
```

> 合并 `support@specdraw.dev` 私密邮件询盘时，按独立发件域名去重后与上表 `gh issue list` 计数相加；任何方向未达上述可执行门槛前，一律维持零新后端架构。
