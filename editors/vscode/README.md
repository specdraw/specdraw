# SpecDraw for VS Code & Cursor

Zero-backend, Pure-Rust WebAssembly extension for authoring, importing, validating, and previewing **[SpecDraw](https://github.com/specdraw/specdraw)** engineering diagrams directly inside VS Code and Cursor.

- **Website & Live WASM Playground**: <https://specdraw.dev> · <https://specdraw.dev/playground/>
- **Source & Issues**: <https://github.com/specdraw/specdraw>

## Features

- **File & Markdown Fence Support**: Works on `*.specdraw.yaml`, `*.specdraw.yml`, `*.specdraw.json`, `*.specdraw`, and ```` ```specdraw ```` fenced code blocks inside Markdown (`*.md` / `*.mdx`).
- **JSON Schema Completions & Highlighting**: Automatically binds the canonical IR v1.0 Draft 2020-12 JSON Schema (`media/specdraw.schema.json`) to both JSON and YAML files (`redhat.vscode-yaml` compatible) and injects YAML syntax highlighting into Markdown ```` ```specdraw ```` blocks.
- **Live Line/Column Diagnostics**: Runs `specdraw_core.wasm` `wasm_validate` (`RenderTarget::LintOnly`) on every edit to surface exact line/column squiggles, `Did you mean` typo hints, AI semantic warnings (`DISCONNECTED_NODE`, `PLACEHOLDER_TEXT`, `INCOMPLETE_DECISION`, etc.), `MISSING_GLYPH` checks, and all 8 geometric quality gates.
- **Zero-Backend Side Preview**: Opens a strict-CSP side WebView (`Cmd/Ctrl+K V` or editor title icon) synced to VS Code's light/dark theme, with 60fps pan/zoom, click-node-to-jump-source, and one-click SVG / 2× PNG export.
- **Instant Format Conversion, 11-Source Import & Zero-Backend Visual Git Diff**: Convert IR losslessly between canonical YAML and pretty JSON (`specdraw.convertFormat`), import **Mermaid (8 kinds)**, **Terraform / OpenTofu (`.tf` / `.tf.json`)**, **GitHub Actions Workflows**, **Kubernetes manifests**, **Protobuf (`.proto`)**, **GraphQL SDL**, **SQL DDL**, **Prisma Schema**, **Docker Compose**, **`Cargo.toml` / `cargo metadata`**, or **OpenAPI 3.x** files (`specdraw.importSource`), or visually diff the active diagram/schema/IaC file against **Git HEAD** (`specdraw.diffWithGitHead`) or any file (`specdraw.diffWithFile`) with three-tone highlights and breaking-change badges — all in-process with zero external CLI daemon.

## Installation

- **VS Code Marketplace / Open VSX**: Search for **`SpecDraw`** (`specdraw.specdraw`) in VS Code or Cursor Extensions (auto-published on tagged releases when marketplace credentials are enabled).
- **Offline `.vsix` Package**: Download `specdraw-<version>.vsix` from [GitHub Releases](https://github.com/specdraw/specdraw/releases) and run `code --install-extension specdraw-<version>.vsix` (or `cursor --install-extension ...`).

## Commands

| Command | ID | Description |
| :--- | :--- | :--- |
| **SpecDraw: Open Side Preview** | `specdraw.openPreview` | Open live dual-theme SVG preview beside the editor (`Cmd/Ctrl+K V`) |
| **SpecDraw: Validate & Show Topology Summary** | `specdraw.validateDocument` | Run full IR + semantic + geometric lint and print topology summary |
| **SpecDraw: Convert Format (YAML <-> JSON)** | `specdraw.convertFormat` | Losslessly convert active IR file (or Markdown fence) between YAML and JSON |
| **SpecDraw: Import Source to SpecDraw IR** | `specdraw.importSource` | Auto-detect and import Mermaid / Terraform / GitHub Actions / K8s / Protobuf / GraphQL / SQL / Prisma / Compose / Cargo / OpenAPI into a new `.specdraw.yaml` tab |
| **SpecDraw: Visual Diff with Git HEAD** | `specdraw.diffWithGitHead` | Zero-CLI three-tone visual diff between Git `HEAD` and the active diagram/schema file |
| **SpecDraw: Visual Diff with Another File...** | `specdraw.diffWithFile` | Pick a baseline file and render a three-tone visual architecture diff beside the editor |
| **SpecDraw: Export Active Diagram as SVG** | `specdraw.exportSvg` | Save rendered pure SVG to disk |
| **SpecDraw: Export Active Diagram as PNG (2x)** | `specdraw.exportPng` | Rasterize font-consistent 2× PNG in the preview WebView and save to disk |

## Build, Test & Package Locally

```bash
cd editors/vscode
npm install
npm run build   # syncs specdraw_core.wasm, bundled fonts, schema, LICENSE & notices + compiles TypeScript
npm test        # runs real WASM bridge, format/import, fence, locator, diagnostics & CSP tests
npm run package # builds a local .vsix package via @vscode/vsce
```

## License

Released under the [MIT License](LICENSE). Bundled preview/measurement fonts (`Inter`, `JetBrains Mono`, `Noto Sans SC` subset) are distributed under the SIL Open Font License 1.1 — see [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
