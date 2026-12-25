<p align="left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/specdraw-logo-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/specdraw-logo-light.svg" />
    <img alt="SpecDraw — Declarative IR · Pure-Rust Engineering Diagram Engine" src="assets/brand/specdraw-logo-light.svg" width="380" />
  </picture>
</p>

**English** | [简体中文](README.zh-CN.md)

[![CI](https://github.com/specdraw/specdraw/actions/workflows/ci.yml/badge.svg)](https://github.com/specdraw/specdraw/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.89%2B-orange.svg)](Cargo.toml)
[![Built with dioxus-ui](https://img.shields.io/badge/Desktop%20UI-dioxus--shadcn-0f172a.svg)](https://github.com/dioxuspress/dioxus-ui)

**AI-Native Declarative Engineering Diagram Engine (Pure Rust) + Single-Binary CLI & MCP Server + Native Dioxus 0.7 Desktop App + Zero-Backend WASM Playground**

Write **pure semantic topology** once in `.specdraw.yaml` or `.specdraw.json` — never compute pixel coordinates by hand. **SpecDraw** compiles declarative IR into publication-grade **SVG, 2× PNG, and vector PDF** diagrams across **7 engineering diagram kinds** and **5 WCAG-AA verified themes**, backed by **8 deterministic geometric lint gates** so AI Agents self-heal diagrams to zero overlaps in 1–2 turns (via `specdraw` CLI / `specdraw mcp` + Skill) and humans can refine node layouts and edge waypoints in the native **SpecDraw** desktop app without ever colliding with semantic edits.

![SpecDraw Architecture Diagram in Blueprint Theme](docs/showcase/svg/arch-engine.blueprint.svg)

| Flowchart (Mermaid Import · Light) | UML Class (Academic) | Mindmap (Sketch) |
| :---: | :---: | :---: |
| ![Flowchart](docs/showcase/svg/mermaid-imported-flow.light.svg) | ![Class](docs/showcase/svg/class-order-domain.academic.svg) | ![Mindmap](docs/showcase/svg/mindmap-roadmap.sketch.svg) |

---

## Highlights

- **Single Source of Truth (IR v0.1)**: Lossless YAML (`.specdraw.yaml`) & JSON (`.specdraw.json`) dual encoding with strict `deny_unknown_fields`, Draft 2020-12 JSON Schema export (`schemars`), and physical separation between semantic topology (`diagram`) and interactive visual tweaks (`overrides`).
- **7 Core Engineering Diagram Kinds**:
  - `arch` — 12-column layered architecture swimlanes with semantic shapes (`card`, `queue`, `macro`, `kernel`, `database`, `container`) & hot-path highlighting
  - `mindmap` — Balanced bi-directional Tidy Tree with tapered Bezier ribbons, `+N` collapse badges & cross-branch A* links
  - `sequence` — UML lifelines, activation bars, self-calls, nested `alt`/`opt`/`loop`/`par`/`critical`/`break` fragments, notes & phase dividers
  - `flowchart` — Compound `dagre` nested subgraphs + cycles + 8 semantic shapes + 8px-grid A* orthogonal routing
  - `class` — Compartmentalized UML class/trait/interface/enum cards, tabbed packages & authentic UML relationship markers
  - `er` — Database table cards (`PK`/`FK`/`UK` badges, zebra rows) & Crow's-Foot cardinality markers (`||`, `o|`, `|<`, `o<`)
  - `state` — Finite state machines with initial dots (`●`), final bullseyes (`◉`), choice diamonds (`◇`), composite regions & right-side self-loops
- **5 WCAG-AA Verified Visual Themes**: `editorial-light`, `editorial-dark`, `blueprint`, `academic`, and `sketch` — mathematically verified for contrast across all 8 semantic tones and 4 edge styles.
- **Zero `<foreignObject>` Pixel Parity**: Bundles 5 SIL OFL 1.1 fonts (`Inter`, `JetBrains Mono`, GB2312-subset `Noto Sans SC`) shaped by `cosmic-text`, achieving `<= 1.06px` parity across CLI `resvg` PNG, `svg2pdf` vector PDF, browsers, and macOS `WKWebView`.
- **8px-Grid A* Orthogonal Router & 8 Geometric Lint Gates**: Automatic port spreading, rounded corners, semicircular line-jump bridges, collision-free pill labels, custom multi-leg edge waypoints, and machine-readable diagnostics (`TEXT_OVERFLOW`, `NODE_OVERLAP`, `EDGE_THROUGH_NODE`, `LABEL_COLLISION`, `SUBGRAPH_BOUNDARY_VIOLATION`, `FORBIDDEN_TOKEN`, `ASPECT_RATIO_OUT_OF_RANGE`, `ROUTING_FALLBACK`).
- **One-Way Mermaid Import (`import --from mermaid`)**: Convert mainstream Mermaid `flowchart`/`graph` (including `classDef`, `class`, `style`, and `linkStyle` color mapping), `sequenceDiagram`, `mindmap`, `classDiagram`, `erDiagram`, and `stateDiagram-v2` sources directly into `.specdraw.yaml` and run all 8 geometric lint gates automatically.
- **Visual Styling, Directional Flow & Interactive Edge Waypoints**:
  - Customize any edge's stroke & arrowhead/UML/ER marker color via semantic `tone` or `#RRGGBB` `color` (plus Mermaid `linkStyle` import).
  - Visualize dependency flow with animated SVG pulses (enabled by default for `flowchart` & `class`, toggleable via `Auto / All / Marked / Off`, respecting `prefers-reduced-motion` and staying 100% static in PNG/PDF exports).
  - Drag midpoint or bend handles directly on selected orthogonal edges at 60fps (with `Shift` 8px snap, `Escape` cancel, and double-click delete) — persisted cleanly in `overrides.edges[*].waypoints`.
- **Native Dioxus 0.7 Desktop App & Zero-Backend WASM Playground**:
  - **SpecDraw Desktop** (`crates/specdraw-studio`, built with Dioxus 0.7 & [`dioxus-shadcn`](https://github.com/dioxuspress/dioxus-ui)) delivers a native 3-pane workbench with collapsible sidebars & Zen mode (`⌘[` / `⌘]` / `⌘\`), drag-and-drop file opening & persistent Recent Files, live file watching, IR ↔ Canvas line sync + debounced Auto-Apply, semantic `+ Node` / Quick Connect / `⌘D` duplicate, `Shift+Click` / `Shift+Drag` multi-select + 60fps batch drag + 6-way align/distribute, toggleable pure-SVG Minimap (`M`), OS clipboard copy (**Copy 2× PNG** `⇧⌘C` / **Copy SVG** `⌥⌘C` / **Copy IR**), native Save As (SVG / PNG / PDF), and installable macOS `.dmg` / Linux `.tar.gz` / Windows `.zip` bundles.
  - `specdraw-core` compiles cleanly to `wasm32-unknown-unknown` (zero host imports, zero `'unsafe-eval'`) — see [playground/](playground/) with pan/zoom/fit preview, Flow mode switcher, hover dependency focus, Copy IR / Copy SVG / Download 2× PNG & SVG, and live Mermaid import.

---

## Quick Start

### 1. Build CLI & Render a Diagram

```bash
cargo build --release -p specdraw-cli

# Generate a starter template (arch | mindmap | sequence | flowchart | class | er | state)
./target/release/specdraw init --kind arch --slug order-platform --out order.specdraw.yaml

# Run layout + A* routing + all 8 deterministic geometric lint gates
./target/release/specdraw validate order.specdraw.yaml --strict

# Render Light & Dark SVG + 2x PNG + vector PDF (or --themes blueprint|academic|sketch|all)
./target/release/specdraw render order.specdraw.yaml \
  --out-dir ./exports \
  --formats svg,png,pdf \
  --themes both
```

### 2. Import Existing Mermaid Diagrams

```bash
./target/release/specdraw import fixtures/mermaid/order-flow.mmd \
  --from mermaid \
  --out order-flow.specdraw.yaml \
  --strict
```

### 3. Connect AI Agents via Stdio MCP + Open-Source Skill

Register the single-binary `specdraw` CLI as a zero-dependency MCP server (works with Claude Code, Cursor, Antigravity, Codex):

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

Exposed MCP tools: `specdraw_schema`, `specdraw_init`, `specdraw_import`, `specdraw_validate`, `specdraw_render`.  
Pair with the included Agent Skill in [skills/specdraw/SKILL.md](skills/specdraw/SKILL.md).

### 4. Launch SpecDraw Desktop App (Dioxus 0.7)

Download prebuilt **SpecDraw** desktop installers (`SpecDraw-*.dmg` for macOS Apple Silicon & Intel, `SpecDraw-*.tar.gz` + `.desktop` for Linux, `SpecDraw-*.zip` for Windows) or standalone CLI/MCP binaries (`specdraw-cli-*`) from [GitHub Releases](https://github.com/specdraw/specdraw/releases), or run from source:

```bash
cargo run -p specdraw-studio -- fixtures/arch-engine.specdraw.yaml
```

### 5. Build Zero-Backend Browser WASM Playground

```bash
./playground/build-wasm.sh
python3 -m http.server 8080 --directory playground
```

---

## Showcase & Release Benchmarks

Measured with release `specdraw` (~14 MB stripped self-contained single binary; zero Node.js / Chromium):

| Kind | Golden Fixture | Size | Crossings | Lint | SVG Time | 2× PNG + PDF |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| `arch` | [arch-engine.specdraw.yaml](fixtures/arch-engine.specdraw.yaml) | 1440×872 | 0 | 0 err / 0 warn | **3.27 ms** | 140.47 ms |
| `mindmap` | [mindmap-roadmap.specdraw.yaml](fixtures/mindmap-roadmap.specdraw.yaml) | 1392×720 | 0 | 0 err / 0 warn | **4.70 ms** | 58.94 ms |
| `sequence` | [sequence-self-heal.specdraw.yaml](fixtures/sequence-self-heal.specdraw.yaml) | 1408×1208 | 0 | 0 err / 0 warn | **2.72 ms** | 78.57 ms |
| `flowchart` | [flowchart-ecommerce.specdraw.yaml](fixtures/flowchart-ecommerce.specdraw.yaml) | 1408×1960 | 0 | 0 err / 0 warn | **17.95 ms** | 140.58 ms |
| `class` | [class-order-domain.specdraw.yaml](fixtures/class-order-domain.specdraw.yaml) | 1321×998 | 0 | 0 err / 0 warn | **4.70 ms** | 156.40 ms |
| `er` | [er-saas-billing.specdraw.yaml](fixtures/er-saas-billing.specdraw.yaml) | 770×1342 | 0 | 0 err / 0 warn | **4.06 ms** | 139.56 ms |
| `state` | [state-order-lifecycle.specdraw.yaml](fixtures/state-order-lifecycle.specdraw.yaml) | 905×1228 | 0 | 0 err / 0 warn | **5.14 ms** | 71.57 ms |

See [docs/showcase/mermaid-vs-specdraw.md](docs/showcase/mermaid-vs-specdraw.md) for side-by-side Mermaid migration examples and visual theme previews.

---

## Workspace Architecture

| Crate / Path | Role | Boundary |
| :--- | :--- | :--- |
| `crates/specdraw-core` | IR v0.1, Mermaid importer, `cosmic-text` shaper, 7 layouts, 8px A* router + waypoints, 8 lint gates, 5 themes, SVG/PNG/PDF/RGBA & WASM bridge | Zero GUI/Dioxus deps; `wasm32-unknown-unknown` clean |
| `crates/specdraw-cli` | Single-binary `specdraw` CLI (`init`/`import`/`validate`/`render`/`schema`) & stdio MCP server (`mcp`) | Zero external process / Node.js / Chromium deps |
| `crates/specdraw-studio` | Native **SpecDraw** Desktop App (Dioxus 0.7 + `dioxus-shadcn`) with live watching, OS clipboard export & zero-IPC 60fps JS viewport controller | Human tweaks write only to `overrides` |
| `skills/specdraw` | Open-source AI Agent Skill (`SKILL.md`, field quickref, 7 zero-lint examples) | Strictly synced with `specdraw-core` schema |
| `playground/` | Zero-backend WASM browser playground (all 7 kinds, 5 themes, live Mermaid import, 2× PNG download) | Strict no-`'unsafe-eval'` CSP |

---

## Documentation Index

- Vision & Roadmap: [docs/vision-and-roadmap.md](docs/vision-and-roadmap.md)
- System Architecture & Phases: [docs/architecture-and-phases.md](docs/architecture-and-phases.md)
- IR v0.1 Specification: [docs/ir-spec-v0.1.md](docs/ir-spec-v0.1.md)
- Mermaid vs SpecDraw Showcase: [docs/showcase/mermaid-vs-specdraw.md](docs/showcase/mermaid-vs-specdraw.md)
- Open-Core & Optional DSL Assessment: [docs/open-core-and-dsl-assessment.md](docs/open-core-and-dsl-assessment.md)
- Upstream `dioxus-ui` Feedback & PR Ledger: [docs/DIOXUS_UI_FEEDBACK.md](docs/DIOXUS_UI_FEEDBACK.md)
- Spikes: [01-text-and-svg-parity.md](docs/spikes/01-text-and-svg-parity.md) · [02-flowchart-layout-eval.md](docs/spikes/02-flowchart-layout-eval.md)

## Ecosystem & Credits

- Desktop app UI components are powered by [`dioxus-ui` (`dioxus-shadcn`)](https://github.com/dioxuspress/dioxus-ui); generic desktop workbench primitives discovered while building SpecDraw are contributed directly back upstream.
- Bundled fonts (`Inter`, `JetBrains Mono`, `Noto Sans SC`) are distributed under the SIL Open Font License 1.1.

## License

Released under the [MIT License](LICENSE).
