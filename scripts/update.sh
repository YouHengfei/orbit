#!/bin/sh
# One-command Orbit CLI updater (delegates to `orbit update` with SHA256SUMS verification).
# Usage:
#   curl -fsSL --retry 3 --connect-timeout 10 https://raw.githubusercontent.com/orbit-harness/orbit/main/scripts/update.sh | sh
#   sh scripts/update.sh [--version v0.3.5] [--prefix ~/.local/bin] [--dry-run] [--yes] [--force]
set -eu

REPO="${ORBIT_RELEASE_REPO:-orbit-harness/orbit}"
VERSION="${ORBIT_VERSION:-latest}"
PREFIX="${ORBIT_PREFIX:-${HOME}/.local/bin}"
CONFIG_DIR="${ORBIT_CONFIG_DIR:-${HOME}/.config/orbit}"
CURL_RETRY="${ORBIT_CURL_RETRY:-3}"
CURL_CONNECT_TIMEOUT="${ORBIT_CURL_CONNECT_TIMEOUT:-10}"
DRY_RUN=0
AUTO_YES=0
FORCE=0

orbit_curl() {
  curl --retry "$CURL_RETRY" --retry-delay 1 --connect-timeout "$CURL_CONNECT_TIMEOUT" "$@"
}

fetch_install_sh() {
  dest="$1"
  if orbit_curl -fsSL -o "$dest" "https://github.com/${REPO}/releases/latest/download/install.sh"; then
    return 0
  fi
  if orbit_curl -fsSL -o "$dest" "https://raw.githubusercontent.com/${REPO}/main/scripts/install.sh"; then
    return 0
  fi
  orbit_curl -fsSL -H "Accept: application/vnd.github.raw" \
    -o "$dest" "https://api.github.com/repos/${REPO}/contents/scripts/install.sh?ref=main"
}

usage() {
  cat <<'EOF'
Orbit CLI updater (verifies SHA256SUMS and shows CHANGELOG delta)

Options:
  --version <tag>   Target release tag (default: latest)
  --prefix <dir>    Installed bin directory (default: ~/.local/bin)
  --dry-run         Verify checksums and show CHANGELOG delta without mutating files
  --yes             Apply verified update without prompting
  --force           Re-download and refresh even if already on the target version
  -h, --help        Show this help message
EOF
}

while [ "$#" -gt 0 ]; do
  case "$1" in
    --version)
      [ "$#" -ge 2 ] || { echo "error: --version requires a value" >&2; exit 2; }
      VERSION="$2"
      shift 2
      ;;
    --prefix)
      [ "$#" -ge 2 ] || { echo "error: --prefix requires a value" >&2; exit 2; }
      PREFIX="$2"
      shift 2
      ;;
    --dry-run)
      DRY_RUN=1
      shift
      ;;
    --yes)
      AUTO_YES=1
      shift
      ;;
    --force)
      FORCE=1
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      usage >&2
      exit 2
      ;;
  esac
done

detect_installed_version() {
  bin_path="$1"
  if [ -x "$bin_path" ]; then
    ver_line="$("$bin_path" --version 2>/dev/null | head -n 1 || true)"
    case "$ver_line" in
      orbit\ *)
        printf '%s\n' "${ver_line#orbit }" | awk '{print $1}'
        return
        ;;
    esac
  fi
  printf '\n'
}

resolve_target_version() {
  if [ "$VERSION" != "latest" ]; then
    printf '%s\n' "${VERSION#v}"
    return
  fi
  if ! command -v curl >/dev/null 2>&1; then
    printf '\n'
    return
  fi
  eff="$(orbit_curl -fsSLI -o /dev/null -w '%{url_effective}' "https://github.com/${REPO}/releases/latest" 2>/dev/null || true)"
  case "$eff" in
    */releases/tag/*)
      tag="${eff##*/releases/tag/}"
      printf '%s\n' "${tag#v}"
      return
      ;;
  esac
  printf '\n'
}

ORBIT_BIN=""
if [ -x "${PREFIX}/orbit" ]; then
  ORBIT_BIN="${PREFIX}/orbit"
elif command -v orbit >/dev/null 2>&1; then
  ORBIT_BIN="$(command -v orbit)"
fi

if [ -n "$ORBIT_BIN" ]; then
  BEFORE_VER="$(detect_installed_version "$ORBIT_BIN")"
  if [ "$FORCE" -eq 0 ] && [ "$DRY_RUN" -eq 0 ] && [ -n "$BEFORE_VER" ]; then
    TARGET_VER_NO_V="$(resolve_target_version)"
    if [ -n "$TARGET_VER_NO_V" ] && [ "$BEFORE_VER" = "$TARGET_VER_NO_V" ]; then
      echo "✓ Orbit is already up to date (v${BEFORE_VER}) -> ${ORBIT_BIN}"
      echo "  (Pass --force to re-download and refresh skills, or run 'orbit install --global --refresh'.)"
      exit 0
    fi
  fi

  set -- update --repo "$REPO" --version "$VERSION" --bin-dir "$PREFIX" --format text
  [ "$DRY_RUN" -eq 1 ] && set -- "$@" --dry-run
  [ "$AUTO_YES" -eq 1 ] && set -- "$@" --yes
  if [ "$FORCE" -eq 1 ] && "$ORBIT_BIN" update --help 2>&1 | grep -q -- '--force'; then
    set -- "$@" --force
  fi
  if [ "$AUTO_YES" -eq 0 ] && [ "$DRY_RUN" -eq 0 ] && [ -t 1 ] && [ -r /dev/tty ]; then
    "$ORBIT_BIN" "$@" </dev/tty
  else
    "$ORBIT_BIN" "$@"
  fi

  # Refresh global skills & templates using the NEWLY installed binary (ensures older
  # binaries like v0.3.3 -> v0.3.4 migrate skills & clean sunset legacy dirs cleanly).
  if [ "$DRY_RUN" -eq 0 ] && [ -f "${CONFIG_DIR}/settings.json" ]; then
    NEW_BIN="$ORBIT_BIN"
    [ -x "${PREFIX}/orbit" ] && NEW_BIN="${PREFIX}/orbit"
    AFTER_VER="$(detect_installed_version "$NEW_BIN")"
    if [ -x "$NEW_BIN" ] && { [ "$AFTER_VER" != "$BEFORE_VER" ] || [ "$FORCE" -eq 1 ]; }; then
      if "$NEW_BIN" install --global --refresh --bin-dir "$PREFIX" --format json >/dev/null 2>&1; then
        echo "✓ Refreshed global skills & templates using orbit ${AFTER_VER:-latest}."
      fi
    fi
  fi
  exit 0
fi

# Fallback if Orbit is not yet installed: download via install.sh --no-setup.
SCRIPT_DIR="$(cd "$(dirname "$0")" && pwd)"
if [ -x "${SCRIPT_DIR}/install.sh" ]; then
  set -- --version "$VERSION" --prefix "$PREFIX" --no-setup
  [ "$DRY_RUN" -eq 1 ] && set -- "$@" --dry-run
  [ "$FORCE" -eq 1 ] && set -- "$@" --force
  exec sh "${SCRIPT_DIR}/install.sh" "$@"
fi
command -v curl >/dev/null 2>&1 || { echo "error: curl is required to update Orbit" >&2; exit 2; }
set -- --version "$VERSION" --prefix "$PREFIX" --no-setup
[ "$DRY_RUN" -eq 1 ] && set -- "$@" --dry-run
[ "$FORCE" -eq 1 ] && set -- "$@" --force
INSTALL_TMP="$(mktemp "${TMPDIR:-/tmp}/orbit-install.XXXXXX")"
cleanup_install_tmp() {
  rm -f "$INSTALL_TMP"
}
trap cleanup_install_tmp EXIT INT TERM
fetch_install_sh "$INSTALL_TMP" || { echo "error: could not download install.sh from GitHub Releases, raw.githubusercontent.com, or the GitHub contents API" >&2; exit 2; }
sh "$INSTALL_TMP" "$@"
