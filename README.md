<p align="left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/brand/specdraw-logo-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="assets/brand/specdraw-logo-light.svg" />
    <img alt="SpecDraw — Declarative IR · Pure-Rust Engineering Diagram Engine" src="assets/brand/specdraw-logo-light.svg" width="380" />
  </picture>
</p>

**English** | [简体中文](README.zh-CN.md)

[![CI](https://github.com/specdraw/specdraw/actions/workflows/ci.yml/badge.svg)](https://github.com/specdraw/specdraw/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/specdraw/specdraw?color=2563eb)](https://github.com/specdraw/specdraw/releases)
[![crates.io](https://img.shields.io/crates/v/specdraw-core.svg?label=crates.io)](https://crates.io/crates/specdraw-core)
[![Website & Playground](https://img.shields.io/badge/Website-specdraw.dev-ea580c.svg)](https://specdraw.dev)
[![X (@specdraw)](https://img.shields.io/badge/X-%40specdraw-0f172a.svg)](https://x.com/specdraw)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-1.89%2B-orange.svg)](Cargo.toml)
[![Built with dioxus-ui](https://img.shields.io/badge/Desktop%20UI-dioxus--shadcn-0f172a.svg)](https://github.com/dioxuspress/dioxus-ui)

**AI-Native Declarative Engineering Diagram Engine (Pure Rust) + Single-Binary CLI & MCP Server + Native Dioxus 0.7 Desktop App + Zero-Backend WASM Playground & VS Code Extension**

Write **pure semantic topology** once in `.specdraw.yaml` or `.specdraw.json` (optional `.specdraw` single-extension alias also supported) — never compute pixel coordinates by hand. **SpecDraw** compiles declarative IR into publication-grade **SVG, 2× PNG, vector PDF, and native editable DrawingML PPTX** diagrams across **9 engineering diagram kinds**, **33 built-in pure-SVG tech-stack vector icons**, and **5 WCAG-AA verified themes**, backed by **IR Validator 2.0** (line/column `Did you mean` syntax diagnostics, 6 AI semantic quality lint checks, compact topology `summary`, safe `--fix`, and **8 deterministic geometric lint gates**) so AI Agents self-heal diagrams to zero overlaps in 1–2 turns (via `specdraw` CLI / `specdraw mcp` + Skill + `PostToolUse` hooks) and humans can refine node layouts and edge waypoints in the native **SpecDraw** desktop app or VS Code / Cursor without ever colliding with semantic edits.

![SpecDraw Architecture Diagram in Blueprint Theme](docs/showcase/svg/arch-engine.blueprint.svg)

| Flowchart (Mermaid Import · Light) | UML Class (Academic) | Mindmap (Sketch) |
| :---: | :---: | :---: |
| ![Flowchart](docs/showcase/svg/mermaid-imported-flow.light.svg) | ![Class](docs/showcase/svg/class-order-domain.academic.svg) | ![Mindmap](docs/showcase/svg/mindmap-roadmap.sketch.svg) |

| Cloud & AI Tech-Stack Icons (Light) | C4 Container Model (Light) | Gantt Release Roadmap (Light) |
| :---: | :---: | :---: |
| ![Cloud AI Icons](docs/showcase/svg/arch-cloud-ai-icons.light.svg) | ![C4 Container](docs/showcase/svg/c4-ecommerce-containers.light.svg) | ![Gantt Roadmap](docs/showcase/svg/gantt-release-roadmap.light.svg) |

---

## Highlights

- **Single Source of Truth (Frozen IR v1.0, 100% v0.1 Backward-Compatible)**: Lossless YAML (`.specdraw.yaml`) & JSON (`.specdraw.json`) dual encoding with strict `deny_unknown_fields`, Draft 2020-12 JSON Schema export (`schemars`), idempotent `specdraw migrate`, and physical separation between semantic topology (`diagram`) and interactive visual tweaks (`overrides`).
- **9 Core Engineering Diagram Kinds**:
  - `arch` — 12-column layered architecture swimlanes with 10 semantic shapes (`card`, `queue`, `macro`, `kernel`, `database`, `container`, `cloud`, `gateway`, `cache`, `user`) & hot-path highlighting
  - `c4` — C4 software architecture models (Context / Container / Component) with person, external/internal system, container, database & queue shapes, dashed boundaries, technology badges & protocol-labeled relations
  - `gantt` — Publication-grade Gantt / engineering roadmaps with grouped section lanes, calendar timeline headers, progress fills, diamond milestones, dependency arrows & today markers
  - `mindmap` — Balanced bi-directional Tidy Tree with tapered Bezier ribbons, `+N` collapse badges & cross-branch A* links
  - `sequence` — UML lifelines, activation bars, self-calls, nested `alt`/`opt`/`loop`/`par`/`critical`/`break` fragments, notes & phase dividers
  - `flowchart` — Compound `dagre` nested subgraphs + cycles + 12 semantic shapes (including cloud-native `cloud`, `gateway`, `cache`, `user`) + 8px-grid A* orthogonal routing
  - `class` — Compartmentalized UML class/trait/interface/enum cards, tabbed packages & authentic UML relationship markers
  - `er` — Database table cards (`PK`/`FK`/`UK` badges, zebra rows) & Crow's-Foot cardinality markers (`||`, `o|`, `|<`, `o<`)
  - `state` — Finite state machines with initial dots (`●`), final bullseyes (`◉`), choice diamonds (`◇`), composite regions & right-side self-loops
- **33 Built-In Pure-SVG Tech-Stack Icons (`icon`) + Custom Local SVG Icons (`--icon-dir`) & 5 WCAG-AA Verified Visual Themes**: Attach crisp 24×24 pure-SVG `<path>` emblems (`rust`, `python`, `typescript`, `go`, `postgres`, `redis`, `kafka`, `kubernetes`, `docker`, `aws`, `envoy`, `llm`, `gpu`, `observability`, etc. — 33 built-in icons across 7 categories with `Did you mean` validation) **or** load sanitized team/brand `.svg` directories via `--icon-dir` / `specdraw.toml` `icon_dir` (rejecting `<script>`/`<foreignObject>`/external links with zero WASM bloat) directly on `arch`, `flowchart`, and `c4` nodes, auto-adapted across `editorial-light`, `editorial-dark`, `blueprint`, `academic`, and `sketch`.
- **Native Editable Vector `.pptx` Export (`--formats pptx`)**: Pure-Rust ECMA-376 PresentationML + DrawingML exporter maps semantic shapes, swimlanes, orthogonal connectors, native PowerPoint arrowheads / synthesized UML & Crow's-Foot markers, tech-stack icons, and grouped multi-line text frames onto 16:9 slides (zero rasterization, editable directly in PowerPoint / Keynote / WPS, feature-gated to keep `specdraw_core.wasm` zero-bloat).
- **Zero `<foreignObject>` Pixel Parity, Inline `^{sup}`/`_{sub}` & Custom Fonts (`--font-dir`)**: Bundles 5 SIL OFL 1.1 fonts (`Inter`, `JetBrains Mono`, GB2312-subset `Noto Sans SC`) shaped by `cosmic-text` achieving `<= 1.06px` parity across CLI `resvg` PNG, `svg2pdf` vector PDF, browsers, and macOS `WKWebView`; supports zero-dependency inline superscript/subscript (`^{sup}` / `_{sub}`) rendered as pure SVG `<tspan>` baselines & PowerPoint DrawingML scripts, plus optional `--font-dir <DIR>` external `.ttf`/`.otf`/`.ttc` loading and repository-level `specdraw.toml` defaults (`CLI > IR > specdraw.toml > built-in defaults`).
- **IR Validator 2.0, 8px-Grid A* Orthogonal Bus Router & 29-Fixture Geometric Baseline Lock**: Congestion-aware orthogonal bus/trunk bundling for high-fan-out hubs, automatic outer-corridor routing for multi-rank skip edges, axis-selective in-canvas corridor attraction, planar radial port ordering, destination port-orientation clearance, crossing-minimizing Z-channels, perpendicular LR/RL self-loops, rounded corners, semicircular line-jump bridges, collision-free pill labels, custom multi-leg edge waypoints, exact `line`/`column` + `field_path` + `Did you mean` syntax error recovery, 6 AI semantic quality checks, compact topology `summary`, deterministic safe auto-fix (`specdraw validate --fix` & one-click Studio Lint Auto-Fix), and 8 geometric lint gates locked against 29 complex stress fixtures (`fixtures/stress/`, 0 errors / 0 warnings, deterministic geometric metric regression bounds) plus a 200-node Release performance benchmark (`~20ms`).
- **Markdown Fenced-Block Pipeline (`specdraw md`) & Academic Publishing Guide**: Author ```` ```specdraw ```` blocks directly inside Markdown / README / DioxusPress / mdBook docs; `specdraw md --write` incrementally renders content-hashed `.light.svg`/`.dark.svg` and refreshes `<picture>` or DioxusPress `ZoomableDiagram` embeds, while `specdraw md --check` enforces freshness and `--strict` quality in CI. See [docs/markdown-and-dioxuspress.md](docs/markdown-and-dioxuspress.md) and [docs/academic-export-guide.md](docs/academic-export-guide.md) (Typst, LaTeX/Overleaf vector PDF + `pdffonts` audit, and PR `.diff.svg` artifact preview).
- **Zero-Backend VS Code / Cursor Extension (`editors/vscode/`)**: Reuses `specdraw_core.wasm` (`wasm_validate`, `wasm_render`, `wasm_diff`, `wasm_convert_format`, `wasm_import_source`) and `specdraw.schema.json` to deliver JSON/YAML completions, Markdown ```` ```specdraw ```` syntax injection, live line/column squiggles, zero-CLI visual Git HEAD / file architecture diffs, and a strict-CSP dual-theme side preview with pan/zoom, SVG / 2× PNG export, and click-node-to-source navigation.
- **Deterministic Multi-Format Importers (`import --from auto|mermaid|sql|cargo|openapi|compose|prisma|k8s|proto|graphql|terraform|gha`)**:
  - **Terraform / OpenTofu → Arch / C4 (`terraform`)**: Pure-Rust HCL2 & `.tf.json` parser (`resource`/`data`/`module`/`locals`/`variable`/`output`, explicit `depends_on` & implicit `${...}` references) with breaking PR diff detection for deleted stateful resources and newly exposed `0.0.0.0/0` security-group ports.
  - **GitHub Actions → Flowchart / Arch (`gha`)**: Parses `.github/workflows/*.{yml,yaml}` (`on`, `jobs`, `needs` DAG with transitive reduction, `strategy.matrix`, `if:`, `environment:` approval gates, reusable workflows) and flags dropped triggers/gates as breaking in PR diffs.
  - **Mermaid (`mermaid`)**: Convert mainstream Mermaid `flowchart`/`graph` (including `classDef`, `class`, `style`, `linkStyle` stroke/width/dasharray, lossless connector markers & Mermaid v11 `@{ shape: ... }` cloud shapes), `sequenceDiagram`, `mindmap`, `classDiagram`, `erDiagram`, `stateDiagram-v2`, `C4Context`/`C4Container`/`C4Component`, and `gantt` directly into `.specdraw.yaml`, with optional `--enhance` and `--as-arch` / `specdraw convert --to arch`.
  - **Kubernetes Manifests → Arch / C4 (`k8s`)**: Zero-dependency parser for multi-document YAML / JSON / `List` manifests (`Ingress`, `Service`, `Deployment`, `StatefulSet`, `DaemonSet`, `CronJob`/`Job`, `ConfigMap`, `PVC`), grouping by `namespace` with selector/Ingress/ConfigMap/PVC/DNS edge inference and automatic built-in tech-stack icons.
  - **Protobuf & GraphQL Schemas → Class / ER / Sequence (`proto` / `graphql`)**: Zero-dependency parsers for `.proto` (`service`/`rpc`/`message`/`oneof`/`map`/`enum`) and `.graphql`/`.gql` SDL (`type`/`interface`/`union`/`input`/`enum`/`Query`/`Mutation`/`Subscription`), projecting to `--to class` (default), `--to er`, or `--to sequence`.
  - **SQL DDL → ER (`sql`)**: Zero-dependency pure-Rust parser for PostgreSQL, MySQL/MariaDB, and SQLite (`CREATE TABLE`, `ALTER TABLE`, `CREATE UNIQUE INDEX`, table/column `COMMENT`, multi-schema grouping), automatically inferring Crow's-Foot cardinality (`1:1`, `1:0..1`, `0..1:0..1`, `1:0..*`, `0..1:0..*`) and M:N join tables.
  - **Prisma Schema → ER (`prisma`)**: Zero-dependency parser for `schema.prisma` (`datasource`, `enum`, `model`, `view`, `@id`, `@unique`, `@relation`, `@@id`, `@@unique`, `@@schema`), inferring Crow's-Foot cardinality and implicit M:N relations.
  - **Docker Compose → Arch / C4 (`compose`)**: Parses `docker-compose.yml` / `compose.yaml` (`services`, `image`, `build`, `ports`, `depends_on`, `networks`, `volumes`) into layered `arch` or `c4` diagrams while automatically matching built-in tech-stack icons (`envoy`, `nginx`, `rust`, `python`, `llm`, `kafka`, `redis`, `postgres`, `vector`, etc.).
  - **Cargo → Arch / C4 (`cargo`)**: Parse `cargo metadata --format-version 1` JSON (full or `--no-deps`) and workspace/package `Cargo.toml` into cycle-safe layered `arch` swimlanes or dashed-boundary `c4` container models (`--to c4`) with transitive external-edge pruning and tail folding.
  - **OpenAPI 3.x → Arch / Sequence (`openapi`)**: Parse OpenAPI 3.0/3.1 YAML & JSON (`servers`, `tags`, `securitySchemes`, `paths`, `components.schemas`) into tag-grouped `arch` overviews or numbered endpoint call `sequence` diagrams (`--to sequence`).
- **Semantic Architecture Diff & Git-Native PR Review (`specdraw diff` / `--git <range>` + MCP `specdraw_diff` + `wasm_diff`)**: Compare any two IR documents, external specs (`--from`), or Git revision ranges (`--git main...HEAD` reading `.specdraw.{yaml,json}`, Kubernetes manifests, `.proto`, `.graphql`, `.sql`, `schema.prisma`, Docker Compose, `openapi.yaml`, `Cargo.toml`, and `.mmd` straight from Git objects) ignoring formatting whitespace and visual `overrides`; detects added/removed/modified groups, nodes, ER columns, UML members, K8s service ports, OpenAPI endpoints, Protobuf RPCs/tags, GraphQL fields/inputs & edges, flags breaking changes (`--fail-on-breaking`), renders three-tone (`+ NEW` emerald / `~ MOD` amber / `- Removed` crimson) pure-SVG diff overlays, and powers zero-backend Diff mode across the WASM Playground, VS Code (`diffWithGitHead` / `diffWithFile`), Desktop Studio (Compare with Disk / Git HEAD), and `.github/actions/pr-diff`.
- **Visual Styling, Directional Flow, Spatial Pinning & Interactive Waypoints**:
  - Customize any edge's `line_style` (`solid` / `dashed` / `dotted` / `thick`), symmetric `start_marker` / `end_marker` (12 markers including UML & Crow's-Foot), semantic `tone`, or `#RRGGBB` `color` — written cleanly inline in IR (`override > inline > semantic default`).
  - Visualize dependency flow with animated SVG pulses (defaulting to `Hover` in Desktop Studio and `Auto` in Playground, toggleable via `Hover / Auto / All / Marked / Off`, respecting `prefers-reduced-motion` and staying 100% static in PNG/PDF exports).
  - Topology edits (adding/deleting edges or nodes) automatically freeze existing node coordinates via backward-compatible `overrides.nodes.<id>.{x, y}` for `0px` jump stability, paired with one-click `Auto-Layout` and 60fps interactive edge waypoints (`overrides.edges[*].waypoints`).
- **Native Dioxus 0.7 Desktop App & Zero-Backend WASM Playground**:
  - **SpecDraw Desktop** (`crates/specdraw-studio`, built with Dioxus 0.7 & [`dioxus-shadcn`](https://github.com/dioxuspress/dioxus-ui)) delivers a native bilingual (**English / 简体中文**) 3-pane workbench with `Settings (⌘,)` (locale, chrome appearance decoupling, bundled `Maple Mono CN` / custom code font & size, custom diagram font directory, defaults), non-destructive `specdraw.toml` discovery, one-click Lint panel **Auto-Fix** with single-step Undo, collapsible sidebars & Zen mode (`⌘[` / `⌘]` / `⌘\`), drag-and-drop file opening & persistent Recent Files, live file watching, syntax-highlighted IR & Mermaid editors with Canvas ↔ IR line sync & debounced Auto-Apply, 4-way node port drag-to-connect & edge endpoint reconnect/disconnect, SVG visual connector builder & live tech-stack icon picker, 5 compact context menus, `Shift+Click` / `Shift+Drag` multi-select + 60fps batch drag + 6-way align/distribute, macOS trackpad 2-finger pan & pinch/`⌘+wheel` zoom, toggleable pure-SVG Minimap (`M`), non-blocking background **Copy 2× PNG** (`⇧⌘C`) & multi-theme **Export Bundle**, OS **Copy SVG** (`⌥⌘C`) / **Copy IR**, native Save As (SVG / PNG / PDF / editable PPTX), and installable macOS `.dmg` / Linux `.tar.gz` / Windows `.zip` bundles.
  - `specdraw-core` compiles cleanly to `wasm32-unknown-unknown` (`3.44 MiB` raw / `1.23 MiB` gzip, `< 4 MiB` budget, zero host imports, zero `'unsafe-eval'`) — try the **[Live WASM Playground](https://specdraw.dev/playground/)** (or visit **[specdraw.dev](https://specdraw.dev)**, source in [playground/](playground/)) with YAML/JSON/Mermaid syntax highlighting, line numbers & error highlights, light/dark UI & EN/中文 bilingual switch, YAML ↔ JSON lossless conversion, live dual-pane **Architecture Diff Mode** (`wasm_diff`), all 9 diagram kinds, pan/zoom/fit preview, Flow mode switcher, hover dependency focus, click-node-to-source, drag-drop file open, live Mermaid import (`Auto-Enhance` & `Flowchart → Arch` upgrade), zero-backend **Share Link** URL hash compression, Copy IR / Copy SVG, and font-consistent 2× PNG & SVG downloads.

---

## Quick Start

### 1. Install CLI & Render a Diagram

```bash
# Prebuilt binary (no Rust compilation wait): Homebrew Tap, cargo-binstall, or SHA-256 verified installer
brew install specdraw/tap/specdraw          # macOS / Linux CLI + shell completions
# Desktop app (macOS): brew install --cask specdraw/tap/specdraw
# Or cargo-binstall:   cargo binstall specdraw-cli
# macOS (arm64/x86_64) & Linux (x86_64/arm64) via Cloudflare R2 mirror (auto-falls back to GitHub Releases; pass SPECDRAW_MIRROR=github to force GitHub):
# curl -fsSL https://dl.specdraw.dev/install.sh | sh
# Windows (PowerShell):
# irm https://dl.specdraw.dev/install.ps1 | iex
# Or from crates.io / source: cargo install specdraw-cli

# Generate a starter template (arch | c4 | gantt | mindmap | sequence | flowchart | class | er | state)
specdraw init --kind arch --slug order-platform --out order.specdraw.yaml

# Run IR + AI semantic lint + layout + A* routing + all 8 geometric gates (supports batch & safe --fix)
specdraw validate order.specdraw.yaml --strict
specdraw validate order.specdraw.yaml --fix --in-place --strict

# Render Light & Dark SVG + 2x PNG + vector PDF + editable PPTX (or --themes blueprint|academic|sketch|all, or --stdout for SVG piping)
specdraw render order.specdraw.yaml \
  --out-dir ./exports \
  --formats svg,png,pdf,pptx \
  --themes both

# Render & CI-check ```specdraw fenced blocks inside Markdown / DioxusPress docs
specdraw md docs/ README.md --write --strict
specdraw md docs/ README.md --check

# Format canonical YAML/JSON and prune orphan overrides in place
specdraw fmt order.specdraw.yaml --prune-overrides --in-place

# Watch files for instant debounced re-renders on save (reuses one bundled engine)
specdraw watch order.specdraw.yaml --out-dir ./exports --formats svg --themes both

# Generate shell completions (bash | zsh | fish | powershell)
specdraw completions zsh > ~/.zsh/completions/_specdraw
```

### 2. Deterministic Import & Semantic Architecture Diff (`--from auto` & `specdraw diff`)

```bash
# Auto-detect format by content & extension (mermaid | terraform | gha | k8s | proto | graphql | sql | prisma | compose | cargo | openapi)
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

# Compute semantic architecture/schema diff & render a 3-tone highlighted PR SVG (green/amber/red)
specdraw diff v1.specdraw.yaml v2.specdraw.yaml --render-svg arch-diff.svg --fail-on-breaking
specdraw diff old.prisma new.prisma --from prisma --render-svg er-diff.svg --json
specdraw diff --git main...HEAD --markdown --render-svg-dir ./diff-svgs --fail-on-breaking

# Deterministically upgrade an existing flowchart IR into a 12-column layered architecture diagram
specdraw convert order-flow.specdraw.yaml \
  --to arch \
  --out order-arch.specdraw.yaml \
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

Exposed MCP tools (9 tools, supporting token-saving local `path` inputs, progressive multi-slide `.pptx`, declarative architecture compliance checking, semantic diff SVG output, and `specdraw_render.include_png_preview` Base64 PNG visual self-check): `specdraw_schema`, `specdraw_init`, `specdraw_import`, `specdraw_validate`, `specdraw_check_rules`, `specdraw_diff`, `specdraw_render`, `specdraw_convert`, `specdraw_format`.  
Pair with the included Agent Skill in [skills/specdraw/SKILL.md](skills/specdraw/SKILL.md).

### 4. Launch SpecDraw Desktop App (Dioxus 0.7)

Download prebuilt **SpecDraw** desktop installers (`SpecDraw-*.dmg` for macOS Apple Silicon & Intel, `SpecDraw-*.tar.gz` + `.desktop` for Linux, `SpecDraw-*.zip` for Windows), standalone CLI/MCP binaries (`specdraw-cli-*`), or the VS Code / Cursor extension package (`specdraw-*.vsix`) from [GitHub Releases](https://github.com/specdraw/specdraw/releases), run from source, or build and install CLI + Desktop App + Antigravity (`agy`) Skill locally in one command:

```bash
# Run Studio directly from source
cargo run -p specdraw-studio -- fixtures/arch-engine.specdraw.yaml

# Or build & install CLI (/usr/local/bin/specdraw), Desktop App (/Applications/SpecDraw.app), agy Skill (~/.gemini/skills/specdraw), and register `specdraw mcp`
./scripts/install-local.sh --register-mcp
```

In GitHub Actions, use either the standalone Marketplace actions (`specdraw/pr-diff-action@v1`, `specdraw/md-check-action@v1`, `specdraw/setup-specdraw@v1`) or the monorepo composite actions (`specdraw/specdraw/.github/actions/{pr-diff,md-check,setup-specdraw}@main`) for SHA-256 verified CLI setup, Markdown ```` ```specdraw ```` freshness checks, and automatic Git-range architecture diffs with sticky PR comments, breaking-change alerts & `specdraw.toml` compliance rule gates. See [docs/marketplace-and-directories.md](docs/marketplace-and-directories.md).

### 5. Try or Build the Zero-Backend Browser WASM Playground

Open the live website at **<https://specdraw.dev>** or jump straight into the Playground at **<https://specdraw.dev/playground/>** (with one-click `#v=1&z=...` shareable links), or build locally:

```bash
./playground/build-wasm.sh
python3 -m http.server 8080 --directory playground
```

---

## Showcase & Release Benchmarks

Measured with release `specdraw` (~15 MB stripped self-contained single binary; zero Node.js / Chromium):

| Kind | Golden Fixture | Size | Crossings | Lint | SVG Time | 2× PNG + PDF |
| :--- | :--- | :---: | :---: | :---: | :---: | :---: |
| `arch` | [arch-engine.specdraw.yaml](fixtures/arch-engine.specdraw.yaml) | 1440×876 | 0 | 0 err / 0 warn | **2.72 ms** | 114.28 ms |
| `c4` | [c4-ecommerce-containers.specdraw.yaml](fixtures/c4-ecommerce-containers.specdraw.yaml) | 1173×1380 | 0 | 0 err / 0 warn | **3.98 ms** | 144.08 ms |
| `gantt` | [gantt-release-roadmap.specdraw.yaml](fixtures/gantt-release-roadmap.specdraw.yaml) | 1344×776 | 1 | 0 err / 0 warn | **2.04 ms** | 493.21 ms |
| `mindmap` | [mindmap-roadmap.specdraw.yaml](fixtures/mindmap-roadmap.specdraw.yaml) | 1394×727 | 0 | 0 err / 0 warn | **4.05 ms** | 53.44 ms |
| `sequence` | [sequence-self-heal.specdraw.yaml](fixtures/sequence-self-heal.specdraw.yaml) | 1461×1208 | 0 | 0 err / 0 warn | **1.59 ms** | 71.20 ms |
| `flowchart` | [flowchart-ecommerce.specdraw.yaml](fixtures/flowchart-ecommerce.specdraw.yaml) | 1408×1972 | 0 | 0 err / 0 warn | **13.93 ms** | 138.00 ms |
| `class` | [class-order-domain.specdraw.yaml](fixtures/class-order-domain.specdraw.yaml) | 1321×998 | 0 | 0 err / 0 warn | **3.72 ms** | 146.95 ms |
| `er` | [er-saas-billing.specdraw.yaml](fixtures/er-saas-billing.specdraw.yaml) | 770×1342 | 0 | 0 err / 0 warn | **2.90 ms** | 127.99 ms |
| `state` | [state-order-lifecycle.specdraw.yaml](fixtures/state-order-lifecycle.specdraw.yaml) | 929×1228 | 0 | 0 err / 0 warn | **3.68 ms** | 66.42 ms |

Large-graph stress check (reusable A\* scratch + AABB label pre-filter): a 200-node / 320-edge flowchart renders pure SVG in **118.3 ms** (`0` errors). See [docs/showcase/mermaid-vs-specdraw.md](docs/showcase/mermaid-vs-specdraw.md) for side-by-side Mermaid migration examples and [docs/showcase/ai-benchmark.md](docs/showcase/ai-benchmark.md) for our reproducible 15-prompt empirical benchmark (`specdraw` vs `mmdc`: 21.3× faster SVG, 5.8× smaller pure SVG, 0 vs 396 `<foreignObject>`, 15/15 vs 8/15 readable aspect ratio).

---

## Workspace Architecture

| Crate / Path | Role | Boundary |
| :--- | :--- | :--- |
| `crates/specdraw-core` | Frozen IR v1.0 (+ v0.1 compat & `migrate`), 11 deterministic importers (Mermaid/K8s/Protobuf/GraphQL/SQL/Prisma/Compose/Cargo/OpenAPI/Terraform/GitHub Actions), progressive multi-slide `.pptx`, declarative architecture compliance rules, `cosmic-text` shaper, 9 layouts, 33 pure-SVG + custom local SVG icons, 8px A* bus router, semantic diff, 21 lint rules, 5 themes, SVG/PNG/PDF/PPTX/RGBA & WASM/Typst bridge | Zero GUI/Dioxus deps; SemVer-checked `1.x` Public API; `wasm32-unknown-unknown` clean |
| `crates/specdraw-cli` | Single-binary `specdraw` CLI (`init`/`import`/`convert`/`fmt`/`migrate`/`validate`/`check-rules`/`diff`/`render`/`md`/`watch`/`schema`/`completions`) & 9-tool stdio MCP server (`mcp`) | Zero external process / Node.js / Chromium deps |
| `crates/specdraw-studio` | Native bilingual **SpecDraw** Desktop App (Dioxus 0.7 + `dioxus-shadcn`) with `Settings (⌘,)`, live watching, background PNG/PDF export & zero-IPC 60fps JS viewport controller | Human tweaks write only to `overrides` |
| `editors/vscode` | Zero-backend VS Code & Cursor TypeScript extension reusing `specdraw_core.wasm` + `specdraw.schema.json` (live diagnostics, completions & strict-CSP side preview) | Zero external CLI daemon required |
| `skills/specdraw` | Open-source AI Agent Skill (`SKILL.md`, field quickref, 9 zero-lint examples, `PostToolUse` & GitHub Actions validation hooks) | Strictly synced with `specdraw-core` schema |
| `playground/` | Zero-backend WASM browser playground (syntax highlighting, dark mode, EN/中文, YAML↔JSON, 9 kinds, 5 themes, Mermaid import + enhance/arch upgrade, URL sharing & 2× PNG) | Strict no-`'unsafe-eval'` CSP |

---

## Enterprise & Integrations

SpecDraw's core engine, CLI, MCP server, Desktop Studio, VS Code extension, Typst/Obsidian plugins, and WASM Playground remain **100% free under the MIT License**. If your team is evaluating host integrations or tailored assets — with **zero third-party tracking** — reach out via our public or private intake channels:

- **Confluence Cloud Forge Macro** (zero-backend WASM macro — diagrams never leave your tenant)
- **SpecDraw Slides** (AI / code to custom corporate-branded editable `.pptx` decks)
- **SpecDraw Cloud** (zero-config managed GitHub App for PR visual diff & compliance rules)
- **Custom Brand Themes & Private SVG Icon Kits** (WCAG-AA corporate palettes, `specdraw.toml` rule baselines & sanitized icon registries)

Browse details at **[specdraw.dev/#enterprise](https://specdraw.dev/#enterprise)**, vote or scope publicly via **[GitHub Integration Requests](https://github.com/specdraw/specdraw/issues/new?template=integration_request.yml)** / **[Discussions](https://github.com/specdraw/specdraw/discussions)**, or email **[support@specdraw.dev](mailto:support@specdraw.dev)**. Executable adoption thresholds governing future hosted work are documented in [docs/open-core-and-dsl-assessment.md](docs/open-core-and-dsl-assessment.md).

---

## Documentation Index

- Vision & Roadmap: [docs/vision-and-roadmap.md](docs/vision-and-roadmap.md)
- System Architecture & Phases: [docs/architecture-and-phases.md](docs/architecture-and-phases.md)
- Frozen IR v1.0 Specification: [docs/ir-spec-v1.0.md](docs/ir-spec-v1.0.md) (supersedes archived [docs/ir-spec-v0.1.md](docs/ir-spec-v0.1.md))
- Academic Publishing & PR Visual Diff Guide: [docs/academic-export-guide.md](docs/academic-export-guide.md)
- Distribution & Launch Runbook: [docs/distribution-and-launch-guide.md](docs/distribution-and-launch-guide.md)
- GitHub Marketplace Actions & MCP/OSS Directory Playbook: [docs/marketplace-and-directories.md](docs/marketplace-and-directories.md)
- Markdown (`specdraw md`) & DioxusPress Integration: [docs/markdown-and-dioxuspress.md](docs/markdown-and-dioxuspress.md)
- Zero-Backend Ecosystem Integrations (`CodeCard` · `DataOmni` · `DioxusPress`): [docs/ecosystem-integrations.md](docs/ecosystem-integrations.md)
- VS Code / Cursor Extension Guide: [editors/vscode/README.md](editors/vscode/README.md)
- Mermaid vs SpecDraw Showcase: [docs/showcase/mermaid-vs-specdraw.md](docs/showcase/mermaid-vs-specdraw.md)
- Open-Core & Optional DSL Assessment: [docs/open-core-and-dsl-assessment.md](docs/open-core-and-dsl-assessment.md)
- Upstream `dioxus-ui` Feedback & PR Ledger: [docs/DIOXUS_UI_FEEDBACK.md](docs/DIOXUS_UI_FEEDBACK.md)
- Spikes: [01-text-and-svg-parity.md](docs/spikes/01-text-and-svg-parity.md) · [02-flowchart-layout-eval.md](docs/spikes/02-flowchart-layout-eval.md)

## Ecosystem & Credits

- Desktop app UI components are powered by [`dioxus-ui` (`dioxus-shadcn`)](https://github.com/dioxuspress/dioxus-ui); generic desktop workbench primitives discovered while building SpecDraw are contributed directly back upstream.
- Bundled fonts (`Inter`, `JetBrains Mono`, `Noto Sans SC`, and Desktop Studio's `Maple Mono CN`) are distributed under the SIL Open Font License 1.1 — see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## License

All SpecDraw source code, documentation, AI Agent Skill, Playground, Desktop Studio, and VS Code / Cursor extension are released under the [MIT License](LICENSE). Third-party font notices are documented in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
