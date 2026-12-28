#!/usr/bin/env bash
set -euo pipefail

# Build and install SpecDraw locally from this checkout:
#   1. `specdraw` CLI binary      -> /usr/local/bin/specdraw (default)
#   2. `SpecDraw` Desktop App     -> /Applications/SpecDraw.app (macOS)
#                                    or /usr/local/bin/specdraw-studio + .desktop (Linux)
#   3. `specdraw` AI Agent Skill  -> ~/.gemini/skills/specdraw (Antigravity `agy`)
#                                    (+ ~/.agents/skills/specdraw symlink when present)

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
OS_NAME="$(uname -s)"

BIN_DIR="${SPECDRAW_BIN_DIR:-/usr/local/bin}"
APP_DIR="${SPECDRAW_APP_DIR:-/Applications}"
SKILL_DIR="${SPECDRAW_SKILL_DIR:-${HOME}/.gemini/skills/specdraw}"
AGENTS_SKILLS_DIR="${HOME}/.agents/skills"

INSTALL_CLI=1
INSTALL_STUDIO=1
INSTALL_SKILL=1
SKIP_BUILD=0
SKIP_DMG=0
SYMLINK_SKILL=0
LINK_AGENTS_SKILL=1
DRY_RUN=0

usage() {
  cat <<'EOF'
SpecDraw Local Build & System Installer

USAGE:
  scripts/install-local.sh [OPTIONS]

OPTIONS:
  --bin-dir <DIR>       System directory for `specdraw` CLI (default: /usr/local/bin)
  --app-dir <DIR>       macOS Applications directory (default: /Applications)
  --skill-dir <DIR>     Antigravity (agy) skill directory (default: ~/.gemini/skills/specdraw)
  --symlink-skill       Symlink skills/specdraw instead of copying files
  --no-agents-link      Do not mirror symlink into ~/.agents/skills/specdraw
  --skip-build          Skip `cargo build --release` and reuse existing release binaries
  --skip-dmg            Skip assembling dist/SpecDraw-*.dmg on macOS
  --cli-only            Install only the `specdraw` CLI binary
  --studio-only         Install only the SpecDraw Desktop App
  --skill-only          Install only the `specdraw` AI Agent Skill into agy
  --dry-run             Print resolved paths and actions without modifying the system
  -h, --help            Print this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help)
      usage
      exit 0
      ;;
    --bin-dir)
      if [[ $# -lt 2 ]]; then
        echo "error: --bin-dir requires a path" >&2
        exit 2
      fi
      BIN_DIR="$2"
      shift 2
      ;;
    --app-dir)
      if [[ $# -lt 2 ]]; then
        echo "error: --app-dir requires a path" >&2
        exit 2
      fi
      APP_DIR="$2"
      shift 2
      ;;
    --skill-dir)
      if [[ $# -lt 2 ]]; then
        echo "error: --skill-dir requires a path" >&2
        exit 2
      fi
      SKILL_DIR="$2"
      shift 2
      ;;
    --symlink-skill)
      SYMLINK_SKILL=1
      shift
      ;;
    --no-agents-link)
      LINK_AGENTS_SKILL=0
      shift
      ;;
    --skip-build)
      SKIP_BUILD=1
      shift
      ;;
    --skip-dmg)
      SKIP_DMG=1
      shift
      ;;
    --cli-only)
      INSTALL_CLI=1
      INSTALL_STUDIO=0
      INSTALL_SKILL=0
      shift
      ;;
    --studio-only)
      INSTALL_CLI=0
      INSTALL_STUDIO=1
      INSTALL_SKILL=0
      shift
      ;;
    --skill-only)
      INSTALL_CLI=0
      INSTALL_STUDIO=0
      INSTALL_SKILL=1
      shift
      ;;
    --dry-run)
      DRY_RUN=1
      shift
      ;;
    *)
      echo "error: unknown option '$1' (run with --help for usage)" >&2
      exit 2
      ;;
  esac
done

resolve_target_dir() {
  if [[ -n "${CARGO_TARGET_DIR:-}" ]]; then
    echo "${CARGO_TARGET_DIR}"
    return
  fi

  if command -v cargo >/dev/null 2>&1; then
    local meta_dir=""
    meta_dir="$(
      cargo metadata --format-version 1 --no-deps --manifest-path "${ROOT_DIR}/Cargo.toml" 2>/dev/null \
        | sed -nE 's/.*"target_directory":"([^"]+)".*/\1/p' \
        | head -n 1 || true
    )"
    if [[ -n "${meta_dir}" ]]; then
      echo "${meta_dir}"
      return
    fi
  fi

  echo "${ROOT_DIR}/target"
}

needs_sudo_for_dir() {
  local dir="$1"
  while [[ ! -e "${dir}" && "${dir}" != "/" ]]; do
    dir="$(dirname "${dir}")"
  done
  [[ ! -w "${dir}" ]]
}

run_for_dir() {
  local target_dir="$1"
  shift
  if needs_sudo_for_dir "${target_dir}"; then
    echo "Elevating with sudo to write under ${target_dir}..."
    sudo "$@"
  else
    "$@"
  fi
}

VERSION="$(sed -nE 's/^version = "([^"]+)"/\1/p' "${ROOT_DIR}/Cargo.toml" | head -n 1)"
if [[ -z "${VERSION}" ]]; then
  echo "error: failed to detect workspace version from ${ROOT_DIR}/Cargo.toml" >&2
  exit 1
fi

TARGET_DIR="$(resolve_target_dir)"
CLI_BIN="${TARGET_DIR}/release/specdraw"
STUDIO_BIN="${TARGET_DIR}/release/specdraw-studio"
SKILL_SRC="${ROOT_DIR}/skills/specdraw"

if [[ "${DRY_RUN}" -eq 1 ]]; then
  cat <<EOF
SpecDraw local install plan (dry-run):
  version=${VERSION}
  os=${OS_NAME}
  root_dir=${ROOT_DIR}
  cargo_target_dir=${TARGET_DIR}
  install_cli=${INSTALL_CLI} -> ${BIN_DIR}/specdraw
  install_studio=${INSTALL_STUDIO} -> $(if [[ "${OS_NAME}" == "Darwin" ]]; then echo "${APP_DIR}/SpecDraw.app"; else echo "${BIN_DIR}/specdraw-studio"; fi)
  install_skill=${INSTALL_SKILL} -> ${SKILL_DIR} (symlink=${SYMLINK_SKILL})
  agents_link=${LINK_AGENTS_SKILL} -> ${AGENTS_SKILLS_DIR}/specdraw
  skip_build=${SKIP_BUILD}
  skip_dmg=${SKIP_DMG}
EOF
  exit 0
fi

# 1. Build requested Rust release artifacts in one Cargo pass when possible
if [[ "${SKIP_BUILD}" -eq 0 && ( "${INSTALL_CLI}" -eq 1 || "${INSTALL_STUDIO}" -eq 1 ) ]]; then
  BUILD_ARGS=(build --release --locked)
  if [[ "${INSTALL_CLI}" -eq 1 ]]; then
    BUILD_ARGS+=(-p specdraw-cli)
  fi
  if [[ "${INSTALL_STUDIO}" -eq 1 ]]; then
    BUILD_ARGS+=(-p specdraw-studio)
  fi
  echo "==> Building release binaries (${VERSION})..."
  (cd "${ROOT_DIR}" && cargo "${BUILD_ARGS[@]}")
fi

# 2. Install `specdraw` CLI to system bin directory
if [[ "${INSTALL_CLI}" -eq 1 ]]; then
  if [[ ! -f "${CLI_BIN}" ]]; then
    echo "error: CLI binary not found at ${CLI_BIN} (omit --skip-build to compile it)" >&2
    exit 1
  fi
  echo "==> Installing specdraw CLI to ${BIN_DIR}/specdraw..."
  run_for_dir "${BIN_DIR}" mkdir -p "${BIN_DIR}"
  run_for_dir "${BIN_DIR}" install -m 755 "${CLI_BIN}" "${BIN_DIR}/specdraw"
  "${BIN_DIR}/specdraw" --version
fi

# 3. Install `SpecDraw` Desktop App to system Applications directory
if [[ "${INSTALL_STUDIO}" -eq 1 ]]; then
  if [[ ! -f "${STUDIO_BIN}" ]]; then
    echo "error: Studio binary not found at ${STUDIO_BIN} (omit --skip-build to compile it)" >&2
    exit 1
  fi

  case "${OS_NAME}" in
    Darwin)
      echo "==> Packaging macOS SpecDraw.app (${VERSION})..."
      PKG_ARGS=(
        "${ROOT_DIR}/scripts/package-studio-macos.sh"
        --binary "${STUDIO_BIN}"
        --version "${VERSION}"
        --out-dir "${ROOT_DIR}/dist"
      )
      if [[ "${SKIP_DMG}" -eq 1 ]]; then
        PKG_ARGS+=(--skip-dmg)
      fi
      bash "${PKG_ARGS[@]}"

      BUILT_APP="${ROOT_DIR}/dist/SpecDraw.app"
      DEST_APP="${APP_DIR}/SpecDraw.app"
      STAGING_APP="${APP_DIR}/.SpecDraw.app.staging.$$"

      echo "==> Installing SpecDraw.app to ${DEST_APP}..."
      run_for_dir "${APP_DIR}" mkdir -p "${APP_DIR}"
      run_for_dir "${APP_DIR}" rm -rf "${STAGING_APP}"
      if command -v ditto >/dev/null 2>&1; then
        run_for_dir "${APP_DIR}" ditto "${BUILT_APP}" "${STAGING_APP}"
      else
        run_for_dir "${APP_DIR}" cp -R "${BUILT_APP}" "${STAGING_APP}"
      fi
      run_for_dir "${APP_DIR}" rm -rf "${DEST_APP}"
      run_for_dir "${APP_DIR}" mv "${STAGING_APP}" "${DEST_APP}"
      xattr -dr com.apple.quarantine "${DEST_APP}" 2>/dev/null || true

      plutil -lint "${DEST_APP}/Contents/Info.plist"
      if command -v codesign >/dev/null 2>&1; then
        codesign --verify --deep --strict "${DEST_APP}"
      fi
      APP_VER="$(/usr/libexec/PlistBuddy -c "Print :CFBundleShortVersionString" "${DEST_APP}/Contents/Info.plist" 2>/dev/null || echo "${VERSION}")"
      echo "Installed SpecDraw.app (${APP_VER}) to ${DEST_APP}"
      ;;
    Linux)
      echo "==> Installing specdraw-studio to ${BIN_DIR}/specdraw-studio..."
      run_for_dir "${BIN_DIR}" mkdir -p "${BIN_DIR}"
      run_for_dir "${BIN_DIR}" install -m 755 "${STUDIO_BIN}" "${BIN_DIR}/specdraw-studio"

      XDG_DATA="${XDG_DATA_HOME:-${HOME}/.local/share}"
      ICON_DIR="${XDG_DATA}/icons/hicolor/256x256/apps"
      DESKTOP_DIR="${XDG_DATA}/applications"
      mkdir -p "${ICON_DIR}" "${DESKTOP_DIR}"
      cp "${ROOT_DIR}/crates/specdraw-studio/assets/icons/app-icon-256.png" "${ICON_DIR}/specdraw.png"
      cat > "${DESKTOP_DIR}/specdraw.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=SpecDraw
Comment=AI-Native Declarative Engineering Diagram Studio
Exec=${BIN_DIR}/specdraw-studio %f
Icon=specdraw
Terminal=false
Categories=Development;Graphics;
MimeType=application/x-yaml;text/yaml;application/json;
EOF
      echo "Installed Linux desktop entry to ${DESKTOP_DIR}/specdraw.desktop"
      ;;
    *)
      echo "error: unsupported OS '${OS_NAME}' for local desktop install" >&2
      exit 1
      ;;
  esac
fi

# 4. Install `specdraw` AI Agent Skill into Antigravity (`agy`)
if [[ "${INSTALL_SKILL}" -eq 1 ]]; then
  if [[ ! -f "${SKILL_SRC}/SKILL.md" ]]; then
    echo "error: skill source not found at ${SKILL_SRC}/SKILL.md" >&2
    exit 1
  fi

  SKILL_PARENT="$(dirname "${SKILL_DIR}")"
  mkdir -p "${SKILL_PARENT}"

  if [[ "${SYMLINK_SKILL}" -eq 1 ]]; then
    echo "==> Symlinking specdraw skill to ${SKILL_DIR} -> ${SKILL_SRC}..."
    rm -rf "${SKILL_DIR}"
    ln -s "${SKILL_SRC}" "${SKILL_DIR}"
  else
    echo "==> Installing specdraw skill to ${SKILL_DIR}..."
    SKILL_STAGE="${SKILL_PARENT}/.specdraw-skill.staging.$$"
    rm -rf "${SKILL_STAGE}"
    cp -R "${SKILL_SRC}" "${SKILL_STAGE}"
    rm -rf "${SKILL_DIR}"
    mv "${SKILL_STAGE}" "${SKILL_DIR}"
  fi

  if [[ ! -f "${SKILL_DIR}/SKILL.md" || ! -f "${SKILL_DIR}/LICENSE" ]]; then
    echo "error: installed skill verification failed at ${SKILL_DIR}" >&2
    exit 1
  fi

  if [[ "${LINK_AGENTS_SKILL}" -eq 1 && -d "${AGENTS_SKILLS_DIR}" ]]; then
    AGENTS_TARGET="${AGENTS_SKILLS_DIR}/specdraw"
    if [[ "${AGENTS_TARGET}" != "${SKILL_DIR}" ]]; then
      if [[ -L "${AGENTS_TARGET}" || ! -e "${AGENTS_TARGET}" ]]; then
        ln -sfn "${SKILL_DIR}" "${AGENTS_TARGET}"
        echo "Linked ${AGENTS_TARGET} -> ${SKILL_DIR}"
      else
        echo "Note: skipping ${AGENTS_TARGET} (existing non-symlink directory left untouched)"
      fi
    fi
  fi

  SKILL_LICENSE="$(sed -nE 's/^license:[[:space:]]*(.+)$/\1/p' "${SKILL_DIR}/SKILL.md" | head -n 1)"
  echo "Installed agy skill 'specdraw' (license: ${SKILL_LICENSE:-MIT}) to ${SKILL_DIR}"
fi

echo ""
echo "SpecDraw ${VERSION} local installation complete!"
if [[ "${INSTALL_CLI}" -eq 1 ]]; then
  echo "  CLI:    ${BIN_DIR}/specdraw"
  case ":${PATH}:" in
    *":${BIN_DIR}:"*) ;;
    *)
      echo "  Note: ${BIN_DIR} is not in PATH. Add: export PATH=\"${BIN_DIR}:\$PATH\""
      ;;
  esac
fi
if [[ "${INSTALL_STUDIO}" -eq 1 ]]; then
  if [[ "${OS_NAME}" == "Darwin" ]]; then
    echo "  App:    ${APP_DIR}/SpecDraw.app"
  else
    echo "  App:    ${BIN_DIR}/specdraw-studio"
  fi
fi
if [[ "${INSTALL_SKILL}" -eq 1 ]]; then
  echo "  Skill:  ${SKILL_DIR} (start a new agy session to load the updated skill)"
fi
