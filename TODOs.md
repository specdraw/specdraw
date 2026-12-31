# TODOs: SpecDraw

> 标准化任务清单（供 `agy`、iTerm2 Status Bar 与 `agy-iterm-watch` 自动解析进度）。
> 规划背景见 [docs/vision-and-roadmap.md](docs/vision-and-roadmap.md) 与 [docs/architecture-and-phases.md](docs/architecture-and-phases.md)。

## Stage 0: 技术选型验证与规格锁定

- [x] **S0.0** *(DONE)*: 初始化项目规划文档、架构路线、反哺台账与开发规范 — `docs/vision-and-roadmap.md`, `docs/architecture-and-phases.md`, `docs/DIOXUS_UI_FEEDBACK.md`, `AGENTS.md`, `TODOs.md`
- [x] **S0.1** *(DONE)*: 完成字体排版与渲染一致性 Spike — 用 `cosmic-text` + `fontdb` + `resvg` + `svg2pdf` 验证中英文混排 SVG 与 `WKWebView` 偏差 `< 4px` 且 0 裁切，沉淀实测报告至 `docs/spikes/01-text-and-svg-parity.md`（实测 `usvg` 0.00px、`WKWebView` 1.06px、三格式全管线 23.14ms）
  - 选定开源可分发的中英文轻量字体组合（验证体积与字符覆盖）
  - 验证纯 SVG（禁用 `<foreignObject>`）在 `resvg` PNG、`svg2pdf` PDF 与 macOS `WKWebView` 下一致
- [x] **S0.2** *(DONE)*: 完成流程图拓扑布局 Spike — 用 15 节点含嵌套子图与中文标签样例实测 `dagre` crate vs 精简自研分层布局，输出选型结论至 `docs/spikes/02-flowchart-layout-eval.md`（锁定 `dagre 0.1.2` 拓扑排布 + 自研 8px 网格 A* 正交路由；实测 0 交叉/0 闯入/0 重叠，10.68ms，wasm32 绿灯）
  - 量化对比交叉边数、子图边界整洁度、API 可控性与端口接入友好度
- [x] **S0.3** *(DONE)*: 撰写统一声明式 IR v0.1 规格与样例集 — 明确 `meta`/`theme`/`diagram` (`arch`/`mindmap`/`sequence`/`flowchart`)/`overrides` 契约与 YAML/JSON 双编码规则，写入 `docs/ir-spec-v0.1.md`（含 14 项标准诊断码与 4 类图黄金样例）
- [x] **S0.4** *(DONE)*: 初始化 Git 仓库与 Rust 三 Crate Workspace 脚手架 — 建立 `crates/diagram-core`、`crates/diagram-cli`、`crates/diagram-desktop`、`.editorconfig`、`rustfmt.toml`、`clippy.toml`、`LICENSE` 并全绿通过 `fmt`/`clippy`/`test` 与 `diagram-core` wasm32 编译检查（分支 `feat/workspace-scaffold`）

## Stage 1: Pure-Rust 核心引擎 + CLI / MCP + AI Skill (v0.1)

- [x] **S1.1** *(DONE)*: 实现 `diagram-core::ir` 强类型模型、YAML/JSON 无损编解码与 `schemars` Schema 导出 — 含 `overrides` 合并、孤立覆盖项警告与单元测试（基于 `serde-saphyr 3.1` + `schemars 1.2`；4 份黄金样例落盘 `fixtures/` 并通过无损往返与 `wasm32` 编译门禁）
- [x] **S1.2** *(DONE)*: 实现 `diagram-core::text` 与主题设计系统 — 接入内置字体、多行精确测量/折行，落地默认 Light / Dark 双主题与语义色板 Token（内置 4.8 MB SIL OFL 1.1 字体含 GB2312 子集、内联反引号等宽切分、`BrowserClean`/`UsvgExact` 双模式 `<tspan>` 与全量 WCAG AA 对比度验证）
- [x] **S1.3** *(DONE)*: 实现 8px 网格 A* 正交避障路由器与确定性几何质检器 (`routing` + `lint`) — 端口分散、圆角折线、跨线桥、避让胶囊标签/步骤徽章，以及输出结构化修复建议的 8 项质检门禁（新增 `geometry`/`routing`/`lint`，8 项门禁均具备红→绿反向验证测试，30 项测试与 `wasm32` 全绿）
  - 必须为每项质检门禁编写反向验证测试（造违规输入确认报红，修正后报绿）
- [x] **S1.4** *(DONE)*: 实现图种 1 — 架构分层图 (`arch`) 布局与 SVG/PNG/PDF 渲染管线 — 支持 12 列泳道、`card`/`queue`/`macro`/`kernel`/`container` 语义形状与主链路高亮，通过 `resvg` 与 `svg2pdf` 导出测试（架构黄金样例 0 错误/0 告警/0 交叉，Release SVG 3.2ms，Light/Dark 2x PNG 视觉目检通过）
- [x] **S1.5** *(DONE)*: 实现图种 2 — 思维导图 (`mindmap`) 布局与渲染 — 双向平衡 Tidy Tree、渐细有机贝塞尔连线、分支色系自动继承与多行节点卡片（含 `+N` 折叠徽标与 A* 避障跨分支关联线；黄金样例 0 错误/0 告警/0 交叉，Release SVG 4.2ms，视觉目检通过）
- [x] **S1.6** *(DONE)*: 实现图种 3 — UML 时序图 (`sequence`) 布局与渲染 — 生命线、同步/异步/返回消息、激活条、`alt`/`loop`/`opt` 组合片段、自调用与注释块（含多角色参与者图标、自动编号徽章与阶段分隔线；黄金样例 0 错误/0 告警，Release SVG 1.8ms，视觉目检通过）
- [x] **S1.7** *(DONE)*: 实现图种 4 — 流程图 (`flowchart`) 布局与渲染 — 落地 S0.2 选定的分层拓扑 + 嵌套子图容器 + 接入 S1.3 正交避障路由（`dagre 0.1` 复合图拓扑 + 8px A* 正交路由与 8 类语义形状；15 节点 2 层嵌套含重试环路黄金样例 0 错误/0 告警/0 交叉，Release SVG 15.9ms，视觉目检通过）
- [x] **S1.8** *(DONE)*: 实现 `diagram-cli` 命令行工具与 stdio MCP Server — 提供 `init`/`validate`/`render`/`schema`/`mcp` 子命令，验证单图渲染耗时 `< 50ms` 且零外部进程依赖（Release 16 MB 单文件含内置字体，`otool -L` 仅链接系统基础库，SVG 渲染 2.7ms，MCP 四工具与四模板测试全绿）
- [x] **S1.9** *(DONE)*: 编写开源 AI Agent Skill (`skills/diagram-arch/`) 并完成端到端闭环实测 — 提供精炼语法规范、反模式清单与 4 类图样例，实测 AI Agent 经 `validate` 自检 1–2 轮内生成 0 告警高审美图表（4 份样例全过 `validate --strict` 0 错误/0 告警/0 交叉，2 轮自愈端到端实测通过）
- [x] **S1.10** *(DONE)*: 验证 `diagram-core` WASM 构建并输出最小浏览器 Playground Demo — 验证同一份 Rust 渲染核可在网页零后端实时渲染，作为开源传播展示入口（`diagram_core.wasm` 经 `wasm-opt -Oz` 仅 3.2 MB / gzip 1.09 MB，零 host import、无 `unsafe-eval`，4 份黄金样例在真实 WASM 运行时 0 错误/0 告警/0 交叉且像素尺寸与原生完全一致，见 `playground/`）

## Stage 2: Dioxus 0.7 + dioxus-ui 桌面 Studio (v0.2)

- [x] **S2.1** *(DONE)*: 搭建 `diagram-desktop` 三栏工作台框架与实时文件监听 — 基于 `dioxus-shadcn` (`Menubar`/`Resizable`/`Tree`/`Tabs`/`ThemeController`/`Sonner`) 与 `notify` 实现 `.darch.yaml`/`.darch.json` 保存即热刷新（已内嵌全部 5 个 SIL OFL 1.1 `@font-face` 字体、父目录原子写热重载、自写抑制与 `overrides` 保留；12 项桌面端含 `dioxus-ssr` 与文件监听集成测试 + 全仓 49 项测试与 `wasm32` 全绿）
- [x] **S2.2** *(DONE)*: 实现薄 WebView JS 视口控制器与节点拖拽微调 — `setPointerCapture` + `rAF` + CSS `transform: matrix(...)` 保证 500 节点平移缩放流畅，仅在 `pointerup` 提交坐标增量至 `overrides` 并支持 Undo/Redo（已落地 `viewport.rs` + `assets/viewport.js` 磁吸对齐参考线与 8px 网格吸附、有界 `HistoryStack`、Node.js 100 帧零 IPC 仿真测试与 500 节点压测，60 项 Rust 测试 + JS 仿真测试全绿）
- [x] **S2.3** *(DONE)*: 实现大纲树、主题/属性检查器、质检告警定位与导出工作流 — 悬浮 `Popover`/`ContextMenu` 挂载于 Transform 容器外部；点击质检条目高亮定位对应图元；一键导出双主题 SVG / PNG / PDF（已落地可过滤大纲树与诊断点击定位、节点/边全量覆写与主题 Token 检查器、Transform 外挂载视口锚定右键 Popover 与 `⌘K` 命令面板、四类图 24 份双主题 SVG/PNG/PDF 产物魔数实测与 64 项 Rust 测试 + JS 零 IPC 测试全绿；`FB-diagram-001/002/003/005` 升级 `CONFIRMED`）
- [x] **S2.4** *(DONE)*: 整理 `docs/DIOXUS_UI_FEEDBACK.md` 实测阻塞项并向上游 `dioxus-ui` 提交 RFC/PR — 在上游 `dioxus-ui` 完成通用组件修复/增强并通过 `npm run verify`，本仓切回正式上游版本（已在 `dioxus-ui` PR #35 落地 RFC 0085 覆盖 `FB-diagram-001/002/003/005` 并随 `dioxus-shadcn 0.10.0` 发布，本仓已升级接入；下一批 `FB-diagram-004` RFC 0086 亦已就绪）

## Stage 3: 生态增长入口与 Open-Core 准备 (v0.3+)

- [x] **S3.1** *(DONE)*: 实现 `import --from mermaid` 单向转换器 — 支持主流 Mermaid 流程图与时序图一键转译为高审美 `.darch.yaml` 并自动运行几何质检（`diagram-core::import::mermaid` 零依赖解析器 + `diagram-cli import --from mermaid` + MCP `diagram_import` + `wasm_import_mermaid`，`fixtures/mermaid/` 语料均以 0 质检错误通过 8 项几何门禁，72 项全仓测试与 `wasm32` 全绿）
- [x] **S3.2** *(DONE)*: 扩展 UML 类图、ER 关系图与状态图 — 复用流程图分层布局核与正交路由器，新增 UML 分栏卡片、基数标注与状态转换视觉原语（落地 `layout::{layered,class,er,state}`、UML/乌鸦脚标记与自环路由，3 份新黄金样例 `fixtures/{class,er,state}-*.darch.yaml` 0 错误/0 告警/0 交叉且 2x PNG 视觉目检通过，CLI/MCP/Desktop/Skill 全量同步，76 项全仓测试与 `wasm32` 全绿）
- [x] **S3.3** *(DONE)*: 扩展高阶视觉风格主题包 — 落地蓝图风 (Blueprint)、学术论文风 (Academic) 与手绘风 (Sketch) 主题，验证主题扩展架构稳定性（5 套主题全量通过 WCAG-AA 对比度检验，7 类图种 × 5 套主题共 35 组全量 0 错渲染且 2x PNG 视觉目检通过，CLI/MCP/WASM/Desktop/Skill 全量同步，77 项全仓测试与 `wasm32` 全绿）
- [x] **S3.4** *(DONE)*: 完成开源首发材料与 Open-Core 演进评估 — 产出 Mermaid vs `diagram-arch` 对比展示案例、安装发布流水线，以及基于真实反馈评估是否引入可选 DSL 语法糖与 Pro 商业化规划（落地 `README.md`、10 份纯 SVG 展示图与 `scripts/generate-showcase.sh`、`docs/showcase/mermaid-vs-diagram-arch.md`、`.github/workflows/{ci,release}.yml`、`playground/` 7 图种+5 主题+Mermaid 导入升级与 `docs/open-core-and-dsl-assessment.md`；Release 17 MB 单文件 7 类图 SVG 耗时 2.72–17.95ms，77 项全仓测试、7 份 Skill 样例与 2 份 Mermaid 语料 `--strict` 及 `wasm32` 全绿）

## Stage 4: Desktop Studio 稳定性、功耗与交互打磨 (v0.3.1)

- [x] **S4.1** *(DONE)*: 修复 macOS 点击「Copy PNG」闪退 (`SIGBUS 0x0bad4007`) — 绕开 `arboard` 经由 `NSImage`/`ImageIO`/`libTIFF` 的 TIFF 转码路径（与 Homebrew `LD_LIBRARY_PATH` 下 `libtiff.6.dylib` 冲突），改为纯 Rust 编码 PNG 并直接写入 `NSPasteboardTypePNG`，补齐单元与私有剪贴板往返测试（4 项剪贴板测试在 `LD_LIBRARY_PATH=/opt/homebrew/lib` 下全绿，`clippy -D warnings` 零告警）
  - 保留 Windows/Linux 的 `arboard` RGBA 路径；macOS 零 `ImageIO`/TIFF 依赖
- [x] **S4.2** *(DONE)*: 根除 Studio 空闲 CPU / GPU 高占用与线程泄漏 — 文件监听改为纯事件驱动（消除 120ms 线程风暴、25ms 轮询与切文件任务泄漏），静态样式/字体抽离零 Diff 组件，流动画支持失焦/隐藏自动暂停与步进节流，移除高开销 `backdrop-filter: blur(8px)` 并收窄 `MutationObserver`（4 项 watcher 事件驱动单测 + `viewport_js_test.mjs` 失焦暂停仿真 + 全仓 `clippy -D warnings` 全绿）
  - 修复后在 Release 构建下用 `top` 实测前后空闲 CPU 与线程数对比
- [x] **S4.3** *(DONE)*: 支持节点、连线与文档标题直接重命名（覆盖全 7 类图种） — 检查器顶部提供防 IME 抖动的标题/副标题编辑框（支持 Enter 提交、Esc 撤销、保留稳定 `id` 与全部 `overrides`/Undo 历史），并支持画布双击节点/连线及右键菜单直达编辑（全 7 类图种节点/连线/分组/标题单测 + `dioxus-ssr` + `viewport_js_test.mjs` + `clippy -D warnings` 全绿）
  - 覆盖 `arch` / `mindmap` / `sequence` / `flowchart` / `class` / `er` / `state` 全 7 类图种单元测试与 `dioxus-ssr` + `viewport_js_test.mjs` 验证
- [x] **S4.4** *(DONE)*: 通过全仓 6 项验证门禁与 Release 实机回归验证 — 跑通 `fmt` / `clippy` / `test` / 双 `wasm32` / `viewport_js_test.mjs`，实测 `LD_LIBRARY_PATH=/opt/homebrew/lib` 下 Copy PNG 无闪退且空闲 CPU 降至目标阈值以下（默认升级为 `Flow: Hover` 悬停流动并修复虚线边 CSS 优先级；全仓 103 项 Rust 测试 + 双 `wasm32` + JS 仿真全绿；Release 实机前台聚焦与后台失焦 `top` 实测全 4 进程均为 `0.0%` CPU、`< 1 csw/s`；实机 `NSPasteboardTypePNG` 在 `LD_LIBRARY_PATH=/opt/homebrew/lib` 下 0 闪退往返通过）
- [x] **S4.5** *(DONE)*: 上游发布 `dioxus-shadcn 0.10.1` 并完成 `specdraw-studio` 原生 `ColorPicker` / `ColorSwatch` / `Toolbar` 接入 — 上游 PR #37/#38 合入并发布 4 个 Crate 至 crates.io（标签 `v0.10.1`），下游在分支 `feat/adopt-dioxus-shadcn-0.10.1`（`66c550d`）全面替换 3 处色板/拾色器与 2 处工具栏，105 项全仓测试 + 双 `wasm32` + JS 仿真全绿（已本地合入 `main`）

## Stage 5: CI 稳定性修复、Studio 美学重构与高效编辑闭环 (v0.3.2)

- [x] **S5.1** *(DONE)*: 修复 GitHub CI `macos-latest` Runner 分配失败与 Node 20 弃用告警（Run `#51616027997`） — 拆分高速主门禁至 `ubuntu-latest`，保留轻量 `macos-studio` 独立校验并升级 `.github/workflows/{ci,release}.yml`（提交 `399c0ab`，已替换退役 `macos-14` 为 `macos-15` 并全量升级至 Node 24 Actions）
  - 根因：Run `#51616027997` 中 `Linux Core & CLI Verification` 59s 通过，而 `Format, Clippy, Tests & WASM` 独占 `macos-latest` arm64 配额排队 15m 后 `The job was not acquired by Runner` 失败，且 `actions/checkout@v4` 触发 Node.js 20 弃用告警
  - 将 `fmt`、核心与 CLI `clippy`/`test`、`viewport_js_test.mjs`、双 `wasm32` 检查、AI Skill 与 Mermaid `--strict` 质检全部迁至 `ubuntu-latest`（并配置 `webkit2gtk` 验证 Linux 下 `specdraw-studio` 单元测试）
  - 保留轻量 `macos-studio` Job 专门验证 macOS `objc2`/`NSPasteboardTypePNG` 剪贴板与桌面编译，新增 `concurrency` 取消陈旧排队，升级 Actions 至支持 Node 24 的版本并核查 `release.yml` runner 标签
- [x] **S5.2** *(DONE)*: 补齐 `studio.css` Tailwind Preflight 并根除弹窗常驻/偏斜、原生丑边框与大纲圆点 — 修复 `crates/specdraw-studio/assets/studio.css` 并补自动化 CSS 守卫测试（落地 `@layer preflight, components, utilities`、`[hidden]` 强制隐藏、独立 CSS `translate` 居中与表单/列表重置，升级精确选择器边界契约测试，106 项全仓测试与 6 项门禁全绿）
  - 补齐 `[hidden]:where(:not([hidden="until-found"])) { display: none !important; }`，根除 `DialogContent` 的 `.grid` 覆盖 `hidden` 导致 Mermaid 与 `⌘K` 弹窗启动即常驻画布且无遮罩的缺陷
  - 改用独立 CSS `translate` 属性修复 `.-translate-x-1/2` 与 `.-translate-y-1/2` 相互覆盖导致的弹窗右偏问题
  - 补齐 `button`/`input`/`select`/`textarea`/`ul, ol`/`h1–h6, p` Preflight 重置，消除 `Menubar`、`Tabs`、`Ghost Button`、`NumberInput` 的 macOS WKWebView 原生凸边框与大纲树 `•`/`○` 列表圆点
  - 在 `crates/specdraw-studio/src/app.rs` 补强 CSS 契约回归测试，锁死 `[hidden]`、独立 `translate`、`button`/`ul` 重置与 SSR utility 覆盖
- [x] **S5.3** *(DONE)*: 全面美化 Studio 三栏工作台视觉体系与信息层次 — 重构 `crates/specdraw-studio/src/app.rs` 与 `assets/studio.css` 的顶栏、三栏、大纲、检查器与弹窗观感（完成三层 OKLCH 表面对比、标准细滚动条与 WebKit 回退、品牌图标与单行顶栏、大纲与命令面板反引号剥离、检查器分组卡片与 5 主题色点预览，零 `backdrop-filter` 回退，107 项测试与 6 项门禁全绿）
  - 重构顶栏为精致单行桌面工具栏：品牌标识 + 扁平无边框 `Menubar` + 状态文件芯片 + 带合理间距的 `Search ⌘K` + 高频动作按钮 + Light/Dark 快速切换
  - 优化三栏视觉层次：自定义细滚动条、OKLCH 表面/边框/留白密度、大纲树层级缩进与显示层剥离内联反引号装饰（保留原始值可编辑）、右侧 Inspector/Lint/Theme/Export 分组卡片与空状态提示、弹窗柔和遮罩
  - 严守红线：零 `<foreignObject>`、零高频帧 IPC、全部 Overlay 置于 Transform 与 `ResizablePanelGroup` 外部、零 `backdrop-filter` 功耗回退
- [x] **S5.4** *(DONE)*: 将 Mermaid 导入升级为顶栏独立按钮并新增 `New Diagram` 7 类图起步模板 — 提升导入与新建可达性，优化弹窗分段切换体验（将 7 类图零质检模板下沉至 `specdraw-core::templates` 与 CLI 共用，顶栏新增 `Import Mermaid` (`⇧⌘M`) 与 `+ New` (`⌘N`) 入口，升级 Mermaid 分段预设切换与 `Clear`，108 项全仓测试与 6 项门禁全绿）
  - 在顶栏快捷区新增显眼的 `Import Mermaid` 按钮（附快捷键 `⇧⌘M`），优化弹窗内 `Flow / Sequence / Class / ER / State` 分段切换与一键清空，保留 `File` 菜单与 `⌘K` 入口
  - 新增 `File → New Diagram`（及顶栏/命令面板入口）支持一键创建 7 类图干净模板，接入完整 Undo 快照与大纲/视口自动适配
- [x] **S5.5** *(DONE)*: 左侧 IR 面板落地纯 Rust YAML / JSON 语法高亮编辑器 — 新增 `crates/specdraw-studio/src/highlight.rs` 零依赖词法高亮与同步滚动编辑层（支持 Light/Dark 语义色板、行号槽、解析错误行高亮、`viewport.js` 零 IPC 同步滚动与 `Tab`/`Shift+Tab` 2 空格缩进，4 项词法单测 + SSR + JS 仿真 + Clippy + 双 `wasm32` 全绿）
  - 精准着色 YAML（key、string、number、bool/null、comment、list marker、标点）与 JSON（key、string、number、bool/null、标点），自动跟随 Light/Dark 语义主题色板
  - 提供行号槽、透明文本 `<textarea>` 与高亮层像素级同步滚动、语法错误行标示、Tab 2 空格缩进与 `⌘↵` 即时应用，补齐词法单测与 SSR 验证
- [x] **S5.6** *(DONE)*: 支持选中节点与连线的快捷删除 — 在 `crates/specdraw-studio/src/state.rs` 与 `app.rs` 实现 7 类图种安全删除与一步 Undo（实现 `can_delete_entity`/`delete_entity` 关联边与 `overrides` 级联清理、最小结构保护与原子回滚，接入隔离输入框的 `Delete`/`Backspace`、右键菜单、Edit 菜单、⌘K 与 Inspector 删除按钮，全仓 113 项测试与 6 项门禁全绿）
  - 删除节点时联动清理关联边与 `overrides` 防止悬挂引用，入栈 `HistoryStack` 支持 `⌘Z` 无损恢复
  - 接入画布 `Delete`/`Backspace` 快捷键（严格隔离文本输入框与弹窗焦点）、右键菜单与 Inspector 删除操作，补齐全 7 图种单测与 SSR 回归测试
- [x] **S5.7** *(DONE)*: 通过 Stage 5 全仓 6 项门禁、Studio 实机视觉验收与 GitHub CI 绿灯验证（全仓 114/114 Rust 测试、0 告警 `clippy`、`fmt`、双 `wasm32` 与 `viewport_js_test.mjs` 全绿；实机视觉目检与 `0.0%` 空闲 CPU 通过；改用 `macos-15-intel` 并消除 `watcher.rs` FSEvents 启动竞态后，GitHub Actions CI Run `#51746732700` 双 Job 100% 绿灯且 0 注解：`linux-full` 3m26s、`macos-studio` 15m47s 并已落盘 Cargo 缓存）
  - 跑通 `fmt` / `clippy -D warnings` / `cargo test --workspace` / 双 `wasm32` / `viewport_js_test.mjs`
  - 实机启动 `specdraw-studio` 目检 Light/Dark 双主题顶栏、三栏、大纲、Mermaid 按钮与弹窗、YAML/JSON 语法高亮同步滚动及空闲 CPU `0.0%`

## Stage 6: 核心导入增强与开源生态正式发布 (v0.4)

- [x] **S6.1** *(DONE)*: 增强 `import --from mermaid` 野生语法覆盖度 — 扩展 `crates/specdraw-core/src/import/mermaid/` 支持 `mindmap` 语法及 `flowchart` `classDef`/`style` 配色映射，全量语料通过 `--strict` 8 项几何质检（新增 `mindmap.rs` 缩进栈解析器支持全形状/多行 Markdown 字符串/`::icon`/`:::class`、升级 HSL 感知 CSS 色彩分类支持 hex/`rgb()`/`hsl()`/命名色及节点与子图 `default < class < style` 优先级、修复单列子图顶部标题与 16px 端口桩冲突；同步 CLI/MCP/WASM/Studio/Playground/Skill，全仓 117 项测试、双 `wasm32`、JS 仿真与 7 份语料 `--strict` 及 2x PNG 目检全绿）
- [x] **S6.2** *(DONE)*: 完成 `specdraw-core` / `specdraw-cli` crates.io 发布校验与 `v0.4.0` GitHub Release 流水线验收 — 核查包元数据与产物瘦身、通过 `cargo publish --dry-run` 与多平台 Release 打包验证（工作区升级 `0.4.0`、补齐 `specdraw-core` 版本依赖与独立 Crate `README.md`/`include` 清单、`specdraw-studio` 标记 `publish = false`，净树 `cargo publish --dry-run --locked -p specdraw-core -p specdraw-cli` 零告警通过，`specdraw-core` 3.9 MiB / `specdraw-cli` 21.7 KiB，`RUSTDOCFLAGS="-D warnings" cargo doc` 全绿；配置 `thin` LTO + `strip = "symbols"` 将单文件 CLI 从 18 MB 瘦身至 14.2 MiB / tar.gz 8.0 MiB；加固 `.github/workflows/release.yml` 接入 `verify-crates-publish`、`macos-15-intel` 交叉编译 `aarch64-apple-darwin`、Windows 冒烟、`binaryen`/`wasm-opt` 4.3 MiB Playground 及 13 KiB Skill 归档与 `SHA256SUMS`；顺带根除 `watcher.rs` 高负载 CI sleep 抖动，全仓 117 项测试与 6 项门禁全绿）

## Stage 7: 品牌视觉资产体系、Studio 轻编辑工作台与桌面分发 (v0.5)

> 详细设计规格与验收口径见 [docs/stage7-brand-and-studio-plan.md](docs/stage7-brand-and-studio-plan.md)。

- [x] **S7.1** *(DONE)*: 设计并落地 SpecDraw 统一品牌与 Logo 资产体系并接入 Studio / Playground / README — 以 Pure-SVG 为单一真相源产出多端图标、双主题横版字标与 Social Preview OG 图，绑定桌面原生窗口/Dock 图标与动态文档标题（提交 `41ad60b`；锁定 Orthogonal S-Flow 方案并产出 `assets/brand/*` 与 `crates/specdraw-studio/assets/icons/*`，macOS Dock 图标改走 `NSBitmapImageRep` 纯像素路径避开 `ImageIO`/`libTIFF` `SIGBUS`，121 项测试与 6 项门禁全绿）
  - 产出 `assets/brand/{specdraw-icon.svg,specdraw-mark-mono.svg,specdraw-logo-light.svg,specdraw-logo-dark.svg,specdraw-og.svg}`（零 `<foreignObject>`，确认主视觉后经 `resvg` + `iconutil` + `.ico` 派生 `crates/specdraw-studio/assets/icons/{app-icon.icns,app-icon.ico,icon-32.png,icon-128.png,icon-256.png,icon-512.png}` 与 `assets/brand/specdraw-og.png` 并目检）
  - 在 `crates/specdraw-studio/src/main.rs` 绑定 `WindowBuilder::with_window_icon` 与 macOS `NSApplication` Dock 图标；在 `app.rs` 替换顶栏占位 SVG 并同步动态窗口标题（`• <file> — SpecDraw Studio`）
  - 统一 `playground/index.html` Favicon/页眉标识，并在 `README.md` 与 `README.zh-CN.md` 接入 Light/Dark `<picture>` 品牌头图
- [x] **S7.2** *(DONE)*: 落地 Studio P0 视野释放与实测瑕疵修复（侧栏折叠/专注模式、Fit 避让底栏、`⌘R`、未保存保护、死代码清理） — 提升小屏画布占比并消除已验证的 3 处代码漏洞（提交 `79a771c`；接入 `ResizablePanel { collapsed }` 与 `⌘[`/`⌘]`/`⌘\`、`fit_canvas_insets`/`fit_stage` 72px 底栏避让、`⌘R` 磁盘重载、`AlertDialog` `dirty` 防丢确认与 `viewport.js` 死代码清理，123 项测试与 6 项门禁全绿）
  - 基于 `dioxus-shadcn` 原生 `ResizablePanel { collapsed }` 实现左栏（`⌘[`）、右栏（`⌘]`）与双侧栏 Zen 专注模式（`⌘\`）折叠切换，同步顶栏、`View` 菜单与 `⌘K`
  - 新增 `ViewportCamera::fit_canvas_insets`（`viewport.rs` + `viewport.js`）为底部悬浮 `Toolbar` 预留 `72px` 下边距，防止高图 Fit 后被底栏遮挡
  - 补接根 `onkeydown` 遗漏的 `⌘R`（Reload from Disk）；引入 Transform 外部挂载的 `AlertDialog` 拦截 `dirty == true` 时的切图/新建/打开/导入；删除 `viewport.js` `onContextMenu` 残留死代码并补全单元/SSR/JS 回归测试
- [x] **S7.3** *(DONE)*: 完善 Studio 桌面日常工作流（窗口拖拽打开/导入、持久化 Recent Files 与快捷键速查面板） — 打通原生桌面文件流转与高频快捷键可发现性（提交 `ded6bd0`；落地零依赖 `recent.rs` 原子持久化 8 条最近路径并接入 `Open Recent`/`⌘K`、接入 `dioxus-desktop` 拖放打开与 `.mmd` 自动导入及无模糊遮罩、落地 `?`/`⌘/` 5 组快捷键速查弹窗与单键输入隔离，127 项测试与 6 项门禁全绿）
  - 接入 `dioxus-desktop` 文件拖放（`.specdraw.yaml`/`.json` 直接打开监听，`.mmd`/`.mermaid` 自动走 Mermaid 导入，均过 `dirty` 防丢确认），挂载零 `backdrop-filter` 拖放指示遮罩
  - 实现零外部依赖的持久化 Recent Files（最近 8 条路径原子写入 OS 配置目录），接入 `File → Open Recent` 与 `⌘K`（自动剔除失效路径 + Clear Recent）
  - 基于 `dioxus-shadcn` `Dialog` + `Kbd` 实现分组快捷键速查弹窗（`?` / `⌘/`、`View` 菜单与 `⌘K`，严格隔离输入焦点）
- [x] **S7.4** *(DONE)*: 实现画布 ↔ IR 源码双向行定位与可开关防抖 Auto-Apply — 在不引入重型 JS 编辑器的前提下实现低延迟边改边看与精准源码跳转（提交 `329adc3`；在 `highlight.rs` 落地全 7 图种 YAML/JSON 实体与合成边键定位器及 `.is-selected` 高亮、离散 `ScrollIrLine` 同步滚动、右键 View in IR Source 与零空闲后台线程的 300ms 防抖 `Auto` 实时渲染，129 项测试与 6 项门禁全绿）
  - 在 `crates/specdraw-studio/src/highlight.rs` 实现纯 Rust YAML/JSON 实体 ID 行号范围索引（覆盖全 7 类图种）与 `.hl-line.is-selected` 高亮渲染
  - 画布/大纲选中图元或点击 Lint 告警时，通过 `viewport.js` 离散指令将左侧 IR 编辑器平滑滚动至对应定义行
  - 左侧 IR 工具栏新增可开关 `Auto` 实时渲染（300ms 防抖、0 空闲后台线程），保留当前视口相机；语法报错时保留上次合法 SVG 不闪白并仅高亮错误行
- [x] **S7.5** *(DONE)*: 补齐 Studio 最小语义「增」闭环（新增节点、快速连线与复制 `⌘D`） — 覆盖全 7 类图种纯语义增补操作并接入原子 Undo/Redo（提交 `76fcadb`；在 `state.rs` 落地全 7 图种无冲突 ID 生成器与 `add_node`/`add_edge`/`duplicate_selected_node` 且全 7 图种 0 质检错误，接入底栏 `+ Node`、`Edit` 菜单、右键菜单、Inspector Quick Connect、`⌘K` 与 `⌘D`，131 项测试与 6 项门禁全绿）
  - 在 `crates/specdraw-studio/src/state.rs` 实现全 7 类图种无冲突 ID 生成器与 `add_node` / `add_edge` / `duplicate_selected_node`（均保持 `diagram` 语义纯洁与 0 悬挂 `overrides`）
  - 接入顶栏/右键菜单/Inspector/`Edit` 菜单/`⌘K` 与 `⌘D` 快捷键，支持选中节点后「Connect to…」快速建边（`sequence` 建消息、`mindmap` 建跨分支关联）
  - 补齐全 7 图种增/连/复制单测、单步 Undo 往返测试与 8 项几何质检验证
- [x] **S7.6** *(DONE)*: 实现多选、60fps 批量移动/改色与 6 向对齐/等距分布 — 支撑复杂工程图的批量精修并保持零高频帧 IPC 红线（提交 `58877cb`；落地 `Shift+Click`、`Shift+Drag` 框选与 `⌘A` 全选、`viewport.js` 60fps 多节点同步拖拽与单次 `nodes_move_commit`、右侧 Multi-Selection 检查器 6 向对齐/等距分布/批量 8 色/批量重置删除及单步原子 Undo，133 项测试与 6 项门禁全绿）
  - 扩展选择模型支持 `Shift+Click`、`Shift+Drag` 框选（marquee）与 `⌘A` 全选节点，保留空白拖画布平移零冲突
  - 在 `viewport.js` 实现多节点 60fps 同步拖拽与全部关联边实时橡皮筋重绘，`pointerup` 一次性提交 `nodes_move_commit` 落盘单条原子 Undo 快照
  - 右侧 Inspector 新增 Multi-Selection 卡片：批量 8 色 `ColorSwatch`、6 向对齐（左/水平中/右/顶/垂直中/底）、水平/垂直等距分布（`>= 3` 节点）与批量重置/删除，补齐几何数学单测与 JS 仿真测试
- [x] **S7.7** *(DONE)*: 实现大图可开关纯 SVG Minimap 缩略导览图 — 解决 25+ 节点大图局部放大微调时的空间迷失问题（提交 `7cf0c0d`；在 `app.rs`/`studio.css` 落地默认收起的纯 SVG Minimap、底栏 `Map` 开关、`View` 菜单、`⌘K` 与 `M` 键切换及 `>= 20` 节点轻提示，在 `viewport.js` 实现同 `rAF` 双向视口同步与零高频 IPC 拖拽平移，134 项测试与 6 项门禁全绿）
  - 基于现有 `PeerNodeBox` 与画布包围盒渲染极简纯 SVG 缩略图，默认收起，支持底部工具栏图标、`View` 菜单、`⌘K` 与 `M` 键切换（节点 `>= 20` 给出轻提示）
  - 在 `viewport.js` 同帧同步蓝框视口并支持点击/拖拽 Minimap 视口框实时平移主画布（零高频 IPC、仅释放时 `viewport_commit`、零 `backdrop-filter` 与 `0.0%` 空闲 CPU）
- [x] **S7.8** *(DONE)*: 落地 Studio 原生桌面安装包打包流水线并完成 Stage 7 全量门禁与实机验收 (`v0.5.0`) — 让非 Rust 用户可从 GitHub Release 直接安装运行 Studio（提交 `69b7e2e`；新增 `Dioxus.toml`、`tauri-winres` Windows 图标 `build.rs`、`scripts/package-studio-{macos,linux}.sh` 与 `release.yml` 四端 `build-studio` 矩阵，更新 `docs/DIOXUS_UI_FEEDBACK.md`（`FB-diagram-006/007`）；实测 Release `.app`/`.dmg`（15 MiB，`plutil`/`codesign`/`hdiutil verify` 全绿）、启动空闲 CPU 稳定 `0.0%`（103 MB RSS）、`LD_LIBRARY_PATH=/opt/homebrew/lib` 剪贴板与 Dock 图标零崩溃，134 项测试与 6 项门禁全绿）
  - 新增 `crates/specdraw-studio/Dioxus.toml`、`scripts/package-studio-macos.sh`（生成含 `app-icon.icns` 与文档关联的 `SpecDraw Studio.app` + `.dmg`）、Windows `.ico` 资源嵌入与 Linux `.desktop` 归档打包
  - 扩展 `.github/workflows/release.yml` 增加 `build-studio` 多平台桌面打包任务并纳入 `SHA256SUMS.txt`；复核 Stage 7 通用 UI 反馈更新 `docs/DIOXUS_UI_FEEDBACK.md`
  - 跑通全仓 6 项强制门禁 + Release 实机视觉/图标/`0.0%` 空闲 CPU/Copy PNG 回归与本地 `.app`/`.dmg` 启动冒烟验收

## Stage 8: 布局空间稳定、右键菜单修复升级与画布直连断线增强 (v0.5.1)

- [x] **S8.1** *(DONE)*: 在 `specdraw-core` 实现向后兼容的绝对坐标锁定 (`NodeOverride.{x, y}`) 并覆盖全 7 类图种 — 解决删边/加边/加节点触发重排导致整图乱跳的根因（提交 `068a6be`；全 7 类图种删边后剩余节点 `< 0.05px` 零漂移反向验证、锚定画布防撑大与 YAML/JSON 往返通过，135 项全仓测试与 6 项门禁全绿）
  - 在 `crates/specdraw-core/src/ir/mod.rs` 为 `NodeOverride` 新增可选 `x: Option<f64>` / `y: Option<f64>`（`skip_serializing_if = "Option::is_none"`），同步 `Document::merge_overrides` 与 `ir/validate.rs` 有限数校验
  - 在 `layout/{flowchart,layered,arch,mindmap,sequence}.rs` 统一按展开前画布左上角坐标应用 `(x, y)` 锚定 + `dx/dy` 偏移，纳入分组重算（`moved_nodes`），并避免丢弃的未锚定 Dagre 包围盒撑大最终画布尺寸
  - 补齐全 7 类图种单元测试（含删边后剩余节点 `0.0px` 零漂移反向验证与 YAML 无损往返校验）并跑通全仓 6 项门禁
- [x] **S8.2** *(DONE)*: 在 `specdraw-studio` (`state.rs`) 落地拓扑修改自动空间冻结、`Auto-Layout` 一键重排与画布编图原语 — 让增删改连线与节点 0px 跳变且一步可撤销（提交 `6d6339f`；落地 `pin_all_node_positions`、`auto_layout`、`add_node_at`、`add_connected_node`、`insert_node_on_edge`、`reconnect_edge`、`reverse_edge`、`disconnect_node_edges` 与 `incident_edges`，覆盖全 7 类图种单步原子 Undo，137 项全仓测试与 6 项门禁全绿）
  - 新增 `pin_all_node_positions` 并在 `delete_entity` / `delete_multi_nodes` / `add_node` / `add_edge` / `duplicate_selected_node` 等拓扑改动前同快照锁定当前视觉坐标，同时升级单/多节点拖拽与对齐分布逻辑对已锁定节点直接更新 `x`/`y`
  - 实现 `auto_layout()`（清空 `x/y/dx/dy` 保留样式/色调/宽度）、`add_node_at(svg_x, svg_y, shape_hint)`、`add_connected_node`、`insert_node_on_edge`、`reconnect_edge`、`reverse_edge`、`disconnect_node_edges` 与 `incident_edges`（覆盖全 7 类图种且均为单步原子 Undo）
  - 补齐全 7 类图种增/插/改连/反连/断线/自动重排与 Undo/Redo 单测并跑通全仓 6 项门禁
- [x] **S8.3** *(DONE)*: 在 `viewport.rs` 与 `viewport.js` 落地 60fps 节点 4 向端口连线、拖空白建新节点、边端点改连/断线与右键缺陷修复 — 严守零高频帧 IPC 红线（提交 `31fccb5`；修复 macOS `Ctrl+Click`、Text 节点命中与精确 `svg_x`/`svg_y` 透传，落地 4 向节点端口拖连/拖空白建新节点、点选连线模式及边起止端点拖拽改连/红线断线，`viewport_js_test.mjs` 零高频 IPC 仿真与全仓 137 项测试及 6 项门禁全绿）
  - 修复 macOS `Ctrl+Click` 被误当左键拖拽、`Text` 节点（`nodeType === 3`）命中失效、右键携带精确 `svg_x`/`svg_y` 及二次右键关闭竞态
  - 在悬停/选中节点渲染 4 向连接端口（拖到目标节点提交 `connect_nodes_commit`，拖到空白 `>= 48px` 提交 `connect_to_new_node_commit`，`Esc` 取消）并支持 `start_connect_mode` 点选连线模式
  - 在选中连线渲染起/止可拖拽端点（拖至新节点提交 `reconnect_edge_commit`，拖离至空白 `>= 32px` 显红提示并提交 `disconnect_edge_commit`），在 `tests/viewport_js_test.mjs` 补齐零高频帧 IPC 仿真测试
- [x] **S8.4** *(DONE)*: 重构 5 类紧凑右键菜单、Inspector 关联边快断、`Auto-Layout` 入口、登记 `FB-diagram-008` 并完成全量验证与本地 `.app` 验收（提交 `4ad068a`；落地 5 类 `<= 12` 项可滚动右键菜单含左侧大纲树右键、二次右键 180ms 竞态防护、底部 `Auto-Layout` 与 `C` 键连线、Inspector `Connected Edges` 反向/快断与边插节点，登记 `FB-diagram-008`，全仓 138 项测试 + 6 项门禁全绿，Release 本地 `dist/SpecDraw.app` 编译签名与 `codesign --verify --deep --strict` 通过）
  - 升级 `app.rs` 与 `studio.css`（零 `backdrop-filter`、全部 Overlay 置于 `ResizablePanelGroup`/Transform 外部、全量补齐 SSR utility 守卫），接入空白画布/单节点/多节点/连线/左侧大纲树 5 类紧凑（`<= 12` 项 + 可滚动）右键菜单、快捷键 `C`、顶栏/菜单/`⌘K` `Auto-Layout` 及 Inspector `Connected Edges` 反向/断线列表
  - 同步右键选中逻辑（保留多选成员不丢多选），在 `docs/DIOXUS_UI_FEEDBACK.md` 登记 `FB-diagram-008`（`anchored_overlay` 纵向 `y` 钳制与右键外部关闭竞态）
  - 补齐 `dioxus-ssr` 回归测试，跑通全仓 6 项强制门禁并重编打包本地 `dist/SpecDraw.app` 完成端到端验收

## Stage 9: 全图种连线语义类型、节点形态/成员编辑与布局细节打磨 (v0.5.2)

- [x] **S9.1** *(DONE)*: 在 `specdraw-core` 向后兼容补齐连线语义类型并同步渲染器、Mermaid 导入与 AI Skill — 为 `ClassRelationKind` 新增无箭头实线关联 `link`、为 `FlowEdge` 新增 `bidirectional`、为 `MindmapRelation` 新增可选 `kind`（默认 `dashed`），统一补充全图种枚举元数据辅助方法（提交 `c909637`；全 7 类图种向后兼容序列化、UML `link` 无箭头、流程图双向与 Mermaid 导入对齐，全仓 139 项测试与 6 项门禁全绿）
  - 在 `crates/specdraw-core/src/ir/mod.rs` 新增 `ClassRelationKind::Link`、`FlowEdge.bidirectional`、`MindmapRelation.kind`（100% 向后兼容旧 YAML/JSON），并为跨端共用的枚举补齐 `ALL`/`as_str`/`label`/`symbol` 单一真相源方法
  - 同步 `layout/{class,flowchart,mindmap}.rs`、`import/mermaid/{class,flowchart}.rs`（消除 `--` 与 `<-->` 导入降级）及 `skills/specdraw/references/ir-quickref.md`，补齐内核单测并通过全仓 6 项门禁
- [x] **S9.2** *(DONE)*: 在 `specdraw-studio` (`state.rs`) 落地全 7 类图种连线语义、节点形态/类成员/ER 表列与图级布局参数编辑原语 — 全部操作支持单步原子 Undo 与节点 0px 零漂移（提交 `4a9ceff`；落地 `EdgeSemantics`/`NewEdgeStyle`/`NodeSemantics`/`DiagramLayoutConfig` 与全 7 类图种连线/节点/类成员/ER 列/方向编辑接口及回归测试，全仓 140 项测试与 6 项门禁全绿）
  - 新增 `EdgeSemantics` 强类型快照与编辑接口：UML 类图 7 种关系及两端多重性、ER 双向乌鸦脚基数与 `identifying` 实/虚线及常用预设、时序 4 种消息类型与 `activate`/`deactivate` 激活条、流程图与架构图线型/双向/步骤徽章、状态机线型与 `action`、导图关联线型，并扩展 Quick Connect 建边预设
  - 新增 `NodeSemantics` 与图级布局接口：全 7 类图种节点形状/构造型/角色/状态类型、状态机 `entry`/`exit`、架构 `featured`/`dashed`、导图分支方向/徽标、UML 类属性/方法 CRUD、ER 表列 CRUD 及图级 `direction`/`layout`/`autonumber` 切换，补齐全 7 类图种单测与 Undo/Redo 往返测试
- [x] **S9.3** *(DONE)*: 升级 Studio Edge Inspector、边右键菜单连线类型快切与 Quick Connect 选型（P0 UI） — 按 7 类图种精准呈现专业连线控件并隐藏不适用项（提交 `fdc4bb9`；落地全 7 图种连线语义卡片、边右键紧凑类型快切、时序图隐藏无效 A* 项与 Quick Connect 预设线型，全仓 140 项测试与 6 项门禁全绿）
  - 在 Edge Inspector 顶部新增按图种定制的「Relationship / Line Type」卡片：UML 7 种符号芯片与两端多重性、ER 4×4 乌鸦脚与 `1:1`/`1:0..1`/`1:1..*`/`1:0..*`/`N:M` 一键预设及 Identifying 开关、时序 4 种箭头芯片与 Activate/Deactivate（同时隐藏时序图无效的 A* 端口/走廊/拐点项）、流程图/架构/状态/导图 4 种线型与双向/步骤徽章/Action 输入
  - 在边右键菜单新增当前图种常用连线类型快切（保持紧凑可滚动与 Transform 外部挂载），并在节点 Inspector「Quick Connect」增加建边线型预设
- [x] **S9.4** *(DONE)*: 升级 Studio Node Inspector（全图种形态、UML 类成员与 ER 表列可视化轻编辑）与 Document 布局方向面板（P1 UI） — 让画布编图不切 YAML 即可完成完整模型定义（提交 `d5bda69`；接入 7 图种节点形态、UML 属性/方法与 ER 表列行内 CRUD 及图级方向/导图布局/时序自动编号，全仓 140 项测试与 6 项门禁全绿）
  - 在 Document 面板增加 `Direction`（`TB`/`LR`/`BT`/`RL`）、导图布局（`Balanced`/`Right`/`Left`）与时序 `Autonumber` 开关
  - 在 Node Inspector 增加全 7 类图种语义形态切换、State `entry`/`exit` 动作、Arch `featured`/`dashed`、UML 类属性/方法行内 CRUD 卡片与 ER 表列行内 CRUD 卡片（全部严格隔离 IME 与全局快捷键，零 `backdrop-filter`）
- [x] **S9.5** *(DONE)*: 补齐 `dioxus-ssr` 回归测试、登记中英文 UI 切换 Backlog、跑通全仓 6 项强制门禁并重编验收本地 `dist/SpecDraw.app`（提交 `02152a0`；新增全 7 图种 Stage 9 SSR 回归测试与 CSS utility 守卫扩展，全仓 141 项测试、`clippy -D warnings`、`fmt`、双 `wasm32` 与 `viewport_js_test.mjs` 全绿，零 `backdrop-filter`/零生产 `unwrap`，Release 本地 `dist/SpecDraw.app` 编译签名与 `codesign --verify --deep --strict` 通过）
  - 在 `crates/specdraw-studio/src/app.rs` 补齐覆盖全 7 图种 Edge/Node Inspector、边右键快切、类成员/ER 列与图级方向的 `dioxus-ssr` 回归测试，保证 CSS utility 守卫 100% 通过
  - 在 `docs/vision-and-roadmap.md` 记录中英文 UI 切换（`en`/`zh-CN`）与主题微调至后续演进 Backlog；跑通全仓 6 项门禁并重编签名本地 `dist/SpecDraw.app`
- [x] **S9.6** *(DONE)*: 在 `specdraw-core` 实现全 7 图种统一的线型（`EdgeLineStyle`）与对称起终点箭头（`EdgeMarker`）SVG 渲染内核 — 支持任意方向自由组合并确保 CLI 导出与 Studio 像素一致（提交 `ab94fbf`；在 `EdgeOverride` 扩展 `line_style`/`start_marker`/`end_marker`，修复双菱形对称 `auto-start-reverse`，补齐 `marker-cross`/`marker-dot` 与按线色自动生成 `<marker>`，接入含 `sequence.rs` 在内的全 7 类图种与 `viewport.js`，全仓 142 项测试与 6 项门禁全绿）
  - 在 `crates/specdraw-core/src/ir/mod.rs` 新增 `EdgeLineStyle`（`solid`/`dashed`/`dotted`/`thick`）与 `EdgeMarker`（`none`/`arrow`/`open_arrow`/`hollow_triangle`/`filled_diamond`/`hollow_diamond`/`cross`/`dot`/`er_one`/`er_zero_one`/`er_one_more`/`er_zero_more`），以可选字段挂入 `EdgeOverride`（向后兼容且支持 `merge_overrides`），同步 `skills/specdraw/references/ir-quickref.md`
  - 升级 `crates/specdraw-core/src/render/svg.rs`：修复 `uml-filled-diamond`/`uml-hollow-diamond` 为 `refX="13" orient="auto-start-reverse"` 使其起终点对称贴边；补齐 `marker-cross`/`marker-dot`；改进 `ensure_colored_marker` 按实际线条色值自动匹配或按需生成对应色值 `<marker>`
  - 接入全部 7 类布局渲染器（`arch`/`flowchart`/`class`/`er`/`state`/`mindmap`/`sequence`），将 `sequence.rs` 升级为统一 `marker-start`/`marker-end` 管线（`MessageKind::Error` 默认绘制真实 `×` 端头），兼容 `viewport.js` 60fps 拖拽拉伸，补齐内核单测并通过全仓 6 项门禁
- [x] **S9.7** *(DONE)*: 在 `specdraw-studio` (`state.rs`) 落地可视化连线样式解析、智能语义回写与所见即所得端头互换原语 — 保持 `From`/`To` 稳定不乱跳且全部单步原子 Undo（提交 `4c7de01`；新增 `EdgeVisualStyle`、`set_edge_visual_style`/`set_edge_line_style`/`set_edge_start_marker`/`set_edge_end_marker`/`swap_edge_markers`，语义预设自动清旧 override，`reverse_edge`/`insert_node_on_edge` 同步迁移，全仓 143 项测试与 6 项门禁全绿）
  - 新增 `EdgeVisualStyle` 解析快照（返回当前生效的 `line_style`、`start_marker`、`end_marker`、`from_label`、`to_label` 及语义识别标签）与 `set_edge_line_style`、`set_edge_start_marker`、`set_edge_end_marker`、`swap_edge_markers`
  - 实现智能语义回写：命中当前图种标准语义（UML 7 种正向关系、ER 4×4 乌鸦脚 + 实虚线、时序 4 种消息、流程/架构/状态/导图标准线型与双向）时直写干净语义字段并清理冗余 override；反向或自由组合按所见即所得落盘 `overrides.edges.<key>`，保持 `From`/`To` 与节点位置 0px 零漂移
  - 同步 `reverse_edge`、`insert_node_on_edge` 与 `is_empty_edge_override`，补齐全 7 图种单测与 Undo/Redo 往返测试
- [x] **S9.8** *(DONE)*: 升级 Studio Edge Inspector 与边右键菜单为「真实 SVG 图形化连线构建器」 — 全面消除看不懂的文本符号与纯文本下拉框（提交 `f3f287b`；在 Edge Inspector 顶部打造实时 SVG 预览条与 `⇄` 互换端头、平铺 4 种 SVG 线型与朝左/朝右真实起终点箭头网格，并将预设与边右键菜单全面升级为 inline SVG 微型连线图示，零 `backdrop-filter`，全仓 143 项测试与 6 项门禁全绿）
  - 在 Edge Inspector 顶部打造实时 SVG 预览条（显示真实节点名、当前线型与起终点矢量箭头、语义徽标与一键 `⇄ 互换端头` 按钮），下方平铺紧凑的「① 线型」4 项 SVG 线条网格与「② 开始箭头（朝左绘制）/ ③ 结束箭头（朝右绘制）」真实矢量箭头网格（按 ER / UML / Sequence / 通用图种智能排序并支持展开更多端头）
  - 将下方 UML / ER / Sequence 快捷语义预设与**边右键菜单快切器**中的 Unicode/ASCII 文本符号全部替换为清晰的 inline SVG 微型连线图示（零 `backdrop-filter`、零 `ResizablePanel` 裁剪风险）
- [x] **S9.9** *(DONE)*: 补齐全 7 图种可视化连线构建器 `dioxus-ssr` 回归测试、跑通全仓 6 项强制门禁并重编签名本地 `dist/SpecDraw.app`（提交 `9f864ae`；新增全 7 图种 SVG 连线构建器与图形化右键菜单 SSR 回归及 CSS utility 守卫，全仓 144 项测试、`clippy -D warnings`、`fmt`、双 `wasm32` 与 `viewport_js_test.mjs` 全绿，零 `backdrop-filter`/零生产 `unwrap`，Release 本地 `dist/SpecDraw.app` 打包签名与 `codesign --verify --deep --strict` 通过）
  - 扩展 `crates/specdraw-studio/src/app.rs` SSR 回归测试覆盖实时 SVG 预览条、线型/开始箭头/结束箭头图形网格、互换端头及图形化边右键菜单，确保 CSS utility 守卫通过
  - 跑通 `fmt` / `clippy -D warnings` / `test` / 双 `wasm32` / `viewport_js_test.mjs`，重新编译打包并 `codesign --verify --deep --strict` 验收 `dist/SpecDraw.app`

---

## Stage 10 — IR 内联连线样式（方案 A）、Mermaid 无损导入增强与 Flowchart 升格分层架构图

- [x] **S10.1** *(DONE)*: 在 `specdraw-core` 为全 7 类图种边结构新增可选内联 `line_style` / `start_marker` / `end_marker`（方案 A），并在 7 套布局引擎落地 `override > inline > semantic default` 优先级与单测（提交 `f302cfb`；全仓 145 项测试、`clippy -D warnings`、`fmt` 与双 `wasm32` 全绿）
  - 在 `crates/specdraw-core/src/ir/mod.rs` 为 `ArchEdge` / `MindmapRelation` / `SeqMessage` / `FlowEdge` / `ClassRelation` / `ErRelation` / `StateTransition` 显式声明 3 个可选字段（保持 `#[serde(deny_unknown_fields)]` 与精确 JSON Schema，不使用 `flatten`）
  - 同步更新 7 套布局器（`arch`/`flowchart`/`class`/`er`/`state`/`mindmap`/`sequence`）按 `override > inline > semantic default` 解析线型与起终点箭头，补齐 YAML/JSON 往返、未知字段拒绝与优先级单测
- [x] **S10.2** *(DONE)*: 升级 Mermaid 导入器为无损连线/端头与 `linkStyle` 线型解析，并落地可选「SpecDraw 美学自动强化」（`--enhance`）（提交 `7ab04bf`；17 项 Mermaid 单测、CLI 测试、`clippy -D warnings`、`fmt` 与双 `wasm32` 全绿）
  - 升级 `flowchart.rs` 无损保留 `---`/`===`/`-.-`（`end_marker: none`）、`--o`/`o--o`（`dot`）、`--x`/`x--x`/`-.-x`（`cross` + `kind: error` + 精确线型）及 `linkStyle` 的 `stroke-dasharray`/`stroke-width`
  - 升级 `class.rs`（`<-->`/`<..>`/`*--*`/`o--o` 0 告警无损双向符号、`A .. B` 无损虚线无箭头）与 `sequence.rs`（`<<->>`/`<<-->>` 0 告警无损双箭头）
  - 新增 `MermaidImportOptions.enhance`（默认 `false`），按节点形态/角色语义自动补齐缺失 `tone` 并为主链路开启 `animated: true`（不覆盖已有 `classDef`/`style`/`linkStyle`）；接入 CLI `--enhance` 与 MCP `specdraw_import.enhance`
- [x] **S10.3** *(DONE)*: 在 `specdraw-core` 实现确定性 `convert_flowchart_to_arch` 升格引擎并接入 CLI (`--as-arch`) 与 MCP (`target_kind`)（提交 `0953eea`；平面与嵌套子图流程图全绿通过 8 项几何质检，CLI/MCP 测试、`clippy -D warnings`、`fmt` 与双 `wasm32` 全绿）
  - 将 `flowchart` 的 `subgraph` 拓扑排序映射为 12 列泳道 `ArchLayer`（无分组时按无环拓扑层级智能分泳道），每行限宽自动分排并保留节点形态/连线样式/主链路步骤徽章与图例，验证多组样例转换后 8 项几何质检全绿
  - 在 CLI `specdraw import` 新增 `--as-arch` 标志，在 MCP `specdraw_import` 新增可选 `target_kind: "arch"` 参数并补齐回归测试
- [x] **S10.4** *(DONE)*: 在 `specdraw-studio` (`state.rs`) 落地选项 A 内联回写、`import_mermaid_source_with_options` 与可单步 Undo 的 `convert_flowchart_to_arch`（提交 `64c6cc9`；全 7 图种内联 YAML 写回、重置 overrides 保留、`enhance` 与 `arch` 升格/撤回单测及 `clippy -D warnings` 全绿）
  - `edge_visual_style` 按 `override > inline > semantic default` 解析；`set_edge_visual_style` 将非标准连线样式直写边内联字段并清理 `overrides.edges.<key>` 冗余视觉项，确保 `Reset Overrides` 保留内联样式
  - 同步全部语义预设修改器、`reverse_edge` 与 `insert_node_on_edge` 维护内联样式字段，补齐全 7 图种单测与 Undo/Redo 往返测试
- [x] **S10.5** *(DONE)*: 升级 Studio UI (`app.rs`)：Mermaid 导入弹窗加入「SpecDraw Auto-Enhance」开关，Flowchart Document 面板加入显式「Upgrade to Layered Arch」按钮并补齐 `dioxus-ssr` 回归测试（提交 `cc99f59`；21 项 SSR 测试含 CSS utility 守卫与 `clippy -D warnings` 全绿）
  - 复用 `dioxus-shadcn` `Switch` / `Button` 控件，零 `backdrop-filter`、严格保持 CSS utility 守卫与 IME/快捷键隔离
- [x] **S10.6** *(DONE)*: 同步 AI Skill 速查卡与 IR 规范文档，跑通全仓 6 项强制门禁并重编签名本地 `dist/SpecDraw.app`（提交 `fd52fad`；全仓 150 项测试、`clippy -D warnings`、`fmt`、双 `wasm32`、`viewport_js_test.mjs` 全绿，零 `backdrop-filter`/零生产 `unwrap`，Release 本地 `dist/SpecDraw.app` 打包签名与 `codesign --verify --deep --strict` 通过）
  - 更新 `skills/specdraw/references/ir-quickref.md` 与 `docs/ir-spec-v0.1.md` 记录内联连线字段、`--enhance` 与 `--as-arch`
  - 跑通 `fmt` / `clippy -D warnings` / `test` / 双 `wasm32` / `viewport_js_test.mjs`，重新打包并通过 `codesign --verify --deep --strict` 验收 `dist/SpecDraw.app`
- [x] **S10.7** *(DONE)*: 在 `specdraw-studio` 内置子集化 SIL OFL 1.1 中英 1:2 等宽字体 (`Maple Mono CN`) 并落地持久化代码字体/字号配置模块 (`preferences.rs`)（提交 `f0422dd`；`MapleMonoCN-Regular.woff` 1.31 MiB 严格 `2.0000:1` 宽比验证通过，`fonts` 与 `preferences` 单测及 `clippy -D warnings` 全绿）
  - 下载官方 `MapleMono-CN` (`v7.9`) 校验 SHA-256，使用 `hb-subset` 子集化（ASCII + Latin + 技术符号 + GB2312 常用汉字与全角标点）放入 `crates/specdraw-studio/assets/fonts/`，并在 `fonts.rs` 注入 `@font-face`（不改动 `specdraw-core` 的 5 套 SVG 字体）
  - 新增 `crates/specdraw-studio/src/preferences.rs` 支持预设字体（内置 `Maple Mono CN` / `JetBrains Mono` / 系统 `Monaco` / `SF Mono` / `Menlo` / `Custom`）与字号（`10–20px`）校验、CSS 注入安全转义及原子落盘 `preferences.json`，补齐单测
- [x] **S10.8** *(DONE)*: 修复弹窗 `Switch` 滑块错位与 `AspectRatioOutOfRange` 诊断交互，并在 Studio 接入代码字体/字号实时设置（IR + Mermaid 共用）（提交 `d9d08dc`；修复 `@property --tw-translate-*` 继承错位、Mermaid 弹窗 `max-w-xl` 与 `Tab` 缩进、`1 warning` 单复数、反引号 inline code、一键 `Switch to TB/LR` & `Upgrade to Arch` 快捷修复及 `Code Editor` 字体/字号实时配置，83 项 Studio 测试与 `clippy -D warnings` 全绿）
  - 在 `studio.css` 为 `--tw-translate-x`/`--tw-translate-y` 补充 `@property { inherits: false; }` 与显式水平位移，修复弹窗内 `Switch` 滑块上漂；放宽 Mermaid 导入弹窗至 `max-w-xl`、防标题折行并优化开关间距
  - 修复顶栏 `1 warning` 单复数、Lint 建议反引号改渲染为 inline code 胶囊，并为 `AspectRatioOutOfRange` 提供一键 `Switch to TB/LR` 与 `Upgrade to Arch` 快捷修复按钮（无嵌套 `<button>`）
  - 在 `Theme` 面板与 IR 工具栏 / `View` 菜单 / `⌘K` 接入「Code Editor」字体预设、自定义字体名、字号步进器与中英混排实时预览；同步 `viewport.js` 动态行高滚动与 Mermaid 输入框 `Tab`/`Shift+Tab` 缩进
- [x] **S10.9** *(DONE)*: 补齐 `dioxus-ssr` 与 `viewport_js_test.mjs` 回归测试，跑通全仓 6 项强制门禁并重编签名验证本地 `dist/SpecDraw.app`（提交 `b12cedf`；全仓 154 项测试 0 失败、`clippy -D warnings`、`fmt`、双 `wasm32` 与 `viewport_js_test.mjs` 全绿，零 `backdrop-filter`/零生产 `unwrap`，Release 本地 `dist/SpecDraw.app` 打包签名与 `codesign --verify --deep --strict` 通过）
  - 覆盖 `@property` 隔离、Mermaid 弹窗布局、`AspectRatioOutOfRange` 一键修复、单复数、代码字体/字号 CSS 变量与动态行高滚动测试
  - 跑通 `fmt` / `clippy -D warnings` / `test` / 双 `wasm32` / `viewport_js_test.mjs`，重新打包并 `codesign --verify --deep --strict` 验收 `dist/SpecDraw.app`
- [x] **S10.10** *(DONE)*: 修复代码字体在 IR 高亮层/Mermaid 弹窗生效与顶栏误显子菜单箭头，并为 Mermaid 导入弹窗落地纯 Rust 语法高亮与同步行号槽（提交 `bdcf4a3`、`fc67897`；全仓 155 项测试 0 失败、`clippy -D warnings`、`fmt`、双 `wasm32` 与 `viewport_js_test.mjs` 全绿）
  - 重置 UA `code` 默认字体并向 `:root` 注入响应式代码字体/字号 CSS 变量，确保 IR 高亮层与 `.studio-shell` 外的 Mermaid 弹窗实时同步生效；收窄子菜单箭头选择器避免污染顶栏 `File`/`Edit`/`View`/`Theme`
  - 在 `highlight.rs` 新增零依赖 `highlight_mermaid_html`（覆盖全部 6 类 Mermaid 图种、YAML frontmatter、`%%` 注释、各类箭头/乌鸦脚、构造型与标签）并接入 `.studio-code-host` 行号槽、空态 placeholder 与零 IPC 滚动同步

---

## Stage 11 — Studio 中英双语界面 (`en` / `zh-CN`) 与应用级设置中心 (`Settings ⌘,`)

- [x] **S11.1** *(DONE)*: 扩展 `preferences.rs` 持久化全局设置并新增零依赖 `i18n.rs`（`en` / `zh-CN`）双语词典与系统语言探测（提交 `b4c184a`；向后兼容既有 `preferences.json`、接入 macOS `NSLocale::preferredLanguages` + POSIX 回退及全领域/14 项诊断双语翻译，162 项测试与 6 项门禁全绿）
  - 向后兼容既有 `preferences.json`（`#[serde(default)]`）：新增 `StudioPreferences` 涵盖 `locale`（`System`/`En`/`ZhCn`）、`appearance`（`FollowDocument`/`Light`/`Dark`）、代码字体/字号、`auto_apply_ir`、`show_grid`、`default_flow_mode`、`mermaid_auto_enhance`、`default_png_scale` 与 `default_export_themes`
  - macOS 通过已依赖的 `objc2-foundation` `NSLocale::preferredLanguages` 探测系统语言（兼容 Finder/Dock 启动无 `LANG` 场景），Linux/Windows 回退 `LC_ALL`/`LANG`；`cfg!(test)` 保持确定性默认 `En`
  - 新建 `crates/specdraw-studio/src/i18n.rs` 强类型 `UiLocale` 与覆盖全界面的中英双语翻译函数，补齐向后兼容、持久化与语言探测单测
- [x] **S11.2** *(DONE)*: 构建独立「设置」弹窗 (`Settings ⌘,`)、顶栏入口与界面明暗外观解耦，并精简右侧 `Theme` 面板（提交 `b8a8224`；挂载于工作台与 Transform 容器外，落地四大分组、顶栏齿轮入口与外观解耦，162 项测试与 6 项门禁全绿）
  - 基于 `dioxus-shadcn` `Dialog` 挂载于 `ResizablePanelGroup` 与 Transform 容器外，支持顶栏齿轮按钮、`File`/`View` 菜单、`⌘,` 快捷键、`⌘K` 与 IR 工具栏 `Aa` 入口直达
  - 四大分组：General（语言实时切换、窗口外观 Follow Document / Light / Dark）、Editor（代码字体/自定义字体/字号/中英预览、默认 Auto-Apply）、Canvas & Import（网格、默认连线动画模式、Mermaid Auto-Enhance）、Export & Data（默认 PNG 倍率与双主题、`preferences.json` 路径展示、`Clear Recent Files`、`Reset All Settings`）
  - 解耦 Studio 界面明暗 `ui_theme` 与文档 `theme.preset`（默认 Follow Document 保持原有行为），精简右侧 `Theme` 面板专注当前文档主题与 Token 并提供跳转 Settings 快捷入口
- [x] **S11.3** *(DONE)*: 完成 Studio 顶栏、四组菜单栏、左侧大纲/IR 侧栏、底部画布工具栏、Minimap 与状态栏全量中英双语化（提交 `e828a8f`；同步文件芯片、图种与质检徽标及拖放覆盖层，162 项测试与 6 项门禁全绿）
  - 覆盖顶栏芯片/按钮、`File`/`Edit`/`View`/`Theme` 菜单项、左栏 `Outline`/`IR` 切换与提示、底部 `Toolbar`（`+ Node`/`Auto-Layout`/`Undo`/`Redo`/`Flow`/`Fit`/`Map`）、`Minimap`、文件拖放覆盖层与状态栏
- [x] **S11.4** *(DONE)*: 完成右侧 `Inspector`（全 7 类图种）、`Lint` 质检卡片、`Theme` 与 `Export` 四大面板全量中英双语化（提交 `481bb7d`；覆盖全 7 图种节点/连线与 SVG 连线构建器、14 项诊断中文标题/建议与快捷修复，162 项测试与 6 项门禁全绿）
  - 覆盖 7 类图种节点/边/文档面板、SVG 图形化连线构建器与端头提示、多选对齐/分布面板
  - `specdraw-core` CLI/MCP 诊断 JSON 维持英文契约不变；Studio `Lint` 面板在 UI 层提供双语标题/说明/修复建议与快捷修复按钮（保留英文原始诊断码徽章）
- [x] **S11.5** *(DONE)*: 完成全部 7 个弹窗/浮层（5 类右键菜单、`⌘K` 命令面板、Mermaid 导入、新建图表、未保存防丢、快捷键速查、设置）、`Sonner` 通知与动态窗口标题中英双语化（提交 `e389b5c`；`⌘K` 支持中英双语关键词检索，长生命周期异步回调动态读取当前语言，164 项全仓测试与 6 项门禁全绿）
  - 升级 `state.rs::build_command_actions` 接收 `UiLocale`，`zh-CN` 模式下保留中英双语搜索关键词（输「导出」或 `export` 均可命中）
  - 同步 Toast 通知文案与 `• <file> — SpecDraw` 动态窗口标题
- [x] **S11.6** *(DONE)*: 补齐 `en` / `zh-CN` 双语与 Settings 弹窗 `dioxus-ssr` 回归测试，跑通全仓 6 项强制门禁并重编签名验收本地 `dist/SpecDraw.app`（提交 `a42a3f5`；扩展 CSS utility 守卫并新增全工作台/7 弹窗双语、`⌘K` 中英双语检索、`Lint` 中文建议+英文诊断码、浅/深外观解耦与容器外挂载 SSR 回归，全仓 165/165 测试、`clippy -D warnings`、`fmt`、双 `wasm32` 与 `viewport_js_test.mjs` 全绿，零 `backdrop-filter`/零生产 `unwrap`，Release 本地 `dist/SpecDraw.app` 打包签名与 `codesign --verify --deep --strict` 通过）
  - 扩展 `crates/specdraw-studio/src/app.rs` SSR 测试覆盖 Settings 四分组、外观解耦、中英切换及 CSS utility 守卫
  - 跑通 `fmt` / `clippy -D warnings` / `test` / 双 `wasm32` / `viewport_js_test.mjs`，重新打包并 `codesign --verify --deep --strict` 验收 `dist/SpecDraw.app`

---

## Stage 12 — 核心性能与安全加固、CLI / MCP / Skill 升级与 Studio 模块化重构 (`v0.6.0-prep`)

- [x] **S12.1** *(DONE)*: 加固 `specdraw-core` 数值边界并优化 A* 正交路由内存与大图耗时 — 消除超大坐标溢出/OOM 风险与 200 节点超线性分配（提交 `4bcc4f5`；补齐 `canvas`/`overrides`/`height_weight` 有限上下界校验与反向测试、跨边复用 `AStarScratch` + 代际版本号、网格状态上限与自适应步长、AABB 预过滤与分支定界早退，200N/320E 流程图 Release SVG 渲染由 `354.01ms` 降至 `113.84ms`（3.11×），全仓 166/166 测试与 6 项门禁全绿）
  - 在 `crates/specdraw-core/src/ir/validate.rs` 为 `canvas.{width,height,padding}`、`overrides.nodes.{x,y,dx,dy,width}` 与 `waypoints` 增加合理有限数值上限校验，并补齐越界输入报 `IR_SYNTAX_ERROR` 的反向验证测试
  - 在 `crates/specdraw-core/src/routing.rs` 用跨边复用的 `AStarScratch` + 代际版本号（generation counter）替换逐边大 `Vec` 分配，并对网格总状态数增加安全上限防溢出/OOM
  - 补齐 200 节点/320 边大图回归基准对比，验证无退化且内存与耗时显著下降
- [x] **S12.2** *(DONE)*: 在 `specdraw-core` 实现按需渲染目标 (`RenderTarget`) 并移除 `Academic` 空滤镜 — 削减 `validate` 与 Studio 预览期无效 `svg_usvg` 与光栅开销（提交 `30ed85e`；新增 `RenderTarget::{LintOnly, BrowserOnly, UsvgOnly, Dual}` 与 `Engine::render_with_target`，`validate` 跳过全部 SVG 发射、WASM/Studio 预览与仅 SVG 导出跳过 `UsvgExact`，移除 `Academic` 无效 `flood-opacity="0"` `#card-shadow` 滤镜，补齐 7 图种与 PNG/PDF 像素一致单测，全仓 167/167 测试与 6 项门禁全绿）
  - 在 `crates/specdraw-core/src/render/mod.rs` 区分 `LintOnly` / `BrowserOnly` / `Dual`（或导出期按需生成 `svg_usvg`），使 `Engine::validate` 与 Studio 交互预览不再白算 `UsvgExact` SVG
  - 修复 `crates/specdraw-core/src/render/svg.rs` `CanvasStyle::AcademicPaper` 发射 `flood-opacity="0"` 空 `<filter id="card-shadow">` 导致的无效离屏光栅化
  - 补齐单测验证 `validate` 诊断完全一致且 `resvg` PNG / `svg2pdf` PDF 导出保持 `0.00px` 像素一致
- [x] **S12.3** *(DONE)*: 升级 `specdraw` CLI — 新增 `convert` / `fmt` 子命令、多文件批量复用 `Engine`、`render --stdout` 与 `--scale` 严格校验（提交 `f55ead8`；新增 `convert --to arch` 与 `fmt --prune-overrides --in-place`、多文件批量 `validate`/`render` 复用单 `Engine`、`render --stdout` 单主题纯 SVG 管道输出及 `--scale` `[0.25, 8.0]` 反向校验，补齐 `tests/cli_integration.rs` 端到端集成测试，全仓 170/170 测试与 6 项门禁全绿）
  - 新增 `specdraw convert <INPUT|-> --to arch [--format yaml|json] [--out PATH]`（暴露 `convert_flowchart_to_arch` 给既有 IR 流程图）与 `specdraw fmt <INPUT|-> [--format yaml|json] [--prune-overrides] [--in-place]`（暴露 `prune_orphan_overrides` 与 YAML/JSON 规范互转）
  - 扩展 `specdraw validate` / `specdraw render` 支持多文件批量参数并复用单个 `Engine::bundled()`；为 `render` 新增 `--stdout` 输出单主题单格式 SVG 至标准输出
  - 对 `--scale` 强制校验 `(0.25..=8.0]`（拒绝负值、0 与超大值并退出非 0），同步更新 `--help` 与 CLI 集成单测
- [x] **S12.4** *(DONE)*: 升级 `specdraw mcp` 与开源 AI Agent Skill (`skills/specdraw/`) — 支持 `path` 直读、多模态 PNG 预览自检与新特性样例同步（提交 `98660da`；MCP 扩充至 7 个工具，支持 `path` 省 Token 输入、`include_png_preview` 标准 Base64 PNG `image` 块、`specdraw_convert`/`specdraw_format`/`specdraw_import.theme` 与严格 `themes`/`scale`/`formats` 校验；同步更新 `SKILL.md`/`ir-quickref.md` 与 `flowchart`/`class` 内联样式样例并新增 7 样例批量 `--strict` 集成测试，全仓 172/172 测试与 6 项门禁全绿）
  - 在 `crates/specdraw-cli/src/mcp.rs` 为 `specdraw_validate`/`specdraw_render`/`specdraw_import` 增加本地文件 `path` 输入项以节省上下文 Token；为 `specdraw_render` 新增可选 `include_png_preview: true` 返回标准 MCP `image`（Base64 PNG）供多模态 Agent 视觉自检，并严格校验 `themes`/`scale`
  - 补齐 `specdraw_import.theme` 参数，新增 `specdraw_convert` 与 `specdraw_format`（含 `prune_overrides`）MCP 工具及 stdio JSON-RPC 单测
  - 优化 `skills/specdraw/SKILL.md`（补充环境检测与安装指引、`--strict` 与 5 套主题、`arch` vs `flowchart` 选型与长宽比实战提示、`convert`/`fmt`/视觉自检流程）、同步 `references/ir-quickref.md`，并更新代表样例示范 Stage 9/10 内联连线样式（全样例通过 `validate --strict`）
- [x] **S12.5** *(DONE)*: 按真实变化边界模块化拆分 `specdraw-studio` 的 `state.rs`（11.5k 行）与 `app.rs`（13.6k 行），并消除隐藏态无效重算（提交 `535d5c9`；拆分为 `state/{mod,ops,edge_style,export,commands,tests}.rs` 与 `StudioCtx` + 12 个独立 `ui/*.rs` 子组件，落地关闭态弹窗/折叠侧栏/未激活 Tab 短路与 `use_memo` 缓存并补齐 SSR 回归测试，全仓 173/173 测试与 6 项门禁全绿）
  - 将 `crates/specdraw-studio/src/state.rs` 拆分为内聚子模块（`state/{mod,ops,edge_style,export,commands}.rs`），保持公开 API 与全部单元测试零回归
  - 将 `crates/specdraw-studio/src/app.rs` 拆分为独立子组件/子模块（`ui/{topbar,sidebar,canvas,inspector,lint_panel,theme_panel,export_panel,dialogs,settings,context_menu}.rs`），拆解 75 信号单体全量重跑
  - 为关闭态弹窗与未激活 Tab 短路 `highlight_ir_html`、`highlight_mermaid_html`、`build_command_actions_for_locale` 与 `rank_command_actions`，引入 `use_memo` 缓存高频派生计算，保持全部 SSR 与 CSS utility 守卫测试全绿
- [x] **S12.6** *(DONE)*: 优化 Studio 后台非阻塞导出与 macOS 触控板双指平移体验（提交 `02f26dd`；落地零轮询后台线程导出器 `run_in_export_thread` 与导出中状态指示，升级 `viewport.js` 区分触控板二维双指平移/手势会话锁定、捏合/`⌘+滚轮` 与外接鼠标滚轮缩放，全仓 175/175 测试、4 类滚轮 JS 仿真与 6 项门禁全绿）
  - 将 `Copy 2× PNG` 与批量 `Export Bundle`（SVG / PNG / PDF）迁至后台工作线程执行，消除导出时主线程与 `WKWebView` 短暂卡顿并提供进行中状态提示
  - 升级 `crates/specdraw-studio/assets/viewport.js` `onWheel` 区分触控板双指平移（`!ctrlKey && !metaKey` 二维平滑滚动）与捏合/`⌘+滚轮` 缩放（兼顾外接鼠标滚轮缩放），补齐 `tests/viewport_js_test.mjs` 仿真测试
- [x] **S12.7** *(DONE)*: 同步 WASM Bridge (`wasm.rs`)、浏览器 Playground 与中英文文档，并通过 Stage 12 全量门禁与本地 `.app` 验收（提交 `12c3035`；新增 `wasm_import_mermaid_opts` 与 `wasm_convert_to_arch`，升级 Playground 支持 Auto-Enhance、Flowchart → Arch 升格、触控板双指平移/捏合缩放与内联 Base64 字体 2× PNG 导出，`specdraw_core.wasm` 实测 `4.50 MiB`/0 host import；更新 4 份中英文 README，全仓 175+1(wasm) 项测试与 6 项门禁全绿，Release 压测 200N/320E `118.3ms`，本地 `dist/SpecDraw.app` 编译签名与 `codesign --verify --deep --strict` 通过）
  - 扩展 `crates/specdraw-core/src/wasm.rs` 与 `playground/index.html` 支持 Mermaid `enhance`、Flowchart → Arch 升格及字体一致的 2× PNG 导出，重编并验证 `specdraw_core.wasm` 体积 `< 5 MiB`
  - 更新 `README.md`、`README.zh-CN.md`、`crates/specdraw-core/README.md` 与 `crates/specdraw-cli/README.md` 同步 Stage 8–12 能力与版本号
  - 跑通全仓 6 项强制门禁 + Release 压测复测 + 重编签名验收本地 `dist/SpecDraw.app`

---

## Stage 13 — 上游 `dioxus-ui` 反哺、`v0.6.0` 正式发版与高价值新图种扩展 (`c4` / `gantt`)

- [x] **S13.1** *(DONE)*: 向上游 `dioxus-ui` 集中反哺 `FB-diagram-006` / `FB-diagram-007` / `FB-diagram-008` 并清理下游临时兜底（上游 PR #39/#40 合入并发布 `dioxus-shadcn 0.11.0` 至 crates.io，标签 `v0.11.0`；下游提交 `874da68` 升级至 `0.11.0`、移除 `ctx_opened_at` 180ms 兜底与 `::after` 箭头回退/豁免、透传 `AlertDialog` `data-testid` 并更新 `docs/DIOXUS_UI_FEEDBACK.md` 为 `LANDED`，全仓 180/180 测试与 6 项门禁全绿）
  - 在上游 `dioxus-ui` 独立分支落地 `AlertDialogAction`/`AlertDialogCancel` `..attributes` 透传、`MenubarSubTrigger` 内联 `<svg>` 箭头及 `anchored_overlay` 纵向 `y` 视口钳制与二次右键竞态修复，通过上游 `npm run verify` 与发版门禁
  - 本仓升级至新版本 `dioxus-shadcn`，移除下游 180ms 右键竞态兜底与 `after:[mask:` 豁免，更新 `docs/DIOXUS_UI_FEEDBACK.md` 状态为 `LANDED`
- [x] **S13.2** *(DONE)*: 完成 `v0.6.0` 开源发版校验与发布（`crates.io` + GitHub Release 四端 CLI/桌面安装包）（PR #3 合入 `main` @ `23842e6`，已推送 annotated tag `v0.6.0` 触发全平台 GitHub Release 流水线，`specdraw-core 0.6.0` 与 `specdraw-cli 0.6.0` 已成功发布至 `crates.io`；全仓 180/180 测试、`RUSTDOCFLAGS="-D warnings" cargo doc`、14/14 `--strict` 及 6 项门禁全绿）
  - 升级工作区版本至 `0.6.0`，通过 `cargo publish --dry-run --locked -p specdraw-core -p specdraw-cli` 与 `RUSTDOCFLAGS="-D warnings" cargo doc`
  - 复核 `.github/workflows/{ci,release}.yml` 全平台构建与校验和，经用户确认后打 tag 触发发版与 `crates.io` 发布
- [x] **S13.3** *(DONE)*: 扩展图种 8 — C4 软件架构模型 (`kind: "c4"`，Context / Container / Component) 并打通全端闭环（提交 `c9dd617`；落地 `C4Diagram` IR 与 8 类元素、`layout::c4` 纯 SVG 轮廓渲染器、`import::mermaid::c4`（`C4Context`/`C4Container`/`C4Component`）、CLI/MCP/Skill/WASM Playground 与 Studio 双语检查器及 Mermaid 高亮，新增 `fixtures/c4-ecommerce-containers.specdraw.yaml`、`fixtures/mermaid/c4-containers.mmd` 与 `skills/specdraw/examples/c4.specdraw.yaml`，全 5 套主题 0 错误/0 告警/0 交叉且 2× PNG 视觉目检通过，全仓 184/184 测试与 6 项门禁全绿）
  - 在 `specdraw-core` 新增 `C4Diagram` IR（人物/外部系统/系统/容器/数据库/队列、技术栈标签、虚线系统边界容器、带协议标注的关系连线），复用 `layout::layered` + 8px A* 正交路由 + 8 项几何质检
  - 扩展 Mermaid 导入器支持 `C4Context` / `C4Container` / `C4Component`，同步 CLI / MCP / Skill / WASM Playground 与 Studio 模板/检查器/双语界面及零告警黄金样例
- [x] **S13.4** *(DONE)*: 扩展图种 9 — 出版级甘特图 / 演进路线图 (`kind: "gantt"`) 并打通全端闭环（提交 `00ec71b`；落地零依赖公历与工期计算 `ir/gantt_time.rs`、`GanttDiagram` IR 与反向校验、纯 Rust 甘特图排版与 5 主题纯 SVG 渲染器 `layout/gantt.rs`、Mermaid `gantt` 导入器、CLI/MCP/Skill/WASM Playground 与 Studio 双语检查器及 Mermaid 高亮，新增 `fixtures/gantt-release-roadmap.specdraw.yaml`、`fixtures/mermaid/release-gantt.mmd` 与 `skills/specdraw/examples/gantt.specdraw.yaml`，全 5 套主题与 Mermaid 导入 0 错误/0 告警且 2× PNG 视觉目检通过，全仓 190/190 测试、`RUSTDOCFLAGS="-D warnings" cargo doc` 与 6 项门禁全绿）
  - 在 `specdraw-core` 新增 `GanttDiagram` IR（分组泳道、任务条、进度百分比、里程碑菱形、前置依赖连线与今日基线），实现纯 Rust 时间轴排版引擎、5 套主题渲染与确定性几何质检
  - 扩展 Mermaid 导入器支持主流 `gantt` 语法，同步 CLI / MCP / Skill / WASM Playground 与 Studio 模板/检查器/双语界面及零告警黄金样例
- [x] **S13.5** *(DONE)*: 为 `arch` / `flowchart` 增强高频云原生语义节点形态（替代单开冗余 `deployment` 图种）（提交 `0f9b671`；向后兼容扩展 `ArchShape` 与 `FlowShape` 新增 `cloud`/`gateway`/`cache`/`user`，在 `render/svg.rs` 落地四类纯 SVG 矢量轮廓与徽章图元并在 `arch`/`flowchart` 统一文本留白与 Gate 1 测量，支持 `flowchart -> arch` 1:1 形状保真升格与 Mermaid v11 `@{ shape: ... }` 语法导入，同步 Studio 中英双语检查器与 Skill 速查卡，全 5 套主题 0 错误/0 告警且 2× PNG 视觉目检通过，全仓 193/193 测试、`RUSTDOCFLAGS="-D warnings" cargo doc` 与 6 项门禁全绿）
  - 向后兼容扩展常用工程与云原生节点形状/图标（如 `cloud`、`gateway`、`cache`、`user`），同步渲染器、Studio 检查器、Skill 速查卡与全量回归测试

---

## Stage 14 — WASM 瘦身、GitHub Pages Live Playground、CLI 分发与开发体验及文档同步 (`v0.7.1`)

- [x] **S14.1** *(DONE)*: WASM Playground 体积深度优化 — 将 `schemars` 纳入默认开启的 `schema` feature、新增 `[profile.wasm-release]`（`opt-level = "z"`, `lto = "fat"`, `panic = "abort"`, `strip = true`）并实测验证 `specdraw_core.wasm` 远低于 `5 MiB` 红线（提交 `04dc946`；`specdraw_core.wasm` 由 `4.84 MiB` / gzip `1.56 MiB` 降至 `2.79 MiB` / gzip `0.98 MiB`，缩减 42.4%，0 host import 且 9/9 黄金样例 WASM 实机冒烟 0 错/0 警，全仓测试、三组 `wasm32` 检查、`clippy -D warnings` 与 `cargo doc -D warnings` 全绿）
  - 在 `crates/specdraw-core/Cargo.toml` 新增可选 `schema = ["dep:schemars"]` 并纳入 `default` 保持 crates.io SemVer 100% 向后兼容；在 `diagnostics.rs` / `ir/mod.rs` / `ir/validate.rs` 正确按 `#[cfg(feature = "schema")]` 条件编译
  - 在根 `Cargo.toml` 新增 `[profile.wasm-release]` 并更新 `playground/build-wasm.sh` 使用 `--profile wasm-release`；全量验证双 `wasm32` 检查、单测与实测优化前后原始/gzip 字节数
- [x] **S14.2** *(DONE)*: 落地 GitHub Pages 自动部署 Live Playground 与零后端 URL Hash 分享链接 — 新增 `.github/workflows/pages.yml` 与 `playground/share.mjs`，补齐自动化测试与 README 入口（提交 `1a38006`；`playground/share.mjs` + `share_test.mjs` 通过全 9 份黄金样例压缩往返、中文降级编码、256 KiB zip-bomb 防护与非法 Hash 反向校验；`.github/workflows/pages.yml` 接入 Node 24 Pages Actions 并同步 `ci.yml`/`release.yml` 与中英文 README）
  - 遵循 `modern-web-guidance` 规范在 `playground/share.mjs` 与 `playground/index.html` 实现 `CompressionStream('deflate-raw')` + base64url 分享链接（含降级无压缩编码、128 KiB 解压防炸上限、主题/流向还原、`hashchange` 监听与一键 Copy Share Link）并补齐 `node playground/share_test.mjs` 测试
  - 新增 `.github/workflows/pages.yml` 自动构建并部署零后端 WASM Playground 至 GitHub Pages；同步 `.github/workflows/{ci,release}.yml`（打包 `share.mjs` 并跑 `share_test.mjs`）及中英文 README Live Playground 入口
- [x] **S14.3** *(DONE)*: 完善 CLI 多渠道分发体验 — 配置 `crates/specdraw-cli/Cargo.toml` `[package.metadata.binstall]` 精确对齐 Release 产物，并新增带 SHA-256 校验的一键安装脚本 `scripts/install.sh`（提交 `723d1dd`；覆盖 macOS arm64/x86_64、Linux x86_64 与 Windows zip 产物，通过 `cargo metadata` 元数据校验与 `install.sh --dry-run`/反向平台拒绝校验，并同步中英文 README 与 `SKILL.md`）
  - 为 macOS (`arm64`/`x86_64`) / Linux (`x86_64`) / Windows (`x86_64`) 配置精确 `cargo-binstall` 元数据；编写支持 `--version` / `--install-dir` / `--dry-run` / `SHA256SUMS.txt` 校验的 POSIX `scripts/install.sh` 并做本地干跑与校验测试
  - 更新 `README.md`、`README.zh-CN.md`、`crates/specdraw-cli/README.md` 与 `skills/specdraw/SKILL.md` 安装方式，验证 `cargo publish --dry-run --locked -p specdraw-core -p specdraw-cli`
- [x] **S14.4** *(DONE)*: 补齐 CLI 开发者体验命令 — 新增事件驱动防抖 `specdraw watch` 与多 Shell 自动补全 `specdraw completions <bash|zsh|fish|powershell>`（提交 `f7bcfd2`；复用 `notify = "8"` 落地父目录监听与单 `Engine::bundled()` 防抖重渲染，零依赖输出 4 大 Shell 补全脚本并过 `bash -n`/`zsh -n` 与实时原子写/错误恢复集成测试，7 项单测 + 6 项端到端集成测试及 `clippy -D warnings` 全绿）
  - 在 `crates/specdraw-cli` 复用工作区 `notify = "8"` 落地父目录事件监听 + 零空闲轮询防抖 `specdraw watch <INPUT>...`（单 `Engine::bundled()` 跨保存复用、支持原子写重命名、错误不崩溃、支持 `--out-dir`/`--formats`/`--themes`/`--scale`/`--debounce-ms`/`--strict`/`--json`）
  - 零新增依赖实现 `specdraw completions <bash|zsh|fish|powershell>` 覆盖全 10 项子命令与枚举参数，修复 `schema --help` 遗漏 `gantt`，同步 `SKILL.md` / `ir-quickref.md` / CLI README 并补齐端到端集成测试
- [x] **S14.5** *(DONE)*: 同步真相源规格文档 (`docs/ir-spec-v0.1.md` & `docs/vision-and-roadmap.md`) 并完成 Stage 14 全仓门禁验收（提交 `8affce7`；全仓 198/198 Rust 测试 + 56/56 `wasm` feature 测试、`clippy -D warnings`、`fmt`、三组 `wasm32` 检查、`cargo doc -D warnings`、`cargo publish --dry-run`、`viewport_js_test.mjs`、`playground/share_test.mjs` 与 `scripts/install.sh` 干跑全绿）
  - 升级 `docs/ir-spec-v0.1.md` 覆盖全部 9 大图种（补充 `class`/`er`/`state`/`c4`/`gantt`）、云原生形态（`cloud`/`gateway`/`cache`/`user`）、5 套主题、内联连线样式与 `overrides` 完整契约
  - 更新 `docs/vision-and-roadmap.md` 同步 Stage 11 已落地的 Studio 中英双语界面与 v0.7 现状；跑通全部 6 项强制门禁、`share_test.mjs`、`install.sh --dry-run`、`cargo doc -D warnings` 与 `cargo publish --dry-run`

---

## Stage 15 — Live WASM Playground 语法高亮、顶栏与响应式布局修复、深色模式、交互体验与双语升级

- [x] **S15.1** *(DONE)*: 在 `specdraw-core::wasm` 补充零增量 `wasm_convert_format`（YAML ↔ JSON 无损互转）及原生单元测试（提交 `ad5b3d0`；复用 `Document::parse` / `to_yaml` / `to_json_pretty`，覆盖 YAML → JSON → YAML 无损往返与非法语法反向校验，通过 `fmt`/`clippy -D warnings`/`wasm::tests` 与 `wasm32` 检查）
  - 在 `crates/specdraw-core/src/wasm.rs` 暴露 `wasm_convert_format(ptr, len, to_json)` 与纯 Rust 内核 `convert_format_json_payload`，复用已有 `Document::parse` / `to_yaml` / `to_json_pretty`
  - 覆盖 YAML → JSON → YAML 无损往返及非法语法报错反向测试
- [x] **S15.2** *(DONE)*: 实现零依赖语法高亮模块 `playground/highlight.mjs`、中英双语模块 `playground/i18n.mjs` 及完整 Node 单元测试 `playground/highlight_test.mjs`（提交 `1652c1c`；覆盖 9 份黄金 IR 样例、全量 Mermaid 语料、XSS 反向转义、安全 `meta.slug` 提取、实体行定位、键盘缩进及中英词条键一致性校验，Node 测试全绿）
  - 复刻 Studio 同款 YAML / JSON 及全 8 种 Mermaid 方言高亮词法、错误行号提取、实体源码定位、`meta.slug` 提取与 `Tab`/`Shift+Tab`/`Enter` 缩进逻辑，严格 HTML 转义防 XSS
  - 编写 `playground/highlight_test.mjs` 覆盖 9 份黄金 IR 样例、8 份 Mermaid 语料、XSS 反向用例与 `en`/`zh` 词条键完整性校验
- [x] **S15.3** *(DONE)*: 全面升级 `playground/index.html`（P0 顶栏防裁切与语法高亮 + P1 深色模式/舞台自适应/拖拽分栏/节点定位/文件拖入/并行流式启动 + P2 中英双语切换）（提交 `9588bb2`；重构顶栏与原生 Popover 导出面板，接入 YAML/JSON/Mermaid 实时语法高亮、行号槽、错误行标红与缩进快捷键，落地防闪双态深色模式与画布主题舞台自适应、可拖拽分栏、节点/诊断定位源码、按 `meta.slug` 命名导出、本地文件拖入、并行 `Promise.all` 流式启动及中英双语切换）
  - 重构顶栏与编辑器工具栏消除折行与右边缘截断；为主 IR 编辑器与 Mermaid 弹窗落地行号槽、同步滚动高亮叠加层、错误行标红与缩进快捷键
  - 按 Modern Web Guidance 落地 `<meta name="color-scheme">` + FOUC 防闪 + `light-dark()` 双态深色模式与画布主题舞台自适应、原生 Popover 导出面板、可拖拽分隔条、点击节点/诊断跳转源码、按 `meta.slug` 导出文件名、拖拽导入本地文件、并行 `Promise.all` + `instantiateStreaming` 冷启动及中英双语切换
- [x] **S15.4** *(DONE)*: 重编 WASM Playground 产物、同步 CI/Pages/Release 工作流与文档，完成全仓门禁与真实浏览器视觉验收（提交 `56fcce8`；`specdraw_core.wasm` 实测 `2.82 MiB` / gzip `0.99 MiB`，全仓 198/198 Rust 测试 + `wasm::tests`、`fmt`/`clippy -D warnings`、双 `wasm32` 检查、三项 JS 单测及 Playwright `1280×800` 明暗/中英文/YAML↔JSON/Mermaid 弹窗/节点定位/错误行标红实机视觉验收全绿且 0 控制台报错）
  - 同步 `.github/workflows/{ci,pages,release}.yml` 与 `playground/README.md` 纳入 `highlight.mjs` / `i18n.mjs` 及 `node playground/highlight_test.mjs` 门禁
  - 执行 `./playground/build-wasm.sh` 验证 `specdraw_core.wasm` 体积，通过全仓 6 项强制门禁 + Node 测试 + 本地真实浏览器明暗/双语视觉截图验收

---

## Stage 16 — IR 校验器 2.0（AI 确定性护栏）、Markdown 文档管线 (`specdraw md`)、VS Code 扩展与 `v0.8.0` 发版

- [x] **S16.1** *(DONE)*: 增强 `specdraw-core` IR 语法诊断与 `.specdraw` 可选单后缀兼容 — 为 `IR_SYNTAX_ERROR` 补齐精准行/列号、字段路径与合法字段/枚举 `Did you mean` 纠偏建议，并统一全端放行 `.specdraw` 可选别名（提交 `d5df24e`；在 `Diagnostic` 新增向后兼容 `line`/`column`/`field_path`，落地 `ir/syntax.rs` Damerau-Levenshtein + 高频 AI 别名表纠偏与内部标签枚举精准行号反查，全端接入 CLI/MCP/Watch/WASM/Studio 与 Playground 并对齐 `.specdraw` 可选单后缀别名；全仓 210 项 Rust 测试、3 项 JS 单测与 6 项强制门禁全绿）
  - 在 `crates/specdraw-core/src/diagnostics.rs` 为 `Diagnostic` 新增向后兼容可选字段 `line` / `column` / `field_path`（`skip_serializing_if = "Option::is_none"`）；新增结构化语法错误解析辅助，从 `serde-saphyr` / `serde_json` 错误中提取精确位置、未知字段/枚举名，并基于编辑距离给出高置信 `Did you mean "..."?` 修复建议
  - 保持默认标准后缀为 `.specdraw.yaml` / `.specdraw.json`（导出与外部导入均不引入自定义后缀）；同步补齐 `crates/specdraw-studio/src/recent.rs`（`classify_dropped_file`）、Studio 文件打开过滤、CLI 文件名 stem 剥离与 `playground/index.html` 拖入支持 `.specdraw` 单后缀别名（对齐 macOS `Info.plist`）
  - 补齐未知字段拼写错误、非法枚举值、YAML 缩进错位等反向校验单测与 `.specdraw` 往返单测
- [x] **S16.2** *(DONE)*: 落地 `specdraw-core` AI 语义质量质检层（Semantic Lint）与拓扑核对摘要 (`summary`) — 拦截「语法合法但逻辑漏画/烂图」的 AI 输出，让校验报告可确定性核对结构完整性（提交 `fe73aa9`；新增 `DISCONNECTED_NODE`/`DUPLICATE_EDGE`/`INCOMPLETE_DECISION`/`UNUSED_PARTICIPANT`/`PLACEHOLDER_TEXT`/`HIGH_EDGE_CROSSINGS` 6 项语义告警与 `ValidationSummary`，补全全部 6 条红→绿反向单测与 Studio 20 项诊断码中英双语翻译；全仓 211 项测试、9 份黄金样例、9 份 Skill 样例、9 份 Mermaid 语料 `--strict` 及 6 项门禁全绿）
  - 在 `crates/specdraw-core/src/diagnostics.rs`、`ir/validate.rs` 与 `lint.rs` 新增语义质量诊断码（`Warning`，`--strict` 下严格拦截）：`DISCONNECTED_NODE`（多节点图中的孤立无连线节点）、`DUPLICATE_EDGE`（相同起止与标签的重复平行边）、`INCOMPLETE_DECISION`（`flowchart` 决策菱形出度 `< 2`）、`UNUSED_PARTICIPANT`（`sequence` 未参与任何消息的参与者）、`PLACEHOLDER_TEXT`（`TODO`/`TBD`/`FIXME`/`...` 占位标签）与 `HIGH_EDGE_CROSSINGS`（交叉边超阈值告警）
  - 为 `ValidationReport` 新增可选紧凑拓扑摘要 `summary`（包含图种、层/分组概览、节点 ID 清单、孤立点与主链路路径），便于 AI Agent 核对是否漏画用户需求
  - 严格为每条新增语义质量规则编写红 → 绿反向验证测试，同步 Studio `i18n.rs` 新增诊断码中英双语说明，并验证全部 9 份黄金样例与 Skill 样例通过 `--strict` 零回归
- [x] **S16.3** *(DONE)*: 落地确定性安全自修 (`fix_document`)、`wasm_validate` 与 AI 强制校验 Hook / CI 模板 — 打通 CLI / MCP / WASM 一体化自愈与“防 AI 跳过校验”的强制护栏（提交 `facab03`；新增 `ir/fix.rs` 安全自修与幂等/安全拒绝测试、CLI `validate --fix [--in-place|--dry-run]` 与 4 大 Shell 补全、MCP `include_summary`/`fix`、`wasm_validate` (`RenderTarget::LintOnly`) 及 `skills/specdraw/hooks/` Hook/CI 模板并同步 `SKILL.md`/`ir-quickref.md`；全仓 216 项 Rust/WASM 测试、3 项 JS 单测、Hook 实机验证与 6 项门禁全绿）
  - 在 `crates/specdraw-core/src/ir/` 实现确定性无损安全自修（清理孤立 `overrides`、按 `ASPECT_RATIO_OUT_OF_RANGE` 安全翻转 `direction` `tb <-> lr` 或收紧过宽默认 `arch` 画布、合并完全重复的冗余平行边），接入 CLI `specdraw validate --fix [--in-place | --dry-run]` 与 MCP `specdraw_validate`（支持 `include_summary`）
  - 在 `crates/specdraw-core/src/wasm.rs` 暴露零渲染开销的纯校验接口 `wasm_validate(ptr, len)`（仅执行 `RenderTarget::LintOnly`，毫秒级返回诊断 JSON + `summary`），同步升级 `playground/index.html` 展示行/列号与语义告警
  - 新增标准 AI Agent 强制校验 Hook 模板（Claude Code / Antigravity / Cursor `PostToolUse` 自动触发 `specdraw validate --strict`）与 GitHub Actions 校验示例，同步 `skills/specdraw/SKILL.md` 与 `references/ir-quickref.md`
- [x] **S16.4** *(DONE)*: 实现 Markdown 文档围栏渲染与 CI 校验管线 (`specdraw md`) + DioxusPress 集成方案 — 让工程师在 Markdown 与文档站中直接编写 ```` ```specdraw ```` 并自动产出双主题 SVG（提交 `52c5a29`；零新增依赖落地 `crates/specdraw-cli/src/md.rs`，支持 `slug`/`theme`/`out_dir`/`embed`/`skip` 围栏元参数、内容哈希幂等增量跳过、`--write` 受控回写 `<picture>` 与 `--embed dioxuspress` 原生图片语法及 `--check` CI 门禁，同步 4 大 Shell 补全、`ir-quickref.md` 与 `docs/markdown-and-dioxuspress.md`；端到端红→绿反向集成测试与 6 项门禁全绿）
  - 在 `crates/specdraw-cli/src/md.rs` 实现零新增依赖的 `specdraw md <PATH|DIR>...` 子命令：扫描 Markdown 中 ```` ```specdraw ```` 围栏（支持 `slug=...`、`theme=...` 等元参数），复用单个 `Engine::bundled()` 增量生成 `.light.svg` + `.dark.svg`（内容哈希幂等跳过无变更块）
  - 支持 `--write`（在受控注释标记区回写或刷新 `<picture>` 双主题 HTML 片段）与 `--check`（CI 模式：任一围栏未过 `--strict` 校验或已生成 SVG 过期时返回非 0 并输出 JSON 诊断清单），同步更新 `specdraw completions`
  - 编写面向 DioxusPress / mdBook / GitHub Markdown 的集成文档，并补齐正常渲染、增量幂等与 `--check` 过期报红/刷新报绿端到端反向验证测试
- [x] **S16.5** *(DONE)*: 构建轻量 VS Code / Cursor 扩展 (`editors/vscode/`) — 复用 `specdraw_core.wasm`、`playground/highlight.mjs` 与 JSON Schema 提供开箱即用的补全、波浪线诊断与侧边实时预览（提交 `2714375`；零外部后端 TypeScript 扩展支持 `*.specdraw.{yaml,yml,json}`、`*.specdraw` 与 Markdown ```` ```specdraw ```` 代码块，绑定 `specdraw.schema.json` 与 TextMate 语法注入，接入 `wasm_validate`/`wasm_render` 实时行列波浪线诊断与遵循 Modern Web Guidance 的严格 nonce CSP 侧边预览，4 项真实 WASM 端到端测试 158ms 全绿并接入 `.github/workflows/ci.yml`）
  - 在 `editors/vscode/` 构建零外部后端 TypeScript 扩展：关联 `*.specdraw.yaml`、`*.specdraw.json`、`*.specdraw` 及 Markdown ```` ```specdraw ```` 代码块，绑定 `specdraw schema` 生成的 JSON Schema 实现字段/枚举补全
  - 接入 `specdraw_core.wasm` 的 `wasm_validate` 与 `wasm_render`：在编辑区提供精准行/列波浪线诊断（含修复建议），并在侧边 WebView 面板提供跟随 VS Code 明暗主题的零后端实时预览、缩放平移、导出 SVG 与点击图元跳转源码
  - 补齐构建/打包脚本与自动化单测，并将扩展编译与测试接入 `.github/workflows/ci.yml`
- [x] **S16.6** *(DONE)*: 完成 Stage 14–16 全量文档同步、全仓门禁验收与 `v0.8.0` 正式发版 — 合并交付 Stage 14（WASM/Pages/CLI 分发）、Stage 15（Playground 升级）与 Stage 16（IR 校验器 2.0 / `specdraw md` / VS Code 扩展）（PR #8 双端 CI 全绿合入 `main` @ `9e64a24`，已推送 annotated tag `v0.8.0` 触发全平台 GitHub Release 与 GitHub Pages Live Playground 部署，`specdraw-core 0.8.0` 与 `specdraw-cli 0.8.0` 已正式发布至 `crates.io`；全仓 218+1(`wasm`) 项测试、`RUSTDOCFLAGS="-D warnings" cargo doc`、`specdraw_core.wasm` `2.87 MiB` / gzip `1.01 MiB`、3 项 JS 与 `editors/vscode` 4 项真实 WASM 测试、18/18 `--strict` 校验及本地 Release `dist/SpecDraw.app` 签名验收全绿）
  - 升级工作区版本至 `0.8.0`，同步 `README.md`、`README.zh-CN.md`、`crates/specdraw-{core,cli}/README.md`、`docs/ir-spec-v0.1.md`、`docs/vision-and-roadmap.md` 与 `skills/specdraw/`
  - 跑通全仓 6 项强制门禁、`RUSTDOCFLAGS="-D warnings" cargo doc`、`cargo publish --dry-run --locked -p specdraw-core -p specdraw-cli`、全部 JS/Playground/VS Code 扩展测试及 Release 本地 `dist/SpecDraw.app` 验收
  - 经用户确认后合入 `main`、推送 `v0.8.0` 标签触发全平台 GitHub Release 并发布 `crates.io`

---

## Stage 17 — 确定性「代码 / Schema → 图」导入器 (`v0.9.0`)

- [x] **S17.1** *(DONE)*: 升级 `specdraw import` 支持 `--from auto` 自动格式探测与统一导入器分派 — 按真实来源文件后缀与内容签名自动识别 `mermaid` / `sql` / `cargo` / `openapi`（提交 `c7925af`；新增 `ImportFormat`/`ImportSourceFormat`/`ImportTargetKind`/`detect_import_format`/`import_source`，升级 CLI 默认 `--from auto` 与 `--to`、MCP `specdraw_import`、四款 Shell 补全与 Studio 拖放内容分类，补齐正反向单测，全仓 223 项测试与 6 项强制门禁全绿）
  - 在 `crates/specdraw-core/src/import/mod.rs` 实现确定性格式探测器（支持 `auto` 与显式格式参数），统一导入结果、告警与 `--enhance` 管线，同步 CLI、MCP `specdraw_import`、Studio 拖放识别与 `completions`
  - 补齐多格式正向探测与未知/损坏输入反向报错单测
- [x] **S17.2** *(DONE)*: 实现确定性 `SQL DDL → ER 图` 导入器 (`--from sql`) — 零依赖纯 Rust 解析 PostgreSQL / MySQL / SQLite 建表脚本直出出版级 `er` 图（提交 `4750eed`；新增 `import/sql.rs` 支持三方言 `CREATE TABLE`/`ALTER TABLE`/`CREATE UNIQUE INDEX`/表列注释、多 Schema 分组、全量乌鸦脚基数推导与 M:N 关联表识别，接入 CLI/MCP/`wasm_import_source`/Playground 与 Studio 拖放，PostgreSQL/MySQL/SQLite 三份黄金语料均以 0 错 0 警通过 `--strict` 验证）
  - 在 `crates/specdraw-core/src/import/sql.rs` 解析 `CREATE TABLE`、列类型、`PRIMARY KEY` / `FOREIGN KEY REFERENCES` / `UNIQUE` / `NOT NULL`、注释与基于约束自动推导乌鸦脚基数（`1:1` / `1:0..1` / `1:N` / 识别中间关联表）
  - 接入 CLI `specdraw import schema.sql`、MCP `specdraw_import`、WASM Playground 与 Studio 拖放 `.sql` 导入；补齐三方言黄金语料与 `--strict` 零错误验证
- [x] **S17.3** *(DONE)*: 实现 `Cargo.toml` / `cargo metadata → Arch / C4 图` 导入器 (`--from cargo`) — 一键将 Rust Workspace 依赖拓扑转为零告警分层架构图或 C4 容器图（提交 `57b8589`；新增 `import/cargo.rs` 零依赖解析完整/`--no-deps` `cargo metadata` JSON 与 Workspace/单包 `Cargo.toml`，实现无环拓扑泳道、传递外部依赖剪枝、重心横排降交叉与长尾外部依赖折叠卡片，实测本仓自身 `cargo metadata` 与 `Cargo.toml` 直出 `arch` 与 `--to c4` 均以 0 错 0 警通过 `--strict` 与 CLI/MCP/WASM 测试）
  - 在 `crates/specdraw-core/src/import/cargo.rs` 解析 `cargo metadata --format-version 1` JSON（及轻量 Workspace `Cargo.toml`），按无环拓扑层级映射到 `arch` 12 列泳道或 `c4` 边界模型，区分内部 crate 与关键外部依赖（支持折叠上限防大图爆炸）
  - 接入 CLI / MCP，实测对本仓库自身 `cargo metadata` 直出 0 错 0 警架构图并纳入集成测试
- [x] **S17.4** *(DONE)*: 实现 `OpenAPI 3.x → Sequence / Arch 图` 导入器 (`--from openapi`) — 从 YAML/JSON OpenAPI 规格确定性生成 API 架构总览图或接口调用时序图（提交 `1921053`；新增 `import/openapi.rs` 零新增依赖解析 OpenAPI 3.0/3.1 YAML/JSON，支持按 Tag 输出 12 列 `arch` 总览图与 `--to sequence` 自动编号调用时序图，补齐 `fixtures/openapi/{commerce-api.yaml,webhooks-api.json}` `--strict` 零错零警验证及 CLI/MCP/Studio/WASM/Playground 全端接入，同步 7 份中英文文档；全仓 237+1(`wasm`) 项测试、`clippy -D warnings`、`fmt`、`cargo doc -D warnings`、双 `wasm32` 检查、3 项 JS 单测、`editors/vscode` 4 项测试及 `specdraw_core.wasm` `3.06 MiB` / gzip `1.08 MiB` 真实运行时冒烟全绿）
  - 在 `crates/specdraw-core/src/import/openapi.rs` 解析 OpenAPI 3.0/3.1 的 `servers`、`tags`、`paths`、`operations` 与 `components.schemas` 关联，支持按 Tag 生成 `arch` 总览图或按端点生成 `sequence` 调用时序图
  - 接入 CLI / MCP / Studio 与黄金 OpenAPI 样例 `--strict` 端到端测试，完成 Stage 17 全仓门禁与文档同步

---

## Stage 18 — 审美护城河与高价值交付导出 (`v0.10.0`)

- [x] **S18.1** *(DONE)*: 内置纯 SVG `<path>` 技术栈矢量图标库 (`icon` 字段) — 显著提升 `arch` / `c4` / `flowchart` 云原生与系统架构图出版质感（提交 `3093b48`；新增 `render/icons.rs` 33 枚 24×24 纯 `<path>` 技术栈图标，接入 `ArchNode`/`FlowNode`/`C4Element`、`validate.rs` 别名/拼写 `Did you mean` 校验、全 3 图种布局内边距与槽位替换及 Desktop Studio 双语实时矢量预览选择器，同步 Schema/Skill/黄金样例 `arch-cloud-ai-icons.specdraw.yaml`，通过全仓 242 项测试、双 `wasm32`、VS Code 扩展测试及全 5 主题 2× PNG 目检）
  - 在 `crates/specdraw-core/src/render/icons.rs` 内置首批约 30 个高频极简技术栈矢量图标纯 SVG `<path>`（覆盖语言、数据库、消息队列、云原生、网关、终端与 AI/LLM 场景），严守零 `<foreignObject>`、零外链图片且自适应 5 套主题配色
  - 在 `ArchNode` / `FlowNode` / `C4Element` 向后兼容新增可选 `icon: Option<String>`，并在 `validate.rs` 校验合法图标名与 `Did you mean` 提示；同步 Studio 图标选择器、Skill 速查卡与全 5 主题 2× PNG 视觉目检
- [x] **S18.2** *(DONE)*: 构建 25+ 份高难度真实复杂大图视觉回归语料库并极限精修布局与 A* 路由引擎 — 系统性消除超大图下的隐性排布与路由瑕疵（提交 `4191190`；在 `fixtures/stress/` 建成 27 份覆盖全 9 图种的高压实战语料库，落地极坐标径向端口排序、直通 Z 通道最小交叉优选、LR/RL 分层图垂直自环+跨列水平默认端口及甘特短条标签/跨泳道垂直依赖 4 项根因精修，27/27 全部 0 错 0 警通过 `--strict` 并补齐 6 项回归测试与 200N/216E Release `~20ms` 性能锁，全仓 248 项测试与 6 项门禁全绿）
  - 在 `fixtures/stress/` 建设覆盖全 9 图种的 25+ 份高压实战语料（超长中英混排、高密交叉、多层嵌套子图、多环路重试、长时序嵌套片段、多边界 C4 与跨季度大甘特图）
  - 以回归测试驱动修复暴露的 A* 共线/拐角拥挤、标签避让、端口分配与大长宽比排布缺陷，全部锁定 `--strict` 门禁与 200N 性能回归基准
- [x] **S18.3** *(DONE)*: 实现原生可编辑矢量 `.pptx` 导出引擎 (`--formats pptx`) — 满足技术评审与管理层汇报的幻灯片二次编辑刚需（提交 `a604350`；新增 `render/pptx.rs` 置于可选 `export-pptx` feature gate 下零新增外部依赖复用 `flate2`/`crc32fast`/`roxmltree`，将纯 SVG 图元、33 枚图标、原生箭头/UML 与乌鸦脚端头、全出血主题背景及分组可编辑多行文本框映射为 ECMA-376 DrawingML 16:9 幻灯片并通过系统 `unzip -t`/Python `zipfile` 与 macOS QuickLook 浅深目检；全端接入 CLI/Watch/四款补全/MCP/Studio Export 面板并同步 6 份中英文文档，全仓 252 项 Rust 测试、`clippy -D warnings`、`cargo doc -D warnings`、双 `wasm32`、3 项 JS 与 VS Code 4 项真实 WASM 测试及 `3.09 MiB` / gzip `1.09 MiB` WASM 重编校验全绿）
  - 在 `crates/specdraw-core/src/render/pptx.rs`（纯 Rust OOXML + `zip`，放于可选 feature gate 保持 WASM 轻量）将确定性几何场景（语义形状、泳道、正交折线/箭头与真实字号文本框）映射为原生 PowerPoint DrawingML 矢量对象，使导出后的节点与文字可在 PowerPoint / Keynote / WPS 中直接选中编辑
  - 接入 CLI `specdraw render --formats pptx`、MCP `specdraw_render` 与 Studio `Export` 面板；补齐 OOXML ZIP/XML 结构校验、全 9 图种导出单测与 Stage 18 全仓门禁验收

---

## Stage 19 — Release 工程收尾、多源导入闭环、Compose/Prisma 导入器与语义架构 Diff (`v0.11.0`)

- [x] **S19.1** *(DONE)*: 完成 Release 工程收尾与展示刷新 — 补齐 VS Code `.vsix` 图标与自动化打包流水线、降低 `release.yml` macOS runner 并发峰值（4 机 → 1 机）、刷新 README 云原生/AI 图标展示图与实测指标（提交 `2210a04`；VS Code `sync-assets.mjs` 支持 `SPECDRAW_CLI_BIN` + 128px 图标并通过 4/4 测试，`release.yml` 拆分 `build-cli-macos` / `build-studio-macos` 单机双 target 串行并新增 `build-vscode-vsix` 产物任务，刷新 14 份纯 SVG showcase 含云原生/AI 图标并同步中英文 README，全仓 6 项强制门禁全绿）
  - 为 `editors/vscode/package.json` 补齐扩展图标（同步 `icon-128.png`），升级 `editors/vscode/scripts/sync-assets.mjs` 支持 `SPECDRAW_CLI_BIN` 复用预编 CLI，并在 `.github/workflows/release.yml` 新增 `build-vscode-vsix` job 输出 `specdraw-<version>.vsix` 纳入 `SHA256SUMS.txt`
  - 合并 `.github/workflows/release.yml` 中 `build-cli` 与 `build-studio` 的 macOS 双 target（`x86_64` + `aarch64`）至单台 `macos-15-intel` 顺序构建并令 `build-studio-macos` 排在 `build-cli-macos` 之后，将并发抢占 `macos-15-intel` 从 4 台降至峰值 1 台
  - 更新 `scripts/generate-showcase.sh` 纳入 `fixtures/arch-cloud-ai-icons.specdraw.yaml`（33 枚云原生/AI 图标），同步刷新 `docs/showcase/svg/`、`README.md` 与 `README.zh-CN.md` 展示图与实测 WASM 体积（`3.09 MiB` / gzip `1.09 MiB`）
- [x] **S19.2** *(DONE)*: 对齐 Studio 与 Live Playground 多源导入体验及图标样例曝光 — 补齐原生桌面端导入弹窗的多格式支持与 Playground 图标/Cargo 展示缺口（提交 `92e2b09`；桌面端导入弹窗全面接入 `ImportFormat::Auto`、SQL/Cargo/OpenAPI 预设、目标图种切换与 JSON/YAML 智能高亮，Playground 下拉首屏新增 `arch-cloud-ai-icons.specdraw.yaml` 并补齐 Cargo 预设、语义化目标单选组与滚动隔离，全仓 253 项 Rust 测试、3 项 JS 测试与 6 项强制门禁全绿）
  - 升级 `crates/specdraw-studio` 导入弹窗与菜单（`ui/dialogs.rs`、`ui/topbar.rs`、`ui/actions.rs`、`state/ops.rs`、`i18n.rs`）为统一多源「导入外部源码（Mermaid / SQL DDL / Cargo / OpenAPI）」，支持自动格式探测、内置预设、目标图种切换（如 Cargo → Arch/C4、OpenAPI → Arch/Sequence）与中英双语高亮，补齐 `dioxus-ssr` 与单测
  - 升级 `playground/index.html` 与 `playground/i18n.mjs`：示例下拉首屏新增 `arch-cloud-ai-icons.specdraw.yaml`（33 枚云原生/AI 矢量图标），同步多源导入弹窗文案、Cargo 预设、目标图种选项与 Node 自动化测试
- [x] **S19.3** *(DONE)*: 实现 Docker Compose (`--from compose`) 与 Prisma Schema (`--from prisma`) 零依赖确定性导入器 — 覆盖容器编排与全栈 ORM 两大高频真相源并打通全端闭环（提交 `f269749`；新增 `import/compose.rs` 自动按镜像名挂载 33 枚内置技术栈矢量图标并输出 `arch`/`c4`，新增 `import/prisma.rs` 解析 `datasource`/`enum`/`model`/`@relation`/`@@id`/`@@schema` 并推导乌鸦脚与隐式 M:N 输出 `er`，接入 `--from auto`、CLI/MCP/WASM/Studio 拖放与导入弹窗/Playground/4 款补全与 Skill，两份黄金语料 `fixtures/compose/cloud-ai-stack.compose.yaml` 与 `fixtures/prisma/saas-billing.prisma` 全绿通过 `--strict` 0 错 0 警，全仓 259 项 Rust 测试、WASM 测试、3 项 JS 测试与 6 项强制门禁全绿）
  - 新增 `crates/specdraw-core/src/import/compose.rs`（复用 `serde-saphyr` 解析 `docker-compose.yml`/`compose.yaml` 的 `services`/`image`/`depends_on`/`ports`/`networks`/`volumes`，按镜像名自动匹配内置 33 枚技术栈图标，支持导出 `arch` 泳道与 `--to c4` 容器模型）
  - 新增 `crates/specdraw-core/src/import/prisma.rs`（零外部依赖解析 `schema.prisma` 的 `datasource`/`enum`/`model`/`@id`/`@unique`/`@relation`/`@@id`/`@@unique` 与可选/数组修饰符，确定性推导乌鸦脚基数并生成出版级 `er` 图）
  - 接入 `--from auto` 确定性探测、CLI / MCP / WASM / Studio / Playground / 4 款 Shell 补全与 AI Skill，补齐 `fixtures/compose/`、`fixtures/prisma/` 黄金语料 `--strict` 零错零警回归与正反向单测
- [x] **S19.4** *(DONE)*: 实现确定性语义架构 Diff 与可视化变更图（`specdraw diff` + MCP `specdraw_diff`） — 让 Git PR 与 AI 审阅可一键产出精准架构增删改报告与红/绿/琥珀高亮 SVG（提交 `66cfaf7`；新增 `specdraw-core::diff` 跨全 9 图种忽略空白与 `overrides` 识别增删改分组/节点/ER 列/UML 成员/连线与破坏性变更，落地 `render_diff_svg` 零 `<foreignObject>` 三色高亮叠加与底部摘要/删除条，接入 `specdraw diff` CLI 含 `--from`/`--render-svg`/`--fail-on-breaking`、MCP 第 8 工具 `specdraw_diff`、4 款补全与 Skill/README，全仓 264 项 Rust 测试、WASM `3.14 MiB` / gzip `1.11 MiB`、VS Code 4/4 真机 WASM 测试、3 项 JS 单测、`cargo doc -D warnings` 与 6 项强制门禁全绿）
  - 新增 `crates/specdraw-core/src/diff.rs` 对全 9 类图种执行忽略格式空白与 `overrides` 的强类型拓扑 Diff（精确识别新增/删除/修改的分组、节点、属性与连线，区分破坏性变更）
  - 实现可视化高亮 Diff 渲染（复用现有 9 图种布局与 5 套主题引擎，生成绿=新增 / 红=删除 / 琥珀=修改 + 变更徽标图例的纯 SVG，零 `<foreignObject>`）
  - 新增 `specdraw diff <OLD> <NEW>`（终端人类可读摘要、`--json`、`--render-svg <PATH>`、`--theme`、`--fail-on-breaking`）与 MCP `specdraw_diff` 工具，同步 4 款 Shell 补全、AI Skill、文档与全仓 6 项强制门禁验收

---

## Stage 20 — Release `.vsix` 修复与真实学术/复杂流程图质量攻坚 (`v0.11.1`)

> 源自真实学术论文绘图反馈（Phase 113 `FB-specdraw-01..08`）与 `v0.11.0` Release Run `#52217786530` 实测根因诊断。

- [x] **S20.1** *(DONE)*: 修复 Release 流水线 VS Code `.vsix` `tar` 解压失败（`.github/workflows/release.yml`）（提交 `f1c869e`；改为无成员过滤完整解压 `specdraw-cli-x86_64-unknown-linux-gnu.tar.gz` 并新增 `test -x prebuilt/cli/specdraw` 快速校验，本地 YAML 语法与相同 `tar -C ... .` 归档解压往返实测通过）
  - `build-cli` 以 `tar -C dist/pkg .` 归档出 `./specdraw` 成员，导致 `build-vscode-vsix` 指定 `specdraw` 成员过滤报 `Not found in archive`（exit 2）；改为直接完整解压该精简归档并验证可执行位与归档结构
- [x] **S20.2** *(DONE)*: 落地 `MISSING_GLYPH` 缺字形质检与内置字体 Unicode 覆盖提示（`FB-specdraw-08`）（提交 `09287cb`；新增 `DiagnosticCode::MissingGlyph` 与 Studio 21 项诊断双语覆盖、在 `TextEngine` 实现 `(is_mono, char)` 缓存缺字形扫描并接入 `Engine::validate`/`render_with_target` 覆盖全 9 图种，补齐 `U+1D40`→`^T` 红绿反向单测与 75 枚实测验证数学/希腊字符速查表）
  - 在 `specdraw-core::diagnostics` 新增 `DiagnosticCode::MissingGlyph`（`Severity::Error`）并同步 Studio `i18n.rs` 中英双语诊断文案
  - 在 `TextEngine` 新增缺字形扫描（捕获 `g.glyph_id == 0`，排除空白/控制字符），在 `Engine::render_with_target` 统一覆盖全 9 类图种 + `meta` + `legend` + 连线标签（全端 CLI / MCP / WASM / Studio / `LintOnly` 生效）
  - 补齐红→绿反向验证测试（`U+1D40` `ᵀ` 报红、ASCII `^T` 报绿），并在 `skills/specdraw/references/ir-quickref.md` 新增实测可用数学/希腊字符速查表与避坑指南
- [x] **S20.3** *(DONE)*: 修复 `flowchart` / `layered` 长标题子图与兄弟子图/外部节点边界重叠（`FB-specdraw-06`）（提交 `2be2142`；长标题分组改为居中对称扩展，新增共享有界迭代分离通道 `separate_groups_and_foreign_nodes` 覆盖 `flowchart`/`class`/`er`/`state`/`c4` 并补齐 TB/LR 双分支长标题与兄弟包回归单测，全量 135 项核心测试与 `clippy` 全绿）
  - 在 `layout/flowchart.rs` 与共享 `layout/layered.rs`（覆盖 `class`/`er`/`state`/`c4`）的 `enclose_nested_*_groups` 之后新增有界迭代分离通道：按排布方向（`TB`/`BT` 优先水平分离，`LR`/`RL` 优先垂直分离）整体平移重叠兄弟子图及全部后代节点（+24px 间距）、推开闯入子图的非归属节点并重新收紧外层嵌套分组
  - 纳入双分支长标题子图回归用例（脱敏复现 `360-JEPA` 拓扑），验证 0 `SUBGRAPH_BOUNDARY_VIOLATION` 与 0 `NODE_OVERLAP`
- [x] **S20.4** *(DONE)*: 修复 `flowchart` `start`/`end` 胶囊多行文字溢出与副标题宽漏检（`FB-specdraw-07`）（提交 `e5bdf1a`；胶囊圆角钳制 `min(h*0.5, 28)`、半圆弦长+`End` 内框边距统一接入测量/渲染/质检、自动加宽改用 `ceil_to_grid` 并补齐副标题 `TEXT_OVERFLOW` 红→绿反向验证测试）
  - 将 `Start`/`End` 胶囊圆角半径上限钳制为 `rx = (r.h * 0.5).min(28.0)`，在 `flow_shape_text_insets` 按半圆弦长几何公式计算首末行水平内缩（`End` 额外计入 `3.5px` 内框边距）并同步应用于自动加宽与 `build_lint_scene`
  - 修复 `flowchart.rs::build_lint_scene` 仅检测 `label_shaped.max_line_width` 而遗漏 `sub_shaped.max_line_width` 的漏洞，补齐胶囊超界报红→自动加宽报绿的反向验证测试
- [x] **S20.5** *(DONE)*: 落地 CJK/英文居中文本零依赖孤字均衡折行（`FB-specdraw-02`）（提交 `aef2db5`；在 `TextEngine` 新增 `shape_balanced` 按显式 `\n` 分段二分收窄孤字行宽并规避行首标点悬垂，接入 `flowchart`/`arch`/`c4`/`state`/`sequence` 居中标题与副标题，零新增依赖，全量 137 项核心测试与 `clippy` 通过）
  - 在 `crates/specdraw-core/src/text.rs` 为居中节点标题/副标题新增 `shape_balanced`：当多行折行末行宽 `< 0.40 * max_line_width` 时，在不增加行数且不破坏显式 `\n` 的前提下二分收窄最大行宽，消除 `"15/16 骨\n干提点"` 等孤字换行（零新增依赖、不增 WASM 体积）
  - 补齐 CJK 孤字均衡、显式 `\n` 保留与单行无副作用单元测试
- [x] **S20.6** *(DONE)*: 优化短水平边胶囊标签紧贴避让算法（`FB-specdraw-01`）（提交 `468f51e`；针对短水平段计算相交邻近节点 6px 紧贴上下候选位并新增 10px 临近连线光晕惩罚，消除高卡片超 64px 碰撞与泳道边线漂移，全量 138 项核心测试与 `clippy` 通过）
  - 在 `crates/specdraw-core/src/routing.rs` `place_pill_label` 中针对短水平段（`len < lw + 12.0`）补充基于相交邻近节点包围盒的紧贴候选位（`obs.y - lh/2 - 6.0` / `obs.bottom() + lh/2 + 6.0`），优先选择远离跨层连线拥挤侧的位置，避免粗步长跃迁至泳道顶底边线
  - 补齐短水平边胶囊标签贴靠距离与零碰撞回归测试
- [x] **S20.7** *(DONE)*: 为 `FlowchartDiagram` 新增可选 `legend` 图例支持并同步 Schema、跨线建议与 AI Skill（`FB-specdraw-03` & `FB-specdraw-05`）（提交 `e2193c2`；向后兼容新增 `FlowchartDiagram.legend` 并复用 `SvgCanvas::render_legend` 与 `MISSING_GLYPH`/转换保留，强化 `HIGH_EDGE_CROSSINGS` 走廊/泳道锚点建议，同步 `editors/vscode/media/specdraw.schema.json` 与 `skills/specdraw/references/ir-quickref.md`）
  - 在 `crates/specdraw-core/src/ir/mod.rs` 为 `FlowchartDiagram` 新增向后兼容可选字段 `legend: Vec<LegendItem>`，在 `layout/flowchart.rs` 复用 `SvgCanvas::render_legend`（同步纳入 `MISSING_GLYPH` 扫描与 `diff`）
  - 增强 `HIGH_EDGE_CROSSINGS` 修复建议文案（引导目的端外侧 `corridor` 或 `"layer:<id>"` 锚点），同步 `editors/vscode/media/specdraw.schema.json` 与 `skills/specdraw/references/ir-quickref.md`（含下标/上标与反引号规范）
- [x] **S20.8** *(DONE)*: 完成真实复现用例 2x PNG 视觉验收、全仓门禁、WASM 重编与 `v0.11.1` 正式发布（提交 `05ca728`，PR #14 双端 CI 全绿合入 `main` @ `3c5f358`；推送附注标签 `v0.11.1` 触发 Release Run `#52245191374` 全部 10 个 Job 绿灯产出 12 份产物含 `specdraw-0.11.1.vsix` 与 `SHA256SUMS.txt`；`specdraw-core 0.11.1` 与 `specdraw-cli 0.11.1` 已发布至 `crates.io`；本地 `dist/SpecDraw.app` 与 `dist/SpecDraw-aarch64-apple-darwin.dmg` 已重编并通过 `plutil`/`codesign --verify --deep --strict` 校验；全仓 272+1(`wasm`) 项测试、`specdraw_core.wasm` `3.16 MiB` / gzip `1.12 MiB`、3 项 JS 与 VS Code 4/4 真机测试全绿）
  - 用新引擎实测 `feedback_repro_360jepa_flowchart.specdraw.yaml`（验证 `U+1D40` 报 `MISSING_GLYPH`，修正 `^T` 后 `--strict` 0 错 0 警，2x PNG 目检无子图重叠、无胶囊截字、无孤字折行）
  - 升级工作区与 `editors/vscode/package.json` 至 `0.11.1`，重编 WASM Playground（验证 `< 4 MiB`），通过全仓 6 项强制门禁、`cargo doc -D warnings`、3 项 JS 测试、VS Code 4 项真机 WASM 测试与 `cargo publish --dry-run --locked`
  - 经用户确认后推送分支/PR、合入 `main`、打标 `v0.11.1` 验收全 9 个 Release Job 绿灯，发布 `crates.io` 并重编本地 `dist/SpecDraw.app`

---

## Stage 21 — 全仓 MIT 合规、开源社区基建、多平台分发与端体验补齐

- [x] **S21.1** *(DONE)*: 补齐全仓 MIT 协议文件与第三方内置字体 SIL OFL 1.1 合规声明 — 覆盖 `THIRD_PARTY_NOTICES.md`、`crates/{specdraw-core,specdraw-cli}` crates.io 打包、`editors/vscode`、`skills/specdraw`、全端 Release 产物与愿景文档统一 MIT 定位（提交 `d407826`；已验证全量文件 `cmp` 一致、Workflow YAML 与打包脚本语法通过、且 `cargo package --list` 确认 `specdraw-core` 与 `specdraw-cli` 均包含 `LICENSE` 与 `THIRD_PARTY_NOTICES.md`）
  - 新增根目录 `THIRD_PARTY_NOTICES.md`（附完整 SIL OFL 1.1 原文与 `Inter`/`JetBrains Mono`/`Noto Sans SC`/`Maple Mono CN` 四套字体上游信息）
  - 补齐 `crates/specdraw-core/`、`crates/specdraw-cli/`、`editors/vscode/`、`skills/specdraw/` 的 MIT `LICENSE` 与 `THIRD_PARTY_NOTICES.md`，纳入 `Cargo.toml` `include` 清单与 `editors/vscode/scripts/sync-assets.mjs`、`skills/specdraw/SKILL.md` frontmatter（`license: MIT`）
  - 补齐 `.github/workflows/release.yml`（`playground`/`skill`/CLI/Desktop 归档）、`scripts/package-studio-macos.sh` 与 `scripts/package-studio-linux.sh` 中的 `LICENSE` 与 `THIRD_PARTY_NOTICES.md`，在 `.github/workflows/ci.yml` 增加 `cargo package --list` 打包合规检查
  - 同步更新 `docs/vision-and-roadmap.md` 与 `docs/open-core-and-dsl-assessment.md`，移除与全仓统一 MIT 冲突的旧 Open-Core 商业分割描述并更新 Stage 20 为已交付
- [x] **S21.2** *(DONE)*: 同步文档、AI Skill、速查卡与 GitHub 仓库元数据漂移 — 修复 `README.md`/`README.zh-CN.md`、`skills/specdraw/` 与 GitHub 仓库 Description / Homepage / Topics 滞后项（提交 `25e9ae3`；已通过 `gh repo edit` 同步 GitHub 描述为 9 图种全栈能力、设置 Homepage 为 `https://specdraw.github.io/specdraw/` 并新增 5 枚 Topics）
  - 修正 `README.md` 与 `README.zh-CN.md` Workspace 表格（补齐 `Compose/Prisma`、`33 图标`、`PPTX`、`diff` 与 8 工具 MCP）、顶部补充 `crates.io`/`Release` 徽章、底部字体致谢补齐 `Maple Mono CN` 与 `THIRD_PARTY_NOTICES.md`
  - 修正 `skills/specdraw/SKILL.md` 第 3 节 MCP 列表（补 `specdraw_diff` 与 `Compose`/`Prisma`）及 `skills/specdraw/references/ir-quickref.md`（`render`/`watch` 补 `pptx`）
  - 更新 GitHub 仓库元数据（Description 反映 9 图种全栈能力、Homepage 指向 `https://specdraw.github.io/specdraw/`、补充 `c4`/`gantt`/`pptx`/`er-diagram`/`vscode-extension` Topics）
- [x] **S21.3** *(DONE)*: 补齐开源社区健康文件与 GitHub Issue/PR 模板 — `CHANGELOG.md`、`CONTRIBUTING.md`、`SECURITY.md`、`editors/vscode/CHANGELOG.md`、`.github/ISSUE_TEMPLATE/` 与 `.github/PULL_REQUEST_TEMPLATE.md`（提交 `74e3446`；4 份 Issue Template YAML 语法校验全通过）
  - 新增根目录 `CHANGELOG.md`（Keep a Changelog 格式梳理 `v0.4.0`–`v0.11.1`）与 `editors/vscode/CHANGELOG.md`
  - 新增 `CONTRIBUTING.md`（开发环境、6 项门禁、红→绿质检规则、Commit 规范与 `dioxus-ui` 反哺边界）与 `SECURITY.md`
  - 新增 `.github/ISSUE_TEMPLATE/{bug_report,diagram_lint_feedback,feature_request,config}.yml` 与 `.github/PULL_REQUEST_TEMPLATE.md`
- [x] **S21.4** *(DONE)*: 扩展多平台零摩擦分发（Linux ARM64 CLI + Windows `install.ps1` + VS Code 商店清单就绪）（提交 `1236175`；`release.yml` 新增 `ubuntu-24.04-arm` 原生构建 `aarch64-unknown-linux-gnu`，`install.sh` 实测 `--dry-run` 全 4 平台匹配，新增 `scripts/install.ps1` 含 SHA-256 校验，补齐 VS Code 商店清单字段与中英文安装文档）
  - 在 `.github/workflows/release.yml` 新增 `ubuntu-24.04-arm` 原生构建 `specdraw-cli-aarch64-unknown-linux-gnu.tar.gz` 并接入 `SHA256SUMS.txt`；更新 `scripts/install.sh` 支持 Linux `aarch64`/`arm64` 自动探测与校验
  - 新增 Windows PowerShell 一键安装脚本 `scripts/install.ps1`（支持 `-Version`/`-InstallDir`/`-NoVerify`/`-DryRun` 与 SHA-256 校验），同步安装说明至中英文 `README`、`crates/specdraw-cli/README.md` 与 `skills/specdraw/SKILL.md`
  - 完善 `editors/vscode/package.json` 与 `editors/vscode/README.md` 的 VS Code Marketplace / Open VSX 上架字段（`homepage`/`bugs`/`galleryBanner`/`qna`/MIT 声明）
- [x] **S21.5** *(DONE)*: 增强 VS Code / Cursor 扩展零后端高频命令 — 新增 YAML↔JSON 无损互转、6 源外部源码一键导入与严格 CSP 2× PNG 导出（提交 `4b6f650`；复用已编译 `specdraw_core.wasm` 零体积增长，补齐 `panelReady` 防竞态握手与内置 SIL OFL 字体嵌入，5/5 真机 WASM 自动化测试全绿）
  - 扩展 `editors/vscode/src/wasmEngine.ts` 封装已编译的 `wasm_convert_format` 与 `wasm_import_source`（零 Rust 变更、零 WASM 体积增长）
  - 在 `editors/vscode/src/{extension.ts,previewHtml.ts}` 与 `package.json` 新增 `specdraw.convertFormat`、`specdraw.importSource`（自动探测 Mermaid/SQL/Prisma/Compose/Cargo/OpenAPI）与 `specdraw.exportPng`（WebView 内嵌 SIL OFL `@font-face` + Canvas 2× 光栅化经原生保存弹窗落盘）
  - 在 `editors/vscode/test/extension.test.mjs` 补齐真实 WASM 格式转换、6 源导入、PNG 导出协议与 MIT `LICENSE` 校验测试
- [x] **S21.6** *(DONE)*: 为 SpecDraw Desktop Studio 新增双语「关于 SpecDraw / MIT 协议」弹窗并完成 Stage 21 全仓门禁验收（提交 `b4b9778`；新增 `Help` 菜单项、`cmd:about` 与挂载于 Transform 外的双语 `AboutDialog`，全仓 273 项 Rust 测试、`cargo fmt`/`clippy -D warnings`/`rustdoc -D warnings`、双 `wasm32`、3 项 JS、5 项 VS Code 真机 WASM 测试及 MIT `LICENSE` + `THIRD_PARTY_NOTICES.md` 打包一致性校验全绿）
  - 在 `crates/specdraw-studio` 新增双语 `AboutDialog`（从 `Help` 菜单与 `⌘K` 命令面板打开），展示品牌图标、版本（`CARGO_PKG_VERSION`）、IR 版本、MIT License、SIL OFL 1.1 字体致谢及一键拷贝仓库 / Playground URL，并补齐中英双语 `dioxus-ssr` 与模糊搜索回归测试
  - 全绿通过全仓 6 项强制门禁、`cargo doc -D warnings`、3 项 JS 测试、VS Code 扩展全量测试与 `cargo package --list` MIT `LICENSE` 合规检查，汇总交付待确认合并与发版
- [x] **S21.7** *(DONE)*: 新增本机一键编译安装脚本 `scripts/install-local.sh`（系统目录 CLI + `/Applications/SpecDraw.app` + `agy` Skill）、合入 `main`、发布 `v0.11.2`（GitHub Release 全平台 + `crates.io`）并完成本机系统级安装与验收（提交 `957cc8a` + `61d1ac8`，PR #15 双端 CI 全绿合入 `main` @ `94bb1a9`；推送附注标签 `v0.11.2` 触发 Release Run `#52260979774` 全部 11/11 Job 绿灯产出 13 份产物含 Linux ARM64 CLI `specdraw-cli-aarch64-unknown-linux-gnu.tar.gz`、`specdraw-0.11.2.vsix` 与 `SHA256SUMS.txt`；`specdraw-core 0.11.2` 与 `specdraw-cli 0.11.2` 已发布至 `crates.io`；已运行本机 `./scripts/install-local.sh` 完成 `/usr/local/bin/specdraw`、`/Applications/SpecDraw.app`（`plutil`/`codesign --verify --deep --strict` 全通过）与 `~/.gemini/skills/specdraw`（`diff -rq` 零差异 + `~/.agents/skills/specdraw` 软链）系统级安装与冒烟验收）
  - 编写 `scripts/install-local.sh`（自动识别 Cargo `target_directory`，支持 macOS/Linux 系统目录安装 `specdraw` CLI、原子替换 `/Applications/SpecDraw.app` + 签名校验、部署 `skills/specdraw` 至 `~/.gemini/skills/specdraw` 并同步 `~/.agents/skills/specdraw` 软链）并升级 `package-studio-macos.sh` 自动识别全局 `target-dir`
  - 升级全仓与 VS Code 扩展版本至 `0.11.2`，更新 `CHANGELOG.md` / `editors/vscode/CHANGELOG.md` / `docs/vision-and-roadmap.md`，通过全仓门禁与 `cargo publish --dry-run --locked`
  - 推送 PR 通过双端 CI 合入 `main`，打附注标签 `v0.11.2` 验收全平台 Release（含 Linux ARM64 CLI 与零告警 MIT `.vsix`），发布 `crates.io` 并执行本机 `./scripts/install-local.sh` 完成系统级安装验证

---

## Stage 22 — 高 ROI 收尾与路线 A：出版级引擎护城河深水区 (v0.12.0)

- [x] **S22.1** *(DONE)*: 评估并合入端口微折弯与 `flowchart` 子图顶栏通道修复（`fix/flowchart-port-stub-clearance` / `549c677` / PR #17）— 同步 `main` 主干并通过全仓 6 项门禁与双端 CI（已核验 `astar_search` 传入 `to_side` 施加 `+48` 端口朝向软罚分消除非 8px 对齐 `∩/∪` 微折弯、`flowchart.rs` 抽出 `SUBGRAPH_HEADER_GAP = 32.0` 与 `layered.rs` 对齐；274/274 本地测试及 Linux 5m07s + macOS 10m19s 双端 CI 全绿，PR #17 合入 `main` @ `17bc3bf` 并清理分支）
- [x] **S22.2** *(DONE)*: 落地零凭证高 ROI 自动化集成 — 新增官方可复用 GitHub Composite Actions（`.github/actions/setup-specdraw` 与 `.github/actions/md-check`），并在 `scripts/install-local.sh` 新增 `--register-mcp` 选项（提交 `767d649`；新增支持 Linux/macOS/Windows 与 SHA-256 校验的两套 Composite Actions、全量 `env:` 防注入、幂等 JSON 合并+`.bak` 备份与 `scripts/test_actions_and_install.mjs` 自动化测试并接入 CI，4 套 JS/脚本测试与严格 YAML 解析全绿）
  - `.github/actions/setup-specdraw/action.yml`：支持 `version` / SHA-256 校验 / 自动匹配 Linux x64/arm64、macOS arm64/x64、Windows x64 预编译 CLI 并注入 `PATH`
  - `.github/actions/md-check/action.yml`：在 CI 一键运行 `specdraw md check`（支持 `--strict`）守护仓库 Markdown 图表零漂移
  - `scripts/install-local.sh --register-mcp`：幂等写入或更新 `specdraw` stdio MCP 入口至 `~/.gemini/config/mcp_config.json`（含 `--dry-run` 与备份保护），补齐脚本验证测试与文档示例
- [x] **S22.3** *(DONE)*: 实现零依赖轻量内联上下标排版（`^{sup}` / `_{sub}`）与全端渲染透传 — 覆盖纯 SVG `<tspan>`、`resvg`/`svg2pdf`、`PPTX` DrawingML 与全 9 图种（提交 `a33c551`；零新增依赖、零 `<foreignObject>`，通过 `resvg` 像素质心实测、PPTX DrawingML `baseline="30000"`/`"-25000"`、全 9 图种与 2× PNG 视觉目检，全仓 279 项测试与双 `wasm32` 全绿）
  - 在 `crates/specdraw-core/src/text.rs` 扩展内联 span 解析与 `FontRun`（新增 `ScriptStyle::Normal | Sup | Sub`），复用 `Buffer::set_rich_text` 缩放字号并精确计算宽度、行高与基线偏移；保留反引号代码段字面量与 `\` 转义，零 `<foreignObject>`、零新增依赖、不增 WASM 体积
  - 在 `crates/specdraw-core/src/render/svg.rs` 输出纯标准 `<tspan>` 绝对基线定位，在 `crates/specdraw-core/src/render/pptx.rs` 映射为 DrawingML `baseline="30000"` / `"-25000"`，并联动 `MISSING_GLYPH` 建议文案提示 `^{T}` / `_{i}` 替代缺字 Unicode 上下标
  - 补齐红→绿测宽/折行/溢出质检/SVG/PPTX 回归测试，并对论文架构与公式标签样例进行 2× PNG 视觉目检
- [x] **S22.4** *(DONE)*: 支持自定义字体目录与多字体回退（`--font-dir` / `FontBundle::load_dir`）— 保持默认内置 SIL OFL 字体 CI 确定性，按需解锁繁体中文、日文、生僻学术字与团队品牌字体（提交 `ac51d79`；落地 `FontBundle::load_dir`/`with_dir`/`with_sans_family`/`with_mono_family`/`load_custom_font_faces`、CLI 全量 `--font-dir` 与 4 壳补全、Studio 设置项 + 动态 `@font-face` + 后台导出同步，全仓 6 项门禁与 282 项测试全绿）
  - 在 `crates/specdraw-core/src/text.rs` 扩展 `FontBundle::load_dir(path)` 加载外部 `.ttf`/`.otf`/`.ttc` 并支持按需配置自定义 sans/mono/fallback 字体族
  - 接入 `specdraw-cli`（`render`/`validate`/`md`/`watch` 的 `--font-dir` 参数）与 `specdraw-studio`（可选本地字体目录设置与 `@font-face` 同步）
  - 补齐缺字场景从报 `MISSING_GLYPH` 到加载外部字体后转绿的红→绿回归测试与非法目录 fail-fast 测试
- [x] **S22.5** *(DONE)*: 落地项目级配置文件 `specdraw.toml` — 统一管理仓库级默认主题、Token、`font_dir`、`out_dir`、`strict` 与 `md` 嵌入策略（提交 `8c00f8c`；落地零依赖 `specdraw-core::config` 精准行号解析、`.git` 隔离边界向上发现、`CLI > IR > specdraw.toml > defaults` 优先级、CLI 全命令 `--config`/`--no-config`/`--no-strict` 与 Studio 非破坏预览，全仓 6 项门禁、双 `wasm32` 零告警与 286 项测试全绿）
  - 在 `crates/specdraw-core` 定义强类型 `ProjectConfig` 与向上目录发现机制（支持 `--config` 显式指定与 `--no-config` 禁用，严禁越界加载）
  - 严格落实优先级 `CLI flags > document IR > specdraw.toml > built-in defaults`，接入 `specdraw-cli` 全量子命令与 `specdraw-studio` 打开项目文件时的默认配置识别
  - 补齐向上发现、优先级覆盖、非法 TOML 精准行号诊断与跨目录隔离单元测试
- [x] **S22.6** *(DONE)*: 强化正交总线捆绑路由（Orthogonal Bus / Trunk Routing）与 27 份高压语料确定性几何指标基线回归锁（提交 `baa240d`；实现拥塞感知共享干线轨道路由，宽裕 3–4 边保留独立 Z 路径、高扇出 `>=5` 或窄通道拥挤合并单干线对称圆角分支，1→5/5→1 2× PNG 目检通过；建立全量 27 份高压语料交叉数/折点数/边长/画布面积上限基线回归锁含反向退化自证，全仓 288 项测试与双 `wasm32` 全绿）
  - 在 `crates/specdraw-core/src/routing.rs` 识别高扇出（`>= 3`）同源/同汇边，沿共享干线段合并通道并分配对称分支点与圆角转折，降低高密度架构图与流程图的平行线拥挤度（保持双向边分离、胶囊标签避让与端口朝向惩罚不退化）
  - 为 `fixtures/stress/` 全部 27 份高压语料建立确定性几何指标基线回归锁（校验 `errors == 0`、`crossings`、`total_bends`、`total_edge_length` 与画布面积上限，防后续布局/路由改动静默退化）
  - 补齐总线捆绑红→绿对比测试与典型高扇出图 2× PNG 视觉目检
- [x] **S22.7** *(DONE)*: 增量拆解 Studio 巨型模块并补齐 Lint 面板一键「Auto-Fix」闭环（提交 `a06398c`；将 `state/ops.rs`（184 KB）拆分为 `state/ops/{mod,selection,rename,node,edge,diagram}.rs`、将 `ui/inspector.rs`（275 KB）拆分为 `ui/inspector/{mod,document,multi_select,node,edge}.rs` 零多余转发壳层，接入 `specdraw_core::ir::fix_document` 实现单步原子 Undo 的一键 Auto-Fix 及双语 Lint/命令面板入口，全仓 289/289 测试、6 项门禁与脚本测试全绿）
  - 按真实变化边界将 `crates/specdraw-studio/src/ui/inspector.rs`（275 KB）拆分为 `inspector/{mod,node,edge,group,theme,document}.rs`，将 `crates/specdraw-studio/src/state/ops.rs`（184 KB）拆分为 `ops/{mod,node,edge,group,rename,diagram}.rs`（纯模块整理，严禁增加转发壳层）
  - 在 `specdraw-studio` Lint 诊断面板接入 `specdraw_core::fix::fix_document`，提供一键「Auto-Fix」安全自修按钮与修复摘要提示，整次修复封装为单步原子 Undo 历史记录（`⌘Z` 一键回退）
  - 补齐拆分零行为回归全套测试与 Auto-Fix 单步 Undo / 中英双语 `dioxus-ssr` 回归测试
- [x] **S22.8** *(DONE)*: 完成 Stage 22 全仓 6 项门禁、WASM 重编、文档/Skill 同步与 `v0.12.0` 发布准备（提交 `8ff60c9`；版本升级至 `0.12.0`，重编 `specdraw_core.wasm` 实测 `3.18 MiB` / gzip `1.13 MiB` 零 `<foreignObject>`，全仓 289/289 Rust 测试、`fmt`/`clippy -D warnings`/`rustdoc -D warnings`、双 `wasm32`、4 项 JS/脚本测试、VS Code 真机 5/5 测试、9 样例 `--strict`、MIT `LICENSE`/`THIRD_PARTY_NOTICES.md` 打包校验与 `cargo publish --dry-run --locked -p specdraw-core` 全绿，待用户确认推送 PR 合入 `main`、打标发布 `v0.12.0` 与重装本机环境）
  - 升级工作区与 `editors/vscode/package.json` 版本至 `0.12.0`，重编 `playground/` 与 `editors/vscode/` WASM（核验 gzip `< 1.3 MiB`、零 `<foreignObject>`）
  - 同步更新 `CHANGELOG.md`、`docs/vision-and-roadmap.md`、`README.md`/`README.zh-CN.md`、`skills/specdraw/`（补充上下标语法、`--font-dir`、`specdraw.toml` 与 GitHub Actions 用法）
  - 全绿通过全仓 6 项强制门禁、`cargo doc -D warnings`、3 项 JS 测试、VS Code 真机 WASM 测试、`cargo package --list` MIT 合规检查与 `cargo publish --dry-run --locked`，经用户确认后合入发布 `v0.12.0` 并重装本机环境

---

## Stage 23 — 路线 B：Git-Native 视觉架构 Diff、全端 Diff 闭环与分发破圈 (v0.13.0)

- [x] **S23.1** *(DONE)*: 暴露 `wasm_diff` 桥接并在 Live Playground 与 VS Code 扩展落地零后端视觉架构 Diff（提交 `eb7b9aa`；新增 `wasm_diff`/`diff_json_payload` 返回三色纯 SVG（`3.24 MiB` / gzip `1.15 MiB`、零 `<foreignObject>`），落地无障碍标签页双栏 Playground Diff 模式与 VS Code `diffWithGitHead`/`diffWithFile`，6/6 真机 WASM + 真实 Git 仓库测试、Playground 与全仓 6 项门禁全绿）
  - 在 `crates/specdraw-core/src/wasm.rs` 新增 `wasm_diff(old_src, new_src, theme_json)`，单次返回结构化语义变更 JSON（新增/修改/删除与破坏性变更告警）及三色高亮变更 SVG
  - 在 `playground/` 新增「Diff 对比模式」（左右双栏 IR 输入 + 实时三色视觉 Diff 画布 + 变更摘要角标与 SVG/PNG 导出）
  - 在 `editors/vscode/` 新增 `specdraw.diffWithGitHead` 与 `specdraw.diffWithFile` 命令，零 CLI 依赖在 WebView 实时渲染 Git HEAD 视觉架构差异，并补齐真机 WASM 测试
- [x] **S23.2** *(DONE)*: 实现 `specdraw diff --git <base>..<head>` 多源架构变更分析引擎（提交 `adc9d24`；在 `specdraw-core::diff` 新增增删文件语义对比，在 `specdraw-cli/src/git_diff.rs` 实现 `base..head`/`base...head`/单 ref 工作区 Git 对象快照读取、全 7 类架构源自动识别、JSON/Markdown 变更报告、`--render-svg-dir` 批量三色高亮 SVG 与 4 壳补全；19 项单测 + 14 项含临时 Git 仓库多源集成测试与双 `wasm32` 全绿）
  - 在 `crates/specdraw-cli` 扩展 `specdraw diff` 支持 `--git <range>`，自动识别区间内变更的 `.specdraw.{yaml,json}` 与外部源码（`.sql` / `schema.prisma` / `docker-compose.yml` / `openapi.yaml` / `Cargo.toml`）
  - 直接从 Git 对象库读取新旧快照并确定性导入 IR 后运行 `diff_documents`，输出结构化 JSON / Markdown 变更报告（含删表/删服务/改接口等破坏性告警）与三色高亮变更 SVG
  - 补齐临时 Git 仓库端到端集成测试（覆盖 `.specdraw.yaml` 与多源外部代码变更及无变更退出码约定）
- [x] **S23.3** *(DONE)*: 落地 PR 架构变更自动评论 Action（`.github/actions/pr-diff`）与 Studio 可视化 Diff 视图（提交 `0c240f0`；新增 `.github/actions/pr-diff/action.yml` 幂等评论/零变更静默跳过复合 Action，在 `specdraw-studio` 落地只读「对比磁盘 / Git HEAD」三色高亮视图、变更条目聚焦定位及零高频 IPC 只读平移缩放；临时 Git 仓库单测、中英双语 `dioxus-ssr`、CSS 契约、`viewport_js_test.mjs` 与 `test_actions_and_install.mjs` 全绿）
  - 新增 `.github/actions/pr-diff/action.yml`：在 Pull Request 中自动执行 `specdraw diff --git`，以幂等隐藏标记更新同一条 PR 评论（含变更摘要、破坏性告警与差异对比图，零变更静默跳过）
  - 在 `crates/specdraw-studio` 新增「对比磁盘 / Git HEAD」只读三色高亮 Diff 模式与变更条目定位聚焦（不破坏正常编辑态与零高频 IPC 约束）
  - 补齐 Studio Diff 状态机 / 双语 `dioxus-ssr` 回归测试与 Action 干跑校验
- [x] **S23.4** *(DONE)*: 补齐外部软件市场与包管理自动化分发（Homebrew Tap + VS Code Marketplace / Open VSX）（提交 `44473f2`；在 `release.yml` 接入缺 Secret 安全跳过的 `VSCE_PAT`/`OVSX_PAT` 上架与 `HOMEBREW_TAP_TOKEN` Tap 同步 Job，新增 `packaging/homebrew/{specdraw,specdraw-studio}.rb.tmpl` 与 `scripts/render-homebrew.mjs` 6 摘要强校验，同步中英文 README 与扩展文档并通过 Ruby 语法与 fail-fast 自动化测试）
  - 在 `.github/workflows/release.yml` 接入按仓库 Secret 条件触发的自动上架 Job：`VSCE_PAT` 发布至 VS Code Marketplace、`OVSX_PAT` 发布至 Open VSX（缺 Secret 时安全跳过不阻断主发版）
  - 新增 Homebrew Formula（`specdraw` CLI）与 Cask（macOS `SpecDraw.app`）渲染模板与校验脚本，支持 Release 自动同步 SHA-256 至独立 Tap 仓库（`specdraw/homebrew-tap`，按 `HOMEBREW_TAP_TOKEN` 条件触发）
  - 同步中英文 `README`、`crates/specdraw-cli/README.md` 与 `editors/vscode/README.md` 的一键安装指引
- [x] **S23.5** *(DONE)*: 完成 Stage 23 全仓门禁、文档/Skill 同步与 `v0.13.0` 发布准备（提交 `420dfff`；版本升至 `0.13.0`，重编 `specdraw_core.wasm` 实测 `3.24 MiB` / gzip `1.15 MiB` 零 `<foreignObject>`，同步 `CHANGELOG`/`vision-and-roadmap`/`README`/`SKILL.md`/`ir-quickref`，全仓 294 项 Rust 测试 + `wasm` 测试、`fmt`/`clippy -D warnings`/`rustdoc -D warnings`、双 `wasm32`、4 套 JS/脚本测试、VS Code 真机 6/6 测试、MIT `LICENSE`/`THIRD_PARTY_NOTICES.md` 打包校验与 `cargo publish --dry-run --locked -p specdraw-core` 全绿，待用户确认推送 PR、合入 `main` 并发布 `v0.13.0`）
  - 升级工作区与 `editors/vscode/package.json` 版本至 `0.13.0`，重编 WASM，同步更新 `CHANGELOG.md`、`docs/vision-and-roadmap.md` 与 `skills/specdraw/`
  - 全绿通过全仓 6 项强制门禁、JS / VS Code / Git Diff 集成测试、`cargo package --list` MIT 合规检查与 `cargo publish --dry-run --locked`，经用户确认后合入并发布 `v0.13.0`

---

## Stage 24 — 全球/中国区高速分发（Cloudflare Pages + R2）、Apple 公证、官网落地页与公开首发 (v0.13.1 / Launch)

> 外部平台账号、Token、Cloudflare R2/Pages 与 Apple Developer ID 准备明细见 [docs/distribution-and-launch-guide.md](docs/distribution-and-launch-guide.md)。

- [x] **S24.1** *(DONE)*: `[人工准备]` 完成外部发布与签名凭据通电（Cloudflare Pages `specdraw.dev` + R2 `dl.specdraw.dev` + Apple Developer ID + Homebrew Tap + VS Code / Open VSX + GitHub 门面）（已完成：13 项 GitHub Secrets 全部录入并核验、Cloudflare R2 `specdraw-releases` + `dl.specdraw.dev` TLS 绿灯、`specdraw/homebrew-tap` 公开仓就绪、VS Marketplace `specdraw` 发布者与 GitHub OIDC Trusted Publishing `specdraw-release` 生效、Open VSX `specdraw` 命名空间生效、`specdraw/specdraw` 首页切换 `https://specdraw.dev` 并开启 Discussions；注：Cloudflare Pages `specdraw-site` 自定义域 `specdraw.dev` 将在 S24.3 上线前复核）
  - 按 `docs/distribution-and-launch-guide.md` 创建 Cloudflare Pages 项目 `specdraw-site`（绑 `specdraw.dev`）与 R2 桶 `specdraw-releases`（绑 `dl.specdraw.dev`），录入 `CLOUDFLARE_ACCOUNT_ID`、`CLOUDFLARE_API_TOKEN`、`R2_ACCESS_KEY_ID`、`R2_SECRET_ACCESS_KEY`
  - 使用 `GH_REPO="specdraw/specdraw" /Users/hal/.private_keys/setup-apple-signing-secrets.sh` 一键写入 7 项 Apple 签名与公证 Secrets（`APPLE_CERTIFICATE`/`APPLE_CERTIFICATE_PASSWORD`/`APPLE_SIGNING_IDENTITY`/`KEYCHAIN_PASSWORD`/`APPLE_API_KEY`/`APPLE_API_KEY_P8`/`APPLE_API_ISSUER`）
  - 创建 `specdraw/homebrew-tap` 并单独生成其 PAT 录入 `HOMEBREW_TAP_TOKEN`（切勿运行硬编码 DataOmni 仓库的 `setup-homebrew-tap-token.sh`），注册 VS Code Marketplace 发布者 `specdraw`（可顺手用 `specdraw.dev` 验证蓝标）与 Open VSX 命名空间 `specdraw`，录入 `VSCE_PAT` / `OVSX_PAT`，并补齐 `specdraw/specdraw` Discussions / Topics / Social Preview
- [x] **S24.2** *(DONE)*: 打通 Release 自动化高速分发与 macOS Apple 签名公证流水线（R2 镜像同步 + `codesign`/`notarytool`/`stapler` + `specdraw.dev` 全站链接升级）（提交 `3968720`；接入 Secret 门控的 macOS Hardened Runtime 签名 + `notarytool` 公证 + `stapler` 装订 + `spctl` 验签覆盖 `.dmg`/CLI、Cloudflare R2 `sync-r2-releases` 同步 `releases/<tag>/`/`releases/latest/`/`install.{sh,ps1}`、VS Marketplace OIDC Trusted Publishing + Open VSX 幂等命名空间检查、`install.{sh,ps1}` 与 Homebrew Formula/Cask 切换 `dl.specdraw.dev` 含 GitHub 回退与统一 Bundle ID `dev.specdraw.app`，全仓 6 项门禁、VS Code 6/6 与脚本测试全绿）
  - 在 `scripts/package-studio-macos.sh` 与 `.github/workflows/release.yml` 接入 Secret 门控的 `Developer ID Application` Hardened Runtime 签名、`xcrun notarytool` 公证（对齐 DataOmni 7 项 `APPLE_*` + `KEYCHAIN_PASSWORD` Secret 命名）及 `xcrun stapler` 装订（覆盖 `.app`、`.dmg` 与 macOS CLI，统一 `CFBundleIdentifier` 为 `dev.specdraw.app`，缺 Secret 时优雅降级不阻断 Fork）
  - 在 `.github/workflows/release.yml` 新增 `sync-r2-releases` Job，发版时自动将全部 Release 产物、`SHA256SUMS.txt` 与安装脚本同步至 R2 `releases/v<ver>/`、`releases/latest/` 及根路径 `install.{sh,ps1}`
  - 升级 `scripts/install.sh`、`scripts/install.ps1` 与 `packaging/homebrew/*.tmpl` 默认走 `https://dl.specdraw.dev` 高速下载（保留 `SPECDRAW_MIRROR=github` / GitHub Releases 自动回退兜底），同步更新 `README` / `editors/vscode/package.json` / `docs` 主站链接至 `https://specdraw.dev` 并通过全套脚本测试
- [x] **S24.3** *(DONE)*: 拆分 `playground/index.html` 单文件并升级 `https://specdraw.dev` 为「产品落地页 + 9 图种交互 Gallery + `/playground/`」双入口（部署至 Cloudflare Pages）（提交 `1e5d736`；将 3,182 行 `playground/index.html` 拆分为 `playground.css`/`theme-init.js`/`samples.mjs`/`app.mjs` 零内联脚本零 `unsafe-eval` 并修复 Diff 示例非法 `icon: "gateway"`，落地双语明暗官网 `site/` + 9 图种交互 Gallery + `dl.specdraw.dev` 下载区 + 历史 `#v=1&` 自动跳转，新增 `site/build-site.mjs` 与 `site/site_test.mjs` 并升级 `pages.yml` 为 Cloudflare Pages + GitHub Pages 双部署，通过全套单测与真实 Playwright 零报错验收）
  - 将 3,182 行 `playground/index.html` 按真实变化边界抽离为独立 CSS/JS 模块，严守零后端、无 `'unsafe-eval'` CSP 与现有全部单测绿灯
  - 在站点根路径新增双语（EN / 简体中文）+ Light/Dark 产品落地页：展示核心闭环价值、Mermaid vs SpecDraw 视觉对照、9 大图种交互 Gallery、直连 `dl.specdraw.dev` 的下载与一键安装命令区及直达 `/playground/` 入口（兼容现存 `#v=1&z=...` 分享链接向后跳转）
  - 升级 `.github/workflows/pages.yml` 在 GitHub Actions 构建并通过测试后直推 Cloudflare Pages（`specdraw.dev`，同步保留 GitHub Pages 镜像），补齐 Playwright 首屏/无障碍/分享链接回归测试
- [x] **S24.4** *(DONE)*: 构建可复现 AI Agent 制图质量 Benchmark（`benchmarks/ai-diagram-eval/`）— 量化对比原生 Mermaid 与 SpecDraw Skill + MCP 闭环（提交 `0a4214d`；落地 15 组工程/学术配对用例与自动化脚本 `run-eval.mjs`/`eval_test.mjs`，本机实测 `specdraw v0.13.0` vs `mmdc 12.2.0` 双方 15/15 合法下：SpecDraw 15/15 零告警纯 SVG（0 vs 396 `<foreignObject>`）、15/15 合理长宽比（vs 8/15）、SVG 中位耗时 33.9ms（快 21.3×）、体积 40.6KB（小 5.8×），输出报告 `docs/showcase/ai-benchmark.md` 并接入 `ci.yml`）
  - 设计覆盖架构图、C4、流程图、时序图、ER、UML 类图与学术模型图的 15 组标准工程/论文 Prompt 及可复现评分脚本
  - 量化采集一次性合法率、文字溢出/截断率、节点重叠数、连线交叉数与 2× PNG 视觉对比产物，输出客观评测报告至 `docs/showcase/ai-benchmark.md`
- [x] **S24.5** *(DONE)*: 执行真实业务仓与学术论文集端到端 Dogfooding 实测 — 用真实复杂图与真实 PR 压测验证闭环并沉淀改进清单（提交 `6f522b6`；新增可复现端到端实测脚本 `benchmarks/dogfooding-s24-5/run-dogfood.mjs` 与 3 份压测夹具，实测 `specdraw diff --git v0.10.0..v0.13.0`、多服务破坏性 PR 门禁、学术 `specdraw md` 含 DioxusPress 嵌入与漂移拦截及 4 格式导出，输出 `docs/dogfooding-s24-5-report.md` 沉淀 `DF-01` OpenAPI 删端点 Breaking 检测与 `DF-02`/`DF-03` 跨层/端口路由优化项直接输入 Stage 25）
  - 选取真实多服务仓库与学术论文文档，端到端实测 `specdraw md --write/--check`、`specdraw diff --git` 与 `.github/actions/pr-diff` 真实 PR 评论流
  - 将暴露出的几何排版、路由、导入或交互瑕疵记录为可复现最小夹具（`fixtures/stress/` 候选）与量化优先级清单，直接输入 Stage 25
- [x] **S24.6** *(DONE)*: 发布 `v0.13.1` 全链路通电验收（Apple 公证 + R2 加速 + Homebrew + 双插件市场 + `specdraw.dev`）并推进开源社区首发（PR #20 合入 `main` @ `56d7ff9` 并打标 `v0.13.1`；Release Run `#52456328652` 全 12 Job 与 Pages Run `#52456266600` 全 3 Job 100% 绿灯；`specdraw-core`/`specdraw-cli` `0.13.1` 已发 crates.io；实机验证 `https://specdraw.dev` & `/playground/` HTTP 200 与严格 CSP、`https://dl.specdraw.dev` 下载 `19.1 MB` `.dmg` 仅 `1.75s`（`10.9 MB/s`）、SHA-256 匹配且 `xcrun stapler validate` + `spctl --assess` 通过 `Notarized Developer ID`、`specdraw/homebrew-tap` Formula/Cask 已同步 `0.13.1`、VS Marketplace OIDC 与 Open VSX 首次推送成功等待商店异步审核上线；顺手修复 CI `run-dogfood.mjs` 相对路径 `SPECDRAW_CLI_BIN` 问题并产出 `docs/launch-kit-v0.13.1.md`）
  - 经用户确认后合入 `main` 并打标 `v0.13.1`，实机核验 `dl.specdraw.dev` 下载速度、macOS `.dmg` `spctl --assess` 公证绿灯、`brew install --cask specdraw/tap/specdraw` 0 弹窗、VS Code / Cursor 插件商店自动更新与 `https://specdraw.dev` 首屏
  - 整理中英文首发帖（`Show HN` / `r/rust` / V2EX / 掘金）与对比素材，`[人工提交]` 至官方 MCP 清单、Smithery、Glama、PulseMCP、`awesome-rust` 与 Dioxus Showcase

---

## Stage 25 — Git-Native 架构图谱纵深与自定义扩展护城河 (v0.14.0)

- [x] **S25.1** *(DONE)*: 新增 Kubernetes Manifest 确定性导入器（`import --from k8s` → `arch` / `c4`）并打通 `specdraw diff --git`（提交 `824e1d2`；零重依赖支持多文档 YAML / JSON / `List` 与 8 类资源按 `namespace` 分组、selector/Ingress/ConfigMap/PVC/DNS 连线推断与内置技术栈图标，黄金夹具 `fixtures/k8s/cloud-ai-platform.k8s.yaml` 双投影 0 错误/0 告警通过 `--strict`，新增 `augment_source_diff` 在 CLI/Git Diff/MCP 中自动标记删服务与改端口为 Breaking Change，同步接入 WASM/补全/Studio/VS Code/Playground，全仓 298+3 项 Rust 测试 + 双 `wasm32` + JS/TS 门禁全绿）
  - 零新增重依赖解析多文档 YAML（`Ingress` / `Service` / `Deployment` / `StatefulSet` / `DaemonSet` / `CronJob` / `ConfigMap` / `PVC`），按 `namespace` 分组、自动识别 selector/service 连线并匹配内置技术栈图标
  - 接入 `import --from auto`、`specdraw diff --git`（自动识别 K8s 清单变更并标记删服务/改端口为 Breaking Change）、MCP、WASM 与 VS Code/Studio 导入入口，补齐红→绿测试与 `--strict` 夹具
- [x] **S25.2** *(DONE)*: 新增 Protobuf / GraphQL Schema 确定性导入器（`import --from proto|graphql` → `class` / `er` / `sequence`）并打通破坏性契约 Diff（提交 `cdb3a50`；零依赖解析 `.proto` 与 `.graphql`/`.gql` 并支持 `class`/`er`/`sequence` 三投影，黄金夹具 `fixtures/{proto/orders.proto,graphql/commerce.graphql}` 全投影通过 `--strict` 0 错误/0 告警；扩展 `augment_source_diff` 标记 Protobuf 删 RPC/删字段/改类型/改 wire tag、GraphQL 删字段/改类型/新增必填 input 字段并彻底关闭 `DF-01` OpenAPI 删端点 Breaking 检测；全端 CLI/Git Diff/MCP/WASM/补全/Studio/VS Code/Playground 同步，全仓 304+3 项 Rust 测试 + 双 `wasm32` + `run-dogfood.mjs` + JS/TS 全绿）
  - 零依赖解析 `.proto`（`package` / `service` / `rpc` / `message` / `enum` / 字段引用）与 `.graphql`（`type` / `interface` / `union` / `input` / `Query` / `Mutation` / `Subscription`）
  - 接入 `specdraw diff --git` 自动标记删除 RPC、删除字段或变更字段类型为 Breaking Change，补齐多场景夹具与全端 WASM/CLI/MCP 回归测试
- [x] **S25.3** *(DONE)*: 支持团队自定义本地 SVG 图标目录（`--icon-dir` / `specdraw.toml` `icon_dir`）— 不膨胀 WASM 体积解锁私有架构图标（提交 `bccd803`；落地 `CustomIconRegistry` 安全 SVG 清洗器硬拒 `<script>`/`<foreignObject>`/外链与事件处理器并归一化至 24×24 自动适配 5 套主题、`specdraw.toml` `icon_dir`/`[icons].dir` 与 CLI 全子命令/MCP/Watch/Markdown `--icon-dir` 及四壳补全、Studio 双语设置项/后台导出缓存/自定义图标选择器与实时预览；全仓 309+3 项 Rust 测试 + 双 `wasm32` + `viewport_js_test.mjs` 全绿）
  - 在 `crates/specdraw-core` 实现安全受限的自定义 SVG 图标加载与 `<path>` 清洗提取（禁用 `<script>`/`<foreignObject>`/外链，统一归一化至 24×24 viewBox 并自动适配 5 套主题语义色）
  - 接入 `specdraw.toml`、`specdraw-cli` 全量渲染/校验子命令与 `specdraw-studio` 设置项及图标选择器，补齐非法 SVG 拒绝与主题切换单测
- [x] **S25.4** *(DONE)*: 定向攻坚 S24.5 Dogfooding 与首批社区反馈暴露的高优先级引擎/排版瑕疵并打磨学术 Typst/LaTeX 导出体验（提交 `2a89db8`；落地 `flowchart.rs` 多层跨子图长跳边自动外走廊选择 `infer_auto_skip_corridors` 与 `routing.rs` 轴向选择性/画布内嵌外走廊路由，实测 `DF-02` 交叉 `4 -> 0`、`DF-03` 交叉 `3 -> 0` 且 2× PNG 目检通过；锁入 `fixtures/stress/{28,29}-*.specdraw.yaml` 与 29 份高压基线全绿及 `run-dogfood.mjs` 断言；新增 `docs/academic-export-guide.md` 覆盖 Typst/LaTeX + `pdffonts` 实测字体嵌入核验、DioxusPress 与 PR `.diff.svg` 产物预览；全仓 311+3 项 Rust 测试 + 双 `wasm32` + JS 门禁全绿）
  - 修复实测高密度复杂图的跨子图路由绕行、局部排版与学术图微调问题，每项修复均锁入 `fixtures/stress/` 确定性几何指标基线回归锁
  - 完善学术场景 PDF/SVG 嵌入指南（含 Typst / LaTeX / DioxusPress 最佳实践与字体嵌入核验）
- [x] **S25.5** *(DONE)*: 完成 Stage 25 全仓 6 项强制门禁、WASM 重编、文档/Skill 同步与 `v0.14.0` 全自动化渠道（含 Homebrew Tap + 双插件市场）发版验收（PR #22 合入 `main` @ `caee2ab` 并打标 `v0.14.0`；`specdraw-core`/`specdraw-cli` `0.14.0` 已发布 crates.io；Release Run `#52482804951` 全 12 Job 56m12s 与 Pages Run `#52482398499` 全 3 Job 2m22s 100% 绿灯；实机核验 `https://specdraw.dev` & `/playground/` HTTP 200、`https://dl.specdraw.dev/releases/latest/version.txt`=`v0.14.0` 与 12 项 `SHA256SUMS.txt`、Apple Developer ID 签名公证 `.dmg`/CLI、`specdraw/homebrew-tap` Formula & Cask 自动同步 `0.14.0`、VS Marketplace OIDC `specdraw.specdraw v0.14.0` HTTP 200 及 Open VSX 推送成功）
  - 升级全仓与 `editors/vscode/package.json` 版本至 `0.14.0`，校验 WASM 体积预算与 `cargo publish --dry-run --locked`
  - 经用户确认后合入 `main` 并打标签发布 `v0.14.0`，端到端核验 GitHub Release、Homebrew Tap 自动提交与 VS Code / Open VSX 自动上架全部绿灯

---

## Stage 26 — `v1.0.0` 稳定契约冻结与热点模块增量瘦身 (v1.0.0)

- [x] **S26.1** *(DONE)*: 审计并冻结 `IR v1.0` 正式规范、诊断码表与向后兼容承诺（提交 `351f2e4`；升级 `IR_VERSION = "1.0"` 并保留 `0.1` 零错误零告警全周期向后兼容与字节级一致 SVG 渲染，新增保留 YAML 注释的幂等 `specdraw-core::ir::migrate` 与 `specdraw migrate` CLI/4 壳补全，冻结 `docs/ir-spec-v1.0.md` 覆盖全 9 图种与 21 项诊断码表并新建 `fixtures/compat/` 与 `ir_v1_compat` 回归锁，全仓 321 项测试与 6 项强制门禁全绿）
  - 系统复核 `IR v0.1` 全部 9 大图种字段、21+ 项诊断码与 Draft 2020-12 JSON Schema，固化 `docs/ir-spec-v1.0.md` 与兼容性保证策略
  - 若存在极少数历史字段收敛，提供幂等 `specdraw migrate` 升级命令并建立跨版本夹具向后兼容回归测试集
- [x] **S26.2** *(DONE)*: 收敛并文档化 `specdraw-core` Public Rust API（面向外部 Rust 生态库集成）（提交 `bfc7a5f`；将内部 `layout`/`routing`/`render::{export,svg,pptx}`/9 源解析子模块/内部文本塑形与 IR 子模块降级为 `pub(crate)` 并清理 8 处死代码，以 `render::rasterize_svg_to_{png,rgba}{,_at_width}` 彻底消除 `resvg::usvg` 公共依赖泄漏，补齐 crate 与核心类型可运行 Rustdoc 示例并通过 `RUSTDOCFLAGS="-D warnings" cargo doc` 与 5/5 doc-tests、接入 `ci.yml` 及 `scripts/check-semver.sh` 202 项 `cargo-semver-checks` 基线验证，全特征矩阵与全仓门禁全绿）
  - 审计 `specdraw-core` 导出符号与 feature gate 边界，隐藏内部布局/路由实现细节，补齐关键类型 Rustdoc 示例并通过 `RUSTDOCFLAGS="-D warnings" cargo doc`
  - 建立 `cargo semver-checks` 基线门禁，确保 `1.x` 演进期间公共 API 零意外破坏
- [x] **S26.3** *(DONE)*: 沿真实改动边界增量拆解热点单文件（严禁引入纯转发抽象壳层）（提交 `b89819d`；将 `routing.rs`（4,097 行）拆分为 `routing/{mod,grid,bus,svg_labels,tests}.rs`、将 `ir/validate.rs`（3,822 行）拆分为 `ir/validate/{mod,diagrams,semantic,tests}.rs`、将 `ui/actions.rs`（3,438 行）按直接 `impl StudioCtx` 拆分为 `ui/actions/{mod,files,edit,export,events}.rs`，零转发壳层、0 行为变化且全部 29 份高压几何基线锁不变，全仓 329 项测试、`RUSTDOCFLAGS="-D warnings"`、双 `wasm32` 与 `viewport_js_test.mjs` 全绿）
  - 针对高维护摩擦文件（如 `crates/specdraw-core/src/routing.rs`、`crates/specdraw-core/src/ir/validate.rs`、`crates/specdraw-studio/src/ui/actions.rs`）按职责边界整理为高内聚子模块，保持 0 行为变化与全量基线锁完全一致
- [x] **S26.4** *(DONE)*: 完成 `v1.0.0` 正式稳定版全仓门禁、文档总览更新与全平台发布验收（PR #24 合入 `main` @ `e76fcdf` 并打标 `v1.0.0`；`specdraw-core`/`specdraw-cli` `1.0.0` 已发布 crates.io；Release Run `#52505721252` 全 14 Job 与 Pages Run 100% 绿灯；实机核验 `https://specdraw.dev` & `/playground/` + `specdraw_core.wasm` HTTP 200、`https://dl.specdraw.dev/releases/latest/version.txt`=`v1.0.0` 与 12 项 `SHA256SUMS.txt`、GitHub Release `v1.0.0`（13 份资产）、Apple Developer ID 签名公证 `.dmg`/CLI、`specdraw/homebrew-tap` Formula & Cask 自动同步 `1.0.0`、VS Marketplace OIDC HTTP 200、Open VSX 上传成功及 `scripts/check-semver.sh` 切换至 `v1.0.0` 基线 229 项全绿）
  - 更新中英文 `README`、`CHANGELOG.md`、`docs/vision-and-roadmap.md` 与 `skills/specdraw/` 至 `1.0.0`
  - 全绿通过全仓 6 项门禁、JS / VS Code / Playwright / Benchmark 回归验证后，经用户确认发布 `v1.0.0` 里程碑

---

## Stage 27 — 桌面端扩展名关联默认打开闭环与 `v1.0.1` 品牌图标同步 (v1.0.1)

- [x] **S27.1** *(DONE)*: 打通 Studio 跨平台文件打开事件闭环（`OpenFileQueue` + macOS `Event::Opened` 冷/热启动接管 + 外部源自动导入 + `Save As` `.specdraw` 支持）（提交 `aaf2b56`；新增零依赖 `Mutex + Waker` `OpenFileQueue` 与 RFC 8089 `file://` URI 解码器，接入 `Config::with_custom_event_handler` 捕获 `tao::event::Event::Opened` 覆盖冷启动与运行期双击/Dock 拖放，统一冷启动/拖放/运行期 `.specdraw` 打开与外部源码自动导入及 `dirty` 防丢弹窗，补齐 `Save As` `.specdraw` 过滤器，`specdraw-studio` 117/117 测试与 `clippy -D warnings` 全绿）
  - 新增 `crates/specdraw-studio/src/open_queue.rs`：零依赖、零轮询（`Mutex + Waker`）异步队列与 `file://` URI 解码器，完整覆盖冷启动（WebView 挂载前）与运行期（双击/拖至 Dock 图标）零丢事件与 `0.0%` 空闲 CPU
  - 在 `crates/specdraw-studio/src/main.rs` 接入 `Config::with_custom_event_handler` 捕获 `tao::event::Event::Opened { urls }` 推入共享队列并注入上下文，同时过滤 macOS `-psn_*` 启动参数并兼容 `file://` 命令行参数
  - 在 `crates/specdraw-studio/src/ui/{widgets.rs,actions/files.rs}` 统一冷启动、窗口拖放与运行期 OS 打开事件路径：`.specdraw`/`.specdraw.{yaml,json}` 直接热重载打开，`.mmd`/`.sql`/`.prisma`/`.proto`/`.graphql`/Compose/K8s/OpenAPI/`Cargo.toml` 自动转译导入，运行期切图严格经 `dirty` 未保存防丢弹窗保护
  - 在 `Save As` / `Save Before Continuing` 对话框补齐 `.specdraw` 过滤器并更新拖放提示文案，补齐红→绿单元测试与 `dioxus-ssr` 回归测试
- [x] **S27.2** *(DONE)*: 修复 macOS `Info.plist` 扩展名主权分层（UTI `Owner` / 通用后缀 `Alternate`）与 Linux `shared-mime-info` MIME 打包（提交 `e2286f6`；`package-studio-macos.sh` 为 `.specdraw` 声明 `dev.specdraw.diagram` UTI + `Owner` + Quick Look 预览并将 `.yaml`/`.yml`/`.json`/`.mmd`/`.mermaid` 设为 `Alternate`；`package-studio-linux.sh` 与 `install-local.sh` 补齐 `specdraw-mime.xml`（`weight="60"` 精确匹配 `*.specdraw` 与 `*.specdraw.{yaml,yml,json}`）并修复 `icon-256.png` 路径；`scripts/test_actions_and_install.mjs` 实机 `plutil` JSON 与 tarball 反向断言全绿）
  - 升级 `scripts/package-studio-macos.sh`：为专属后缀 `.specdraw` 声明 `UTExportedTypeDeclarations`（`dev.specdraw.diagram`，继承 `public.yaml` / `public.plain-text` 保留 Quick Look 文本预览）并设为 `LSHandlerRank = Owner`；将 `.yaml`/`.yml`/`.json`/`.mmd`/`.mermaid` 设为 `LSHandlerRank = Alternate`（仅作右键「打开方式」，绝不抢占系统默认编辑器）
  - 升级 `scripts/package-studio-linux.sh` 与 `scripts/install-local.sh`：附带 `specdraw-mime.xml`（`application/x-specdraw`，`weight="60"` 精确匹配 `*.specdraw` 与 `*.specdraw.{yaml,yml,json}`）、更新 `specdraw.desktop` `MimeType` 并顺带修复 `install-local.sh` Linux 图标文件名（`icon-256.png`）
  - 在 `scripts/test_actions_and_install.mjs` 补齐红→绿自动化断言（含反向验证禁止将通用 `.yaml`/`.json` 设为 `Owner`、核验 `UTExportedTypeDeclarations` 与 Linux MIME XML）
- [x] **S27.3** *(DONE)*: 完成 `v1.0.1` 版本准备、全仓门禁与本地 `.app` 打包/签名/`plutil` 验收（工作区与 `editors/vscode/package.json` 升级至 `1.0.1`，同步 `CHANGELOG.md` 与 `docs/vision-and-roadmap.md`；全仓 6 项强制门禁、Rustdoc `-D warnings`、`cargo-semver-checks` 229/229、5 套 JS/打包/官网/Playground 测试、VS Code 6/6 真机 WASM 测试及 Release `SpecDraw.app` `plutil -lint` + `codesign --verify --deep --strict` 全绿，待用户确认推送 PR、合入 `main` 并打标发布 `v1.0.1` 顺带同步统一品牌新图标）
  - 升级工作区与 `editors/vscode/package.json` 版本至 `1.0.1`，同步 `CHANGELOG.md` 与 `docs/vision-and-roadmap.md`
  - 跑通全仓 6 项强制门禁、`scripts/test_actions_and_install.mjs`、`site/site_test.mjs`、`scripts/check-semver.sh` 与本地 `SpecDraw.app` 打包 + `plutil -lint` + `codesign --verify --deep --strict` 验收
- [x] **S27.4** *(DONE)*: 修复 `specdraw diff --render-svg` 底部 `Removed:` 与摘要胶囊的中文及宽字符测宽与字体回退 — 改用 `TextEngine` 真实测宽、`<tspan>` 多脚本渲染与按像素宽度截断，消除长中文被删节点名溢出碰撞与缺 `Noto Sans SC` 问题（提交 `826a51e`；在 `Engine` 暴露 `pub(crate) text_engine_mut`，升级 `diff.rs` 使用 `cosmic-text` 实测测宽 + `Inter`/`Noto Sans SC` 多脚本 `<tspan>` + 多行空白折叠 + 按像素二分截断与 `+N more` 右边界预算及仅拉丁字体宽字符兜底，新增 3 项红→绿单测与 2× PNG 浅/深双主题目检通过，全仓 334 项测试、`fmt`/`clippy -D warnings`/`rustdoc -D warnings`、双 `wasm32`、`viewport_js_test.mjs` 与 `cargo-semver-checks` 229/229 全绿）
  - 在 `crates/specdraw-core/src/diff.rs` 接入 `Engine` 内置 `TextEngine` 测量并渲染 `Removed:` 胶囊与摘要徽章（保留空 `FontBundle` 下的宽字符安全回退），折平多行被删标签并按像素宽度精确截断与计算 `+N more` 边界
  - 补齐红→绿反向验证单测（长中文胶囊测宽不溢出、零碰撞、含 `'Noto Sans SC'`、多行标签单行化与窄画布 `+N more` 右边界守卫）及 2× PNG 视觉目检
- [ ] **S27.5**: 汇总 `v1.0.0` 首周社区反馈并执行 `v1.0.1` 全渠道发版验收 — 待收集完首周真实 Issue 后更新 `CHANGELOG.md` `[1.0.1]` 发布日期与条目，经用户确认发布 `specdraw-core`/`specdraw-cli` `1.0.1` 至 crates.io 并推送 `v1.0.1` 标签触发全平台（含 Apple 公证 `.dmg`、R2 `dl.specdraw.dev`、Homebrew Tap、VS Marketplace 与 Open VSX）自动化发版
  - 同步包含 PR #28（统一品牌图标）、PR #29（`.specdraw` 扩展名主权与 OS 文件打开事件）、S27.4（中文 Diff 胶囊测宽修复）及首周真实修复项
  - 发版前复跑全仓 6 项强制门禁、`scripts/check-semver.sh`、`scripts/test_actions_and_install.mjs` 与 `cargo publish --dry-run --locked`

## Stage 28: `specdraw.dev` 合规法务页、双档数字增强包与 Creem Store #1 上线准备

> 面向全球自服务数字交付与 Creem Merchant of Record（Store #1）合规要求：`specdraw/specdraw` 核心引擎、CLI/MCP、Studio、VS Code 扩展与 WASM Playground 永久保持 MIT 开源免费；官网公开透明展示法务/退款政策、联系邮箱 `support@specdraw.dev` 与双档一次性买断数字增强包（`$9` / `$19`）。

- [x] **S28.1** *(DONE)*: 为 `specdraw.dev` 补齐合规法务页、公开支持邮箱与严格 CSP 门禁 — 新增 `site/privacy.html` 与 `site/terms.html`（含 14 天无理由退款政策、MIT 开源核心与商业数字包授权边界、零遥测隐私声明与 `support@specdraw.dev` 联系入口，完整支持 EN/ZH 切换与明暗主题）；更新 `site/index.html` 页脚补充 `Terms & Refunds`、`Privacy Policy` 与 `mailto:support@specdraw.dev`，同步升级 `site/build-site.mjs` 与 `site/site_test.mjs`（提交 `f53bc41`；含红→绿 CSP/断链反向验证测试、全仓 6 项强制门禁 334 项 Rust 测试与双 `wasm32` 全绿）
  - 关键路径：`site/{privacy.html,terms.html,index.html,landing.css,landing.mjs,build-site.mjs,site_test.mjs}`
- [x] **S28.2** *(DONE)*: 上线 `specdraw.dev` 免登录公开双档 `#pricing` 专区并产出真实数字交付压缩包 — 在 `site/{index.html,landing.css,landing.mjs}` 顶栏与正文新增公开美元定价区（`Free Core · $0 MIT` + **`Supporter Pack · $9`** 一次性买断 + **`Pro Template & Theme Pack · $19`** 一次性买断，基于 CSS `subgrid`、原生 `<dialog>` 清单弹窗与 `<details>` FAQ，完整适配 EN/ZH 双语与明暗主题）；新增 `scripts/package-digital-packs.mjs` 确定性打包脚本（提交 `4eb9b22`；经 `specdraw validate --strict` 校验 39 份模板与 8 套 WCAG-AA 自定义主题并实产 gitignored `dist/digital-packs/` `$9` 39 文件 / 110.5 KiB 与 `$19` 120 文件 / 1.0 MiB ZIP 归档及 `SHA256SUMS.txt`；全仓 6 项强制门禁、334 项 Rust 测试与 5 套 JS/Site 门禁全绿）
  - 关键路径：`site/{index.html,landing.css,landing.mjs,site_test.mjs}`、`scripts/package-digital-packs.mjs`
- [x] **S28.3** *(DONE)*: 通过全仓门禁部署 `specdraw.dev` 并完成 Creem Store #1 审核与收银台接线 — 跑通 `AGENTS.md` 6 项强制门禁 + `node site/site_test.mjs`，经用户确认推送 PR 合入 `main` 并核验公网 `https://specdraw.dev/{,privacy.html,terms.html}` 与 `#pricing` / `support@specdraw.dev` 全部生效；用户将 Creem Step 3 草稿邮箱修正为 `support@specdraw.dev` 后提交 Store #1 与一次性 KYC 审核；过审后将 `$9` / `$19` Creem Checkout 链接回填 `#pricing`（并按需配置 `.github/FUNDING.yml`）（PR #31/#32 合入 `main` @ `14a719e`，Creem Store #1 `Trailume` 过审进入 Live Mode；Pages Run `#52926871239` 双路发布成功，公网实测 `https://specdraw.dev/{,landing.mjs,privacy.html,terms.html}` `HTTP 200`、`cf_obf=0`、`$9`/`$19` Live Checkout 链接完整生效且 GitHub `fundingLinks` 指向 `https://specdraw.dev/#pricing`）
  - 关键路径：`.github/workflows/pages.yml`、`site/index.html`、`site/landing.mjs`

