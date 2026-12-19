#!/usr/bin/env bash
# release-usb-tauri.test.sh — hermetic tests for scripts/release-usb-tauri.sh
# and scripts/lib/validate-initial-data.mjs.
#
#   bash scripts/release-usb-tauri.test.sh
#
# The release script runs inside a sandbox copy of the repo with stubbed pnpm,
# cargo, rustup, mingw and git on PATH. Nothing real is built or audited.

set -euo pipefail

REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# pwd -P: audit-gate-core.mjs compares its path with realpath (macOS /var -> /private/var).
ROOT="$(cd "$(mktemp -d "${TMPDIR:-/tmp}/release-usb-tauri-test.XXXXXX")" && pwd -P)"
trap 'rm -rf "$ROOT"' EXIT

PASS_COUNT=0
FAIL_COUNT=0
pass() { PASS_COUNT=$((PASS_COUNT + 1)); printf '  PASS: %s\n' "$1"; }
fail() { FAIL_COUNT=$((FAIL_COUNT + 1)); printf '  FAIL: %s\n' "$1"; }

CLEAN_JSON='{"actions":[],"advisories":{},"muted":[],"metadata":{"vulnerabilities":{"info":0,"low":0,"moderate":0,"high":0,"critical":0},"dependencies":584}}'
TARGET="x86_64-pc-windows-gnu"
CARGO_CLEAN_JSON='{"vulnerabilities":{"found":false,"count":0,"list":[]},"warnings":{"unmaintained":[{"advisory":{"id":"RUSTSEC-0000-0001","title":"stub is unmaintained"},"package":{"name":"stub","version":"1.0.0"}}]}}'
CARGO_VULN_JSON='{"vulnerabilities":{"found":true,"count":1,"list":[{"advisory":{"id":"RUSTSEC-0000-0002","title":"stub flaw"},"package":{"name":"stubvuln","version":"1.0.0"}}]},"warnings":{}}'

# --- release script sandbox ----------------------------------------------------

new_sandbox() {
  local sandbox bin
  sandbox="$(mktemp -d "$ROOT/sandbox-XXXXXX")"
  bin="$sandbox/.bin"
  mkdir -p "$sandbox/scripts/lib" "$sandbox/usb-launchers" "$sandbox/src-tauri" "$bin"
  cp "$REPO_ROOT/scripts/release-usb-tauri.sh" "$sandbox/scripts/"
  cp "$REPO_ROOT/scripts/audit-allowlist.json" "$sandbox/scripts/"
  cp "$REPO_ROOT/scripts/lib/audit-gate.sh" \
     "$REPO_ROOT/scripts/lib/audit-gate-core.mjs" \
     "$REPO_ROOT/scripts/lib/cargo-audit-gate.sh" \
     "$REPO_ROOT/scripts/lib/cargo-audit-core.mjs" \
     "$REPO_ROOT/scripts/lib/validate-initial-data.mjs" "$sandbox/scripts/lib/"
  printf '[]\n' > "$sandbox/scripts/cargo-audit-allowlist.json"
  cp "$REPO_ROOT/usb-launchers/README.tauri-win.txt" "$sandbox/usb-launchers/"
  printf '{"name":"sandbox","version":"9.9.9"}\n' > "$sandbox/package.json"
  printf '{"version":"0.6.0"}\n' > "$sandbox/src-tauri/tauri.conf.json"

  # pnpm: audit -> canned JSON (and records the env it saw); `exec tauri
  # --version` -> ok unless STUB_NO_TAURI; `tauri build` -> fabricates the exe.
  cat > "$bin/pnpm" <<STUB
#!/usr/bin/env bash
set -euo pipefail
case "\${1:-}" in
  audit)
    printf 'TEST_MODE=%s ALLOWLIST=%s\n' "\${AUDIT_GATE_TEST_MODE-unset}" "\${AUDIT_ALLOWLIST-unset}" > '$sandbox/audit-env.marker'
    if [[ -n "\${STUB_AUDIT_FAIL:-}" ]]; then printf 'not json'; exit 1; fi
    printf '%s' '$CLEAN_JSON'
    ;;
  exec)
    [[ "\${2:-}" == tauri && -z "\${STUB_NO_TAURI:-}" ]] || exit 1
    ;;
  tauri)
    printf '%s\n' "\$*" > '$sandbox/tauri-build.argv'
    printf 'TAURI_CONFIG=%s\n' "\${TAURI_CONFIG-unset}" > '$sandbox/tauri-env.marker'
    printf 'CARGO_TARGET_DIR=%s\n' "\${CARGO_TARGET_DIR-unset}" >> '$sandbox/tauri-env.marker'
    [[ "\$*" == "tauri build --no-bundle --target $TARGET -- --locked" ]] || exit 90
    mkdir -p '$sandbox/dist' '$sandbox/src-tauri/target/$TARGET/release'
    printf '<script src="/assets/index-AbC123.js"></script>\n' > '$sandbox/dist/index.html'
    if [[ -n "\${STUB_NO_EMBED:-}" ]]; then
      printf 'MZ fake exe without assets http://localhost:5173\n' > '$sandbox/src-tauri/target/$TARGET/release/hospiagenda.exe'
    else
      printf 'MZ fake exe assets/index-AbC123.js http://localhost:5173\n' > '$sandbox/src-tauri/target/$TARGET/release/hospiagenda.exe'
    fi
    printf 'dll\n' > '$sandbox/src-tauri/target/$TARGET/release/WebView2Loader.dll'
    ;;
  *) ;;
esac
STUB
  cat > "$bin/rustup" <<STUB
#!/usr/bin/env bash
[[ -n "\${STUB_NO_TARGET:-}" ]] || printf '$TARGET\n'
STUB
  # cargo: `audit --json` -> canned report (clean, or with a vulnerability);
  # `audit --version` -> ok unless STUB_NO_CARGO_AUDIT; anything else -> ok.
  cat > "$bin/cargo" <<STUB
#!/usr/bin/env bash
if [[ "\${1:-}" == test ]]; then
  printf '%s\n' "\$*" > '$sandbox/cargo-test.argv'
  [[ "\$*" == "test --locked "* ]] || exit 95
  exit 0
fi
if [[ "\${1:-}" == audit ]]; then
  [[ "\${2:-}" == --version ]] && { [[ -z "\${STUB_NO_CARGO_AUDIT:-}" ]]; exit; }
  if [[ -n "\${STUB_CARGO_VULN:-}" ]]; then printf '%s' '$CARGO_VULN_JSON'; else printf '%s' '$CARGO_CLEAN_JSON'; fi
  exit "\${STUB_CARGO_EXIT:-0}"
fi
exit 0
STUB
  for tool in x86_64-w64-mingw32-gcc x86_64-w64-mingw32-windres; do
    printf '#!/usr/bin/env bash\nexit 0\n' > "$bin/$tool"
  done
  cat > "$bin/git" <<'STUB'
#!/usr/bin/env bash
case "$*" in
  "rev-parse --short HEAD") printf 'deadbee\n' ;;
  "rev-parse --abbrev-ref HEAD") printf 'kx/test-branch\n' ;;
  "status --porcelain") [[ -z "${STUB_DIRTY:-}" ]] || printf ' M scripts/x\n' ;;
esac
exit 0
STUB
  chmod +x "$bin"/*
  printf '%s' "$sandbox"
}

# run_release <sandbox> [env VAR=val ...] -- <script args...>; sets RC and OUT
run_release() {
  local sandbox="$1"; shift
  local envs=()
  while [[ "$1" != "--" ]]; do envs+=("$1"); shift; done
  shift
  RC=0
  # ${envs[@]+...}: an empty array is an unbound variable under bash 3.2 + set -u.
  OUT="$(env ${envs[@]+"${envs[@]}"} PATH="${RUN_PATH:-$sandbox/.bin:$PATH}" bash "$sandbox/scripts/release-usb-tauri.sh" "$@" 2>&1)" || RC=$?
}

PKG() { printf '%s/dist-portable/usb-package' "$1"; }
manifest_has() { grep -qF -- "$2" "$(PKG "$1")/RELEASE_MANIFEST.txt"; }

printf 'release-usb-tauri.sh\n'

S="$(new_sandbox)"
run_release "$S" -- win
if [[ $RC -eq 0 ]] && [[ -f "$(PKG "$S")/HospiAgenda.exe" && -f "$(PKG "$S")/WebView2Loader.dll" && -f "$(PKG "$S")/README.txt" && -d "$(PKG "$S")/portable-data" ]]; then
  pass "happy path builds the package layout"
else
  fail "happy path builds the package layout (rc=$RC) $OUT"
fi
manifest_has "$S" "Dependency audit: PASSED" && pass "manifest records the audit line" || fail "manifest records the audit line"
manifest_has "$S" "Rust crates (Cargo.lock): PASSED (allowlist 0 entries; 1 warnings)" && pass "manifest records the Rust audit line" || fail "manifest records the Rust audit line"
manifest_has "$S" "unmaintained: RUSTSEC-0000-0001 stub 1.0.0" && pass "manifest lists Rust audit warnings" || fail "manifest lists Rust audit warnings"
manifest_has "$S" "Version: 9.9.9" && manifest_has "$S" "Executable version: 0.6.0" && pass "manifest has package and executable versions" || fail "manifest has package and executable versions"
manifest_has "$S" "embedded version differs" && pass "manifest notes a version mismatch" || fail "manifest notes a version mismatch"
[[ "$(cat "$S/audit-env.marker")" == "TEST_MODE=unset ALLOWLIST=unset" ]] && pass "audit gate ran without test sentinels (no inherited env)" || fail "audit gate ran without test sentinels"

# every file except the manifest and its checksum file is in the checksum list
listed="$(awk '{print $2}' "$(PKG "$S")/RELEASE_MANIFEST.txt.sha256" | sort)"
expected="$(cd "$(PKG "$S")" && find . -type f ! -name RELEASE_MANIFEST.txt ! -name RELEASE_MANIFEST.txt.sha256 ! -path './portable-data/*' | sort)"
[[ -n "$listed" && "$listed" == "$expected" ]] && pass "checksum list covers every file but the manifest, its checksum file and portable-data" || fail "checksum list coverage: listed=[$listed] expected=[$expected]"
(cd "$(PKG "$S")" && shasum -a 256 -c RELEASE_MANIFEST.txt.sha256 >/dev/null 2>&1) && pass "checksums verify" || fail "checksums verify"

S="$(new_sandbox)"
run_release "$S" AUDIT_GATE_TEST_MODE=1 AUDIT_ALLOWLIST=/tmp/evil.json TAURI_CONFIG='{"build":{}}' -- win
[[ "$(cat "$S/audit-env.marker")" == "TEST_MODE=unset ALLOWLIST=unset" ]] && pass "inherited AUDIT_GATE_TEST_MODE and AUDIT_ALLOWLIST are neutralised" || fail "inherited audit sentinels reach the gate: $(cat "$S/audit-env.marker")"
grep -qx "TAURI_CONFIG=unset" "$S/tauri-env.marker" && pass "inherited TAURI_CONFIG is neutralised" || fail "inherited TAURI_CONFIG reaches the build"

S="$(new_sandbox)"
run_release "$S" SKIP_AUDIT=1 SKIP_AUDIT_REASON="offline lab build" -- win
[[ $RC -eq 0 ]] && manifest_has "$S" "BYPASSED — reason: offline lab build" && pass "SKIP_AUDIT reason is recorded in the manifest" || fail "SKIP_AUDIT reason is recorded (rc=$RC)"

S="$(new_sandbox)"
run_release "$S" STUB_AUDIT_FAIL=1 -- win
[[ $RC -ne 0 && ! -d "$(PKG "$S")" && ! -f "$S/tauri-build.argv" ]] && pass "a failing audit aborts before the build" || fail "a failing audit aborts before the build (rc=$RC)"

S="$(new_sandbox)"
run_release "$S" STUB_NO_EMBED=1 -- win
[[ $RC -ne 0 && ! -d "$(PKG "$S")" ]] && grep -q "does not embed the frontend" <<<"$OUT" && pass "an exe without the embedded frontend is refused" || fail "an exe without the embedded frontend is refused (rc=$RC)"

S="$(new_sandbox)"
run_release "$S" STUB_NO_TARGET=1 STUB_NO_TAURI=1 -- win
[[ $RC -eq 1 ]] && grep -q "rustup target add $TARGET" <<<"$OUT" && grep -q "pnpm install --frozen-lockfile" <<<"$OUT" && pass "missing target and tauri CLI are reported with install hints" || fail "missing requirements hints (rc=$RC) $OUT"

S="$(new_sandbox)"
run_release "$S" STUB_CARGO_VULN=1 STUB_CARGO_EXIT=1 -- win
[[ $RC -ne 0 && ! -d "$(PKG "$S")" && ! -f "$S/tauri-build.argv" ]] && grep -q "RUSTSEC-0000-0002" <<<"$OUT" && pass "a Rust vulnerability aborts before the build" || fail "a Rust vulnerability aborts before the build (rc=$RC)"

S="$(new_sandbox)"
run_release "$S" STUB_CARGO_VULN=1 SKIP_AUDIT=1 SKIP_AUDIT_REASON="npm only" -- win
[[ $RC -ne 0 ]] && pass "SKIP_AUDIT does not bypass the Rust audit" || fail "SKIP_AUDIT does not bypass the Rust audit"

S="$(new_sandbox)"
printf '[{"id":"RUSTSEC-0000-0002","package":"stubvuln","reason":"test","expires":"2999-01-01"}]\n' > "$S/scripts/cargo-audit-allowlist.json"
run_release "$S" STUB_CARGO_VULN=1 -- win
[[ $RC -eq 0 ]] && manifest_has "$S" "Rust crates (Cargo.lock): PASSED (allowlist 1 entries" && pass "an allowlisted Rust vulnerability passes" || fail "an allowlisted Rust vulnerability passes (rc=$RC)"

S="$(new_sandbox)"
printf '[{"id":"RUSTSEC-0000-0002","package":"stubvuln","reason":"test","expires":"2000-01-01"}]\n' > "$S/scripts/cargo-audit-allowlist.json"
run_release "$S" STUB_CARGO_VULN=1 -- win
[[ $RC -ne 0 ]] && pass "an expired Rust allowlist entry aborts" || fail "an expired Rust allowlist entry aborts"

S="$(new_sandbox)"
run_release "$S" STUB_CARGO_VULN=1 SKIP_CARGO_AUDIT=1 SKIP_CARGO_AUDIT_REASON="known, tracked in #999" -- win
[[ $RC -eq 0 ]] && manifest_has "$S" "Rust crates (Cargo.lock): BYPASSED — reason: known, tracked in #999" && pass "SKIP_CARGO_AUDIT reason is recorded" || fail "SKIP_CARGO_AUDIT reason is recorded (rc=$RC)"

S="$(new_sandbox)"
run_release "$S" STUB_CARGO_VULN=1 SKIP_CARGO_AUDIT=1 -- win
[[ $RC -ne 0 ]] && pass "SKIP_CARGO_AUDIT without a reason aborts" || fail "SKIP_CARGO_AUDIT without a reason aborts"

S="$(new_sandbox)"
run_release "$S" STUB_NO_CARGO_AUDIT=1 -- win
[[ $RC -eq 1 ]] && grep -q "cargo install cargo-audit --locked" <<<"$OUT" && pass "missing cargo-audit is reported with an install hint" || fail "missing cargo-audit hint (rc=$RC)"

S="$(new_sandbox)"
run_release "$S" STUB_CARGO_EXIT=1 -- win
[[ $RC -eq 0 ]] && pass "cargo audit exiting 1 with a clean report does not fail the release" || fail "cargo audit exit code alone must not decide (rc=$RC)"

S="$(new_sandbox)"
run_release "$S" -- mac
[[ $RC -eq 2 ]] && pass "non-Windows platform is rejected" || fail "non-Windows platform is rejected (rc=$RC)"

S="$(new_sandbox)"; D="$S/data"; mkdir -p "$D"
printf '{"records":[]}' > "$D/contacts.json"; printf '{"records":[]}' > "$D/beepers.json"
run_release "$S" -- win --data-dir "$D"
if [[ $RC -eq 0 && -f "$(PKG "$S")/portable-data/data/contacts.json" && -f "$(PKG "$S")/portable-data/data/beepers.json" ]] && manifest_has "$S" "INCLUDED (contacts.json, beepers.json)"; then
  pass "--data-dir seeds portable-data and is recorded"
else
  fail "--data-dir seeds portable-data (rc=$RC)"
fi

S="$(new_sandbox)"; D="$S/data2"; mkdir -p "$D"
printf '{"records":[]}' > "$D/contacts.json"; printf '{"records":[]}' > "$D/beepers.json"
run_release "$S" -- win --data-dir "$D"
if [[ $RC -eq 0 ]] && ! grep -q "portable-data" "$(PKG "$S")/RELEASE_MANIFEST.txt.sha256" && [[ -f "$(PKG "$S")/portable-data/data/contacts.json" ]] \
  && manifest_has "$S" "never overwrite portable-data"; then
  pass "seeded portable-data is excluded from the checksums and the manifest says to never overwrite it"
else
  fail "portable-data excluded from checksums (rc=$RC)"
fi
(cd "$(PKG "$S")" && printf '{"records":[1]}' > portable-data/data/contacts.json && shasum -a 256 -c RELEASE_MANIFEST.txt.sha256 >/dev/null 2>&1) && pass "checksums still verify after the user data changed" || fail "checksums fail after the user data changed"

S="$(new_sandbox)"
run_release "$S" -- win
[[ "$(cat "$S/cargo-test.argv")" == "test --locked --manifest-path $S/src-tauri/Cargo.toml" ]] && pass "cargo test runs with --locked" || fail "cargo test argv: $(cat "$S/cargo-test.argv" 2>&1)"
[[ "$(cat "$S/tauri-build.argv")" == "tauri build --no-bundle --target $TARGET -- --locked" ]] && pass "the Tauri build runs with --locked" || fail "tauri build argv"
manifest_has "$S" "Source commit: deadbee" && ! manifest_has "$S" "uncommitted changes" && manifest_has "$S" "Source branch: kx/test-branch" && pass "a clean tree records commit and branch" || fail "clean provenance"

S="$(new_sandbox)"
run_release "$S" STUB_DIRTY=1 -- win
manifest_has "$S" "Source commit: deadbee (uncommitted changes)" && pass "a dirty tree is marked in the manifest" || fail "dirty provenance (rc=$RC)"

S="$(new_sandbox)"
run_release "$S" CARGO_TARGET_DIR=/tmp/elsewhere -- win
grep -qx "CARGO_TARGET_DIR=unset" "$S/tauri-env.marker" && pass "inherited CARGO_TARGET_DIR is neutralised" || fail "inherited CARGO_TARGET_DIR reaches the build"

S="$(new_sandbox)"; mkdir -p "$(PKG "$S")"; printf 'last good\n' > "$(PKG "$S")/HospiAgenda.exe"
run_release "$S" STUB_AUDIT_FAIL=1 -- win
[[ $RC -ne 0 && "$(cat "$(PKG "$S")/HospiAgenda.exe" 2>/dev/null)" == "last good" ]] && pass "a failed gate keeps the previous package" || fail "a failed gate keeps the previous package (rc=$RC)"

S="$(new_sandbox)"
TOOLS="$ROOT/tools-$$"; mkdir -p "$TOOLS"
for t in bash env node git grep sed awk sort xargs find tr head tail cat cp mkdir rm chmod date uname mktemp dirname cut wc; do
  p="$(command -v "$t")" && ln -sf "$p" "$TOOLS/$t"
done
RUN_PATH="$S/.bin:$TOOLS" run_release "$S" -- win
[[ $RC -eq 1 ]] && grep -q "shasum or sha256sum" <<<"$OUT" && pass "a missing checksum tool is a hard error" || fail "missing checksum tool (rc=$RC) $OUT"
unset RUN_PATH

S="$(new_sandbox)"
run_release "$S" STUB_NO_CARGO_AUDIT=1 SKIP_CARGO_AUDIT=1 SKIP_CARGO_AUDIT_REASON="audit tool not installed on this machine" -- win
[[ $RC -eq 0 ]] && manifest_has "$S" "BYPASSED — reason: audit tool not installed" && pass "SKIP_CARGO_AUDIT works without cargo-audit installed" || fail "skip without cargo-audit (rc=$RC) $OUT"

S="$(new_sandbox)"; mkdir -p "$S/dist-portable/seed"; printf '{"records":[]}' > "$S/dist-portable/seed/contacts.json"; printf '{"records":[]}' > "$S/dist-portable/seed/beepers.json"
run_release "$S" -- win --data-dir "$S/dist-portable/seed"
[[ $RC -eq 2 ]] && grep -q "cannot be inside dist-portable" <<<"$OUT" && pass "--data-dir inside dist-portable is refused" || fail "--data-dir inside dist-portable (rc=$RC) $OUT"

S="$(new_sandbox)"
run_release "$S" -- win --bogus
[[ $RC -eq 2 ]] && grep -q "Unknown release argument: --bogus" <<<"$OUT" && pass "an unknown argument is refused" || fail "unknown argument (rc=$RC)"

S="$(new_sandbox)"; D="$S/data3"; mkdir -p "$D"
printf '{"records":[]}' > "$D/contacts.json"; printf '{"records":[]}' > "$D/beepers.json"
run_release "$S" STUB_AUDIT_FAIL=1 -- win --data-dir "$D"
[[ $RC -ne 0 && ! -f "$S/tauri-build.argv" ]] && pass "--data-dir with a failing gate aborts before the build" || fail "--data-dir with a failing gate (rc=$RC)"

# --- validate-initial-data.mjs ---------------------------------------------------

printf '\nvalidate-initial-data.mjs\n'
VALIDATE="$REPO_ROOT/scripts/lib/validate-initial-data.mjs"

validate() { # <source> ; sets RC and OUT, snapshot in $SNAP
  SNAP="$(mktemp -d "$ROOT/snap-XXXXXX")"
  RC=0
  OUT="$(node "$VALIDATE" "$1" "$SNAP" 2>&1)" || RC=$?
}
dataset() {
  local d; d="$(mktemp -d "$ROOT/data-XXXXXX")"
  printf '{"records":[]}' > "$d/contacts.json"
  printf '{"records":[]}' > "$d/beepers.json"
  printf '%s' "$d"
}

D="$(dataset)"; validate "$D"
[[ $RC -eq 0 && "$OUT" == "contacts.json, beepers.json" && -f "$SNAP/contacts.json" ]] && pass "valid dataset is snapshotted" || fail "valid dataset (rc=$RC) $OUT"

D="$(dataset)"; printf '{"managedPaths":{"dataFilePath":true,"backupDirectoryPath":true}}' > "$D/settings.json"; validate "$D"
[[ $RC -eq 0 && "$OUT" == *settings.json* ]] && pass "settings.json with managed paths is accepted" || fail "settings.json with managed paths (rc=$RC) $OUT"

D="$(dataset)"; rm "$D/beepers.json"; validate "$D"
[[ $RC -eq 2 && "$OUT" == *"beepers.json is required"* ]] && pass "missing beepers.json is refused" || fail "missing beepers.json (rc=$RC) $OUT"

D="$(dataset)"; printf '{"managedPaths":{"dataFilePath":true,"backupDirectoryPath":false}}' > "$D/settings.json"; validate "$D"
[[ $RC -eq 2 && "$OUT" == *"managedPaths flags"* ]] && pass "settings.json with a false managedPaths flag is refused" || fail "bad managedPaths (rc=$RC) $OUT"

D="$(dataset)"; printf '{"theme":"x"}' > "$D/settings.json"; validate "$D"
[[ $RC -eq 2 ]] && pass "settings.json without managedPaths is refused" || fail "settings without managedPaths (rc=$RC)"

D="$(dataset)"; printf '{}' > "$D/contacts.json"; validate "$D"
[[ $RC -eq 2 && "$OUT" == *"records array"* ]] && pass "contacts.json without records is refused" || fail "contacts without records (rc=$RC) $OUT"

D="$(dataset)"; ln -s "$D" "$ROOT/link-to-data"; validate "$ROOT/link-to-data"; rm "$ROOT/link-to-data"
[[ $RC -eq 2 && "$OUT" == *"not a file or symbolic link"* ]] && pass "symlinked source directory is refused" || fail "symlinked source (rc=$RC) $OUT"

D="$(dataset)"; mv "$D/beepers.json" "$ROOT/real-beepers.json"; ln -s "$ROOT/real-beepers.json" "$D/beepers.json"; validate "$D"
[[ $RC -eq 2 && "$OUT" == *"not a symbolic link"* ]] && pass "symlinked data file is refused" || fail "symlinked data file (rc=$RC) $OUT"

printf '\ncargo-audit-core.mjs\n'
CORE="$REPO_ROOT/scripts/lib/cargo-audit-core.mjs"
core() { # <allowlist-json> <cargo-json>; sets RC and OUT
  printf '%s' "$1" > "$ROOT/allow.json"
  RC=0
  OUT="$(printf '%s' "$2" | node "$CORE" "$ROOT/allow.json" 2>&1)" || RC=$?
}
core '[]' 'not json'
[[ $RC -eq 3 ]] && pass "unparseable cargo audit output fails safe" || fail "unparseable output (rc=$RC)"
core '[]' '{"warnings":{}}'
[[ $RC -eq 3 ]] && pass "a report without vulnerabilities fails safe" || fail "report without vulnerabilities (rc=$RC)"
core '[]' "$CARGO_VULN_JSON"
[[ $RC -eq 2 ]] && pass "a vulnerability fails" || fail "vulnerability (rc=$RC)"
core '[{"id":"RUSTSEC-0000-0002","package":"other","reason":"x","expires":"2999-01-01"}]' "$CARGO_VULN_JSON"
[[ $RC -eq 2 ]] && pass "an allowlist entry for another package does not accept it" || fail "allowlist package match (rc=$RC)"
core '[{"id":"RUSTSEC-0000-0002","package":"stubvuln","reason":"x"}]' "$CARGO_VULN_JSON"
[[ $RC -eq 3 ]] && pass "an allowlist entry without expiry is rejected" || fail "allowlist entry without expiry (rc=$RC)"
core '[]' '{"vulnerabilities":{"list":[]},"warnings":{"yanked":[{"advisory":null,"package":{"name":"yankedcrate","version":"1.2.3"}}]}}'
[[ $RC -eq 0 && "$OUT" == *"yanked: no advisory id yankedcrate 1.2.3"* ]] && pass "a yanked warning without an advisory is listed" || fail "yanked without advisory (rc=$RC) $OUT"
core '[]' "$CARGO_CLEAN_JSON"
[[ $RC -eq 0 && "$OUT" == *"unmaintained: RUSTSEC-0000-0001"* ]] && pass "warnings are listed and do not fail" || fail "warnings (rc=$RC) $OUT"

printf '\n================================\nResults: %d passed, %d failed\n' "$PASS_COUNT" "$FAIL_COUNT"
[[ $FAIL_COUNT -eq 0 ]]
