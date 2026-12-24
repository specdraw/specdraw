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
