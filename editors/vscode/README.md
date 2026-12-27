# SpecDraw for VS Code & Cursor (`editors/vscode/`)

Zero-backend, Pure-Rust WebAssembly extension for authoring and previewing SpecDraw diagrams right inside VS Code and Cursor.

## Features

- **File & Fence Support**: Works on `*.specdraw.yaml`, `*.specdraw.yml`, `*.specdraw.json`, `*.specdraw`, and ```` ```specdraw ```` fenced code blocks inside Markdown (`*.md` / `*.mdx`).
- **JSON Schema Completions**: Automatically binds the canonical IR v0.1 JSON Schema (`media/specdraw.schema.json`) to both JSON and YAML files (`redhat.vscode-yaml` compatible) plus injects YAML syntax highlighting into Markdown ```` ```specdraw ```` blocks.
- **Live Line/Column Diagnostics**: Runs `specdraw_core.wasm` `wasm_validate` (`RenderTarget::LintOnly`) on every edit to surface exact line/column squiggles, `Did you mean` typo hints, AI semantic warnings (`DISCONNECTED_NODE`, `PLACEHOLDER_TEXT`, `INCOMPLETE_DECISION`, etc.), and all 8 geometric quality gates.
- **Zero-Backend Side Preview**: Opens a strict-CSP side WebView (`Cmd/Ctrl+K V` or editor title icon) synced to VS Code's light/dark theme, with smooth pan/zoom, click-node-to-jump-source, and one-click SVG export.

## Build, Test & Package Locally

```bash
cd editors/vscode
npm install
npm run build   # syncs specdraw_core.wasm, bundled fonts & schema + compiles TypeScript
npm test        # runs real WASM bridge, fence, locator, diagnostics & CSP tests
npm run package # builds a local .vsix package via @vscode/vsce
```
