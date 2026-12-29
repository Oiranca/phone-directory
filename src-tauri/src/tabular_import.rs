//! Row-based contact imports: preview a picked file, hold its parsed rows
//! behind a token, recount under the chosen conflict policies, and merge the
//! rows into the stored contacts only on confirmation.
//!
//! The file format ends at `ParsedRows`. Everything after it — the pending
//! slot, conflict detection, policy counts, backup, write and audit entry —
//! is the same for every format that produces rows.

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant, SystemTime},
};

use serde_json::{json, Value};

use crate::{
    audit_log::AuditLog,
    backups, beepers, contacts_settings, csv_import,
    data_paths::ManagedPaths,
    import_merge::{detect_conflicts, merge_imported_records, parse_policy_selections, resolve_policies, MergeOutcome, PolicySelection},
    import_rows::ParsedRows,
    json_import::{self, new_token, read_source_up_to, sha256_hex, source_name, PendingJsonImports},
    spreadsheet_import,
};

const PENDING_IMPORT_TTL: Duration = Duration::from_secs(5 * 60);
const STALE_IMPORT: &str = "La vista previa caducó o se sustituyó por otra. Vuelve a seleccionar el archivo.";
const SOURCE_CHANGED: &str = "El archivo seleccionado cambió después de la vista previa. Vuelve a seleccionar el archivo.";
const NOTHING_TO_IMPORT: &str = "El archivo no contiene filas válidas para importar. Elige otro archivo.";
const IMPORT_APPLIED_NOT_RECORDED: &str = "La importación se aplicó, pero no se pudo registrar por completo. Revisa el resultado en Contactos.";
const STATE_UNAVAILABLE: &str = "pending import state is unavailable";
const BEEPERS_NOT_SAVED: &str = "No se pudieron guardar los buscas importados.";
const MAX_IMPORTED_BEEPER_CELLS: u64 = 5000;

struct PendingTabularImport {
    token: String,
    source_path: PathBuf,
    file_name: String,
    fingerprint: String,
    parsed: ParsedRows,
    created: Instant,
}

/// One preview at a time can be pending, as with JSON imports; a new preview
/// replaces the previous one. A pending JSON preview and a pending tabular
/// preview do not affect each other.
#[derive(Default)]
pub struct PendingTabularImports(Mutex<Option<PendingTabularImport>>);

/// A failed confirmation. `data_changed` is true when the stored contacts were
/// already replaced, so the caller still counts the edit toward auto backups.
#[derive(Debug)]
pub struct ConfirmError {
    pub message: String,
    pub data_changed: bool,
}

impl From<String> for ConfirmError {
    fn from(message: String) -> Self {
        Self { message, data_changed: false }
    }
}

/// A confirmed import: the result the renderer receives and whether anything
/// was written (contacts, settings, audit entry or pagers). A no-op is not an
/// edit, so it is not counted toward the automatic backups.
#[derive(Debug)]
pub struct Confirmed {
    pub result: Value,
    pub wrote: bool,
}

/// The import went through but its result could not be read back. The contacts
/// count as changed only when this import replaced them.
fn applied_but_unrecorded(contacts_replaced: bool) -> ConfirmError {
    ConfirmError { message: IMPORT_APPLIED_NOT_RECORDED.to_owned(), data_changed: contacts_replaced }
}

/// The parsed file measured against the contacts stored right now.
struct ImportPlan {
    settings: Value,
    conflicts: Vec<Value>,
    merged: MergeOutcome,
}

fn count_at(value: &Value, field: &str) -> u64 {
    value[field].as_u64().unwrap_or(0)
}

/// Merges without writing. A conflict without a selection takes the default
/// policy, so the preview is the plan of a confirmation with no selections.
fn plan_import(paths: &ManagedPaths, parsed: &ParsedRows, selections: &[PolicySelection]) -> Result<ImportPlan, String> {
    let settings = contacts_settings::read_managed_settings_without_writing(paths).map_err(|error| error.to_string())?;
    let current = contacts_settings::read_configured_contacts_without_writing(paths).map_err(|error| error.to_string())?;
    let stored = current["records"].as_array().map_or(&[][..], Vec::as_slice);
    let conflicts = detect_conflicts(stored, &parsed.records);
    let policies = resolve_policies(&conflicts, selections)?;
    let timestamp = backups::format_rfc3339(SystemTime::now());
    let merged = merge_imported_records(&current, &parsed.records, crate::editor_name(&settings), &timestamp, &policies)?;
    Ok(ImportPlan { settings, conflicts, merged })
}

/// A file with no valid row and no beeper content has nothing to import.
fn require_importable(parsed: &ParsedRows) -> Result<(), String> {
    if count_at(&parsed.preview, "validRowCount") == 0 && count_at(&parsed.preview, "parsedBeepersCellCount") == 0 {
        return Err(NOTHING_TO_IMPORT.to_owned());
    }
    Ok(())
}

fn preview_value(paths: &ManagedPaths, parsed: &ParsedRows, token: &str) -> Result<Value, String> {
    let plan = plan_import(paths, parsed, &[])?;
    let mut preview = parsed.preview.clone();
    preview["importToken"] = token.into();
    preview["mergedRecordCount"] = count_at(&plan.merged.contacts["metadata"], "recordCount").into();
    preview["createdCount"] = plan.merged.created_count.into();
    preview["updatedCount"] = plan.merged.updated_count.into();
    preview["unchangedCount"] = plan.merged.unchanged_count.into();
    preview["conflictCount"] = plan.conflicts.len().into();
    preview["conflictedRecords"] = Value::Array(plan.conflicts);
    preview["currentBeeperRecordCount"] = json!(beepers::read_dataset(paths).ok().map(|dataset| dataset["importedRecords"].as_array().map_or(0, Vec::len)));
    Ok(preview)
}

fn is_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension().is_some_and(|extension| extensions.iter().any(|candidate| extension.eq_ignore_ascii_case(candidate)))
}

fn is_spreadsheet(path: &Path) -> bool {
    is_extension(path, &["ods", "xls", "xlsx"])
}

/// Reads a picked CSV or spreadsheet within the size limit of its format.
fn read_tabular_source(path: &Path) -> Result<Vec<u8>, String> {
    if is_spreadsheet(path) {
        read_source_up_to(path, spreadsheet_import::MAX_IMPORT_SIZE_BYTES, spreadsheet_import::too_large)
    } else {
        read_source_up_to(path, csv_import::MAX_CSV_FILE_SIZE_BYTES, csv_import::too_large)
    }
}

/// Previews a picked file by extension: CSV and spreadsheets here, everything
/// else through the JSON import.
pub fn preview_selected_file(
    paths: &ManagedPaths,
    pending_json: &PendingJsonImports,
    pending_tabular: &PendingTabularImports,
    source_path: &Path,
) -> Result<Value, String> {
    if is_extension(source_path, &["csv"]) || is_spreadsheet(source_path) {
        return Ok(json!({ "kind": "csv-preview", "preview": preview_csv_file(paths, pending_tabular, source_path)? }));
    }
    json_import::preview_selected_file(paths, pending_json, source_path)
}

/// Parses and validates a picked CSV or spreadsheet and holds it until it is
/// confirmed or cancelled. Nothing is written; a file that cannot be read as a whole leaves
/// any earlier pending preview in place.
pub fn preview_csv_file(paths: &ManagedPaths, pending: &PendingTabularImports, source_path: &Path) -> Result<Value, String> {
    let contents = read_tabular_source(source_path)?;
    let settings = contacts_settings::read_managed_settings_without_writing(paths).map_err(|error| error.to_string())?;
    let file_name = source_name(source_path);
    let editor = crate::editor_name(&settings);
    let parsed = if is_spreadsheet(source_path) {
        spreadsheet_import::parse_spreadsheet(&contents, &file_name, editor)?
    } else {
        csv_import::parse_csv(&contents, &file_name, editor)?
    };
    let token = new_token();
    let preview = preview_value(paths, &parsed, &token)?;
    let mut slot = pending.0.lock().map_err(|_| STATE_UNAVAILABLE.to_owned())?;
    *slot = Some(PendingTabularImport { token, source_path: source_path.to_path_buf(), file_name, fingerprint: sha256_hex(&contents), parsed, created: Instant::now() });
    Ok(preview)
}

pub fn cancel_import(pending: &PendingTabularImports, token: &str) {
    if let Ok(mut slot) = pending.0.lock() {
        if slot.as_ref().is_some_and(|current| current.token == token) {
            *slot = None;
        }
    }
}

/// Removes a pending import that outlived its time, then checks the token.
fn live_import<'a>(slot: &'a mut Option<PendingTabularImport>, token: &str) -> Result<&'a PendingTabularImport, String> {
    if slot.as_ref().is_some_and(|import| import.created.elapsed() > PENDING_IMPORT_TTL) {
        *slot = None;
    }
    slot.as_ref().filter(|import| import.token == token).ok_or_else(|| STALE_IMPORT.to_owned())
}

/// The counts a confirmation with these policies would record, without
/// writing and without consuming the token.
pub fn resolve_import_counts(paths: &ManagedPaths, pending: &PendingTabularImports, token: &str, policies: &[Value]) -> Result<Value, String> {
    let mut slot = pending.0.lock().map_err(|_| STATE_UNAVAILABLE.to_owned())?;
    let import = live_import(&mut slot, token)?;
    let selections = parse_policy_selections(policies)?;
    require_importable(&import.parsed)?;
    let plan = plan_import(paths, &import.parsed, &selections)?;
    Ok(json!({
        "createdCount": plan.merged.created_count,
        "updatedCount": plan.merged.updated_count,
        "unchangedCount": plan.merged.unchanged_count,
        "mergedRecordCount": count_at(&plan.merged.contacts["metadata"], "recordCount"),
    }))
}

/// Consumes the pending import for `token` and merges it into the stored
/// contacts. The token is taken before anything can fail past the policy
/// format check, so a failed confirmation is never replayed.
pub fn confirm_import(
    paths: &ManagedPaths,
    pending: &PendingTabularImports,
    token: &str,
    policies: &[Value],
    audit_log: &Mutex<AuditLog>,
) -> Result<Confirmed, ConfirmError> {
    let (import, selections) = {
        let mut slot = pending.0.lock().map_err(|_| STATE_UNAVAILABLE.to_owned())?;
        live_import(&mut slot, token)?;
        let selections = parse_policy_selections(policies)?;
        (slot.take().ok_or_else(|| STALE_IMPORT.to_owned())?, selections)
    };
    let contents = read_tabular_source(&import.source_path)?;
    if sha256_hex(&contents) != import.fingerprint {
        return Err(SOURCE_CHANGED.to_owned().into());
    }
    apply_import(paths, &import.parsed, &import.file_name, &selections, audit_log)
}

/// Stores the pagers of a workbook's pager sheets. The contacts are already
/// written at this point, so a failure is reported on the result, not raised.
/// The second value says whether the pager store was written or failed to be:
/// an import that changed nothing in either store is a no-op.
fn persist_beepers(paths: &ManagedPaths, parsed: &ParsedRows) -> (Value, bool) {
    let parsed_cell_count = count_at(&parsed.preview, "parsedBeepersCellCount");
    if parsed_cell_count == 0 {
        return (json!({ "status": "not-applicable", "parsedCellCount": 0 }), false);
    }
    // Past the cap nothing is stored, exactly as when storing fails.
    let imported = if parsed_cell_count > MAX_IMPORTED_BEEPER_CELLS {
        None
    } else {
        beepers::import_sheet_records(paths, &parsed.beepers, json_import::BEEPERS_BACKUP_PREFIX).ok()
    };
    match imported {
        Some((imported_record_count, written)) => (json!({ "status": "success", "parsedCellCount": parsed_cell_count, "importedRecordCount": imported_record_count }), written),
        None => (json!({ "status": "partial-failure", "parsedCellCount": parsed_cell_count, "message": BEEPERS_NOT_SAVED }), true),
    }
}

fn record_import(paths: &ManagedPaths, plan: &ImportPlan, file_name: &str, beeper_status: &Value, audit_log: &Mutex<AuditLog>) -> Result<Value, String> {
    let now = backups::format_rfc3339(SystemTime::now());
    let merged = &plan.merged;
    if let Ok(mut audit_log) = audit_log.lock() {
        let _ = audit_log.append(paths, json!({
            "timestamp": now,
            "editor": crate::editor_name(&plan.settings),
            "action": "bulk-import",
            "recordsAffected": merged.created_count + merged.updated_count,
            "importSource": file_name,
            "changes": {
                "createdCount": { "new": merged.created_count },
                "updatedCount": { "new": merged.updated_count },
                "unchangedCount": { "new": merged.unchanged_count },
                "conflictCount": { "new": plan.conflicts.len() },
                "conflictPolicyCounts": { "new": merged.policy_counts },
                "beeperImportStatus": { "new": beeper_status["status"] },
                "beeperParsedCellCount": { "new": beeper_status["parsedCellCount"] },
            },
        }));
    }
    let mut updated = plan.settings.clone();
    updated["lastImportedAt"] = Value::String(now);
    contacts_settings::write_settings(&paths.settings_file_path, &updated).map_err(|error| error.to_string())?;
    Ok(updated)
}

/// Plans the merge first, so an import that cannot be planned writes nothing,
/// then backs up the current contacts before replacing them. An import that
/// adds and updates nothing, and changes no pager, writes nothing at all: no
/// backup (so repeated imports cannot push the last real backup out of the
/// retained ones), no rewrite of the data, no audit entry, no import watermark.
fn apply_import(paths: &ManagedPaths, parsed: &ParsedRows, file_name: &str, selections: &[PolicySelection], audit_log: &Mutex<AuditLog>) -> Result<Confirmed, ConfirmError> {
    require_importable(parsed)?;
    let plan = plan_import(paths, parsed, selections)?;
    let contacts_change = plan.merged.created_count + plan.merged.updated_count > 0;
    if contacts_change {
        backups::create_backup(paths).map_err(|error| error.to_string())?;
        crate::write_configured_contacts(paths, &plan.merged.contacts)?;
    }
    // The contacts are replaced from here on. Like the Electron import, a
    // failure past this point does not undo them; it tells the user they changed.
    let stored = contacts_settings::read_configured_contacts(paths).map_err(|_| applied_but_unrecorded(contacts_change))?;
    // Like the directory update, a failed record is reported on the result so the
    // renderer reloads the replaced data and warns, instead of failing the import.
    let (beeper_status, beepers_change) = persist_beepers(paths, parsed);
    let (settings, record_failed) = if !contacts_change && !beepers_change {
        (plan.settings.clone(), false)
    } else {
        match record_import(paths, &plan, file_name, &beeper_status, audit_log) {
            Ok(settings) => (settings, false),
            Err(_) => (plan.settings.clone(), true),
        }
    };

    let mut result = crate::import_result_value(stored, &settings).map_err(|_| applied_but_unrecorded(contacts_change))?;
    result["warningCount"] = parsed.preview["warningCount"].clone();
    result["invalidRowCount"] = parsed.preview["invalidRowCount"].clone();
    result["createdCount"] = plan.merged.created_count.into();
    result["updatedCount"] = plan.merged.updated_count.into();
    result["conflictCount"] = plan.conflicts.len().into();
    result["conflictPolicyCounts"] = Value::Object(plan.merged.policy_counts);
    result["beeperImportStatus"] = beeper_status;
    result["rowIssues"] = parsed.preview["rowIssues"].clone();
    if record_failed {
        result["recordFailed"] = Value::Bool(true);
    }
    Ok(Confirmed { result, wrote: contacts_change || beepers_change })
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::*;
    use crate::{
        contacts_settings::{default_contacts, default_settings, read_settings, write_contacts, write_settings},
        data_paths::managed_paths,
    };

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    const HEADER: &str = "externalId,type,displayName,department,phone1Number,notes";

    struct Workspace {
        directory: PathBuf,
        paths: ManagedPaths,
        pending_json: PendingJsonImports,
        pending: PendingTabularImports,
        audit_log: Mutex<AuditLog>,
    }

    impl Drop for Workspace {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.directory);
        }
    }

    /// One stored contact: Ana, UCI, phone 111, external id `uci-1`.
    fn workspace() -> Workspace {
        let directory = std::env::temp_dir().join(format!("hospiagenda-tabular-import-{}-{}", std::process::id(), SEQUENCE.fetch_add(1, Ordering::Relaxed)));
        let paths = managed_paths(&directory.join("app"));
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::create_dir_all(&paths.backup_directory).unwrap();
        let mut settings = default_settings(&paths);
        settings["editorName"] = "Marta".into();
        write_settings(&paths.settings_file_path, &settings).unwrap();
        let mut contacts = default_contacts();
        contacts["records"] = json!([{
            "id": "cnt_a", "externalId": "uci-1", "type": "person", "displayName": "Ana", "person": {}, "organization": { "department": "UCI" },
            "contactMethods": {
                "phones": [{ "id": "ph_1", "label": "Número 1", "number": "111", "kind": "other", "isPrimary": false, "confidential": false, "noPatientSharing": false }],
                "emails": [], "socials": []
            },
            "beepers": [], "aliases": [], "tags": [], "status": "active",
            "audit": { "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-01T00:00:00.000Z", "createdBy": "Antes", "updatedBy": "Antes" }
        }]);
        write_contacts(&paths.contacts_file_path, &contacts).unwrap();
        Workspace { directory, paths, pending_json: PendingJsonImports::default(), pending: PendingTabularImports::default(), audit_log: Mutex::new(AuditLog::new()) }
    }

    impl Workspace {
        fn source(&self, name: &str, rows: &[&str]) -> PathBuf {
            let path = self.directory.join(name);
            fs::write(&path, format!("{HEADER}\n{}\n", rows.join("\n"))).unwrap();
            path
        }

        fn preview(&self, source: &Path) -> Result<Value, String> {
            preview_csv_file(&self.paths, &self.pending, source)
        }

        fn previewed(&self, rows: &[&str]) -> (PathBuf, Value) {
            let source = self.source("agenda.csv", rows);
            let preview = self.preview(&source).unwrap();
            (source, preview)
        }

        fn counts(&self, token: &str, policies: &Value) -> Result<Value, String> {
            resolve_import_counts(&self.paths, &self.pending, token, policies.as_array().unwrap())
        }

        fn confirm_detailed(&self, token: &str, policies: &Value) -> Result<Value, ConfirmError> {
            self.confirm_outcome(token, policies).map(|confirmed| confirmed.result)
        }

        fn confirm_outcome(&self, token: &str, policies: &Value) -> Result<Confirmed, ConfirmError> {
            confirm_import(&self.paths, &self.pending, token, policies.as_array().unwrap(), &self.audit_log)
        }

        fn confirm(&self, token: &str, policies: &Value) -> Result<Value, String> {
            self.confirm_detailed(token, policies).map_err(|error| error.message)
        }

        fn contacts_bytes(&self) -> Vec<u8> {
            fs::read(&self.paths.contacts_file_path).unwrap()
        }

        fn stored_records(&self) -> Vec<Value> {
            serde_json::from_slice::<Value>(&self.contacts_bytes()).unwrap()["records"].as_array().unwrap().clone()
        }

        fn backups(&self) -> Vec<Vec<u8>> {
            let mut files: Vec<PathBuf> = fs::read_dir(&self.paths.backup_directory).unwrap().map(|entry| entry.unwrap().path()).collect();
            files.sort();
            files.into_iter().map(|path| fs::read(path).unwrap()).collect()
        }

        fn audit_entries(&self) -> Vec<Value> {
            self.audit_log.lock().unwrap().read_entries(&self.paths).unwrap()
        }

        fn assert_untouched(&self, before: &[u8]) {
            assert_eq!(self.contacts_bytes(), before);
            assert!(self.backups().is_empty());
            assert!(self.audit_entries().is_empty());
            assert!(read_settings(&self.paths.settings_file_path).unwrap().get("lastImportedAt").is_none());
        }
    }

    fn token(preview: &Value) -> String {
        preview["importToken"].as_str().unwrap().to_owned()
    }

    const NEW_ROW: &str = "uci-2,person,Luis,UCI,222,";
    const CONFLICTING_ROW: &str = "uci-1,person,Ana,UCI,111,Turno de noche";
    const IDENTICAL_ROW: &str = "uci-1,person,Ana,UCI,111,";
    const INVALID_ROW: &str = "uci-9,person,,UCI,999,";

    fn overwrite(record_index: u64) -> Value {
        json!([{ "recordIndex": record_index, "policy": "overwrite" }])
    }

    #[test]
    fn preview_reports_rows_conflicts_and_counts_and_changes_nothing() {
        let workspace = workspace();
        let before = workspace.contacts_bytes();

        let (_, preview) = workspace.previewed(&[NEW_ROW, CONFLICTING_ROW, IDENTICAL_ROW, INVALID_ROW]);

        assert_eq!(preview["fileName"], "agenda.csv");
        assert_eq!(preview["totalRowCount"], 4);
        assert_eq!(preview["validRowCount"], 3);
        assert_eq!(preview["invalidRowCount"], 1);
        assert_eq!(preview["rowIssues"][0]["rowNumber"], 5);
        assert_eq!(preview["createdCount"], 1);
        assert_eq!(preview["updatedCount"], 1);
        assert_eq!(preview["unchangedCount"], 1);
        assert_eq!(preview["mergedRecordCount"], 2);
        assert_eq!(preview["conflictCount"], 1);
        assert_eq!(preview["conflictedRecords"][0]["recordIndex"], 1);
        assert_eq!(preview["conflictedRecords"][0]["matchingRecord"]["id"], "cnt_a");
        assert_eq!(preview["conflictedRecords"][0]["selectedPolicy"], "merge-fields");
        assert_eq!(preview["currentBeeperRecordCount"], 0);
        assert_eq!(token(&preview).len(), 32);
        assert!(preview.get("sourceFilePath").is_none());
        workspace.assert_untouched(&before);
    }

    #[test]
    fn the_picker_routes_csv_files_here_and_other_files_to_the_json_import() {
        let workspace = workspace();
        let csv = workspace.source("AGENDA.CSV", &[NEW_ROW]);
        let json = workspace.directory.join("agenda.json");
        fs::write(&json, serde_json::to_vec(&default_contacts()).unwrap()).unwrap();
        let text = workspace.directory.join("agenda.txt");
        fs::write(&text, "x").unwrap();
        let route = |path: &Path| preview_selected_file(&workspace.paths, &workspace.pending_json, &workspace.pending, path).unwrap();

        let csv_answer = route(&csv);
        assert_eq!(csv_answer["kind"], "csv-preview");
        assert_eq!(csv_answer["preview"]["createdCount"], 1);
        assert_eq!(route(&json)["kind"], "json-preview");
        assert_eq!(route(&text), json!({ "kind": "unsupported-extension", "extension": "txt" }));
        assert!(workspace.confirm(&token(&csv_answer["preview"]), &json!([])).is_ok());
    }

    /// A workbook with an Agenda sheet of five contacts and a pager sheet of
    /// three pagers, as LibreOffice writes it.
    const AGENDA_WORKBOOK: &str = "handmade/libreoffice-style.ods";
    /// A workbook with pager sheets only.
    const PAGERS_WORKBOOK: &str = "cells/typed-buscas.xlsx";

    impl Workspace {
        fn workbook(&self, fixture: &str, name: &str) -> PathBuf {
            let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spreadsheet-parity").join(fixture);
            let path = self.directory.join(name);
            fs::copy(source, &path).unwrap();
            path
        }

        fn imported_beepers(&self) -> Vec<Value> {
            beepers::read_dataset(&self.paths).unwrap()["importedRecords"].as_array().unwrap().clone()
        }

        fn beeper_backups(&self) -> usize {
            fs::read_dir(&self.paths.backup_directory)
                .unwrap()
                .filter(|entry| entry.as_ref().unwrap().file_name().to_string_lossy().starts_with(json_import::BEEPERS_BACKUP_PREFIX))
                .count()
        }

        fn import_workbook(&self, fixture: &str, name: &str) -> Value {
            let preview = self.preview(&self.workbook(fixture, name)).unwrap();
            self.confirm(&token(&preview), &json!([])).unwrap()
        }
    }

    fn device_numbers(records: &[Value]) -> Vec<&str> {
        records.iter().map(|record| record["deviceNumber"].as_str().unwrap()).collect()
    }

    #[test]
    fn the_picker_previews_a_spreadsheet_with_its_contacts_and_pagers() {
        let workspace = workspace();
        let before = workspace.contacts_bytes();
        let sheet = workspace.workbook(AGENDA_WORKBOOK, "Agenda.ODS");

        let answer = preview_selected_file(&workspace.paths, &workspace.pending_json, &workspace.pending, &sheet).unwrap();

        assert_eq!(answer["kind"], "csv-preview");
        let preview = &answer["preview"];
        assert_eq!(preview["fileName"], "Agenda.ODS");
        assert_eq!(preview["validRowCount"], 5);
        assert_eq!(preview["createdCount"], 5);
        assert_eq!(preview["detectedFormat"], "exportación cruda de agenda tabular");
        assert_eq!(preview["detectionConfidence"], "high");
        assert_eq!(preview["parsedBeepersCellCount"], 3);
        assert_eq!(preview["incomingBeeperRecordCount"], 3);
        assert_eq!(preview["currentBeeperRecordCount"], 0);
        workspace.assert_untouched(&before);
        assert!(workspace.imported_beepers().is_empty());
    }

    #[test]
    fn confirming_a_spreadsheet_stores_its_contacts_with_every_phone_of_a_row() {
        let workspace = workspace();

        workspace.import_workbook(AGENDA_WORKBOOK, "agenda.ods");

        let records = workspace.stored_records();
        assert_eq!(records.len(), 6);
        let phones_of = |name: &str| records.iter().find(|record| record["displayName"] == name).unwrap()["contactMethods"]["phones"].as_array().unwrap().clone();
        // Five phone columns, two of them holding the same number.
        assert_eq!(phones_of("Almac&én <central>").len(), 4);
        // The Confidencial column and the privacy markers of a note are no longer stored.
        for name in ["Ana Prueba García", "Archivo"] {
            assert!(phones_of(name).iter().all(|phone| phone.get("confidential").is_none() && phone.get("noPatientSharing").is_none()));
        }
    }

    #[test]
    fn confirming_a_spreadsheet_stores_its_pagers_after_backing_up_the_previous_ones() {
        let workspace = workspace();

        let result = workspace.import_workbook(AGENDA_WORKBOOK, "agenda.ods");

        assert_eq!(result["beeperImportStatus"], json!({ "status": "success", "parsedCellCount": 3, "importedRecordCount": 3 }));
        let stored = workspace.imported_beepers();
        assert_eq!(device_numbers(&stored), ["7101", "7102", "7104"]);
        assert_eq!(stored[0]["department"], "ANESTESIA");
        assert_eq!(stored[0]["name"], "Persona Uno");
        assert!(stored.iter().all(|record| record["id"].as_str().unwrap().starts_with("ibsc_") && record["sourceFingerprint"].as_str().unwrap().len() == 64));
        assert_eq!(workspace.beeper_backups(), 1);
        let entry = &workspace.audit_entries()[0];
        assert_eq!(entry["changes"]["beeperImportStatus"]["new"], "success");
        assert_eq!(entry["changes"]["beeperParsedCellCount"]["new"], 3);
    }

    #[test]
    fn importing_the_same_pagers_again_keeps_their_ids_and_manual_corrections() {
        let workspace = workspace();
        workspace.import_workbook(AGENDA_WORKBOOK, "agenda.ods");
        let first = workspace.imported_beepers();
        let corrected_id = first[2]["id"].as_str().unwrap();
        beepers::update_imported(&workspace.paths, corrected_id, &json!({ "deviceNumber": "7104", "department": "Cardiología", "assignedTo": "Persona Tres" })).unwrap();

        workspace.import_workbook(AGENDA_WORKBOOK, "agenda.ods");

        let second = workspace.imported_beepers();
        let ids = |records: &[Value]| records.iter().map(|record| record["id"].clone()).collect::<Vec<_>>();
        assert_eq!(ids(&second), ids(&first));
        assert_eq!(second[2]["name"], "Persona Tres");
        assert_eq!(second[2]["manuallyEdited"], true);
    }

    #[test]
    fn a_pager_whose_number_was_corrected_by_hand_is_found_again_by_its_source() {
        let workspace = workspace();
        workspace.import_workbook(AGENDA_WORKBOOK, "agenda.ods");
        let first = workspace.imported_beepers();
        let corrected_id = first[0]["id"].as_str().unwrap();
        beepers::update_imported(&workspace.paths, corrected_id, &json!({ "deviceNumber": "9999", "department": "Anestesia", "assignedTo": "Persona Uno" })).unwrap();

        workspace.import_workbook(AGENDA_WORKBOOK, "agenda.ods");

        let second = workspace.imported_beepers();
        assert_eq!(second.len(), 3, "the corrected pager is not imported a second time");
        assert_eq!(second[0]["id"], corrected_id);
        assert_eq!(second[0]["deviceNumber"], "9999");
        assert_eq!(second[0]["manuallyEdited"], true);
    }

    #[test]
    fn a_stored_pager_with_no_name_takes_the_name_the_sheet_gives_it() {
        let workspace = workspace();
        workspace.import_workbook(AGENDA_WORKBOOK, "agenda.ods");
        let first = workspace.imported_beepers();
        let id = first[0]["id"].as_str().unwrap();
        beepers::update_imported(&workspace.paths, id, &json!({ "deviceNumber": "7101", "department": "Anestesia", "assignedTo": "" })).unwrap();
        assert!(workspace.imported_beepers()[0].get("name").is_none(), "the name was cleared by hand");

        workspace.import_workbook(AGENDA_WORKBOOK, "agenda.ods");

        let second = workspace.imported_beepers();
        assert_eq!(second[0]["id"], id);
        assert_eq!(second[0]["name"], "Persona Uno");
    }

    #[test]
    fn a_pager_the_workbook_no_longer_has_is_kept_with_its_id_and_team_membership() {
        let workspace = workspace();
        workspace.import_workbook(PAGERS_WORKBOOK, "buscas.xlsx");
        let stored = workspace.imported_beepers();
        let id_of = |device_number: &str| stored.iter().find(|record| record["deviceNumber"] == device_number).unwrap()["id"].as_str().unwrap().to_owned();
        let (in_file, absent) = (id_of("7101"), id_of("7203"));
        let team = beepers::add_team(&workspace.paths, &json!({ "name": "Equipo", "displayId": "9001" })).unwrap();
        beepers::set_team_members(&workspace.paths, team["id"].as_str().unwrap(), &[in_file.clone(), absent.clone()]).unwrap();

        // The agenda workbook holds 7101 but not 7203.
        let result = workspace.import_workbook(AGENDA_WORKBOOK, "agenda.ods");

        let after = workspace.imported_beepers();
        assert_eq!(after.len(), stored.len(), "no stored pager is dropped and the file adds none it did not already hold");
        assert_eq!(after.iter().find(|record| record["deviceNumber"] == "7203").unwrap(), stored.iter().find(|record| record["deviceNumber"] == "7203").unwrap());
        assert_eq!(result["beeperImportStatus"]["importedRecordCount"], 3);
        assert_eq!(beepers::read_dataset(&workspace.paths).unwrap()["teamMemberships"], json!([{ "teamId": team["id"], "beeperId": in_file }, { "teamId": team["id"], "beeperId": absent }]));
    }

    #[test]
    fn importing_pagers_updates_the_matching_ones_and_adds_the_new_ones_in_file_order() {
        let workspace = workspace();
        workspace.import_workbook(AGENDA_WORKBOOK, "agenda.ods");
        let before = workspace.imported_beepers();
        let file_numbers: Vec<String> = {
            let contents = fs::read(workspace.workbook(PAGERS_WORKBOOK, "buscas.xlsx")).unwrap();
            let parsed = spreadsheet_import::parse_spreadsheet(&contents, "buscas.xlsx", "Marta").unwrap();
            parsed.beepers.iter().map(|record| record["deviceNumber"].as_str().unwrap().to_owned()).collect()
        };
        assert!(file_numbers.iter().any(|number| !device_numbers(&before).contains(&number.as_str())), "the file holds a pager that is new");

        workspace.import_workbook(PAGERS_WORKBOOK, "buscas.xlsx");

        let after = workspace.imported_beepers();
        let numbers: Vec<&str> = device_numbers(&after);
        let expected_head: Vec<&str> = file_numbers.iter().map(String::as_str).collect();
        assert_eq!(&numbers[..file_numbers.len()], expected_head.as_slice(), "the file's pagers come first, in file order");
        assert_eq!(numbers.len(), file_numbers.len(), "every stored pager is in the file here, so none is added twice");
        let ids = |records: &[Value], number: &str| records.iter().find(|record| record["deviceNumber"] == number).map(|record| record["id"].clone());
        assert!(device_numbers(&before).iter().all(|number| ids(&before, number) == ids(&after, number)), "a matching pager keeps its id");
    }

    fn persist_pagers_counted_as(workspace: &Workspace, parsed_cell_count: u64) -> Value {
        let contents = fs::read(workspace.workbook(AGENDA_WORKBOOK, "agenda.ods")).unwrap();
        let mut parsed = spreadsheet_import::parse_spreadsheet(&contents, "agenda.ods", "Marta").unwrap();
        parsed.preview["parsedBeepersCellCount"] = parsed_cell_count.into();
        persist_beepers(&workspace.paths, &parsed).0
    }

    #[test]
    fn a_workbook_with_more_pager_cells_than_the_limit_is_reported_and_stores_nothing() {
        let workspace = workspace();
        workspace.import_workbook(PAGERS_WORKBOOK, "buscas.xlsx");
        let stored = fs::read(&workspace.paths.beepers_file_path).unwrap();
        let backups = workspace.beeper_backups();

        let status = persist_pagers_counted_as(&workspace, 5001);

        assert_eq!(status, json!({ "status": "partial-failure", "parsedCellCount": 5001, "message": BEEPERS_NOT_SAVED }));
        assert_eq!(fs::read(&workspace.paths.beepers_file_path).unwrap(), stored);
        assert_eq!(workspace.beeper_backups(), backups);
    }

    #[test]
    fn a_workbook_with_exactly_the_pager_cell_limit_is_stored() {
        let workspace = workspace();

        let status = persist_pagers_counted_as(&workspace, 5000);

        assert_eq!(status["status"], "success");
        assert_eq!(workspace.imported_beepers().len(), 3);
    }

    #[test]
    fn a_workbook_of_pager_sheets_alone_imports_its_pagers_and_leaves_the_contacts() {
        let workspace = workspace();

        let result = workspace.import_workbook(PAGERS_WORKBOOK, "buscas.xlsx");

        assert_eq!(result["createdCount"], 0);
        assert_eq!(workspace.stored_records().len(), 1);
        assert_eq!(result["beeperImportStatus"]["status"], "success");
        assert_eq!(workspace.imported_beepers().len(), result["beeperImportStatus"]["importedRecordCount"].as_u64().unwrap() as usize);
        assert!(!workspace.imported_beepers().is_empty());
        assert_eq!((workspace.beeper_backups(), workspace.audit_entries().len()), (1, 1));
    }

    #[test]
    fn pagers_that_cannot_be_stored_are_reported_and_the_contacts_stay_imported() {
        let workspace = workspace();
        let preview = workspace.preview(&workspace.workbook(AGENDA_WORKBOOK, "agenda.ods")).unwrap();
        fs::write(&workspace.paths.beepers_file_path, "not json").unwrap();

        let result = workspace.confirm(&token(&preview), &json!([])).unwrap();

        assert_eq!(result["beeperImportStatus"], json!({ "status": "partial-failure", "parsedCellCount": 3, "message": "No se pudieron guardar los buscas importados." }));
        assert_eq!(workspace.stored_records().len(), 6);
        assert_eq!(fs::read(&workspace.paths.beepers_file_path).unwrap(), b"not json");
        assert_eq!(workspace.beeper_backups(), 0);
        assert_eq!(workspace.audit_entries()[0]["changes"]["beeperImportStatus"]["new"], "partial-failure");
    }

    #[test]
    fn a_template_csv_reports_that_pagers_do_not_apply() {
        let workspace = workspace();
        let (_, preview) = workspace.previewed(&[NEW_ROW]);

        let result = workspace.confirm(&token(&preview), &json!([])).unwrap();

        assert_eq!(result["beeperImportStatus"], json!({ "status": "not-applicable", "parsedCellCount": 0 }));
        assert_eq!(workspace.beeper_backups(), 0);
    }

    #[test]
    fn a_spreadsheet_over_the_size_limit_is_refused_with_the_spreadsheet_message() {
        let workspace = workspace();
        let sheet = workspace.directory.join("agenda.xlsx");
        fs::write(&sheet, vec![0u8; spreadsheet_import::MAX_IMPORT_SIZE_BYTES + 1]).unwrap();

        assert_eq!(workspace.preview(&sheet).unwrap_err(), "El archivo supera el tamaño máximo permitido de 5 MB. Divide el archivo antes de importarlo.");
    }

    #[test]
    fn a_spreadsheet_changed_after_its_preview_is_not_imported() {
        let workspace = workspace();
        let before = workspace.contacts_bytes();
        let sheet = workspace.workbook(AGENDA_WORKBOOK, "agenda.ods");
        let preview = workspace.preview(&sheet).unwrap();
        fs::copy(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spreadsheet-parity").join(PAGERS_WORKBOOK), &sheet).unwrap();

        assert_eq!(workspace.confirm(&token(&preview), &json!([])).unwrap_err(), SOURCE_CHANGED);
        workspace.assert_untouched(&before);
        assert!(workspace.imported_beepers().is_empty());
    }

    #[test]
    fn confirming_merges_the_rows_after_a_backup_and_records_the_import() {
        let workspace = workspace();
        let before = workspace.contacts_bytes();
        let (_, preview) = workspace.previewed(&[NEW_ROW, CONFLICTING_ROW, IDENTICAL_ROW, INVALID_ROW]);

        let result = workspace.confirm(&token(&preview), &overwrite(1)).unwrap();

        assert_eq!(workspace.backups(), vec![before]);
        let records = workspace.stored_records();
        assert_eq!(result["contacts"]["records"], Value::Array(records.clone()));
        assert_eq!(records.len(), 2);
        assert_eq!(records[0]["id"], "cnt_a");
        assert_eq!(records[0]["notes"], "Turno de noche");
        assert_eq!(records[0]["audit"]["createdBy"], "Antes");
        assert_eq!(records[0]["audit"]["updatedBy"], "Marta");
        assert_eq!(records[1]["displayName"], "Luis");
        assert_eq!(records[1]["audit"]["createdBy"], "Marta");
        assert_eq!(result["recordCount"], 2);
        assert_eq!(result["createdCount"], 1);
        assert_eq!(result["updatedCount"], 1);
        assert_eq!(result["conflictCount"], 1);
        assert_eq!(result["conflictPolicyCounts"], json!({ "overwrite": 1 }));
        assert_eq!(result["invalidRowCount"], 1);
        assert_eq!(result["warningCount"], 0);
        assert_eq!(result["rowIssues"], preview["rowIssues"]);
        assert_eq!(result["beeperImportStatus"], json!({ "status": "not-applicable", "parsedCellCount": 0 }));
        assert!(result.get("backupPath").is_none());
        assert!(result.get("importedFilePath").is_none());

        let watermark = read_settings(&workspace.paths.settings_file_path).unwrap()["lastImportedAt"].clone();
        assert!(watermark.is_string());
        assert_eq!(result["settings"]["lastImportedAt"], watermark);
        assert!(result.get("recordFailed").is_none());
        let entries = workspace.audit_entries();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0], json!({
            "timestamp": watermark, "editor": "Marta", "action": "bulk-import", "recordsAffected": 2, "importSource": "agenda.csv",
            "changes": {
                "createdCount": { "new": 1 }, "updatedCount": { "new": 1 }, "unchangedCount": { "new": 1 }, "conflictCount": { "new": 1 },
                "conflictPolicyCounts": { "new": { "overwrite": 1 } }, "beeperImportStatus": { "new": "not-applicable" }, "beeperParsedCellCount": { "new": 0 }
            }
        }));
    }

    fn settings_bytes(workspace: &Workspace) -> Vec<u8> {
        fs::read(&workspace.paths.settings_file_path).unwrap()
    }

    #[test]
    fn importing_a_file_that_changes_nothing_writes_no_backup_no_data_and_no_record() {
        let workspace = workspace();
        let (_, preview) = workspace.previewed(&[IDENTICAL_ROW]);
        let contacts = workspace.contacts_bytes();
        let settings = settings_bytes(&workspace);

        let result = workspace.confirm(&token(&preview), &json!([])).unwrap();

        assert_eq!((&result["createdCount"], &result["updatedCount"], &result["recordCount"]), (&json!(0), &json!(0), &json!(1)));
        assert_eq!(workspace.contacts_bytes(), contacts);
        assert_eq!(settings_bytes(&workspace), settings);
        assert!(workspace.backups().is_empty());
        assert!(workspace.audit_entries().is_empty());
        assert!(result.get("recordFailed").is_none());
    }

    #[test]
    fn a_conflict_resolved_to_no_change_is_a_no_op_too() {
        let workspace = workspace();
        let (_, preview) = workspace.previewed(&[CONFLICTING_ROW]);
        let contacts = workspace.contacts_bytes();

        let result = workspace.confirm(&token(&preview), &json!([{ "recordIndex": 0, "policy": "skip" }])).unwrap();

        assert_eq!((&result["createdCount"], &result["updatedCount"], &result["conflictCount"]), (&json!(0), &json!(0), &json!(1)));
        workspace.assert_untouched(&contacts);
    }

    #[test]
    fn repeated_no_op_imports_cannot_push_out_the_backup_of_the_last_real_change() {
        let workspace = workspace();
        let before = workspace.contacts_bytes();
        let (_, preview) = workspace.previewed(&[NEW_ROW]);
        workspace.confirm(&token(&preview), &json!([])).unwrap();
        assert_eq!(workspace.backups(), vec![before]);

        for _ in 0..6 {
            let (_, again) = workspace.previewed(&[NEW_ROW]);
            workspace.confirm(&token(&again), &json!([])).unwrap();
        }

        assert_eq!(workspace.backups().len(), 1);
    }

    #[test]
    fn importing_the_same_pagers_again_writes_no_pager_backup_and_no_record() {
        let workspace = workspace();
        workspace.import_workbook(PAGERS_WORKBOOK, "buscas.xlsx");
        let pagers = fs::read(&workspace.paths.beepers_file_path).unwrap();
        let entries = workspace.audit_entries().len();
        assert_eq!((workspace.beeper_backups(), entries), (1, 1));

        let result = workspace.import_workbook(PAGERS_WORKBOOK, "buscas.xlsx");

        assert_eq!(result["beeperImportStatus"]["status"], "success");
        assert_eq!(fs::read(&workspace.paths.beepers_file_path).unwrap(), pagers);
        assert_eq!(workspace.beeper_backups(), 1);
        assert_eq!(workspace.audit_entries().len(), entries);
    }

    #[test]
    fn only_an_import_that_wrote_something_counts_as_an_edit() {
        let workspace = workspace();
        let wrote = |rows: &[&str], policies: Value| {
            let (_, preview) = workspace.previewed(rows);
            workspace.confirm_outcome(&token(&preview), &policies).unwrap().wrote
        };

        assert!(wrote(&[NEW_ROW], json!([])), "a real change");
        assert!(!wrote(&[NEW_ROW], json!([])), "the same file again");
        assert!(!wrote(&[CONFLICTING_ROW], json!([{ "recordIndex": 0, "policy": "skip" }])), "a conflict skipped");

        let preview = workspace.preview(&workspace.workbook(PAGERS_WORKBOOK, "buscas.xlsx")).unwrap();
        assert!(workspace.confirm_outcome(&token(&preview), &json!([])).unwrap().wrote, "pagers only");
        let again = workspace.preview(&workspace.workbook(PAGERS_WORKBOOK, "buscas.xlsx")).unwrap();
        assert!(!workspace.confirm_outcome(&token(&again), &json!([])).unwrap().wrote, "the same pagers again");
    }

    #[test]
    fn pagers_that_cannot_be_stored_are_recorded_even_when_the_contacts_do_not_change() {
        let workspace = workspace();
        let preview = workspace.preview(&workspace.workbook(AGENDA_WORKBOOK, "agenda.ods")).unwrap();
        workspace.confirm(&token(&preview), &json!([])).unwrap();
        let again = workspace.preview(&workspace.workbook(AGENDA_WORKBOOK, "agenda.ods")).unwrap();
        fs::write(&workspace.paths.beepers_file_path, "not json").unwrap();
        let entries = workspace.audit_entries().len();

        let confirmed = workspace.confirm_outcome(&token(&again), &json!([])).unwrap();

        assert_eq!(confirmed.result["createdCount"], 0);
        assert_eq!(confirmed.result["beeperImportStatus"]["status"], "partial-failure");
        assert_eq!(workspace.audit_entries().len(), entries + 1);
        assert!(confirmed.wrote);
    }

    #[test]
    fn an_unreadable_result_marks_the_data_changed_only_when_this_import_replaced_it() {
        assert!(applied_but_unrecorded(true).data_changed);
        assert!(!applied_but_unrecorded(false).data_changed);
    }

    #[test]
    fn counts_follow_the_chosen_policy_match_the_confirmation_and_keep_the_token() {
        let workspace = workspace();
        let before = workspace.contacts_bytes();
        let (_, preview) = workspace.previewed(&[NEW_ROW, CONFLICTING_ROW]);
        let token = token(&preview);
        let skip = json!([{ "recordIndex": 1, "policy": "skip" }]);

        assert_eq!(workspace.counts(&token, &overwrite(1)).unwrap(), json!({ "createdCount": 1, "updatedCount": 1, "unchangedCount": 0, "mergedRecordCount": 2 }));
        let skipped = workspace.counts(&token, &skip).unwrap();
        assert_eq!(skipped, json!({ "createdCount": 1, "updatedCount": 0, "unchangedCount": 0, "mergedRecordCount": 2 }));
        workspace.assert_untouched(&before);

        let result = workspace.confirm(&token, &skip).unwrap();
        assert_eq!((&result["createdCount"], &result["updatedCount"], &result["recordCount"]), (&skipped["createdCount"], &skipped["updatedCount"], &skipped["mergedRecordCount"]));
        assert!(workspace.stored_records()[0].get("notes").is_none());
    }

    #[test]
    fn merge_fields_keeps_stored_values_and_adds_the_imported_phone() {
        let workspace = workspace();
        let (_, preview) = workspace.previewed(&["uci-1,person,Ana María,UCI,222,Nota nueva"]);

        workspace.confirm(&token(&preview), &json!([{ "recordIndex": 0, "policy": "merge-fields" }])).unwrap();

        let stored = &workspace.stored_records()[0];
        assert_eq!(stored["displayName"], "Ana");
        assert_eq!(stored["notes"], "Nota nueva");
        let numbers: Vec<&str> = stored["contactMethods"]["phones"].as_array().unwrap().iter().map(|phone| phone["number"].as_str().unwrap()).collect();
        assert_eq!(numbers, vec!["111", "222"]);
    }

    #[test]
    fn a_stale_policy_selection_is_refused_without_writing() {
        let workspace = workspace();
        let before = workspace.contacts_bytes();
        let (_, preview) = workspace.previewed(&[NEW_ROW, CONFLICTING_ROW]);
        let token = token(&preview);
        let stale = json!([{ "recordIndex": 0, "policy": "skip" }, { "recordIndex": 1, "policy": "skip" }]);

        assert!(workspace.counts(&token, &stale).unwrap_err().contains("ya no tienen conflicto"));
        assert!(workspace.confirm(&token, &stale).unwrap_err().contains("ya no tienen conflicto"));

        workspace.assert_untouched(&before);
        assert_eq!(workspace.confirm(&token, &overwrite(1)).unwrap_err(), STALE_IMPORT);
    }

    #[test]
    fn the_default_policy_fills_gaps_and_keeps_stored_values_and_explicit_choices_still_apply() {
        let workspace = workspace();
        let rows = ["uci-1,person,Ana María,UCI,222,Nota nueva"];
        let (_, preview) = workspace.previewed(&rows);
        let token = token(&preview);
        let default_counts = workspace.counts(&token, &json!([])).unwrap();

        assert_eq!(preview["conflictedRecords"][0]["selectedPolicy"], "merge-fields");
        assert_eq!((preview["createdCount"].clone(), preview["updatedCount"].clone(), preview["unchangedCount"].clone()), (default_counts["createdCount"].clone(), default_counts["updatedCount"].clone(), default_counts["unchangedCount"].clone()));
        assert_eq!(workspace.counts(&token, &overwrite(0)).unwrap()["updatedCount"], 1);
        assert_eq!(workspace.counts(&token, &json!([{ "recordIndex": 0, "policy": "skip" }])).unwrap()["updatedCount"], 0);

        let result = workspace.confirm(&token, &json!([])).unwrap();

        assert_eq!(result["conflictPolicyCounts"], json!({ "merge-fields": 1 }));
        let stored = &workspace.stored_records()[0];
        assert_eq!((stored["displayName"].as_str(), stored["notes"].as_str()), (Some("Ana"), Some("Nota nueva")));
        assert_eq!(stored["contactMethods"]["phones"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn importing_a_file_twice_under_the_default_leaves_the_second_pass_with_nothing_to_do() {
        let workspace = workspace();
        let rows = ["moved-7,service,Ana,UCI,111,Nota", "uci-2,person,Luis,UCI,222,"];
        let (_, first_preview) = workspace.previewed(&rows);
        workspace.confirm(&token(&first_preview), &json!([])).unwrap();
        let after_first = workspace.stored_records();

        let (_, second_preview) = workspace.previewed(&rows);

        assert_eq!((second_preview["createdCount"].clone(), second_preview["conflictCount"].clone(), second_preview["updatedCount"].clone(), second_preview["unchangedCount"].clone()), (json!(0), json!(0), json!(0), json!(2)));
        let second = workspace.confirm(&token(&second_preview), &json!([])).unwrap();
        assert_eq!(second["conflictPolicyCounts"], json!({}));
        assert_eq!(workspace.stored_records(), after_first);
    }

    #[test]
    fn a_differing_value_is_shown_kept_by_default_and_stops_being_a_conflict_once_overwritten() {
        let workspace = workspace();
        let rows = ["uci-1,person,Ana,Urgencias,111,"];
        let (_, first) = workspace.previewed(&rows);
        assert_eq!((first["conflictCount"].clone(), first["conflictedRecords"][0]["selectedPolicy"].clone()), (json!(1), json!("merge-fields")));

        let kept = workspace.confirm(&token(&first), &json!([])).unwrap();

        assert_eq!(kept["conflictPolicyCounts"], json!({ "merge-fields": 1 }));
        assert_eq!(workspace.stored_records()[0]["organization"]["department"], "UCI");
        let (_, again) = workspace.previewed(&rows);
        assert_eq!(again["conflictCount"], 1);
        workspace.confirm(&token(&again), &overwrite(0)).unwrap();
        assert_eq!(workspace.stored_records()[0]["organization"]["department"], "Urgencias");
        let (_, last) = workspace.previewed(&rows);
        assert_eq!((last["conflictCount"].clone(), last["unchangedCount"].clone()), (json!(0), json!(1)));
    }

    #[test]
    fn a_kept_value_conflict_is_counted_once_and_the_preview_counts_match_the_confirmation() {
        let workspace = workspace();
        let (_, preview) = workspace.previewed(&["uci-1,person,Ana,Urgencias,111,", NEW_ROW]);
        let token = token(&preview);

        let counted = workspace.counts(&token, &json!([])).unwrap();
        let result = workspace.confirm(&token, &json!([])).unwrap();

        assert_eq!((preview["createdCount"].clone(), preview["updatedCount"].clone(), preview["unchangedCount"].clone(), preview["conflictCount"].clone()), (json!(1), json!(0), json!(0), json!(1)));
        assert_eq!((counted["createdCount"].clone(), counted["updatedCount"].clone(), counted["unchangedCount"].clone()), (json!(1), json!(0), json!(0)));
        assert_eq!((result["createdCount"].clone(), result["updatedCount"].clone(), result["conflictCount"].clone()), (json!(1), json!(0), json!(1)));
    }

    #[test]
    fn rows_with_the_same_name_and_service_become_one_contact_in_the_preview_and_the_confirmation_and_a_second_import_changes_nothing() {
        let workspace = workspace();
        let source = workspace.directory.join("services.csv");
        let rows = ["x-1,service,Hospital X - Secretaría,SECRETARÍA,301,", "x-2,service,Hospital X - Secretaría,SECRETARÍA,302,", "x-3,service,Hospital X - Secretaría,SECRETARÍA,303,", "x-4,service,Hospital X - Secretaría,ADMISIÓN,401,"];
        fs::write(&source, format!("externalId,type,displayName,service,phone1Number,notes\n{}\n", rows.join("\n"))).unwrap();
        let preview = workspace.preview(&source).unwrap();

        let result = workspace.confirm(&token(&preview), &json!([])).unwrap();

        assert_eq!((preview["createdCount"].clone(), preview["updatedCount"].clone(), preview["unchangedCount"].clone()), (json!(2), json!(2), json!(0)));
        assert_eq!((result["createdCount"].clone(), result["updatedCount"].clone()), (json!(2), json!(2)));
        assert_eq!(preview["mergedRecordCount"], json!(3));
        let stored = workspace.stored_records();
        let phones: Vec<usize> = stored.iter().map(|record| record["contactMethods"]["phones"].as_array().unwrap().len()).collect();
        assert_eq!(phones, [1, 3, 1]);

        let again = workspace.preview(&source).unwrap();
        let before = workspace.contacts_bytes();
        let repeated = workspace.confirm(&token(&again), &json!([])).unwrap();

        assert_eq!((again["createdCount"].clone(), again["updatedCount"].clone(), again["unchangedCount"].clone()), (json!(0), json!(0), json!(4)));
        assert_eq!((repeated["createdCount"].clone(), repeated["updatedCount"].clone()), (json!(0), json!(0)));
        assert_eq!(workspace.contacts_bytes(), before);
    }

    #[test]
    fn malformed_policies_are_refused_and_do_not_consume_the_token() {
        let workspace = workspace();
        let (_, preview) = workspace.previewed(&[CONFLICTING_ROW]);
        let token = token(&preview);
        let malformed = json!([{ "recordIndex": 0, "policy": "replace" }]);

        assert_eq!(workspace.counts(&token, &malformed).unwrap_err(), crate::import_merge::INVALID_POLICIES);
        assert_eq!(workspace.confirm(&token, &malformed).unwrap_err(), crate::import_merge::INVALID_POLICIES);

        assert!(workspace.confirm(&token, &overwrite(0)).is_ok());
    }

    #[test]
    fn a_file_without_valid_rows_previews_but_cannot_be_counted_or_confirmed() {
        let workspace = workspace();
        let before = workspace.contacts_bytes();
        let (_, preview) = workspace.previewed(&[INVALID_ROW]);
        assert_eq!(preview["validRowCount"], 0);
        assert_eq!(preview["invalidRowCount"], 1);

        assert_eq!(workspace.counts(&token(&preview), &json!([])).unwrap_err(), NOTHING_TO_IMPORT);
        assert_eq!(workspace.confirm(&token(&preview), &json!([])).unwrap_err(), NOTHING_TO_IMPORT);

        workspace.assert_untouched(&before);
    }

    #[test]
    fn a_rejected_file_changes_nothing_and_keeps_the_earlier_pending_preview() {
        let workspace = workspace();
        let before = workspace.contacts_bytes();
        let (_, preview) = workspace.previewed(&[NEW_ROW]);
        let broken = workspace.directory.join("broken.csv");
        fs::write(&broken, "type,displayName,legacyDesk\nperson,Ana,1\n").unwrap();
        let oversized = workspace.directory.join("big.csv");
        fs::write(&oversized, vec![b'a'; 5 * 1024 * 1024 + 1]).unwrap();

        assert!(workspace.preview(&broken).unwrap_err().contains("no pertenecen a la plantilla oficial"));
        assert_eq!(workspace.preview(&oversized).unwrap_err(), "El CSV supera el tamaño máximo permitido de 5 MB. Divide el archivo antes de importarlo.");
        assert_eq!(workspace.preview(&workspace.directory.join("missing.csv")).unwrap_err(), "No se pudo acceder al archivo seleccionado. Elige el archivo de nuevo y comprueba que no esté abierto en otro programa.");

        workspace.assert_untouched(&before);
        assert!(workspace.confirm(&token(&preview), &json!([])).is_ok());
    }

    #[test]
    fn a_confirmation_token_works_once() {
        let workspace = workspace();
        let (_, preview) = workspace.previewed(&[NEW_ROW]);

        workspace.confirm(&token(&preview), &json!([])).unwrap();

        assert_eq!(workspace.confirm(&token(&preview), &json!([])).unwrap_err(), STALE_IMPORT);
        assert_eq!(workspace.stored_records().len(), 2);
        assert_eq!(workspace.backups().len(), 1);
    }

    #[test]
    fn cancelling_leaves_data_unchanged_and_invalidates_the_token() {
        let workspace = workspace();
        let before = workspace.contacts_bytes();
        let (_, preview) = workspace.previewed(&[NEW_ROW]);

        cancel_import(&workspace.pending, &token(&preview));

        assert_eq!(workspace.confirm(&token(&preview), &json!([])).unwrap_err(), STALE_IMPORT);
        assert_eq!(workspace.counts(&token(&preview), &json!([])).unwrap_err(), STALE_IMPORT);
        workspace.assert_untouched(&before);
    }

    #[test]
    fn a_wrong_token_neither_imports_nor_discards_the_pending_preview() {
        let workspace = workspace();
        let (_, preview) = workspace.previewed(&[NEW_ROW]);

        let message = "La vista previa caducó o se sustituyó por otra. Vuelve a seleccionar el archivo.";
        assert_eq!(workspace.confirm("not-the-token", &json!([])).unwrap_err(), message);
        assert_eq!(workspace.counts("not-the-token", &json!([])).unwrap_err(), message);
        cancel_import(&workspace.pending, "not-the-token");

        assert!(workspace.confirm(&token(&preview), &json!([])).is_ok());
    }

    #[test]
    fn a_new_preview_replaces_the_previous_one() {
        let workspace = workspace();
        let (source, first) = workspace.previewed(&[NEW_ROW]);
        let second = workspace.preview(&source).unwrap();

        assert_ne!(token(&first), token(&second));
        assert_eq!(workspace.confirm(&token(&first), &json!([])).unwrap_err(), STALE_IMPORT);
        assert!(workspace.confirm(&token(&second), &json!([])).is_ok());
    }

    #[test]
    fn a_source_changed_after_the_preview_is_refused_without_changing_data() {
        let workspace = workspace();
        let before = workspace.contacts_bytes();
        let (_, preview) = workspace.previewed(&[NEW_ROW]);
        workspace.source("agenda.csv", &[NEW_ROW, "uci-3,person,Eva,UCI,333,"]);

        assert_eq!(workspace.confirm(&token(&preview), &json!([])).unwrap_err(), SOURCE_CHANGED);

        workspace.assert_untouched(&before);
    }

    #[test]
    fn an_expired_preview_is_refused_for_counts_and_confirmation() {
        let workspace = workspace();
        let before = workspace.contacts_bytes();
        let (_, preview) = workspace.previewed(&[NEW_ROW]);
        workspace.pending.0.lock().unwrap().as_mut().unwrap().created = Instant::now() - Duration::from_secs(5 * 60 + 1);

        assert_eq!(workspace.counts(&token(&preview), &json!([])).unwrap_err(), STALE_IMPORT);
        assert_eq!(workspace.confirm(&token(&preview), &json!([])).unwrap_err(), STALE_IMPORT);
        workspace.assert_untouched(&before);
    }

    #[test]
    fn a_preview_stays_valid_until_five_minutes_have_passed() {
        let workspace = workspace();
        let (_, preview) = workspace.previewed(&[NEW_ROW]);
        workspace.pending.0.lock().unwrap().as_mut().unwrap().created = Instant::now() - Duration::from_secs(5 * 60 - 30);

        assert!(workspace.confirm(&token(&preview), &json!([])).is_ok());
    }

    #[test]
    fn a_file_of_exactly_five_megabytes_is_previewed() {
        let workspace = workspace();
        let mut contents = format!("{HEADER}\n{NEW_ROW}\n").into_bytes();
        contents.resize(5 * 1024 * 1024, b'\n');
        let source = workspace.directory.join("exact.csv");
        fs::write(&source, contents).unwrap();

        assert_eq!(workspace.preview(&source).unwrap()["totalRowCount"], 1);
    }

    #[test]
    fn the_confirmation_uses_the_contacts_stored_at_that_moment() {
        let workspace = workspace();
        let (_, preview) = workspace.previewed(&[NEW_ROW]);
        assert_eq!(preview["conflictCount"], 0);
        let mut contacts: Value = serde_json::from_slice(&workspace.contacts_bytes()).unwrap();
        contacts["records"][0]["externalId"] = "uci-2".into();
        write_contacts(&workspace.paths.contacts_file_path, &contacts).unwrap();
        let before = workspace.contacts_bytes();

        let result = workspace.confirm(&token(&preview), &json!([])).unwrap();

        assert_eq!(result["conflictCount"], 1);
        assert_eq!(result["conflictPolicyCounts"], json!({ "merge-fields": 1 }));
        assert_ne!(workspace.contacts_bytes(), before);
    }

    #[test]
    fn a_failed_backup_stops_the_import_before_the_contacts_are_replaced() {
        let workspace = workspace();
        let before = workspace.contacts_bytes();
        let (_, preview) = workspace.previewed(&[NEW_ROW]);
        fs::remove_dir_all(&workspace.paths.backup_directory).unwrap();
        fs::write(&workspace.paths.backup_directory, "not a directory").unwrap();

        assert!(workspace.confirm(&token(&preview), &json!([])).is_err());

        assert_eq!(workspace.contacts_bytes(), before);
        assert!(workspace.audit_entries().is_empty());
    }

    /// Moves the contacts file out of the data directory, so the data directory
    /// (which holds the settings file) can be made read-only on its own.
    #[cfg(unix)]
    fn with_external_contacts(workspace: &Workspace) -> PathBuf {
        let external = workspace.directory.join("external");
        fs::create_dir_all(&external).unwrap();
        let contacts_path = external.join("contacts.json");
        fs::copy(&workspace.paths.contacts_file_path, &contacts_path).unwrap();
        let mut settings = read_settings(&workspace.paths.settings_file_path).unwrap();
        settings["dataFilePath"] = contacts_path.to_string_lossy().as_ref().into();
        settings["managedPaths"]["dataFilePath"] = false.into();
        write_settings(&workspace.paths.settings_file_path, &settings).unwrap();
        contacts_path
    }

    /// A process running as root ignores the mode bits, so there is nothing to observe.
    #[cfg(unix)]
    fn mode_bits_enforced(directory: &Path) -> bool {
        fs::File::create(directory.join(".probe")).is_err()
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_write_leaves_the_stored_contacts_as_they_were() {
        use std::os::unix::fs::PermissionsExt;

        let workspace = workspace();
        let contacts_path = with_external_contacts(&workspace);
        let external = contacts_path.parent().unwrap().to_owned();
        let before = fs::read(&contacts_path).unwrap();
        let (_, preview) = workspace.previewed(&[NEW_ROW]);
        fs::set_permissions(&external, fs::Permissions::from_mode(0o500)).unwrap();
        let enforced = mode_bits_enforced(&external);

        let result = workspace.confirm_detailed(&token(&preview), &json!([]));

        fs::set_permissions(&external, fs::Permissions::from_mode(0o700)).unwrap();
        if !enforced {
            eprintln!("SKIPPED a_failed_write_leaves_the_stored_contacts_as_they_were: directory mode bits are not enforced for this user");
            return;
        }
        let error = result.unwrap_err();
        assert!(!error.data_changed);
        assert!(!error.message.is_empty() && error.message != IMPORT_APPLIED_NOT_RECORDED);
        assert_eq!(fs::read(&contacts_path).unwrap(), before);
        assert!(workspace.audit_entries().is_empty());
        assert!(read_settings(&workspace.paths.settings_file_path).unwrap().get("lastImportedAt").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn a_failed_settings_write_after_the_contacts_are_stored_still_returns_the_new_data() {
        use std::os::unix::fs::PermissionsExt;

        let workspace = workspace();
        let contacts_path = with_external_contacts(&workspace);
        let (_, preview) = workspace.previewed(&[NEW_ROW]);
        let data_directory = workspace.paths.data_directory.clone();
        fs::set_permissions(&data_directory, fs::Permissions::from_mode(0o500)).unwrap();
        let enforced = mode_bits_enforced(&data_directory);

        let result = workspace.confirm_detailed(&token(&preview), &json!([]));

        fs::set_permissions(&data_directory, fs::Permissions::from_mode(0o700)).unwrap();
        if !enforced {
            eprintln!("SKIPPED a_failed_settings_write_after_the_contacts_are_stored_still_returns_the_new_data: directory mode bits are not enforced for this user");
            return;
        }
        let result = result.unwrap();
        assert_eq!(result["recordFailed"], true);
        assert_eq!(result["createdCount"], 1);
        assert_eq!(result["contacts"]["records"].as_array().unwrap().len(), 2);
        let stored: Value = serde_json::from_slice(&fs::read(&contacts_path).unwrap()).unwrap();
        assert_eq!(stored["records"].as_array().unwrap().len(), 2);
        assert!(read_settings(&workspace.paths.settings_file_path).unwrap().get("lastImportedAt").is_none());
    }

    #[test]
    fn previewing_leaves_stale_settings_untouched() {
        let workspace = workspace();
        let source = workspace.source("agenda.csv", &[NEW_ROW]);
        let before = crate::contacts_settings::stale_settings::make_stale(&workspace.paths);

        workspace.preview(&source).unwrap();

        before.assert_untouched(&workspace.paths);
    }

    #[test]
    fn resolving_counts_leaves_stale_settings_untouched() {
        let workspace = workspace();
        let (_, preview) = workspace.previewed(&[NEW_ROW]);
        let before = crate::contacts_settings::stale_settings::make_stale(&workspace.paths);

        workspace.counts(&token(&preview), &json!([])).unwrap();

        before.assert_untouched(&workspace.paths);
    }
}
