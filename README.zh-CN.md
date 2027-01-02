<p align="left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/specdraw-logo-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/specdraw-logo-light.svg" />
    <img alt="SpecDraw — 声明式 IR · 纯 Rust 工程图引擎" src="assets/brand/specdraw-logo-light.svg" width="380" />
  </picture>
</p>

[English](README.md) | **简体中文**

[![CI](https://github.com/specdraw/specdraw/actions/workflows/ci.yml/badge.svg)](https://github.com/specdraw/specdraw/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/specdraw/specdraw?color=2563eb)](https://github.com/specdraw/specdraw/releases)
[![crates.io](https://img.shields.io/crates/v/specdraw-core.svg?label=crates.io)](https://crates.io/crates/specdraw-core)
[![官网与在线体验](https://img.shields.io/badge/Website-specdraw.dev-ea580c.svg)](https://specdraw.dev)
[![X (@specdraw)](https://img.shields.io/badge/X-%40specdraw-0f172a.svg)](https://x.com/specdraw)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.89%2B-orange.svg)](Cargo.toml)
[![Built with dioxus-ui](https://img.shields.io/badge/Desktop%20UI-dioxus--shadcn-0f172a.svg)](https://github.com/dioxuspress/dioxus-ui)

**AI-Native 统一声明式工程图引擎（纯 Rust）+ 单二进制 CLI 与 MCP Server + 原生 Dioxus 0.7 桌面端 + 零后端 WASM Playground 与 VS Code 扩展**

只需在 `.specdraw.yaml` 或 `.specdraw.json`（同时兼容 `.specdraw` 可选单后缀别名）中描述**纯语义拓扑**，彻底告别手算像素坐标。**SpecDraw** 将同一份声明式 IR 编译为出版级 **SVG、2× PNG、矢量 PDF 与原生可编辑 DrawingML PPTX**，内置 **9 大核心工程图种**、**33 枚纯 SVG 技术栈矢量图标**、**5 套 WCAG-AA 数学校验主题**与 **IR 校验器 2.0**（精准行列/`Did you mean` 语法纠偏、6 项 AI 语义质量检查、紧凑拓扑摘要 `summary`、确定性安全自修 `--fix` 及 **8 项确定性几何质检门禁**）——让 AI Agent（通过 `specdraw` CLI / `specdraw mcp` 搭配 Skill 与 `PostToolUse` 强制护栏 Hook）在 1–2 轮内自动修复至零碰撞、零漏画，同时让工程师在原生 **SpecDraw** 桌面应用或 VS Code / Cursor 中无缝精修与实时预览。

![SpecDraw 蓝图风架构图示例](docs/showcase/svg/arch-engine.blueprint.svg)

| 流程图（Mermaid 导入 · 浅色主题） | UML 类图（学术论文风） | 思维导图（手绘笔记风） |
| :---: | :---: | :---: |
| ![Flowchart](docs/showcase/svg/mermaid-imported-flow.light.svg) | ![Class](docs/showcase/svg/class-order-domain.academic.svg) | ![Mindmap](docs/showcase/svg/mindmap-roadmap.sketch.svg) |

| 云原生与 AI 技术栈图标（浅色主题） | C4 容器架构模型（浅色主题） | 甘特演进路线图（浅色主题） |
| :---: | :---: | :---: |
| ![Cloud AI Icons](docs/showcase/svg/arch-cloud-ai-icons.light.svg) | ![C4 Container](docs/showcase/svg/c4-ecommerce-containers.light.svg) | ![Gantt Roadmap](docs/showcase/svg/gantt-release-roadmap.light.svg) |

---

## 核心特性

- **单一真相源（正式冻结 IR v1.0，100% 兼容 v0.1）**：YAML（`.specdraw.yaml`）与 JSON（`.specdraw.json`）无损双编码，全量启用 `deny_unknown_fields` 与 Draft 2020-12 JSON Schema 导出（`schemars`），提供保留注释的幂等 `specdraw migrate` 升级命令；语义拓扑层（`diagram`）与交互微调层（`overrides`）物理分离。
- **9 大高频工程图种**：
  - `arch` — 12 列水平分层架构泳道，支持 10 类语义形状（`card` / `queue` / `macro` / `kernel` / `database` / `container` / `cloud` / `gateway` / `cache` / `user`）与主链路高亮
  - `c4` — C4 软件架构模型（Context / Container / Component），内置人物、内外部系统、容器、数据库、队列形态、虚线系统边界、技术栈标签与协议标注连线
  - `gantt` — 出版级甘特图与工程演进路线图，支持分组泳道、公历时间轴表头、任务进度条、菱形里程碑、前置依赖箭头与今日基线
  - `mindmap` — 双向平衡 Tidy Tree、渐细有机贝塞尔丝带、`+N` 折叠徽标与跨分支 A* 关联线
  - `sequence` — UML 生命线、激活条、自调用、嵌套 `alt`/`opt`/`loop`/`par`/`critical`/`break` 组合片段、注释块与阶段分隔线
  - `flowchart` — `dagre` 复合嵌套子图 + 环路 + 12 类语义形状（含云原生 `cloud` / `gateway` / `cache` / `user`）+ 8px 网格 A* 正交避障路由
  - `class` — 分栏 UML 类 / Trait / 接口 / 枚举卡片、标签式包容器与标准 UML 关系箭头
  - `er` — 数据库表卡片（`PK`/`FK`/`UK` 徽标与斑马纹行）及乌鸦脚（Crow's-Foot）基数标记（`||`、`o|`、`|<`、`o<`）
  - `state` — 有限状态机，支持初始实心点（`●`）、终态牛眼（`◉`）、条件菱形（`◇`）、复合状态区域与右侧自环
- **33 枚内置纯 SVG 技术栈图标（`icon`）+ 团队自定义本地 SVG 图标目录（`--icon-dir`）与 5 套 WCAG-AA 校验主题**：在 `arch`、`flowchart` 与 `c4` 节点支持通过 `icon` 挂载 33 枚 24×24 纯 `<path>` 技术栈图标，或通过 `--icon-dir` / `specdraw.toml` `icon_dir` 加载经安全清洗（禁 `<script>`/`<foreignObject>`/外链、零 WASM 膨胀）的团队私有 `.svg` 图标目录，自动归一化至 24×24 并自适应 `editorial-light`、`editorial-dark`、`blueprint`、`academic` 与 `sketch` 全 5 套主题配色。
- **原生可编辑矢量 `.pptx` 导出（`--formats pptx`）**：纯 Rust ECMA-376 PresentationML + DrawingML 导出器将语义节点、泳道、正交折线、原生 PowerPoint 箭头 / UML 与乌鸦脚矢量端头、技术栈图标及分组多行文本框直接映射至 16:9 幻灯片（零位图光栅化，可在 PowerPoint / Keynote / WPS 中直接选中编辑文字与图形，并放于可选 feature gate 保持 WASM 零增量）。
- **零 `<foreignObject>` 跨端像素一致、内联上下标（`^{sup}`/`_{sub}`）与自定义字体目录（`--font-dir`）**：内置 5 款 SIL OFL 1.1 字体（`Inter`、`JetBrains Mono`、GB2312 子集 `Noto Sans SC`）由 `cosmic-text` 统一测量换行，CLI `resvg` PNG、`svg2pdf` 矢量 PDF、浏览器与 macOS `WKWebView` 实测误差 `<= 1.06px`；内置零依赖轻量内联上下标（`^{sup}`/`_{sub}`）输出纯 SVG `<tspan>` 基线与 PowerPoint DrawingML 上下标，支持 `--font-dir <DIR>` 扩展本地 `.ttf`/`.otf`/`.ttc` 字体与项目级 `specdraw.toml` 统一配置（`CLI > IR > specdraw.toml > 默认值`）。
- **IR 校验器 2.0、8px 网格 A* 正交总线路由与 29 份高压几何基线锁**：拥塞感知正交总线捆绑路由、跨多层跳边自动外走廊选择、轴向选择性内画布外走廊路由、极坐标径向端口排序、目标端口朝向避让、直通 Z 通道最小交叉搜索、LR/RL 垂直自环、圆角折线、跨线桥、避障胶囊标签与自定义拐点；提供精准 `line`/`column`、`field_path` 与 `Did you mean` 语法纠偏、6 项 AI 语义质量检查、紧凑拓扑摘要 `summary`、安全自修 `specdraw validate --fix` 与桌面端一键 Auto-Fix，以及 8 项几何质检门禁，全 9 图种 29 份高压复杂大图回归库（`fixtures/stress/`）100% 0 错 0 警并锁定确定性几何指标基线，通过 200 节点 Release `~20ms` 性能基准。
- **Markdown 围栏管线（`specdraw md`）与学术论文发布指南**：直接在 Markdown / README / DioxusPress / mdBook 文档内编写 ```` ```specdraw ```` 代码块；`specdraw md --write` 按内容哈希增量生成 `.light.svg`/`.dark.svg` 并自动回写 `<picture>` 或 DioxusPress `ZoomableDiagram` 原生图片语法，`specdraw md --check` 作为只读 CI 门禁拦截过期或违规图表（详见 [docs/markdown-and-dioxuspress.md](docs/markdown-and-dioxuspress.md) 与学术 Typst / LaTeX + `pdffonts` 字体嵌入核验指南 [docs/academic-export-guide.md](docs/academic-export-guide.md)）。
- **零后端 VS Code / Cursor 扩展（`editors/vscode/`）**：直接复用 `specdraw_core.wasm`（`wasm_validate` + `wasm_render`）与 `specdraw.schema.json`，开箱支持 YAML/JSON 字段补全、Markdown ```` ```specdraw ```` 语法高亮注入、实时行列波浪线诊断及跟随 VS Code 明暗主题的严格 CSP 侧边实时预览与点击节点跳转源码。
- **确定性多源导入管线（`import --from auto|mermaid|sql|cargo|openapi|compose|prisma|k8s|proto|graphql|terraform|gha`）**：
  - **Terraform / OpenTofu → 架构图 / C4 模型（`terraform`）**：纯 Rust 零新依赖解析 HCL2 与 `.tf.json`（`resource`/`data`/`module`/`locals`/`variable`/`output`、显式 `depends_on` 与 `${...}` 隐式引用），PR Diff 自动标记删除有状态资源与放宽 `0.0.0.0/0` 安全组公网端口为破坏性变更。
  - **GitHub Actions → 流程图 / 架构图（`gha`）**：解析 `.github/workflows/*.{yml,yaml}`（`on`、`jobs`、`needs` 传递约简 DAG、`strategy.matrix`、`if:` 与 `environment:` 部署审批门禁），自动标出删减触发器与安全门禁的破坏性变更。
  - **Mermaid 导入与升格（`mermaid`）**：一键将主流 Mermaid `flowchart`/`graph`（支持 `classDef`/`class`/`style`/`linkStyle`、无损端头与 v11 `@{ shape: ... }` 云原生形态）、`sequenceDiagram`、`mindmap`、`classDiagram`、`erDiagram`、`stateDiagram-v2`、`C4*` 与 `gantt` 转为规范 `.specdraw.yaml`，支持 `--enhance` 与 `--as-arch` / `specdraw convert --to arch`。
  - **Kubernetes 清单 → 架构图 / C4 模型（`k8s`）**：零依赖解析多文档 YAML / JSON / `List`（`Ingress`/`Service`/`Deployment`/`StatefulSet`/`DaemonSet`/`CronJob`/`ConfigMap`/`PVC`），按 `namespace` 分组、自动推导 selector/Ingress/ConfigMap/PVC/DNS 连线并自动匹配技术栈图标。
  - **Protobuf 与 GraphQL Schema → 类图 / ER 图 / 时序图（`proto` / `graphql`）**：零依赖解析 `.proto`（`service`/`rpc`/`message`/`oneof`/`map`/`enum`）与 `.graphql`/`.gql` SDL（`type`/`interface`/`union`/`input`/`enum`/`Query`/`Mutation`/`Subscription`），支持 `--to class`（默认）、`--to er` 与 `--to sequence` 三种投影。
  - **SQL DDL → ER 图（`sql`）**：零依赖纯 Rust 解析 PostgreSQL、MySQL/MariaDB 与 SQLite 建表脚本（`CREATE TABLE`、`ALTER TABLE`、`CREATE UNIQUE INDEX`、表列 `COMMENT` 与多 Schema 分组），自动推导乌鸦脚基数（`1:1`、`1:0..1`、`0..1:0..1`、`1:0..*`、`0..1:0..*`）并识别 M:N 中间关联表。
  - **Prisma Schema → ER 图（`prisma`）**：零依赖解析 `schema.prisma`（`datasource`、`enum`、`model`、`view`、`@id`、`@unique`、`@relation`、`@@id`、`@@unique`、`@@schema`），确定性推导乌鸦脚基数与隐式 M:N 关系。
  - **Docker Compose → 架构图 / C4 模型（`compose`）**：解析 `docker-compose.yml` / `compose.yaml`（`services`、`image`、`build`、`ports`、`depends_on`、`networks`、`volumes`），直出 `arch` 分层图或 `c4` 容器图，并按镜像名自动挂载 33 枚内置技术栈矢量图标（`envoy`/`nginx`/`rust`/`python`/`llm`/`kafka`/`redis`/`postgres`/`vector` 等）。
  - **Cargo → 架构图 / C4 模型（`cargo`）**：解析 `cargo metadata --format-version 1` JSON（完整或 `--no-deps`）与 Workspace/单包 `Cargo.toml`，生成无环拓扑分层 `arch` 图或虚线边界 `c4` 容器图（`--to c4`），内置跨层传递外部依赖剪枝与长尾折叠卡片。
  - **OpenAPI 3.x → 架构图 / 时序图（`openapi`）**：解析 OpenAPI 3.0/3.1 YAML/JSON 的 `servers`、`tags`、`securitySchemes`、`paths` 与 `components.schemas`，支持按 Tag 直出 `arch` 总览图或按端点直出带编号 `sequence` 调用时序图（`--to sequence`）。
- **确定性语义架构 Diff 与 Git-Native PR 审阅（`specdraw diff` / `--git <range>` + MCP `specdraw_diff` + `wasm_diff`）**：跨全 9 类图种对比两份 IR 文档、外部架构源（`--from`）或 Git 版本区间（`--git main...HEAD`，直读 Git 对象库中的 `.specdraw.{yaml,json}`、K8s 清单、`.proto`、`.graphql`、`.sql`、`schema.prisma`、Docker Compose、`openapi.yaml`、`Cargo.toml` 与 `.mmd`），自动忽略空白排版与视觉 `overrides`，精准识别增删改分组/节点/表字段/K8s 服务端口/OpenAPI 端点/Protobuf RPC 与 tag/GraphQL 字段并标记破坏性变更（`--fail-on-breaking`），一键生成绿/琥珀/红三色高亮纯 SVG 变更图，并打通 WASM Playground、VS Code、Desktop Studio 与 `.github/actions/pr-diff`。
- **统一连线视觉样式、空间锁定、流向动效与 60fps 交互拐点**：
  - 任意连线支持内联配置 `line_style`（`solid`/`dashed`/`dotted`/`thick`）、对称 `start_marker` / `end_marker`（含 UML 与乌鸦脚共 12 种端头）、语义 `tone` 或 `#RRGGBB` `color`（按 `override > inline > semantic default` 解析）。
  - 内置 SVG 依赖流向脉冲动画（桌面端默认 `悬停`，Playground 默认 `Auto`，支持 `悬停 / 自动 / 全部 / 仅标记 / 关闭` 切换，遵循 `prefers-reduced-motion`，且导出 PNG/PDF 保持 100% 静态清晰）。
  - 增删连线与节点前自动以向后兼容的 `overrides.nodes.<id>.{x, y}` 冻结节点坐标实现 `0px` 零漂移，搭配一键 `Auto-Layout` 与 60fps 交互连线拐点拖拽（`overrides.edges[*].waypoints`）。
- **原生 Dioxus 0.7 桌面端与零后端 WASM Playground**：
  - **SpecDraw 桌面端**（`crates/specdraw-studio`，基于 Dioxus 0.7 与 [`dioxus-shadcn`](https://github.com/dioxuspress/dioxus-ui)）提供原生**中英双语（简体中文 / English）**三栏工作台：独立设置中心（`设置 ⌘,`：语言切换、窗口明暗外观与文档主题解耦、内置 `Maple Mono CN` / 自定义代码字体与字号、本地图表字体目录）、非破坏性 `specdraw.toml` 项目配置预览、Lint 面板单步可撤销一键 **Auto-Fix**、双侧栏折叠与 Zen 专注模式（`⌘[` / `⌘]` / `⌘\`）、拖拽打开与持久化 Recent Files、文件热重载、IR 与 Mermaid 语法高亮编辑器（含画布 ↔ 源码行定位与防抖 Auto-Apply）、节点 4 向端口直连与边端点拖拽改连/断线、真实 SVG 图形化连线构建器与技术栈图标选择器、5 类紧凑右键菜单、`Shift+Click`/`Shift+Drag` 多选批量拖拽与 6 向对齐/等距分布、macOS 触控板双指平移与捏合/`⌘+滚轮` 缩放、纯 SVG 缩略导览图（`M`）、后台非阻塞 **拷贝 2× PNG**（`⇧⌘C`）与批量多主题导出、系统剪贴板复制 SVG/IR、单文件另存为（SVG / PNG / PDF / 可编辑 PPTX）及 macOS `.dmg` / Linux `.tar.gz` / Windows `.zip` 安装包。
  - `specdraw-core` 无痛编译至 `wasm32-unknown-unknown`（优化后 `3.44 MiB` / gzip `1.23 MiB`、严守 `< 4 MiB` 预算，零 host import、零 `'unsafe-eval'`），直接体验 **[在线 WASM Playground](https://specdraw.dev/playground/)**（官网 **[specdraw.dev](https://specdraw.dev)**，源码见 [playground/](playground/)）：内置 YAML/JSON/Mermaid 语法高亮、行号槽与错误行标红、明暗双态界面与中英双语切换、YAML ↔ JSON 无损互转、零后端双栏 **架构 Diff 对比模式**（`wasm_diff` 三色高亮与破坏性告警）、全 9 类图种、平移/缩放/自适应预览、点击节点定位源码、本地文件拖入、流向模式切换、悬停依赖聚焦、Mermaid 导入（含 Auto-Enhance 与 Flowchart → Arch 升格）、零后端 **Share Link** URL Hash 压缩分享、复制 IR/SVG 与字体一致的 2× PNG/SVG 下载。

---

## 快速开始

### 1. 安装单二进制 CLI 并渲染图表

```bash
# 预编译二进制免编译安装（Homebrew Tap / cargo-binstall / SHA-256 校验脚本）
brew install specdraw/tap/specdraw          # macOS / Linux CLI 与 Shell 补全
# macOS 原生桌面端：brew install --cask specdraw/tap/specdraw
# 或 cargo-binstall：cargo binstall specdraw-cli
# macOS (arm64/x86_64) & Linux (x86_64/arm64)（默认走 Cloudflare R2 中国区高速镜像，异常自动回退 GitHub Releases，或传 SPECDRAW_MIRROR=github）：
# curl -fsSL https://dl.specdraw.dev/install.sh | sh
# Windows (PowerShell)：
# irm https://dl.specdraw.dev/install.ps1 | iex
# 或通过 crates.io 源码安装：cargo install specdraw-cli

# 生成零告警起步模板（arch | c4 | gantt | mindmap | sequence | flowchart | class | er | state）
specdraw init --kind arch --slug order-platform --out order.specdraw.yaml

# 执行 IR + AI 语义质量 + 排版 + A* 路由 + 8 项几何质检（支持多文件批量与安全 --fix 自修）
specdraw validate order.specdraw.yaml --strict
specdraw validate order.specdraw.yaml --fix --in-place --strict

# 一次导出浅色/深色 SVG + 2x PNG + 矢量 PDF + 可编辑 PPTX（也支持 --themes blueprint|academic|sketch|all 或 --stdout 管道输出纯 SVG）
specdraw render order.specdraw.yaml \
  --out-dir ./exports \
  --formats svg,png,pdf,pptx \
  --themes both

# 扫描 Markdown / DioxusPress 文档中的 ```specdraw 围栏并增量生成双主题 SVG 与 CI 校验
specdraw md docs/ README.md --write --strict
specdraw md docs/ README.md --check

# 规范化 YAML/JSON 格式并原地清理孤立 overrides
specdraw fmt order.specdraw.yaml --prune-overrides --in-place

# 事件驱动监听文件并在保存时毫秒级防抖重渲染（跨保存复用单引擎）
specdraw watch order.specdraw.yaml --out-dir ./exports --formats svg --themes both

# 生成主流 Shell 自动补全脚本（bash | zsh | fish | powershell）
specdraw completions zsh > ~/.zsh/completions/_specdraw
```

### 2. 确定性多源导入与语义架构 Diff（`--from auto` & `specdraw diff`）

```bash
# 按内容签名与后缀自动探测格式（mermaid | terraform | gha | k8s | proto | graphql | sql | prisma | compose | cargo | openapi）
specdraw import fixtures/mermaid/order-flow.mmd --enhance --out order-flow.specdraw.yaml --strict
specdraw import fixtures/terraform/aws-vpc-stack.tf --out tf-arch.specdraw.yaml --strict
specdraw import fixtures/gha/ci-cd-release.yml --out gha-flow.specdraw.yaml --strict
specdraw import fixtures/k8s/cloud-ai-platform.k8s.yaml --out k8s-arch.specdraw.yaml --strict
specdraw import fixtures/proto/orders.proto --to class --out orders-class.specdraw.yaml --strict
specdraw import fixtures/graphql/commerce.graphql --to er --out gql-er.specdraw.yaml --strict
specdraw import fixtures/sql/postgres-saas.sql --out saas-er.specdraw.yaml --strict
specdraw import fixtures/prisma/saas-billing.prisma --out prisma-er.specdraw.yaml --strict
specdraw import fixtures/compose/cloud-ai-stack.compose.yaml --enhance --out stack-arch.specdraw.yaml --strict
cargo metadata --format-version 1 | specdraw import - --to c4 --out workspace-c4.specdraw.yaml --strict
specdraw import fixtures/openapi/commerce-api.yaml --to sequence --out api-seq.specdraw.yaml --strict

# 计算语义架构/Schema 变更并输出三色高亮 PR 变更图（绿=新增 / 琥珀=修改 / 红=删除）
specdraw diff v1.specdraw.yaml v2.specdraw.yaml --render-svg arch-diff.svg --fail-on-breaking
specdraw diff old.prisma new.prisma --from prisma --render-svg er-diff.svg --json
specdraw diff --git main...HEAD --markdown --render-svg-dir ./diff-svgs --fail-on-breaking

# 将既有流程图 IR 确定性升格为 12 列泳道分层架构图
specdraw convert order-flow.specdraw.yaml \
  --to arch \
  --out order-arch.specdraw.yaml \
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

内置 **9 个 MCP 工具**（全面支持省 Token 的本地 `path` 直读、渐进式多页 `.pptx`、声明式架构规则门禁、语义架构 Diff 高亮 SVG 输出与 `specdraw_render.include_png_preview` 多模态 Base64 PNG 视觉自检）：`specdraw_schema`、`specdraw_init`、`specdraw_import`、`specdraw_validate`、`specdraw_check_rules`、`specdraw_diff`、`specdraw_render`、`specdraw_convert`、`specdraw_format`。  
搭配仓库自带的开源 Agent Skill（[skills/specdraw/SKILL.md](skills/specdraw/SKILL.md)），即可实现 1–2 轮自愈出图闭环。

### 4. 启动 SpecDraw 原生桌面端（Dioxus 0.7）

可直接从 [GitHub Releases](https://github.com/specdraw/specdraw/releases) 下载原生 **SpecDraw** 桌面安装包（macOS Apple Silicon & Intel `SpecDraw-*.dmg`、Linux `SpecDraw-*.tar.gz` + `.desktop`、Windows `SpecDraw-*.zip`）、独立命令行/MCP 二进制（`specdraw-cli-*`）或 VS Code / Cursor 扩展离线包（`specdraw-*.vsix`），从源码运行，或一键编译并安装 CLI、桌面端与 Antigravity（`agy`）Skill 至本机系统目录：

```bash
# 直接从源码启动桌面工作台
cargo run -p specdraw-studio -- fixtures/arch-engine.specdraw.yaml

# 或一键编译并安装 CLI（/usr/local/bin/specdraw）、桌面端（/Applications/SpecDraw.app）、agy Skill（~/.gemini/skills/specdraw）并注册本机 `specdraw mcp`
./scripts/install-local.sh --register-mcp
```

在 GitHub Actions 中可使用独立上架的 Marketplace Action（`specdraw/pr-diff-action@v1`、`specdraw/md-check-action@v1`、`specdraw/setup-specdraw@v1`）或主仓复合 Action（`specdraw/specdraw/.github/actions/{pr-diff,md-check,setup-specdraw}@main`），一键集成 SHA-256 校验安装 CLI、Markdown ```` ```specdraw ```` 图表块零漂移校验以及 PR 视觉架构 Diff 评论、破坏性变更拦截与 `specdraw.toml` 合规规则门禁；完整发布与目录接入清单见 [docs/marketplace-and-directories.md](docs/marketplace-and-directories.md)。

### 5. 在线体验或本地构建零后端浏览器 WASM Playground

直接访问官网 **<https://specdraw.dev>** 或直达在线 Playground **<https://specdraw.dev/playground/>**（支持一键生成 `#v=1&z=...` 零后端分享链接），或本地构建：

```bash
./playground/build-wasm.sh
python3 -m http.server 8080 --directory playground
```

---

## 展示与 Release 实测性能

基于 Release 版 `specdraw`（约 15 MB 瘦身自包含单文件，零 Node.js / Chromium 依赖）实测：

| 图种 | 黄金样例 | 画布尺寸 | 交叉数 | 几何质检 | 纯 SVG 耗时 | 2× PNG + PDF |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| `arch` | [arch-engine.specdraw.yaml](fixtures/arch-engine.specdraw.yaml) | 1440×876 | 0 | 0 错 / 0 警 | **2.72 ms** | 114.28 ms |
| `c4` | [c4-ecommerce-containers.specdraw.yaml](fixtures/c4-ecommerce-containers.specdraw.yaml) | 1173×1380 | 0 | 0 错 / 0 警 | **3.98 ms** | 144.08 ms |
| `gantt` | [gantt-release-roadmap.specdraw.yaml](fixtures/gantt-release-roadmap.specdraw.yaml) | 1344×776 | 1 | 0 错 / 0 警 | **2.04 ms** | 493.21 ms |
| `mindmap` | [mindmap-roadmap.specdraw.yaml](fixtures/mindmap-roadmap.specdraw.yaml) | 1394×727 | 0 | 0 错 / 0 警 | **4.05 ms** | 53.44 ms |
| `sequence` | [sequence-self-heal.specdraw.yaml](fixtures/sequence-self-heal.specdraw.yaml) | 1461×1208 | 0 | 0 错 / 0 警 | **1.59 ms** | 71.20 ms |
| `flowchart` | [flowchart-ecommerce.specdraw.yaml](fixtures/flowchart-ecommerce.specdraw.yaml) | 1408×1972 | 0 | 0 错 / 0 警 | **13.93 ms** | 138.00 ms |
| `class` | [class-order-domain.specdraw.yaml](fixtures/class-order-domain.specdraw.yaml) | 1321×998 | 0 | 0 错 / 0 警 | **3.72 ms** | 146.95 ms |
| `er` | [er-saas-billing.specdraw.yaml](fixtures/er-saas-billing.specdraw.yaml) | 770×1342 | 0 | 0 错 / 0 警 | **2.90 ms** | 127.99 ms |
| `state` | [state-order-lifecycle.specdraw.yaml](fixtures/state-order-lifecycle.specdraw.yaml) | 929×1228 | 0 | 0 错 / 0 警 | **3.68 ms** | 66.42 ms |

大图压测（跨边复用 A\* 缓冲区 + AABB 标签预过滤）：200 节点 / 320 边流程图纯 SVG 渲染仅 **118.3 ms**（0 错）。完整 Mermaid 迁移对比见 [docs/showcase/mermaid-vs-specdraw.md](docs/showcase/mermaid-vs-specdraw.md)，15 组工程/学术可复现评测报告见 [docs/showcase/ai-benchmark.md](docs/showcase/ai-benchmark.md)（实测对比 `mmdc`：SVG 快 21.3×、体积小 5.8×、0 vs 396 `<foreignObject>`、15/15 vs 8/15 合理长宽比）。

---

## Workspace 架构边界

| Crate / 目录 | 职责 | 架构硬边界 |
| :--- | :--- | :--- |
| `crates/specdraw-core` | 冻结 IR v1.0（兼容 v0.1 + `migrate`）、11 类确定性导入器（Mermaid/K8s/Protobuf/GraphQL/SQL/Prisma/Compose/Cargo/OpenAPI/Terraform/GitHub Actions）、渐进式多页 `.pptx`、声明式架构合规规则、`cosmic-text` 排版、9 图种布局、33 枚纯 SVG 与自定义本地图标、8px A* 总线路由、语义 Diff、21 项质检、5 套主题、SVG/PNG/PDF/PPTX/RGBA 渲染与 WASM/Typst 桥接 | 零 GUI / Dioxus 依赖；`1.x` 稳定公共 API + SemVer 门禁；`wasm32-unknown-unknown` 绿灯 |
| `crates/specdraw-cli` | 单二进制 `specdraw` CLI（`init`/`import`/`convert`/`fmt`/`migrate`/`validate`/`check-rules`/`diff`/`render`/`md`/`watch`/`schema`/`completions`）与 9 工具 stdio MCP Server（`mcp`） | 零外部进程 / Node.js / Chromium 依赖 |
| `crates/specdraw-studio` | 原生中英双语 **SpecDraw** 桌面端（Dioxus 0.7 + `dioxus-shadcn`，含 `设置 ⌘,`、文件热重载、后台非阻塞导出与零高频 IPC 60fps JS 视口控制器） | 人工微调只写 `overrides`，不破坏语义层 |
| `editors/vscode` | 零外部后端 VS Code / Cursor TypeScript 扩展，复用 `specdraw_core.wasm` 与 JSON Schema 提供补全、行列波浪线诊断与侧边实时预览 | 零外部守护进程依赖 |
| `skills/specdraw` | 开源 AI Agent Skill（`SKILL.md`、字段速查表、9 类零告警样例与 `PostToolUse`/CI 强制校验 Hook 模板） | 与 `specdraw-core` Schema 严格同步 |
| `playground/` | 零后端浏览器 WASM Playground（语法高亮、深色模式、中英双语、YAML↔JSON、9 图种、5 主题、Mermaid 导入含 Enhance 与升格架构图、URL 分享与 2× PNG 下载） | 严格兼容无 `'unsafe-eval'` CSP |

---

## 企业集成与定制

SpecDraw 核心引擎、CLI、MCP 服务、桌面 Studio、VS Code 扩展、Typst / Obsidian 插件与 WASM 演练场永久保持 **MIT 开源免费**。如果您的团队正在评估以下宿主集成或私有视觉资产（**全程零第三方追踪脚本**），欢迎通过公开或私密通道反馈意向：

- **Confluence Cloud Forge 宏**：零后端 WASM 架构图宏，图表数据永不出租户
- **SpecDraw Slides（品牌可编辑 `.pptx`）**：AI / 代码直出企业品牌模板化可编辑幻灯片
- **SpecDraw Cloud（免配 GitHub App）**：零配置托管 PR 视觉架构 Diff 与规则合规门禁
- **定制品牌主题与私有 SVG 图标库**：企业 WCAG-AA 色板、`specdraw.toml` 合规规则基线与安全清洗图标集

详情见 **[specdraw.dev/#enterprise](https://specdraw.dev/#enterprise)**；可直接通过 **[GitHub 集成意向单](https://github.com/specdraw/specdraw/issues/new?template=integration_request.yml)** / **[Discussions](https://github.com/specdraw/specdraw/discussions)** 公开投票，或发送私密需求至 **[support@specdraw.dev](mailto:support@specdraw.dev)**。可执行启动门槛台账见 [docs/open-core-and-dsl-assessment.md](docs/open-core-and-dsl-assessment.md)。

---

## 文档索引

- 愿景与演进路线：[docs/vision-and-roadmap.md](docs/vision-and-roadmap.md)
- 系统架构与阶段规划：[docs/architecture-and-phases.md](docs/architecture-and-phases.md)
- 统一声明式 IR v1.0 正式冻结规范：[docs/ir-spec-v1.0.md](docs/ir-spec-v1.0.md)（替代归档的 [docs/ir-spec-v0.1.md](docs/ir-spec-v0.1.md)）
- 学术出版（Typst / LaTeX）与 PR 视觉 Diff 指南：[docs/academic-export-guide.md](docs/academic-export-guide.md)
- 发布平台配置与开源首发指南：[docs/distribution-and-launch-guide.md](docs/distribution-and-launch-guide.md)
- GitHub Marketplace Action 与 MCP / 开源目录接入清单：[docs/marketplace-and-directories.md](docs/marketplace-and-directories.md)
- Markdown (`specdraw md`) 与 DioxusPress 集成指南：[docs/markdown-and-dioxuspress.md](docs/markdown-and-dioxuspress.md)
- 零后端生态联动实战指南（`CodeCard` · `DataOmni` · `DioxusPress`）：[docs/ecosystem-integrations.md](docs/ecosystem-integrations.md)
- VS Code / Cursor 扩展说明：[editors/vscode/README.md](editors/vscode/README.md)
- Mermaid vs SpecDraw 对比与迁移实战：[docs/showcase/mermaid-vs-specdraw.md](docs/showcase/mermaid-vs-specdraw.md)
- Open-Core 与可选 DSL 评估：[docs/open-core-and-dsl-assessment.md](docs/open-core-and-dsl-assessment.md)
- 上游 `dioxus-ui` 反哺台账：[docs/DIOXUS_UI_FEEDBACK.md](docs/DIOXUS_UI_FEEDBACK.md)
- 技术 Spike 实测报告：[01-text-and-svg-parity.md](docs/spikes/01-text-and-svg-parity.md) · [02-flowchart-layout-eval.md](docs/spikes/02-flowchart-layout-eval.md)

## 生态与致谢

- 桌面端 UI 组件基于开源组件库 [`dioxus-ui`（`dioxus-shadcn`）](https://github.com/dioxuspress/dioxus-ui) 构建；SpecDraw 在真实桌面场景中提炼出的通用工作台原语会持续反向贡献回 `dioxus-ui` 上游。
- 内置字体（`Inter`、`JetBrains Mono`、`Noto Sans SC` 以及桌面端 `Maple Mono CN`）遵循 SIL Open Font License 1.1 分发，详见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

## 开源协议

SpecDraw 全部自研源码、文档、AI Agent Skill、WASM Playground、桌面端 Studio 与 VS Code / Cursor 扩展均基于 [MIT License](LICENSE) 开源；第三方内置字体声明见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。
