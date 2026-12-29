# Changelog

## [0.20.1] - 2026-12-29

### Fixed

- Rows of one file that join by phone, email or external id now report the fields the later row loses, and a repeated external id shows the conflict reason "Repetido en el archivo (mismo código)".
- The import preview and the merge use the same keys when a department is unified.
- The source of a card merged in bulk no longer mixes a sheet with the row of another sheet.
- Departments are written in canonical title case: shouted text is rewritten, while acronyms, roman numerals, connectors and block letters are kept. A stored department gains the accents of the writing the file brings and never loses them; the title-casing itself never adds or removes accents. Stored cards are unified without a migration of existing data.
- Read-only commands (previews, the duplicate scan, export, the update check) no longer rewrite settings.json.
- Error toasts show the known Spanish reasons from the backend, composed with the failure sentence; any other backend text falls back to the generic Spanish message. Deleting a busca shows its reason too. Retry is offered only when it can succeed.
- The CSV preview closes when its confirmation fails, because the confirmation can no longer be repeated.
- When a busca of an imported file has no holder, the error now appears under the "Asignado a / Titular" field instead of at the top of the form.
- An import that was applied but could not be fully recorded now shows a warning, not an error, and says to close and reopen the app to see the result.
- User-facing messages from the Rust side were reworded: each gives its cause and one next step, without technical jargon or raw error kinds.

### Security

- Dev tooling updated (eslint 10.17, typescript-eslint 8.78, rimraf 6.1.6), so the build no longer pulls vulnerable minimatch, glob and semver. The 6 moderate npm advisories are cleared and `pnpm audit` is clean.
- zbus updated to 5.19.1 (RUSTSEC-2026-0724). The crate is only in the lockfile and is not compiled on any target.

### Changed

- Rust lockfile: field-offset 0.3.8 (the previous version was yanked) and chrono 0.4.46.

## [0.20.0] - 2026-12-24

### Added

- A bulk action on the Duplicados page merges stored contacts that share name, service and department. It shows a preview with the counts and the data that differs, takes a backup first, checks that the data did not change since the preview, and writes nothing when there is nothing to merge.

### Changed

- Contacts with the same name, service and department are now the same contact on import even when their phone sets differ: the phones are combined, and differing placement or other filled fields show as conflicts that default to Combinar.
- An empty department only matches an empty one. Contacts without a service or phones, and the placeholder name, never join by name.
- Rows of one file that join by name and service now report differing placement as a conflict.
- A card is also matched through the id of a contact that was merged into it earlier.
- Overwrite keeps the ids of the replaced contact, so a later import cannot recreate it.
- A file row with the same name and phones as a contact that was merged into another, but a different service, is treated as a new contact.
- The service links of the Agenda left rail are brighter and slightly larger.

## [0.19.0] - 2026-12-24

### Changed

- Importing an agenda spreadsheet now updates without deleting: matching contacts are combined (gaps filled, stored values kept), new ones are added, and buscas are updated or added while absent ones are kept.
- Conflicts default to Combinar, and each conflict card names the fields that differ.
- A contact's stored buscas are kept and the file's missing ones are added.
- The department names written for newly imported records keep accents and upper-case acronyms; spellings already stored are kept by Combinar.

### Fixed

- Contacts whose names differ only in upper/lower case, accents or spacing are matched as the same contact instead of being duplicated, and re-importing the same file no longer creates duplicates.
- The backups list no longer fails or rewrites settings on a moved USB, shows the technical reason when it fails, and lists a missing backups folder as empty.
- The service modal keeps a fixed size while searching, scrolls on short windows and returns to the top on a new search.
- The 22 service filters of the Agenda list only contacts of the matching sheet; contacts without a department match by exact service name.
- Errors shown to the user are in Spanish.
- Importing a file that changes nothing no longer creates a backup or rewrites the data, so repeated imports cannot push out the backup taken before the last real change.
- Update parse5 so the dependency audit gate reports no high advisories.

## [0.18.0] - 2026-12-19

### Added

- Build the Windows USB package of the Tauri app from macOS (`pnpm run release:usb:tauri -- win`): `HospiAgenda.exe` with `WebView2Loader.dll`, a `portable-data` folder with optional validated initial data, a Spanish README, a release manifest and SHA-256 checksums of the program files (never of `portable-data`).
- Gate the package on the npm dependency audit and on `cargo audit` of `Cargo.lock` (allowlist with expiry, recorded bypass), verify the executable embeds the frontend, and record the package and executable versions, the source commit and branch in the manifest.

## [0.17.0] - 2026-12-19

### Security

- Update the Rust dependencies flagged by `cargo audit`: `serde_json` 1.0.157, `url` 2.5.9, `cookie` 0.18.4, and the yanked `serde` family and `pin-project-lite`, so the Rust audit reports no vulnerabilities and no yanked crates.

## [0.16.0] - 2026-12-19

### Removed

- Remove Electron completely: the main and preload processes, electron-builder packaging and its USB script, the headless Electron end-to-end suite and its visual baseline, the Electron-only dependencies (`electron`, `electron-builder`, `agent-browser`, `concurrently`, `wait-on`, `follow-redirects`, `joi`, `papaparse`, `xlsx`) and the overrides that only served them. Tauri is the only runtime.

### Changed

- Point the Tauri before-build command at the existing renderer build script and test that every script it calls exists.
- Rewrite the dependency audit gate tests to exercise the gate directly instead of through the Electron USB script.
- Describe Tauri as the only runtime in the README, SECURITY.md, docs and project instructions.

## [0.15.0] - 2026-12-19

### Changed

- Show each phone number and extension once per card and panel, without the "Corto:" or "Número corto:" labels; extensions that are not numbers are still shown.
- Remove the hidden-phone behaviour everywhere: no "Ver teléfono en detalle", no "Confidencial" or "No facilitar a pacientes" badges or form controls, and imports no longer set those flags. Existing stored data that still carries them keeps loading and is never written back.
- Keep the Tauri app version (Cargo.toml, tauri.conf.json) equal to the package version.

## [0.14.0] - 2026-12-19

### Added

- Show the 22 agenda services as a list in a left rail on the Agenda page; each opens a read-only modal with that service's contacts, a small search and pagination. The modal shows every phone number.
- Move the main navigation to the header: Agenda and Buscas, three dropdowns (Otros centros, Centros de salud, Salud mental), and the actions Nuevo registro, Gestión Buscas and Configuración on the right; the current page is marked with an underline and spacing adapts to the window width.

### Changed

- Show the last update in the header as "Actualizado <date>".
- Keep contacts of zones with their own section (Juan Carlos I, Polivalente, Salud mental) out of the Agenda.
- Place error toasts below the header and keep focused controls clear of the sticky header.

## [0.13.1] - 2026-12-19

### Security

- Update `vite`, `vitest` and `react-router`, and pin patched versions of `tar`, `ws`, `cross-spawn` and `fast-uri`, so the release dependency audit reports no high or critical advisories.

## [0.13.0] - 2026-12-19

### Added

- Focus the search field when a page with a search opens, and add the Ctrl/Cmd+K shortcut to return to it.
- Show the import as three visible steps with four review counts (new, updates, unchanged, rejected) and a backup closing notice that goes away on its own.
- Keep a fixed notice in Settings, and a mark on the Configuración menu entry, while the automatic backup is failing.

### Changed

- Name the main screen "Agenda" everywhere it is shown.
- Use the destructive style and a consistent button order in every dialog; "Salir sin guardar" is now destructive.
- Name search fields after the view they search, for screen readers.

## [0.12.1] - 2026-12-19

### Fixed

- Grant the Tauri main window only the event listen permissions it needs; before this, the automatic backup scheduler never started and a false "automatic backup failed" notice appeared on every launch.
- Show a Spanish message with a next step when an automatic backup fails, without technical text.
- Align the local clinics filter with the search input, rename it to "Consultorio local" and remove the redundant "C.L." note.
- Close modal dialogs when clicking outside them, except while an operation is running or when closing would discard edits.
- Remove the "Sin buscas asignados." line from teams without members.

## [0.12.0] - 2026-12-19

### Added

- Import ODS, XLS and XLSX spreadsheets, and spreadsheet-style CSV files, in the Tauri app through the shared preview and confirmation flow, with Buscas saved on confirmation and a backup before writing.
- Bound untrusted spreadsheet input: archive structure checks, a byte budget for cell text, a cell cap for CSV, a parse deadline and a pre-scan of legacy XLS string tables.

## [0.11.0] - 2026-12-19

### Added

- Import CSV contacts in the Tauri app using the HospiAgenda template: delimiter and quoting detection, row validation, conflict detection with overwrite, skip and merge policies, preview, confirmation, cancel, backup before write and an audit entry.

### Changed

- Show a clear message for spreadsheet-style CSV files, which are not supported until spreadsheet imports are ported.

## [0.10.0] - 2026-12-19

### Added

- Detect published directory releases from a configured JSON file at startup, every 12 hours and after resume, and offer to review, defer, skip or apply them through the existing JSON import preview with a backup before writing (Tauri).
- Add an update source path setting with inline validation and a last-check status line.

## [0.9.0] - 2026-12-19

### Added

- Import JSON datasets (contacts, Buscas, combined, iMessage export and settings) in the Tauri app with preview, confirmation, cancel, backup before write, audit entry and rollback of a failed combined import.

### Fixed

- Reject non-regular files without blocking on reads and cover symlink write targets in Tauri JSON storage.

## [0.8.2] - 2026-12-19

### Changed

- Remove the Busca role input; new Buscas are saved with the `BUSCA` role and edits keep the stored role.
- Show the department input in uppercase while typing.

### Fixed

- Widen the desktop navigation rail so the Consultorios Locales label no longer wraps.

## [0.8.1] - 2026-12-13

### Fixed

- Reset the Tauri automatic backup edit count after backup settings or data paths change.

## [0.8.0] - 2026-12-02

### Added

- Add Tauri-backed Beeper, imported Beeper, team, and membership storage.

## [0.7.1] - 2026-12-01

### Fixed

- Align Tauri duplicate-name normalization and bound beeper export reads.

## [0.7.0] - 2026-12-01

### Added

- Add Tauri-backed contact CRUD, settings migration, duplicate detection, merging, and JSON export.

## [0.6.0] - 2026-11-28

### Added

- Add Tauri backups, audit logging, recovery, and automatic backup scheduling.

## [0.5.0] - 2026-11-21

### Added

- Add Rust helpers for JSON file reads and atomic writes.

## [0.4.2] - 2026-11-15

### Fixed

- Remove the obsolete Group input from Busca forms while preserving saved values.

## [0.4.1] - 2026-11-15

### Fixed

- Reject normalized Busca labels that exceed the 255-character limit after uppercasing.

## [0.4.0] - 2026-11-15

### Added

- Add a dedicated Consultorios Locales destination beside the health-center directory.

### Fixed

- Preserve center names and short numbers when importing workbooks, prevent duplicate center/service titles, and show the CCEE appointments card only in Agenda and the two CAE destinations.

## [0.3.5] - 2026-11-15

### Changed

- Display Busca roles and departments in uppercase while preserving singular and plural labels.

### Fixed

- Retry loading a team's imported Buscas and memberships after a temporary failure.

## [0.3.4] - 2026-11-08

### Fixed

- Announce toast messages after their live regions mount.

## [0.3.3] - 2026-11-06

### Fixed

- Pin Nuevo registro, Gestión Buscas and Configuración to the bottom of the desktop navigation rail.

## [0.3.2] - 2026-11-06

### Fixed

- ODS Busca import now stores one Busca per pager number within and across sheets: the first source wins and blank fields are filled from later duplicates.
- The import preview and confirmation show source cells versus distinct buscas, and state that imported buscas absent from the file are removed.

## [0.3.1] - 2026-11-04

### Fixed

- Consolidate repeated Busca numbers and team memberships during iMessage import.

## [0.3.0] - 2026-11-04

### Added

- Show teams as a read-only lookup from the Busca agenda.
- Preserve explicit team memberships when importing iMessage beepers.

## [0.2.0] - 2026-10-30

### Added

- Add separate Busca teams with multiple memberships and team filters.

### Fixed

- Show team counts across supported JSON import previews.
- Back up team memberships before deleting a team.
- Reset pagination when changing the team filter.

## [0.1.16] - 2026-10-27

### Fixed

- Place the directory record edit action at the upper-right of the parent card.

## [0.1.15] - 2026-10-27

### Fixed

- Place the directory record edit action at the upper-left of its title card.

## [0.1.14] - 2026-10-26

### Fixed

- Preserve extensions, linked external numbers, and notes during import deduplication.
- Show confidential primary numbers on directory cards and number phone labels sequentially.
- Restore automatic backup controls and scheduling while limiting retained copies to five.
- Import the current master file through the app's replacement and beeper-routing flow.

## [0.1.13] - 2026-10-26

### Fixed

- Keep exact descriptive matches together while preserving records with different locations.
- Preserve merged source IDs, external numbers, schedules, and notes during master import.
- Route pager-only records to the beeper catalog and keep phone-plus-pager records in both views.
- Keep phone labels sequential after deduplication and improve multiword directory search.

## [0.1.12] - 2026-10-26

### Changed

- Deduplicate imported phone methods by normalized number and extension.

## [0.1.11] - 2026-10-26

### Changed

- Disable scheduled automatic backups and hide their controls while preserving manual and safety backups.

## [0.1.10] - 2026-10-26

### Changed

- Hide duplicate search and redirect its legacy route without running the finder.

## [0.1.9] - 2026-10-26

### Fixed

- Show confidential primary phone numbers on directory cards while preserving patient-sharing restrictions.

## [0.1.8] - 2026-10-26

### Changed

- Keep navigation labels visible and remove the collapse control.

## [0.1.7] - 2026-10-26

### Changed

- Remove the primary-contact copy action and use an icon-only edit link beside the detail title.

## [0.1.6] - 2026-10-26

### Changed

- Place “Nuevo registro” with “Configuración” at the bottom of the navigation rail.

## [0.1.5] - 2026-10-26

### Fixed

- Avoid repeating department labels as person-name subtitles in directory cards.

## [0.1.4] - 2026-10-26

### Fixed

- Hide phone extensions from the detail view while preserving imported extension data.

## [0.1.3] - 2026-10-24

### Fixed

- Classify hospital areas as `department`, union organizations as `other`, and named contacts as people when their service is an area.
- Exclude department and supervision labels from shared-person-name review flags.
- Split confirmed shared-extension names into individual person contacts with distinct import identities.
- Keep medical titles in person names and title-case visible contact and service names without changing known acronyms.

## [0.1.2] - 2026-10-22

### Fixed

- Classify plausible person names before using department services as a fallback.
- Preserve titles as evidence that a contact is a person, including names such as "Dr. Endoscopia".
- Add an isolated E2E path for importing and checking a provided master JSON file.

## [0.1.1] - 2026-10-22

### Fixed

- Preserve beeper-only contact details while keeping those records out of the phone directory.
