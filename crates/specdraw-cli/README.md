# `specdraw-cli` (`specdraw`)

Single-binary headless CLI and stdio **MCP Server** for **[SpecDraw](https://github.com/specdraw/specdraw)** — the Pure-Rust AI-native declarative engineering diagram engine.

Zero Node.js, zero Chromium, zero external process dependencies. Ships with bundled SIL OFL 1.1 Latin/CJK/Mono fonts so rendered **SVG, 2× PNG, vector PDF, and native editable DrawingML PPTX** diagrams stay pixel-consistent across macOS, Linux, and Windows.

## Installation

```bash
# Homebrew Tap (macOS / Linux CLI + completions; add `--cask` on macOS for SpecDraw.app)
brew install specdraw/tap/specdraw

# Prebuilt binary via cargo-binstall (no Rust compilation wait)
cargo binstall specdraw-cli

# Or one-liner shell installer (macOS arm64/x86_64 & Linux x86_64/arm64, Cloudflare R2 fast mirror + GitHub Releases fallback, SHA-256 verified)
curl -fsSL https://dl.specdraw.dev/install.sh | sh

# Or Windows PowerShell installer (x86_64, SHA-256 verified)
irm https://dl.specdraw.dev/install.ps1 | iex

# Or compile from crates.io (Rust 1.89+)
cargo install specdraw-cli
```

Prebuilt single-binary archives for macOS, Linux, and Windows are also published on [GitHub Releases](https://github.com/specdraw/specdraw/releases).

## CLI Usage

```bash
# 1. Generate a zero-lint starter template (arch | c4 | gantt | mindmap | sequence | flowchart | class | er | state)
specdraw init --kind arch --slug order-platform --out order.specdraw.yaml

# 2. Import Mermaid, Terraform/OpenTofu, GitHub Actions, Kubernetes, Protobuf, GraphQL, Docker Compose, Prisma, SQL DDL, Cargo, or OpenAPI (`--from auto` by default)
specdraw import flow.mmd --enhance --out flow.specdraw.yaml --strict
specdraw import infra/main.tf --out infra.specdraw.yaml --strict
specdraw import .github/workflows/ci.yml --out ci.specdraw.yaml --strict
specdraw import k8s-platform.yaml --out k8s.specdraw.yaml --strict
specdraw import orders.proto --to class --out orders.specdraw.yaml --strict
specdraw import commerce.graphql --to er --out gql.specdraw.yaml --strict
specdraw import compose.yaml --out stack.specdraw.yaml --strict
specdraw import schema.prisma --out prisma-er.specdraw.yaml --strict
specdraw import schema.sql --out er.specdraw.yaml --strict
cargo metadata --format-version 1 | specdraw import - --to c4 --out workspace.specdraw.yaml --strict
specdraw import openapi.yaml --to sequence --out api-seq.specdraw.yaml --strict

# 3. Upgrade an existing IR flowchart into a 12-column layered architecture diagram
specdraw convert flow.specdraw.yaml --to arch --out arch.specdraw.yaml --strict

# 4. Canonicalize YAML/JSON formatting and prune orphan overrides in place
specdraw fmt order.specdraw.yaml --prune-overrides --in-place

# 4b. Idempotently upgrade legacy IR v0.1 files to canonical IR v1.0 (preserving YAML comments)
specdraw migrate diagrams/*.specdraw.yaml --in-place
specdraw migrate diagrams/*.specdraw.yaml --check

# 5. Batch-validate one or more files (IR + AI semantic lint + 8 geometric gates + topology summary) and optionally apply safe auto-fixes
specdraw validate order.specdraw.yaml flow.specdraw.yaml --strict
specdraw validate order.specdraw.yaml --fix --in-place --strict

# 6. Compute semantic architecture diff & optional three-tone highlighted SVG (supports --from, --git <range>, and --check-rules)
specdraw diff before.specdraw.yaml after.specdraw.yaml --render-svg diff.svg --fail-on-breaking
specdraw diff --git main...HEAD --markdown --render-svg-dir ./diff-svgs --fail-on-breaking --check-rules --fail-on-rule-violations

# 6b. Enforce declarative architecture compliance rules from specdraw.toml across IR or any of the 11 supported code/schema/IaC sources
specdraw check-rules order.specdraw.yaml infra/main.tf --json

# 7. Render SVG, 2x PNG (--scale 0.25..=8.0), vector PDF, editable PPTX, and multi-slide progressive decks (--progressive), or pipe single SVG via --stdout
#    (Pass --font-dir DIR for custom fonts, --icon-dir DIR for sanitized team SVG icons, or rely on repo-level specdraw.toml defaults)
specdraw render order.specdraw.yaml --out-dir ./exports --formats svg,png,pdf,pptx --themes both
specdraw render order.specdraw.yaml --out-dir ./deck --formats pptx,svg --progressive --themes light
specdraw render order.specdraw.yaml --font-dir ./fonts --icon-dir ./icons --stdout > order.svg

# 8. Render & CI-check ```specdraw fenced blocks inside Markdown / DioxusPress docs
specdraw md docs/ README.md --write --strict
specdraw md docs/ README.md --embed dioxuspress --write --strict
specdraw md docs/ README.md --check

# 9. Watch files for instant debounced re-renders on save (reuses one bundled engine)
specdraw watch order.specdraw.yaml --out-dir ./exports --formats svg --themes both

# 10. Export Draft 2020-12 JSON Schema for the canonical IR v1.0 contract
specdraw schema --kind flowchart

# 11. Generate shell completions (bash | zsh | fish | powershell)
specdraw completions zsh > ~/.zsh/completions/_specdraw
```

## AI Agent Stdio MCP Server

Register `specdraw` as a zero-dependency stdio MCP server (compatible with Claude Code, Cursor, Antigravity, Codex):

```json
{
  "mcpServers": {
    "specdraw": {
      "command": "specdraw",
      "args": ["mcp"]
    }
  }
}
```

Exposed MCP tools (9 tools, supporting token-saving local `path` inputs in addition to inline `source`):
- `specdraw_schema` — export canonical IR v1.0 JSON Schema (full document or per diagram kind)
- `specdraw_init` — generate a valid zero-lint starter `.specdraw.yaml` / `.specdraw.json`
- `specdraw_import` — auto-detect and convert Mermaid, Terraform/OpenTofu (→ `arch`/`c4`), GitHub Actions Workflows (→ `flowchart`), Kubernetes manifests (→ `arch`/`c4`), Protobuf (→ `class`/`er`/`sequence`), GraphQL SDL (→ `class`/`er`/`sequence`), Docker Compose (→ `arch`/`c4` with auto icons), Prisma Schema (→ `er`), SQL DDL (→ `er`), `Cargo.toml`/`cargo metadata` (→ `arch`/`c4`), or OpenAPI 3.x YAML/JSON (→ `arch`/`sequence`) from `source` or `path` with optional `enhance`, `theme`, `target_kind`, and automatic 8-gate lint
- `specdraw_validate` — validate IR (inline `source`, `path`, or `document`) through syntax `line`/`column`/`Did you mean` checks, 6 AI semantic rules, layout, A\* routing, and 8 geometric lint gates with `strict`, `include_summary`, and deterministic `fix` options
- `specdraw_render` — render SVG / 2× PNG / vector PDF / editable PPTX artifacts (including `--progressive` multi-slide PPTX & stepped SVG mode) across themes, with optional `include_png_preview: true` returning a Base64 PNG `image` block for multimodal visual self-inspection
- `specdraw_convert` — deterministically upgrade an existing `flowchart` IR into a 12-column layered `arch` diagram
- `specdraw_format` — canonicalize YAML/JSON IR formatting and optionally `prune_overrides`
- `specdraw_diff` — compare two IR documents or external specs (`--from`), detect structural/IaC/CI/contract breaking changes, and optionally return a three-tone highlighted pure-SVG diff diagram
- `specdraw_check_rules` — evaluate declarative architecture compliance rules (`forbid_edge`, `allow_only_edges`, `forbid_cycles`, `require_group`, `max_fan_out`, `max_fan_in`) against IR or any of the 11 supported external code/schema/IaC/CI formats

Pair with the open-source Agent Skill at [github.com/specdraw/specdraw/tree/main/skills/specdraw](https://github.com/specdraw/specdraw/tree/main/skills/specdraw).

- Official MCP Registry: `mcp-name: io.github.specdraw/specdraw`
- Homepage & WASM Playground: [specdraw.dev](https://specdraw.dev)

## License

Released under the [MIT License](LICENSE). Bundled fonts (`Inter`, `JetBrains Mono`, `Noto Sans SC` subset) are distributed under SIL OFL 1.1 (see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)).
