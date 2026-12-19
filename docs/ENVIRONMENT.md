# Environment Variable Registry

This file is the single source of truth for every environment variable referenced in the
codebase. A Vitest consistency test (`src/main/config/env-vars.consistency.test.ts`) asserts
that this registry and the actual source references stay in sync: the test fails when a
variable is referenced in code but undocumented here, or documented here but no longer
referenced anywhere.

Format of entries: `ENV_VAR_NAME` — one line per variable, one per `##` block so the
consistency test can parse names reliably with a simple regex.

---

## User-Configurable

Variables a developer or operator may set in `.env` / `.env.local` to control runtime
behaviour during local development.

### ELECTRON_OPEN_DEVTOOLS

Opens Chromium DevTools automatically when Electron starts. Defaults to `1` (enabled) in the
dev launcher (`scripts/run-electron-dev.mjs`) unless overridden.

- **Type:** boolean flag — truthy values: `1`, `true`
- **Default:** `1` in dev (set by launcher); unset in production
- **Example:** `ELECTRON_OPEN_DEVTOOLS=0`

---

## Internal Runtime

Variables consumed at runtime by the application itself. They are normally set by the build
toolchain, the OS, or integration plumbing — not by end users.

### ELECTRON_RENDERER_URL

URL of the Vite dev-server to load in the renderer during E2E test runs. Only honoured when
`ELECTRON_E2E=1` and the value is a loopback URL (`localhost` / `127.0.0.1` / `::1`).

- **Type:** URL string
- **Default:** unset (production build loads `file://` assets)
- **Example:** `ELECTRON_RENDERER_URL=http://localhost:5173`

### ELECTRON_USER_DATA_PATH

Overrides Electron's `userData` directory. Only honoured when `ELECTRON_E2E=1`, so it cannot
be used to redirect user data in a production build.

- **Type:** absolute path string
- **Default:** unset (Electron resolves the platform default)
- **Example:** `ELECTRON_USER_DATA_PATH=/path/to/isolated-profile`

### VITEST

Set automatically to `"true"` by Vitest when running tests. Used internally to skip
fs-heavy code paths that are not meaningful inside a test runner.

- **Type:** string (`"true"` when set)
- **Set by:** Vitest test runner — do not set manually
- **Example:** *(set automatically)*

### APPIMAGE

Set by the AppImage runtime on Linux to the path of the `.AppImage` file. The main process
uses its parent directory as the USB root for `portable-data`.

- **Type:** absolute path string (or unset on non-AppImage platforms)
- **Set by:** AppImage runtime — do not set manually
- **Example:** *(set automatically)*

---

## Release / Portable

Packaged builds are always portable. They derive `<USB_ROOT>/portable-data` from the directly
opened platform executable; no environment variable activates portable mode.

## E2E-Only

Variables used only when launching an isolated Electron profile for agent-browser checks.
Set them on that launch command, never in production or developer `.env` files.

### ELECTRON_BACKGROUND_SMOKE

Keeps the packaged startup smoke window hidden and prevents its Dock icon from
interrupting the active application on macOS. It does not enable E2E data or
dialog overrides.

- **Type:** boolean flag — truthy values: `1`, `true`
- **Default:** unset
- **Set by:** packaged startup smoke — do not set in `.env`
- **Example:** `ELECTRON_BACKGROUND_SMOKE=1`

### USB_IMPORT_FIXTURE_ROOT

Opt-in path to an existing USB `portable-data/data` directory for the Vitest JSON import
integration test. When unset, that hardware-dependent test is skipped; normal test runs do
not require a mounted USB.

- **Type:** absolute directory path
- **Default:** unset
- **Example:** `USB_IMPORT_FIXTURE_ROOT=/Volumes/Agenda/portable-data/data`

### ELECTRON_E2E

Enables E2E mode inside the Electron main process. When set, the renderer URL and user-data
path overrides are honoured, and file-dialog handlers are intercepted.

- **Type:** boolean flag — truthy values: `1`, `true`
- **Default:** unset
- **Set by:** isolated agent-browser launch command — do not set in `.env`
- **Example:** `ELECTRON_E2E=1`

### E2E_OPEN_DIALOG_PATHS

JSON-encoded array of absolute paths returned by intercepted open-file dialog calls during
E2E tests.

- **Type:** JSON string — e.g. `["/path/to/fixture.csv"]`
- **Default:** unset
- **Set by:** isolated agent-browser launch command — do not set in `.env`
- **Example:** `E2E_OPEN_DIALOG_PATHS=["/path/to/fixture.csv"]`

### E2E_SAVE_DIALOG_PATHS

JSON-encoded array of absolute paths returned by intercepted save-file dialog calls during
E2E tests.

- **Type:** JSON string — e.g. `["/path/to/output.csv"]`
- **Default:** unset
- **Set by:** isolated agent-browser launch command — do not set in `.env`
- **Example:** `E2E_SAVE_DIALOG_PATHS=["/path/to/output.csv"]`

### E2E_MASTER_IMPORT_PATH

Optional path to a combined master JSON file imported into the isolated E2E profile after the
smoke fixtures. The import does not use the active application profile or database.

- **Type:** absolute file path
- **Default:** unset
- **Set by:** isolated agent-browser launch command — do not set in `.env`
- **Example:** `E2E_MASTER_IMPORT_PATH=/path/to/master.json`

### E2E_MASTER_IMPORT_USER_DATA_PATH

Optional Electron user-data directory for the provided-master import scenario. Setting this
replaces contacts and beepers in that profile; use only after making a restorable backup and
with `E2E_ALLOW_PERSISTENT_MASTER_IMPORT=1`.

- **Type:** absolute directory path
- **Default:** unset (uses a disposable temporary profile)
- **Set by:** explicit agent-browser import command — do not set in `.env`
- **Example:** `E2E_MASTER_IMPORT_USER_DATA_PATH=/path/to/app-data`

### E2E_ALLOW_PERSISTENT_MASTER_IMPORT

Explicit opt-in required before the provided-master E2E scenario can write to a persistent
Electron profile. Requires `E2E_MASTER_IMPORT_USER_DATA_PATH` and `E2E_MASTER_IMPORT_PATH`.

- **Type:** boolean flag — only `1` enables persistent import
- **Default:** unset
- **Set by:** explicit agent-browser import command — do not set in `.env`
- **Example:** `E2E_ALLOW_PERSISTENT_MASTER_IMPORT=1`

### SPREADSHEET_PARITY_CAPTURE_DIR

Directory where the Electron spreadsheet importer's test workbooks are copied, so the Tauri
importer can be checked against the same bytes. Read only by `scripts/tauri-spreadsheet-parity`.

- **Type:** absolute directory path
- **Default:** unset (no workbooks are captured)
- **Set by:** the parity capture command — do not set in `.env`
- **Example:** `SPREADSHEET_PARITY_CAPTURE_DIR="$(mktemp -d)"`

### UPDATE_SPREADSHEET_PARITY

Makes the spreadsheet parity run rewrite the golden files under
`src-tauri/tests/fixtures/spreadsheet-parity` instead of comparing against them. Requires
`SPREADSHEET_PARITY_CAPTURE_DIR`.

- **Type:** boolean flag — only `1` enables the update
- **Default:** unset
- **Set by:** the parity capture command — do not set in `.env`
- **Example:** `UPDATE_SPREADSHEET_PARITY=1`
