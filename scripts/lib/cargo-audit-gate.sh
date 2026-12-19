#!/usr/bin/env bash
# cargo-audit-gate.sh — sourceable Rust dependency audit gate.
#
# Usage: source this file, then call run_cargo_audit_gate.
# Reads:  REPO_ROOT; SKIP_CARGO_AUDIT=1 + SKIP_CARGO_AUDIT_REASON to bypass.
# Sets:   CARGO_AUDIT_STATUS_LINE  manifest line ("Rust crates (Cargo.lock): ...")
#         CARGO_AUDIT_WARNINGS     manifest lines for non-failing warnings
# Exits non-zero (the caller runs under set -e) on any non-allowlisted
# vulnerability or when the audit cannot complete.

run_cargo_audit_gate() {
  CARGO_AUDIT_STATUS_LINE=""
  CARGO_AUDIT_WARNINGS=""

  if [[ "${SKIP_CARGO_AUDIT:-0}" == "1" ]]; then
    local reason
    reason="$(printf '%s' "${SKIP_CARGO_AUDIT_REASON:-}" | LC_ALL=C tr -d '\000-\037\177' | LC_ALL=C sed 's/^[[:space:]]*//;s/[[:space:]]*$//')"
    if [[ -z "$reason" || ${#reason} -gt 200 ]]; then
      printf '[cargo-audit] ✗ SKIP_CARGO_AUDIT=1 needs a SKIP_CARGO_AUDIT_REASON of 1-200 characters.\n' >&2
      exit 1
    fi
    CARGO_AUDIT_STATUS_LINE="Rust crates (Cargo.lock): BYPASSED — reason: ${reason}"
    printf '[cargo-audit] %s\n' "$CARGO_AUDIT_STATUS_LINE" >&2
    return 0
  fi

  local raw result rc=0
  raw="$(cargo audit --json --file "$REPO_ROOT/src-tauri/Cargo.lock" 2>/dev/null)" || true
  result="$(printf '%s' "$raw" | node "$REPO_ROOT/scripts/lib/cargo-audit-core.mjs" "$REPO_ROOT/scripts/cargo-audit-allowlist.json")" || rc=$?
  if [[ $rc -ne 0 ]]; then
    printf '[cargo-audit] ✗ Rust dependency audit failed — release aborted.\n' >&2
    printf '[cargo-audit]   Fix the dependency, or add an entry with an expiry to scripts/cargo-audit-allowlist.json.\n' >&2
    exit 1
  fi
  CARGO_AUDIT_STATUS_LINE="Rust crates (Cargo.lock): $(printf '%s\n' "$result" | head -1)"
  CARGO_AUDIT_WARNINGS="$(printf '%s\n' "$result" | tail -n +2)"
}
