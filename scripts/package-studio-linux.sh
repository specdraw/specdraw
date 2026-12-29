#!/usr/bin/env bash
set -euo pipefail

# Deterministic Linux Desktop archive packager for SpecDraw.
# Produces `SpecDraw-<target>.tar.gz` containing the `specdraw-desktop` binary
# (avoiding PATH collision with the headless `specdraw` CLI), `.desktop` launcher
# entry, high-res PNG + Pure-SVG icons, LICENSE, and README.md.

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
BINARY_PATH=""
TARGET_TRIPLE="x86_64-unknown-linux-gnu"
OUT_DIR="${ROOT_DIR}/dist"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --binary)
      BINARY_PATH="$2"
      shift 2
      ;;
    --target)
      TARGET_TRIPLE="$2"
      shift 2
      ;;
    --out-dir)
      OUT_DIR="$2"
      shift 2
      ;;
    *)
      echo "Unknown argument: $1" >&2
      echo "Usage: $0 [--binary PATH] [--target TRIPLE] [--out-dir DIR]" >&2
      exit 2
      ;;
  esac
done

if [[ -z "${BINARY_PATH}" ]]; then
  CARGO_TGT="${CARGO_TARGET_DIR:-${ROOT_DIR}/target}"
  if [[ -f "${CARGO_TGT}/${TARGET_TRIPLE}/release/specdraw-studio" ]]; then
    BINARY_PATH="${CARGO_TGT}/${TARGET_TRIPLE}/release/specdraw-studio"
  elif [[ -f "${CARGO_TGT}/release/specdraw-studio" ]]; then
    BINARY_PATH="${CARGO_TGT}/release/specdraw-studio"
  else
    echo "Release binary not found. Pass --binary PATH or build specdraw-studio first." >&2
    exit 1
  fi
fi

if [[ ! -f "${BINARY_PATH}" ]]; then
  echo "Binary not found at: ${BINARY_PATH}" >&2
  exit 1
fi

mkdir -p "${OUT_DIR}"
STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "${STAGE_DIR}"' EXIT

PKG_ROOT="${STAGE_DIR}/SpecDraw-${TARGET_TRIPLE}"
mkdir -p "${PKG_ROOT}"

cp "${BINARY_PATH}" "${PKG_ROOT}/specdraw-desktop"
chmod +x "${PKG_ROOT}/specdraw-desktop"
cp "${ROOT_DIR}/crates/specdraw-studio/assets/icons/icon-256.png" "${PKG_ROOT}/icon-256.png"
cp "${ROOT_DIR}/assets/brand/specdraw-icon.svg" "${PKG_ROOT}/specdraw-icon.svg"
cp "${ROOT_DIR}/LICENSE" "${PKG_ROOT}/LICENSE"
cp "${ROOT_DIR}/THIRD_PARTY_NOTICES.md" "${PKG_ROOT}/THIRD_PARTY_NOTICES.md"
cp "${ROOT_DIR}/README.md" "${PKG_ROOT}/README.md"

cat > "${PKG_ROOT}/specdraw-mime.xml" <<'EOF'
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/x-specdraw">
    <comment>SpecDraw Declarative Engineering Diagram</comment>
    <sub-class-of type="application/yaml"/>
    <sub-class-of type="text/plain"/>
    <glob pattern="*.specdraw" weight="60"/>
    <glob pattern="*.specdraw.yaml" weight="60"/>
    <glob pattern="*.specdraw.yml" weight="60"/>
    <glob pattern="*.specdraw.json" weight="60"/>
  </mime-type>
</mime-info>
EOF

cat > "${PKG_ROOT}/specdraw.desktop" <<'EOF'
[Desktop Entry]
Version=1.5
Type=Application
Name=SpecDraw
Comment=Declarative Engineering Diagram App powered by SpecDraw IR
Exec=specdraw-desktop %f
Icon=specdraw
Terminal=false
Categories=Development;Graphics;
MimeType=application/x-specdraw;application/x-yaml;application/json;
StartupWMClass=specdraw-desktop
EOF

ARCHIVE_PATH="${OUT_DIR}/SpecDraw-${TARGET_TRIPLE}.tar.gz"
rm -f "${ARCHIVE_PATH}"
tar -czf "${ARCHIVE_PATH}" -C "${STAGE_DIR}" "SpecDraw-${TARGET_TRIPLE}"
ls -lh "${ARCHIVE_PATH}"
