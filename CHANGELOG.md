# Changelog

All notable changes to **SpecDraw** are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and SpecDraw adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.13.1] - 2026-12-29

### Added
- **Official Product Site (`https://specdraw.dev`) & Modular Zero-Backend WASM Playground (`/playground/`)**:
  - Split `playground/index.html` into dedicated `playground.css`, `theme-init.js`, `samples.mjs`, and `app.mjs` with zero inline scripts, strict CSP (`script-src 'self' 'wasm-unsafe-eval'`), and query deep-linking (`?preset=&theme=&flow=&mode=`).
  - Launched the bilingual (EN / 简体中文) Light/Dark landing page at `https://specdraw.dev` featuring an interactive 9-kind showcase gallery, Mermaid vs SpecDraw comparison, direct download links, legacy `#v=1&...` share-link auto-redirect, and automated Cloudflare Pages + GitHub Pages dual deployment (`.github/workflows/pages.yml`).
- **Global & China-Friendly Release Distribution + Apple Signing & Notarization**:
  - Added secret-gated macOS `Developer ID Application` Hardened Runtime signing, `xcrun notarytool` notarization, `xcrun stapler` stapling, and `spctl --assess` verification across both macOS `.dmg` Desktop bundles and macOS CLI binaries (unified bundle identifier `dev.specdraw.app`).
  - Added `sync-r2-releases` to `.github/workflows/release.yml` mirroring every release asset, `SHA256SUMS.txt`, and `install.{sh,ps1}` to Cloudflare R2 (`https://dl.specdraw.dev`) with automatic GitHub Releases fallback (`--mirror r2|github` / `SPECDRAW_MIRROR`).
  - Enabled Visual Studio Marketplace GitHub OIDC Trusted Publishing (`--oidc`), idempotent Open VSX namespace publishing, and R2-backed Homebrew Formula/Cask updates to `specdraw/homebrew-tap`.
- **Reproducible AI Diagram Quality Benchmark & End-to-End Dogfooding Suite**:
  - Added `benchmarks/ai-diagram-eval/` (15 paired engineering & academic prompts comparing `specdraw` vs `mmdc` with empirical results in `docs/showcase/ai-benchmark.md`: 15/15 8-gate lint & 0 `<foreignObject>` vs 396, 21.3× faster median SVG latency, 5.8× smaller SVG output).
  - Added `benchmarks/dogfooding-s24-5/` end-to-end validation covering real repository `specdraw diff --git`, simulated multi-service breaking PR gates, academic `specdraw md --write/--check` (`--embed dioxuspress`), and 4-format (`svg,png,pdf,pptx`) export with quantified Stage 25 backlog in `docs/dogfooding-s24-5-report.md`.

### Fixed
- Fixed Playground Diff mode sample icon (`shape: "gateway", icon: "envoy"`) that previously triggered a validation error when opening `/playground/?mode=diff`.

## [0.13.0] - 2026-12-28

### Added
- **Zero-Backend `wasm_diff` Bridge, Playground Diff Mode & VS Code Visual Git Diff**:
  - Exposed `wasm_diff(old_src, new_src, theme_json)` in `specdraw-core::wasm` returning structured semantic deltas, breaking-change alerts, and a three-tone highlighted pure SVG (`#16A34A` / `#D97706` / `#DC2626`, zero `<foreignObject>`) within `3.24 MiB` raw / `1.15 MiB` gzip WASM budget.
  - Added an accessible dual-pane **Diff Mode** to the zero-backend WASM Playground (`Edit` / `Diff` ARIA tabs, side-by-side Base & Target syntax-highlighted editors, live three-tone SVG preview, breaking-change summary pills, clickable change jump, bilingual EN/中文 UI, and SVG / 2× PNG export).
  - Added `specdraw.diffWithGitHead` and `specdraw.diffWithFile` to the VS Code / Cursor extension for zero-CLI in-process visual architecture & schema diffs directly against Git `HEAD` or any file.
- **Git-Native Multi-Source Architecture Diff Engine (`specdraw diff --git <RANGE>`)**:
  - Extended `specdraw diff` with `--git <range>` (`base..head`, `base...head`, or single-ref working-tree comparison), `--repo`, `--render-svg-dir`, and `--markdown` / `--format text|markdown|json`.
  - Reads snapshots directly from Git objects across `.specdraw.{yaml,json}` and external sources (`.sql`, `schema.prisma`, Docker Compose, `openapi.yaml`, `Cargo.toml`, `.mmd`), classifies added/modified/removed files (ignoring formatting & visual `overrides`), reports breaking changes, and enforces `--fail-on-breaking` / `--fail-on-changes` exit codes.
- **Idempotent PR Architecture Diff GitHub Action & Desktop Studio Visual Diff View**:
  - Added `.github/actions/pr-diff/action.yml` (Linux/macOS/Windows) to run `specdraw diff --git` on Pull Requests, render highlighted diff SVGs, and upsert a single sticky comment via `<!-- specdraw-pr-diff -->` (silently skipping zero-change PRs).
  - Added read-only **"Compare with Disk"** and **"Compare with Git HEAD"** three-tone visual diff mode in Desktop Studio (`View` menu & `⌘K` Command Palette) with clickable entity locate/focus and zero-IPC 60fps read-only pan/zoom.
- **Automated Distribution Pipeline (Homebrew Tap + VS Code Marketplace / Open VSX)**:
  - Added secret-gated `publish-vscode-extensions` (`VSCE_PAT` / `OVSX_PAT`) and `update-homebrew-tap` (`HOMEBREW_TAP_TOKEN`) jobs to `.github/workflows/release.yml` (safely skipping without blocking main releases when secrets are absent).
  - Added deterministic Homebrew Formula (`packaging/homebrew/specdraw.rb.tmpl`) and macOS Cask (`packaging/homebrew/specdraw-studio.rb.tmpl`) templates plus `scripts/render-homebrew.mjs` with 6-asset SHA-256 verification and Ruby syntax checks.

## [0.12.0] - 2026-12-28

### Added
- **Zero-Dependency Inline Superscript & Subscript Typography (`^{sup}` / `_{sub}`)**: Pure-SVG `<tspan>` absolute baseline offsets shaped via `cosmic-text` scaled metrics across all 9 diagram kinds, `resvg` PNG, `svg2pdf` vector PDF, and editable PowerPoint/Keynote DrawingML `.pptx` (`baseline="30000"` / `"-25000"`), with zero `<foreignObject>` and zero WASM bloat (preserving backtick code literals, `snake_case`, and `\^{`/`\_{` escapes).
- **Custom Local Font Directory (`--font-dir` / `FontBundle::load_dir`)**: Deterministically load external `.ttf`/`.otf`/`.ttc` fonts (Traditional Chinese, Japanese, specialized academic glyphs, or brand typefaces) across CLI (`validate`/`render`/`md`/`watch`/`diff`/`import`/`mcp`), Desktop Studio (`Settings ⌘,` + live `@font-face` + background export sync), and `specdraw-core`, while keeping bundled SIL OFL fonts as the zero-setup CI default.
- **Project Configuration (`specdraw.toml`)**: Repository-level defaults for `theme.preset`, `theme.tokens`, `font_dir`, `out_dir`, `strict`, and `md` embed policy with `.git`-bounded upward discovery, exact 1-based line-number diagnostics, non-destructive Studio preview support, and strict `CLI flags > document IR > specdraw.toml > built-in defaults` precedence (`--config`, `--no-config`, `--no-strict`).
- **Congestion-Aware Orthogonal Bus / Trunk Routing & 27-Fixture Geometric Baseline Lock**: Merges high-fan-out (`>= 5`) or narrow-channel congested hubs onto a single centered trunk rail with symmetric rounded branches while preserving spacious 3–4 edge Z-paths, bidirectional separation, and obstacle avoidance; locks deterministic geometric baselines (`crossings`, `bends`, `total_edge_length`, `canvas_area`) across all 27 `fixtures/stress/` corpora.
- **Reusable GitHub Composite Actions & One-Command Local MCP Setup**: Added `.github/actions/setup-specdraw` (cross-platform SHA-256 verified CLI installer) and `.github/actions/md-check` (Markdown ```` ```specdraw ```` freshness CI gate), plus `scripts/install-local.sh --register-mcp` idempotent stdio MCP registration.
- **Desktop Studio One-Click Lint Auto-Fix & Modular Architecture**: Split `state/ops.rs` (184 KB) and `ui/inspector.rs` (275 KB) into cohesive submodules along real change boundaries, and wired `specdraw_core::ir::fix_document` directly into the bilingual Lint panel and `⌘K` Command Palette as a single atomic Undo step.

### Fixed
- **Port-Stub Micro-Jog & Flowchart Subgraph Header Clearance**: Added destination port-direction soft penalty in `astar_search` (`to_side`) eliminating `∩`/`∪` micro-jogs on off-grid ports, and aligned `flowchart` `SUBGRAPH_HEADER_GAP = 32.0` with `layered.rs` for symmetric 16px top-bar channel clearance.

## [0.11.2] - 2026-12-28

### Added
- Full-repository MIT license packaging compliance across `specdraw-core`, `specdraw-cli`, `editors/vscode`, `skills/specdraw`, Playground, and Desktop release bundles, accompanied by `THIRD_PARTY_NOTICES.md` (SIL OFL 1.1 bundled font notices).
- Community health documentation (`CHANGELOG.md`, `CONTRIBUTING.md`, `SECURITY.md`, GitHub Issue & PR templates).
- Native Linux ARM64 (`aarch64-unknown-linux-gnu`) CLI release artifact, Windows PowerShell installer (`scripts/install.ps1`), local source-build system installer (`scripts/install-local.sh` installing CLI, Desktop App, and Antigravity `agy` Skill), and Marketplace-ready VS Code extension metadata.
- Additional zero-backend VS Code / Cursor commands (`specdraw.convertFormat`, `specdraw.importSource`, `specdraw.exportPng`) and Desktop Studio bilingual About / License dialog.

## [0.11.1] - 2026-12-28

### Added
- `MISSING_GLYPH` (21st diagnostic code) scanning bundled fonts across all 9 diagram kinds, `meta`, `legend`, and edge labels, plus a 75-character empirically verified math/Greek glyph reference in `skills/specdraw/references/ir-quickref.md`.
- Optional `legend` bar support on `FlowchartDiagram` (reusing `arch` legend rendering) and enhanced `HIGH_EDGE_CROSSINGS` corridor/layer-anchor remediation hints.
- Zero-dependency `TextEngine::shape_balanced` eliminating CJK/Latin widow lines while preserving explicit `\n` line breaks.

### Fixed
- Release workflow `.vsix` build extraction of `specdraw-cli-x86_64-unknown-linux-gnu.tar.gz`.
- Symmetric long-title group expansion and bounded iterative sibling-subgraph / foreign-node separation across `flowchart` and `layered` (`class`, `er`, `state`, `c4`).
- `Start`/`End` pill corner-radius cap (`min(h * 0.5, 28.0)`), semicircular chord + `End` inner-border text insets, `ceil_to_grid` auto-sizing, and `flowchart` subtitle `TEXT_OVERFLOW` detection.
- Tight 6px obstacle-hugging placement with 10px peer-polyline halo for short horizontal edge pill labels.

## [0.10.0] - 2026-12-27

### Added
- **33 Built-In Pure-SVG Tech-Stack Icons (`icon`)** across 7 categories for `arch`, `flowchart`, and `c4` with `Did you mean` validation and live Studio picker.
- **Native Editable Vector `.pptx` Export (`--formats pptx`)**: pure-Rust ECMA-376 DrawingML exporter behind feature gate `export-pptx` (zero rasterization, editable in PowerPoint / Keynote / WPS).
- **27-Fixture Stress Corpus (`fixtures/stress/`)** across all 9 diagram kinds (`0` errors / `0` warnings under `--strict`) with planar radial port ordering, crossing-minimizing Z-channels, and LR/RL perpendicular self-loops.
- **Deterministic Code/Schema Importers (`import --from auto|sql|cargo|openapi|compose|prisma`)**: SQL DDL (PostgreSQL / MySQL / SQLite → `er`), Prisma Schema (`schema.prisma` → `er`), Docker Compose (→ `arch` / `c4` with automatic icon matching), Cargo (`Cargo.toml` / `cargo metadata` → `arch` / `c4`), and OpenAPI 3.x (→ `arch` / `sequence`).
- **Semantic Architecture Diff (`specdraw diff` + MCP `specdraw_diff`)**: topology diff across all 9 diagram kinds ignoring whitespace and visual `overrides`, `--fail-on-breaking`, and three-tone (`+ NEW` / `~ MOD` / `- Removed`) pure-SVG diff diagram overlay.
- Automated `.vsix` packaging in GitHub Releases and single-runner macOS Release builds.

## [0.8.0] - 2026-12-27

### Added
- **IR Validator 2.0**: exact `line`/`column`, `field_path`, Damerau-Levenshtein `Did you mean` recovery, 6 AI semantic quality checks, compact topology `summary`, lossless safe auto-fix (`specdraw validate --fix`), `wasm_validate`, and drop-in `PostToolUse` / GitHub Actions hooks.
- Optional single-extension `.specdraw` alias alongside `.specdraw.yaml` and `.specdraw.json`.
- **Markdown Fenced-Block Pipeline (`specdraw md`)** supporting `--write`, `--check`, `--strict`, `<picture>`, and DioxusPress `ZoomableDiagram` embeds.
- **Zero-Backend VS Code / Cursor Extension (`editors/vscode/`)** powered by `specdraw_core.wasm` + `specdraw.schema.json`.
- Live WASM Playground upgrade: YAML / JSON / 8-dialect Mermaid syntax highlighting, dark mode, EN/中文 bilingual switch, YAML ↔ JSON conversion, URL hash sharing (`#v=1&z=...`), and GitHub Pages auto-deploy.
- `specdraw watch`, `specdraw completions`, `cargo-binstall` metadata, and SHA-256 verified `scripts/install.sh`.

## [0.7.0] - 2026-12-27

### Added
- Two new diagram kinds: **C4 Software Architecture (`c4`)** and **Publication-Grade Gantt Roadmaps (`gantt`)**, expanding to 9 engineering diagram kinds total.
- Cloud-native semantic shapes (`cloud`, `gateway`, `cache`, `user`) across `arch` and `flowchart` plus Mermaid v11 `@{ shape: ... }` import support.
- WASM bundle size optimization (`wasm-release` + `wasm-opt -Oz`) and `RenderTarget` on-demand rendering (`LintOnly` / `BrowserOnly` / `UsvgOnly` / `Dual`).

## [0.6.0] - 2026-12-26

### Added
- Bilingual Desktop Studio interface (**English / 简体中文**) and persistent `Settings (⌘,)` dialog (locale, chrome appearance decoupling, bundled `Maple Mono CN` / custom code font, export defaults).
- Unified inline edge visual styling (`line_style`, 12 symmetric `start_marker` / `end_marker`, `tone`, `#RRGGBB` `color`, `animated`), Mermaid `Auto-Enhance`, `specdraw convert --to arch`, `specdraw fmt`, and 200-node A\* scratch-reuse performance acceleration.
- Upgraded `dioxus-shadcn` to `0.11.0` closing upstream `dioxus-ui` feedback ledger `FB-diagram-001` through `FB-diagram-008`.

## [0.5.0] - 2026-12-25

### Added
- **SpecDraw** brand identity, installable macOS `.dmg` / Linux `.tar.gz` / Windows `.zip` desktop releases, collapsible sidebars & Zen focus mode, Recent Files, drag-and-drop file opening, 4-way port drag-to-connect, interactive edge waypoints, multi-select batch drag + 6-way align/distribute, and pure-SVG Minimap.

## [0.4.0] - 2026-12-25

### Added
- Initial public multi-platform release of Pure-Rust `specdraw-core`, `specdraw-cli` (with stdio MCP server), `specdraw-studio` (Dioxus 0.7 Desktop App with native macOS `NSPasteboardTypePNG` clipboard and `0.0%` idle CPU), zero-backend WASM Playground, and open-source AI Agent Skill across 7 diagram kinds and 5 WCAG-AA themes.

[Unreleased]: https://github.com/specdraw/specdraw/compare/v0.13.1...HEAD
[0.13.1]: https://github.com/specdraw/specdraw/compare/v0.13.0...v0.13.1
[0.13.0]: https://github.com/specdraw/specdraw/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/specdraw/specdraw/compare/v0.11.2...v0.12.0
[0.11.2]: https://github.com/specdraw/specdraw/compare/v0.11.1...v0.11.2
[0.11.1]: https://github.com/specdraw/specdraw/compare/v0.10.0...v0.11.1
[0.10.0]: https://github.com/specdraw/specdraw/compare/v0.8.0...v0.10.0
[0.8.0]: https://github.com/specdraw/specdraw/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/specdraw/specdraw/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/specdraw/specdraw/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/specdraw/specdraw/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/specdraw/specdraw/releases/tag/v0.4.0
