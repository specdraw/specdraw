#!/usr/bin/env sh
# Install prebuilt single-binary `specdraw` CLI from GitHub Releases with SHA-256 verification.
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/specdraw/specdraw/main/scripts/install.sh | sh
#   sh scripts/install.sh [--version v0.11.1] [--install-dir ~/.local/bin] [--no-verify] [--dry-run]

set -eu

REPO="${SPECDRAW_REPO:-specdraw/specdraw}"
VERSION="${SPECDRAW_VERSION:-latest}"
INSTALL_DIR="${SPECDRAW_INSTALL_DIR:-$HOME/.local/bin}"
VERIFY_CHECKSUM=1
DRY_RUN=0

usage() {
  cat <<'EOF'
SpecDraw CLI Installer

USAGE:
  install.sh [OPTIONS]

OPTIONS:
  --version <TAG>        Release tag to install (e.g. v0.11.1 or 0.11.1; default: latest)
  --install-dir <DIR>    Target directory for `specdraw` binary (default: ~/.local/bin)
  --no-verify            Skip SHA-256 checksum verification against SHA256SUMS.txt
  --dry-run              Print resolved target and URLs without downloading or installing
  -h, --help             Print this help message
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --version)
      if [ "$#" -lt 2 ]; then
        echo "error: --version requires a value" >&2
        exit 1
      fi
      VERSION="$2"
      shift 2
      ;;
    --install-dir)
      if [ "$#" -lt 2 ]; then
        echo "error: --install-dir requires a path" >&2
        exit 1
      fi
      INSTALL_DIR="$2"
      shift 2
      ;;
    --no-verify)
      VERIFY_CHECKSUM=0
      shift
      ;;
    --dry-run)
      DRY_RUN=1
      shift
      ;;
    *)
      echo "error: unknown option '$1' (run with --help for usage)" >&2
      exit 1
      ;;
  esac
done

detect_target() {
  os="${SPECDRAW_TEST_OS:-$(uname -s)}"
  arch="${SPECDRAW_TEST_ARCH:-$(uname -m)}"

  case "$os" in
    Darwin)
      case "$arch" in
        arm64|aarch64) echo "aarch64-apple-darwin" ;;
        x86_64|amd64)  echo "x86_64-apple-darwin" ;;
        *)
          echo "error: unsupported macOS architecture '$arch'. Install from crates.io: cargo install specdraw-cli" >&2
          exit 1
          ;;
      esac
      ;;
    Linux)
      case "$arch" in
        x86_64|amd64) echo "x86_64-unknown-linux-gnu" ;;
        aarch64|arm64) echo "aarch64-unknown-linux-gnu" ;;
        *)
          echo "error: no prebuilt Linux binary for '$arch' yet. Install from crates.io: cargo install specdraw-cli" >&2
          exit 1
          ;;
      esac
      ;;
    *)
      echo "error: unsupported OS '$os'. Download from https://github.com/${REPO}/releases or run: cargo install specdraw-cli" >&2
      exit 1
      ;;
  esac
}

download_file() {
  url="$1"
  dest="$2"
  if command -v curl >/dev/null 2>&1; then
    curl -fsSL "$url" -o "$dest"
  elif command -v wget >/dev/null 2>&1; then
    wget -qO "$dest" "$url"
  else
    echo "error: neither curl nor wget is available" >&2
    exit 1
  fi
}

compute_sha256() {
  file="$1"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$file" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 "$file" | awk '{print $1}'
  else
    echo "error: neither sha256sum nor shasum is available (pass --no-verify to skip checksum)" >&2
    exit 1
  fi
}

TARGET="$(detect_target)"
ARCHIVE="specdraw-cli-${TARGET}.tar.gz"

if [ "$VERSION" = "latest" ]; then
  BASE_URL="https://github.com/${REPO}/releases/latest/download"
else
  case "$VERSION" in
    v*) TAG="$VERSION" ;;
    *)  TAG="v${VERSION}" ;;
  esac
  BASE_URL="https://github.com/${REPO}/releases/download/${TAG}"
fi

ARCHIVE_URL="${BASE_URL}/${ARCHIVE}"
CHECKSUM_URL="${BASE_URL}/SHA256SUMS.txt"

if [ "$DRY_RUN" -eq 1 ]; then
  printf 'target=%s\narchive=%s\narchive_url=%s\nchecksum_url=%s\ninstall_dir=%s\nverify_checksum=%s\n' \
    "$TARGET" "$ARCHIVE" "$ARCHIVE_URL" "$CHECKSUM_URL" "$INSTALL_DIR" "$VERIFY_CHECKSUM"
  exit 0
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT INT TERM

echo "Downloading ${ARCHIVE} (${TARGET})..."
download_file "$ARCHIVE_URL" "${TMP_DIR}/${ARCHIVE}"

if [ "$VERIFY_CHECKSUM" -eq 1 ]; then
  echo "Verifying SHA-256 checksum..."
  download_file "$CHECKSUM_URL" "${TMP_DIR}/SHA256SUMS.txt"
  EXPECTED="$(awk -v name="$ARCHIVE" '$2 == name || $2 == ("*" name) { print $1; exit }' "${TMP_DIR}/SHA256SUMS.txt")"
  if [ -z "$EXPECTED" ]; then
    echo "error: checksum entry for '${ARCHIVE}' not found in SHA256SUMS.txt" >&2
    exit 1
  fi
  ACTUAL="$(compute_sha256 "${TMP_DIR}/${ARCHIVE}")"
  if [ "$ACTUAL" != "$EXPECTED" ]; then
    echo "error: SHA-256 mismatch for ${ARCHIVE}" >&2
    echo "  expected: ${EXPECTED}" >&2
    echo "  actual:   ${ACTUAL}" >&2
    exit 1
  fi
fi

mkdir -p "${TMP_DIR}/extract"
tar -xzf "${TMP_DIR}/${ARCHIVE}" -C "${TMP_DIR}/extract"

if [ ! -f "${TMP_DIR}/extract/specdraw" ]; then
  echo "error: archive did not contain 'specdraw' binary" >&2
  exit 1
fi

mkdir -p "$INSTALL_DIR"
if command -v install >/dev/null 2>&1; then
  install -m 755 "${TMP_DIR}/extract/specdraw" "${INSTALL_DIR}/specdraw"
else
  cp "${TMP_DIR}/extract/specdraw" "${INSTALL_DIR}/specdraw"
  chmod 755 "${INSTALL_DIR}/specdraw"
fi

echo "Installed specdraw to ${INSTALL_DIR}/specdraw"
"${INSTALL_DIR}/specdraw" --version || true

case ":${PATH}:" in
  *":${INSTALL_DIR}:"*) ;;
  *)
    echo ""
    echo "Note: ${INSTALL_DIR} is not currently in your PATH. Add it with:"
    echo "  export PATH=\"${INSTALL_DIR}:\$PATH\""
    ;;
esac
