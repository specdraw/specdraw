# Obsidian Community Plugin Release Checklist (`specdraw`)

This checklist tracks automated verification and submission to [`obsidianmd/obsidian-releases`](https://github.com/obsidianmd/obsidian-releases).

## 1. Automated Pre-Flight Checks

1. Build `specdraw_core.wasm` (`wasm,export-pptx`), sync fonts, and bundle `main.js`:
   ```bash
   cd editors/obsidian
   npm run build:all
   node scripts/build.mjs --stage dist/specdraw
   ```
2. Run the automated plugin test suite:
   ```bash
   node editors/obsidian/test/plugin.test.mjs
   ```
   Verifies:
   - Real `specdraw_core.wasm` zero-host-import ABI (`wasm_render`, `wasm_validate`, `wasm_export_pptx`).
   - Offline rendering across `arch`, `flowchart`, `sequence`, and CJK + `^{sup}`/`_{sub}` diagrams with **0 `<foreignObject>`**.
   - Dual-theme switching (`theme-light` -> `editorial-light` `#FFFFFF` vs `theme-dark` -> `editorial-dark` `#0B1120`) and live `css-change` re-rendering.
   - Real editable DrawingML `.pptx` export (PKZIP `PK\x03\x04` signature + `ppt/slides/slide1.xml` + `[Content_Types].xml` + vault save uniqueness).
   - Playground URL hash round-trip parity with `playground/share.mjs` (`decodeShareHash`).
   - Zero `innerHTML`, zero global `app`, zero `console.log`, SVG `<script>`/`<foreignObject>`/`onclick` sanitization, and accessible `role="toolbar"` / `role="status"` DOM.
   - `manifest.json` & `versions.json` compliance with `ObsidianReviewBot` rules.

## 2. GitHub Release & `obsidian-releases` PR

1. Create a dedicated plugin release repository (or standalone GitHub Release tag matching `manifest.json` `version` **without** leading `v`, e.g. `0.1.0`) containing:
   - `main.js`
   - `manifest.json`
   - `styles.css`
   - `specdraw_core.wasm` + `fonts/` (note: for Obsidian's built-in 3-file downloader `main.js`/`manifest.json`/`styles.css`, verify whether to ship `.wasm` as a release asset loaded on first run or inline/bundle in a companion asset loader before submitting the public listing PR; document clearly in `README.md`).
2. Confirm `manifest.json` checks:
   - `id`: `"specdraw"` (lowercase letters only, does not contain `"obsidian"`, does not end with `"plugin"`).
   - `description`: sentence case, ≤ 250 chars, ends with `.`, no emojis.
   - `isDesktopOnly`: `false` (verified zero Node.js `fs`/`path`/Electron imports).
3. Open PR to `obsidianmd/obsidian-releases` adding entry to `community-plugins.json`:
   ```json
   {
     "id": "specdraw",
     "name": "SpecDraw",
     "author": "SpecDraw Contributors",
     "description": "Render declarative SpecDraw architecture, UML, ER, C4, Gantt, and flowchart diagrams offline with Pure-Rust WebAssembly, auto light/dark theming, and editable PPTX export.",
     "repo": "specdraw/obsidian-specdraw"
   }
   ```
4. Pass `ObsidianReviewBot` checks and smoke-test in live Obsidian Desktop (macOS/Linux/Windows) + Obsidian Mobile (iOS/Android) in both Light and Dark themes.
