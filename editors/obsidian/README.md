# SpecDraw for Obsidian

Render declarative **SpecDraw** engineering diagrams directly inside Obsidian notes — **100% offline via Pure-Rust WebAssembly (`specdraw_core.wasm`)**, with zero external CLI, zero Chromium, zero telemetry, automatic Light/Dark theme synchronization, and one-click export to SVG, 2× PNG, editable DrawingML `.pptx`, and the online Playground.

---

## Features

- **Offline Pure-Rust WASM Rendering**: Renders ```` ```specdraw ````, ```` ```specdraw-yaml ````, and ```` ```specdraw-json ```` code blocks across all 9 SpecDraw diagram kinds (`arch`, `c4`, `gantt`, `mindmap`, `sequence`, `flowchart`, `class`, `er`, `state`) with **0 `<foreignObject>`** and full CJK + Latin + `` `mono` `` + `^{sup}`/`_{sub}` shaping.
- **Automatic Obsidian Light / Dark Sync**: Automatically switches between `editorial-light` and `editorial-dark` when Obsidian toggles themes (`css-change`), or lock any theme preset (`blueprint`, `academic`, `sketch`, `doc`) in Settings.
- **Block Toolbar & Right-Click Context Menu**:
  - **Copy SVG** — copy clean, standards-compliant pure SVG markup.
  - **Copy 2× PNG** — rasterize with bundled SIL OFL 1.1 `@font-face` fonts and copy Retina PNG directly to clipboard.
  - **Export PPTX** — compile a native editable DrawingML `.pptx` slide (PowerPoint / Keynote / WPS) directly into your Obsidian vault, completely offline.
  - **Open in Playground** — open the active diagram and theme in `https://specdraw.dev/playground/` via a compressed `#v=1` URL hash.
- **Desktop & Mobile Ready (`isDesktopOnly: false`)**: Uses Obsidian's Vault Adapter API exclusively (zero Node.js `fs` or Electron-only APIs).

---

## Usage

Write a ```` ```specdraw ```` fenced code block in any note:

````markdown
```specdraw
version: "1.0"
meta:
  title: "Order Service Architecture"
  subtitle: "Rendered offline in Obsidian via Pure-Rust WASM"
diagram:
  kind: flowchart
  direction: lr
  nodes:
    - id: api
      label: "API Gateway"
      tone: blue
    - id: svc
      label: "Order Service"
      subtitle: "`Rust` + `gRPC`"
      tone: teal
    - id: db
      label: "PostgreSQL"
      shape: database
      tone: purple
  edges:
    - from: api
      to: svc
      label: "CreateOrder"
      kind: main
    - from: svc
      to: db
      label: "INSERT"
      kind: main
```
````

---

## Local Build & Manual Installation

```bash
cd editors/obsidian
npm run build:all
node scripts/build.mjs --stage dist/specdraw
```

Copy `editors/obsidian/dist/specdraw/` into `<your-vault>/.obsidian/plugins/specdraw/` and enable **SpecDraw** in Obsidian Settings → Community Plugins.

---

## Privacy & Security

- Runs 100% locally in WebAssembly with zero telemetry and zero network calls (the only outbound navigation is when you explicitly click **Open in Playground**).
- Parses SVG strictly via `DOMParser` with defensive tree sanitization (zero `innerHTML`).

---

## License

MIT License — see [LICENSE](LICENSE). Bundled SIL OFL 1.1 fonts (`Inter`, `JetBrains Mono`, `Noto Sans SC`) remain under SIL OFL 1.1.
