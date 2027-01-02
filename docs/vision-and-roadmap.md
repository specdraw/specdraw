# 目标、方案决策与演进路线 (`vision-and-roadmap`)

> 本文档定义 `SpecDraw` 项目的产品定位、架构选型决策（方案 A）、全仓 MIT 开源协议边界以及分阶段演进路线，是后续设计文档与 `TODOs.md` 的上游依据。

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
4. **全栈 MIT 开源 + 双向反哺 `dioxus-ui`**
   - 现成成熟的基础库直接复用；在 Rust 开源生态真正薄弱的环节（高审美多图种渲染、正交避障路由/标签放置、思维导图/时序图布局、AI 几何质检、确定性多源导入与语义 Diff）做出干净独立的可复用 crate，以 **MIT License** 完整开源。
   - 桌面端基于 Dioxus 0.7 与自研组件库 [dioxus-ui](https://github.com/dioxuspress/dioxus-ui)（`dioxus-shadcn`）构建，真实工程场景反向打磨并向其上游回馈通用能力。
   - 全部自研产出（核心引擎、CLI/MCP、桌面端 Studio、WASM Playground、VS Code 扩展、AI Skill 与文档）统一采用 MIT 协议，不拆分闭源商业分支。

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

### 当前版本（v1.2.x）明确不做与可执行重估条件

> 注：原列为延期项的 **Studio 界面中英文双语切换（`en` / `zh-CN`）与独立设置中心** 已在 Stage 11 (`v0.6.0`) 完整落地；**Mermaid 单向导入** 已覆盖 8 类主流语法并落地 `--enhance` 与 `--as-arch` 升格。当前仍坚持以下克制边界：

| 当前版本不做 | 为什么现在不做 | 可执行重估条件 |
| :--- | :--- | :--- |
| 自定义图表 DSL 与 CST 双向回写 | YAML + JSON Schema 已覆盖 AI 高准确率与人类可读性，避免陷入无损格式化回写黑洞（详见 [open-core-and-dsl-assessment.md](open-core-and-dsl-assessment.md)） | 当收集到 ≥20 条独立真实 Issue/反馈明确指出 YAML 书写冗长为主要痛点时，仅增加单向编译至 IR 的可选语法糖（微调仍存 sidecar `overrides`） |
| 以 Mermaid 作为核心 IR | 避免与 `mmdr`/`oxdraw` 同质竞争并被 Mermaid 表达力束缚 | 保持 Mermaid 仅作为单向增长导入入口（`import --from mermaid`） |
| ProcessOn 全功能自由矢量画笔（自由画框、贝塞尔锚点编辑、多用户实时协同） | 80% 精力会被画布底层吞噬且与 AI-First 声明式定位冲突 | 桌面端已覆盖空间锁定、端口直连、图形化连线与多选对齐；仅在真实用户高频编辑需求突破现有声明式边界后再评估 |
| 第 10 类以上长尾图种（如独立部署图 / 桑基图 / 柱状图） | 高频云原生节点形态已内聚进 `arch`/`flowchart`（`cloud`/`gateway`/`cache`/`user`），避免新增低复用布局维护面 | 单个新图种在社区收到 ≥10 条独立真实需求且无法被现有 9 大图种覆盖时再立项 |
| 闭源商业版 / 付费墙 / 账号体系 / 云端存储 | 项目全仓统一采用 MIT 开源协议，以本地优先、零后端、无账号摩擦为核心价值 | 不计划将已有或核心能力闭源；仅在社区自然出现托管协作平台诉求时作为独立外围服务评估 |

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
| **Stage 20** | `v0.11.1` Release `.vsix` 修复与学术/复杂流程图攻坚 | 修复 Release `.vsix` 归档解压缺陷，并基于真实学术论文绘图反馈强化缺字形门禁、子图分离、胶囊文本、CJK 均衡折行与短边标签避让 | `.vsix` CI 修复、`MISSING_GLYPH`（第 21 项诊断码）与 75 枚数学/希腊字形速查表、兄弟子图/外部节点迭代分离、胶囊圆角钳制与弦长内缩、零依赖 `shape_balanced`、短水平边 6px 紧贴标签与 `flowchart.legend` | 已交付（`v0.11.1`） |
| **Stage 21** | `v0.11.2` 全仓 MIT 合规、开源社区基建与多平台分发 | 统一全仓与全部发版产物的 MIT 协议与字体 OFL 声明，补齐开源健康文件、ARM64 Linux / Windows / 本机系统安装脚本、VS Code 高频零后端命令与 Studio 关于弹窗 | 全仓 MIT `LICENSE` + `THIRD_PARTY_NOTICES.md`、`CHANGELOG`/`CONTRIBUTING`/`SECURITY` + Issue/PR 模板、Linux ARM64 CLI + `install.ps1` + `install-local.sh`、VS Code 格式互转/导入/2× PNG、Studio 双语关于弹窗 | 已交付（`v0.11.2`） |
| **Stage 22** | `v0.12.0` 高 ROI 自动化与出版级引擎护城河深水区 | 补齐官方复用 GitHub Actions 与一键 MCP 注册，深化纯 SVG 上下标排版、自定义字体目录、项目级 `specdraw.toml`、正交总线捆绑路由、27 份高压几何基线锁与 Studio 模块化/一键 Auto-Fix | 端口微折弯与子图顶栏通道修复、`.github/actions/{setup-specdraw,md-check}` 与 `--register-mcp`、零依赖 `^{sup}`/`_{sub}`（SVG/PNG/PDF/PPTX）、`--font-dir`、`specdraw.toml`、拥塞感知正交总线路由与 27 份几何回归锁、Studio `ops`/`inspector` 拆分与 Lint 单步 Undo Auto-Fix | 已交付（`v0.12.0`） |
| **Stage 23** | `v0.13.0` Git-Native 视觉架构 Diff 全端闭环与分发破圈 | 将语义架构 Diff 贯通 WASM Playground、VS Code、CLI `--git`、PR 自动评论 Action 与桌面 Studio，并补齐 Homebrew / 插件市场条件化上架流水线 | `wasm_diff` + Playground 双栏 Diff 模式 + VS Code `diffWithGitHead`/`diffWithFile`、`specdraw diff --git <range>` 多源对象库对比引擎、`.github/actions/pr-diff` 幂等评论 Action、Studio 只读三色对比视图、Homebrew Formula/Cask 模板与 Secret 门控 Marketplace/Open VSX 上架 | 已交付（`v0.13.0`） |
| **Stage 24** | `v0.13.1` 全球/中国区高速分发、Apple 公证与 `specdraw.dev` 官网首发 | 打通 Apple Developer ID 签名公证、Cloudflare R2 高速镜像、Cloudflare Pages 官网落地页、Homebrew Tap 与双插件市场全自动上架，并沉淀可复现 AI Benchmark 与真实仓 Dogfooding 实测 | macOS `.dmg`/CLI 公证流水线、R2 `dl.specdraw.dev` 同步与自动回退安装器、Modular Playground + `https://specdraw.dev` 双语官网、VS Marketplace OIDC & Open VSX、15 题 AI Benchmark（`benchmarks/ai-diagram-eval/`）与端到端 Dogfooding 套件（`benchmarks/dogfooding-s24-5/`） | 已交付（`v0.13.1`） |
| **Stage 25** | `v0.14.0` Git-Native 架构图谱纵深与自定义扩展护城河 | 拓展 K8s / Protobuf / GraphQL 确定性导入与契约级破坏性 Diff、落地安全受限的团队自定义 SVG 图标目录，并定向清零 S24.5 Dogfooding 路由与学术发布待办 | `import --from k8s|proto|graphql` 与全契约破坏性 Diff（含 OpenAPI `DF-01` 闭环）、`CustomIconRegistry`（`--icon-dir` / `specdraw.toml` `icon_dir` / Studio 图标选择器，零 WASM 膨胀）、跨层跳边自动外走廊 + 轴向选择性走廊路由（`DF-02`/`DF-03` 交叉归零并锁入 29 份高压基线）与学术 Typst/LaTeX 指南 `docs/academic-export-guide.md` | 已交付（`v0.14.0`） |
| **Stage 26** | `v1.0.0` 稳定契约冻结与热点模块增量瘦身 | 冻结 `IR v1.0` 正式规范与 `0.1` 零警告兼容承诺、收敛 `specdraw-core` `1.x` Public Rust API 与 SemVer 门禁、沿真实职责边界拆解三大热点单文件并完成 `1.0.0` 全仓稳定版验收 | `docs/ir-spec-v1.0.md` + 幂等 `specdraw migrate` + `fixtures/compat/` 回归锁、`specdraw-core` 零 `usvg` 泄漏公共 API + Rustdoc 示例 + `scripts/check-semver.sh`、`routing`/`ir/validate`/`ui/actions` 模块化拆解与 `v1.0.0` 正式里程碑 | 已交付（`v1.0.0`） |
| **Stage 27** | `v1.2.0` 桌面扩展名默认打开闭环、CJK Diff 测宽与全端图标同步 | 打通 macOS Finder 双击 / Dock 拖放冷热启动接管、明确 `.specdraw` 专属 UTI 主权、修复 Diff CJK 胶囊测宽并同步全端统一品牌新图标 | 零轮询 `OpenFileQueue` + `Event::Opened` 接管与外部源码自动导入、macOS `UTExportedTypeDeclarations`（`.specdraw` `Owner` + Quick Look / 通用后缀 `Alternate`）、Linux `specdraw-mime.xml`、`TextEngine` CJK Diff 胶囊测宽与统一品牌图标 | 已交付（随 `v1.2.0` 发布） |
| **Stage 28** | `v1.2.0` 官网合规法务页、双档数字增强包与 Creem 上线 | 在保持全仓核心永久 MIT 开源的前提下，补齐 `specdraw.dev` 法务/退款页、免登录双档数字包与 Creem Merchant of Record 结账闭环 | `site/{terms,privacy}.html`、`#pricing` 双档数字增强包与 `scripts/package-digital-packs.mjs`、`.github/FUNDING.yml` 与公网 `specdraw.dev` Live Checkout 验收 | 已交付（随 `v1.2.0` 发布） |
| **Stage 29** | `v1.2.0` 零摩擦 WASM 宿主嵌入与静态 SEO 模板库 | 将零后端 `specdraw-core` WASM 引擎扩展至 Typst 与 Obsidian 宿主生态，并上线 24 份静态预渲染 SEO 模板库 | `typst-wasm` + `packages/typst/`（`@preview/specdraw`）、`wasm_export_pptx` + `editors/obsidian/` 插件 MVP、`specdraw.dev/templates/` 24 份双主题预渲染模板库与 `sitemap.xml`（Marketplace/MCP 目录提交见 `S29.4`） | 已交付主体（随 `v1.2.0` 发布） |
| **Stage 30** | `v1.2.0` 云原生/CI 逆向导入、渐进演示导出与轻架构合规门禁 | 拓展 Terraform/OpenTofu 与 GitHub Actions 确定性导入及破坏性 Diff，落地多页渐进高亮 `.pptx` 与声明式架构拓扑规则引擎 | `import --from terraform|gha` 与 IaC/CI 破坏性 Diff、`specdraw render --progressive` 多页渐进 `.pptx`/步进 SVG、`specdraw check-rules` + 9 工具 MCP `specdraw_check_rules` + `pr-diff` 合规门禁 | 已交付（随 `v1.2.0` 发布） |
| **Stage 31** | `v1.2.0` 零后端生态联动与信号驱动企业需求入口 | 沉淀跨自有工具矩阵零后端实战链路并在 `specdraw.dev` 上线零追踪企业/集成需求入口与可执行周度信号门槛台账 | `docs/ecosystem-integrations.md`（`CodeCard` / `DataOmni` / `DioxusPress` 端到端实测）、`specdraw.dev/#enterprise`、`.github/ISSUE_TEMPLATE/integration_request.yml` 与 `gh` + `jq` 可执行门槛台账（后端/Confluence 方向达标再触发） | 零后端阶段已交付（随 `v1.2.0` 发布） |

---

## 4. 全仓 MIT 开源协议边界与第三方字体声明

- **全部自研产出统一采用 [MIT License](../LICENSE)**：
  - `specdraw-core` 引擎 crate、统一声明式 IR v1.0 规范（`1.x` 全周期兼容 v0.1）、11 类多源确定性导入器、语义与契约级 Diff、渐进演示导出、架构规则门禁与可编辑 PPTX 导出
  - `specdraw-cli` 单文件 CLI 与 9 工具 stdio MCP Server
  - `specdraw-studio` 原生双语桌面工作台（含多选批量对齐分布与全量导出）
  - 零后端 WASM 在线 Playground、VS Code / Cursor 扩展（`.vsix`）、Typst WASM 插件（`packages/typst/`）、Obsidian 插件（`editors/obsidian/`）与开源 AI Agent Skill（`skills/specdraw/`）
- **第三方内置字体声明（[THIRD_PARTY_NOTICES.md](../THIRD_PARTY_NOTICES.md)）**：
  - 内置的 4 套开源字体（`Inter`、`JetBrains Mono`、`Noto Sans SC` GB2312 子集、`Maple Mono CN`）保持上游 **SIL Open Font License 1.1 (OFL-1.1)** 分发，并随源码 crate、桌面安装包、Playground 与 VS Code 扩展一并附带完整 OFL 声明。
