# USB Release Handoff Checklist

This checklist covers two USB packages: the Tauri Windows package
(`pnpm run release:usb:tauri`, below) and the Electron package
(`pnpm run release:usb`, which uses `electron-builder`).

## Tauri Windows USB package

One command on macOS (or Linux) produces a folder to copy to a USB stick and
run on Windows by double-clicking `HospiAgenda.exe`:

```bash
pnpm run release:usb:tauri -- win [--data-dir <managed-data-directory>]
```

Build requirements (GNU route; no Microsoft SDK or licence involved):

```bash
brew install mingw-w64
rustup target add x86_64-pc-windows-gnu
```

The script checks them first and prints what is missing. It then runs the same
steps as the Electron release: typecheck, the npm dependency audit gate
(`scripts/lib/audit-gate.sh`, including the documented `SKIP_AUDIT` bypass;
`pnpm audit` covers npm dependencies only, so the manifest records
`Rust crates (Cargo.lock): NOT AUDITED`),
`pnpm test` and `cargo test`, then `pnpm tauri build --no-bundle --target
x86_64-pc-windows-gnu`. It does not run the agent-browser E2E, which drives
Electron. The build must go through the Tauri CLI: a plain `cargo build
--release` omits the `custom-protocol` feature and the executable would load
the dev server URL instead of its embedded frontend.

`--data-dir` takes the same app-managed directory and has the same validation
as the Electron script (`contacts.json` and `beepers.json` required,
`settings.json` only with both `managedPaths` flags true).

Output in `dist-portable/usb-package/`:

```txt
HospiAgenda.exe              Tauri executable, frontend embedded
WebView2Loader.dll           required beside the exe (loaded at startup)
README.txt                   Spanish operator instructions
RELEASE_MANIFEST.txt         package and executable versions, commit, audit status, signing status
RELEASE_MANIFEST.txt.sha256  SHA-256 of every other file
portable-data/               empty, or data/{contacts,beepers,settings}.json
```

A release executable resolves its data to `portable-data/` beside the exe (a
release build counts as packaged; debug builds use the OS app-data location).

### Known drift: executable version

The executable's embedded version comes from `src-tauri/tauri.conf.json`
(`0.6.0` today), not from `package.json`. The manifest prints both
(`Version:` and `Executable version:`) and adds a note when they differ.
Aligning them is a separate task.

### Not verified (no Windows machine at build time)

Run this on a Windows 10/11 machine before handing the USB over, and report
the result in #553/#554:

- [ ] `HospiAgenda.exe` launches by double-click from the USB (not only from
      the local disk), with `WebView2Loader.dll` beside it.
- [ ] Launch on a machine without Edge WebView2 Runtime (offline: Standalone
      installer; whether Evergreen works offline is hospital policy, #553): note what the user
      sees. The runtime ships with Windows 11 and updated Windows 10.
- [ ] Windows SmartScreen / Defender behavior for the unsigned exe from a USB.
- [ ] Data is written to `portable-data\data\` on the USB (create a contact,
      close, reopen, confirm the file changed on the stick).
- [ ] The initial data from `--data-dir` shows up on first launch.
- [ ] `shasum -a 256 -c RELEASE_MANIFEST.txt.sha256` equivalent: compare
      `Get-FileHash` of the exe with the manifest.
- [ ] Windows 7/8 are not supported (the build imports `api-ms-win-crt-*`).

## Tauri package status

Use this command for local Tauri development and its raw executable:

```bash
pnpm tauri:dev
pnpm tauri:build:raw
```

Tauri bundling stays disabled by default; the command below builds a local
macOS app bundle. Windows USB launch, persistence, and offline WebView2 behavior
remain unverified on target hardware. Do not claim Windows USB support until
#553 provides that evidence.

Generate a local macOS app bundle for package and data-layout testing:

```bash
pnpm exec tauri build --bundles app --no-sign --config '{"bundle":{"active":true}}'
```

The generated bundle is `src-tauri/target/release/bundle/macos/HospiAgenda.app`.
Copy that `.app` to the USB root, then double-click `HospiAgenda.app` in Finder.
This unsigned local test bundle is not a distributable release and does not
verify physical USB or Windows behavior. Its `portable-data/` directory belongs
beside the bundle.

The raw packaged executable and app bundle use `portable-data/` beside the
executable container for managed data. Its layout has
`data/contacts.json`, `data/settings.json`, `data/beepers.json`,
`data/audit-log.json`, and `backups/`. Debug builds use the operating system's
Tauri application-data location instead. In **Configuración → Datos e
importación**, **Crear copia de seguridad** saves contacts only. Tauri's
**Importar** action is not wired to its Rust command yet (#561), so it cannot
restore this backup. **Exportar archivo portable** contains contacts and
buscas, not settings. For full recovery with default managed paths, close the
app and copy the entire `portable-data/` directory; to restore, close the app
and replace it from that copy before launch. If **Ruta del archivo de datos**
or **Ruta de la carpeta de copias de seguridad** under **Configuración →
Avanzado** points outside `portable-data/`, copy and restore those locations
too. The managed data path has Rust tests; Windows and physical USB behavior
remain pending in #553/#554.

## Electron USB package

Use the remaining checklist for every operator-facing Electron USB release.
The Tauri package has its own section above.

## 1. Pre-release checks

- Confirm the release branch is merged to `main`.
- Confirm the local working tree is clean.
- Pull the latest `main`.
- Use Node 24.16.0 and pnpm 11.28.2 (`corepack enable`), then install
  dependencies with the locked package manager:

```bash
pnpm install --frozen-lockfile
```

## 2. Build the USB package

Build the package for the current platform:

```bash
pnpm run release:usb
```

Or choose an explicit target:

```bash
pnpm run release:usb -- win
pnpm run release:usb -- mac
pnpm run release:usb -- linux
```

For a preloaded operator USB, explicitly provide the app-managed data directory:

```bash
pnpm run release:usb -- win --data-dir "$HOME/Library/Application Support/hospiagenda/data"
```

Never copy profile data implicitly. `--data-dir` requires `contacts.json` and
`beepers.json`; optional `settings.json` is accepted only with both managed-path
flags enabled. The script snapshots these files before the build, stages only
those supported files, and records their names—not the source path—in the
release manifest. Without `--data-dir`, the release is intentionally blank.

The release script runs:

1. `pnpm typecheck`
2. **Dependency audit gate** (`pnpm audit --json` filtered against `scripts/audit-allowlist.json`)
3. `pnpm test`
4. `pnpm run build`
5. `pnpm run test:e2e` — agent-browser checks eight viewport sizes, CSV/ODS import, conflict handling, persistence, backup restore, phone privacy, and search performance
6. `electron-builder` direct-executable packaging for the selected platform
7. Packaged startup smoke from a temporary payload copy with agent-browser when the target matches the host OS
8. USB package staging under `dist-portable/usb-package/`

Before handoff, use agent-browser with an isolated Electron profile to check other affected
flows and layouts beyond the automated smoke.

The audit gate exits non-zero (aborting the release) if any high- or
critical-severity advisory is not covered by an unexpired allowlist entry.
The result is recorded in `RELEASE_MANIFEST.txt` as one of:

```
Dependency audit: PASSED (allowlist N entries)
Dependency audit: BYPASSED — reason: <reason>
```

Verify the audit status line in `RELEASE_MANIFEST.txt` after the build:

- **PASSED** — all advisories accounted for; release is clean.
- **BYPASSED** — the audit was skipped intentionally; confirm the reason is
  documented and accepted before handing off the USB.

When `release-usb.sh` logs `Running packaged startup smoke`, it has launched
the packaged executable and verified the renderer loaded from `file://`. If the
artifact was cross-built and the log says the smoke was skipped, run
`pnpm run test:e2e:packaged` on the matching target OS before handoff.

If the release is blocked by a `NON-ALLOWLISTED` advisory:

1. Review the advisory: `pnpm audit` (human-readable output).
2. Either resolve it (update the dependency) or add an entry to
   `scripts/audit-allowlist.json` with a GHSA id, package, severity, reason,
   and an expiry date; then re-run `pnpm run release:usb`.
3. Do not use `SKIP_AUDIT=1` unless the advisory is confirmed accepted and a
   reason is recorded.

## 3. Copy to the USB drive

Copy the contents of `dist-portable/usb-package/` to the USB root.

Expected USB root files vary by platform:

| Platform | Required payload |
| --- | --- |
| Windows | `HospiAgenda.exe`, `resources/`, adjacent DLL/PAK runtime files, `README.txt`, `RELEASE_MANIFEST.txt` |
| macOS | `mac/` and/or `mac-arm64/`, `README.txt`, `RELEASE_MANIFEST.txt` |
| Linux | `linux-unpacked/`, `launch.sh`, `README.txt`, `RELEASE_MANIFEST.txt` |

Linux may also include `HospiAgenda.AppImage` when the build configuration produces the versioned AppImage artifact.

Initialized releases additionally require `portable-data/data/contacts.json`
and `portable-data/data/beepers.json`; `settings.json` may also be present.
Confirm `RELEASE_MANIFEST.txt` says `Initial data: INCLUDED (...)`. Blank
releases must say `Initial data: EMPTY (created on first launch)`.

If the USB filesystem strips executable bits, restore them after copying:

```bash
chmod +x <USB_MOUNT>/launch.sh
chmod +x <USB_MOUNT>/linux-unpacked/hospiagenda
```

## 4. Smoke test from USB

Open the packaged application directly:

- Windows: double-click `HospiAgenda.exe`
- macOS: open `mac/HospiAgenda.app` (Intel) or `mac-arm64/HospiAgenda.app` (Apple Silicon)
- Linux: run `./linux-unpacked/hospiagenda`; use `launch.sh` only as the FUSE-less AppImage fallback

Confirm:

- the app opens directly without launcher errors
- `portable-data/` is created at the USB root
- initialized contacts and buscas are visible when the manifest says data was included
- a new or existing contact can be viewed
- settings show usable data and backup paths
- closing and reopening preserves the same data

## 5. Operator handoff

Before handoff, confirm the USB root contains:

- the direct platform executable payload
- `README.txt`
- `RELEASE_MANIFEST.txt`
- `portable-data/` when handing off an initialized drive

Tell the operator:

- open the platform executable directly
- on Windows, keep `HospiAgenda.exe` beside `resources/` and its DLL/PAK runtime files
- keep `portable-data/` with the USB drive
- back up `portable-data/` before major imports or cleanup work
- do not delete `RELEASE_MANIFEST.txt`; it identifies the build

## 6. Failure handling

If the app does not open:

- keep the USB contents unchanged
- capture the platform and executable used
- on Windows or Linux, capture any terminal output
- on macOS, capture any visible Terminal, Finder, Gatekeeper, or launch dialog text
- retry on the same machine after ejecting and remounting the USB drive
- if it still fails, rebuild from the latest `main` and replace the USB contents

## 7. Release Pipeline Security

### SHA-256 artifact integrity

The release script (`scripts/release-usb.sh`) generates SHA-256 checksums for all
packaged artifacts in `usb-package/` (excluding `RELEASE_MANIFEST.txt` and
`RELEASE_MANIFEST.txt.sha256` themselves) and writes them to
`RELEASE_MANIFEST.txt.sha256`.

To verify integrity on the deployment machine before handing off:

```bash
cd dist-portable/usb-package
# macOS / systems with shasum (Perl):
shasum -a 256 -c RELEASE_MANIFEST.txt.sha256
# Linux / systems with sha256sum (GNU coreutils):
sha256sum -c RELEASE_MANIFEST.txt.sha256
```

The verification command to use is printed inside `RELEASE_MANIFEST.txt` under
the `--- SHA-256 Artifact Checksums ---` section, so you can always check which
tool was used to generate the manifest on that machine.

Every file must report `OK`. Any `FAILED` line indicates a corrupted or tampered file.
Do not hand off the USB if any checksum fails.

### CVE remediation status (as of 2026-07-28)

| GHSA | Package | Status |
|------|---------|--------|
| GHSA-5xrq-8626-4rwp | vitest UI RCE | Resolved — vitest 4.1.9 |
| GHSA-67mh-4wv8-2f99 | esbuild CORS bypass | Resolved — vite 6.4.3 |
| GHSA-4w7w-66w2-5vf9 | vite path traversal | Resolved — vite 6.x |
| GHSA-ph9p-34f9-6g65 | tmp path traversal | Resolved by pnpm override to tmp 0.2.7 |
| GHSA-gv7w-rqvm-qjhr | esbuild Deno binary | Allowlisted — Node npm path unaffected |
| GHSA-mh99-v99m-4gvg | brace-expansion DoS | Accepted build-tooling-only risk; legacy major lines cannot be upgraded to 5.x without breaking minimatch 3/5 consumers |

### build-tooling monitoring plan

`tmp` is forced to `0.2.7`, and other high-risk build transitive dependencies are forced to patched versions with `pnpm.overrides`.
`brace-expansion` remains an accepted build-tooling-only risk because legacy `minimatch` consumers still require 1.x/2.x APIs, and forcing `5.0.8` globally breaks `minimatch@3`.

Monitor:
- `electron-builder` changelog for upstream dependency bumps that remove local overrides.
- `@electron/asar`, `@electron/universal`, `electron-winstaller`, `filelist`, and legacy `glob`/`rimraf` chains for migration away from `minimatch@3`/`5`.

When a patched version becomes available:
1. Upgrade `electron-builder` in `package.json`.
2. Confirm `pnpm audit` no longer reports accepted build-tooling advisories.
3. Remove obsolete entries from `scripts/audit-allowlist.json`.
4. Run `pnpm run ci` to confirm no regressions.

### Allowlist review cadence

`scripts/audit-allowlist.json` entries carry an `expires` date.
Before each release:

1. Run `pnpm run test:audit-gate` — must exit 0.
2. Review entries expiring within 30 days: check whether an upstream patch is now available.
3. If patched: upgrade the package and remove the allowlist entry.
4. If not patched: update the `expires` date and `reason` to reflect the current evaluation.
