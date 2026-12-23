# `diagram-arch` Zero-Backend WASM Browser Playground

Runs the exact same Pure-Rust `diagram-core` engine (IR parser, `cosmic-text` shaper, `arch`/`mindmap`/`sequence`/`flowchart` layouts, 8px A* orthogonal router, 8-gate geometric linter, and pure-SVG emitter) directly inside any modern browser with **zero backend** and **zero `'unsafe-eval'`**.

## Build & Run

```bash
chmod +x playground/build-wasm.sh
./playground/build-wasm.sh
python3 -m http.server 8080 --directory playground
# Open http://localhost:8080
```
