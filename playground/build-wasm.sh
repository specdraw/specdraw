#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DIST_DIR="$ROOT_DIR/playground/dist"
if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
  TARGET_DIR="$CARGO_TARGET_DIR"
else
  TARGET_DIR="$(cargo metadata --manifest-path "$ROOT_DIR/Cargo.toml" --no-deps --format-version 1 | sed -nE 's/.*"target_directory":"([^"]+)".*/\1/p')"
  TARGET_DIR="${TARGET_DIR:-$ROOT_DIR/target}"
fi

mkdir -p "$DIST_DIR/fonts" "$DIST_DIR/examples"

echo "Building specdraw-core WASM (no bundled-fonts, pure Rust SVG core)..."
cargo rustc \
  --manifest-path "$ROOT_DIR/Cargo.toml" \
  --target-dir "$TARGET_DIR" \
  -p specdraw-core \
  --no-default-features \
  --features wasm \
  --release \
  --target wasm32-unknown-unknown \
  --crate-type cdylib

WASM_RAW="$TARGET_DIR/wasm32-unknown-unknown/release/specdraw_core.wasm"
WASM_OUT="$DIST_DIR/specdraw_core.wasm"

if command -v wasm-opt >/dev/null 2>&1; then
  echo "Optimizing with wasm-opt -Oz..."
  wasm-opt -Oz --enable-bulk-memory --enable-sign-ext --enable-nontrapping-float-to-int "$WASM_RAW" -o "$WASM_OUT"
else
  cp "$WASM_RAW" "$WASM_OUT"
fi

cp "$ROOT_DIR"/crates/specdraw-core/assets/fonts/*.ttf "$DIST_DIR/fonts/"
cp "$ROOT_DIR"/crates/specdraw-core/assets/fonts/*.otf "$DIST_DIR/fonts/"
cp "$ROOT_DIR"/fixtures/*.specdraw.yaml "$DIST_DIR/examples/"

echo "Done! Artifacts in $DIST_DIR:"
ls -lh "$WASM_OUT"
echo "Serve locally: python3 -m http.server 8080 --directory \"$ROOT_DIR/playground\""
