# `specdraw` IR v1.0 Concise Field & Diagnostics Reference

All documents share the same top-level envelope in `.specdraw.yaml` or `.specdraw.json` (lossless dual encoding, `deny_unknown_fields` enforced). Canonical version is `"1.0"` (legacy `"0.1"` remains 100% zero-warning compatible throughout `1.x`, and `specdraw migrate --in-place` upgrades `"0.1"` → `"1.0"` idempotently).

## 1. Envelope & Shared Enums

```yaml
version: "1.0"              # required, canonical "1.0" (legacy "0.1" accepted in 1.x)
meta:
  slug: "my-diagram"        # optional, default "diagram"
  title: "`svc` 架构图"     # required (inline `backticks` -> JetBrains Mono)
  subtitle: "一句话副标题"   # optional
  domain: "订单系统"         # optional
  stack: "Rust"             # optional
  caption: null             # optional explicit caption
  alt: null                 # optional explicit SVG <desc>
  forbidden: []             # optional banned substrings
theme:
  preset: "editorial-light" # "editorial-light" | "editorial-dark" | "blueprint" | "academic" | "sketch"
  palette: "default"        # optional
  tokens: {}                # optional whitelist: bg, surface, border, ink, muted, accent
canvas:
  width: null               # optional u32 (120..=32000; arch defaults to 1440; others auto)
  height: null              # optional u32 (120..=32000; auto)
  padding: 36               # optional u32 (0..=512; default 36)
diagram:
  kind: "arch"              # "arch" | "c4" | "gantt" | "mindmap" | "sequence" | "flowchart" | "class" | "er" | "state"
overrides: {}               # optional desktop interactive tweaks (coords within ±32000, width <= 8000)
```

- **`Tone`**: `blue | green | purple | amber | red | teal | slate | neutral`
- **`EdgeKind`**: `main | normal | dashed | error` (default `normal`)
- **`EdgeLineStyle`**: `solid | dashed | dotted | thick`
- **`EdgeMarker`**: `none | arrow | open_arrow | hollow_triangle | filled_diamond | hollow_diamond | cross | dot | er_one | er_zero_one | er_one_more | er_zero_more`
- **Per-Edge Inline Visuals (all 9 kinds; also supported in `overrides.edges.<key>` with precedence `override > inline > semantic default`)**: `tone?: Tone`, `color?: "#RRGGBB"`, `animated?: bool` (`flowchart` & `class` flow automatically in browser SVG; `animated: false` disables per edge; static PNG/PDF export strips animation cleanly), `line_style?: EdgeLineStyle`, `start_marker?: EdgeMarker`, `end_marker?: EdgeMarker` (symmetrical on both start and end; omit when semantic fields like `kind`/`from_card`/`to_card` already express the desired look)
- **Manual Edge Waypoints (`overrides.edges.<key>`)**: `waypoints?: [{ x, y }, ...]` (explicit orthogonal bend points in pre-expansion canvas coordinates; interactive drag handles in Desktop Studio)
- **`Side`**: `top | bottom | left | right`
- **`Corridor`**: `left | right | top | bottom`
- **Built-in Tech-Stack Vector Icons (`icon`, optional on `arch` / `flowchart` / `c4` nodes — 33 pure SVG `<path>` emblems + optional custom sanitized `.svg` directory via `--icon-dir` / `specdraw.toml` `icon_dir`, zero `<foreignObject>`, auto-themed across all 5 presets)**:
  - Languages: `rust`, `python`, `typescript`, `go`, `java`, `wasm`
  - Databases & Storage: `postgres`, `redis`, `mysql`, `mongodb`, `sqlite`, `s3`
  - Messaging & RPC: `kafka`, `rabbitmq`, `grpc`
  - Cloud & Infra: `kubernetes`, `docker`, `aws`, `gcp`, `cloudflare`
  - Network & Security: `nginx`, `envoy`, `graphql`, `api`, `auth`
  - Clients: `browser`, `mobile`, `terminal`
  - AI / Compute / Observability: `llm`, `agent`, `vector`, `gpu`, `observability`

---

## 2. Diagram Kind Payloads

### `kind: "arch"` (12-Column Layered Swimlanes)
- `layers[]`: `{ id, name, tone, height_weight?: 1.0, nodes[] }`
  - `nodes[]`: `{ id, title, subtitle?, shape?: auto|card|queue|macro|kernel|database|container|cloud|gateway|cache|user, icon?, row?: 0, col?: 0..12, span?: 1.2..12, featured?: false, dashed?: false, enclose?: [] }`
- `edges[]`: `{ id?, from, to, label?, kind?, step?: 1..20, bidirectional?: false, via?, from_side?, to_side?, corridor?, tone?, color?, animated?, line_style?, start_marker?, end_marker? }` (`from`/`to` accept node ID or `"layer:<layer_id>"`)
- `legend[]`: `{ kind, label }`

### `kind: "mindmap"` (Balanced Bi-Directional Tidy Tree)
- `layout`: `balanced` (default) | `right` | `left`
- `root`: recursive `MindmapNode` `{ id, title, note?, badge?, tone?, side?: left|right, collapsed?: false, children?: [] }`
- `relations[]`: `{ id?, from, to, label?, kind?: dashed|normal|main|error, tone?, color?, animated?, line_style?, start_marker?, end_marker? }` (cross-branch A* obstacle-avoiding links; defaults to `dashed`)

### `kind: "sequence"` (UML Lifelines & Combined Fragments)
- `autonumber`: `bool` (default `false`)
- `participants[]`: `{ id, label, subtitle?, kind?: actor|client|service|database|queue|external, tone? }`
- `events[]` (discriminated by `type`):
  - `type: "message"`: `{ id?, from, to, label, kind?: sync|async|return|error, activate?: false, deactivate?: false, tone?, color?, animated?, line_style?, start_marker?, end_marker? }`
  - `type: "group"`: `{ id?, kind: alt|opt|loop|par|critical|break, label, events[], else_branches?: [{ label, events[] }] }`
  - `type: "note"`: `{ over: [participant_id...], position?: over|left|right, text }`
  - `type: "divider"`: `{ label }`

### `kind: "flowchart"` (Nested Subgraphs + Cycles + 8px A* Routing)
- `direction`: `tb` (default) | `lr` | `bt` | `rl`
- `groups[]`: `{ id, title, parent?, tone? }` (must form an acyclic forest; IDs must not collide with node IDs)
- `nodes[]`: `{ id, label, subtitle?, shape?: start|end|process|decision|io|database|queue|subroutine|cloud|gateway|cache|user, icon?, group?, tone? }`
- `edges[]`: `{ id?, from, to, label?, kind?, bidirectional?: false, from_side?, to_side?, corridor?, tone?, color?, animated?, line_style?, start_marker?, end_marker? }`
- `legend[]?`: `{ kind, label }` (optional bottom-right legend bar matching `arch`)

### `kind: "class"` (UML Class & Package Diagram)
- `direction`: `tb` (default) | `lr` | `bt` | `rl`
- `packages[]`: `{ id, title, parent?, tone? }`
- `classes[]`: `{ id, name, stereotype?: class|interface|abstract|enum|struct|trait|service, package?, tone?, attributes?: [{ visibility?: public|private|protected|package, name, is_static? }], methods?: [...] }`
- `relations[]`: `{ id?, from, to, kind?: inheritance|realization|composition|aggregation|association|link|dependency, label?, from_cardinality?, to_cardinality?, from_side?, to_side?, corridor?, tone?, color?, animated?, line_style?, start_marker?, end_marker? }`

### `kind: "er"` (Entity-Relationship Schema + Crow's-Foot)
- `direction`: `tb` (default) | `lr` | `bt` | `rl`
- `groups[]`: `{ id, title, parent?, tone? }`
- `entities[]`: `{ id, name, subtitle?, group?, tone?, columns?: [{ name, data_type, key?: pk|fk|uk, nullable?: false, note? }] }`
- `relations[]`: `{ id?, from, to, from_card?: one|zero_or_one|one_or_more|zero_or_more, to_card?: ..., label?, identifying?: true, from_side?, to_side?, corridor?, tone?, color?, animated?, line_style?, start_marker?, end_marker? }`

### `kind: "state"` (UML State Machine + Composite Regions)
- `direction`: `tb` (default) | `lr` | `bt` | `rl`
- `regions[]`: `{ id, title, parent?, tone? }`
- `states[]`: `{ id, label, kind?: initial|final|normal|choice|fork_join, region?, tone?, entry_action?, exit_action? }`
- `transitions[]`: `{ id?, from, to, event?, guard?, action?, kind?, from_side?, to_side?, corridor?, tone?, color?, animated?, line_style?, start_marker?, end_marker? }` (`from == to` renders a right-side self-loop)

### `kind: "c4"` (C4 Software Architecture: Context / Container / Component)
- `level`: `context` | `container` (default) | `component`
- `direction`: `tb` (default) | `lr` | `bt` | `rl`
- `boundaries[]`: `{ id, title, kind?: enterprise|system|container|boundary, parent?, tone? }` (dashed scope boundary containers)
- `elements[]`: `{ id, name, kind?: person|external_person|system|external_system|container|component|database|queue, icon?, technology?, description?, boundary?, tone?, external?: false }`
- `relations[]`: `{ id?, from, to, label?, technology?, kind?, bidirectional?: false, from_side?, to_side?, corridor?, tone?, color?, animated?, line_style?, start_marker?, end_marker? }` (`label` + `technology` format as `label [technology]`)

### `kind: "gantt"` (Publication-Grade Gantt / Engineering Roadmap)
- `today?`: `"YYYY-MM-DD"` (optional vertical dashed baseline + header pill)
- `tick_unit`: `auto` (default) | `day` | `week` | `month` | `quarter`
- `sections[]`: `{ id, title, tone? }` (optional horizontal swimlane bands)
- `tasks[]`: `{ id, label, section?, start?: "YYYY-MM-DD", end?: "YYYY-MM-DD", duration?: "14d"|"2w"|"1m"|"12h", after?: [task_id...], status?: planned|active|done|critical|milestone, progress?: 0..100, owner?, tone? }` (`after` auto-schedules start after predecessors and draws finish-to-start dependency arrows)
- `dependencies[]`: `{ id?, from, to, label?, kind?, tone?, color?, animated?, line_style?, start_marker?, end_marker? }` (optional explicit/styled dependency connectors; deduplicated with `task.after`)

---

## 3. DiagnosticCode → Self-Heal Action Table

| Code | Severity | Exact Fix |
| :--- | :--- | :--- |
| `IR_SYNTAX_ERROR` | error | Fix YAML/JSON syntax using exact `line`/`column`, `field_path`, and `Did you mean` hint; verify via `specdraw schema`. |
| `DUPLICATE_ID` | error | Rename colliding node, layer, group, participant, or explicit edge IDs. |
| `UNKNOWN_REF` | error | Ensure `from`/`to`/`group`/`parent`/`over`/`via`/`enclose` reference existing IDs. |
| `GROUP_CYCLE` | error | Break cyclic `parent` chain in `groups` (or `enclose` cycle in `arch`). |
| `EMPTY_DIAGRAM` | error | Add at least one layer/node/participant/event. |
| `TEXT_OVERFLOW` | error | Widen `span` (`arch`), shorten title/label, or insert `\n`. |
| `NODE_OVERLAP` | error | Adjust `col`/`span`, move node to `row: 1`, or clear conflicting `overrides.nodes`. |
| `EDGE_THROUGH_NODE` | error | Set `from_side`/`to_side` or assign an outer `corridor: "left"|"right"`. |
| `LABEL_COLLISION` | error | Shorten edge `label` (`<= 22` chars) or raise `height_weight`. |
| `SUBGRAPH_BOUNDARY_VIOLATION` | error | Clear conflicting `overrides.nodes` or flip flowchart `direction`. |
| `FORBIDDEN_TOKEN` | error | Remove or rephrase matched banned substring from `meta.forbidden`. |
| `MISSING_GLYPH` | error | Replace unsupported Unicode character (e.g. `ᵀ` `U+1D40` → `^{T}`, `ℒ` `U+2112` → `L`) with inline `^{sup}`/`_{sub}` syntax, a bundled-font-verified symbol below, or load external `.ttf`/`.otf`/`.ttc` fonts via `--font-dir <DIR>` / `specdraw.toml`. |
| `ASPECT_RATIO_OUT_OF_RANGE` | warning | Run `specdraw validate --fix`, flip `direction` (`tb` ↔ `lr`), rebalance mindmap branches, or tighten `arch` `canvas.width`. |
| `ROUTING_FALLBACK` | error | Add `corridor: "left"|"right"` or increase lane spacing (`height_weight`). |
| `ORPHAN_OVERRIDE` | warning | Clean with `specdraw validate --fix --in-place` or `specdraw fmt <file> --prune-overrides --in-place`. |
| `DISCONNECTED_NODE` | warning | Connect the isolated node to the main flow with an edge, or remove it if unused. |
| `DUPLICATE_EDGE` | warning | Merge redundant identical parallel edges (or run `specdraw validate --fix`), or differentiate labels/semantics. |
| `INCOMPLETE_DECISION` | warning | Add at least 2 labeled outgoing branches from the `decision`/`choice` node, or change its shape/kind. |
| `UNUSED_PARTICIPANT` | warning | Add sequence message(s) referencing the participant or remove it from `participants`. |
| `PLACEHOLDER_TEXT` | warning | Replace `TODO` / `TBD` / `FIXME` / `...` / `待补充` with concrete domain labels. |
| `HIGH_EDGE_CROSSINGS` | warning | Reorder nodes/groups, flip `direction` (`tb` ↔ `lr`), route long cross-layer jump edges via a destination-side outer `corridor` (`left`/`right`), or anchor shared fan-out links to `"layer:<id>"`. |

### Verified Bundled-Font Academic / Math Glyph Coverage (Inter + Noto Sans SC + JetBrains Mono)

- **Safe to use directly (0 tofu boxes in SVG / PNG / PDF)**:
  - Operators & relations: `° ± × ÷ · ≤ ≥ ≈ ≠ ∞ √ ∑ ∏ ∫ ∂ ∇ ∈ ∉ ⊂ ⊆ ∪ ∩ ∀ ∃ ⊗ ⊕ ⊙`
  - Arrows & punctuation: `→ ← ↔ ⇒ ⇔ ↑ ↓ — … • ✓ ✗`
  - Greek: `α β γ δ ε θ λ μ π ρ σ τ φ ψ ω Δ Θ Λ Π Σ Φ Ψ Ω`
  - Verified scripts / blackboard: `⁰ ¹ ² ³ ⁴ ⁿ ⁱ ₀ ₁ ₂ ℓ ℝ 𝔼`
- **Avoid (triggers `MISSING_GLYPH` error)**: phonetic modifier superscripts (`ᵀ` `U+1D40`, use `^T`) and unsupported calligraphic letters (`ℒ` `U+2112`, use `L`).
- **Inline Monospace & Academic Formulas (`^{sup}` / `_{sub}`)**: Wrap code tokens or identifiers in backticks (`` `360°-JEPA` ``, `` `L_cos` ``) to render them in bundled `JetBrains Mono`. Use inline `^{sup}` and `_{sub}` (e.g. `u_{i}^{T}`, `R_{T}^{-1}`, `L_{cos}`, `O(N^{2})`) for true pure-SVG `<tspan>` & PPTX DrawingML superscripts/subscripts across all 9 diagram kinds (backtick spans, `snake_case`, and `\^{`/`\_{` stay literal).
- **Project Config (`specdraw.toml`) & Custom Fonts (`--font-dir`)**: Place `specdraw.toml` at your repo root (`theme.preset`, `theme.tokens`, `font_dir`, `out_dir`, `strict`, `md.{out_dir,themes,embed,strict}`) to share defaults across CLI, MCP, and Studio (`CLI > IR > specdraw.toml > built-in defaults`; pass `--config <PATH>`, `--no-config`, or `--no-strict` to override).

---

## 4. CLI Quick Reference

All rendering/validation subcommands also accept `--font-dir <DIR>`, `--config <PATH>`, `--no-config`, and `--no-strict`.

- `specdraw init --kind <kind> [--format yaml|json] [--slug NAME] [--out PATH]`
- `specdraw import <in|-> [--from auto|mermaid|sql|cargo|openapi|compose|prisma] [--to auto|arch|c4|sequence|er] [--theme <preset>] [--enhance] [--as-arch] [--out PATH] [--strict] [--font-dir DIR]`
- `specdraw convert <in.yaml|-> --to arch [--format yaml|json] [--out PATH] [--strict]`
- `specdraw fmt <file...> [--format yaml|json] [--prune-overrides] [--in-place]`
- `specdraw validate <file...> [--strict] [--fix [--in-place | --dry-run]] [--font-dir DIR]` (reuses one engine across multiple files; emits `summary` + semantic & geometric diagnostics)
- `specdraw diff <old> <new> [--from auto|mermaid|sql|cargo|openapi|compose|prisma] [--to ...] [--render-svg PATH] [--theme <preset>] [--format text|markdown|json|--json|--markdown] [--fail-on-breaking] [--font-dir DIR]` (semantic topology diff ignoring overrides/whitespace + three-tone highlighted pure-SVG overlay)
- `specdraw diff --git <range> [--repo DIR] [PATH...] [--render-svg-dir DIR] [--theme <preset>] [--markdown|--json] [--fail-on-breaking] [--fail-on-changes]` (Git-native multi-source architecture diff reading snapshots directly from Git objects across IR, SQL, Prisma, Compose, OpenAPI, Cargo & Mermaid)
- `specdraw render <file...> [--out-dir DIR] [--formats svg,png,pdf,pptx] [--themes doc|light|dark|both|blueprint|academic|sketch|all] [--scale 0.25..=8.0] [--font-dir DIR] [--stdout]`
- `specdraw md <path|dir...> [--out-dir DIR] [--themes both|...] [--embed picture|dioxuspress] [--write | --check] [--strict] [--font-dir DIR]`
- `specdraw watch <file...> [--out-dir DIR] [--formats svg,png,pdf,pptx] [--themes ...] [--scale 0.25..=8.0] [--debounce-ms 120] [--strict] [--font-dir DIR] [--json]`
- `specdraw schema [--kind <kind>] [--out PATH]`
- `specdraw completions <bash|zsh|fish|powershell>`
- `specdraw mcp [--font-dir DIR] [--config PATH] [--no-config]` (stdio JSON-RPC 2.0 MCP server)
