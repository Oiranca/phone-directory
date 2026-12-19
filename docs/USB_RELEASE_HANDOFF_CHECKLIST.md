# USB Release Handoff Checklist

This checklist covers the Tauri USB release. `pnpm run release:usb:tauri -- win`
builds the Windows package (see below). Automated checks are `pnpm run ci` and
`cargo test --manifest-path src-tauri/Cargo.toml`; the script runs both.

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
cargo install cargo-audit --locked
```

The script checks them first and prints what is missing. It then runs:
typecheck; the npm dependency audit gate (`scripts/lib/audit-gate.sh`, with the
documented `SKIP_AUDIT` bypass); the Rust audit gate (`cargo audit` on
`src-tauri/Cargo.lock`); `pnpm test` and `cargo test`; then
`pnpm tauri build --no-bundle --target x86_64-pc-windows-gnu`. The build must
go through the Tauri CLI: a plain `cargo build --release` omits the
`custom-protocol` feature and the executable would load the dev server URL.
The script checks that the executable embeds the frontend entry script.

`--data-dir` takes the app-managed directory (`contacts.json` and
`beepers.json` required, `settings.json` only with both `managedPaths` flags
true).

Output in `dist-portable/usb-package/`:

```txt
HospiAgenda.exe              Tauri executable, frontend embedded
WebView2Loader.dll           required beside the exe (loaded at startup)
README.txt                   Spanish operator instructions
RELEASE_MANIFEST.txt         versions, commit, audit results, signing status
RELEASE_MANIFEST.txt.sha256  SHA-256 of the program files (not portable-data)
portable-data/               empty, or data/{contacts,beepers,settings}.json
```

A release executable resolves its data to `portable-data/` beside the exe (a
release build counts as packaged; debug builds use the OS app-data location).

### Known drift: executable version

The executable's embedded version comes from `src-tauri/tauri.conf.json`. The
manifest prints it as `Executable version:` next to the package `Version:` and
adds a note when they differ.

### Not verified (no Windows machine at build time)

Run this on a Windows 10/11 machine before handing the USB over, and report
the result in #553/#554:

- [ ] `HospiAgenda.exe` launches by double-click from the USB (not only from
      the local disk), with `WebView2Loader.dll` beside it.
- [ ] Launch on a machine without Edge WebView2 Runtime (offline: Standalone
      installer; whether Evergreen works offline is hospital policy, #553):
      note what the user sees.
- [ ] Windows SmartScreen / Defender behavior for the unsigned exe from a USB.
- [ ] Data is written to `portable-data\data\` on the USB (create a contact,
      close, reopen, confirm the file changed on the stick).
- [ ] The initial data from `--data-dir` shows up on first launch.
- [ ] The PowerShell hash loop in the package `README.txt` prints OK for every
      file.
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

## 1. Pre-release checks

- Confirm the release branch is merged to `main`.
- Confirm the local working tree is clean.
- Pull the latest `main`.
- Use Node 24.16.0 and pnpm 11.28.2 (`corepack enable`), then install
  dependencies with the locked package manager:

```bash
pnpm install --frozen-lockfile
```

- Run `pnpm run ci` and `cargo test --manifest-path src-tauri/Cargo.toml`.

## 2. Dependency audit gate

`scripts/lib/audit-gate.sh` (`pnpm audit --json` filtered against
`scripts/audit-allowlist.json`) exits non-zero when a high- or critical-severity
advisory is not covered by an unexpired allowlist entry. `release-usb-tauri.sh`
sources it and records its status line in the release manifest. It covers npm
dependencies only; Rust crates have their own gate (below).

```
Dependency audit: PASSED (allowlist N entries)
Dependency audit: BYPASSED — reason: <reason>
```

If the gate reports a `NON-ALLOWLISTED` advisory:

1. Review the advisory: `pnpm audit` (human-readable output).
2. Either resolve it (update the dependency) or add an entry to
   `scripts/audit-allowlist.json` with a GHSA id, package, severity, reason,
   and an expiry date.
3. Do not use `SKIP_AUDIT=1` unless the advisory is confirmed accepted and a
   reason is recorded.

### Rust crates

`scripts/lib/cargo-audit-gate.sh` runs `cargo audit` on `src-tauri/Cargo.lock`.
Only vulnerabilities fail the release, unless listed in
`scripts/cargo-audit-allowlist.json` (`id`, `package`, `reason`, `expires`).
Unmaintained, unsound and yanked warnings are listed in the manifest and do not
fail. The manifest records `Rust crates (Cargo.lock): PASSED (...)` or
`BYPASSED — reason: ...` (`SKIP_CARGO_AUDIT=1` with `SKIP_CARGO_AUDIT_REASON`,
independent of `SKIP_AUDIT`).

## 3. Copy to the USB drive

Copy the whole contents of `dist-portable/usb-package/` (or the local macOS
`.app` bundle) to the USB root.
`portable-data/` is created beside it on first launch; an initialized drive
carries `portable-data/data/contacts.json` and `portable-data/data/beepers.json`
(`settings.json` is optional).

When updating a stick that is already in use, copy over the program files only
(`HospiAgenda.exe`, `WebView2Loader.dll`, `README.txt`, the manifest and its
checksum file). **Never overwrite or replace `portable-data/`**: it holds the
real data, and the package's copy is only the initial seed.

## 4. Smoke test from USB

Open the application directly from the USB drive and confirm:

- the app opens without errors
- `portable-data/` is created at the USB root
- initialized contacts and buscas are visible when data was included
- a new or existing contact can be viewed
- settings show usable data and backup paths
- closing and reopening preserves the same data

Windows USB launch and offline WebView2 behavior still need target-machine
verification (#553).

## 5. Operator handoff

Tell the operator:

- open the application directly from the USB drive
- keep `portable-data/` with the USB drive
- back up `portable-data/` before major imports or cleanup work

## 6. Failure handling

If the app does not open:

- keep the USB contents unchanged
- capture the platform and executable used
- on Windows or Linux, capture any terminal output
- on macOS, capture any visible Terminal, Finder, Gatekeeper, or launch dialog text
- retry on the same machine after ejecting and remounting the USB drive
- if it still fails, rebuild from the latest `main` and replace the USB contents

## 7. Release Pipeline Security

### Artifact integrity

`release-usb-tauri.sh` writes `RELEASE_MANIFEST.txt.sha256`: SHA-256 of the
program files, excluding `RELEASE_MANIFEST.txt`, the checksum file and
`portable-data/` (it holds user data that changes on first use). Verify on
macOS/Linux with `shasum -a 256 -c RELEASE_MANIFEST.txt.sha256` inside the
package; on Windows use the PowerShell loop in the package `README.txt`.

### Allowlist review cadence

`scripts/audit-allowlist.json` entries carry an `expires` date.
Before each release:

1. Run `pnpm run test:audit-gate` — must exit 0.
2. Review entries expiring within 30 days: check whether an upstream patch is now available.
3. If patched: upgrade the package and remove the allowlist entry.
4. If not patched: update the `expires` date and `reason` to reflect the current evaluation.
