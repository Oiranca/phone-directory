# build-resources

Static icon assets for the Tauri application.

`src-tauri/tauri.conf.json` lists `icon.png` and `icon.ico` under `bundle.icon`.

| File        | Platform | Used by                                  |
|-------------|----------|------------------------------------------|
| `icon.ico`  | Windows  | `bundle.icon` in `src-tauri/tauri.conf.json` |
| `icon.png`  | Linux    | `bundle.icon` in `src-tauri/tauri.conf.json` |
| `icon.icns` | macOS    | not referenced; kept for a future macOS bundle |

The macOS entitlement files that electron-builder consumed were removed with
Electron.
