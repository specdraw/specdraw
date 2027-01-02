#!/usr/bin/env bash
# Builds `packages/typst/specdraw_typst.wasm` (`--no-default-features --features typst-wasm`)
# with `wasm-release` + `wasm-opt -Oz`, checks Typst Universe size budget (< 15 MiB),
# and optionally stages a clean Typst Universe submission directory.
#
# Usage:
#   ./packages/typst/build-wasm.sh
#   ./packages/typst/build-wasm.sh --stage-universe packages/typst/dist/specdraw-0.1.0

set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/../.." && pwd)"
PKG_DIR="$ROOT_DIR/packages/typst"
STAGE_DIR=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --stage-universe)
      STAGE_DIR="${2:?missing directory path after --stage-universe}"
      shift 2
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
  TARGET_DIR="$CARGO_TARGET_DIR"
else
  TARGET_DIR="$(cargo metadata --manifest-path "$ROOT_DIR/Cargo.toml" --no-deps --format-version 1 | sed -nE 's/.*"target_directory":"([^"]+)".*/\1/p')"
  TARGET_DIR="${TARGET_DIR:-$ROOT_DIR/target}"
fi

echo "Building specdraw-core Typst WASM plugin (typst-wasm, wasm-release)..."
cargo rustc \
  --manifest-path "$ROOT_DIR/Cargo.toml" \
  --target-dir "$TARGET_DIR" \
  -p specdraw-core \
  --no-default-features \
  --features typst-wasm \
  --profile wasm-release \
  --target wasm32-unknown-unknown \
  --crate-type cdylib

WASM_RAW="$TARGET_DIR/wasm32-unknown-unknown/wasm-release/specdraw_core.wasm"
WASM_OUT="$PKG_DIR/specdraw_typst.wasm"

if command -v wasm-opt >/dev/null 2>&1; then
  # Note: Typst 0.15's `wasmi 1.0.9` hits a register-translator panic on `-O2`/`-Os`/`-Oz`
  # branch-fusion patterns in large WASM functions (`BranchI32AndImm16`). `-O1` trims ~330 KiB
  # safely while keeping 100% compatibility with Typst's `wasmi` engine.
  echo "Optimizing with wasm-opt -O1 (Typst wasmi-safe)..."
  wasm-opt -O1 \
    --strip-debug \
    --strip-producers \
    --enable-bulk-memory \
    --enable-sign-ext \
    --enable-nontrapping-float-to-int \
    "$WASM_RAW" -o "$WASM_OUT"
else
  echo "warning: wasm-opt not found; copying unoptimized WASM binary" >&2
  cp "$WASM_RAW" "$WASM_OUT"
fi

RAW_BYTES="$(wc -c < "$WASM_OUT" | tr -d ' ')"
GZIP_BYTES="$(gzip -9 -c "$WASM_OUT" | wc -c | tr -d ' ')"
LIMIT_BYTES=$((15 * 1024 * 1024))

echo "Built $WASM_OUT:"
echo "  raw:  ${RAW_BYTES} bytes ($(awk -v b="$RAW_BYTES" 'BEGIN { printf "%.2f MiB", b / 1048576 }'))"
echo "  gzip: ${GZIP_BYTES} bytes ($(awk -v b="$GZIP_BYTES" 'BEGIN { printf "%.2f MiB", b / 1048576 }'))"

if (( RAW_BYTES > LIMIT_BYTES )); then
  echo "error: specdraw_typst.wasm exceeds Typst Universe 15 MiB limit (${RAW_BYTES} > ${LIMIT_BYTES})" >&2
  exit 1
fi

if [[ -n "$STAGE_DIR" ]]; then
  rm -rf "$STAGE_DIR"
  mkdir -p "$STAGE_DIR"
  cp "$PKG_DIR/typst.toml" "$STAGE_DIR/"
  cp "$PKG_DIR/lib.typ" "$STAGE_DIR/"
  cp "$PKG_DIR/README.md" "$STAGE_DIR/"
  cp "$PKG_DIR/LICENSE" "$STAGE_DIR/"
  cp "$WASM_OUT" "$STAGE_DIR/specdraw_typst.wasm"
  echo "Staged Typst Universe bundle in $STAGE_DIR:"
  ls -lh "$STAGE_DIR"
fi
