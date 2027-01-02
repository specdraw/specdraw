# Zero-Backend Ecosystem Integrations (`CodeCard` · `DataOmni` · `DioxusPress`)

SpecDraw's single-binary CLI, deterministic stdin/stdout pipes, pure-SVG output (`0` `<foreignObject>`), and strict JSON diagnostics compose cleanly with sibling local-first developer tools — **zero shared backend, zero cloud accounts, and zero Node.js/Chromium daemons**.

This guide documents three end-to-end production workflows empirically verified with `specdraw 1.0.1`, `codecard 1.0.1`, `dataomni 1.4.3`, and DioxusPress conventions.

---

## Verified End-to-End Matrix

| Workflow | Toolchain Versions | Verified Artifact / Check | Lint / Geometry | `<foreignObject>` |
| :--- | :--- | :--- | :---: | :---: |
| **1a. Dual-Engine `.pptx` Injection** | `specdraw 1.0.1` + `codecard 1.0.1` | 2-slide 16:9 deck (`{{diagram:specdraw-engine}}` + `{{code:lib}}`, `3/3` slots injected, `0` unmatched) | `0 err / 0 warn` | `0` |
| **1b. Split-Screen Explainer Video** | `specdraw 1.0.1` + `codecard 1.0.1` + `ffmpeg` | `1920×1080` `split-h` MP4 (`125 KB`, dark architecture left + VP9 Alpha Magic Move code right) | `0 err / 0 warn` | `0` |
| **2a. PostgreSQL Multi-Schema DDL → ER** | `dataomni 1.4.3` + `specdraw 1.0.1` | `fixtures/sql/postgres-saas.sql` piped via stdin → 5 tables (`auth`/`billing`), 4 Crow's-Foot edges (`M:N` auto-detected), `AR 1.13` | `0 err / 0 warn / 0 crossings` | `0` |
| **2b. SQLite Native `.schema` → ER** | `dataomni 1.4.3` + `specdraw 1.0.1` | `sqlite_master` DDL piped via stdin → 3 tables, 2 Crow's-Foot edges, `AR 0.95` | `0 err / 0 warn / 0 crossings` | `0` |
| **3. DioxusPress Volume Publishing** | `specdraw 1.0.1` (`md --embed dioxuspress`) | Co-located `arch.light.svg` (`25 KB`) + `arch.dark.svg` (`25 KB`) + `ZoomableDiagram` Markdown + `--check` drift gate (`AR 2.22`) | `0 err / 0 warn / 0 crossings` | `0` |

---

## 1. `SpecDraw` × `CodeCard` — Technical Presentations, Dual-Engine `.pptx` & Explainer Videos

Pair **SpecDraw** (system topology, C4, ER, sequence, flowcharts) with **[CodeCard](https://github.com/specdraw/codecard)** (verbatim syntax-highlighted code cards, algorithm traces, and Alpha-channel Magic Move animations) so architecture slides and code slides share one deterministic CI pipeline.

### 1a. Dual-Engine `.pptx` Template Injection (`{{diagram:<slug>}}` + `{{code:<slug>}}`)

Place text tokens `{{diagram:<slug>}}` (or `{{specdraw:<slug>}}`) and `{{code:<slug>}}` inside any existing Keynote / PowerPoint `.pptx` master template, then fill both engines in one atomic command:

```bash
# 1. Verify the SpecDraw architecture diagram (0 errors, 0 warnings)
specdraw validate fixtures/arch-engine.specdraw.yaml --strict --json

# 2. Extract verbatim repo code (never retype snippets by hand) and verify 24 gates
codecard from-file crates/specdraw-core/src/lib.rs \
  --lines 18..=28 \
  --focus "engine.render(&doc)?" \
  --preset ppt-16x9 \
  --theme tokyo-night \
  -o engine-render.codecard.yaml

codecard validate engine-render.codecard.yaml \
  --strict --verify-render --source-root . --json

# 3. Discover exact placeholder coordinates & 300 DPI pixel budgets inside the master deck
codecard pptx scan template.pptx --json

# 4. Inject SpecDraw diagrams + CodeCards in one atomic pass (300 DPI transparent PNGs)
codecard pptx inject template.pptx engine-render.codecard.yaml \
  --specdraw specdraw-engine=fixtures/arch-engine.specdraw.yaml \
  --specdraw-theme light \
  --scale 3.0 \
  -o deck-filled.pptx --json

# 5. Confirm zero unresolved placeholders remain (`placeholder_count: 0`)
codecard pptx scan deck-filled.pptx --json
```

**When to choose `specdraw render --progressive` vs `codecard pptx inject`**:
- Use **`specdraw render arch.specdraw.yaml --progressive --formats pptx --out-dir ./slides`** when you want **native editable DrawingML vector shapes** stepped across multiple slides (`slide1.xml`..`slideN.xml`, zero layout jump, editable directly inside PowerPoint / Keynote / WPS) with no external master template.
- Use **`codecard pptx inject`** when you must preserve an existing corporate/conference `.pptx` master deck and inject both `{{diagram:...}}` and `{{code:...}}` slots into exact template boxes.

### 1b. Side-by-Side Architecture + Magic Move Code Explainer Video

Render a transparent VP9 Alpha code animation with `codecard video render`, then composite it directly beside any `.specdraw.yaml` architecture diagram (CodeCard invokes `specdraw` under the hood and matches the dark canvas):

```bash
# 1. Scaffold or extract a multi-step code walkthrough (`sequence` IR)
codecard init sequence --slug render-walkthrough --preset video-16x9 --theme tokyo-night \
  -o walkthrough.codecard.yaml
codecard validate walkthrough.codecard.yaml --strict --verify-render --json

# 2. Render 1080p transparent VP9 Alpha overlay (collapses static hold frames)
codecard video render walkthrough.codecard.yaml \
  --format webm-alpha --fps 24 \
  -o walkthrough.webm --strict --json

# 3. Composite 50/50 horizontal split-screen (Left: dark SpecDraw arch | Right: Magic Move code)
codecard video composite \
  --base fixtures/arch-engine.specdraw.yaml \
  --overlay walkthrough.webm \
  --layout split-h \
  --specdraw-theme dark \
  -o specdraw-codecard-split.mp4 --json
```

*Empirical baseline (`specdraw 1.0.1` + `codecard 1.0.1`)*: `walkthrough.webm` rendered `156` frames (`18` unique frames / `138` collapsed hold frames, `375 KB`) in `3.10 s`; `split-h` composited a `1920×1080` H.264 MP4 (`125 KB`) in `10.33 s` with crisp CJK/Latin typography and zero clipping.

### 1c. Dual-Fence Living Documentation CI

Author both ```` ```specdraw ```` and ```` ```codecard ```` fences in the same Markdown repository and enforce zero staleness in CI:

```bash
# Local refresh
specdraw md docs/ --write --strict
codecard md docs/ --write --dual-theme

# Read-only CI freshness gate
specdraw md docs/ --check --strict
codecard md docs/ --check --strict
```

---

## 2. `DataOmni` → `SpecDraw` — Read-Only Database Schema to Zero-Crossing ER & PR Breaking Diff

**[DataOmni](https://dataomni.dev)** provides a strictly read-only headless CLI (`dataomni`) that reuses OS-keychain connections and SSH tunnels while keeping production connections physically invisible (`production` never appears in `dataomni connections`). Piping exported schema DDL straight into `specdraw import - --from sql --strict` turns live non-production schemas into zero-crossing Crow's-Foot ER diagrams, semantic diffs, and compliance checks.

### 2a. Discover Open Non-Production Connections & Inspect Schema

```bash
# 1. List only non-production connections explicitly opted into Read-only CLI access
dataomni connections

# 2. Export a whole-database Markdown data dictionary (tables, columns, PKs, FKs)
dataomni dictionary staging-db > docs/data-dictionary.md

# 3. Inspect tables & views (compact JSON with top-level `"schema": 1`)
dataomni schema staging-db
```

### 2b. Export Native DDL → `specdraw import - --from sql --strict`

- **MySQL / MariaDB / SQLite / Oracle** (`dataomni ddl` returns native `SHOW CREATE TABLE` / `sqlite_master` / `DBMS_METADATA` definitions):

```bash
# Loop non-production tables from `dataomni ddl` (or dump a read-only SQLite snapshot via `dataomni backup`)
# and pipe DDL directly into SpecDraw's zero-dependency SQL -> ER importer:
sqlite3 ./staging-backup.sqlite ".schema" \
  | specdraw import - --from sql --slug staging-er --strict --out staging-er.specdraw.yaml

# Render dual-theme SVG, 2x PNG, and editable DrawingML PPTX
specdraw render staging-er.specdraw.yaml \
  --out-dir ./exports \
  --formats svg,png,pptx \
  --themes both --json
```

- **PostgreSQL** (`dataomni ddl` returns native DDL for views; for tables, inspect via `dataomni schema <conn> <table>` or export a schema-only dump from a read-only `dataomni backup` / `pg_dump --schema-only`):

```bash
# Pipe PostgreSQL DDL (multi-schema, ALTER TABLE FKs, UNIQUE indexes, COMMENT ON) via stdin
pg_dump --schema-only --no-owner "$STAGING_RO_URL" \
  | specdraw import - --from sql --slug saas-er --strict --out saas-er.specdraw.yaml

# Reproducible repo verification with our golden PostgreSQL fixture:
cat fixtures/sql/postgres-saas.sql \
  | specdraw import - --from sql --slug saas-er --strict --out saas-er.specdraw.yaml
```

*Empirical baseline (`fixtures/sql/postgres-saas.sql`)*: `5` tables grouped across `schema: auth` and `schema: billing`, automatic `M:N` join-table detection (`auth.memberships`), Crow's-Foot `1:0..1` and `1:0..*` cardinalities inferred from `CREATE UNIQUE INDEX` + `FOREIGN KEY`, **`0` errors, `0` warnings, `0` crossings, `AR 1.13`, `0` `<foreignObject>`**.

### 2c. Schema Drift Diff & Architecture Compliance Gate

Combine DataOmni's live cross-environment diff with SpecDraw's visual 3-tone ER diff and `specdraw check-rules` compliance gate:

```bash
# 1. Compare two non-production environments read-only in DataOmni
dataomni diff staging-db dev-db --format markdown

# 2. Generate a 3-tone visual PR diff SVG (green=added, amber=modified, red=removed)
#    and fail CI on dropped columns/tables (`--fail-on-breaking`)
specdraw diff prev-schema.sql next-schema.sql \
  --from sql \
  --render-svg er-diff.svg \
  --fail-on-breaking --json

# 3. Enforce schema topology rules (e.g., no FK cycles, cap table fan-in/fan-out) via specdraw.toml
specdraw check-rules next-schema.sql --from sql --format markdown
```

> **Security & SSH Hygiene**: Never run bare `dataomni` (launches desktop GUI) inside scripts, never commit private credentials or internal production schemas into public repositories, and prefer `dataomni mcp` or `dataomni dictionary` over tight per-table loops when `"ssh_tunnel": true`.

---

## 3. `DioxusPress` — Zero-Backend Dual-Theme Documentation Volumes (`specdraw md --embed dioxuspress`)

**[DioxusPress](https://dioxuspress.dev)** natively upgrades any Markdown image whose filename ends in `.light.svg` into an interactive `ZoomableDiagram` component that automatically swaps to the sibling `.dark.svg` in dark mode and renders the Markdown image title as `<figcaption>`.

### 3a. Authoring a Co-Located Volume Diagram

Inside a DioxusPress volume (`docs/<volume>/index.md`), author a ```` ```specdraw ```` fenced block in `IR v1.0`:

````markdown
```specdraw slug="arch" theme="both"
version: "1.0"
meta:
  slug: "arch"
  title: "Async Service Pipeline"
  subtitle: "Ingress -> Worker Pool -> Storage"
canvas:
  width: 1200
diagram:
  kind: "arch"
  layers:
    - id: "edge"
      name: "Edge"
      tone: "blue"
      nodes:
        - { id: "gw", title: "API Gateway", subtitle: "TLS + Rate Limit", icon: "envoy", col: 0.5, span: 5.0, featured: true }
        - { id: "auth", title: "Auth Verifier", subtitle: "JWT / RBAC", icon: "auth", col: 6.5, span: 5.0 }
    - id: "core"
      name: "Runtime"
      tone: "teal"
      nodes:
        - { id: "worker", title: "Tokio Worker Pool", subtitle: "Bounded mpsc + Backpressure", icon: "rust", col: 2.0, span: 8.0, featured: true }
    - id: "data"
      name: "Storage"
      tone: "purple"
      nodes:
        - { id: "pg", title: "PostgreSQL 16", subtitle: "Primary Store", shape: "database", icon: "postgres", col: 1.0, span: 4.5 }
        - { id: "redis", title: "Redis Cache", subtitle: "Hot Keys", shape: "cache", icon: "redis", col: 6.5, span: 4.5 }
  edges:
    - { from: "gw", to: "auth", label: "Verify" }
    - { from: "gw", to: "worker", label: "Dispatch", kind: "main" }
    - { from: "worker", to: "pg", label: "SQL", kind: "main" }
    - { from: "worker", to: "redis", label: "Cache" }
```
````

### 3b. Incremental Render, Idempotency & CI Drift Rejection

```bash
# 1. Generate co-located arch.light.svg + arch.dark.svg and inject DioxusPress ZoomableDiagram Markdown
specdraw md docs/my-volume/index.md \
  --out-dir docs/my-volume \
  --embed dioxuspress \
  --write --strict --json

# Generated managed span immediately below the fence:
# <!-- specdraw:begin slug="arch" hash="a4277e1a276082e9" -->
# ![Async Service Pipeline: Ingress -> Worker Pool -> Storage](./arch.light.svg "Async Service Pipeline")
# <!-- specdraw:end -->

# 2. Re-running `--write` without IR changes is a no-op (`status: "up_to_date"`, `markdown_updated: false`)
specdraw md docs/my-volume/index.md --out-dir docs/my-volume --embed dioxuspress --write --strict --json

# 3. CI freshness gate: exits non-zero with `status: "stale"` and `embed_stale: true`
#    if a contributor edits the fenced IR without refreshing the SVGs
specdraw md docs/my-volume/index.md --out-dir docs/my-volume --embed dioxuspress --check --strict --json
```

**Real self-healing diagnostics observed during verification**:
- Specifying a typo icon (`icon: "lock"`) immediately fails `--strict` with `IR_SYNTAX_ERROR` and `suggestion: "Did you mean \"auth\"?"`.
- Leaving a 3-layer diagram at default `1440px` width triggers `ASPECT_RATIO_OUT_OF_RANGE` (`1440×540` = `2.67` > `2.60`); setting `canvas: { width: 1200 }` brings it to `2.22` (`0` errors, `0` warnings, `0` crossings, `25 KB` per pure SVG).

For complete fence attributes (`slug`, `theme`, `out_dir`, `embed`, `skip`) and the `.github/actions/md-check` GitHub Action recipe, see [docs/markdown-and-dioxuspress.md](markdown-and-dioxuspress.md).
