#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
OUT_DIR="$ROOT_DIR/docs/showcase/svg"

resolve_target_dir() {
  if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
    printf '%s\n' "$CARGO_TARGET_DIR"
    return
  fi
  local detected
  detected="$(cargo metadata --manifest-path "$ROOT_DIR/Cargo.toml" --no-deps --format-version 1 2>/dev/null | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
  if [[ -n "$detected" ]]; then
    printf '%s\n' "$detected"
  else
    printf '%s\n' "$ROOT_DIR/target"
  fi
}

TARGET_DIR="$(resolve_target_dir)"
CLI_BIN="${SPECDRAW_CLI_BIN:-$TARGET_DIR/release/specdraw}"

if [[ ! -x "$CLI_BIN" || "${SPECDRAW_REBUILD_CLI:-0}" == "1" ]]; then
  echo "Building release specdraw CLI..."
  cargo build --manifest-path "$ROOT_DIR/Cargo.toml" --release -p specdraw-cli
  CLI_BIN="$TARGET_DIR/release/specdraw"
fi

mkdir -p "$OUT_DIR"

echo "Generating showcase SVGs into $OUT_DIR..."
"$CLI_BIN" render "$ROOT_DIR/fixtures/arch-engine.specdraw.yaml" --out-dir "$OUT_DIR" --stem arch-engine --formats svg --themes light > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/arch-engine.specdraw.yaml" --out-dir "$OUT_DIR" --stem arch-engine --formats svg --themes blueprint > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/arch-cloud-ai-icons.specdraw.yaml" --out-dir "$OUT_DIR" --stem arch-cloud-ai-icons --formats svg --themes both > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/c4-ecommerce-containers.specdraw.yaml" --out-dir "$OUT_DIR" --stem c4-ecommerce-containers --formats svg --themes light > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/gantt-release-roadmap.specdraw.yaml" --out-dir "$OUT_DIR" --stem gantt-release-roadmap --formats svg --themes light > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/mindmap-roadmap.specdraw.yaml" --out-dir "$OUT_DIR" --stem mindmap-roadmap --formats svg --themes sketch > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/sequence-self-heal.specdraw.yaml" --out-dir "$OUT_DIR" --stem sequence-self-heal --formats svg --themes light > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/flowchart-ecommerce.specdraw.yaml" --out-dir "$OUT_DIR" --stem flowchart-ecommerce --formats svg --themes light > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/class-order-domain.specdraw.yaml" --out-dir "$OUT_DIR" --stem class-order-domain --formats svg --themes academic > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/er-saas-billing.specdraw.yaml" --out-dir "$OUT_DIR" --stem er-saas-billing --formats svg --themes light > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/state-order-lifecycle.specdraw.yaml" --out-dir "$OUT_DIR" --stem state-order-lifecycle --formats svg --themes light > /dev/null

# Also generate Mermaid-imported showcase diagrams end-to-end.
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT
"$CLI_BIN" import "$ROOT_DIR/fixtures/mermaid/order-flow.mmd" --from mermaid --out "$TMP_DIR/mermaid-flow.specdraw.yaml" --strict > /dev/null
"$CLI_BIN" render "$TMP_DIR/mermaid-flow.specdraw.yaml" --out-dir "$OUT_DIR" --stem mermaid-imported-flow --formats svg --themes light > /dev/null

"$CLI_BIN" import "$ROOT_DIR/fixtures/mermaid/oauth-sequence.mmd" --from mermaid --out "$TMP_DIR/mermaid-seq.specdraw.yaml" --strict > /dev/null
"$CLI_BIN" render "$TMP_DIR/mermaid-seq.specdraw.yaml" --out-dir "$OUT_DIR" --stem mermaid-imported-sequence --formats svg --themes dark > /dev/null

echo "Generated $(ls -1 "$OUT_DIR"/*.svg | wc -l | tr -d ' ') pure-SVG showcase diagrams:"
ls -lh "$OUT_DIR"/*.svg
