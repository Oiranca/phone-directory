# USB Release Handoff Checklist

Tauri is the only runtime. The Electron USB package and its `pnpm run
release:usb` script were removed on 2026-12-19. The Tauri USB package script is
in progress (PR #573); until it lands there is no scripted USB release, and the
steps below cover the manual Tauri workflow and the checks that still apply.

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

## Electron USB package (removed)

The sections that described `pnpm run release:usb`, `electron-builder`
payloads, `launch.sh`, the agent-browser e2e run and the packaged startup smoke
were removed together with Electron. Automated checks are now `pnpm run ci`
(lint, typecheck, Vitest, audit-gate tests, renderer build) and
`cargo test --manifest-path src-tauri/Cargo.toml`.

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
advisory is not covered by an unexpired allowlist entry. The Tauri package
script is expected to source it and record its status line in the release
manifest:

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

## 3. Copy to the USB drive

Copy the Tauri executable (or the local macOS `.app` bundle) to the USB root.
`portable-data/` is created beside it on first launch; an initialized drive
carries `portable-data/data/contacts.json` and `portable-data/data/beepers.json`
(`settings.json` is optional).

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

The Electron script's SHA-256 checksum manifest (`RELEASE_MANIFEST.txt.sha256`)
was removed with it. Whether the Tauri package script produces one is decided in
PR #573.

### Allowlist review cadence

`scripts/audit-allowlist.json` entries carry an `expires` date.
Before each release:

1. Run `pnpm run test:audit-gate` — must exit 0.
2. Review entries expiring within 30 days: check whether an upstream patch is now available.
3. If patched: upgrade the package and remove the allowlist entry.
4. If not patched: update the `expires` date and `reason` to reflect the current evaluation.
