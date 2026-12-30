#!/usr/bin/env bash
set -euo pipefail

# Deterministic, zero-external-dependency macOS `.app` bundle & `.dmg` packager
# for SpecDraw. Uses only built-in macOS tools (`plutil`, `codesign`, `hdiutil`).

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
APP_NAME="SpecDraw"
BUNDLE_ID="dev.specdraw.app"
BINARY_PATH=""
TARGET_TRIPLE=""
VERSION=""
OUT_DIR="${ROOT_DIR}/dist"
SIGN_IDENTITY="${APPLE_SIGNING_IDENTITY:-}"
KEYCHAIN_PATH="${APPLE_KEYCHAIN_PATH:-}"
SKIP_DMG=0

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
    --version)
      VERSION="$2"
      shift 2
      ;;
    --out-dir)
      OUT_DIR="$2"
      shift 2
      ;;
    --sign-identity)
      SIGN_IDENTITY="$2"
      shift 2
      ;;
    --keychain)
      KEYCHAIN_PATH="$2"
      shift 2
      ;;
    --skip-dmg)
      SKIP_DMG=1
      shift
      ;;
    *)
      echo "Unknown argument: $1" >&2
      echo "Usage: $0 [--binary PATH] [--target TRIPLE] [--version VER] [--out-dir DIR] [--sign-identity ID] [--keychain PATH] [--skip-dmg]" >&2
      exit 2
      ;;
  esac
done

if [[ -z "${TARGET_TRIPLE}" ]]; then
  ARCH="$(uname -m)"
  if [[ "${ARCH}" == "arm64" ]]; then
    TARGET_TRIPLE="aarch64-apple-darwin"
  else
    TARGET_TRIPLE="x86_64-apple-darwin"
  fi
fi

if [[ -z "${VERSION}" ]]; then
  VERSION="$(sed -nE 's/^version = "([^"]+)"/\1/p' "${ROOT_DIR}/Cargo.toml" | head -n 1)"
fi
if [[ -z "${VERSION}" ]]; then
  echo "Failed to determine workspace version from Cargo.toml" >&2
  exit 1
fi

if [[ -z "${BINARY_PATH}" ]]; then
  CARGO_TGT="${CARGO_TARGET_DIR:-}"
  if [[ -z "${CARGO_TGT}" ]] && command -v cargo >/dev/null 2>&1; then
    CARGO_TGT="$(
      cargo metadata --format-version 1 --no-deps --manifest-path "${ROOT_DIR}/Cargo.toml" 2>/dev/null \
        | sed -nE 's/.*"target_directory":"([^"]+)".*/\1/p' \
        | head -n 1 || true
    )"
  fi
  CARGO_TGT="${CARGO_TGT:-${ROOT_DIR}/target}"
  if [[ -f "${CARGO_TGT}/${TARGET_TRIPLE}/release/specdraw-studio" ]]; then
    BINARY_PATH="${CARGO_TGT}/${TARGET_TRIPLE}/release/specdraw-studio"
  elif [[ -f "${CARGO_TGT}/release/specdraw-studio" ]]; then
    BINARY_PATH="${CARGO_TGT}/release/specdraw-studio"
  else
    echo "Release binary not found. Pass --binary PATH or build with: cargo build --release -p specdraw-studio" >&2
    exit 1
  fi
fi

if [[ ! -f "${BINARY_PATH}" ]]; then
  echo "Binary not found at: ${BINARY_PATH}" >&2
  exit 1
fi

ICNS_PATH="${ROOT_DIR}/crates/specdraw-studio/assets/icons/app-icon.icns"
if [[ ! -f "${ICNS_PATH}" ]]; then
  echo "Missing app-icon.icns at ${ICNS_PATH}. Run scripts/generate-brand-assets.sh first." >&2
  exit 1
fi

mkdir -p "${OUT_DIR}"
APP_DIR="${OUT_DIR}/${APP_NAME}.app"
rm -rf "${APP_DIR}"
mkdir -p "${APP_DIR}/Contents/MacOS" "${APP_DIR}/Contents/Resources"

cp "${BINARY_PATH}" "${APP_DIR}/Contents/MacOS/SpecDraw"
chmod +x "${APP_DIR}/Contents/MacOS/SpecDraw"
cp "${ICNS_PATH}" "${APP_DIR}/Contents/Resources/app-icon.icns"
cp "${ROOT_DIR}/LICENSE" "${APP_DIR}/Contents/Resources/LICENSE"
cp "${ROOT_DIR}/THIRD_PARTY_NOTICES.md" "${APP_DIR}/Contents/Resources/THIRD_PARTY_NOTICES.md"

cat > "${APP_DIR}/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleDisplayName</key>
  <string>${APP_NAME}</string>
  <key>CFBundleExecutable</key>
  <string>SpecDraw</string>
  <key>CFBundleIconFile</key>
  <string>app-icon</string>
  <key>CFBundleIdentifier</key>
  <string>${BUNDLE_ID}</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>${APP_NAME}</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSApplicationCategoryType</key>
  <string>public.app-category.developer-tools</string>
  <key>LSMinimumSystemVersion</key>
  <string>13.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key>
  <true/>
  <key>UTExportedTypeDeclarations</key>
  <array>
    <dict>
      <key>UTTypeIdentifier</key>
      <string>dev.specdraw.diagram</string>
      <key>UTTypeDescription</key>
      <string>SpecDraw Diagram</string>
      <key>UTTypeIconFile</key>
      <string>app-icon</string>
      <key>UTTypeConformsTo</key>
      <array>
        <string>public.yaml</string>
        <string>public.plain-text</string>
      </array>
      <key>UTTypeTagSpecification</key>
      <dict>
        <key>public.filename-extension</key>
        <array>
          <string>specdraw</string>
        </array>
        <key>public.mime-type</key>
        <array>
          <string>application/x-specdraw</string>
        </array>
      </dict>
    </dict>
  </array>
  <key>CFBundleDocumentTypes</key>
  <array>
    <dict>
      <key>CFBundleTypeName</key>
      <string>SpecDraw Diagram</string>
      <key>CFBundleTypeRole</key>
      <string>Editor</string>
      <key>LSHandlerRank</key>
      <string>Owner</string>
      <key>CFBundleTypeIconFile</key>
      <string>app-icon</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>dev.specdraw.diagram</string>
      </array>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>specdraw</string>
      </array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key>
      <string>SpecDraw YAML Diagram</string>
      <key>CFBundleTypeRole</key>
      <string>Editor</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>CFBundleTypeIconFile</key>
      <string>app-icon</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.yaml</string>
      </array>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>yaml</string>
        <string>yml</string>
      </array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key>
      <string>SpecDraw JSON Diagram</string>
      <key>CFBundleTypeRole</key>
      <string>Editor</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>CFBundleTypeIconFile</key>
      <string>app-icon</string>
      <key>LSItemContentTypes</key>
      <array>
        <string>public.json</string>
      </array>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>json</string>
      </array>
    </dict>
    <dict>
      <key>CFBundleTypeName</key>
      <string>Mermaid Diagram</string>
      <key>CFBundleTypeRole</key>
      <string>Viewer</string>
      <key>LSHandlerRank</key>
      <string>Alternate</string>
      <key>CFBundleTypeIconFile</key>
      <string>app-icon</string>
      <key>CFBundleTypeExtensions</key>
      <array>
        <string>mmd</string>
        <string>mermaid</string>
      </array>
    </dict>
  </array>
</dict>
</plist>
EOF

plutil -lint "${APP_DIR}/Contents/Info.plist"

if command -v codesign >/dev/null 2>&1; then
  if [[ -n "${SIGN_IDENTITY}" && "${SIGN_IDENTITY}" != "-" ]]; then
    CODESIGN_ARGS=(--force --options runtime --timestamp --sign "${SIGN_IDENTITY}")
    if [[ -n "${KEYCHAIN_PATH}" ]]; then
      CODESIGN_ARGS+=(--keychain "${KEYCHAIN_PATH}")
    fi
    codesign "${CODESIGN_ARGS[@]}" "${APP_DIR}/Contents/MacOS/SpecDraw"
    codesign "${CODESIGN_ARGS[@]}" "${APP_DIR}"
    codesign --verify --deep --strict --verbose=2 "${APP_DIR}"
    echo "Signed macOS bundle with Developer ID + Hardened Runtime: ${APP_DIR}"
  else
    codesign --force --deep --sign - "${APP_DIR}"
    echo "Signed macOS bundle ad-hoc: ${APP_DIR}"
  fi
fi

echo "Assembled macOS bundle: ${APP_DIR}"

if [[ "${SKIP_DMG}" -eq 0 ]]; then
  DMG_PATH="${OUT_DIR}/SpecDraw-${TARGET_TRIPLE}.dmg"
  STAGE_DIR="$(mktemp -d)"
  trap 'rm -rf "${STAGE_DIR}"' EXIT

  cp -R "${APP_DIR}" "${STAGE_DIR}/"
  ln -s /Applications "${STAGE_DIR}/Applications"
  cp "${ROOT_DIR}/LICENSE" "${STAGE_DIR}/LICENSE"
  cp "${ROOT_DIR}/THIRD_PARTY_NOTICES.md" "${STAGE_DIR}/THIRD_PARTY_NOTICES.md"
  cp "${ROOT_DIR}/README.md" "${STAGE_DIR}/README.md"

  rm -f "${DMG_PATH}"
  hdiutil create \
    -volname "${APP_NAME}" \
    -srcfolder "${STAGE_DIR}" \
    -ov \
    -format UDZO \
    "${DMG_PATH}"

  if command -v codesign >/dev/null 2>&1 && [[ -n "${SIGN_IDENTITY}" && "${SIGN_IDENTITY}" != "-" ]]; then
    DMG_SIGN_ARGS=(--force --timestamp --sign "${SIGN_IDENTITY}")
    if [[ -n "${KEYCHAIN_PATH}" ]]; then
      DMG_SIGN_ARGS+=(--keychain "${KEYCHAIN_PATH}")
    fi
    codesign "${DMG_SIGN_ARGS[@]}" "${DMG_PATH}"
    codesign --verify --verbose=2 "${DMG_PATH}"
    echo "Signed macOS DMG with Developer ID: ${DMG_PATH}"
  fi

  ls -lh "${DMG_PATH}"
fi
