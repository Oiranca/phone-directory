# IPC Contract (renderer ↔ Tauri commands ↔ shared)

A one-page map of how the renderer talks to the Rust backend. Not exhaustive —
see the source files listed under each box for the full surface.

## Diagram

```
┌─────────────────────────────┐        ┌──────────────────────────────┐
│  src/renderer/**             │        │  src-tauri/src/main.rs        │
│  (React pages/components)    │        │  #[tauri::command] functions  │
│                               │        │  registered in                │
│  calls                       │        │  generate_handler![...]       │
│  window.hospitalDirectory.*  │        │                                │
│  e.g.                        │        │  — validate input, call the   │
│  createRecord(record)        │        │    Rust modules (contacts,    │
│  listBeepers()               │        │    beepers, backups, imports),│
│  onAutoBackupFailure(cb)     │        │    return serialized results  │
└──────────────┬────────────────┘        └───────────────┬──────────────┘
               │                                          │ invoke / emit
               ▼                                          ▲
┌─────────────────────────────────────────────────────────┴──────────────┐
│  src/renderer/services/tauri-api.ts                                      │
│                                                                          │
│  - TAURI_COMMANDS maps every HospitalDirectoryApi method to a Rust       │
│    command name; `satisfies Record<InvokeMethod, string>` makes a        │
│    missing method a compile-time error                                   │
│  - createTauriHospitalDirectoryApi() builds the api object: one method   │
│    per command, each calling invoke(command, args)                       │
│  - src/renderer/main.tsx assigns it to window.hospitalDirectory when     │
│    running inside Tauri (isTauri())                                      │
└───────────────────────────────────────────────────────────────────────┘

┌───────────────────────────────────────────────────────────────────────┐
│  src/shared/ipc/api.ts                                                  │
│                                                                          │
│  HospitalDirectoryApi interface: the method signatures (params/return   │
│  types) both the Tauri transport and the renderer call sites are        │
│  typed against. Payload types come from src/shared/types and            │
│  src/shared/schemas (Zod schemas).                                      │
└───────────────────────────────────────────────────────────────────────┘
```

## Request/response flow (example: creating a contact)

1. `src/renderer/hooks/useContactForm.ts` calls
   `window.hospitalDirectory.createRecord(record)`.
2. That is `createRecord` in `src/renderer/services/tauri-api.ts`, which calls
   `invoke("create_record", { record })`.
3. `create_record` in `src-tauri/src/main.rs` is listed in
   `generate_handler![...]`. It validates the payload, persists it through the
   Rust contacts module, and returns the result.
4. The Promise resolves back to the original renderer call site. A rejection
   arrives as a plain string.

## Push (backend → renderer) events

`onAutoBackupFailure(callback)` subscribes to the `auto_backup_failure` event
that the backend emits when an automatic backup fails. `tauri-api.ts` registers
the listener first, then calls the `start_auto_backup` command, and returns an
unsubscribe function.

## Commands outside `window.hospitalDirectory`

The directory-update commands (`check_directory_update`,
`preview_directory_update`, `confirm_directory_update` and the rest) are called
directly with `invoke` from `src/renderer/services/directory-update-api.ts`;
they are not part of `HospitalDirectoryApi`.

## Where the command/method surface is enforced

- `src/renderer/services/tauri-api.ts` — `TAURI_COMMANDS ... satisfies
  Record<InvokeMethod, string>` makes a new API method without a command a
  compile error.
- `src/renderer/services/tauri-api.test.ts` — argument shapes and event
  subscription behaviour.
- `src/shared/ipc/api.contract.test.ts` — every `TAURI_COMMANDS` entry is
  registered in the `generate_handler!` list of `src-tauri/src/main.rs`, no two
  methods share a command, and `HospitalDirectoryApi`'s shape is pinned.
