# Typst Universe (`@preview/specdraw`) Release Checklist

This checklist tracks reproducible packaging and submission of `@preview/specdraw` to the official [`typst/packages`](https://github.com/typst/packages) registry.

## 1. Pre-Flight Verification (Local)

1. Build and optimize `specdraw_typst.wasm` from the tagged commit:
   ```bash
   ./packages/typst/build-wasm.sh --stage-universe packages/typst/dist/specdraw-0.1.0
   ```
2. Verify bundle constraints:
   - `specdraw_typst.wasm` raw size `< 15 MiB` (target `< 4 MiB` raw / `< 1.3 MiB` gzipped).
   - `specdraw_typst.wasm` imports ONLY `typst_env` (`wasm_minimal_protocol_write_args_to_buffer`, `wasm_minimal_protocol_send_result_to_host`) — zero WASI, zero JS imports.
   - Staged directory contains ONLY: `typst.toml`, `lib.typ`, `README.md`, `LICENSE`, `specdraw_typst.wasm` (no `examples/`, `test.mjs`, `build-wasm.sh`, or temp files).
3. Run the automated Typst end-to-end regression suite:
   ```bash
   node packages/typst/test.mjs
   ```
   Confirms:
   - All examples (`arch`, `flowchart`, `sequence`, `academic-model`, `showcase`) compile cleanly to vector PDF & PNG with `typst compile` (zero CLI, zero Chromium).
   - `^{sup}` / `_{sub}`, `` `mono` ``, and mixed CJK + English render with zero `<foreignObject>` and zero `MISSING_GLYPH`.
   - `import-diagram` (Mermaid), `diff` (visual diff), `validate` (JSON dictionary), custom `fonts: (...)` pack, and `strict: true` red→green lint enforcement all pass.
4. Confirm workspace gates & `1.x` SemVer stability:
   ```bash
   cargo fmt --all -- --check
   cargo clippy --workspace --all-targets -- -D warnings
   cargo clippy -p specdraw-core --features typst-wasm --all-targets -- -D warnings
   cargo test --workspace
   cargo test -p specdraw-core --features typst-wasm
   ./scripts/check-semver.sh
   ```

## 2. Typst Universe Submission (`typst/packages`)

1. Fork `https://github.com/typst/packages` and branch `specdraw-0.1.0`.
2. Copy the staged bundle into `packages/preview/specdraw/0.1.0/`:
   ```bash
   mkdir -p ../typst-packages/packages/preview/specdraw/0.1.0
   cp -R packages/typst/dist/specdraw-0.1.0/* ../typst-packages/packages/preview/specdraw/0.1.0/
   ```
3. Verify local `@preview` resolution with Typst CLI:
   ```bash
   typst compile --package-path ../typst-packages/packages packages/typst/examples/showcase.typ /tmp/specdraw-universe-check.pdf
   ```
4. Open PR against `typst/packages` titled `specdraw:0.1.0` with:
   - Link to exact Git tag & commit SHA in `https://github.com/specdraw/specdraw`
   - Exact reproducible build command (`./packages/typst/build-wasm.sh` + Rust & `wasm-opt` versions + `shasum -a 256 specdraw_typst.wasm`)
   - License confirmation (`MIT`, zero bundled third-party font binaries — clean-room metrics-only synthesis)
5. After merge, verify live installation:
   - `typst compile` a scratch document with `#import "@preview/specdraw:0.1.0"`
   - Confirm `https://typst.app/universe/package/specdraw` renders README cleanly.
