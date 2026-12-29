<p align="left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/brand/specdraw-logo-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="../assets/brand/specdraw-logo-light.svg" />
    <img alt="SpecDraw" src="../assets/brand/specdraw-logo-light.svg" width="320" />
  </picture>
</p>

# SpecDraw Zero-Backend WASM Browser Playground

**Live Website & Playground:** <https://specdraw.dev> · <https://specdraw.dev/playground/>

Runs the exact same Pure-Rust `specdraw-core` engine (IR parser, Mermaid one-way importer, `cosmic-text` shaper, all 9 diagram layouts `arch`/`c4`/`gantt`/`mindmap`/`sequence`/`flowchart`/`class`/`er`/`state`, cloud-native semantic shapes, 8px A* orthogonal router, 8-gate geometric linter, 5 WCAG-AA themes, and pure-SVG emitter) directly inside any modern browser with **zero backend** and **zero `'unsafe-eval'`**.

- **Compact WASM Bundle**: `specdraw_core.wasm` compiles with `--no-default-features --features wasm --profile wasm-release` + `wasm-opt -Oz` (~`2.87 MiB` raw / `1.01 MiB` gzip, zero host imports, including zero-render `wasm_validate`) with parallel `WebAssembly.instantiateStreaming` cold start.
- **Zero-Dependency Code Editor & UX**: Live YAML / JSON / 8-dialect Mermaid syntax highlighting (`highlight.mjs`), line numbers, structured line/column/`Did you mean` error diagnostics & jump, click-node-to-locate source, lossless YAML ↔ JSON toggle (`wasm_convert_format`), drag-and-drop local files (`.specdraw.yaml` / `.specdraw.json` / `.specdraw` / `.mmd`), resizable split pane, light/dark UI + diagram-adaptive canvas stage, and EN/中文 toggle (`i18n.mjs`).
- **Zero-Backend Shareable Links**: Click **Share** to deflate-compress (`CompressionStream('deflate-raw')` + base64url, with uncompressed UTF-8 fallback and a 128 KiB decompression cap) the active IR, theme, and flow mode into the URL hash fragment (`#v=1&z=...`) — no server storage required.

## Build & Run

```bash
chmod +x playground/build-wasm.sh
./playground/build-wasm.sh
node playground/share_test.mjs
node playground/highlight_test.mjs
python3 -m http.server 8080 --directory playground
# Open http://localhost:8080
```

## Static Hosting (GitHub Pages / Static CDN)

The static output under `playground/` (`index.html` + `share.mjs` + `highlight.mjs` + `i18n.mjs` + `dist/specdraw_core.wasm` + 5 bundled SIL OFL 1.1 fonts + `dist/examples/*.specdraw.yaml`) requires no server-side execution and strictly conforms to no-`'unsafe-eval'` CSP headers. `.github/workflows/pages.yml` automatically builds and deploys the live playground to GitHub Pages on `main` and release tags.
