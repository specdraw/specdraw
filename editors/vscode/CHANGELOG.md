# Changelog — SpecDraw for VS Code & Cursor

All notable changes to the `specdraw` VS Code / Cursor extension are documented in this file.

## [Unreleased]

## [1.2.0] - 2027-01-02

### Added
- Upgraded bundled `specdraw_core.wasm` and `specdraw.schema.json` to `1.2.0` (built on the frozen `IR v1.0` contract with 100% backward compatibility for `0.1` documents):
  - **11-Source Zero-Backend Importer (`specdraw.importSource`)**: Added deterministic **Terraform / OpenTofu** (`.tf` / `.tf.json` → `arch` / `c4`) and **GitHub Actions Workflows** (`.github/workflows/*.yml` → `flowchart`) importers alongside Mermaid, Kubernetes, Protobuf, GraphQL, Docker Compose, Prisma, SQL DDL, Cargo, and OpenAPI.
  - **Infrastructure & CI/CD Breaking Diffs (`specdraw.diffWithGitHead` / `specdraw.diffWithFile`)**: Added `.tf` / `.tofu` editor title diff button and contract-level breaking-change detection for deleted stateful cloud resources, newly exposed `0.0.0.0/0` / `::/0` firewall ports, removed `prevent_destroy` guards, and removed GitHub Actions triggers, `needs:` checks, or `environment:` approvals.
  - **Visual Diff CJK Pill Parity**: Exact `cosmic-text` glyph shaping and multi-script `<tspan>` truncation for CJK/wide-glyph removed labels in rendered diff SVGs.

### Changed
- Updated extension icon to the unified `Midnight Blueprint S` brand mark.

## [0.14.0] - 2026-12-29

### Added
- Upgraded bundled `specdraw_core.wasm` and `specdraw.schema.json` to `0.14.0`:
  - **9-Source Zero-Backend Importer (`specdraw.importSource`)**: Added deterministic **Kubernetes manifest** (`.yaml`/`.yml` → `arch` / `c4`), **Protobuf** (`.proto` → `class` / `er` / `sequence`), and **GraphQL SDL** (`.graphql`/`.gql` → `class` / `er` / `sequence`) importers alongside Mermaid, SQL DDL, Prisma, Docker Compose, Cargo, and OpenAPI.
  - **Contract-Level Breaking Diffs (`specdraw.diffWithGitHead` / `specdraw.diffWithFile`)**: Detects removed OpenAPI endpoints, removed/changed K8s service ports, removed Protobuf RPCs/tags, and breaking GraphQL schema changes automatically.
  - **Improved Outer-Corridor Routing**: Automatic outer-corridor placement for multi-rank flowchart skip edges and zero-crossing axis-selective corridor routing.

## [0.13.1] - 2026-12-29

### Changed
- Updated homepage & documentation links to `https://specdraw.dev` and `https://specdraw.dev/playground/`.
- Switched Visual Studio Marketplace CI publishing to GitHub OIDC Trusted Publishing (`--oidc`) alongside automated Open VSX (`specdraw/specdraw`) releases.

## [0.13.0] - 2026-12-28

### Added
- **Zero-Backend Visual Architecture Diff (`wasm_diff`)**:
  - `SpecDraw: Visual Diff with Git HEAD` (`specdraw.diffWithGitHead`) — reads committed `HEAD` directly from Git and renders a three-tone highlighted pure-SVG diff (`#16A34A` added, `#D97706` modified, `#DC2626` removed) with breaking-change badges and clickable jump-to-source items inside the side WebView (supports `.specdraw.{yaml,json}` as well as auto-imported `.sql`, `.prisma`, Docker Compose, `Cargo.toml`, `openapi.yaml`, and `.mmd`).
  - `SpecDraw: Visual Diff with Another File...` (`specdraw.diffWithFile`) — select any baseline file to visually compare against the active editor with live theme switching and SVG / 2× PNG export.
- Automated Marketplace (`VSCE_PAT`) & Open VSX (`OVSX_PAT`) release publishing workflow support.

## [0.12.0] - 2026-12-28

### Added
- Updated bundled `specdraw_core.wasm` and `specdraw.schema.json` to `0.12.0`:
  - Zero-dependency inline superscript & subscript typography (`^{sup}` / `_{sub}`) across all 9 diagram kinds with pure SVG `<tspan>` baselines (zero `<foreignObject>`).
  - Congestion-aware orthogonal bus / trunk routing for high-fan-out and narrow-channel hubs.
  - Eliminated off-grid port-stub micro-jogs (`to_side` routing penalty) and widened `flowchart` subgraph header channel clearance.

## [0.11.2] - 2026-12-28

### Added
- MIT `LICENSE` and SIL OFL 1.1 `THIRD_PARTY_NOTICES.md` bundled directly in `.vsix` packages (eliminating `vsce` missing-license warning).
- Marketplace / Open VSX manifest metadata (`homepage`, `bugs`, `galleryBanner`, `qna`).
- Zero-backend commands powered by `specdraw_core.wasm`:
  - `SpecDraw: Convert Format (YAML <-> JSON)` (`specdraw.convertFormat`)
  - `SpecDraw: Import Source to SpecDraw IR` (`specdraw.importSource` — Mermaid, SQL DDL, Prisma, Docker Compose, Cargo, OpenAPI)
  - `SpecDraw: Export Active Diagram as PNG (2x)` (`specdraw.exportPng`, font-consistent 2× rasterization in strict-CSP WebView)

## [0.11.1] - 2026-12-28

### Added
- Automated `.vsix` artifact publishing in GitHub Releases (`specdraw-0.11.1.vsix`) with 128px extension icon.
- Bundled `specdraw_core.wasm` updated with `MISSING_GLYPH` lint, `flowchart.legend`, improved subgraph separation, pill caption sizing, and balanced CJK wrapping.

## [0.8.0] - 2026-12-27

### Added
- Initial zero-backend Pure-Rust WASM extension supporting `*.specdraw.yaml`, `*.specdraw.yml`, `*.specdraw.json`, `*.specdraw`, and Markdown ```` ```specdraw ```` fenced blocks.
- Draft 2020-12 JSON Schema completions, TextMate YAML syntax injection for Markdown fences, live line/column diagnostics with `Did you mean` hints, and strict-CSP dual-theme side WebView preview with pan/zoom, click-node-to-source navigation, and SVG export.
