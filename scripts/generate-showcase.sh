#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
OUT_DIR="$ROOT_DIR/docs/showcase/svg"
CLI_BIN="${DIAGRAM_CLI_BIN:-$ROOT_DIR/target/release/diagram-cli}"

if [[ ! -x "$CLI_BIN" ]]; then
  echo "Building release diagram-cli..."
  cargo build --manifest-path "$ROOT_DIR/Cargo.toml" --release -p diagram-cli
  CLI_BIN="$ROOT_DIR/target/release/diagram-cli"
fi

mkdir -p "$OUT_DIR"

echo "Generating showcase SVGs into $OUT_DIR..."
"$CLI_BIN" render "$ROOT_DIR/fixtures/arch-engine.darch.yaml" --out-dir "$OUT_DIR" --stem arch-engine --formats svg --themes light > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/arch-engine.darch.yaml" --out-dir "$OUT_DIR" --stem arch-engine --formats svg --themes blueprint > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/mindmap-roadmap.darch.yaml" --out-dir "$OUT_DIR" --stem mindmap-roadmap --formats svg --themes sketch > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/sequence-self-heal.darch.yaml" --out-dir "$OUT_DIR" --stem sequence-self-heal --formats svg --themes light > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/flowchart-ecommerce.darch.yaml" --out-dir "$OUT_DIR" --stem flowchart-ecommerce --formats svg --themes light > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/class-order-domain.darch.yaml" --out-dir "$OUT_DIR" --stem class-order-domain --formats svg --themes academic > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/er-saas-billing.darch.yaml" --out-dir "$OUT_DIR" --stem er-saas-billing --formats svg --themes light > /dev/null
"$CLI_BIN" render "$ROOT_DIR/fixtures/state-order-lifecycle.darch.yaml" --out-dir "$OUT_DIR" --stem state-order-lifecycle --formats svg --themes light > /dev/null

# Also generate Mermaid-imported showcase diagrams end-to-end.
TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT
"$CLI_BIN" import "$ROOT_DIR/fixtures/mermaid/order-flow.mmd" --from mermaid --out "$TMP_DIR/mermaid-flow.darch.yaml" --strict > /dev/null
"$CLI_BIN" render "$TMP_DIR/mermaid-flow.darch.yaml" --out-dir "$OUT_DIR" --stem mermaid-imported-flow --formats svg --themes light > /dev/null

"$CLI_BIN" import "$ROOT_DIR/fixtures/mermaid/oauth-sequence.mmd" --from mermaid --out "$TMP_DIR/mermaid-seq.darch.yaml" --strict > /dev/null
"$CLI_BIN" render "$TMP_DIR/mermaid-seq.darch.yaml" --out-dir "$OUT_DIR" --stem mermaid-imported-sequence --formats svg --themes dark > /dev/null

echo "Generated $(ls -1 "$OUT_DIR"/*.svg | wc -l | tr -d ' ') pure-SVG showcase diagrams:"
ls -lh "$OUT_DIR"/*.svg
