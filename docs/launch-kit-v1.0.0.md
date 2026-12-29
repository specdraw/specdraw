# SpecDraw `v1.0.0` Public Launch & `@specdraw` X Growth Kit

> Verified live release assets for `v1.0.0` (MIT License):
> - Website & 9-Kind Interactive Gallery: `https://specdraw.dev`
> - Zero-Backend WASM Playground (Edit & Diff): `https://specdraw.dev/playground/`
> - Official X (Twitter): `https://x.com/specdraw` (`@specdraw`)
> - GitHub Repository: `https://github.com/specdraw/specdraw`
> - Cloudflare R2 Fast Mirror: `https://dl.specdraw.dev` (`install.sh` / `install.ps1` / `releases/v1.0.0/`)
> - Homebrew Tap: `brew install specdraw/tap/specdraw` & `brew install --cask specdraw/tap/specdraw` (Apple Notarized `.dmg`)
> - Crates.io: `specdraw-core` `1.0.0` (SemVer-checked `1.x` Public API) & `specdraw-cli` `1.0.0`
> - VS Code Marketplace & Open VSX: `specdraw.specdraw` `1.0.0`

---

## 1. `@specdraw` X (Twitter) Profile Setup Checklist

Apply these 6 updates before posting your first tweet:

| Field | Exact Copy / Action |
| :--- | :--- |
| **Display Name** | `SpecDraw` |
| **Header Banner (`1500×500`)** | Upload `assets/brand/specdraw-x-header.png` (bottom-left avatar safe zone pre-cleared) |
| **Bio** *(155 chars)* | `Pure-Rust AI-native engineering diagram engine (MIT). Semantic YAML/JSON → 0-overlap SVG, PNG, PDF & editable PPTX. CLI, 8-tool MCP, WASM & Dioxus Studio.` |
| **Location** | `Open Source · MIT` |
| **Website** | `https://specdraw.dev` |
| **Birth Date** | **Edit profile → Birth date → Set visibility to `Only you`** (hide personal date on brand profile) |

### Recommended First 20 Accounts to Follow (Cold-Start Graph)
Follow 15–20 real developer accounts across SpecDraw's 4 core audiences so X's recommendation graph immediately categorizes `@specdraw` correctly:
- **Rust & Dioxus**: `@rustlang`, `@dioxuslabs`, `@jonkelley` / Dioxus contributors, `@crates_io`, `@thisweekinrust`
- **AI Agents / MCP / Editors**: `@AnthropicAI`, `@claudeai`, `@cursor_ai`, `@code` (VS Code), `@modelcontext` / MCP builders, `@github`
- **Infrastructure / Diagram / Academic Tooling**: `@CloudflareDev`, `@typstapp`, `@kubernetesio`, `@mermaidchart`, `@excalidraw`, `@d2lang`, `@plantuml`

### Ready-to-Upload Visual Pack (`assets/social/v1.0/`)
| File | Dimensions / Style | Intended Post |
| :--- | :--- | :--- |
| `assets/brand/specdraw-x-header.png` | `1500×500` Dark Blueprint Header | X Profile Header Banner |
| `assets/brand/specdraw-og.png` | `1280×640` Social Card | GitHub Social Preview & `specdraw.dev` OG / Twitter Card |
| `assets/social/v1.0/01-arch-cloud-ai-icons.png` | 2× PNG (`editorial-light`) | Launch Thread Tweet 1 (Hero) |
| `assets/social/v1.0/02-mermaid-vs-specdraw.png` | `1600×900` Side-by-Side Empirical Card | Launch Thread Tweet 1 & Week-1 Post 1 |
| `assets/social/v1.0/03-git-visual-diff.png` | 2× PNG Three-Tone Visual Diff | Launch Thread Tweet 3 & Week-1 Post 3 |
| `assets/social/v1.0/04-k8s-manifest-import.png` | 2× PNG K8s Cluster Architecture | Launch Thread Tweet 3 & Week-1 Post 2 |
| `assets/social/v1.0/05-academic-vlm-paper.png` | 2× PNG Academic Theme (`^{sup}`/`_{sub}`) | Launch Thread Tweet 4 & Week-1 Post 5 |
| `assets/social/v1.0/06-blueprint-rust-engine.png` | 2× PNG Blueprint Engine Architecture | Launch Thread Tweet 5 & Week-1 Post 4 |

---

## 2. Pinned `v1.0.0` Launch Thread (6 Tweets — All ≤280 Chars, No Premium Needed)

> **Cold-Start Tip**: Tweet 1 intentionally has **zero external links** so X's feed algorithm doesn't throttle reach. Put `specdraw.dev` and GitHub links in Tweets 2 and 6, then **Pin Tweet 1** to the `@specdraw` profile.

### Tweet 1 *(Pin this · Attach `02-mermaid-vs-specdraw.png` + `01-arch-cloud-ai-icons.png`)*
```text
SpecDraw v1.0 is live (MIT, Pure Rust).

AI-generated Mermaid diagrams pass syntax checks yet ship with clipped text, 5:1 ribbons & <foreignObject> breakage.

SpecDraw compiles YAML/JSON → 0-overlap SVG, 2× PNG, PDF & editable PPTX with 8 geometric lint gates. 🧵
```

### Tweet 2 *(Reply to 1 · Lets `specdraw.dev` Twitter Card render cleanly)*
```text
15-prompt benchmark vs Mermaid CLI (mmdc 12.2.0), both 15/15 syntax-valid:

• 8-gate lint: 15/15 vs 0/15
• Pure SVG (0 <foreignObject>): 15/15 vs 5/15 (396 islands)
• Readable AR: 15/15 vs 8/15
• 21.3× faster SVG (33.9ms vs 722ms), 5.8× smaller

Try live: https://specdraw.dev
```

### Tweet 3 *(Reply to 2 · Attach `03-git-visual-diff.png` + `04-k8s-manifest-import.png`)*
```text
Generate diagrams straight from code & review architecture in Git PRs:

9 deterministic importers: K8s, Protobuf, GraphQL, SQL, Prisma, Compose, OpenAPI, Cargo & Mermaid.

Run `specdraw diff --git main...HEAD --fail-on-breaking` for 3-tone (+/~/-) PR diff SVGs.
```

### Tweet 4 *(Reply to 3 · Attach `05-academic-vlm-paper.png`)*
```text
Built for AI Agents, papers & slides:

• 8-tool stdio MCP (`specdraw mcp`) — agents self-heal lint issues in 1–2 turns
• 9 diagram kinds + 5 WCAG-AA themes + 33 SVG icons + `--icon-dir`
• Native `^{sup}`/`_{sub}` for Typst/LaTeX PDF & editable `.pptx`
```

### Tweet 5 *(Reply to 4 · Attach `06-blueprint-rust-engine.png`)*
```text
One Pure-Rust core (`specdraw-core` v1.0 on crates.io, frozen IR v1.0, 229 SemVer checks) compiles everywhere:

• ~15 MB single CLI (0 Node/Chromium)
• 3.3 MiB WASM Playground & VS Code/Cursor ext
• Notarized Dioxus 0.7 Studio (60fps JS matrix, 0.0% idle CPU)
```

### Tweet 6 *(Reply to 5 · Call to Action)*
```text
Install in 10 seconds (MIT):

• CLI: brew install specdraw/tap/specdraw
• macOS App: brew install --cask specdraw/tap/specdraw
• Cargo: cargo install specdraw-cli
• VS Code/Cursor: specdraw.specdraw

Playground: https://specdraw.dev/playground/
GitHub: https://github.com/specdraw/specdraw
```

---

## 3. Week-1 Standalone Content Calendar (20 Min/Week Rhythm)

Publish 1 post every 1–2 days after the Launch Thread. Always attach the paired PNG and place any URL in the immediate self-reply if desired.

### Day 2 — Before/After Hook *(Attach `02-mermaid-vs-specdraw.png`)*
```text
Why do AI-generated diagrams break when exported to PDF or slides?

10/15 Mermaid diagrams embed HTML <foreignObject> islands (396 total in our 15-prompt eval).

SpecDraw shapes text via cosmic-text into pure SVG <tspan>: 0 <foreignObject>, ≤1.06px cross-OS parity.
```
*Self-reply*: `Full reproducible 15-prompt benchmark & scripts: https://github.com/specdraw/specdraw/blob/main/docs/showcase/ai-benchmark.md`

### Day 4 — One-Command Kubernetes → Architecture *(Attach `04-k8s-manifest-import.png`)*
```text
One command to turn multi-doc Kubernetes YAML into a zero-overlap architecture diagram:

specdraw import cluster.k8s.yaml --strict

Groups by namespace, infers Ingress/Service/ConfigMap/PVC/DNS edges, adds tech icons & flags deleted services in `specdraw diff --git`.
```
*Self-reply*: `Zero-install browser Playground (also supports Protobuf, GraphQL, SQL, Prisma, Compose, OpenAPI & Mermaid): https://specdraw.dev/playground/`

### Day 6 — Visual Git Architecture Diff in PRs *(Attach `03-git-visual-diff.png`)*
```text
Text diffs work for code, not for spotting breaking architecture changes.

`specdraw diff --git main...HEAD --fail-on-breaking`

Renders 3-tone (+ NEW / ~ MOD / - Removed) pure-SVG overlays right inside GitHub PRs and blocks deleted tables, RPCs, or K8s ports.
```
*Self-reply*: `Try the zero-backend dual-pane Visual Diff mode right in your browser: https://specdraw.dev/playground/?mode=diff`

### Day 8 — Rust & Dioxus 0.7 Build-in-Public *(Attach `06-blueprint-rust-engine.png`)*
```text
Lesson from building a Dioxus 0.7 desktop studio in Rust:

Moving pan/zoom/drag into a thin JS viewport controller (setPointerCapture + rAF + CSS matrix) and committing only on pointerup gave us 60fps on 500-node graphs & 0.0% idle CPU.

Open source (MIT).
```
*Self-reply*: `Built with dioxus-shadcn + specdraw-core (also on crates.io as v1.0.0): https://github.com/specdraw/specdraw`

### Day 10 — Academic Papers & Editable PPTX *(Attach `05-academic-vlm-paper.png`)*
```text
Writing a NeurIPS / ICML / Typst paper or slide deck?

SpecDraw's Academic theme shapes native `^{sup}`/`_{sub}` pure-SVG baselines (0 <foreignObject>), exports embedded-font vector PDFs, AND exports editable DrawingML `.pptx` — edit boxes & text in PowerPoint/Keynote.
```
*Self-reply*: `Academic Typst/LaTeX export guide & pdffonts verification workflow: https://github.com/specdraw/specdraw/blob/main/docs/academic-export-guide.md`

### High-ROI Cold-Start Growth Routine (15–20 min/week)
1. **Visual Replies (highest ROI for 0 → 500 followers)**: Search X for `mermaid diagram ugly`, `AI architecture diagram`, `mcp server rust`, `dioxus desktop`, `typst diagram`. When someone hits a real layout pain point, render a clean fix with SpecDraw and reply helpfully with the PNG (no spam).
2. **Release Micro-Demos**: Every minor release (`v1.0.x` / `v1.1.0`) gets 1 crisp before/after PNG or 15-second screen recording of Desktop Studio / Playground.
3. **Never buy followers or run auto-reply bots**: New accounts on X are heavily penalized for automated spam patterns.

---

## 4. Show HN Draft (`v1.0.0`)

**Title:**
`Show HN: SpecDraw 1.0 – Pure-Rust AI-native diagram engine with 8-gate lint and visual Git diff`

**Body:**
Hi HN,

I just released **SpecDraw v1.0.0** (MIT), a Pure-Rust declarative engineering diagram engine built to solve a recurring failure mode with AI-generated Mermaid diagrams: the syntax validates, yet the rendered output has clipped CJK/Latin labels, tangled crossings, extreme `5:1` ribbons, or `<foreignObject>` HTML islands that break headless PDF/PNG/slide exports.

Instead of asking an LLM to guess pixel coordinates or launching headless Chromium, SpecDraw separates a frozen semantic IR (`.specdraw.yaml` / `.specdraw.json`, `IR v1.0` with zero-warning `v0.1` compatibility and `specdraw migrate`) from deterministic layout, 8px-grid A* orthogonal bus routing, and an 8-gate geometric linter (`validate --strict`). An AI agent via CLI or the built-in 8-tool stdio MCP server writes IR, reads structured diagnostics with line/column & repair hints, and converges on zero-warning diagrams in 1–2 turns.

What ships in `v1.0.0`:
- **9 diagram kinds, 5 WCAG-AA themes, 33 built-in SVG icons + custom `--icon-dir`**: `arch`, `c4`, `flowchart`, `sequence`, `class`, `er`, `state`, `mindmap`, `gantt` — pure SVG (`0 <foreignObject>`), 2× PNG (`resvg`), vector PDF (`svg2pdf`), and editable DrawingML `.pptx`.
- **9 deterministic importers + Git-Native visual diff**: import Kubernetes manifests, Protobuf, GraphQL, SQL DDL, Prisma, Docker Compose, OpenAPI, Cargo, and Mermaid into IR, then run `specdraw diff --git main...HEAD --fail-on-breaking` (or the PR Diff GitHub Action) to render three-tone (`+` / `~` / `-`) architecture diff SVGs and catch breaking deletions (tables, RPCs, endpoints, K8s ports).
- **One Rust core (`specdraw-core` 1.0, SemVer-checked) across 4 targets**: single ~15 MB CLI + MCP server, `3.34 MiB` zero-backend WASM Playground (`https://specdraw.dev/playground/`), VS Code / Cursor extension (`specdraw.specdraw`), and a notarized Dioxus 0.7 desktop studio (`0.0%` idle CPU, human tweaks isolated in `overrides`).

Reproducible 15-prompt benchmark (`specdraw` vs `mmdc 12.2.0`, both 15/15 syntax-valid, scripts in `benchmarks/ai-diagram-eval/`):
- 8-gate geometric lint pass: **15/15** vs **0/15**
- Pure SVG (`0 <foreignObject>`): **15/15 (0)** vs **5/15 (396 `<foreignObject>`)**
- Readable aspect ratio (`0.45..=2.60`): **15/15** vs **8/15**
- Median SVG render time: **33.9 ms** vs **722.5 ms** (**21.3× faster**)
- Median SVG size: **40.6 KB** vs **233.8 KB** (**5.8× smaller**)

Try with zero install in the browser: https://specdraw.dev
Source & benchmark scripts: https://github.com/specdraw/specdraw
Updates: https://x.com/specdraw

Happy to answer questions on the 8px A* bus router, `cosmic-text` pure-SVG parity, editable OOXML `.pptx` generation, or Dioxus 0.7 desktop lessons!

---

## 5. `r/rust` Draft (`v1.0.0`)

**Title:**
`SpecDraw v1.0.0: Pure-Rust engineering diagram engine (cosmic-text + A* bus router + 3.3 MiB WASM + Dioxus 0.7 desktop studio)`

**Body:**
I just shipped **SpecDraw v1.0.0** (MIT), a Pure-Rust declarative diagram engine compiled into four targets from a single SemVer-checked `specdraw-core` (`1.0.0`) crate:

1. **Single-binary CLI + 8-tool stdio MCP server** (`specdraw-cli`, ~15 MB with bundled SIL OFL Latin/CJK fonts, zero Node/Chromium dependency)
2. **Zero-backend `wasm32-unknown-unknown` core** (`3.34 MiB` raw / `1.19 MiB` gzip after `wasm-opt -Oz`, zero host imports, strict CSP `'wasm-unsafe-eval'`) powering `https://specdraw.dev/playground/` and the VS Code / Cursor extension
3. **Notarized Dioxus 0.7 Desktop Studio** (`specdraw-studio` + `dioxus-shadcn`, 60fps JS viewport matrix pan/zoom with zero per-frame Rust IPC, `0.0%` idle CPU, native macOS `NSPasteboardTypePNG` clipboard)
4. **Pure-Rust multi-format exporters**: standard SVG (zero `<foreignObject>`), 2× PNG (`resvg`), vector PDF (`svg2pdf`), and editable DrawingML `.pptx` (hand-written ZIP + OOXML with `crc32fast`/`flate2`/`roxmltree`)

Technical highlights Rust folks might enjoy:
- **Public API & SemVer discipline**: `specdraw-core` 1.0 hides internal layout/routing/usvg details, passes `RUSTDOCFLAGS="-D warnings" cargo doc`, and runs 229 `cargo-semver-checks` rules against `v1.0.0`.
- **Text parity without `<foreignObject>`**: `cosmic-text` + `fontdb` shapes Latin/CJK text and `^{sup}`/`_{sub}` inline math baselines into pure SVG `<tspan>` coordinates (`<= 1.06px` parity across `resvg`, `svg2pdf`, and `WKWebView`).
- **8px-grid A* orthogonal bus router**: congestion-aware trunk bundling, automatic multi-rank outer skip corridors, destination port-orientation clearance (`to_side`), and deterministic geometric regression locks across 29 stress fixtures.
- **9 zero-dependency parsers**: Mermaid, Kubernetes multi-doc YAML, Protobuf, GraphQL, SQL DDL, Prisma, Docker Compose, OpenAPI, and Cargo metadata/TOML — wired directly into `specdraw diff --git` breaking-change detection.

Install or depend directly: `cargo install specdraw-cli` or `specdraw-core = "1.0"`.

Links:
- Website & WASM Playground: https://specdraw.dev
- Repo: https://github.com/specdraw/specdraw
- Benchmark (`specdraw` vs `mmdc`): https://github.com/specdraw/specdraw/blob/main/docs/showcase/ai-benchmark.md
- X: https://x.com/specdraw

---

## 6. V2EX / 掘金 中文首发帖 (`v1.0.0`)

**标题：**
`开源一个纯 Rust 写的 AI 原生工程制图引擎 SpecDraw v1.0：8 项确定性几何质检、9 种代码转图、Git 架构可视化 Diff 与原生桌面端`

**正文：**
写架构文档、做论文配图或让 AI 画系统图时，Mermaid 经常让人抓狂：语法全对，但一渲染出来文字裁切、连线交叉成麻团、长宽比拉成 `5:1` 细长条，或者因为塞了大量 `<foreignObject>` 导致导出 PDF/PNG/PPT 字体错位、CI 还要拉起无头 Chromium。

所以我用纯 Rust 写了 **SpecDraw**（全仓 MIT 开源），今天正式发布 **`v1.0.0` 稳定版**（冻结 IR v1.0 契约 + SemVer 稳定库 API），官网、中国区 R2 高速镜像、Apple 公证桌面安装包、Homebrew 与 VS Code / Cursor 插件商店全部通电：

- **官网 & 零后端 WASM Playground**：https://specdraw.dev （打开即玩，纯本地 WASM 运算，支持 9 大图种和双栏 Diff）
- **GitHub 仓库**：https://github.com/specdraw/specdraw
- **官方 X（最新动态 & 实图样例）**：https://x.com/specdraw

### 核心差异点
1. **冻结 IR v1.0 + 8 项确定性几何质检**：覆盖架构图 `arch`、C4、流程图、时序图、UML 类图、ER 图、状态机、思维导图、甘特图共 9 大图种、5 套主题（含学术论文风与纯 SVG 上下标 `^{sup}`/`_{sub}`）、33 枚内置技术栈 SVG 图标 + `--icon-dir` 自定义安全清洗本地图标。内建 8 工具 stdio MCP Server，AI 写完 IR 跑一遍 `validate --strict` 就能拿到精确行列、修复建议与碰撞坐标，1–2 轮自愈出图。
2. **9 类代码/Schema 确定性转图 + Git 视觉架构 Diff**：零重依赖直读 Kubernetes 多文档清单、Protobuf、GraphQL、SQL DDL、Prisma、Docker Compose、OpenAPI、Cargo 与 Mermaid 转架构/ER/类/时序图；支持 `specdraw diff --git main...HEAD --fail-on-breaking` 在 PR 中自动输出「新增/修改/删除」三色高亮架构 Diff SVG 并精准阻断删表、删 RPC、删端点、改 K8s 端口等破坏性变更。
3. **一次出纯 SVG + 2× PNG + 矢量 PDF + 原生可编辑 PPTX**：纯 Rust 实现，零 `<foreignObject>`、零 Node/Chromium，导出的 `.pptx` 在 PowerPoint / Keynote / WPS 里可直接选中改字拖框。
4. **实测 Benchmark（15 组工程/学术 Prompt，`specdraw` vs `mmdc 12.2.0`）**：
   - 严格 8 项几何质检 0 告警：**15/15 vs 0/15**
   - 纯 SVG 零 `<foreignObject>`：**15/15 (0) vs 5/15 (396 处)**
   - 合理长宽比（`0.45~2.60`）：**15/15 vs 8/15**
   - SVG 中位渲染耗时：**33.9 ms vs 722.5 ms（快 21.3×）**；体积小 **5.8×**

### 极速安装（已接 Cloudflare R2 亚太镜像 `dl.specdraw.dev`，国内直连满速）

```bash
# macOS / Linux 一键安装单文件 CLI（约 15 MB，内置中英文字体）
curl -fsSL https://dl.specdraw.dev/install.sh | sh

# Homebrew（CLI + Apple 公证 macOS 桌面工作台，0 拦截弹窗）
brew install specdraw/tap/specdraw
brew install --cask specdraw/tap/specdraw

# Cargo / Rust 库
cargo install specdraw-cli
```

VS Code / Cursor 插件直接搜索 **`SpecDraw`**（`specdraw.specdraw`），同样内置 `3.3 MiB` WASM 内核，无需装 CLI 就能实时侧栏预览、Markdown 围栏渲染与 Git HEAD 视觉架构对比。欢迎试用和提 Issue！

---

## 7. `[人工提交]` 开源与 MCP 生态目录提交清单

| 目录 / 社区 | 提交入口 | 建议填写的关键信息 (`v1.0.0`) |
| :--- | :--- | :--- |
| **MCP Official Servers** | `https://github.com/modelcontextprotocol/servers` (Community Servers PR) | Name: `SpecDraw` · Repo: `https://github.com/specdraw/specdraw` · Transport: `stdio` (`specdraw mcp`) · 8 tools (`init`, `schema`, `validate`, `render`, `import`, `format`, `convert`, `diff`) |
| **Smithery** | `https://smithery.ai` (Add Server) | GitHub `specdraw/specdraw`, stdio command `specdraw mcp`, homepage `https://specdraw.dev`, X `@specdraw` |
| **Glama MCP Directory** | `https://glama.ai/mcp/servers` (Submit Server) | GitHub `specdraw/specdraw`, MIT license, Pure-Rust `v1.0.0` single-binary MCP server for engineering diagrams |
| **PulseMCP** | `https://www.pulsemcp.com/servers` (Submit) | GitHub `specdraw/specdraw`, category: Developer Tools / Visualization |
| **awesome-rust** | `https://github.com/rust-unofficial/awesome-rust` (PR under Graphics / CLI) | `[specdraw](https://github.com/specdraw/specdraw) — Pure-Rust AI-native declarative engineering diagram engine (v1.0.0: CLI, MCP, WASM Playground, Dioxus 0.7 Desktop)` |
| **Dioxus Showcase** | `https://github.com/DioxusLabs/awesome-dioxus` / Discord `#showcase` | `SpecDraw Studio` (`v1.0.0`) — Dioxus 0.7 + `dioxus-shadcn` desktop diagram studio (`0.0%` idle CPU, 60fps JS viewport matrix, native macOS notarized `.dmg`), X `@specdraw` |
