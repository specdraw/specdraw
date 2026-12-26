<p align="left">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="../assets/brand/specdraw-logo-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="../assets/brand/specdraw-logo-light.svg" />
    <img alt="SpecDraw" src="../assets/brand/specdraw-logo-light.svg" width="320" />
  </picture>
</p>

# SpecDraw Zero-Backend WASM Browser Playground

Runs the exact same Pure-Rust `specdraw-core` engine (IR parser, Mermaid one-way importer, `cosmic-text` shaper, all 9 diagram layouts `arch`/`c4`/`gantt`/`mindmap`/`sequence`/`flowchart`/`class`/`er`/`state`, cloud-native semantic shapes, 8px A* orthogonal router, 8-gate geometric linter, 5 WCAG-AA themes, and pure-SVG emitter) directly inside any modern browser with **zero backend** and **zero `'unsafe-eval'`**.

## Build & Run

```bash
chmod +x playground/build-wasm.sh
./playground/build-wasm.sh
python3 -m http.server 8080 --directory playground
# Open http://localhost:8080
```

## Static Hosting (GitHub Pages / Static CDN)

The static output under `playground/` (`index.html` + `dist/specdraw_core.wasm` + 5 bundled SIL OFL 1.1 fonts + `dist/examples/*.specdraw.yaml`) requires no server-side execution and strictly conforms to no-`'unsafe-eval'` CSP headers, so it can be served directly from GitHub Pages or any static CDN.
