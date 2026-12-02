# HospiAgenda

Local-first desktop application for managing a hospital contact directory.

The project is designed for administrative staff and prioritizes:

- fast search
- clear record detail
- offline operation
- simple JSON-based persistence
- safe handling of sensitive phone numbers

## Current Status

The repository currently includes:

- project planning and current scope documents
- migration tooling from `.ods` to normalized CSV and `contacts.json`
- React renderer with Electron and Tauri desktop shells during migration
- shared types and Zod schemas
- example dataset and example settings
- initial renderer pages and Electron filesystem bootstrap

## Tauri Status

Run the Tauri application in development:

```bash
pnpm tauri:dev
```

Build its current raw executable:

```bash
pnpm tauri:build:raw
```

This does not create a distributable Tauri package. Tauri bundling is disabled,
and `pnpm run release:usb` still builds the Electron USB package. Do not use
that command as evidence that a Tauri USB release works.

The `pnpm tauri:build:raw` executable stores default managed data in
`portable-data/` beside that executable:

```txt
portable-data/
  data/contacts.json
  data/settings.json
  data/beepers.json
  data/audit-log.json
  backups/
```

The current Tauri UI can create contacts-only backups, but it cannot restore
them yet. Copy the whole directory before deployment or major data changes for
a full recovery copy of contacts, settings, buscas, and audit data.

Tauri USB launch, persistence, and recovery have not yet been verified on
Windows hardware. See [USB_RELEASE_HANDOFF_CHECKLIST.md](./docs/USB_RELEASE_HANDOFF_CHECKLIST.md).
Debug builds use the operating system's Tauri application-data location, not
`portable-data/`. A bundled Tauri package can use a different layout; #553
must verify its data root before release.

## Documentation

Planning and migration reference files:

- [CLAUDE.md — Current Handoff](./CLAUDE.md#current-handoff) (MANT-17: replaces the removed `docs/HANDOFF.md` / `docs/REMAINING_WORK_PLAN.md` — this is where current branch/scope status now lives)
- [CSV_IMPORT_TEMPLATE.md](./docs/CSV_IMPORT_TEMPLATE.md)
- [ODS_TO_CSV_MAPPING.md](./docs/ODS_TO_CSV_MAPPING.md)
- [USB_RELEASE_HANDOFF_CHECKLIST.md](./docs/USB_RELEASE_HANDOFF_CHECKLIST.md)
- [KEYBOARD_SHORTCUTS.md](./docs/KEYBOARD_SHORTCUTS.md)
- [IPC_CONTRACT.md](./docs/IPC_CONTRACT.md)
- [scripts/README.md](./scripts/README.md)

## Tech Stack

- React
- TypeScript
- Vite
- Electron
- Tauri
- Tailwind CSS
- Zustand
- Zod
- Vitest
- agent-browser (Electron E2E checks)

## Project Structure

```txt
data/                    Example JSON fixtures tracked in the repository
scripts/                 ODS extraction, normalization, validation, and conversion tooling
src/main/                Electron main process
src/preload/             Electron preload bridge
src/renderer/            React application
src-tauri/               Tauri Rust application
src/shared/              Shared types, schemas, constants, and fixtures
tmp/                     Ignored local migration outputs
```

## Getting Started

Install Node 24.16.0 (also recorded in `.nvmrc`), then enable Corepack and
install dependencies with the pinned pnpm 11.28.2:

```bash
corepack enable
pnpm install --frozen-lockfile
```

Start the development environment:

```bash
pnpm dev
```

Optional local development environment file:

```bash
cp .env.example .env.local
```

Available development variables:

- `ELECTRON_OPEN_DEVTOOLS=1` opens Electron DevTools automatically in development.
- Packaged builds automatically store Electron `userData` in `<USB_ROOT>/portable-data` when the platform executable is opened directly.
- Linux AppImage portable runs also honor `APPIMAGE` so data stays beside the real USB-hosted `.AppImage`, not the temporary mount path.
- Legacy portable installs without `managedPaths` metadata auto-rebase only when the old paths match the canonical `win` / `linux` / `mac` portable layout (`data/contacts.json` plus `backups`).
- Electron `40.x` requires packaged macOS builds to enforce a macOS 12+ minimum; set Electron Builder `mac.minimumSystemVersion` to `12.0.0` so unsupported older macOS versions cannot install or launch the app.

Run the test suite:

```bash
pnpm test
```

After `pnpm install --frozen-lockfile`, run the Electron E2E checks:

```bash
pnpm run test:e2e
```

The E2E runner uses temporary profiles to check eight viewport sizes, CSV and
ODS import, conflict handling, contact persistence, backup restore, phone
privacy, and 5,000-record search and import performance. It stops at the first
failure within a group, then runs the other groups and reports every group
that failed.

Run the local pre-commit CI gate:

```bash
pnpm run ci
```

Equivalent shell helper:

```bash
bash scripts/ci-local.sh
```

Build a copy-ready USB release package:

```bash
pnpm run release:usb
```

The staged package is written to `dist-portable/usb-package/`. See
[USB_RELEASE_HANDOFF_CHECKLIST.md](./docs/USB_RELEASE_HANDOFF_CHECKLIST.md) for the
release and operator handoff checklist.

## Automatic Commit Gate

This repository is configured to run a local CI gate automatically on `git commit`.

The pre-commit hook runs:

- `pnpm typecheck`
- `pnpm test`
- `pnpm run build`

If the gate fails:

- the commit is blocked
- a failure report is written under `tmp/ci/`
- no automatic fix is applied by the hook

After fixing the reported failures locally, re-stage what you want and run `git commit` again.

Temporary bypass for an exceptional case:

```bash
SKIP_PRECOMMIT_CI=1 git commit
```

Build renderer and Electron sources:

```bash
pnpm run build
```

## Application Language Policy

- Code comments, identifiers, scripts, and documentation must be in English.
- User-facing application text is currently in Spanish.

## Example Data

Repository-safe example files:

- [data/contacts.example.json](./data/contacts.example.json)
- [data/settings.example.json](./data/settings.example.json)

Actual local data generated during migration stays outside versioned files.

## Migration Workflow

1. Extract selected sheets from the source `.ods`
2. Normalize working CSVs into the current CSV template
3. Validate the normalized CSV
4. Convert the validated CSV into `contacts.json`

Supporting scripts:

- [scripts/extract_ods_to_csv.py](./scripts/extract_ods_to_csv.py)
- [scripts/normalize_working_csvs.py](./scripts/normalize_working_csvs.py)
- [scripts/validate_normalized_csv.py](./scripts/validate_normalized_csv.py)
- [scripts/convert_csv_to_contacts_json.py](./scripts/convert_csv_to_contacts_json.py)

## Next Implementation Focus

The current highest-priority track is security hardening:

- `OIR-35`: spreadsheet import dependency hardening
- `OIR-36` through `OIR-42`: remaining security remediation queue
