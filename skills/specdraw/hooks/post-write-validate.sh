#!/usr/bin/env sh
# Portable AI Agent PostToolUse hook for SpecDraw IR files.
# Compatible with Claude Code, Antigravity, Cursor, and any JSON-stdin hook runner.
#
# Usage:
#   - Hook mode (stdin JSON with tool_input.file_path / tool_input.path / path):
#       sh skills/specdraw/hooks/post-write-validate.sh
#   - Direct file mode:
#       sh skills/specdraw/hooks/post-write-validate.sh path/to/diagram.specdraw.yaml
#
# Behavior:
#   - Ignores non-SpecDraw files cleanly (exit 0).
#   - Runs `specdraw validate "<file>" --strict` on `.specdraw.yaml`, `.specdraw.yml`,
#     `.specdraw.json`, and `.specdraw` files.
#   - Exits 2 (blocking / feedback exit code for Agent hooks) with structured JSON
#     diagnostics on stderr when validation fails so the agent self-heals immediately.
set -eu

FILE_PATH="${1:-}"
if [ -z "$FILE_PATH" ] && [ ! -t 0 ]; then
  PAYLOAD="$(cat)"
  # Extract file_path / path from hook JSON without requiring jq.
  FILE_PATH="$(printf '%s' "$PAYLOAD" | sed -nE 's/.*"file_path"[[:space:]]*:[[:space:]]*"([^"]+)".*/\1/p' | head -n 1)"
  if [ -z "$FILE_PATH" ]; then
    FILE_PATH="$(printf '%s' "$PAYLOAD" | sed -nE 's/.*"path"[[:space:]]*:[[:space:]]*"([^"]+)".*/\1/p' | head -n 1)"
  fi
fi

if [ -z "$FILE_PATH" ]; then
  exit 0
fi

case "$FILE_PATH" in
  *.specdraw.yaml|*.specdraw.yml|*.specdraw.json|*.specdraw)
    ;;
  *)
    exit 0
    ;;
esac

if [ ! -f "$FILE_PATH" ]; then
  exit 0
fi

if ! command -v specdraw >/dev/null 2>&1; then
  printf 'specdraw hook warning: `specdraw` binary not found in PATH; install via `cargo binstall specdraw-cli`.\n' >&2
  exit 0
fi

OUTPUT="$(specdraw validate "$FILE_PATH" --strict 2>&1)" && exit 0
STATUS=$?
printf 'SpecDraw strict validation failed for %s (exit %s). Fix every diagnostic and re-save (or run `specdraw validate "%s" --fix --in-place --strict`):\n%s\n' \
  "$FILE_PATH" "$STATUS" "$FILE_PATH" "$OUTPUT" >&2
exit 2
