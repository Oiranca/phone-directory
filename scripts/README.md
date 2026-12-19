# Migration Scripts

## Dependency audit gate (`lib/audit-gate.sh`)

`scripts/lib/audit-gate.sh` is a sourceable library; `run_audit_gate` sets
`AUDIT_STATUS_LINE` for the caller to record. Its tests run in `pnpm run ci`
(`pnpm run test:audit-gate`); `scripts/release-usb-tauri.sh` sources it. The
gate:

1. Runs `pnpm audit --json` to collect the current advisory list.
2. Filters out every advisory whose GHSA ID appears in `scripts/audit-allowlist.json` (explicitly accepted risks).
3. **Fails** if any high-severity or critical advisory is _not_ in the allowlist.
4. Sets the status line to either `Dependency audit: PASSED (allowlist N entries)` or `Dependency audit: BYPASSED — reason: <reason>`.

If the gate fails because of a non-advisory error (network outage, registry unreachable) the message reads:

```
[audit-gate] ✗ Dependency audit failed to complete (non-advisory error — check network/registry).
```

This is distinct from an advisory failure message, which lists `NON-ALLOWLISTED` advisories by package and GHSA ID.

### Advisory allowlist

`scripts/audit-allowlist.json` is the machine-readable source of truth for accepted risks. Each entry requires the following fields:

| Field | Type | Description |
|---|---|---|
| `id` | string | GHSA advisory ID (non-empty) |
| `package` | string | Affected package name |
| `severity` | string | Advisory severity (`high` or `critical`) |
| `reason` | string | Rationale for acceptance (deployment context, unreachable code path, etc.) |
| `expires` | string | Expiry date in `YYYY-MM-DD` format — the gate rejects entries past this date |
| `reviewDate` | string | When the entry was last reviewed (informational) |

The accepted **identity** of an entry is the composite of its GHSA `id` **and** `package`. A single GHSA advisory that affects more than one package (e.g. `GHSA-2j2x-hqr9-3h42` covering both `react-router` and `react-router-dom`) is therefore represented as one allowlist entry per package, all sharing the same `id`. A live advisory is suppressed only when its GHSA id, package name, and normalized severity all match an accepted identity.

The gate validates all required fields and rejects the run (exit 3) if any entry is malformed, contains a duplicate **identity** (the same GHSA `id` **and** the same `package`), or is **expired** (current date > `expires`). An expired entry requires the advisory to be re-reviewed and the `expires` date updated — or the advisory resolved — before a release can proceed.

Adding an entry with a realistic `expires` date (typically 3–6 months from review) is the correct way to accept a known advisory rather than using `SKIP_AUDIT=1`.

See `SECURITY.md → Accepted Risks` for a human-readable summary of each accepted advisory.

### Bypassing the gate

`SKIP_AUDIT=1` skips the audit entirely. A non-empty `SKIP_AUDIT_REASON` is **required** — without it the release aborts:

```bash
SKIP_AUDIT=1 SKIP_AUDIT_REASON="Emergency exception documented in SECURITY.md" \
  <command that calls run_audit_gate>
```

The bypass reason is recorded in the gate status line (`Dependency audit: BYPASSED — reason: <reason>`) that the calling release script writes to its manifest, so every produced artifact is traceable. The value must be exactly `"1"` — other values (`true`, `yes`, `2`, or empty) are ignored and the gate runs normally.

Do not use `SKIP_AUDIT=1` to suppress uninvestigated advisories. Use the allowlist instead.

### Running the gate tests

The gate logic is tested in isolation using a stubbed `pnpm` executable (no real network calls):

```bash
bash scripts/audit-gate.test.sh
# or via pnpm script:
pnpm run test:audit-gate
```

Tests cover: clean pass, non-allowlisted advisory failure, allowlisted-only pass, infra/network error, bypass with and without reason, strict `SKIP_AUDIT=1` matching, and the production-path call with no test-only sentinels. `pnpm run test:audit-gate:smoke` runs the curated fast subset used by the pre-commit hook.


## `tauri-spreadsheet-parity/`

Frozen goldens for the Tauri spreadsheet importer, captured from the removed Electron parsers. See [tauri-spreadsheet-parity/README.md](./tauri-spreadsheet-parity/README.md).

## `extract_ods_to_csv.py`

This script extracts selected sheets from the hospital `.ods` workbook into CSV working files.

It is intended for migration work before importing into the application.

### Features

- list workbook sheets
- export one or more sheets to CSV
- export the recommended `first-mvp` sheet group
- remove empty rows by default
- remove index rows such as `ÍNDICE AGENDA` by default

### Usage

List sheets:

```bash
python3 scripts/extract_ods_to_csv.py "/path/to/file.ods" --list
```

Export selected sheets:

```bash
python3 scripts/extract_ods_to_csv.py "/path/to/file.ods" \
  --sheet "Urgencias" \
  --sheet "Rayos" \
  --outdir tmp/ods-export
```

Export the recommended `first-mvp` group:

```bash
python3 scripts/extract_ods_to_csv.py "/path/to/file.ods" \
  --group first-mvp \
  --outdir tmp/ods-export
```

Keep empty rows or visual index rows when needed:

```bash
python3 scripts/extract_ods_to_csv.py "/path/to/file.ods" \
  --sheet "Urgencias" \
  --keep-empty \
  --keep-index-rows
```

### Notes

- Output CSV files are working files, not the final normalized import template.
- The next step after extraction is normalization into the project CSV import template.
- See [../docs/ODS_TO_CSV_MAPPING.md](../docs/ODS_TO_CSV_MAPPING.md) for mapping rules.

## `normalize_working_csvs.py`

This script converts the extracted working CSV files into the project import template.

### Usage

```bash
python3 scripts/normalize_working_csvs.py \
  --indir tmp/ods-export \
  --out tmp/normalized/contacts-import-ready.csv
```

### Current Scope

- supports the recommended `first-mvp` sheet group
- applies heuristic type, area, and department mapping
- detects some privacy markers from notes
- emits a CSV aligned with the project import template

### Important Limitation

This is a first-pass normalizer. The generated CSV should still be reviewed before import, especially for:

- room and control classification
- sensitive number flags
- person vs service detection
- external center naming

## `validate_normalized_csv.py`

This script validates a normalized CSV against the current CSV contract and emits a human-readable summary.

### Usage

```bash
python3 scripts/validate_normalized_csv.py \
  tmp/normalized/contacts-import-ready.csv \
  --report tmp/normalized/contacts-import-ready.report.json
```

### What It Checks

- required headers
- required row fields
- allowed type, area, and status values
- boolean field consistency
- missing contact or location
- duplicate `externalId`
- multiple primary phones or emails
- likely workbook noise still present in text fields
- duplicate tags or aliases

## `convert_csv_to_contacts_json.py`

This script converts a validated normalized CSV into the project `contacts.json` dataset.

### Usage

```bash
python3 scripts/convert_csv_to_contacts_json.py \
  tmp/normalized/contacts-import-ready.csv \
  --out tmp/json/contacts.json \
  --editor-name "Samuel"
```

### Output

The generated JSON follows the project dataset shape:

- dataset version
- export timestamp
- catalogs
- normalized records
- structured phones and emails
- aliases and tags arrays
- basic audit metadata

## Tauri USB package (`release-usb-tauri.sh`)

`pnpm run release:usb:tauri -- win [--data-dir <dir>]` builds the Windows USB
package into `dist-portable/usb-package/`. It runs the npm gate above, then the
Rust gate (`lib/cargo-audit-gate.sh`, `lib/cargo-audit-core.mjs`): `cargo audit`
on `src-tauri/Cargo.lock`, failing only on vulnerabilities that are not in
`scripts/cargo-audit-allowlist.json` (`id`, `package`, `reason`, `expires`;
expired entries abort). Unmaintained, unsound and yanked warnings are listed in
the manifest. Bypass: `SKIP_CARGO_AUDIT=1 SKIP_CARGO_AUDIT_REASON="<why>"`,
independent of `SKIP_AUDIT`. `--data-dir` is validated by
`lib/validate-initial-data.mjs`. Tests: `pnpm run test:usb-script`.
