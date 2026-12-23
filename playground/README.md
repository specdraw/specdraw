# `diagram-arch` Zero-Backend WASM Browser Playground

Runs the exact same Pure-Rust `diagram-core` engine (IR parser, Mermaid one-way importer, `cosmic-text` shaper, all 7 diagram layouts `arch`/`mindmap`/`sequence`/`flowchart`/`class`/`er`/`state`, 8px A* orthogonal router, 8-gate geometric linter, 5 WCAG-AA themes, and pure-SVG emitter) directly inside any modern browser with **zero backend** and **zero `'unsafe-eval'`**.

## Build & Run

```bash
chmod +x playground/build-wasm.sh
./playground/build-wasm.sh
python3 -m http.server 8080 --directory playground
# Open http://localhost:8080
```

## Hosting Integration (`dioxuspress.dev`)

The static output under `playground/` (`index.html` + `dist/diagram_core.wasm` + 5 bundled SIL OFL 1.1 fonts + `dist/examples/*.darch.yaml`) requires no server-side execution and strictly conforms to no-`'unsafe-eval'` CSP headers, so it can be served directly from GitHub Pages or mounted as a static route under `dioxuspress.dev`.
