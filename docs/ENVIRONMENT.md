# Environment Variable Registry

This file lists every environment variable the application reads. The application
(Tauri backend and renderer) has no user-configurable variables: nothing needs to be
set in `.env` / `.env.local`, and no development or build step reads one.

---

## Internal Runtime

### APPIMAGE

Set by the AppImage runtime on Linux to the path of the `.AppImage` file. The Rust backend
(`src-tauri/src/main.rs`) uses its parent directory as the USB root for `portable-data`
so data stays beside the real USB-hosted file, not the temporary mount path.

- **Type:** absolute path string (or unset on non-AppImage platforms)
- **Set by:** AppImage runtime — do not set manually
- **Example:** *(set automatically)*

---

## Portable data root

Packaged builds are always portable. They derive `<USB_ROOT>/portable-data` from the
directly opened platform executable; no environment variable activates portable mode.
Debug builds use the operating system's Tauri application-data location.

## Removed

The Electron-era variables (`ELECTRON_OPEN_DEVTOOLS`, `ELECTRON_RENDERER_URL`,
`ELECTRON_USER_DATA_PATH`, `ELECTRON_BACKGROUND_SMOKE`, `ELECTRON_E2E`,
`E2E_OPEN_DIALOG_PATHS`, `E2E_SAVE_DIALOG_PATHS`, `E2E_MASTER_IMPORT_PATH`,
`E2E_MASTER_IMPORT_USER_DATA_PATH`, `E2E_ALLOW_PERSISTENT_MASTER_IMPORT`,
`USB_IMPORT_FIXTURE_ROOT`, `SPREADSHEET_PARITY_CAPTURE_DIR`,
`UPDATE_SPREADSHEET_PARITY`) were removed with Electron and the e2e and parity-capture
tooling.
