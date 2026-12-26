---
name: specdraw
description: >-
  Generate publication-grade engineering diagrams (layered architecture `arch`,
  balanced mindmaps `mindmap`, UML sequence diagrams `sequence`, nested
  flowcharts `flowchart`, UML class diagrams `class`, ER schemas `er`, and
  finite state machines `state`) from a single declarative IR (`.specdraw.yaml` /
  `.specdraw.json`) using the Pure-Rust `specdraw` CLI or stdio MCP server, with
  deterministic 8-gate geometric self-checking, Mermaid one-way import
  (`flowchart`/`graph`, `sequenceDiagram`, `mindmap`, `classDiagram`,
  `erDiagram`, `stateDiagram-v2`), and multi-theme SVG, PNG, and vector PDF export. Use
  whenever the user asks to draw a system architecture diagram, mindmap, UML
  sequence/class/state diagram, ER schema, flowchart, workflow, dataflow, or
  engineering illustration.
---

# `SpecDraw` — AI-Native Declarative Engineering Diagramming

Write **semantic topology only** (`.specdraw.yaml` or `.specdraw.json`); never compute pixel coordinates by hand. Let `specdraw` (or the `specdraw` MCP server) perform exact `cosmic-text` typography measurement, deterministic layout, 8px-grid A* orthogonal obstacle-avoiding routing, and 8-gate geometric self-checking.

## 1. Choose the Right Diagram Kind

| User Request | `diagram.kind` | Layout Engine | Best For |
| :--- | :--- | :--- | :--- |
| System / microservice / layered stack | `arch` | 12-column horizontal swimlanes + 8px A* | Architecture overviews, module pipelines, hot-path traces |
| Topic breakdown / roadmap / knowledge map | `mindmap` | Balanced bi-directional Tidy Tree + tapered Bezier | Technical roadmaps, RFC breakdowns, mindmaps |
| API call flow / RPC / protocol handshake | `sequence` | Lifelines + activation bars + nested `alt`/`loop`/`opt` | Request lifecycles, auth flows, distributed protocols |
| Decision tree / order lifecycle / workflow | `flowchart` | Compound `dagre` nested subgraphs + 8px A* | Business workflows, retry loops, multi-domain processes |
| Domain model / traits / interfaces / classes | `class` | Compound `dagre` packages + UML markers + 8px A* | DDD models, OOP hierarchies, Rust traits & structs |
| Relational database tables & foreign keys | `er` | Compound `dagre` domains + Crow's-Foot + 8px A* | SQL schemas, PK/FK/UK columns, cardinality modeling |
| Finite state machine / lifecycle transitions | `state` | Compound `dagre` composite regions + self-loops + 8px A* | Order lifecycles, protocol states, guard/action rules |

## 2. Mandatory 3-Step Self-Healing Workflow

### Step 1 — Author Semantic IR (`.specdraw.yaml` or JSON)
- Start from `specdraw init --kind <kind>` (or MCP `specdraw_init`) or copy the closest example in [examples/](examples/).
- Consult [references/ir-quickref.md](references/ir-quickref.md) for exact allowed fields — **unknown fields are strictly rejected** (`deny_unknown_fields`).
- Wrap code symbols, crate names, or CLI flags in backticks (e.g. `` "`specdraw` + MCP" ``) to automatically render inline `JetBrains Mono`.
- Highlight **one primary storyline** with `kind: "main"` (vivid accent); use `normal`, `dashed`, and `error` for secondary, async, or failure paths. Individual edges across all 7 diagram kinds also accept optional inline `tone`, `color` (`#RRGGBB`), `animated: true | false`, `line_style` (`solid|dashed|dotted|thick`), `start_marker`, and `end_marker` (12 symmetric markers including arrows, UML diamonds/triangles, dot, cross, and Crow's-Foot). Omit inline visual fields when semantic `kind`/`from_card`/`to_card` already expresses the target connector.
- To convert existing Mermaid sources into canonical IR v0.1, run `specdraw import input.mmd --from mermaid [--enhance] [--as-arch]` (or MCP `specdraw_import` with optional `enhance: true` for semantic tone/flow polish and `target_kind: "arch"` to upgrade flowcharts into 12-column layered architecture diagrams).

### Step 2 — Validate & Self-Heal (1–2 Turns to Zero Errors)
Run validation before rendering:

```bash
specdraw validate path/to/diagram.specdraw.yaml
```

*(Or call MCP tool `specdraw_validate` with `{ "source": "<yaml>" }` or `{ "document": { ... } }`.)*

Inspect the returned JSON report (`ok`, `error_count`, `warning_count`, `metrics`, `diagnostics[]`). If `ok == false`, fix every reported `code` using its `target_id` and `suggestion` (see remediation table in [references/ir-quickref.md](references/ir-quickref.md)), then re-validate until `ok == true` and `error_count == 0`.

### Step 3 — Render Artifacts (Light / Dark SVG, PNG, PDF)

```bash
specdraw render path/to/diagram.specdraw.yaml \
  --out-dir ./diagrams \
  --formats svg,png,pdf \
  --themes both
```

*(Or call MCP tool `specdraw_render` with `{ "source": "...", "out_dir": "./diagrams", "formats": ["svg", "png"], "themes": "both" }`.)*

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

Exposed MCP tools: `specdraw_schema`, `specdraw_init`, `specdraw_import`, `specdraw_validate`, `specdraw_render`.

## 4. Common Anti-Patterns to Avoid

- **Hallucinating unsupported keys** (e.g. `src`/`dst`, `style`, `x`/`y` on semantic nodes): Every struct uses `deny_unknown_fields`. Always use `from`/`to`, `tone`/`color`/`animated`, `kind`, and check `specdraw schema --kind <kind>` when unsure.
- **Marking every edge `kind: "main"`**: When everything is highlighted, nothing stands out. Reserve `main` for the primary happy path.
- **Stuffing prose into edge labels**: Keep edge labels terse (`<= 22` chars or concise verb phrases) so pill badges stay crisp and collision-free.
- **Omitting `corridor` on long skip/retry edges**: For edges jumping across 2+ layers or back to an earlier stage, hint `corridor: "left"` or `corridor: "right"` for clean outer routing.
- **Forgetting `meta.forbidden` neutrality**: When documenting cross-platform projects, avoid host-specific names (e.g., `M2 Max`) or placeholder captions (`示意图`).
- **Touching `overrides` during semantic edits**: Leave user-owned `overrides` untouched when updating `diagram`; the engine preserves matching IDs and only warns (`ORPHAN_OVERRIDE`) on deleted IDs.
