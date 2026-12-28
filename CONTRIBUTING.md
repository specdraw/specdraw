# Contributing to SpecDraw

Thank you for your interest in contributing to **SpecDraw**! All SpecDraw source code, documentation, AI Agent Skill assets, WASM Playground, VS Code / Cursor extension, and Desktop Studio are open-sourced under the [MIT License](LICENSE).

---

## Repository Layout & Boundaries

Keep crate dependency directions strictly intact:

| Path | Role | Boundary |
| :--- | :--- | :--- |
| `crates/specdraw-core` | Declarative IR v0.1, 6 importers, `cosmic-text` shaper, 9 layouts, 33 pure-SVG icons, 8px A* orthogonal router, semantic diff, 21 lint rules, 5 WCAG-AA themes, SVG/PNG/PDF/PPTX/RGBA & WASM bridge | Zero GUI/Dioxus deps; must compile cleanly to `wasm32-unknown-unknown` |
| `crates/specdraw-cli` | Single-binary `specdraw` CLI & 8-tool stdio MCP server (`specdraw mcp`) | Zero Node.js / Chromium / external process deps |
| `crates/specdraw-studio` | Native bilingual Desktop App (Dioxus 0.7 + [`dioxus-shadcn`](https://github.com/dioxuspress/dioxus-ui)) | Interactive tweaks write only to `overrides`, never mutating semantic topology unexpectedly |
| `editors/vscode` | Zero-backend VS Code & Cursor TypeScript extension powered by `specdraw_core.wasm` | Strict nonce CSP, zero `'unsafe-eval'`, zero external CLI daemon |
| `playground/` | Zero-backend static WASM Playground | Strict no-`'unsafe-eval'` CSP, `< 4 MiB` WASM budget |
| `skills/specdraw` | Open-source AI Agent Skill (`SKILL.md`, quickref, 9 zero-lint examples, hooks) | Strictly synchronized with `specdraw-core` schema & CLI |

---

## Prerequisites

- **Rust `1.89+`** (`rustfmt`, `clippy`, and target `wasm32-unknown-unknown`: `rustup target add wasm32-unknown-unknown`)
- **Node.js `22+`** (for JS viewport/Playground/VS Code extension tests)
- **Optional**: `binaryen` (`wasm-opt`) when rebuilding `playground/dist/specdraw_core.wasm`
- **Linux desktop builds**: `pkg-config`, `libssl-dev`, `libgtk-3-dev`, `libwebkit2gtk-4.1-dev`, `libsoup-3.0-dev`, `libxdo-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`

---

## Engineering Rules

1. **Indentation**: 2 spaces across all languages, no tabs (enforced by `.editorconfig` and `rustfmt.toml`).
2. **No `unwrap()` / `expect()` in production Rust**: Workspace Clippy lints deny both. Handle errors via `?`, `match`/`if let`, `.ok_or*()`, or type-level invariants (tests & examples excepted).
3. **Zero `<foreignObject>` in SVG**: All text layout and wrapping must be computed via `cosmic-text` + `fontdb` into standard `<text>`/`<tspan>` primitives so CLI (`resvg`/`svg2pdf`), browsers, and Desktop `WKWebView` stay within `< 4px` parity.
4. **Zero high-frequency Rust IPC in Studio**: Pan, zoom, and drag previews run inside `crates/specdraw-studio/assets/viewport.js` via `setPointerCapture` + `requestAnimationFrame` + CSS `transform: matrix(...)`, committing once on `pointerup`.
5. **Red → Green verification for every lint rule**: Any new `specdraw-core::lint` rule must ship with a test proving a violating input triggers the diagnostic and a corrected input passes cleanly.
6. **Upstream `dioxus-ui` collaboration**: Generic workbench UI gaps found in `specdraw-studio` should be logged in [docs/DIOXUS_UI_FEEDBACK.md](docs/DIOXUS_UI_FEEDBACK.md) and contributed upstream to [dioxuspress/dioxus-ui](https://github.com/dioxuspress/dioxus-ui) rather than carrying fragile downstream hacks. Never put diagram-domain widgets into `dioxus-ui`.

---

## Mandatory Verification Gates

Before opening a pull request, run:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo check -p specdraw-core --target wasm32-unknown-unknown
cargo check -p specdraw-core --no-default-features --features wasm --target wasm32-unknown-unknown
node crates/specdraw-studio/tests/viewport_js_test.mjs
node playground/share_test.mjs
node playground/highlight_test.mjs
```

If you changed `crates/specdraw-core` (WASM ABI / schema / rendering) or `editors/vscode/`:

```bash
./playground/build-wasm.sh
npm ci --prefix editors/vscode
npm run build --prefix editors/vscode
npm test --prefix editors/vscode
```

---

## Branching & Commit Style

- Branch off latest `main` using `feat/<kebab-case>`, `fix/<kebab-case>`, or `docs/<kebab-case>`.
- Use Conventional Commits for the subject line (`<type>(<scope>): <imperative description>`, ≤ 72 chars, no trailing period).
- Keep pull requests focused and include a minimal `.specdraw.yaml` reproducer whenever fixing a layout, routing, or linting issue.

---

## License

By contributing to SpecDraw, you agree that your contributions will be licensed under the [MIT License](LICENSE).
