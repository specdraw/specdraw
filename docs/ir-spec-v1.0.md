# SpecDraw Unified Declarative IR Specification (`ir-spec-v1.0`)

> **Status**: **FROZEN (`IR v1.0`)** — Authoritative single source of truth for `SpecDraw 1.x` (`specdraw-core`, `specdraw` CLI / MCP, `specdraw-studio`, WASM Playground, and VS Code / Cursor extension).
> **Machine-Readable Contract**: Exported directly from `specdraw-core::ir::Document` as Draft 2020-12 JSON Schema via `specdraw schema [--kind <kind>]`.
> **Supersedes**: [docs/ir-spec-v0.1.md](ir-spec-v0.1.md) (retained for historical reference; `version: "0.1"` remains 100% readable, renderable, and `--strict` valid throughout `1.x`).

---

## 1. Design Principles & Stability Guarantee (`1.x`)

### 1.1 Core Invariants

1. **Semantic topology only — never hand-coded pixel coordinates**: The `diagram` section describes entities, groupings, and relationships. Text measurement (`cosmic-text`), balanced wrapping, layout, 8px grid A* orthogonal routing, port spacing, and pill label placement are computed deterministically by `specdraw-core`.
2. **Physical separation of `diagram` and `overrides`**: Interactive desktop tweaks (absolute locks, offsets, waypoints, edge side/corridor/style overrides, and viewport memory) live exclusively under `overrides`. When AI or humans rewrite `diagram`, matching overrides are preserved and stale keys emit a non-blocking `ORPHAN_OVERRIDE` warning.
3. **Lossless YAML / JSON dual encoding**:
   - `.specdraw.yaml` (recommended for humans, Git repos, and AI Skills): compact, supports `#` comments.
   - `.specdraw.json` (recommended for MCP payloads and programmatic generators): strict Draft 2020-12 JSON Schema conformance.
   - `.specdraw` (optional single-suffix alias): auto-sniffed as JSON when the first non-whitespace character is `{`, otherwise YAML.
   - **Round-trip invariant**: Any valid YAML document serialized to JSON and back parses to a `PartialEq`-identical `Document`.
   - **Strict schema enforcement**: All IR structs enforce `#[serde(deny_unknown_fields)]` so hallucinated fields fail fast with `IR_SYNTAX_ERROR` (`line`, `column`, `field_path`, and `Did you mean` suggestions).

### 1.2 IR v1.x Backward-Compatibility Promise

Throughout the entire `1.x` release line (`1.0.0` through `1.N.M`):

- **Canonical version**: Newly generated documents (`specdraw init`, `specdraw import`, `templates::starter_yaml`) emit `version: "1.0"`.
- **Zero-breakage `0.1` compatibility**: Documents declaring `version: "0.1"` remain first-class — they parse, pass `specdraw validate --strict` with **0 errors and 0 warnings**, and produce **byte-identical SVG** compared to their migrated `"1.0"` equivalent.
- **Additive-only evolution**: Minor `1.x` releases may add *optional* fields with backward-compatible defaults, new `DiagramKind`s, new built-in icon IDs, or new `DiagnosticCode` variants, and will **never** remove or rename existing IR v1.0 fields, change existing enum wire names, or break existing `"0.1"`/`"1.0"` documents.
- **Idempotent migration (`specdraw migrate`)**: Users wishing to standardize repositories onto `version: "1.0"` can run:
  ```bash
  specdraw migrate diagrams/*.specdraw.yaml --in-place
  specdraw migrate diagrams/*.specdraw.yaml --check     # CI gate: fails if legacy versions remain
  ```
  `specdraw migrate` validates the full document, surgically rewrites only the top-level `version` field to preserve human YAML comments and key ordering, and is byte-for-byte idempotent on already-migrated `"1.0"` files.
- **Unsupported versions**: Any version outside `["1.0", "0.1"]` fails validation with `IR_SYNTAX_ERROR`.

---

## 2. Top-Level Document Envelope (`Document`)

```yaml
version: "1.0"              # Required. Canonical "1.0" (legacy "0.1" accepted throughout 1.x)
meta:                       # Required. Metadata & publication/a11y attributes
  slug: "order-pipeline"    # Optional, default "diagram" (used for export filenames)
  title: "Order Pipeline"   # Required, non-empty (`backtick` = monospace, ^{sup}/_{sub} = scripts)
  subtitle: "Ingress → Core → Storage" # Optional one-line subtitle
  domain: "Order System"    # Optional domain phrase used to synthesize caption/alt
  stack: "Rust"             # Optional tech stack prefix, default ""
  caption: null             # Optional explicit figure caption override
  alt: null                 # Optional explicit SVG <desc> / a11y override
  forbidden: []             # Optional forbidden substrings (any hit -> FORBIDDEN_TOKEN error)

theme:                      # Optional, defaults to editorial-light
  preset: "editorial-light" # "editorial-light" | "editorial-dark" | "blueprint" | "academic" | "sketch"
  palette: "default"        # Optional palette identifier, default "default"
  tokens: {}                # Optional whitelisted #RRGGBB overrides: bg | surface | border | ink | muted | accent

canvas:                     # Optional; auto-sized compactly when width/height omitted
  width: null               # Optional u32 in 120..=32000 (arch default 1440; other kinds auto)
  height: null              # Optional u32 in 120..=32000 (default auto)
  padding: 36               # Optional u32 in 0..=512 (default 36px)

diagram:                    # Required, internally tagged via `kind`
  kind: "arch"              # "arch" | "c4" | "gantt" | "mindmap" | "sequence" | "flowchart" | "class" | "er" | "state"
  # ... diagram-kind-specific payload (Section 3) ...

overrides:                  # Optional interactive visual tweaks (omitted when empty)
  nodes: {}                 # Map<node_id, NodeOverride>
  edges: {}                 # Map<edge_key, EdgeOverride>
  viewport: null            # Optional ViewportState (Studio camera memory; ignored by CLI exports)
```

### 2.1 Shared Primitive Enums

| Enum | Wire Values (`snake_case` unless noted) | Semantics |
| :--- | :--- | :--- |
| `ThemePreset` | `"editorial-light"` \| `"editorial-dark"` \| `"blueprint"` \| `"academic"` \| `"sketch"` | Built-in publication themes |
| `Tone` | `blue` \| `green` \| `purple` \| `amber` \| `red` \| `teal` \| `slate` \| `neutral` | Cross-diagram semantic palette mapped to active theme tokens |
| `EdgeKind` | `main` \| `normal` \| `dashed` \| `error` | Semantic emphasis: primary path, standard, async/dashed, error/retry |
| `EdgeLineStyle` | `solid` \| `dashed` \| `dotted` \| `thick` | Explicit stroke style override (`overrides > inline > semantic default`) |
| `EdgeMarker` | `none` \| `arrow` \| `open_arrow` \| `hollow_triangle` \| `filled_diamond` \| `hollow_diamond` \| `cross` \| `dot` \| `er_one` \| `er_zero_one` \| `er_one_more` \| `er_zero_more` | Symmetric start/end connector marker (`start_marker` / `end_marker`) |
| `Side` | `top` \| `bottom` \| `left` \| `right` | Explicit node port side |
| `Corridor` | `left` \| `right` \| `top` \| `bottom` | Explicit outer routing corridor for long skips / back-edges |
| `FlowDirection` | `tb` \| `lr` \| `bt` \| `rl` | Primary topological layout direction (`flowchart`, `class`, `er`, `state`, `c4`) |
| `DiagramKind` | `arch` \| `mindmap` \| `sequence` \| `flowchart` \| `class` \| `er` \| `state` \| `c4` \| `gantt` | Discriminator for `diagram.kind` |

### 2.2 Inline Text Markup & Numeric Bounds

- **Inline formatting** (zero `<foreignObject>`, rendered as pure SVG `<tspan>` & DrawingML runs):
  - `` `code` `` switches to monospace font (`JetBrains Mono` / `Maple Mono CN`).
  - `^{sup}` / `_{sub}` renders true superscript/subscript baseline shifts (escape literal braces/carets with `\`; inside `` `...` `` treated literally).
  - Explicit `\n` forces line breaks; centered multi-line titles/subtitles apply orphan-avoiding balanced wrapping.
- **Validated numeric bounds**:
  - `canvas.width`, `canvas.height`: `120..=32_000`
  - `canvas.padding`: `0..=512`
  - `overrides.nodes.*.x/y/dx/dy`, `overrides.edges.*.label_dx/label_dy/waypoints`: finite, `|v| <= 32_000.0`
  - `overrides.nodes.*.width`: finite, `0.0 < w <= 8_000.0`
  - `overrides.viewport.zoom`: finite, `0.0 < z <= 64.0`; `pan_x/pan_y`: finite, `|v| <= 100_000.0`
  - `ArchLayer.height_weight`: finite, `0.0 < w <= 100.0`
  - `ArchNode.col`: finite, `0.0 <= col < 12.0`; `ArchNode.span`: finite, `0.5 <= span <= 12.0`, `col + span <= 12.05`
  - `ArchEdge.step`: `1..=20`
  - `GanttTask.progress`: `0..=100`
  - Hex colors (`theme.tokens.*`, `*.color`): `#RGB` or `#RRGGBB`

### 2.3 `overrides` Layer Contract

```yaml
overrides:
  nodes:
    order_svc:
      x: 420.0              # Optional absolute X lock (SVG px)
      y: 240.0              # Optional absolute Y lock (SVG px)
      dx: 16.0              # Relative X offset (default 0.0)
      dy: -8.0              # Relative Y offset (default 0.0)
      width: 240.0          # Optional explicit width override
      collapsed: false      # Optional mindmap subtree collapse override
      tone: "teal"          # Optional semantic tone override
  edges:
    e_retry:                # Matches explicit `edge.id`, or deterministic `"{from}->{to}"` / `"{from}->{to}#{index}"`
      from_side: "right"
      to_side: "right"
      corridor: "right"
      label_dx: 8.0
      label_dy: -12.0
      tone: "amber"
      color: "#EA580C"
      animated: true
      line_style: "dashed"
      start_marker: "dot"
      end_marker: "arrow"
      waypoints:
        - { x: 640.0, y: 312.0 }
  viewport:
    zoom: 1.0               # Default 1.0
    pan_x: 0.0              # Default 0.0
    pan_y: 0.0              # Default 0.0
```

---

## 3. Nine Diagram Kinds (`diagram`)

> **Uniform Inline Edge Styling**: Every edge/relation struct across all 9 diagram kinds (`ArchEdge`, `MindmapRelation`, `SeqMessage`, `FlowEdge`, `ClassRelation`, `ErRelation`, `StateTransition`, `C4Relation`, `GanttDependency`) supports the optional inline fields:
> `tone?: Tone`, `color?: "#RRGGBB"`, `animated?: bool`, `line_style?: EdgeLineStyle`, `start_marker?: EdgeMarker`, `end_marker?: EdgeMarker`.
> Resolution precedence is always `overrides.edges.<key> > inline > semantic default`.
>
> **Vector Icons (`icon`)**: `ArchNode`, `FlowNode`, and `C4Element` support optional `icon: Option<String>`, accepting any of the 33 built-in pure-SVG `<path>` tech-stack icon IDs (`TECH_ICON_IDS`) or sanitized local SVG filenames loaded via `--icon-dir` / `specdraw.toml` `icon_dir`.

### 3.1 Layered Architecture (`kind: "arch"`)

12-column deterministic horizontal swimlanes + 8px grid A* orthogonal routing with congestion-aware bus trunking.

| Field | Type | Required | Default | Description |
| :--- | :--- | :---: | :--- | :--- |
| `layers` | `ArchLayer[]` | Yes | — | Top-to-bottom horizontal swimlanes (non-empty) |
| `edges` | `ArchEdge[]` | No | `[]` | Node-to-node or node-to-layer (`"layer:<layer_id>"`) orthogonal connectors |
| `legend` | `LegendItem[]` | No | `[]` | Bottom legend items `{ kind: EdgeKind, label: string }` |

- **`ArchLayer`**: `id` (unique), `name` (supports `\n`), `tone: Tone`, `height_weight: f32` (default `1.0`), `nodes: ArchNode[]` (non-empty).
- **`ArchNode`**: `id` (globally unique), `title`, `subtitle?`, `shape` (`auto` \| `card` \| `queue` \| `macro` \| `kernel` \| `database` \| `container` \| `cloud` \| `gateway` \| `cache` \| `user`, default `auto`), `icon?`, `row: u8` (default `0`), `col?: f32`, `span?: f32`, `featured: bool` (default `false`), `dashed: bool` (default `false`), `enclose: string[]` (default `[]`).
- **`ArchEdge`**: `id?`, `from`, `to`, `label?`, `kind: EdgeKind` (default `normal`), `step?: u8` (`1..=20`), `bidirectional: bool` (default `false`), `via?`, `from_side?: Side`, `to_side?: Side`, `corridor?: Corridor` + uniform inline edge style fields.

### 3.2 Mindmap (`kind: "mindmap"`)

Recursive outline tree + balanced/unidirectional Tidy Tree + tapered Bézier branches + branch tone inheritance.

| Field | Type | Required | Default | Description |
| :--- | :--- | :---: | :--- | :--- |
| `layout` | `"balanced" \| "right" \| "left"` | No | `"balanced"` | Tree expansion mode |
| `root` | `MindmapNode` | Yes | — | Root topic node |
| `relations` | `MindmapRelation[]` | No | `[]` | Optional cross-branch A* links |

- **`MindmapNode`**: `id` (unique), `title`, `note?`, `badge?`, `tone?: Tone`, `side?: "left" | "right"` (root's direct children), `collapsed: bool` (default `false`), `children: MindmapNode[]` (default `[]`).
- **`MindmapRelation`**: `id?`, `from`, `to`, `label?`, `kind: EdgeKind` (default `dashed`) + uniform inline edge style fields.

### 3.3 UML Sequence Diagram (`kind: "sequence"`)

Structured lifelines, activation bars, self-calls, recursively nested combined fragments, notes, and phase dividers.

| Field | Type | Required | Default | Description |
| :--- | :--- | :---: | :--- | :--- |
| `autonumber` | `bool` | No | `false` | Auto-number sequence messages |
| `participants` | `Participant[]` | Yes | — | Left-to-right lifelines (non-empty) |
| `events` | `SeqEvent[]` | Yes | — | Top-to-bottom chronological events |

- **`Participant`**: `id` (unique), `label`, `subtitle?`, `kind` (`actor` \| `client` \| `service` \| `database` \| `queue` \| `external`, default `service`), `tone?: Tone`.
- **`SeqEvent`** (`#[serde(tag = "type", rename_all = "snake_case")]`):
  1. `type: "message"` (`SeqMessage`): `id?`, `from`, `to`, `label`, `kind` (`sync` \| `async` \| `return` \| `error`, default `sync`), `activate: bool` (default `false`), `deactivate: bool` (default `false`) + uniform inline edge style fields.
  2. `type: "group"` (`SeqGroup`): `id?`, `kind` (`alt` \| `opt` \| `loop` \| `par` \| `critical` \| `break`), `label`, `events: SeqEvent[]`, `else_branches: SeqBranch[]` (`{ label, events }`, default `[]`).
  3. `type: "note"` (`SeqNote`): `over: string[]` (non-empty participant IDs), `position` (`over` \| `left` \| `right`, default `over`), `text`.
  4. `type: "divider"` (`SeqDivider`): `label`.

### 3.4 Flowchart (`kind: "flowchart"`)

Compound topological layout (nested subgraphs + cycles) + 8px grid A* orthogonal routing + automatic skip-corridor selection.

| Field | Type | Required | Default | Description |
| :--- | :--- | :---: | :--- | :--- |
| `direction` | `FlowDirection` | No | `"tb"` | Main layout axis (`tb` \| `lr` \| `bt` \| `rl`) |
| `groups` | `FlowGroup[]` | No | `[]` | Acyclic nested subgraph containers `{ id, title, parent?, tone? }` |
| `nodes` | `FlowNode[]` | Yes | — | Flowchart nodes (non-empty) |
| `edges` | `FlowEdge[]` | No | `[]` | Directed edges (supports back-edges/loops) |
| `legend` | `LegendItem[]` | No | `[]` | Optional bottom legend items `{ kind: EdgeKind, label: string }` |

- **`FlowNode`**: `id` (unique across nodes & groups), `label`, `subtitle?`, `shape` (`start` \| `end` \| `process` \| `decision` \| `io` \| `database` \| `queue` \| `subroutine` \| `cloud` \| `gateway` \| `cache` \| `user`, default `process`), `icon?`, `group?`, `tone?: Tone`.
- **`FlowEdge`**: `id?`, `from`, `to`, `label?`, `kind: EdgeKind` (default `normal`), `bidirectional: bool` (default `false`), `from_side?: Side`, `to_side?: Side`, `corridor?: Corridor` + uniform inline edge style fields.

### 3.5 UML Class Diagram (`kind: "class"`)

Multi-compartment UML cards, tabbed nested packages, and standard UML relationship markers.

| Field | Type | Required | Default | Description |
| :--- | :--- | :---: | :--- | :--- |
| `direction` | `FlowDirection` | No | `"tb"` | Main layout axis |
| `packages` | `ClassPackage[]` | No | `[]` | Acyclic nested packages `{ id, title, parent?, tone? }` |
| `classes` | `ClassNode[]` | Yes | — | Class/interface/trait/struct/enum nodes (non-empty) |
| `relations` | `ClassRelation[]` | No | `[]` | Class-to-class relationships |

- **`ClassNode`**: `id` (unique), `name`, `stereotype` (`class` \| `interface` \| `abstract` \| `enum` \| `struct` \| `trait` \| `service`, default `class`), `package?`, `tone?: Tone`, `attributes: ClassMember[]`, `methods: ClassMember[]`.
- **`ClassMember`**: `visibility` (`public` \| `private` \| `protected` \| `package`, default `public`), `name`, `is_static: bool` (default `false`).
- **`ClassRelation`**: `id?`, `from`, `to`, `kind` (`inheritance` \| `realization` \| `composition` \| `aggregation` \| `association` \| `link` \| `dependency`, default `association`), `label?`, `from_cardinality?`, `to_cardinality?`, `from_side?: Side`, `to_side?: Side`, `corridor?: Corridor` + uniform inline edge style fields.

### 3.6 Entity-Relationship Diagram (`kind: "er"`)

Relational table cards with `PK`/`FK`/`UK` badges and Crow's-Foot cardinality markers.

| Field | Type | Required | Default | Description |
| :--- | :--- | :---: | :--- | :--- |
| `direction` | `FlowDirection` | No | `"tb"` | Main layout axis |
| `groups` | `ErGroup[]` | No | `[]` | Acyclic nested domain groups `{ id, title, parent?, tone? }` |
| `entities` | `ErEntity[]` | Yes | — | Table entities (non-empty) |
| `relations` | `ErRelation[]` | No | `[]` | Crow's-Foot entity relationships |

- **`ErEntity`**: `id` (unique), `name`, `subtitle?`, `group?`, `tone?: Tone`, `columns: ErColumn[]`.
- **`ErColumn`**: `name`, `data_type`, `key?: "pk" | "fk" | "uk"`, `nullable: bool` (default `false`), `note?`.
- **`ErRelation`**: `id?`, `from`, `to`, `from_card: Cardinality` (`one` \| `zero_or_one` \| `one_or_more` \| `zero_or_more`, default `one`), `to_card: Cardinality` (default `zero_or_more`), `label?`, `identifying: bool` (default `true`; `false` renders dashed), `from_side?: Side`, `to_side?: Side`, `corridor?: Corridor` + uniform inline edge style fields.

### 3.7 Finite State Machine (`kind: "state"`)

Initial dot (`●`), bullseye final (`◉`), choice diamond (`◇`), fork/join bar, nested composite regions, and self-transitions.

| Field | Type | Required | Default | Description |
| :--- | :--- | :---: | :--- | :--- |
| `direction` | `FlowDirection` | No | `"tb"` | Main layout axis |
| `regions` | `StateRegion[]` | No | `[]` | Acyclic composite state regions `{ id, title, parent?, tone? }` |
| `states` | `StateNode[]` | Yes | — | State nodes (non-empty) |
| `transitions` | `StateTransition[]` | No | `[]` | State transitions (`from == to` renders self-loop) |

- **`StateNode`**: `id` (unique), `label`, `kind` (`initial` \| `final` \| `normal` \| `choice` \| `fork_join`, default `normal`), `region?`, `tone?: Tone`, `entry_action?`, `exit_action?`.
- **`StateTransition`**: `id?`, `from`, `to`, `event?`, `guard?`, `action?`, `kind: EdgeKind` (default `normal`), `from_side?: Side`, `to_side?: Side`, `corridor?: Corridor` + uniform inline edge style fields.

### 3.8 C4 Software Architecture Model (`kind: "c4"`)

Context / Container / Component abstraction levels with dashed boundaries, person/system/container/database/queue silhouettes, tech badges, and protocol labels.

| Field | Type | Required | Default | Description |
| :--- | :--- | :---: | :--- | :--- |
| `level` | `"context" \| "container" \| "component"` | No | `"container"` | C4 abstraction level |
| `direction` | `FlowDirection` | No | `"tb"` | Main layout axis |
| `boundaries` | `C4Boundary[]` | No | `[]` | Acyclic dashed scope boundaries `{ id, title, kind?: "enterprise" \| "system" \| "container" \| "boundary", parent?, tone? }` |
| `elements` | `C4Element[]` | Yes | — | C4 elements (non-empty) |
| `relations` | `C4Relation[]` | No | `[]` | Protocol/interaction links |

- **`C4Element`**: `id` (unique), `name`, `kind` (`person` \| `external_person` \| `system` \| `external_system` \| `container` \| `component` \| `database` \| `queue`, default `container`), `icon?`, `technology?`, `description?`, `boundary?`, `tone?: Tone`, `external: bool` (default `false`).
- **`C4Relation`**: `id?`, `from`, `to`, `label?`, `technology?` (rendered as `label [technology]`), `kind: EdgeKind` (default `normal`), `bidirectional: bool` (default `false`), `from_side?: Side`, `to_side?: Side`, `corridor?: Corridor` + uniform inline edge style fields.

### 3.9 Publication Gantt / Roadmap (`kind: "gantt"`)

Zero-dependency proleptic Gregorian calendar scheduling (`YYYY-MM-DD`, duration tokens `Nd`/`Nw`/`Nm`/`Nh`), grouped swimlanes, progress fills, diamond milestones, dependency arrows, and today marker.

| Field | Type | Required | Default | Description |
| :--- | :--- | :---: | :--- | :--- |
| `today` | `string?` (`YYYY-MM-DD`) | No | `null` | Optional vertical today marker line and header pill |
| `tick_unit` | `"auto" \| "day" \| "week" \| "month" \| "quarter"` | No | `"auto"` | Timeline axis granularity |
| `sections` | `GanttSection[]` | No | `[]` | Horizontal swimlanes `{ id, title, tone? }` |
| `tasks` | `GanttTask[]` | Yes | — | Tasks and milestones (non-empty) |
| `dependencies` | `GanttDependency[]` | No | `[]` | Explicit styled dependency edges (deduplicated with `task.after`) |

- **`GanttTask`**: `id` (unique), `label`, `section?`, `start?` (`YYYY-MM-DD`), `end?` (`YYYY-MM-DD`), `duration?` (`"14d"` / `"2w"` / `"1m"` / `"12h"`), `after: string[]` (predecessor task IDs, acyclic), `status` (`planned` \| `active` \| `done` \| `critical` \| `milestone`, default `planned`), `progress?: u8` (`0..=100`), `owner?`, `tone?: Tone`.
- **`GanttDependency`**: `id?`, `from`, `to`, `label?`, `kind: EdgeKind` (default `normal`) + uniform inline edge style fields.

---

## 4. Frozen Diagnostic Code Table (`DiagnosticCode` — 21 Codes)

Every `ValidationReport` returned by `Engine::validate`, `specdraw validate --json`, MCP `specdraw_validate`, and `wasm_validate` adheres to this frozen schema:

```json
{
  "ok": false,
  "error_count": 1,
  "warning_count": 1,
  "metrics": {
    "node_count": 12,
    "edge_count": 15,
    "canvas_width": 1440,
    "canvas_height": 920,
    "aspect_ratio": 1.57,
    "crossings": 0
  },
  "diagnostics": [
    {
      "code": "IR_SYNTAX_ERROR",
      "severity": "error",
      "target_id": null,
      "line": 12,
      "column": 7,
      "field_path": "diagram.nodes[1].shpae",
      "message": "YAML parse error: unknown field `shpae`, expected one of ...",
      "suggestion": "Unknown field `shpae`. Did you mean `shape`? Valid fields: ..."
    }
  ],
  "summary": {
    "kind": "arch",
    "title": "Order System Architecture",
    "groups": [{ "id": "service", "label": "Service Layer", "node_ids": ["order_svc"] }],
    "node_ids": ["gateway", "order_svc", "primary_db"],
    "disconnected_node_ids": [],
    "main_path": ["gateway", "order_svc", "primary_db"]
  }
}
```

### Complete Frozen Registry (21 Codes)

| Stage | Wire Code (`SCREAMING_SNAKE_CASE`) | Default Severity | Trigger Condition & Remediation |
| :--- | :--- | :--- | :--- |
| **IR Validation** | `IR_SYNTAX_ERROR` | `error` | YAML/JSON syntax failure, unsupported `version`, unknown field/enum, out-of-range numeric bound, invalid hex color, invalid `icon` ID, or invalid Gantt date/duration |
| **IR Validation** | `DUPLICATE_ID` | `error` | Duplicate node, group/layer/package/region/boundary/section, participant, or explicit edge ID |
| **IR Validation** | `UNKNOWN_REF` | `error` | Edge endpoint, `group`/`parent`/`enclose`/`via`/`over`/`after`/`section` references an undeclared ID |
| **IR Validation** | `GROUP_CYCLE` | `error` | Cycle in nested container `parent` links or Gantt `after` task dependencies |
| **IR Validation** | `EMPTY_DIAGRAM` | `error` | Required primary collection (`layers`, `nodes`, `participants`, `classes`, `entities`, `states`, `elements`, `tasks`) is empty |
| **Geometry Gate 1** | `TEXT_OVERFLOW` | `error` | `cosmic-text`-measured text exceeds node box, swimlane header, or participant box available width |
| **Geometry Gate 2** | `NODE_OVERLAP` | `error` | Any two non-contained node bounding boxes overlap (`clearance < 4px`) |
| **Geometry Gate 3** | `EDGE_THROUGH_NODE` | `error` | Routed connector passes through a non-endpoint node interior |
| **Geometry Gate 4** | `LABEL_COLLISION` | `error` | Pill label or step badge collides with a node box or another label |
| **Geometry Gate 5** | `SUBGRAPH_BOUNDARY_VIOLATION` | `error` | Foreign node intrudes into a group box, sibling group boxes overlap, or group fails to enclose members |
| **Geometry Gate 6** | `FORBIDDEN_TOKEN` | `error` | Any visible text contains a substring listed in `meta.forbidden` |
| **Glyph Gate** | `MISSING_GLYPH` | `error` | Rendered text contains a Unicode scalar missing from the active `FontBundle` (`glyph_id == 0`; use `^{sup}`/`_{sub}` or `--font-dir`) |
| **Geometry Gate 7** | `ASPECT_RATIO_OUT_OF_RANGE` | `warning` | Canvas aspect ratio `< 0.45` or `> 2.6` (auto-fixable via `validate --fix`) |
| **Geometry Gate 8** | `ROUTING_FALLBACK` | `error` | A* orthogonal router fell back to a non-collision-free path (set explicit `corridor` or adjust layout) |
| **Overrides Lint** | `ORPHAN_OVERRIDE` | `warning` | `overrides.nodes` / `overrides.edges` references an entity absent from `diagram` (prunable via `fmt --prune-overrides` or `validate --fix`) |
| **Semantic Lint** | `DISCONNECTED_NODE` | `warning` | Isolated node with zero incident edges in a multi-node graph (`--strict` rejects) |
| **Semantic Lint** | `DUPLICATE_EDGE` | `warning` | Parallel duplicate edge with identical endpoints and semantic signature (auto-deduplicated via `validate --fix`) |
| **Semantic Lint** | `INCOMPLETE_DECISION` | `warning` | Flowchart `decision` or state `choice` diamond has out-degree `< 2` |
| **Semantic Lint** | `UNUSED_PARTICIPANT` | `warning` | Sequence participant sends and receives zero messages |
| **Semantic Lint** | `PLACEHOLDER_TEXT` | `warning` | Residual placeholder strings (`TODO`, `TBD`, `FIXME`, `XXX`, `...`, `待补充`) in visible text |
| **Semantic Lint** | `HIGH_EDGE_CROSSINGS` | `warning` | Edge crossings exceed `max(4, edge_count / 3)` |

---

## 5. Reference Fixtures & Verification Suite

- **Frozen IR v0.1 backward-compatibility fixtures**: [fixtures/compat/](../fixtures/compat/) (`v0.1-arch.specdraw.yaml`, `v0.1-flowchart.specdraw.yaml`, `v0.1-er.specdraw.json`) verified continuously by [crates/specdraw-core/tests/ir_v1_compat.rs](../crates/specdraw-core/tests/ir_v1_compat.rs).
- **Golden 9-kind fixtures**: [fixtures/](../fixtures/) (`arch-engine`, `c4-ecommerce-containers`, `gantt-release-roadmap`, `mindmap-roadmap`, `sequence-self-heal`, `flowchart-ecommerce`, `class-order-domain`, `er-saas-billing`, `state-order-lifecycle`, `arch-cloud-ai-icons`).
- **29-fixture deterministic stress baseline**: [fixtures/stress/](../fixtures/stress/) locked on zero errors, crossings, bends, total edge length, and canvas area bounds.
- **Draft 2020-12 JSON Schema export**: `specdraw schema` (full `Document`) or `specdraw schema --kind <kind>` (single diagram kind).
