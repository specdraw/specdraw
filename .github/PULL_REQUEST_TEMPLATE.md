## Summary

<!-- Briefly describe what changed and why. -->

## Changes

- 

## Verification

- [ ] `cargo fmt --all -- --check`
- [ ] `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `cargo check -p specdraw-core --target wasm32-unknown-unknown`
- [ ] `cargo check -p specdraw-core --no-default-features --features wasm --target wasm32-unknown-unknown`
- [ ] `node crates/specdraw-studio/tests/viewport_js_test.mjs`
- [ ] `node playground/share_test.mjs && node playground/highlight_test.mjs`
- [ ] VS Code extension (`npm run build --prefix editors/vscode && npm test --prefix editors/vscode`) — if touched
- [ ] Any new lint rule includes red → green reverse-verification tests

## Screenshots / Visual Check (if rendering or UI changed)

<!-- Attach before/after SVG/PNG or Desktop Studio screenshots if applicable. -->
