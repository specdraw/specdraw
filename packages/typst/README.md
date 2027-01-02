# SpecDraw for Typst (`@preview/specdraw`)

Native pure-Rust engineering diagram rendering directly inside **Typst 0.13+** via WebAssembly (`plugin("specdraw_typst.wasm")`) — **zero CLI, zero Chromium, zero Node.js, zero `<foreignObject>`**.

Author declarative `.specdraw.yaml` / `.specdraw.json` diagrams (or import Mermaid, SQL DDL, Kubernetes YAML, OpenAPI, Prisma, Protobuf, GraphQL, Docker Compose, or `Cargo.toml`) and compile straight to crisp vector PDFs with native `^{sup}` / `_{sub}` math typography, inline `` `code` `` spans, CJK + Latin shaping, and 8 deterministic geometric lint gates.

---

## Features

- **9 Engineering Diagram Kinds**: `arch` (12-column layered swimlanes), `c4`, `gantt`, `mindmap`, `sequence`, `flowchart`, `class`, `er`, `state`.
- **Zero `<foreignObject>` Pure Vector SVG**: Renders cleanly into Typst vector PDFs with selectable text, sharp arrows, and built-in pure-SVG cloud/tech icons.
- **Academic & Bilingual Typography**: Native `^{sup}` / `_{sub}` inline script shaping, `` `mono` `` code spans, and full Latin + Greek + math + CJK/Kana/Hangul metrics out of the box (no external font download required; optional custom `fonts: (...)` supported).
- **5 Built-in Themes**: `editorial-light` (`light`), `editorial-dark` (`dark`), `blueprint`, `academic`, `sketch`, plus per-diagram `tokens` overrides.
- **Direct Code/Schema Import & Visual Diff**: Render Mermaid / SQL / K8s / OpenAPI / Prisma / Protobuf / GraphQL directly with `#specdraw.import-diagram(...)`, or embed three-tone visual architecture diffs (`#specdraw.diff(...)`) right inside RFCs and papers.
- **Deterministic Quality Gates**: Set `strict: true` to turn overlapping labels, aspect-ratio drift, or disconnected nodes into compile-time Typst errors, or inspect structured diagnostics via `#specdraw.validate(...)`.

---

## Quick Start

### 1. Fenced ```` ```specdraw ```` Blocks (Recommended)

```typst
#import "@preview/specdraw:0.1.0"
#show: specdraw.init.with(theme: "academic", width: 100%)

```specdraw
version: "1.0"
meta:
  title: "Transformer Attention O(n^{2}·d)"
  subtitle: "Pure-vector Typst rendering · `softmax` · QK^{T}/√d_{k} · V"
diagram:
  kind: flowchart
  direction: lr
  nodes:
    - id: qkv
      label: "Linear Projection Q, K, V"
      subtitle: "x_{i} -> R^{d}"
    - id: attn
      label: "Scaled Dot-Product"
      subtitle: "score_{i,j} = q_{i}·k_{j}^{T}"
    - id: ffn
      label: "Feed-Forward FFN"
      subtitle: "`GeLU(xW1)W2` · O(n·d^{2})"
  edges:
    - from: qkv
      to: attn
      label: "H_{head} heads"
      kind: main
    - from: attn
      to: ffn
      label: "Residual + LN"
      kind: main
```
```

### 2. Explicit Function Calls

```typst
#import "@preview/specdraw:0.1.0"

// Render YAML or JSON string / file / raw block
#specdraw.render(
  read("architecture.specdraw.yaml"),
  theme: "editorial-light",
  width: 100%,
)

// Import Mermaid, SQL DDL, Kubernetes, OpenAPI, Prisma, Protobuf, or GraphQL
#specdraw.import-diagram(
  ```mermaid
  flowchart LR
    Client[Web App] ==> Gateway[API Gateway]
    Gateway --> DB[(PostgreSQL)]
  ```,
  from: "mermaid",
  enhance: true,
  theme: "academic",
  width: 90%,
)

// Render a three-tone semantic visual diff between two versions
#specdraw.diff(
  read("v1.specdraw.yaml"),
  read("v2.specdraw.yaml"),
  theme: "editorial-light",
  width: 100%,
)

// Inspect deterministic lint metrics as a Typst dictionary
#let report = specdraw.validate(read("architecture.specdraw.yaml"))
#assert(report.ok)
```

---

## API Reference

| Function | Description |
| :--- | :--- |
| `render(source, ..)` | Renders SpecDraw YAML/JSON (or `format: "mermaid"\|"sql"\|...`) as a native vector Typst `#image`. |
| `render-svg(source, ..)` | Same as `render`, returning raw UTF-8 SVG `bytes`. |
| `import-diagram(source, from: "auto", enhance: true, as-kind: "auto", ..)` | Shorthand to convert & render external diagram/schema/infra formats. |
| `diff(old-source, new-source, ..)` | Computes semantic topology diff and renders a three-tone highlighted vector `#image`. |
| `diff-svg(old-source, new-source, ..)` | Same as `diff`, returning raw UTF-8 SVG `bytes`. |
| `validate(source)` | Runs IR validation + all 8 geometric lint gates (`LintOnly`) and returns a Typst `dictionary`. |
| `init(lang: "specdraw", ..)` | Document-level `#show:` rule that automatically renders ```` ```specdraw ```` raw blocks. |

### Common Options

- `theme`: `auto` (keep document theme) | `"editorial-light"` | `"light"` | `"editorial-dark"` | `"dark"` | `"blueprint"` | `"academic"` | `"sketch"`
- `tokens`: optional dictionary overriding theme colors (`bg`, `surface`, `ink`, `muted`, `border`, `accent`)
- `strict`: `bool` (default `false`) — when `true`, lint warnings also fail compilation with actionable diagnostics
- `font` / `cjk-font` / `mono-font`: optional font family names prepended to SVG `<tspan>` stacks (e.g. `font: "New Computer Modern"` or `font: "Inter"`)
- `fonts`: optional array of raw `.ttf`/`.otf` `bytes` (`fonts: (read("Inter-Regular.ttf", encoding: none), ...)`) for custom sub-pixel `cosmic-text` box sizing inside WASM
- `width`, `height`, `fit`, `alt`: forwarded directly to Typst's `#image(...)`

---

## Fonts & CJK Notes

- Inside WASM, SpecDraw ships a compact (~4 KiB) built-in metrics-only font model covering Latin, Greek, math symbols, monospace, and 40,000+ CJK/Kana/Hangul characters so layout boxes never collapse or clip.
- When Typst rasterizes or embeds the SVG into PDF, it resolves fonts from your Typst font search paths (`--font-path` or host system fonts). For identical cross-OS typography with SpecDraw's CLI/Studio, pass `--font-path` pointing to SIL OFL 1.1 `Inter`, `JetBrains Mono`, and `Noto Sans SC`, or match your paper's body font with `font: "New Computer Modern"`.

---

## License

MIT License — see [LICENSE](LICENSE). Built from [specdraw/specdraw](https://github.com/specdraw/specdraw).
