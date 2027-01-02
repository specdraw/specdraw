#!/usr/bin/env bash
set -euo pipefail

# Idempotent Open VSX publisher with bounded exponential backoff on transient
# HTTP 5xx / 429 / network failures, supporting both OVSX_PAT and OIDC
# Trusted Publishing (`OVSX_TRUSTED_PUBLISHING=true`).

VSIX=""
VERSION=""
REGISTRY_URL="${OVSX_REGISTRY_URL:-https://open-vsx.org}"
NAMESPACE="${OVSX_NAMESPACE:-specdraw}"
EXTENSION="${OVSX_EXTENSION:-specdraw}"
MAX_ATTEMPTS="${OVSX_MAX_ATTEMPTS:-3}"
RETRY_BASE_SECONDS="${OVSX_RETRY_BASE_SECONDS:-15}"
CURL_BIN="${CURL_BIN:-curl}"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --vsix)
      VSIX="$2"
      shift 2
      ;;
    --version)
      VERSION="${2#v}"
      shift 2
      ;;
    --registry-url)
      REGISTRY_URL="$2"
      shift 2
      ;;
    --namespace)
      NAMESPACE="$2"
      shift 2
      ;;
    --extension)
      EXTENSION="$2"
      shift 2
      ;;
    --max-attempts)
      MAX_ATTEMPTS="$2"
      shift 2
      ;;
    *)
      echo "Unknown argument: $1" >&2
      exit 2
      ;;
  esac
done

if [[ -z "${VSIX}" || ! -f "${VSIX}" ]]; then
  echo "ERROR: --vsix must point to an existing .vsix file (got: '${VSIX}')" >&2
  exit 2
fi

if [[ -z "${VERSION}" ]]; then
  BASENAME="$(basename "${VSIX}")"
  if [[ "${BASENAME}" =~ ^${EXTENSION}-([0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.-]+)?)\.vsix$ ]]; then
    VERSION="${BASH_REMATCH[1]}"
  fi
fi

MODE=""
AUTH_ARGS=()
if [[ "${OVSX_TRUSTED_PUBLISHING:-}" == "true" ]]; then
  MODE="oidc"
  AUTH_ARGS=(--trusted-publishing)
elif [[ -n "${OVSX_PAT:-}" ]]; then
  MODE="pat"
  AUTH_ARGS=(--pat "${OVSX_PAT}")
else
  echo "::notice::Neither OVSX_PAT nor OVSX_TRUSTED_PUBLISHING is configured — skipping Open VSX publish."
  exit 0
fi

run_ovsx() {
  if [[ -n "${OVSX_BIN:-}" ]]; then
    "${OVSX_BIN}" "$@"
  else
    npx --yes ovsx@latest "$@"
  fi
}

is_version_published() {
  if [[ -z "${VERSION}" ]]; then
    return 1
  fi
  local code
  code="$("${CURL_BIN}" -sS -o /dev/null -w "%{http_code}" \
    "${REGISTRY_URL%/}/api/${NAMESPACE}/${EXTENSION}/${VERSION}" 2>/dev/null || echo "000")"
  [[ "${code}" == "200" ]]
}

if is_version_published; then
  echo "::notice::${NAMESPACE}.${EXTENSION} v${VERSION} is already published on Open VSX — skipping."
  exit 0
fi

if [[ "${MODE}" == "pat" ]]; then
  NS_STATUS="$("${CURL_BIN}" -sS -o /dev/null -w "%{http_code}" \
    "${REGISTRY_URL%/}/api/${NAMESPACE}/details" 2>/dev/null || echo "000")"
  if [[ "${NS_STATUS}" == "404" ]]; then
    run_ovsx create-namespace "${NAMESPACE}" --pat "${OVSX_PAT}" || true
  fi
fi

LOG_FILE="$(mktemp)"
trap 'rm -f "${LOG_FILE}"' EXIT

attempt=1
while [[ "${attempt}" -le "${MAX_ATTEMPTS}" ]]; do
  set +e
  run_ovsx publish "${VSIX}" "${AUTH_ARGS[@]}" >"${LOG_FILE}" 2>&1
  STATUS=$?
  set -e

  cat "${LOG_FILE}"

  if [[ "${STATUS}" -eq 0 ]]; then
    exit 0
  fi

  if is_version_published; then
    echo "::notice::${NAMESPACE}.${EXTENSION} v${VERSION} is now visible on Open VSX despite non-zero exit — treating as published."
    exit 0
  fi

  if [[ "${attempt}" -lt "${MAX_ATTEMPTS}" ]] && \
     grep -Eqi '(status (429|502|503|504)|HTTP/?[0-9.]* (429|502|503|504)|Service Unavailable|Bad Gateway|Gateway Timeout|Too Many Requests|ECONNRESET|ETIMEDOUT|EAI_AGAIN|socket hang up|fetch failed)' "${LOG_FILE}"; then
    DELAY=$((attempt * RETRY_BASE_SECONDS))
    echo "::warning::Open VSX publish failed transiently (attempt ${attempt}/${MAX_ATTEMPTS}); retrying in ${DELAY}s..."
    if [[ "${DELAY}" -gt 0 ]]; then
      sleep "${DELAY}"
    fi
    attempt=$((attempt + 1))
    continue
  fi

  exit "${STATUS}"
done

exit 1
