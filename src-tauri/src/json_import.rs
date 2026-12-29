//! JSON dataset import: validate a picked file, hold the parsed result behind a
//! token, and apply it only on confirmation.

use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::{
    audit_log::AuditLog,
    backups, beepers,
    contacts_settings::{
        self, check_bounded_structure, parse_contacts_bytes, validated_settings, BoundsViolation, MAX_JSON_DEPTH, MAX_JSON_FILE_SIZE_BYTES,
    },
    data_paths::ManagedPaths,
    imessage_import::{convert_imessage_export, validated_imessage},
    EditCount,
};

const MAX_BEEPER_IMPORT_ROWS: usize = 5000;
const PENDING_IMPORT_TTL: Duration = Duration::from_secs(5 * 60);
pub(crate) const BEEPERS_BACKUP_PREFIX: &str = "beepers-before-import-";
const SETTINGS_BACKUP_PREFIX: &str = "settings-before-import-";
const COMBINED_FORMAT: &str = "hospiagenda-data";
const COMBINED_VERSION: &str = "1.0.0";
pub(crate) const INVALID_STRUCTURE: &str = "El archivo JSON no contiene contactos, buscas ni configuración de HospiAgenda. Elige otro archivo.";
const SOURCE_ACCESS: &str = "No se pudo acceder al archivo seleccionado. Elige el archivo de nuevo y comprueba que no esté abierto en otro programa.";
const STALE_IMPORT: &str = "La vista previa caducó o se sustituyó por otra. Vuelve a seleccionar el archivo.";
const SOURCE_CHANGED: &str = "El archivo seleccionado cambió después de la vista previa. Vuelve a seleccionar el archivo.";
const INVALID_JSON: &str = "El archivo no es un JSON válido. Elige otro archivo.";
const ROLLBACK_FAILED: &str = "No se pudo importar el archivo y los buscas pueden haber quedado incompletos. Restaura la última copia de seguridad en Configuración.";
const TOO_MANY_FIELDS: &str = "El archivo JSON contiene demasiados campos para procesarlo de forma segura. Elige otro archivo.";

fn too_large() -> String {
    format!("El archivo JSON supera el tamaño máximo permitido de {} MB.", MAX_JSON_FILE_SIZE_BYTES / (1024 * 1024))
}

fn too_deep() -> String {
    format!("El archivo JSON supera el límite seguro de {MAX_JSON_DEPTH} niveles anidados.")
}

static TOKEN_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JsonKind {
    Combined,
    Contacts,
    Beepers,
    ImessageBeepers,
    Settings,
}

#[derive(Debug)]
pub struct ParsedJson {
    pub kind: JsonKind,
    pub data: Value,
}

struct PendingJsonImport {
    token: String,
    source_path: PathBuf,
    file_name: String,
    fingerprint: String,
    parsed: ParsedJson,
    created: Instant,
}

/// The app has one window, so one preview at a time can be pending; a new
/// preview replaces the previous one.
///
/// Electron also clears a pending import when its renderer navigates or is
/// destroyed. Here the single slot lives until it is confirmed, cancelled,
/// replaced by the next preview, or expires after `PENDING_IMPORT_TTL`. The
/// difference is harmless: the token still has to match and the source file
/// is re-checked on confirmation.
#[derive(Default)]
pub struct PendingJsonImports(Mutex<Option<PendingJsonImport>>);

pub fn parse_json_import(contents: &[u8]) -> Result<ParsedJson, String> {
    if contents.len() > MAX_JSON_FILE_SIZE_BYTES {
        return Err(too_large());
    }
    let raw: Value = serde_json::from_slice(contents).map_err(|error| {
        // serde_json refuses to nest past its own recursion limit; that is the
        // same "too deep" condition the bounds check reports for smaller depths.
        if error.is_syntax() && error.to_string().starts_with("recursion limit exceeded") {
            too_deep()
        } else {
            INVALID_JSON.to_owned()
        }
    })?;
    check_bounded_structure(&raw).map_err(|violation| match violation {
        BoundsViolation::TooDeep => too_deep(),
        BoundsViolation::TooManyItems | BoundsViolation::TooManyFields => TOO_MANY_FIELDS.to_owned(),
    })?;

    if let Some(data) = validated_combined(&raw) {
        return Ok(ParsedJson { kind: JsonKind::Combined, data });
    }
    if let Some(data) = validated_contacts(&raw) {
        return Ok(ParsedJson { kind: JsonKind::Contacts, data });
    }
    if let Ok(data) = beepers::validated_dataset(&raw) {
        return Ok(ParsedJson { kind: JsonKind::Beepers, data });
    }
    if let Some(data) = validated_imessage(&raw) {
        return Ok(ParsedJson { kind: JsonKind::ImessageBeepers, data });
    }
    if let Ok(data) = validated_settings(&raw, "import.json") {
        return Ok(ParsedJson { kind: JsonKind::Settings, data });
    }
    Err(INVALID_STRUCTURE.to_owned())
}

fn validated_contacts(value: &Value) -> Option<Value> {
    let bytes = serde_json::to_vec(value).ok()?;
    parse_contacts_bytes(&bytes, Path::new("import.json")).ok()
}

fn validated_combined(value: &Value) -> Option<Value> {
    let object = value.as_object()?;
    let allowed = ["format", "version", "exportedAt", "contacts", "beepers"];
    if object.len() != allowed.len() || object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return None;
    }
    if object.get("format")?.as_str()? != COMBINED_FORMAT || object.get("version")?.as_str()? != COMBINED_VERSION {
        return None;
    }
    let exported_at = object.get("exportedAt")?.as_str()?;
    if !contacts_settings::is_rfc3339_without_leap_second(exported_at) {
        return None;
    }
    let contacts = validated_contacts(object.get("contacts")?)?;
    let beepers = beepers::validated_dataset(object.get("beepers")?).ok()?;
    Some(json!({
        "format": COMBINED_FORMAT,
        "version": COMBINED_VERSION,
        "exportedAt": exported_at,
        "contacts": contacts,
        "beepers": beepers,
    }))
}

pub(crate) fn sha256_hex(input: &[u8]) -> String {
    Sha256::digest(input).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn text_field(value: &Value, field: &str) -> String {
    value[field].as_str().unwrap_or_default().to_owned()
}

/// Fields of the removed hidden-phone behaviour. Old data may still carry them;
/// they are read and ignored, and no import writes them.
const LEGACY_PHONE_FLAGS: [&str; 2] = ["confidential", "noPatientSharing"];

/// Drops the legacy flags from a phone and from its external numbers.
pub(crate) fn strip_legacy_phone_flags(phone: &mut Value) {
    fn strip(entry: &mut Value) {
        if let Some(fields) = entry.as_object_mut() {
            for flag in LEGACY_PHONE_FLAGS {
                fields.remove(flag);
            }
        }
    }
    strip(phone);
    if let Some(external_numbers) = phone.get_mut("externalNumbers").and_then(Value::as_array_mut) {
        external_numbers.iter_mut().for_each(strip);
    }
}

fn merge_duplicate_phone(existing: &mut Map<String, Value>, phone: &Map<String, Value>) {
    let mut external: Vec<(String, Value)> = Vec::new();
    let sources = [existing.get("externalNumbers"), phone.get("externalNumbers")];
    for entry in sources.iter().filter_map(|entry| entry.and_then(Value::as_array)).flatten() {
        let number = text_field(entry, "number");
        let normalized = crate::normalized_phone(&number);
        let key = if normalized.is_empty() { number.trim().to_lowercase() } else { normalized };
        if !external.iter().any(|(existing_key, _)| *existing_key == key) {
            external.push((key, entry.clone()));
        }
    }

    let mut notes: Vec<(String, String)> = Vec::new();
    for note in [existing.get("notes"), phone.get("notes")].into_iter().flatten().filter_map(Value::as_str) {
        let trimmed = note.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        match notes.iter_mut().find(|(existing_key, _)| *existing_key == key) {
            Some((_, value)) => *value = trimmed.to_owned(),
            None => notes.push((key, trimmed.to_owned())),
        }
    }

    for field in ["label", "extension"] {
        let existing_value = existing.get(field).and_then(Value::as_str).filter(|value| !value.is_empty());
        let chosen = existing_value.or_else(|| phone.get(field).and_then(Value::as_str).filter(|value| !value.is_empty()));
        match chosen {
            Some(value) => existing.insert(field.to_owned(), Value::String(value.to_owned())),
            None => existing.remove(field),
        };
    }
    let primary = existing.get("isPrimary").and_then(Value::as_bool).unwrap_or(false) || phone.get("isPrimary").and_then(Value::as_bool).unwrap_or(false);
    existing.insert("isPrimary".to_owned(), Value::Bool(primary));
    let joined = notes.into_iter().map(|(_, note)| note).collect::<Vec<_>>().join(" | ");
    if joined.is_empty() {
        existing.remove("notes");
    } else {
        existing.insert("notes".to_owned(), Value::String(joined));
    }
    if external.is_empty() {
        existing.remove("externalNumbers");
    } else {
        existing.insert("externalNumbers".to_owned(), Value::Array(external.into_iter().map(|(_, entry)| entry).collect()));
    }
}

/// Merges phones that share a number and extension, then labels the rest sequentially.
pub fn deduplicate_phone_methods(dataset: &Value) -> Value {
    let mut dataset = dataset.clone();
    let Some(records) = dataset["records"].as_array_mut() else { return dataset };
    for record in records {
        let Some(phones) = record.pointer_mut("/contactMethods/phones").and_then(Value::as_array_mut) else { continue };
        let mut deduped = dedupe_phones(std::mem::take(phones));
        label_phones_sequentially(&mut deduped);
        *phones = deduped;
    }
    dataset
}

/// Merges phones that share a number and extension into the first of them.
pub(crate) fn dedupe_phones(phones: Vec<Value>) -> Vec<Value> {
    let mut deduped: Vec<Value> = Vec::new();
    let mut index_by_key: HashMap<String, usize> = HashMap::new();
    for mut phone in phones {
        strip_legacy_phone_flags(&mut phone);
        let number = crate::normalized_phone(phone["number"].as_str().unwrap_or_default());
        if number.is_empty() {
            deduped.push(phone);
            continue;
        }
        let key = format!("{number}|{}", crate::normalized_phone(phone["extension"].as_str().unwrap_or_default()));
        match index_by_key.get(&key) {
            None => {
                index_by_key.insert(key, deduped.len());
                deduped.push(phone);
            }
            Some(&index) => {
                if let (Some(existing), Some(incoming)) = (deduped[index].as_object_mut(), phone.as_object()) {
                    merge_duplicate_phone(existing, incoming);
                }
            }
        }
    }
    deduped
}

pub(crate) fn label_phones_sequentially(phones: &mut [Value]) {
    for (index, phone) in phones.iter_mut().enumerate() {
        phone["label"] = Value::String(format!("Número {}", index + 1));
    }
}

fn imported_beeper_total(dataset: &Value) -> usize {
    ["records", "importedRecords"].iter().map(|field| dataset[*field].as_array().map_or(0, Vec::len)).sum()
}

fn count_of(value: &Value, field: &str) -> usize {
    value[field].as_array().map_or(0, Vec::len)
}

pub(crate) fn source_name(path: &Path) -> String {
    path.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}

/// Reads the file the user picked. Like the Electron flow it follows symlinks
/// (the user chose this path), but it still requires a regular file within the size limit.
pub(crate) fn read_source(path: &Path) -> Result<Vec<u8>, String> {
    read_source_up_to(path, MAX_JSON_FILE_SIZE_BYTES, too_large)
}

/// `read_source` with the size limit and the message of the calling import flow.
pub(crate) fn read_source_up_to(path: &Path, maximum_bytes: usize, too_large: fn() -> String) -> Result<Vec<u8>, String> {
    let access = |_: io::Error| SOURCE_ACCESS.to_owned();
    // Checked before opening so a FIFO or device cannot block the open.
    if !fs::metadata(path).map_err(access)?.is_file() {
        return Err(SOURCE_ACCESS.to_owned());
    }
    let file = File::open(path).map_err(access)?;
    if !file.metadata().map_err(access)?.is_file() {
        return Err(SOURCE_ACCESS.to_owned());
    }
    let mut contents = Vec::new();
    file.take(maximum_bytes as u64 + 1).read_to_end(&mut contents).map_err(access)?;
    if contents.len() > maximum_bytes {
        return Err(too_large());
    }
    Ok(contents)
}

/// A staleness guard that tells one preview from the next. It is not a secret:
/// the renderer can already call every import command.
pub(crate) fn new_token() -> String {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
    let sequence = TOKEN_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    sha256_hex(format!("{nanos}-{sequence}-{}", std::process::id()).as_bytes())[..32].to_owned()
}

fn preview_value(parsed: &ParsedJson, token: &str, file_name: &str, paths: &ManagedPaths) -> Value {
    let current_contacts = contacts_settings::read_configured_contacts_without_writing(paths).ok().map(|contacts| count_of(&contacts, "records"));
    let current_beepers = beepers::read_dataset(paths).ok().map(|dataset| imported_beeper_total(&dataset));
    let base = |detected: &str| json!({ "importToken": token, "fileName": file_name, "detectedType": detected });
    let mut preview = match parsed.kind {
        JsonKind::Contacts => base("contacts"),
        JsonKind::Combined => base("combined"),
        JsonKind::Beepers | JsonKind::ImessageBeepers => base("beepers"),
        JsonKind::Settings => base("settings"),
    };
    let data = &parsed.data;
    match parsed.kind {
        JsonKind::Contacts => {
            preview["recordCount"] = count_of(data, "records").into();
            preview["currentRecordCount"] = json!(current_contacts);
        }
        JsonKind::Combined => {
            preview["recordCount"] = count_of(&data["contacts"], "records").into();
            preview["beeperRecordCount"] = count_of(&data["beepers"], "records").into();
            preview["importedBeeperRecordCount"] = count_of(&data["beepers"], "importedRecords").into();
            preview["teamCount"] = count_of(&data["beepers"], "teams").into();
            preview["currentRecordCount"] = json!(current_contacts);
            preview["currentBeeperRecordCount"] = json!(current_beepers);
        }
        JsonKind::Beepers => {
            preview["recordCount"] = count_of(data, "records").into();
            preview["importedBeeperRecordCount"] = count_of(data, "importedRecords").into();
            preview["teamCount"] = count_of(data, "teams").into();
            preview["currentBeeperRecordCount"] = json!(current_beepers);
        }
        JsonKind::ImessageBeepers => {
            let active = data["datos"]["usuarios"].as_array().map_or(0, |users| users.iter().filter(|user| user["textEnabled"] == Value::Bool(true)).count());
            preview["recordCount"] = 0.into();
            preview["importedBeeperRecordCount"] = active.into();
            preview["teamCount"] = count_of(&data["datos"], "equipos").into();
            preview["currentBeeperRecordCount"] = json!(current_beepers);
        }
        JsonKind::Settings => {}
    }
    preview
}

/// Previews a picked file by extension. Only JSON is handled here: CSV is
/// routed to `tabular_import` before this is called, and any other extension
/// is reported back.
pub fn preview_selected_file(paths: &ManagedPaths, pending: &PendingJsonImports, source_path: &Path) -> Result<Value, String> {
    let extension = source_path.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "json" => preview_json_file(paths, pending, source_path),
        _ => Ok(json!({ "kind": "unsupported-extension", "extension": extension })),
    }
}

/// Parses and validates a picked JSON file and holds it until it is confirmed or cancelled.
pub fn preview_json_file(paths: &ManagedPaths, pending: &PendingJsonImports, source_path: &Path) -> Result<Value, String> {
    let contents = read_source(source_path)?;
    let parsed = parse_json_import(&contents)?;
    let token = new_token();
    let file_name = source_name(source_path);
    let preview = preview_value(&parsed, &token, &file_name, paths);
    let mut slot = pending.0.lock().map_err(|_| "pending import state is unavailable".to_owned())?;
    *slot = Some(PendingJsonImport {
        token,
        source_path: source_path.to_path_buf(),
        file_name,
        fingerprint: sha256_hex(&contents),
        parsed,
        created: Instant::now(),
    });
    Ok(json!({ "kind": "json-preview", "preview": preview }))
}

/// The token of the staged import, if any.
#[cfg(test)]
pub fn pending_token(pending: &PendingJsonImports) -> Option<String> {
    pending.0.lock().ok().and_then(|slot| slot.as_ref().map(|import| import.token.clone()))
}

pub fn cancel_json_import(pending: &PendingJsonImports, token: &str) {
    if let Ok(mut slot) = pending.0.lock() {
        if slot.as_ref().is_some_and(|current| current.token == token) {
            *slot = None;
        }
    }
}

/// Consumes the pending import for `token` and applies it. The pending entry is
/// removed first so a failed confirmation is never replayed.
pub fn confirm_json_import(
    paths: &ManagedPaths,
    pending: &PendingJsonImports,
    token: &str,
    audit_log: &Mutex<AuditLog>,
    edit_count: &EditCount,
) -> Result<Value, String> {
    let import = {
        let mut slot = pending.0.lock().map_err(|_| "pending import state is unavailable".to_owned())?;
        match slot.take() {
            Some(import) if import.token == token => import,
            Some(other) => {
                *slot = Some(other);
                return Err(STALE_IMPORT.to_owned());
            }
            None => return Err(STALE_IMPORT.to_owned()),
        }
    };
    if import.created.elapsed() > PENDING_IMPORT_TTL {
        return Err(STALE_IMPORT.to_owned());
    }
    if sha256_hex(&read_source(&import.source_path)?) != import.fingerprint {
        return Err(SOURCE_CHANGED.to_owned());
    }
    apply_parsed_json(paths, &import.parsed, &import.file_name, audit_log, edit_count)
}

pub fn apply_parsed_json(
    paths: &ManagedPaths,
    parsed: &ParsedJson,
    file_name: &str,
    audit_log: &Mutex<AuditLog>,
    edit_count: &EditCount,
) -> Result<Value, String> {
    match parsed.kind {
        JsonKind::Contacts => apply_contacts(paths, &parsed.data, file_name, audit_log),
        JsonKind::Combined => apply_combined(paths, &parsed.data, file_name, audit_log),
        JsonKind::Beepers => apply_beepers(paths, &parsed.data),
        JsonKind::ImessageBeepers => apply_beepers(paths, &convert_imessage_export(&parsed.data)?),
        JsonKind::Settings => apply_settings(paths, &parsed.data, edit_count),
    }
}

fn record_import(paths: &ManagedPaths, settings: &Value, audit_log: &Mutex<AuditLog>, records_affected: usize, file_name: &str) -> Result<Value, String> {
    let now = backups::format_rfc3339(SystemTime::now());
    crate::append_audit_at(audit_log, paths, settings, "dataset-replace", records_affected, Some(file_name), &now);
    let mut updated = settings.clone();
    updated["lastImportedAt"] = Value::String(now);
    contacts_settings::write_settings(&paths.settings_file_path, &updated).map_err(|error| error.to_string())?;
    Ok(updated)
}

fn apply_contacts(paths: &ManagedPaths, contacts: &Value, file_name: &str, audit_log: &Mutex<AuditLog>) -> Result<Value, String> {
    let contacts = deduplicate_phone_methods(contacts);
    let settings = contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())?;
    backups::create_backup(paths).map_err(|error| error.to_string())?;
    crate::write_configured_contacts(paths, &contacts)?;
    let stored = contacts_settings::read_configured_contacts(paths).map_err(|error| error.to_string())?;
    let settings = record_import(paths, &settings, audit_log, count_of(&stored, "records"), file_name)?;
    let result = crate::import_result_value(stored, &settings)?;
    Ok(json!({ "kind": "contacts-import", "result": result }))
}

fn beepers_over_limit(dataset: &Value) -> Result<(), String> {
    if imported_beeper_total(dataset) > MAX_BEEPER_IMPORT_ROWS {
        return Err(format!("El archivo supera el límite máximo de {MAX_BEEPER_IMPORT_ROWS} buscas."));
    }
    Ok(())
}

fn back_up_beepers(paths: &ManagedPaths, current: &Value) -> Result<(), String> {
    let contents = serde_json::to_vec_pretty(current).map_err(|_| "cannot serialize beepers JSON".to_owned())?;
    backups::create_prefixed_backup(paths, BEEPERS_BACKUP_PREFIX, &contents).map(|_| ()).map_err(|error| error.to_string())
}

fn apply_beepers(paths: &ManagedPaths, dataset: &Value) -> Result<Value, String> {
    let dataset = beepers::validated_dataset(dataset).map_err(|_| INVALID_STRUCTURE.to_owned())?;
    beepers_over_limit(&dataset)?;
    let current = beepers::read_dataset(paths)?;
    back_up_beepers(paths, &current)?;
    beepers::write_dataset(paths, &dataset)?;
    Ok(json!({
        "kind": "beepers-import",
        "recordCount": count_of(&dataset, "records"),
        "importedRecordCount": count_of(&dataset, "importedRecords"),
    }))
}

fn apply_combined(paths: &ManagedPaths, envelope: &Value, file_name: &str, audit_log: &Mutex<AuditLog>) -> Result<Value, String> {
    apply_combined_with(paths, envelope, file_name, audit_log, |dataset| beepers::write_dataset(paths, dataset))
}

/// `write_beepers` is a seam so tests can make the rollback write fail.
fn apply_combined_with<W>(
    paths: &ManagedPaths,
    envelope: &Value,
    file_name: &str,
    audit_log: &Mutex<AuditLog>,
    mut write_beepers: W,
) -> Result<Value, String>
where
    W: FnMut(&Value) -> Result<(), String>,
{
    let beepers_dataset = beepers::validated_dataset(&envelope["beepers"]).map_err(|_| INVALID_STRUCTURE.to_owned())?;
    beepers_over_limit(&beepers_dataset)?;
    let contacts = deduplicate_phone_methods(&envelope["contacts"]);
    let settings = contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())?;
    let current_beepers = beepers::read_dataset(paths)?;

    back_up_beepers(paths, &current_beepers)?;
    backups::create_backup(paths).map_err(|error| error.to_string())?;
    write_beepers(&beepers_dataset)?;
    if let Err(import_error) = crate::write_configured_contacts(paths, &contacts) {
        return Err(match write_beepers(&current_beepers) {
            Ok(()) => import_error,
            // The raw causes stay out of the message: it reaches the user.
            Err(_) => ROLLBACK_FAILED.to_owned(),
        });
    }

    let stored = contacts_settings::read_configured_contacts(paths).map_err(|error| error.to_string())?;
    let settings = record_import(paths, &settings, audit_log, count_of(&stored, "records"), file_name)?;
    let mut result = crate::import_result_value(stored, &settings)?;
    result["beeperRecordCount"] = count_of(&beepers_dataset, "records").into();
    result["importedBeeperRecordCount"] = count_of(&beepers_dataset, "importedRecords").into();
    Ok(json!({ "kind": "combined-import", "result": result }))
}

fn apply_settings(paths: &ManagedPaths, imported: &Value, edit_count: &EditCount) -> Result<Value, String> {
    let current = contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())?;
    let current_bytes = serde_json::to_vec_pretty(&current).map_err(|_| "cannot serialize settings JSON".to_owned())?;
    backups::create_prefixed_backup(paths, SETTINGS_BACKUP_PREFIX, &current_bytes).map_err(|error| error.to_string())?;

    // The imported file never moves the data or backup locations, and it never
    // rewrites the last-import watermark.
    let mut editable = json!({
        "editorName": imported["editorName"],
        "dataFilePath": paths.contacts_file_path,
        "backupDirectoryPath": paths.backup_directory,
        "ui": imported["ui"],
    });
    if let Some(last_imported_at) = current.get("lastImportedAt") {
        editable["lastImportedAt"] = last_imported_at.clone();
    }
    let saved = crate::save_settings_and_reset_edit_count_at_paths(paths, &editable, edit_count)?;
    Ok(json!({ "kind": "settings-import", "settings": saved }))
}

#[cfg(test)]
mod tests {
    use std::{fs, sync::atomic::AtomicU64};

    use super::*;
    use crate::{
        audit_log::AuditLog,
        contacts_settings::{default_contacts, default_settings, read_settings, write_contacts, write_settings, MAX_DATASET_RECORDS},
        data_paths::managed_paths,
    };

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct Workspace {
        directory: PathBuf,
        paths: ManagedPaths,
        pending: PendingJsonImports,
        audit_log: Mutex<AuditLog>,
        edit_count: EditCount,
    }

    impl Drop for Workspace {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.directory);
        }
    }

    fn workspace() -> Workspace {
        let directory = std::env::temp_dir().join(format!("hospiagenda-json-import-{}-{}", std::process::id(), SEQUENCE.fetch_add(1, Ordering::Relaxed)));
        let paths = managed_paths(&directory.join("app"));
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::create_dir_all(&paths.backup_directory).unwrap();
        write_contacts(&paths.contacts_file_path, &default_contacts()).unwrap();
        write_settings(&paths.settings_file_path, &default_settings(&paths)).unwrap();
        Workspace { directory, paths, pending: PendingJsonImports::default(), audit_log: Mutex::new(AuditLog::new()), edit_count: EditCount(Mutex::new(0)) }
    }

    impl Workspace {
        fn source(&self, name: &str, contents: &Value) -> PathBuf {
            let path = self.directory.join(name);
            fs::write(&path, serde_json::to_vec(contents).unwrap()).unwrap();
            path
        }

        fn preview(&self, source: &Path) -> Result<Value, String> {
            preview_json_file(&self.paths, &self.pending, source)
        }

        fn confirm(&self, token: &str) -> Result<Value, String> {
            confirm_json_import(&self.paths, &self.pending, token, &self.audit_log, &self.edit_count)
        }

        fn backups_with_prefix(&self, prefix: &str) -> usize {
            fs::read_dir(&self.paths.backup_directory).unwrap().filter(|entry| entry.as_ref().unwrap().file_name().to_string_lossy().starts_with(prefix)).count()
        }

        fn backup_contents(&self, prefix: &str) -> Vec<Vec<u8>> {
            let mut files = fs::read_dir(&self.paths.backup_directory)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .filter(|path| path.file_name().unwrap().to_string_lossy().starts_with(prefix))
                .collect::<Vec<_>>();
            files.sort();
            files.into_iter().map(|path| fs::read(path).unwrap()).collect()
        }

        fn audit_entries(&self) -> Vec<Value> {
            self.audit_log.lock().unwrap().read_entries(&self.paths).unwrap()
        }

        fn stored_contacts(&self) -> Value {
            serde_json::from_slice(&fs::read(&self.paths.contacts_file_path).unwrap()).unwrap()
        }
    }

    fn token(preview: &Value) -> String {
        preview["preview"]["importToken"].as_str().unwrap().to_owned()
    }

    fn contacts_with_one_record() -> Value {
        let mut contacts = default_contacts();
        let first = contacts["records"][0].clone();
        contacts["records"] = json!([first]);
        contacts["metadata"]["recordCount"] = 1.into();
        contacts
    }

    fn combined_envelope() -> Value {
        json!({
            "format": "hospiagenda-data", "version": "1.0.0", "exportedAt": "2026-01-01T00:00:00.000Z",
            "contacts": contacts_with_one_record(), "beepers": beepers_dataset()
        })
    }

    fn beepers_dataset() -> Value {
        json!({
            "version": "1.0.0",
            "records": [{ "id": "bsc_0000000a", "deviceNumber": "1234", "assignedTo": "Ana", "department": "UCI", "role": "MEDICA", "shift": "mañana" }],
            "importedRecords": [],
            "teams": [],
            "teamMemberships": []
        })
    }

    fn imessage_export() -> Value {
        json!({ "datos": {
            "usuarios": [{ "id": "user-1", "displayId": "7001", "department": "Rayos", "firstName": "Ana", "textEnabled": true }],
            "equipos": [{ "id": "team-1", "displayId": "9001", "name": "Equipo UCI" }],
            "teamMemberships": [{ "teamId": "team-1", "userId": "user-1" }]
        }})
    }

    fn settings_import() -> Value {
        json!({ "editorName": "Marta", "dataFilePath": "<managed-by-app>", "backupDirectoryPath": "<managed-by-app>", "ui": { "showInactiveByDefault": true } })
    }

    fn kind_of(value: &Value) -> Result<JsonKind, String> {
        parse_json_import(&serde_json::to_vec(value).unwrap()).map(|parsed| parsed.kind)
    }

    #[test]
    fn classifies_every_supported_format_without_mixing_them() {
        let combined = json!({
            "format": "hospiagenda-data", "version": "1.0.0", "exportedAt": "2026-01-01T00:00:00.000Z",
            "contacts": contacts_with_one_record(), "beepers": beepers_dataset()
        });

        assert_eq!(kind_of(&combined), Ok(JsonKind::Combined));
        assert_eq!(kind_of(&contacts_with_one_record()), Ok(JsonKind::Contacts));
        assert_eq!(kind_of(&beepers_dataset()), Ok(JsonKind::Beepers));
        assert_eq!(kind_of(&imessage_export()), Ok(JsonKind::ImessageBeepers));
        assert_eq!(kind_of(&settings_import()), Ok(JsonKind::Settings));
    }

    #[test]
    fn rejects_unknown_malformed_oversized_and_deeply_nested_files() {
        assert_eq!(kind_of(&json!({ "hello": "world" })), Err(INVALID_STRUCTURE.to_owned()));
        assert_eq!(parse_json_import(b"{ nope").unwrap_err(), INVALID_JSON);
        assert_eq!(parse_json_import(&vec![b' '; 10 * 1024 * 1024 + 1]).unwrap_err(), "El archivo JSON supera el tamaño máximo permitido de 10 MB.");
        let nested = format!("{}1{}", "[".repeat(25), "]".repeat(25));
        assert_eq!(parse_json_import(nested.as_bytes()).unwrap_err(), too_deep());
    }

    #[test]
    fn rejects_a_combined_envelope_with_an_unexpected_field() {
        let combined = json!({
            "format": "hospiagenda-data", "version": "1.0.0", "exportedAt": "2026-01-01T00:00:00.000Z",
            "contacts": contacts_with_one_record(), "beepers": beepers_dataset(), "extra": true
        });

        assert_eq!(kind_of(&combined), Err(INVALID_STRUCTURE.to_owned()));
    }

    #[test]
    fn preview_reports_counts_and_changes_nothing() {
        let workspace = workspace();
        let before = fs::read(&workspace.paths.contacts_file_path).unwrap();
        let source = workspace.source("agenda.json", &contacts_with_one_record());

        let preview = workspace.preview(&source).unwrap();

        assert_eq!(preview["kind"], "json-preview");
        assert_eq!(preview["preview"]["detectedType"], "contacts");
        assert_eq!(preview["preview"]["fileName"], "agenda.json");
        assert_eq!(preview["preview"]["recordCount"], 1);
        assert_eq!(preview["preview"]["currentRecordCount"], default_contacts()["records"].as_array().unwrap().len());
        assert_eq!(fs::read(&workspace.paths.contacts_file_path).unwrap(), before);
        assert_eq!(workspace.backups_with_prefix(""), 0);
    }

    #[test]
    fn an_invalid_file_leaves_data_unchanged_and_keeps_the_earlier_pending_preview() {
        let workspace = workspace();
        let before = fs::read(&workspace.paths.contacts_file_path).unwrap();
        let valid = workspace.source("agenda.json", &contacts_with_one_record());
        let invalid = workspace.source("bad.json", &json!({ "records": "nope" }));
        let token = token(&workspace.preview(&valid).unwrap());

        assert_eq!(workspace.preview(&invalid).unwrap_err(), INVALID_STRUCTURE);

        assert_eq!(fs::read(&workspace.paths.contacts_file_path).unwrap(), before);
        assert_eq!(workspace.confirm(&token).unwrap()["kind"], "contacts-import");
    }

    #[test]
    fn confirming_contacts_replaces_the_dataset_after_a_backup_and_records_the_import() {
        let workspace = workspace();
        let before = fs::read(&workspace.paths.contacts_file_path).unwrap();
        let source = workspace.source("agenda.json", &contacts_with_one_record());
        let token = token(&workspace.preview(&source).unwrap());

        let result = workspace.confirm(&token).unwrap();

        assert_eq!(result["kind"], "contacts-import");
        assert_eq!(result["result"]["recordCount"], 1);
        assert_eq!(result["result"]["contacts"], workspace.stored_contacts());
        assert_eq!(workspace.stored_contacts()["records"].as_array().unwrap().len(), 1);
        assert_eq!(workspace.backup_contents("contacts-"), vec![before]);
        let watermark = read_settings(&workspace.paths.settings_file_path).unwrap()["lastImportedAt"].clone();
        assert!(watermark.is_string());
        assert_eq!(result["result"]["settings"]["lastImportedAt"], watermark);
        let entries = workspace.audit_entries();
        assert_eq!(entries.last().unwrap()["action"], "dataset-replace");
        assert_eq!(entries.last().unwrap()["importSource"], "agenda.json");
        assert_eq!(entries.last().unwrap()["recordsAffected"], 1);
        assert_eq!(entries.last().unwrap()["timestamp"], watermark);
    }

    #[test]
    fn a_confirmation_token_works_once() {
        let workspace = workspace();
        let source = workspace.source("agenda.json", &contacts_with_one_record());
        let token = token(&workspace.preview(&source).unwrap());

        workspace.confirm(&token).unwrap();

        assert_eq!(workspace.confirm(&token).unwrap_err(), STALE_IMPORT);
    }

    #[test]
    fn cancelling_leaves_data_unchanged_and_invalidates_the_token() {
        let workspace = workspace();
        let before = fs::read(&workspace.paths.contacts_file_path).unwrap();
        let source = workspace.source("agenda.json", &contacts_with_one_record());
        let token = token(&workspace.preview(&source).unwrap());

        cancel_json_import(&workspace.pending, &token);

        assert_eq!(workspace.confirm(&token).unwrap_err(), STALE_IMPORT);
        assert_eq!(fs::read(&workspace.paths.contacts_file_path).unwrap(), before);
        assert_eq!(workspace.backups_with_prefix(""), 0);
    }

    #[test]
    fn a_wrong_token_neither_imports_nor_discards_the_pending_preview() {
        let workspace = workspace();
        let source = workspace.source("agenda.json", &contacts_with_one_record());
        let token = token(&workspace.preview(&source).unwrap());

        assert_eq!(workspace.confirm("not-the-token").unwrap_err(), STALE_IMPORT);
        cancel_json_import(&workspace.pending, "not-the-token");

        assert!(workspace.confirm(&token).is_ok());
    }

    #[test]
    fn a_new_preview_replaces_the_previous_one() {
        let workspace = workspace();
        let source = workspace.source("agenda.json", &contacts_with_one_record());
        let first = token(&workspace.preview(&source).unwrap());
        let second = token(&workspace.preview(&source).unwrap());

        assert_ne!(first, second);
        assert_eq!(workspace.confirm(&first).unwrap_err(), STALE_IMPORT);
        assert!(workspace.confirm(&second).is_ok());
    }

    #[test]
    fn a_source_changed_after_the_preview_is_refused_without_changing_data() {
        let workspace = workspace();
        let before = fs::read(&workspace.paths.contacts_file_path).unwrap();
        let source = workspace.source("agenda.json", &contacts_with_one_record());
        let token = token(&workspace.preview(&source).unwrap());
        workspace.source("agenda.json", &json!({ "replaced": true }));

        assert_eq!(workspace.confirm(&token).unwrap_err(), SOURCE_CHANGED);
        assert_eq!(fs::read(&workspace.paths.contacts_file_path).unwrap(), before);
    }

    #[test]
    fn an_expired_preview_is_refused() {
        let workspace = workspace();
        let source = workspace.source("agenda.json", &contacts_with_one_record());
        let token = token(&workspace.preview(&source).unwrap());
        workspace.pending.0.lock().unwrap().as_mut().unwrap().created = Instant::now() - Duration::from_secs(5 * 60 + 1);

        assert_eq!(workspace.confirm(&token).unwrap_err(), STALE_IMPORT);
    }

    #[test]
    fn contacts_import_merges_duplicate_phones_and_relabels_the_rest() {
        let workspace = workspace();
        let mut contacts = contacts_with_one_record();
        contacts["records"][0]["contactMethods"]["phones"] = json!([
            { "id": "p1", "label": "Centralita", "number": "+34 928-111-222", "kind": "internal", "isPrimary": false, "confidential": false, "noPatientSharing": false, "notes": "Mañana" },
            { "id": "p2", "label": "Otro", "number": "34928111222", "kind": "internal", "isPrimary": true, "confidential": true, "noPatientSharing": false, "notes": "mañana" },
            { "id": "p3", "label": "Directo", "number": "928999000", "kind": "internal", "isPrimary": false, "confidential": false, "noPatientSharing": false }
        ]);
        let source = workspace.source("agenda.json", &contacts);
        let token = token(&workspace.preview(&source).unwrap());

        workspace.confirm(&token).unwrap();

        let phones = workspace.stored_contacts()["records"][0]["contactMethods"]["phones"].clone();
        assert_eq!(phones.as_array().unwrap().len(), 2);
        assert_eq!(phones[0]["label"], "Número 1");
        assert!(phones[0].get("confidential").is_none() && phones[0].get("noPatientSharing").is_none());
        assert_eq!(phones[0]["isPrimary"], true);
        assert_eq!(phones[0]["notes"], "mañana");
        assert_eq!(phones[1]["label"], "Número 2");
    }

    #[test]
    fn confirming_beepers_replaces_them_after_backing_up_the_current_ones() {
        let workspace = workspace();
        let seeded = json!({ "version": "1.0.0", "records": [{ "id": "bsc_0000000b", "deviceNumber": "9999", "assignedTo": "Luis", "department": "RX", "role": "JEFE", "shift": "tarde" }], "importedRecords": [], "teams": [], "teamMemberships": [] });
        beepers::write_dataset(&workspace.paths, &seeded).unwrap();
        let before = beepers::read_dataset(&workspace.paths).unwrap();
        let source = workspace.source("buscas.json", &beepers_dataset());
        let preview = workspace.preview(&source).unwrap();
        assert_eq!(preview["preview"]["detectedType"], "beepers");
        assert_eq!(preview["preview"]["currentBeeperRecordCount"], 1);

        let result = workspace.confirm(&token(&preview)).unwrap();

        assert_eq!(result, json!({ "kind": "beepers-import", "recordCount": 1, "importedRecordCount": 0 }));
        let after = beepers::read_dataset(&workspace.paths).unwrap();
        assert_eq!(after["records"][0]["deviceNumber"], "1234");
        let backups = workspace.backup_contents(BEEPERS_BACKUP_PREFIX);
        assert_eq!(backups.len(), 1);
        assert_eq!(serde_json::from_slice::<Value>(&backups[0]).unwrap(), before);
    }

    #[test]
    fn confirming_an_imessage_export_stores_the_converted_beepers() {
        let workspace = workspace();
        let source = workspace.source("pager.json", &imessage_export());
        let preview = workspace.preview(&source).unwrap();
        assert_eq!(preview["preview"]["importedBeeperRecordCount"], 1);
        assert_eq!(preview["preview"]["teamCount"], 1);

        let result = workspace.confirm(&token(&preview)).unwrap();

        assert_eq!(result["kind"], "beepers-import");
        assert_eq!(beepers::read_dataset(&workspace.paths).unwrap()["importedRecords"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn confirming_settings_keeps_managed_paths_and_the_import_watermark() {
        let workspace = workspace();
        let mut current = read_settings(&workspace.paths.settings_file_path).unwrap();
        current["editorName"] = "Antes".into();
        current["lastImportedAt"] = "2026-01-01T00:00:00.000Z".into();
        write_settings(&workspace.paths.settings_file_path, &current).unwrap();
        let before = read_settings(&workspace.paths.settings_file_path).unwrap();
        let source = workspace.source("config.json", &settings_import());

        let preview = workspace.preview(&source).unwrap();
        assert_eq!(preview["preview"]["detectedType"], "settings");
        let result = workspace.confirm(&token(&preview)).unwrap();

        assert_eq!(result["kind"], "settings-import");
        let stored = read_settings(&workspace.paths.settings_file_path).unwrap();
        assert_eq!(stored["editorName"], "Marta");
        assert_eq!(stored["ui"]["showInactiveByDefault"], true);
        assert_eq!(stored["dataFilePath"], workspace.paths.contacts_file_path.to_string_lossy().as_ref());
        assert_eq!(stored["lastImportedAt"], "2026-01-01T00:00:00.000Z");
        let backups = workspace.backup_contents(SETTINGS_BACKUP_PREFIX);
        assert_eq!(backups.len(), 1);
        let backed_up = serde_json::from_slice::<Value>(&backups[0]).unwrap();
        assert_eq!(backed_up, before);
        assert_eq!(backed_up["editorName"], "Antes");
    }

    #[test]
    fn confirming_a_combined_file_replaces_contacts_and_beepers() {
        let workspace = workspace();
        beepers::write_dataset(&workspace.paths, &json!({ "version": "1.0.0", "records": [], "importedRecords": [], "teams": [], "teamMemberships": [] })).unwrap();
        let contacts_before = fs::read(&workspace.paths.contacts_file_path).unwrap();
        let beepers_before = beepers::read_dataset(&workspace.paths).unwrap();
        let source = workspace.source("todo.json", &combined_envelope());
        let preview = workspace.preview(&source).unwrap();
        assert_eq!(preview["preview"]["detectedType"], "combined");
        assert_eq!(preview["preview"]["beeperRecordCount"], 1);

        let result = workspace.confirm(&token(&preview)).unwrap();

        assert_eq!(result["kind"], "combined-import");
        assert_eq!(result["result"]["recordCount"], 1);
        assert_eq!(result["result"]["beeperRecordCount"], 1);
        assert_eq!(result["result"]["importedBeeperRecordCount"], 0);
        assert_eq!(workspace.stored_contacts()["records"].as_array().unwrap().len(), 1);
        assert_eq!(beepers::read_dataset(&workspace.paths).unwrap()["records"].as_array().unwrap().len(), 1);
        assert_eq!(workspace.backup_contents("contacts-"), vec![contacts_before]);
        let beeper_backups = workspace.backup_contents(BEEPERS_BACKUP_PREFIX);
        assert_eq!(beeper_backups.len(), 1);
        assert_eq!(serde_json::from_slice::<Value>(&beeper_backups[0]).unwrap(), beepers_before);
        let watermark = read_settings(&workspace.paths.settings_file_path).unwrap()["lastImportedAt"].clone();
        assert!(watermark.is_string());
        let entries = workspace.audit_entries();
        assert_eq!(entries.last().unwrap()["action"], "dataset-replace");
        assert_eq!(entries.last().unwrap()["importSource"], "todo.json");
        assert_eq!(entries.last().unwrap()["timestamp"], watermark);
    }

    #[test]
    fn a_combined_import_leaves_beepers_unchanged_when_the_contacts_backup_fails() {
        let workspace = workspace();
        let combined = json!({
            "format": "hospiagenda-data", "version": "1.0.0", "exportedAt": "2026-01-01T00:00:00.000Z",
            "contacts": contacts_with_one_record(), "beepers": beepers_dataset()
        });
        let source = workspace.source("todo.json", &combined);
        let token = token(&workspace.preview(&source).unwrap());
        fs::remove_file(&workspace.paths.contacts_file_path).unwrap();

        assert!(workspace.confirm(&token).is_err());

        assert!(!workspace.paths.beepers_file_path.exists());
        assert!(!workspace.paths.contacts_file_path.exists());
    }

    fn beepers_with_imported_rows(count: usize) -> Value {
        let imported = (0..count)
            .map(|index| json!({ "id": format!("ibsc_{index:08x}"), "deviceNumber": index.to_string(), "department": "UCI", "sourceSheet": "s", "sourceRow": index }))
            .collect::<Vec<_>>();
        json!({ "version": "1.0.0", "records": [], "importedRecords": imported, "teams": [], "teamMemberships": [] })
    }

    #[test]
    fn rejects_beeper_imports_above_the_row_limit_and_accepts_exactly_the_limit() {
        let workspace = workspace();
        beepers::write_dataset(&workspace.paths, &beepers_dataset()).unwrap();
        let before = fs::read(&workspace.paths.beepers_file_path).unwrap();

        let too_many = workspace.source("many.json", &beepers_with_imported_rows(MAX_BEEPER_IMPORT_ROWS + 1));
        let error = workspace.confirm(&token(&workspace.preview(&too_many).unwrap())).unwrap_err();
        assert!(error.contains("límite máximo de 5000 buscas"));
        assert_eq!(fs::read(&workspace.paths.beepers_file_path).unwrap(), before);

        let exact = workspace.source("exact.json", &beepers_with_imported_rows(MAX_BEEPER_IMPORT_ROWS));
        let result = workspace.confirm(&token(&workspace.preview(&exact).unwrap())).unwrap();
        assert_eq!(result["importedRecordCount"], MAX_BEEPER_IMPORT_ROWS);
    }

    #[test]
    fn rejects_files_with_too_many_items_or_fields_and_nesting_beyond_the_parser_limit() {
        let items = serde_json::to_vec(&vec![0; MAX_DATASET_RECORDS + 1]).unwrap();
        assert_eq!(parse_json_import(&items).unwrap_err(), TOO_MANY_FIELDS);

        let fields = (0..101).map(|index| (format!("field{index}"), Value::from(index))).collect::<Map<_, _>>();
        assert_eq!(parse_json_import(&serde_json::to_vec(&fields).unwrap()).unwrap_err(), TOO_MANY_FIELDS);

        let nested = format!("{}1{}", "[".repeat(200), "]".repeat(200));
        assert_eq!(parse_json_import(nested.as_bytes()).unwrap_err(), too_deep());
    }

    #[test]
    fn only_json_files_are_previewed_and_other_extensions_are_reported() {
        let workspace = workspace();
        let unsupported = workspace.directory.join("agenda.ODS");
        fs::write(&unsupported, "a,b").unwrap();

        let answer = preview_selected_file(&workspace.paths, &workspace.pending, &unsupported).unwrap();

        assert_eq!(answer, json!({ "kind": "unsupported-extension", "extension": "ods" }));
        assert_eq!(workspace.confirm("anything").unwrap_err(), STALE_IMPORT);
    }

    #[test]
    fn a_directory_is_not_a_readable_source() {
        let workspace = workspace();

        assert_eq!(workspace.preview(&workspace.directory).unwrap_err(), SOURCE_ACCESS);
    }

    #[cfg(unix)]
    #[test]
    fn follows_symlinks_to_the_file_the_user_picked() {
        let workspace = workspace();
        let real = workspace.directory.join("real");
        fs::create_dir(&real).unwrap();
        fs::write(real.join("agenda.json"), serde_json::to_vec(&contacts_with_one_record()).unwrap()).unwrap();
        std::os::unix::fs::symlink(&real, workspace.directory.join("linked")).unwrap();

        let preview = workspace.preview(&workspace.directory.join("linked").join("agenda.json")).unwrap();

        assert_eq!(preview["preview"]["detectedType"], "contacts");
        assert_eq!(workspace.confirm(&token(&preview)).unwrap()["kind"], "contacts-import");
    }

    /// Contacts live in a directory outside the data directory, so the test can
    /// make only that directory read-only: the pre-import backup can still read
    /// the file, but the atomic replacement cannot create its temporary file.
    #[cfg(unix)]
    struct ReadOnlyContacts {
        workspace: Workspace,
        contacts_directory: PathBuf,
        contacts_before: Vec<u8>,
        beepers_before: Vec<u8>,
        token: String,
    }

    #[cfg(unix)]
    impl ReadOnlyContacts {
        fn new() -> Self {
            use std::os::unix::fs::PermissionsExt;

            let workspace = workspace();
            let contacts_directory = workspace.directory.join("external");
            fs::create_dir_all(&contacts_directory).unwrap();
            let contacts_path = contacts_directory.join("contacts.json");
            write_contacts(&contacts_path, &default_contacts()).unwrap();
            let mut settings = default_settings(&workspace.paths);
            settings["dataFilePath"] = contacts_path.to_string_lossy().as_ref().into();
            settings["managedPaths"]["dataFilePath"] = false.into();
            write_settings(&workspace.paths.settings_file_path, &settings).unwrap();
            let seeded = json!({ "version": "1.0.0", "records": [{ "id": "bsc_0000000b", "deviceNumber": "9999", "assignedTo": "Luis", "department": "RX", "role": "JEFE", "shift": "tarde" }], "importedRecords": [], "teams": [], "teamMemberships": [] });
            beepers::write_dataset(&workspace.paths, &seeded).unwrap();
            let source = workspace.source("todo.json", &combined_envelope());
            let token = token(&workspace.preview(&source).unwrap());
            fs::set_permissions(&contacts_directory, fs::Permissions::from_mode(0o500)).unwrap();
            Self {
                contacts_before: fs::read(&contacts_path).unwrap(),
                beepers_before: fs::read(&workspace.paths.beepers_file_path).unwrap(),
                contacts_directory,
                workspace,
                token,
            }
        }

        /// Directories made read-only block deletion of the workspace, and a
        /// process running as root ignores the mode entirely.
        fn is_enforced(&self) -> bool {
            fs::File::create(self.contacts_directory.join(".probe")).is_err()
        }

        fn assert_nothing_changed(&self) {
            assert_eq!(fs::read(self.contacts_directory.join("contacts.json")).unwrap(), self.contacts_before);
            assert_eq!(fs::read(&self.workspace.paths.beepers_file_path).unwrap(), self.beepers_before);
        }
    }

    #[cfg(unix)]
    impl Drop for ReadOnlyContacts {
        fn drop(&mut self) {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.contacts_directory, fs::Permissions::from_mode(0o700));
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_combined_import_restores_beepers_when_replacing_contacts_fails() {
        let fixture = ReadOnlyContacts::new();
        if !fixture.is_enforced() {
            return;
        }

        let error = fixture.workspace.confirm(&fixture.token).unwrap_err();

        assert!(!error.contains("ni restaurar los buscas anteriores"), "{error}");
        fixture.assert_nothing_changed();
        assert_eq!(fixture.workspace.backup_contents(BEEPERS_BACKUP_PREFIX).len(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn a_combined_import_reports_a_user_facing_message_when_the_rollback_also_fails() {
        let fixture = ReadOnlyContacts::new();
        if !fixture.is_enforced() {
            return;
        }
        let envelope = &fixture.workspace.pending.0.lock().unwrap().as_ref().unwrap().parsed.data.clone();
        let mut writes = 0;

        let error = apply_combined_with(&fixture.workspace.paths, envelope, "todo.json", &fixture.workspace.audit_log, |dataset| {
            writes += 1;
            if writes == 1 { beepers::write_dataset(&fixture.workspace.paths, dataset) } else { Err("disk unavailable".to_owned()) }
        })
        .unwrap_err();

        assert_eq!(error, ROLLBACK_FAILED);
        assert!(!error.contains("disk unavailable"), "raw causes must not reach the user: {error}");
        assert_eq!(fs::read(fixture.contacts_directory.join("contacts.json")).unwrap(), fixture.contacts_before);
    }

    #[test]
    fn user_facing_messages_are_capitalised_sentences() {
        for message in [
            SOURCE_ACCESS, STALE_IMPORT, SOURCE_CHANGED, INVALID_JSON, TOO_MANY_FIELDS,
            INVALID_STRUCTURE, ROLLBACK_FAILED, &too_large(), &too_deep(),
        ] {
            assert!(message.chars().next().is_some_and(char::is_uppercase), "{message}");
        }
    }

    #[test]
    fn previewing_leaves_stale_settings_untouched() {
        let workspace = workspace();
        let source = workspace.source("agenda.json", &contacts_with_one_record());
        let before = crate::contacts_settings::stale_settings::make_stale(&workspace.paths);

        workspace.preview(&source).unwrap();

        before.assert_untouched(&workspace.paths);
    }
}
