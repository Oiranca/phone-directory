#!/usr/bin/env bash
# Builds a copy-ready Windows USB package of the Tauri app from any host with
# the GNU Windows toolchain (x86_64-pc-windows-gnu + mingw-w64).
# Output: dist-portable/usb-package/
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RUST_TARGET="x86_64-pc-windows-gnu"
TARGET_DIR="$REPO_ROOT/src-tauri/target/$RUST_TARGET/release"
DATA_SOURCE_DIR=""
DIST_ROOT="$REPO_ROOT/dist-portable"
PACKAGE_ROOT="$DIST_ROOT/usb-package"
INITIAL_DATA_SNAPSHOT=""
INITIAL_DATA_STATUS="EMPTY (created on first launch)"

log() {
  printf '[release-usb-tauri] %s\n' "$1"
}

usage() {
  cat >&2 <<'USAGE'
Usage: pnpm run release:usb:tauri -- [win] [--data-dir <managed-data-directory>]

Only the Windows package is supported. --data-dir must point to the app-managed
data directory containing contacts.json and beepers.json. settings.json is
optional and must use managed portable paths.
USAGE
}

cleanup() {
  if [[ -n "$INITIAL_DATA_SNAPSHOT" && -d "$INITIAL_DATA_SNAPSHOT" ]]; then
    rm -rf "$INITIAL_DATA_SNAPSHOT"
  fi
}

trap cleanup EXIT

read_package_version() {
  node -p "require('./package.json').version"
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --|win)
      shift
      ;;
    --data-dir)
      if [[ $# -lt 2 || -z "$2" || -n "$DATA_SOURCE_DIR" ]]; then
        usage
        exit 2
      fi
      DATA_SOURCE_DIR="$2"
      shift 2
      ;;
    --data-dir=*)
      if [[ -n "$DATA_SOURCE_DIR" || -z "${1#--data-dir=}" ]]; then
        usage
        exit 2
      fi
      DATA_SOURCE_DIR="${1#--data-dir=}"
      shift
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "Unknown release argument: $1" >&2
      usage
      exit 2
      ;;
  esac
done

cd "$REPO_ROOT"

# Provenance is read before anything is built so generated files cannot
# make a clean tree look dirty.
SOURCE_COMMIT="$(git rev-parse --short HEAD)"
SOURCE_BRANCH="$(git rev-parse --abbrev-ref HEAD)"
if [[ -n "$(git status --porcelain)" ]]; then
  SOURCE_COMMIT="$SOURCE_COMMIT (uncommitted changes)"
fi

if [[ -n "$DATA_SOURCE_DIR" ]]; then
  DATA_SOURCE_DIR="$(node -e 'process.stdout.write(require("node:path").resolve(process.argv[1]));' "$DATA_SOURCE_DIR")"
  case "$DATA_SOURCE_DIR" in
    "$DIST_ROOT"|"$DIST_ROOT"/*)
      echo "The initialized data source cannot be inside dist-portable because the previous package there is replaced." >&2
      exit 2
      ;;
  esac

  INITIAL_DATA_SNAPSHOT="$(mktemp -d "${TMPDIR:-/tmp}/hospiagenda-release-data.XXXXXX")"
  INITIAL_DATA_FILES="$(node "$REPO_ROOT/scripts/lib/validate-initial-data.mjs" "$DATA_SOURCE_DIR" "$INITIAL_DATA_SNAPSHOT")"
  INITIAL_DATA_STATUS="INCLUDED ($INITIAL_DATA_FILES)"
  log "Initialized data validated and snapshotted: $INITIAL_DATA_FILES"
fi

log "Checking the Windows GNU toolchain"
missing=()
command -v rustup >/dev/null 2>&1 || missing+=("rustup (https://rustup.rs)")
command -v cargo >/dev/null 2>&1 || missing+=("cargo (https://rustup.rs)")
command -v x86_64-w64-mingw32-gcc >/dev/null 2>&1 || missing+=("x86_64-w64-mingw32-gcc (brew install mingw-w64)")
command -v x86_64-w64-mingw32-windres >/dev/null 2>&1 || missing+=("x86_64-w64-mingw32-windres (brew install mingw-w64)")
if command -v rustup >/dev/null 2>&1 && ! rustup target list --installed 2>/dev/null | grep -qx "$RUST_TARGET"; then
  missing+=("rust target $RUST_TARGET (rustup target add $RUST_TARGET)")
fi
if [[ "${SKIP_CARGO_AUDIT:-0}" != "1" ]] && ! cargo audit --version >/dev/null 2>&1; then
  missing+=("cargo-audit (cargo install cargo-audit --locked)")
fi
SHA256_CMD=()
if command -v shasum >/dev/null 2>&1; then
  SHA256_CMD=(shasum -a 256)
elif command -v sha256sum >/dev/null 2>&1; then
  SHA256_CMD=(sha256sum)
else
  missing+=("shasum or sha256sum (checksums are part of the release)")
fi
if ! pnpm exec tauri --version >/dev/null 2>&1; then
  missing+=("tauri CLI (pnpm install --frozen-lockfile)")
fi
if [[ ${#missing[@]} -gt 0 ]]; then
  echo "Missing build requirements:" >&2
  printf '  - %s\n' "${missing[@]}" >&2
  exit 1
fi

log "Running typecheck"
pnpm typecheck

log "Running dependency audit"
# Only the test-only sentinels are unset (they would let AUDIT_ALLOWLIST
# redirect the gate); SKIP_AUDIT / SKIP_AUDIT_REASON stay reachable and are
# recorded in the manifest by the gate.
unset AUDIT_GATE_TEST_MODE AUDIT_ALLOWLIST
# An inherited TAURI_CONFIG or CARGO_TARGET_DIR would change what is built and
# where the executable lands.
unset TAURI_CONFIG CARGO_TARGET_DIR
# shellcheck source=scripts/lib/audit-gate.sh
source "$REPO_ROOT/scripts/lib/audit-gate.sh"
AUDIT_STATUS_LINE=""
run_audit_gate
log "$AUDIT_STATUS_LINE"

log "Running Rust dependency audit"
# shellcheck source=scripts/lib/cargo-audit-gate.sh
source "$REPO_ROOT/scripts/lib/cargo-audit-gate.sh"
run_cargo_audit_gate
log "$CARGO_AUDIT_STATUS_LINE"

log "Running tests"
pnpm test
cargo test --locked --manifest-path "$REPO_ROOT/src-tauri/Cargo.toml"

# Must go through the Tauri CLI: it enables the custom-protocol feature that
# serves the embedded frontend. A plain `cargo build --release` produces an
# executable that loads the dev server URL instead.
log "Building the Windows executable ($RUST_TARGET)"
# --locked: the build uses exactly the Cargo.lock that was audited.
pnpm tauri build --no-bundle --target "$RUST_TARGET" -- --locked

# A build without custom-protocol still embeds the dev URL string (it is part
# of devCsp), so that string cannot tell the two apart. The embedded frontend
# can: the entry script name from dist/index.html is only inside the exe when
# the assets were embedded.
log "Verifying the frontend is embedded in the executable"
ENTRY_SCRIPT="$(grep -o 'assets/index-[A-Za-z0-9_-]*\.js' "$REPO_ROOT/dist/index.html" | head -1 || true)"
if [[ -z "$ENTRY_SCRIPT" ]]; then
  echo "Cannot find the renderer entry script in dist/index.html." >&2
  exit 1
fi
if ! grep -qaF "$ENTRY_SCRIPT" "$TARGET_DIR/hospiagenda.exe"; then
  echo "The executable does not embed the frontend ($ENTRY_SCRIPT not found): it would load the dev server URL. Build it with the Tauri CLI, not cargo." >&2
  exit 1
fi

log "Preparing USB package layout"
rm -rf "$PACKAGE_ROOT"
mkdir -p "$PACKAGE_ROOT/portable-data"

copy_required() {
  local source="$1"
  local target="$2"

  if [[ ! -f "$source" ]]; then
    echo "Missing expected build artifact: $source" >&2
    exit 1
  fi

  cp "$source" "$target"
}

copy_required "$TARGET_DIR/hospiagenda.exe" "$PACKAGE_ROOT/HospiAgenda.exe"
# The GNU build loads WebView2Loader.dll at startup; without it Windows refuses
# to launch the executable.
copy_required "$TARGET_DIR/WebView2Loader.dll" "$PACKAGE_ROOT/WebView2Loader.dll"
copy_required "$REPO_ROOT/usb-launchers/README.tauri-win.txt" "$PACKAGE_ROOT/README.txt"

if [[ -n "$INITIAL_DATA_SNAPSHOT" ]]; then
  log "Staging initialized portable data"
  mkdir -p "$PACKAGE_ROOT/portable-data/data"
  for data_file in contacts.json beepers.json settings.json; do
    if [[ -f "$INITIAL_DATA_SNAPSHOT/$data_file" ]]; then
      cp "$INITIAL_DATA_SNAPSHOT/$data_file" "$PACKAGE_ROOT/portable-data/data/$data_file"
      chmod 600 "$PACKAGE_ROOT/portable-data/data/$data_file"
    fi
  done
fi

PACKAGE_VERSION="$(read_package_version)"
EXECUTABLE_VERSION="$(node -p "require('./src-tauri/tauri.conf.json').version")"
VERSION_NOTE=""
if [[ "$PACKAGE_VERSION" != "$EXECUTABLE_VERSION" ]]; then
  VERSION_NOTE=$'NOTE: the executable\'s embedded version differs from the package version.\n'
fi

cat > "$PACKAGE_ROOT/RELEASE_MANIFEST.txt" <<MANIFEST
HospiAgenda USB release (Tauri)
Generated: $(date -u +"%Y-%m-%dT%H:%M:%SZ")
Platform: win (x86_64, built on $(uname -s) with $RUST_TARGET)
Version: ${PACKAGE_VERSION}
Executable version: ${EXECUTABLE_VERSION} (src-tauri/tauri.conf.json)
${VERSION_NOTE}Source commit: ${SOURCE_COMMIT}
Source branch: ${SOURCE_BRANCH}
${AUDIT_STATUS_LINE}
${CARGO_AUDIT_STATUS_LINE}
${CARGO_AUDIT_WARNINGS:+Rust audit warnings (do not fail the release):
${CARGO_AUDIT_WARNINGS}
}Initial data: ${INITIAL_DATA_STATUS}
Signing: UNSIGNED (Windows SmartScreen may warn on first launch)

Copy the contents of this directory to the USB root.
Double-click HospiAgenda.exe. It stores data in portable-data beside the executable.
The checksums cover the program files only: portable-data holds the user's data
and changes on first use. When updating a stick in use, copy the program files
over it and never overwrite portable-data.
MANIFEST

log "Computing SHA-256 checksums for release artifacts"

CHECKSUM_FILE="$PACKAGE_ROOT/RELEASE_MANIFEST.txt.sha256"

# RELEASE_MANIFEST.txt is excluded because the checksum block is appended to
# it after this step; the .sha256 file is excluded to avoid circularity;
# portable-data is excluded because it holds user data that changes on first
# use, so a checksum over it would report a false mismatch.
(
  cd "$PACKAGE_ROOT"
  find . -type f \
    ! -name 'RELEASE_MANIFEST.txt.sha256' \
    ! -name 'RELEASE_MANIFEST.txt' \
    ! -path './portable-data/*' \
    -print0 \
    | sort -z \
    | xargs -0 "${SHA256_CMD[@]}" \
    > "$CHECKSUM_FILE"
)

log "Checksums written: $CHECKSUM_FILE"

{
  printf '\n--- SHA-256 Artifact Checksums ---\n'
  printf 'Verify on target: cd <usb-package> && %s -c RELEASE_MANIFEST.txt.sha256\n\n' "${SHA256_CMD[*]}"
  cat "$CHECKSUM_FILE"
} >> "$PACKAGE_ROOT/RELEASE_MANIFEST.txt"

log "USB package ready: $PACKAGE_ROOT"
