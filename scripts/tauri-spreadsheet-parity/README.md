# Spreadsheet import parity fixtures

Golden files that hold the Tauri spreadsheet importer
(`src-tauri/src/spreadsheet_import`) to the output of the Electron one
(`src/main/services/spreadsheet-*.ts`).

Fixtures live in `src-tauri/tests/fixtures/spreadsheet-parity`:

| Directory | Content |
|---|---|
| `electron/` | Every workbook the Electron spreadsheet test suites build, byte for byte |
| `variants/` | The same workbooks re-saved as ODS and XLS |
| `cells/` | Workbooks with typed cells (numbers, booleans, offsets), from `authored-cases.ts` |
| `handmade/` | Raw-XML workbooks with LibreOffice and Excel constructs SheetJS never writes |
| `helpers.golden.json` | Input/output tables of the pure text helpers and the General number format |

Each workbook has a `<file>.golden.json` with the Electron parser's result or
error. Both sides check the same goldens:

```bash
pnpm exec vitest run scripts/tauri-spreadsheet-parity   # Electron parser
cd src-tauri && cargo test spreadsheet_import          # Tauri parser
```

## Refreshing

Run both commands; the first captures the workbooks the Electron suites build,
the second rewrites every fixture and golden from the Electron parser.

```bash
export SPREADSHEET_PARITY_CAPTURE_DIR="$(mktemp -d)"
pnpm exec vitest run -c scripts/tauri-spreadsheet-parity/vitest.capture.config.ts
UPDATE_SPREADSHEET_PARITY=1 pnpm exec vitest run scripts/tauri-spreadsheet-parity
```

Then update the fixture counts asserted in `src-tauri/src/spreadsheet_import/parity_tests.rs`.

Hand-built ZIP archives that the Electron suites only ever pass to a mocked
SheetJS are left out: the real SheetJS does not return on them. Their cases are
covered by the unit tests in `zip_preflight.rs`.

All fixture data is synthetic.
