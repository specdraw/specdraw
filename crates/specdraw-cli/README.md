# `specdraw-cli` (`specdraw`)

Single-binary headless CLI and stdio **MCP Server** for **[SpecDraw](https://github.com/specdraw/specdraw)** — the Pure-Rust AI-native declarative engineering diagram engine.

Zero Node.js, zero Chromium, zero external process dependencies. Ships with bundled SIL OFL 1.1 Latin/CJK/Mono fonts so rendered **SVG, 2× PNG, and vector PDF** diagrams stay pixel-consistent across macOS, Linux, and Windows.

## Installation

```bash
cargo install specdraw-cli
```

Prebuilt single-binary archives for macOS, Linux, and Windows are also published on [GitHub Releases](https://github.com/specdraw/specdraw/releases).

## CLI Usage

```bash
# 1. Generate a zero-lint starter template (arch | mindmap | sequence | flowchart | class | er | state)
specdraw init --kind arch --slug order-platform --out order.specdraw.yaml

# 2. Import existing Mermaid diagrams (flowchart, sequence, mindmap, class, er, state)
specdraw import flow.mmd --from mermaid --out flow.specdraw.yaml --strict

# 3. Run layout + 8px A* orthogonal routing + all 8 deterministic geometric lint gates
specdraw validate order.specdraw.yaml --strict

# 4. Render SVG, 2x PNG, and vector PDF across themes (doc | light | dark | both | blueprint | academic | sketch | all)
specdraw render order.specdraw.yaml --out-dir ./exports --formats svg,png,pdf --themes both

# 5. Export Draft 2020-12 JSON Schema for the canonical IR v0.1 contract
specdraw schema --kind flowchart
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

Exposed MCP tools:
- `specdraw_schema` — export canonical IR v0.1 JSON Schema (full document or per diagram kind)
- `specdraw_init` — generate a valid zero-lint starter `.specdraw.yaml` / `.specdraw.json`
- `specdraw_import` — convert Mermaid sources into canonical IR with automatic 8-gate lint
- `specdraw_validate` — validate IR + layout + A\* routing + 8 geometric lint gates with structured remediation hints
- `specdraw_render` — render SVG / 2× PNG / vector PDF artifacts across themes

Pair with the open-source Agent Skill at [github.com/specdraw/specdraw/tree/main/skills/specdraw](https://github.com/specdraw/specdraw/tree/main/skills/specdraw).

## License

Released under the [MIT License](https://github.com/specdraw/specdraw/blob/main/LICENSE). Bundled fonts (`Inter`, `JetBrains Mono`, `Noto Sans SC` subset) are distributed under SIL OFL 1.1.
