#!/usr/bin/env bash
# SemVer baseline verification gate for `specdraw-core` (1.x stability contract).
#
# Usage:
#   ./scripts/check-semver.sh                        # auto-selects baseline (1.x on crates.io, or local self-baseline pre-1.0)
#   ./scripts/check-semver.sh --baseline-version 1.0.0
#   ./scripts/check-semver.sh --baseline-rev v1.0.0
#   ./scripts/check-semver.sh --baseline-root .

set -euo pipefail

if ! command -v cargo-semver-checks >/dev/null 2>&1; then
  echo "error: cargo-semver-checks is not installed." >&2
  echo "install: cargo install cargo-semver-checks --locked" >&2
  exit 1
fi

if [[ $# -gt 0 ]]; then
  exec cargo semver-checks check-release -p specdraw-core "$@"
fi

# Extract current workspace version from root Cargo.toml.
CRATE_VER="$(
  awk -F'"' '/^version = "/ { print $2; exit }' Cargo.toml
)"
MAJOR_VER="${CRATE_VER%%.*}"

# Once 1.0.0 is released (version > 1.0.0 or a 1.x git tag already exists), check
# against the latest published crates.io release; during the pre-1.0 -> 1.0.0
# stabilization transition, validate rustdoc JSON & rule execution against self.
if [[ "${MAJOR_VER}" =~ ^[0-9]+$ ]] && (( MAJOR_VER >= 1 )); then
  LATEST_V1_TAG="$(git tag -l 'v1.*' --sort=-v:refname | head -n 1 || true)"
  if [[ -n "${LATEST_V1_TAG}" ]]; then
    echo "Running cargo-semver-checks for specdraw-core against baseline tag ${LATEST_V1_TAG}..."
    exec cargo semver-checks check-release -p specdraw-core --baseline-rev "${LATEST_V1_TAG}"
  fi
fi

echo "No v1.x baseline tag present yet (current version: ${CRATE_VER}); verifying rustdoc JSON & semver-checks against local self-baseline..."
exec cargo semver-checks check-release -p specdraw-core --baseline-root .
