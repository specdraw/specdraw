---
name: specdraw
license: MIT
description: >-
  Generate publication-grade engineering diagrams (layered architecture `arch`,
  C4 software architecture `c4`, publication-grade Gantt roadmaps `gantt`,
  balanced mindmaps `mindmap`, UML sequence diagrams `sequence`, nested
  flowcharts `flowchart`, UML class diagrams `class`, ER schemas `er`, and
  finite state machines `state`) from a single declarative IR (`.specdraw.yaml`
  / `.specdraw.json`) using the Pure-Rust `specdraw` CLI or stdio MCP server,
  with deterministic 8-gate geometric self-checking, Mermaid one-way import
  (`flowchart`/`graph`, `sequenceDiagram`, `mindmap`, `classDiagram`,
  `erDiagram`, `stateDiagram-v2`, `C4Context`/`C4Container`/`C4Component`,
  `gantt`), and multi-theme SVG, PNG, vector PDF, and editable DrawingML PPTX
  export. Use whenever the user asks to draw a system architecture or C4 diagram, Gantt chart or release
  roadmap, mindmap, UML sequence/class/state diagram, ER schema, flowchart,
  workflow, dataflow, or engineering illustration.
---

# `SpecDraw` — AI-Native Declarative Engineering Diagramming

Write **semantic topology only** (`.specdraw.yaml` or `.specdraw.json`); never compute pixel coordinates by hand. Let `specdraw` (CLI or stdio MCP server) perform exact `cosmic-text` typography measurement, deterministic layout, 8px-grid A* orthogonal obstacle-avoiding routing, and 8-gate geometric self-checking.

## 0. Environment Check & Installation

Before authoring, check whether `specdraw` MCP tools are already registered or the `specdraw` CLI is installed:

```bash
command -v specdraw && specdraw --version
```

If missing, install the single zero-dependency Rust binary (no Node.js / Chromium required):

```bash
# Option A: Prebuilt binary via Homebrew Tap, cargo-binstall, or SHA-256 verified installers
brew install specdraw/tap/specdraw
# Or cargo-binstall: cargo binstall specdraw-cli
# macOS (arm64/x86_64) & Linux (x86_64/arm64) (Cloudflare R2 mirror + GitHub Releases fallback):
# curl -fsSL https://dl.specdraw.dev/install.sh | sh
# Windows (PowerShell):
# irm https://dl.specdraw.dev/install.ps1 | iex

# Option B: Compile from crates.io (Rust 1.89+)
cargo install specdraw-cli

# Option C: Direct release archives (macOS / Linux / Windows)
# https://github.com/specdraw/specdraw/releases
```

## 1. Choose the Right Diagram Kind

| User Request | `diagram.kind` | Layout Engine | Best For |
| :--- | :--- | :--- | :--- |
| System / microservice / layered stack | `arch` | 12-column horizontal swimlanes + 8px A* | Architecture overviews, module pipelines, hot-path traces |
| C4 Context / Container / Component model | `c4` | Compound `dagre` boundaries + C4 silhouettes + 8px A* | Personas, system boundaries, containers, DBs, queues & protocols |
| Topic breakdown / roadmap / knowledge map | `mindmap` | Balanced bi-directional Tidy Tree + tapered Bezier | Technical roadmaps, RFC breakdowns, mindmaps |
| API call flow / RPC / protocol handshake | `sequence` | Lifelines + activation bars + nested `alt`/`loop`/`opt` | Request lifecycles, auth flows, distributed protocols |
| Decision tree / order lifecycle / workflow | `flowchart` | Compound `dagre` nested subgraphs + 8px A* | Business workflows, retry loops, multi-domain processes |
| Domain model / traits / interfaces / classes | `class` | Compound `dagre` packages + UML markers + 8px A* | DDD models, OOP hierarchies, Rust traits & structs |
| Relational database tables & foreign keys | `er` | Compound `dagre` domains + Crow's-Foot + 8px A* | SQL schemas, PK/FK/UK columns, cardinality modeling |
| Finite state machine / lifecycle transitions | `state` | Compound `dagre` composite regions + self-loops + 8px A* | Order lifecycles, protocol states, guard/action rules |
| Project schedule / release roadmap / milestones | `gantt` | Pure-Rust calendar timeline + swimlanes + 8px A* dependencies | Release plans, milestones, progress bars & critical-path schedules |

### Practical Selection & Aspect-Ratio Rules
- **`arch` vs `flowchart`**: Use `arch` when components belong to horizontal architectural tiers (Client → Gateway → Services → Storage) and you want clean 12-column swimlane symmetry. Use `flowchart` when branching decisions (`decision`), retries, or nested execution subgraphs dominate. You can upgrade any existing IR flowchart to `arch` via `specdraw convert flow.specdraw.yaml --to arch` (or MCP `specdraw_convert`).
- **Keep canvas aspect ratio inside `0.45..=2.60`**:
  - For compact 2–3 layer `arch` diagrams, set `canvas.width: 1080` (instead of the default `1440`) so the diagram is not overly wide.
  - For tall linear `flowchart`/`class`/`er`/`state`/`c4` diagrams (`ratio < 0.45`), flip `direction: "lr"`; for very wide diagrams (`ratio > 2.60`), switch back to `direction: "tb"`.

## 2. Mandatory 3-Step Self-Healing Workflow

### Step 1 — Author Semantic IR (`.specdraw.yaml`, `.specdraw.json`, or optional `.specdraw`)
- Start from `specdraw init --kind <kind>` (or MCP `specdraw_init`) or copy the closest example in [examples/](examples/).
- Canonical source filenames are `.specdraw.yaml` (default) and `.specdraw.json`; `.specdraw` is also accepted as an optional single-extension alias (content-sniffed as YAML/JSON). Exports always use standard extensions (`.light.svg`, `.dark.svg`, `.png`, `.pdf`, `.pptx`).
- Consult [references/ir-quickref.md](references/ir-quickref.md) for exact allowed fields — **unknown fields are strictly rejected** (`deny_unknown_fields`) with exact `line`/`column`, `field_path`, and `Did you mean "..."?` suggestions.
- Wrap code symbols, crate names, or CLI flags in backticks (e.g. `` "`specdraw` + MCP" ``) to automatically render inline `JetBrains Mono`.
- For academic formulas, tensors, indices, or superscripts/subscripts across all 9 diagram kinds (SVG, PNG, PDF, and editable PPTX), use inline `^{sup}` and `_{sub}` (e.g. `L_{cos} = 1 - u_i^{T} v_i`, `R^{d×d}`, `O(N^{2})`, `H_{2}O`). Backtick code literals (`` `a_{b}` ``), plain `snake_case`, and escaped `\^{` / `\_{` stay literal. Prefer `^{T}` / `_{i}` over unsupported Unicode modifier superscripts (`ᵀ`) to prevent `MISSING_GLYPH`.
- Project defaults and lightweight architecture compliance rules can be centralized in a repository-level `specdraw.toml` (`theme.preset`, `theme.tokens`, `font_dir`, `icon_dir`, `out_dir`, `strict`, `md` settings, plus `[rules]` / `[[rules.forbid_edge]]` / `[[rules.allow_only_edges]]` / `forbid_cycles` / `require_group` / `max_fan_out` / `max_fan_in`) with strict `CLI flags > document IR > specdraw.toml > built-in defaults` precedence (override via `--config <PATH>`, `--no-config`, or `--no-strict`). Enforce rules across `.specdraw` and all 11 external code/infra/schema sources via `specdraw check-rules <INPUT...> [--rules PATH] [--json|--markdown] [--strict]` or `specdraw diff --git main...HEAD --check-rules --fail-on-rule-violations`. For specialized scripts (Traditional Chinese, Japanese, rare academic glyphs, or brand fonts), pass `--font-dir <DIR>` (or `font_dir` in `specdraw.toml`); for private team/brand vector icons, pass `--icon-dir <DIR>` (or `icon_dir` in `specdraw.toml` — sanitized pure SVG normalized to 24×24 across all 5 themes).
- For cloud-native, microservice, or AI architectures (`arch`, `flowchart`, `c4`), optionally attach built-in pure-SVG tech-stack icons via `icon` (33 crisp emblems: `rust`, `python`, `typescript`, `go`, `java`, `wasm`, `postgres`, `redis`, `mysql`, `mongodb`, `sqlite`, `s3`, `kafka`, `rabbitmq`, `grpc`, `kubernetes`, `docker`, `aws`, `gcp`, `cloudflare`, `nginx`, `envoy`, `graphql`, `api`, `auth`, `browser`, `mobile`, `terminal`, `llm`, `agent`, `vector`, `gpu`, `observability`) or any custom icon stem loaded from `--icon-dir` — validated with `Did you mean` hints and auto-adapted to all 5 themes.
- Highlight **one primary storyline** with `kind: "main"` (vivid accent); use `normal`, `dashed`, and `error` for secondary, async, or failure paths. Individual edges across all 9 diagram kinds also accept optional inline `tone`, `color` (`#RRGGBB`), `animated: true | false`, `line_style` (`solid|dashed|dotted|thick`), `start_marker`, and `end_marker` (12 symmetric markers including arrows, UML diamonds/triangles, dot, cross, and Crow's-Foot). Omit inline visual fields when semantic `kind`/`from_card`/`to_card` already expresses the target connector.
- To deterministically import existing **Mermaid**, **Terraform / OpenTofu** (`.tf`/`.tofu`/`.tf.json` → `arch` or `--to c4`, with VPC/tier grouping, cloud icons, and breaking diff alerts on deleted stateful resources or newly exposed public security-group ports), **GitHub Actions workflows** (`.github/workflows/*.yml` → zero-crossing critical-path `flowchart` or `--to arch`, with matrix/environment/conditional guards and breaking diff alerts on dropped `needs:` or `environment:` gates), **Kubernetes manifests** (multi-doc YAML/JSON/`List` → `arch` or `--to c4`), **Protobuf** (`.proto` → `class`, `--to er`, or `--to sequence`), **GraphQL SDL** (`.graphql`/`.gql` → `class`, `--to er`, or `--to sequence`), **SQL DDL** (PostgreSQL / MySQL / SQLite → `er`), **Prisma Schema** (`schema.prisma` → `er`), **Docker Compose** (`docker-compose.yml` / `compose.yaml` → `arch` or `--to c4` with auto-assigned tech-stack icons), **`Cargo.toml` / `cargo metadata`** (→ `arch` or `--to c4`), or **OpenAPI 3.x** YAML/JSON (→ `arch` or `--to sequence`), run `specdraw import <INPUT|-> [--from auto|mermaid|sql|cargo|openapi|compose|prisma|k8s|proto|graphql|terraform|gha] [--to auto|arch|c4|sequence|class|er] [--theme ...] [--enhance] [--as-arch] --strict` (or MCP `specdraw_import` with `from: "auto"`, `path`/`source`, `theme`, `enhance`, and `target_kind`). Prefer importing real Terraform/GHA/K8s/Protobuf/GraphQL/SQL/Prisma/Compose/Cargo/OpenAPI specs directly over hand-transcribing them to guarantee zero-hallucination diagrams!
- To canonicalize formatting, switch YAML ↔ JSON, or clean up stale `overrides`, run `specdraw fmt diagram.specdraw.yaml --prune-overrides --in-place` (or MCP `specdraw_format`).
- To review architectural or schema changes across commits/PRs, run `specdraw diff old.specdraw.yaml new.specdraw.yaml [--from auto|...] [--render-svg diff.svg] [--fail-on-breaking]` or `specdraw diff --git main...HEAD [--markdown|--json] [--render-svg-dir ./diff-svgs] [--fail-on-breaking]` (or MCP `specdraw_diff`) for multi-source semantic deltas, breaking-change detection, and three-tone highlighted pure-SVG diff diagrams.

### Step 2 — Validate, Verify `summary` & Safe Auto-Fix (1–2 Turns to Zero Warnings)
Run strict validation before rendering (supports multiple files in one pass reusing a single engine):

```bash
# Strict IR + AI semantic lint + 8-gate geometric validation
specdraw validate path/to/diagram.specdraw.yaml --strict

# Safe lossless auto-fix (prunes orphan overrides, deduplicates exact parallel edges,
# balances aspect ratio via direction flip / safe arch width tightening)
specdraw validate path/to/diagram.specdraw.yaml --fix --in-place --strict
```

*(Or call MCP tool `specdraw_validate` with `{ "path": "path/to/diagram.specdraw.yaml", "strict": true, "include_summary": true, "fix": false }` — passing `path` avoids copying the full YAML into tool arguments and saves context tokens.)*

Inspect the returned JSON report (`ok`, `error_count`, `warning_count`, `metrics`, `summary`, `diagnostics[]`):
1. Check `summary` (`kind`, `groups`, `node_ids`, `disconnected_node_ids`, `main_path`) against the user's requirements to guarantee zero omitted services/steps.
2. If `ok == false` (or warnings remain under `--strict`, including semantic checks `DISCONNECTED_NODE`, `DUPLICATE_EDGE`, `INCOMPLETE_DECISION`, `UNUSED_PARTICIPANT`, `PLACEHOLDER_TEXT`, `HIGH_EDGE_CROSSINGS`), apply `validate --fix` for safe structural/aspect repairs or fix every reported `code` using its `line`/`column`/`field_path`/`target_id` and `suggestion` (see remediation table in [references/ir-quickref.md](references/ir-quickref.md)), then re-validate until `ok == true` and `warning_count == 0`.

### Step 3 — Render Artifacts & Multimodal Visual Self-Check

5 built-in theme presets are available: `editorial-light` (`light`), `editorial-dark` (`dark`), `blueprint`, `academic`, and `sketch` — plus `doc`, `both` (light+dark), and `all` (all 5 presets).

```bash
# Multi-theme file export (supports batching multiple input files in one call; add `pptx` for editable PowerPoint/Keynote/WPS slides)
specdraw render path/to/diagram.specdraw.yaml \
  --out-dir ./diagrams \
  --formats svg,png,pdf,pptx \
  --themes both \
  --scale 2.0

# Progressive walkthrough export (Slide 1 full overview + Slides 2..N spotlighting `step`, hot-path, layers, or custom `--stages`)
specdraw render path/to/diagram.specdraw.yaml \
  --out-dir ./slides \
  --formats svg,pptx \
  --progressive \
  --progressive-mode auto

# Single-theme pure SVG piped straight to stdout
specdraw render path/to/diagram.specdraw.yaml --themes light --stdout > diagram.svg

# Render & verify ```specdraw fenced blocks directly inside Markdown / DioxusPress docs
specdraw md docs/ --write --embed picture       # or --embed dioxuspress
specdraw md docs/ --check --strict              # CI freshness & lint gate

# Idempotently upgrade legacy IR v0.1 diagrams to canonical IR v1.0 (preserves comments)
specdraw migrate diagrams/*.specdraw.yaml --in-place
specdraw migrate diagrams/*.specdraw.yaml --check
```

- **Multimodal Visual Self-Check (Recommended for Vision-Capable Agents)**: Call MCP `specdraw_render` with `{ "path": "path/to/diagram.specdraw.yaml", "themes": "light", "scale": 1.5, "include_png_preview": true }`. SpecDraw returns a standard MCP `image` (`image/png`) block alongside the JSON metrics so you can visually verify whitespace rhythm, label readability, and balanced proportions before handing artifacts to the user.

## 3. MCP Server Configuration

Register the single-binary `specdraw` CLI as a stdio MCP server (zero Node.js / Chromium runtime dependencies):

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

Exposed MCP tools (9 tools; all document-consuming tools accept `path` in addition to `source`/`document` to minimize context tokens):
- `specdraw_schema` — Export IR v1.0 JSON Schema (full or per `kind`)
- `specdraw_init` — Generate a zero-lint starter `.specdraw.yaml` / `.specdraw.json`
- `specdraw_import` — Auto-detect (`from: "auto"`) and convert Mermaid (8 kinds), Terraform/OpenTofu (`.tf`/`.tofu`/`.tf.json` → `arch`/`c4`), GitHub Actions workflows (`.github/workflows/*.yml` → `flowchart`/`arch`), Kubernetes manifests (→ `arch`/`c4`), Protobuf (→ `class`/`er`/`sequence`), GraphQL SDL (→ `class`/`er`/`sequence`), Docker Compose (→ `arch`/`c4` with auto tech-stack icons), Prisma Schema (→ `er`), SQL DDL (→ `er`), Cargo (`Cargo.toml`/`cargo metadata` → `arch`/`c4`), or OpenAPI 3.x (→ `arch`/`sequence`) from `path` or `source` with optional `theme`, `enhance`, and `target_kind`
- `specdraw_convert` — Upgrade canonical Flowchart IR into 12-column layered `arch` IR
- `specdraw_format` — Canonicalize YAML ↔ JSON and optionally `prune_overrides: true`
- `specdraw_validate` — Run IR + AI semantic lint + layout + A* routing + all geometric lint gates (supports `strict: true`, `include_summary: true`, and safe `fix: true`)
- `specdraw_check_rules` — Evaluate declarative `specdraw.toml` / inline `rules_toml` topology assertions (`forbid_edge`, `allow_only_edges`, `forbid_cycles`, `require_group`, `max_fan_out`, `max_fan_in`) across `.specdraw` IR and all 11 external code/schema/infra sources
- `specdraw_diff` — Compare two IR documents or external specs (`from: "auto"|...`), detect breaking structural changes, and optionally return a three-tone highlighted pure-SVG diff diagram
- `specdraw_render` — Render SVG / PNG / PDF / editable PPTX artifacts (including `progressive: true` multi-slide PPTX & stepped SVGs with optional `stages`) and optional `include_png_preview: true` for visual self-check

### Automatic Post-Write Enforcement Hooks & CI
To prevent any AI agent or contributor from skipping validation, install the ready-to-use templates in [hooks/](hooks/):
- **Agent `PostToolUse` Hook** (Claude Code / Antigravity / Cursor): copy [hooks/claude-code-settings.json](hooks/claude-code-settings.json) and [hooks/post-write-validate.sh](hooks/post-write-validate.sh) — automatically runs `specdraw validate --strict` on every written `.specdraw.yaml`/`.specdraw.json`/`.specdraw` file and feeds structured JSON diagnostics back to the agent on failure.
- **GitHub Actions CI Gate**: reuse the standalone Marketplace actions (`specdraw/setup-specdraw@v1`, `specdraw/md-check-action@v1`, `specdraw/pr-diff-action@v1`) or the built-in composite actions (`specdraw/specdraw/.github/actions/{setup-specdraw,md-check,pr-diff}@main`), or copy [hooks/github-actions-validate.yml](hooks/github-actions-validate.yml) into `.github/workflows/`.

## 4. Common Anti-Patterns to Avoid

- **Hallucinating unsupported keys** (e.g. `src`/`dst`, `style`, `x`/`y` on semantic nodes): Every struct uses `deny_unknown_fields`. Always use `from`/`to`, `tone`/`color`/`animated`/`line_style`/`start_marker`/`end_marker`, `kind`, and check `specdraw schema --kind <kind>` when unsure.
- **Marking every edge `kind: "main"`**: When everything is highlighted, nothing stands out. Reserve `main` for the primary happy path.
- **Stuffing prose into edge labels**: Keep edge labels terse (`<= 22` chars or concise verb phrases) so pill badges stay crisp and collision-free.
- **Omitting `corridor` on long skip/retry edges**: For edges jumping across 2+ layers or back to an earlier stage, hint `corridor: "left"` or `corridor: "right"` for clean outer routing.
- **Forgetting `meta.forbidden` neutrality**: When documenting cross-platform projects, avoid host-specific names (e.g., `M2 Max`) or placeholder captions (`示意图`).
- **Touching `overrides` during semantic edits**: Leave user-owned `overrides` untouched when updating `diagram`; the engine preserves matching IDs and only warns (`ORPHAN_OVERRIDE`) on deleted IDs (clean them with `specdraw fmt --prune-overrides`).
