# Spreadsheet import parity fixtures

Frozen reference outputs that hold the Tauri spreadsheet importer
(`src-tauri/src/spreadsheet_import`) to the behaviour of the Electron importer
it replaced.

The Electron app (`src/main/services/spreadsheet-*.ts`) has been removed. The
goldens were captured from its parsers and are not regenerated: the last commit
that still contained them is `b841c34` (the tip of `main` before the removal;
`git show b841c34:src/main/services/spreadsheet-import.service.ts`).

Fixtures live in `src-tauri/tests/fixtures/spreadsheet-parity`. Do not rename
the directories: `parity_tests.rs` asserts their names and counts. Edit a
golden only deliberately and record it here.

| Directory | Content |
|---|---|
| `electron/` | Every workbook the Electron spreadsheet test suites built, byte for byte (103 files) |
| `variants/` | The same workbooks re-saved as ODS and XLS |
| `cells/` | Workbooks with typed cells (numbers, booleans, offsets) |
| `handmade/` | Raw-XML workbooks with LibreOffice and Excel constructs SheetJS never writes |
| `helpers.golden.json` | Input/output tables of the pure text helpers and the General number format |

Each workbook has a `<file>.golden.json` with the Electron parser's result or
error. The Rust tests replay every workbook through the Tauri parser and compare
it with its golden:

```bash
cargo test --manifest-path src-tauri/Cargo.toml spreadsheet_import
```

The preview goldens under `cells/` and `handmade/` were later edited by hand to
drop the legacy phone flags (#577), so they no longer match the Electron parser
byte for byte there.

A deliberate difference from the Electron output is listed by file name in
`parity_tests.rs`; any other mismatch fails the test.

Hand-built ZIP archives that the Electron suites only ever passed to a mocked
SheetJS are left out: the real SheetJS does not return on them. Their cases are
covered by the unit tests in `zip_preflight.rs`.

All fixture data is synthetic.
