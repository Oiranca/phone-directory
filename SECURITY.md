# Security Policy

## Deployment Model

This application is designed for **local USB installation on shared workstations** within a controlled environment. It is not distributed over the internet and does not have a public release channel.

## Code Signing Status

### macOS
- **Code Signing**: None (the Tauri build is unsigned; see `docs/CODE_SIGNING.md`)
- **Distribution**: No notarization required for USB deployment

### Windows
- **Code Signing**: None
- **SmartScreen**: Not applicable (local USB deployment)
- **Distribution**: Direct file copy to workstation

### Linux
- **Code Signing**: None
- **Distribution**: Direct file copy to workstation

## Known Security Advisories

### Patched Vulnerabilities

The following vulnerabilities have been addressed as of this release:

- **react-router / react-router-dom**: Upgraded to `>=6.30.4` (patches GHSA-2j2x-hqr9-3h42 — moderate severity open redirect vulnerability)
- **esbuild** (via vite): Upgraded to vite `>=6.4.3` which pulls esbuild `>=0.25.0` (patches GHSA-67mh-4wv8-2f99 — moderate severity CORS bypass during development)
- **Build and release toolchain**: Upgraded direct tooling (`postcss` and `vite`) and pinned patched transitives with `pnpm` overrides for `brace-expansion`, `browserslist`, `cross-spawn`, `form-data`, `nanoid`, and `ws`. Electron, electron-builder, `concurrently` and `wait-on` were removed on 2026-12-19, and their transitive overrides with them.
- **`braces` (GHSA-vfj7-8cjw-p6xm)**: Tailwind CSS 4 removes the development dependency path that installed the vulnerable package. The release allowlist is empty.

### Accepted Risks

No active high or critical advisory exceptions. The release allowlist is [`scripts/audit-allowlist.json`](scripts/audit-allowlist.json).

## Import Rate Limiting

To protect against resource exhaustion attacks, the following limits are enforced:

- **CSV Import**: Maximum 5,000 rows per file
- **Spreadsheet Import** (XLSX, ODS, XLS): Maximum 5,000 rows per file
- **File Size**: Maximum 5 MB per import file

Files exceeding these limits will be rejected with an error message instructing the user to split the file and import in batches.

## Dependency Update Cadence

### Pre-Release Audit Gate

`scripts/lib/audit-gate.sh` runs `pnpm audit --json` and is sourced by `scripts/release-usb-tauri.sh` before every build. Its tests run in `pnpm run ci`. The raw JSON output is filtered through `scripts/audit-allowlist.json`: advisories whose GHSA ID appears in the allowlist are accepted; any remaining high-severity or critical advisory that is **not** in the allowlist aborts the release with a non-zero exit code. Infrastructure errors (missing lockfile, registry unreachable, invalid output) also abort the release — the gate fails safe rather than fail-open. No USB artifact will be produced until the gate passes.

Rust crates are audited by a second gate, `scripts/lib/cargo-audit-gate.sh` (`cargo audit` on `src-tauri/Cargo.lock`). Only vulnerabilities fail the release, unless listed in `scripts/cargo-audit-allowlist.json` with an expiry; unmaintained, unsound and yanked warnings are listed in the manifest. Its bypass is `SKIP_CARGO_AUDIT=1` with `SKIP_CARGO_AUDIT_REASON`, recorded as `Rust crates (Cargo.lock): BYPASSED — reason: ...`. Its tests run in `pnpm run test:usb-script`.

### Manual Update Cadence

Before each release:

1. **Review and update Tauri** — check the Tauri releases for security fixes. Update `@tauri-apps/api` and `@tauri-apps/cli` in `package.json` and the `tauri` crates in `src-tauri/Cargo.toml`, then validate `cargo test` and the build pass.
2. **Review critical dependencies** — check `react`, `react-router`, `vite`, and any file-system utilities (JavaScript and Rust) for known advisories.
3. **Run `pnpm audit`** — review all reported advisories. Resolve high-severity and critical findings before producing USB artifacts. For advisories that cannot be patched (e.g. transitive dependency with no upstream fix), document them in the **Accepted Risks** section above with a clear mitigation rationale.
4. **Document accepted risks** — any advisory explicitly accepted must be recorded in this file with severity, CVE/GHSA identifier, mitigation rationale, and remediation path.

### SKIP_AUDIT Override

The preferred way to handle a known advisory is to add it to `scripts/audit-allowlist.json` (see above). The gate will then pass without any bypass.

When the allowlist cannot be updated in time (e.g. an emergency release), the gate can be bypassed with `SKIP_AUDIT=1`. A non-empty `SKIP_AUDIT_REASON` is **required** — the release aborts if the reason is missing:

```bash
SKIP_AUDIT=1 \
  SKIP_AUDIT_REASON="Emergency exception documented in SECURITY.md" \
  <command that calls run_audit_gate>
```

The value must be exactly `1` — other values (`true`, `yes`, `2`, or empty string) are ignored and the gate remains active.

**Bypass status is recorded in the gate status line**, which the package script writes to the release manifest of the produced USB package, so every artifact is traceable:

```
Dependency audit: BYPASSED — reason: Emergency exception documented in SECURITY.md
```

A normal audited release records:

```
Dependency audit: PASSED (allowlist 0 entries)
```

**This override is for explicit, reviewed risk acceptance only.** Use it when:
- A known advisory is already documented and accepted in this file and adding it to the allowlist is not yet possible.
- An upstream fix is not yet available and the risk has been assessed as acceptable for this deployment model.

Do **not** use `SKIP_AUDIT=1` to suppress unknown or uninvestigated advisories. Any use of the override must be intentional and traceable.

## Future Distribution Recommendations

If this application is ever distributed publicly (via GitHub releases, app stores, or direct download):

1. **Enable Platform Code Signing**:
   - macOS: Obtain Apple Developer ID certificate and enable notarization in the Tauri bundle configuration
   - Windows: Obtain a code signing certificate and configure it in the Tauri bundle configuration
   - Linux: Configure GPG signing for `.deb`/`.rpm` packages if applicable

2. **Enable a Release Update Channel**:
   - Decide on a publish and update mechanism for the Tauri application
   - Implement release artifact checksums and signature verification

3. **Regular Dependency Audits**:
   - Run `pnpm audit` before every release
   - Address all critical and high severity vulnerabilities
   - Document accepted risks in this file

## Reporting a Vulnerability

If you discover a security vulnerability in this project, please contact the development team directly rather than opening a public issue.

**Contact**: jeseromeroarbelo@gmail.com
