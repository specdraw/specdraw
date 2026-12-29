# SpecDraw `v0.13.1` Public Launch Kit & Directory Submission Checklist

> **Superseded**: For current `v1.0.0` launch copy, `@specdraw` X profile setup, Launch Thread, and ready-to-upload 2× PNG visuals, see [docs/launch-kit-v1.0.0.md](launch-kit-v1.0.0.md).

> Verified live release assets for `v0.13.1` (MIT License):
> - Website & 9-kind Interactive Gallery: `https://specdraw.dev`
> - Zero-Backend WASM Playground (Edit & Diff): `https://specdraw.dev/playground/`
> - GitHub Repository: `https://github.com/specdraw/specdraw`
> - Cloudflare R2 Fast Mirror: `https://dl.specdraw.dev` (`install.sh` / `install.ps1` / `releases/v0.13.1/`)
> - Homebrew Tap: `brew install specdraw/tap/specdraw` & `brew install --cask specdraw/tap/specdraw`
> - Crates.io: `specdraw-core` & `specdraw-cli` `0.13.1`
> - VS Code Marketplace & Open VSX: `specdraw.specdraw` (`0.13.1`)

---

## 1. Show HN Draft

**Title:**
`Show HN: SpecDraw – Pure-Rust AI-native diagram engine with 8-gate geometric lint and visual Git diff`

**Body:**
Hi HN,

I built **SpecDraw**, an MIT-licensed Pure-Rust diagram engine designed around a problem I kept hitting with AI-generated Mermaid diagrams: text syntax passes, but the rendered diagram has clipped labels, tangled crossings, `<foreignObject>` breakage in headless PDF/PNG export, or extreme aspect ratios (`5:1` ribbons) that look terrible in docs and papers.

Instead of asking an LLM to emit coordinates or rely on a headless Chromium browser, SpecDraw separates semantic IR (`.specdraw.yaml` / `.specdraw.json`) from deterministic layout, 8px-grid A* orthogonal routing, and an 8-gate geometric linter (`validate --strict`). An AI agent (via CLI or the built-in 8-tool stdio MCP server) writes IR, inspects structured lint diagnostics with exact line/column & repair hints, and converges on zero-warning diagrams in 1–2 turns.

Key pieces shipped in `v0.13.1`:
- **9 diagram kinds, 5 WCAG-AA themes, 33 built-in tech icons**: `arch`, `c4`, `flowchart`, `sequence`, `class`, `er`, `state`, `mindmap`, `gantt` — pure SVG (`0 <foreignObject>`), plus native 2× PNG (`resvg`), vector PDF (`svg2pdf`), and editable PowerPoint/Keynote `.pptx` (`DrawingML`).
- **Deterministic importers + Git-Native visual diff**: import SQL DDL, Prisma, Docker Compose, Cargo, OpenAPI, and Mermaid into IR, then run `specdraw diff --git main...HEAD --fail-on-breaking` (or the PR Diff GitHub Action) to render three-tone (`+` / `~` / `-`) architecture diff SVGs directly in Pull Requests.
- **Same Rust core everywhere**: single ~15 MB CLI + MCP server, `3.2 MiB` zero-backend WASM Playground (`https://specdraw.dev/playground/`), VS Code / Cursor extension (`specdraw.specdraw`), and a Dioxus 0.7 notarized desktop studio (`0.0%` idle CPU).

Empirical benchmark across 15 matched engineering & academic prompts (`specdraw` vs `mmdc 12.2.0`, both 15/15 syntax-valid, reproducible in `benchmarks/ai-diagram-eval/`):
- Strict 8-gate geometric lint pass: **15/15** vs **0/15**
- Pure SVG (`0 <foreignObject>`): **15/15 (0)** vs **5/15 (396 `<foreignObject>`)**
- Readable aspect ratio (`0.45..=2.60`): **15/15** vs **8/15**
- Median SVG render time: **33.9 ms** vs **722.5 ms** (**21.3× faster**)
- Median SVG size: **40.6 KB** vs **233.8 KB** (**5.8× smaller**)

Try it with zero install in the browser: https://specdraw.dev
Source & benchmark scripts: https://github.com/specdraw/specdraw

Happy to answer questions on the orthogonal routing, `cosmic-text` pure-SVG layout parity, or Dioxus 0.7 desktop lessons!

---

## 2. `r/rust` Draft

**Title:**
`SpecDraw v0.13.1: Pure-Rust engineering diagram engine (cosmic-text + A* orthogonal routing + 3.2 MiB WASM + Dioxus 0.7 desktop studio)`

**Body:**
I've been building **SpecDraw** (MIT), a Pure-Rust declarative diagram engine compiled into four targets from a single `specdraw-core` crate:
1. **Single-binary CLI + 8-tool stdio MCP server** (`specdraw-cli`, ~15 MB with bundled SIL OFL Latin/CJK fonts, zero Node/Chromium dependency)
2. **Zero-backend `wasm32-unknown-unknown` core** (`3.2 MiB` raw / `1.15 MiB` gzip after `wasm-opt -Oz`, zero host imports, strict CSP `'wasm-unsafe-eval'`) powering `https://specdraw.dev/playground/` and the VS Code / Cursor extension
3. **Notarized Dioxus 0.7 Desktop Studio** (`specdraw-studio` + `dioxus-shadcn`, 60fps JS viewport matrix pan/zoom with zero per-frame Rust IPC, `0.0%` idle CPU, native macOS `NSPasteboardTypePNG` clipboard)
4. **Pure-Rust multi-format exporters**: standard SVG (zero `<foreignObject>`), 2× PNG (`resvg`), vector PDF (`svg2pdf`), and editable DrawingML `.pptx` (hand-written ZIP + OOXML with `crc32fast`/`flate2`/`roxmltree`)

Technical highlights Rust folks might enjoy:
- **Text parity without `<foreignObject>`**: `cosmic-text` + `fontdb` shapes Latin/CJK text and `^{sup}`/`_{sub}` inline math baselines into pure SVG `<tspan>` coordinates, giving `< 4px` parity across `resvg`, `svg2pdf`, and `WKWebView`.
- **8px-grid A* orthogonal router**: congestion-aware bus/trunk merging for high-fanout hubs, destination port-direction penalties (`to_side`) to avoid micro-jogs, and deterministic geometric regression locks across 27 stress fixtures.
- **Workspace crates on crates.io**: `cargo install specdraw-cli` or depend on `specdraw-core = "0.13.1"`.

Links:
- Website & WASM Playground: https://specdraw.dev
- Repo: https://github.com/specdraw/specdraw
- Reproducible 15-prompt benchmark (`specdraw` vs `mmdc`): https://github.com/specdraw/specdraw/blob/main/docs/showcase/ai-benchmark.md

---

## 3. V2EX / 掘金 中文首发帖

**标题：**
`开源一个纯 Rust 写的 AI 原生工程制图引擎 SpecDraw：8 项确定性几何质检、零 Chromium、自带 Git 架构可视化 Diff 与原生桌面端`

**正文：**
做技术文档、写系统架构或让 AI 画图时，用 Mermaid 经常遇到几个痛点：语法对了但渲染出来文字裁切、连线交叉成麻团、长宽比拉成 `5:1` 的细长条，或者依赖 `<foreignObject>` + 无头浏览器导出 PDF/PNG 时字体错位、CI 慢到怀疑人生。

所以我用纯 Rust 写了 **SpecDraw**（全仓 MIT 开源），今天刚发完 **`v0.13.1`**，官网、中国区加速镜像、Apple 公证桌面安装包、Homebrew 与 VS Code / Cursor 插件商店全部通电：

- **官网 & 零后端 WASM Playground**：https://specdraw.dev （打开即玩，数据全程留在浏览器本地，支持 9 大图种和双栏 Diff）
- **GitHub 仓库**：https://github.com/specdraw/specdraw

### 核心差异点
1. **声明式 IR + 8 项确定性几何质检**：支持架构图 `arch`、C4、流程图、时序图、UML 类图、ER 图、状态机、思维导图、甘特图共 9 大图种与 5 套主题（含学术论文风与纯 SVG 上下标 `^{sup}`/`_{sub}`）。内建 8 工具 stdio MCP Server，AI 写完 IR 跑一遍 `validate --strict` 能看到精确行列、纠错建议和交叉/溢出坐标，1–2 轮自愈出图。
2. **代码/Schema 确定性转图 + Git 视觉架构 Diff**：零依赖直接解析 SQL DDL、Prisma、Docker Compose、Cargo、OpenAPI、Mermaid 生成架构/ER 图；支持 `specdraw diff --git main...HEAD --fail-on-breaking` 在 PR 里自动渲染「新增/修改/删除」三色高亮架构 Diff SVG 并阻断破坏性删表/删服务。
3. **一次出纯 SVG + 2× PNG + 矢量 PDF + 可编辑 PPTX**：纯 Rust 实现，零 `<foreignObject>`、零 Node/Chromium，导出的 `.pptx` 在 PowerPoint / Keynote / WPS 里可以直接选中改字拖框。
4. **实测 Benchmark（15 组工程/学术 Prompt，`specdraw` vs `mmdc 12.2.0`）**：
   - 严格 8 项几何质检 0 告警：**15/15 vs 0/15**
   - 纯 SVG 零 `<foreignObject>`：**15/15 (0) vs 5/15 (396 处)**
   - 合理长宽比（`0.45~2.60`）：**15/15 vs 8/15**
   - SVG 中位渲染耗时：**33.9 ms vs 722.5 ms（快 21.3×）**；体积小 **5.8×**

### 极速安装（已接 Cloudflare R2 亚太镜像 `dl.specdraw.dev`，国内直连满速）

```bash
# macOS / Linux 一键安装单文件 CLI（约 15 MB，含中英文字体）
curl -fsSL https://dl.specdraw.dev/install.sh | sh

# Homebrew（CLI + 已 Apple 公证 macOS 桌面工作台，0 拦截弹窗）
brew install specdraw/tap/specdraw
brew install --cask specdraw/tap/specdraw

# Cargo
cargo install specdraw-cli
```

VS Code / Cursor 插件直接搜索 **`SpecDraw`**（`specdraw.specdraw`），同样内置 `3.2 MiB` WASM 内核，无需装 CLI 就能实时侧栏预览、Markdown 围栏渲染与 Git HEAD 视觉架构对比。欢迎试用和提 Issue！

---

## 4. `[人工提交]` 开源与 MCP 生态目录提交清单

| 目录 / 社区 | 提交入口 | 建议填写的关键信息 |
| :--- | :--- | :--- |
| **MCP Official Servers** | `https://github.com/modelcontextprotocol/servers` (Community Servers PR) | Name: `SpecDraw` · Repo: `https://github.com/specdraw/specdraw` · Transport: `stdio` (`specdraw mcp`) · 8 tools (`init`, `schema`, `validate`, `render`, `import`, `format`, `convert`, `diff`) |
| **Smithery** | `https://smithery.ai` (Add Server) | GitHub `specdraw/specdraw`, stdio command `specdraw mcp`, homepage `https://specdraw.dev` |
| **Glama MCP Directory** | `https://glama.ai/mcp/servers` (Submit Server) | GitHub `specdraw/specdraw`, MIT license, Pure-Rust single-binary MCP server for engineering diagrams |
| **PulseMCP** | `https://www.pulsemcp.com/servers` (Submit) | GitHub `specdraw/specdraw`, category: Developer Tools / Visualization |
| **awesome-rust** | `https://github.com/rust-unofficial/awesome-rust` (PR under Graphics / CLI) | `[specdraw](https://github.com/specdraw/specdraw) — Pure-Rust AI-native declarative engineering diagram engine (CLI, MCP, WASM Playground, Dioxus 0.7 Desktop)` |
| **Dioxus Showcase** | `https://github.com/DioxusLabs/awesome-dioxus` / Discord `#showcase` | `SpecDraw Studio` — Dioxus 0.7 + `dioxus-shadcn` desktop diagram studio (`0.0%` idle CPU, 60fps JS viewport matrix, native macOS notarized `.dmg`) |
