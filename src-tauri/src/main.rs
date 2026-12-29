#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[allow(dead_code)]
mod data_paths;
#[allow(dead_code)]
mod fs_json;
#[allow(dead_code)]
mod contacts_settings;
#[allow(dead_code)]
mod audit_log;
#[allow(dead_code)]
mod backups;
#[allow(dead_code)]
mod beepers;
mod directory_update;
mod imessage_import;
mod json_import;
mod csv_reader;
mod csv_import;
mod import_rows;
mod import_merge;
mod stored_merge;
mod spreadsheet_import;
mod tabular_import;

use std::{
    fs,
    io,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicU64, Ordering}, Mutex},
    thread,
    time::Duration,
};

use data_paths::{managed_paths, resolve_portable_data_root, ManagedPaths};
use tauri::{Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

const AUTO_BACKUP_FAILURE_EVENT: &str = "auto_backup_failure";
static CONTACT_ID_SEQUENCE: AtomicU64 = AtomicU64::new(0);

struct ContactWriteLock(Mutex<()>);
struct EditCount(Mutex<usize>);

fn current_managed_paths(app: &tauri::AppHandle) -> Result<ManagedPaths, String> {
    let executable_path = std::env::current_exe().map_err(|error| error.to_string())?;
    let app_image_path = std::env::var_os("APPIMAGE").map(PathBuf::from);
    let app_data_root = resolve_app_data_root(
        &executable_path,
        app_image_path.as_deref(),
        !cfg!(debug_assertions),
        || app.path().app_data_dir().map_err(|error| error.to_string()),
    )?;

    Ok(managed_paths(&app_data_root))
}

fn resolve_app_data_root(
    executable_path: &Path,
    app_image_path: Option<&Path>,
    is_packaged: bool,
    fallback: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<PathBuf, String> {
    resolve_portable_data_root(executable_path, app_image_path, is_packaged)
        .map_or_else(fallback, Ok)
}

#[tauri::command]
fn get_bootstrap_data(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    let paths = current_managed_paths(&app)?;
    contacts_settings::bootstrap(&paths).map_err(|error| error.to_string())
}

#[tauri::command]
fn get_settings_defaults(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    let paths = current_managed_paths(&app)?;
    Ok(contacts_settings::editable_settings(&contacts_settings::default_settings(&paths)))
}

#[tauri::command]
fn list_beepers(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    beepers::list(&current_managed_paths(&app)?)
}

#[tauri::command]
fn add_beeper(app: tauri::AppHandle, record: serde_json::Value, write_lock: State<'_, ContactWriteLock>) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "beeper write lock failed".to_owned())?;
    beepers::add(&current_managed_paths(&app)?, &record)
}

#[tauri::command]
fn update_beeper(app: tauri::AppHandle, id: String, record: serde_json::Value, write_lock: State<'_, ContactWriteLock>) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "beeper write lock failed".to_owned())?;
    beepers::update(&current_managed_paths(&app)?, &id, &record)
}

#[tauri::command]
fn delete_beeper(app: tauri::AppHandle, id: String, write_lock: State<'_, ContactWriteLock>) -> Result<(), String> {
    let _guard = write_lock.0.lock().map_err(|_| "beeper write lock failed".to_owned())?;
    beepers::delete(&current_managed_paths(&app)?, &id)
}

#[tauri::command]
fn list_imported_beepers(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    beepers::list_imported(&current_managed_paths(&app)?)
}

#[tauri::command]
fn update_imported_beeper(app: tauri::AppHandle, id: String, record: serde_json::Value, write_lock: State<'_, ContactWriteLock>) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "beeper write lock failed".to_owned())?;
    beepers::update_imported(&current_managed_paths(&app)?, &id, &record)
}

#[tauri::command]
fn list_beeper_teams(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    beepers::list_teams(&current_managed_paths(&app)?)
}

#[tauri::command]
fn list_beeper_team_memberships(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    beepers::list_memberships(&current_managed_paths(&app)?)
}

#[tauri::command]
fn add_beeper_team(app: tauri::AppHandle, team: serde_json::Value, write_lock: State<'_, ContactWriteLock>) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "beeper write lock failed".to_owned())?;
    beepers::add_team(&current_managed_paths(&app)?, &team)
}

#[tauri::command]
fn update_beeper_team(app: tauri::AppHandle, id: String, team: serde_json::Value, write_lock: State<'_, ContactWriteLock>) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "beeper write lock failed".to_owned())?;
    beepers::update_team(&current_managed_paths(&app)?, &id, &team)
}

#[tauri::command]
fn delete_beeper_team(app: tauri::AppHandle, id: String, write_lock: State<'_, ContactWriteLock>) -> Result<(), String> {
    let _guard = write_lock.0.lock().map_err(|_| "beeper write lock failed".to_owned())?;
    beepers::delete_team(&current_managed_paths(&app)?, &id)
}

#[tauri::command]
fn set_beeper_team_members(app: tauri::AppHandle, team_id: String, beeper_ids: Vec<String>, write_lock: State<'_, ContactWriteLock>) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "beeper write lock failed".to_owned())?;
    beepers::set_team_members(&current_managed_paths(&app)?, &team_id, &beeper_ids)
}

#[tauri::command]
fn save_settings(
    app: tauri::AppHandle,
    settings: serde_json::Value,
    write_lock: State<'_, ContactWriteLock>,
    edit_count: State<'_, EditCount>,
) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "contact write lock failed".to_owned())?;
    let paths = current_managed_paths(&app)?;
    save_settings_and_reset_edit_count_at_paths(&paths, &settings, &edit_count)
}

fn save_settings_and_reset_edit_count_at_paths(
    paths: &ManagedPaths,
    settings: &serde_json::Value,
    edit_count: &EditCount,
) -> Result<serde_json::Value, String> {
    let (settings, reset_edit_count) = save_settings_at_paths(paths, settings)?;
    if reset_edit_count {
        if let Ok(mut count) = edit_count.0.lock() {
            *count = 0;
        }
    }
    Ok(settings)
}

fn save_settings_at_paths(paths: &ManagedPaths, settings: &serde_json::Value) -> Result<(serde_json::Value, bool), String> {
    let mut current = contacts_settings::read_managed_settings(&paths).map_err(|error| error.to_string())?;
    let previous_auto_backup = current.pointer("/ui/autoBackup").cloned();
    let editable = settings.as_object().ok_or_else(|| "settings must be an object".to_owned())?;
    let (current_data_path, current_backup_path, _) = contacts_settings::configured_paths(&paths).map_err(|error| error.to_string())?;
    let persisted = current.as_object_mut().ok_or_else(|| "settings must be an object".to_owned())?;

    for key in ["editorName", "dataFilePath", "backupDirectoryPath", "ui", "lastImportedAt", "updateSourcePath"] {
        match editable.get(key) {
            Some(value) if key == "updateSourcePath" && value.as_str().is_some_and(|path| path.trim().is_empty()) => {
                persisted.remove(key);
            }
            Some(value) => { persisted.insert(key.to_owned(), value.clone()); }
            None if key == "lastImportedAt" => { persisted.remove(key); }
            None => {}
        }
    }

    let data_path = PathBuf::from(persisted.get("dataFilePath").and_then(serde_json::Value::as_str).ok_or_else(|| "data file path is required".to_owned())?);
    let backup_path = PathBuf::from(persisted.get("backupDirectoryPath").and_then(serde_json::Value::as_str).ok_or_else(|| "backup directory path is required".to_owned())?);
    if !data_path.is_absolute() || !backup_path.is_absolute() { return Err("configured paths must be absolute".to_owned()); }
    if data_path.extension().is_none_or(|extension| extension != "json") { return Err("data file path must end in .json".to_owned()); }
    if data_path == paths.settings_file_path || matches!(
        (fs::canonicalize(&data_path), fs::canonicalize(&paths.settings_file_path)),
        (Ok(data_path), Ok(settings_path)) if data_path == settings_path
    ) {
        return Err("data file path cannot be the settings file".to_owned());
    }
    if let Some(source) = persisted.get("updateSourcePath").and_then(serde_json::Value::as_str) {
        directory_update::validate_source_path(Path::new(source.trim()), &backup_path)?;
    }
    persisted.insert("managedPaths".to_owned(), serde_json::json!({
        "dataFilePath": data_path == paths.contacts_file_path,
        "backupDirectoryPath": backup_path == paths.backup_directory,
    }));

    let next_data_path = if data_path == paths.contacts_file_path { paths.contacts_file_path.clone() } else { data_path };
    if next_data_path != current_data_path {
        let contacts = contacts_settings::read_contacts(&current_data_path).map_err(|error| error.to_string())?;
        if next_data_path.exists() {
            let previous = fs_json::read_file(&next_data_path).map_err(|error| error.to_string())?;
            fs_json::ensure_private_directory(&backup_path).map_err(|error| error.to_string())?;
            let name = format!("contacts-before-path-change-{}.json", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos());
            fs_json::write_new_file(&backup_path.join(name), &previous).map_err(|error| error.to_string())?;
        }
        contacts_settings::write_contacts(&next_data_path, &contacts).map_err(|error| error.to_string())?;
    }

    contacts_settings::write_settings(&paths.settings_file_path, &current).map_err(|error| error.to_string())?;
    let paths_changed = next_data_path != current_data_path || backup_path != current_backup_path;
    let current_auto_backup = current.pointer("/ui/autoBackup");
    let reset_edit_count = paths_changed
        || !current_auto_backup.and_then(|backup| backup.get("enabled")).and_then(serde_json::Value::as_bool).unwrap_or(false)
        || current_auto_backup.and_then(|backup| backup.get("trigger")).and_then(serde_json::Value::as_str) != Some("editCount")
        || !previous_auto_backup.as_ref().and_then(|backup| backup.get("enabled")).and_then(serde_json::Value::as_bool).unwrap_or(false)
        || previous_auto_backup.as_ref().and_then(|backup| backup.get("trigger")).and_then(serde_json::Value::as_str) != Some("editCount")
        || previous_auto_backup.as_ref().and_then(|backup| backup.get("editCountThreshold")) != current_auto_backup.and_then(|backup| backup.get("editCountThreshold"));
    Ok((contacts_settings::editable_settings(&current), reset_edit_count))
}

fn contact_timestamp() -> String {
    // RFC 3339 UTC without a time crate. Dates are only used for audit metadata.
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs() as i64);
    let days = seconds.div_euclid(86_400);
    let remaining = seconds.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let mut year = yoe + era * 400;
    let day_of_year = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let month_prime = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_prime + 2) / 5 + 1;
    let month = month_prime + if month_prime < 10 { 3 } else { -9 };
    year += if month <= 2 { 1 } else { 0 };
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.000Z", remaining / 3600, (remaining % 3600) / 60, remaining % 60)
}

fn record_id(records: &[serde_json::Value]) -> Result<String, String> {
    for _ in 0..1_000 {
        let candidate = format!("cnt_{:08x}", CONTACT_ID_SEQUENCE.fetch_add(1, Ordering::Relaxed) ^ std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).map_or(0, |duration| duration.subsec_nanos() as u64));
        if !records.iter().any(|record| record["id"] == candidate) { return Ok(candidate); }
    }
    Err("could not generate a unique record ID".to_owned())
}

fn rebuild_metadata(dataset: &mut serde_json::Value, editor: &str, timestamp: &str) -> Result<(), String> {
    let (record_count, type_counts, area_counts) = {
        let records = dataset.get("records").and_then(serde_json::Value::as_array)
            .ok_or_else(|| "contacts dataset is invalid".to_owned())?;
        let mut type_counts = serde_json::Map::new();
        let mut area_counts = serde_json::Map::new();
        for record in records {
            if let Some(record_type) = record.get("type").and_then(serde_json::Value::as_str) {
                let count = type_counts.entry(record_type.to_owned()).or_insert_with(|| serde_json::Value::from(0));
                *count = serde_json::Value::from(count.as_u64().unwrap_or(0) + 1);
            }
            if let Some(area) = record.pointer("/organization/area").and_then(serde_json::Value::as_str) {
                let count = area_counts.entry(area.to_owned()).or_insert_with(|| serde_json::Value::from(0));
                *count = serde_json::Value::from(count.as_u64().unwrap_or(0) + 1);
            }
        }
        (records.len(), type_counts, area_counts)
    };
    let metadata = dataset.get_mut("metadata").and_then(serde_json::Value::as_object_mut)
        .ok_or_else(|| "contacts metadata is invalid".to_owned())?;
    metadata.insert("recordCount".to_owned(), serde_json::Value::from(record_count));
    metadata.insert("editorName".to_owned(), serde_json::Value::String(editor.to_owned()));
    metadata.insert("typeCounts".to_owned(), serde_json::Value::Object(type_counts));
    metadata.insert("areaCounts".to_owned(), serde_json::Value::Object(area_counts));
    dataset["exportedAt"] = serde_json::Value::String(timestamp.to_owned());
    Ok(())
}

fn write_configured_contacts(paths: &ManagedPaths, contacts: &serde_json::Value) -> Result<(), String> {
    let (data_path, _, _) = contacts_settings::configured_paths(paths).map_err(|error| error.to_string())?;
    contacts_settings::write_contacts(&data_path, contacts).map_err(|error| error.to_string())
}

fn visible_title(record: &serde_json::Value) -> String {
    let display_name = record["displayName"].as_str().unwrap_or_default().trim();
    let service = record.pointer("/organization/service").and_then(serde_json::Value::as_str).unwrap_or_default().trim();
    if service.is_empty() || service.to_lowercase().contains(&display_name.to_lowercase()) {
        return display_name.to_lowercase();
    }
    format!("{service} - {display_name}").to_lowercase()
}

fn append_contact_audit(audit_log: &Mutex<audit_log::AuditLog>, paths: &ManagedPaths, action: &str, id: &str, timestamp: &str, editor: &str) {
    if let Ok(mut log) = audit_log.lock() {
        let _ = log.append(paths, serde_json::json!({
            "timestamp": timestamp, "editor": editor, "action": action,
            "recordId": id, "recordsAffected": 1
        }));
    }
}

fn note_auto_backup_edit(app: &tauri::AppHandle, paths: &ManagedPaths, edits: &EditCount) {
    let settings = match contacts_settings::read_managed_settings(paths) {
        Ok(settings) => settings,
        Err(error) => {
            let _ = app.emit(AUTO_BACKUP_FAILURE_EVENT, serde_json::json!({ "message": error.to_string() }));
            return;
        }
    };
    let backup = settings.pointer("/ui/autoBackup");
    if !backup.and_then(|value| value.get("enabled")).and_then(serde_json::Value::as_bool).unwrap_or(false)
        || backup.and_then(|value| value.get("trigger")).and_then(serde_json::Value::as_str) != Some("editCount") { return; }
    let threshold = backup.and_then(|value| value.get("editCountThreshold")).and_then(serde_json::Value::as_u64).unwrap_or(10) as usize;
    let Ok(mut count) = edits.0.lock() else {
        let _ = app.emit(AUTO_BACKUP_FAILURE_EVENT, serde_json::json!({ "message": "automatic backup counter is unavailable" }));
        return;
    };
    *count += 1;
    if *count >= threshold {
        match backups::create_auto_backup(paths) {
            Ok(_) => *count = 0,
            Err(error) => { let _ = app.emit(AUTO_BACKUP_FAILURE_EVENT, serde_json::json!({ "message": error.to_string() })); }
        }
    }
}

fn editor_name(settings: &serde_json::Value) -> &str {
    settings["editorName"].as_str().filter(|name| !name.trim().is_empty()).unwrap_or("Editor local")
}

fn create_record_at_paths(paths: &ManagedPaths, record: &serde_json::Value) -> Result<(serde_json::Value, serde_json::Value, String), String> {
    let settings = contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())?;
    let editor = editor_name(&settings);
    let timestamp = contact_timestamp();
    let mut contacts = contacts_settings::read_configured_contacts(paths).map_err(|error| error.to_string())?;
    let mut next = record.as_object().ok_or_else(|| "record must be an object".to_owned())?.clone();
    let records = contacts.get_mut("records").and_then(serde_json::Value::as_array_mut).ok_or_else(|| "contacts dataset is invalid".to_owned())?;
    let id = record_id(records)?;
    next.insert("id".to_owned(), serde_json::Value::String(id.clone()));
    next.insert("audit".to_owned(), serde_json::json!({ "createdAt": timestamp, "updatedAt": timestamp, "createdBy": editor, "updatedBy": editor }));
    records.push(serde_json::Value::Object(next));
    records.sort_by_key(visible_title);
    rebuild_metadata(&mut contacts, editor, &timestamp)?;
    write_configured_contacts(paths, &contacts)?;
    Ok((contacts, contacts_settings::editable_settings(&settings), id))
}

fn update_record_at_paths(paths: &ManagedPaths, record_id: &str, record: &serde_json::Value) -> Result<(serde_json::Value, serde_json::Value), String> {
    let settings = contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())?;
    let editor = editor_name(&settings);
    let timestamp = contact_timestamp();
    let mut contacts = contacts_settings::read_configured_contacts(paths).map_err(|error| error.to_string())?;
    let replacement = record.as_object().ok_or_else(|| "record must be an object".to_owned())?;
    let records = contacts.get_mut("records").and_then(serde_json::Value::as_array_mut).ok_or_else(|| "contacts dataset is invalid".to_owned())?;
    let current = records.iter().find(|item| item["id"] == record_id).cloned().ok_or_else(|| "Contact not found".to_owned())?;
    let mut next = replacement.clone();
    next.insert("id".to_owned(), serde_json::Value::String(record_id.to_owned()));
    if let Some(source) = current.get("source") { next.insert("source".to_owned(), source.clone()); }
    next.insert("audit".to_owned(), serde_json::json!({ "createdAt": current.pointer("/audit/createdAt").cloned().unwrap_or_else(|| serde_json::Value::String(timestamp.clone())), "updatedAt": timestamp, "createdBy": current.pointer("/audit/createdBy").cloned().unwrap_or_else(|| serde_json::Value::String(editor.to_owned())), "updatedBy": editor }));
    let position = records.iter().position(|item| item["id"] == record_id).expect("contact exists");
    records[position] = serde_json::Value::Object(next);
    rebuild_metadata(&mut contacts, editor, &timestamp)?;
    write_configured_contacts(paths, &contacts)?;
    Ok((contacts, contacts_settings::editable_settings(&settings)))
}

fn delete_record_at_paths(paths: &ManagedPaths, record_id: &str) -> Result<(serde_json::Value, serde_json::Value), String> {
    let settings = contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())?;
    let editor = editor_name(&settings);
    let timestamp = contact_timestamp();
    let mut contacts = contacts_settings::read_configured_contacts(paths).map_err(|error| error.to_string())?;
    let records = contacts.get_mut("records").and_then(serde_json::Value::as_array_mut).ok_or_else(|| "contacts dataset is invalid".to_owned())?;
    if !records.iter().any(|item| item["id"] == record_id) { return Err("Contact not found".to_owned()); }
    backups::create_backup(paths).map_err(|error| error.to_string())?;
    records.retain(|item| item["id"] != record_id);
    rebuild_metadata(&mut contacts, editor, &timestamp)?;
    write_configured_contacts(paths, &contacts)?;
    Ok((contacts, contacts_settings::editable_settings(&settings)))
}

#[tauri::command]
fn create_record(
    app: tauri::AppHandle,
    record: serde_json::Value,
    write_lock: State<'_, ContactWriteLock>,
    edit_count: State<'_, EditCount>,
    audit_log: State<'_, Mutex<audit_log::AuditLog>>,
) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "contact write lock failed".to_owned())?;
    let paths = current_managed_paths(&app)?;
    let timestamp = contact_timestamp();
    let (contacts, settings, id) = create_record_at_paths(&paths, &record)?;
    note_auto_backup_edit(&app, &paths, &edit_count);
    append_contact_audit(&audit_log, &paths, "create", &id, &timestamp, editor_name(&settings));
    Ok(serde_json::json!({ "contacts": contacts, "settings": settings, "savedRecordId": id }))
}

#[tauri::command]
fn update_record(
    app: tauri::AppHandle, record_id: String, record: serde_json::Value,
    write_lock: State<'_, ContactWriteLock>, edit_count: State<'_, EditCount>, audit_log: State<'_, Mutex<audit_log::AuditLog>>,
) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "contact write lock failed".to_owned())?;
    let paths = current_managed_paths(&app)?;
    let timestamp = contact_timestamp();
    let (contacts, settings) = update_record_at_paths(&paths, &record_id, &record)?;
    note_auto_backup_edit(&app, &paths, &edit_count);
    append_contact_audit(&audit_log, &paths, "update", &record_id, &timestamp, editor_name(&settings));
    Ok(serde_json::json!({ "contacts": contacts, "settings": settings, "savedRecordId": record_id }))
}

#[tauri::command]
fn delete_record(
    app: tauri::AppHandle, record_id: String,
    write_lock: State<'_, ContactWriteLock>, audit_log: State<'_, Mutex<audit_log::AuditLog>>,
) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "contact write lock failed".to_owned())?;
    let paths = current_managed_paths(&app)?;
    let timestamp = contact_timestamp();
    let (contacts, settings) = delete_record_at_paths(&paths, &record_id)?;
    append_contact_audit(&audit_log, &paths, "delete", &record_id, &timestamp, editor_name(&settings));
    Ok(serde_json::json!({ "contacts": contacts, "settings": settings }))
}

fn normalized_name(value: &str) -> String {
    value.trim().nfkd().filter(|character| !is_combining_mark(*character)).flat_map(char::to_lowercase).filter(|character| character.is_alphanumeric()).collect()
}

pub(crate) fn normalized_phone(value: &str) -> String {
    value.chars().filter(char::is_ascii_digit).collect()
}

fn bigrams(value: &str) -> std::collections::HashSet<String> {
    value.chars().collect::<Vec<_>>().windows(2)
        .map(|pair| pair.iter().collect()).collect()
}

fn bigram_similarity(left: &str, right: &str) -> f64 {
    let left = bigrams(left);
    let right = bigrams(right);
    if left.is_empty() && right.is_empty() { return 1.0; }
    if left.is_empty() || right.is_empty() { return 0.0; }
    let intersection = left.intersection(&right).count();
    intersection as f64 / (left.len() + right.len() - intersection) as f64
}

fn levenshtein(left: &str, right: &str) -> usize {
    let right = right.chars().collect::<Vec<_>>();
    let mut row = (0..=right.len()).collect::<Vec<_>>();
    for (index, left_char) in left.chars().enumerate() {
        let mut next = vec![index + 1];
        for (right_index, right_char) in right.iter().enumerate() {
            next.push(if left_char == *right_char { row[right_index] } else { 1 + row[right_index].min(row[right_index + 1]).min(*next.last().unwrap()) });
        }
        row = next;
    }
    *row.last().unwrap_or(&0)
}

fn record_summary(record: &serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "id": record["id"], "displayName": record["displayName"],
        "department": record.pointer("/organization/department"),
        "phones": record.pointer("/contactMethods/phones").cloned().unwrap_or_else(|| serde_json::Value::Array(Vec::new()))
    })
}

#[tauri::command]
fn detect_duplicates(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    detect_duplicates_at_paths(&current_managed_paths(&app)?)
}

fn detect_duplicates_at_paths(paths: &ManagedPaths) -> Result<serde_json::Value, String> {
    let contacts = contacts_settings::read_configured_contacts_without_writing(paths).map_err(|error| error.to_string())?;
    let records = contacts["records"].as_array().ok_or_else(|| "contacts dataset is invalid".to_owned())?;
    Ok(detect_duplicates_in_records(records))
}

fn detect_duplicates_in_records(records: &[serde_json::Value]) -> serde_json::Value {
    let mut pairs = Vec::new();
    let mut summaries = serde_json::Map::new();
    for (index, left) in records.iter().enumerate() {
        for right in records.iter().skip(index + 1) {
            let left_id = left["id"].as_str().unwrap_or_default();
            let right_id = right["id"].as_str().unwrap_or_default();
            let left_name = normalized_name(left["displayName"].as_str().unwrap_or_default());
            let right_name = normalized_name(right["displayName"].as_str().unwrap_or_default());
            let mut reasons = Vec::new(); let mut score = 0.0_f64;
            if left["externalId"].as_str().is_some_and(|value| !value.is_empty() && Some(value) == right["externalId"].as_str()) { reasons.push(serde_json::Value::String("externalId".to_owned())); score = 1.0; }
            let right_phones = right.pointer("/contactMethods/phones").and_then(serde_json::Value::as_array).unwrap_or(&Vec::new()).iter().filter_map(|phone| phone["number"].as_str()).map(normalized_phone).collect::<Vec<_>>();
            for phone in left.pointer("/contactMethods/phones").and_then(serde_json::Value::as_array).unwrap_or(&Vec::new()).iter().filter_map(|phone| phone["number"].as_str()).map(normalized_phone) {
                if phone.len() >= 9 && right_phones.iter().any(|other| other.len() >= 9 && other[other.len()-9..] == phone[phone.len()-9..]) { reasons.push(serde_json::Value::String(format!("phone:{phone}"))); score = score.max(0.95); }
            }
            if !left_name.is_empty() && left_name == right_name { reasons.push(serde_json::Value::String("displayName".to_owned())); score = score.max(0.9); }
            if !left_name.is_empty() && left_name != right_name {
                let similarity = bigram_similarity(&left_name, &right_name);
                if similarity >= 0.85 { reasons.push(serde_json::Value::String("displayName:fuzzy".to_owned())); score = score.max(similarity * 0.85); }
                if left_name.chars().count() >= 3 && right_name.chars().count() >= 3 && levenshtein(&left_name, &right_name) > 0 && levenshtein(&left_name, &right_name) <= (left_name.chars().count() + 4) / 5 { reasons.push(serde_json::Value::String("displayName:levenshtein".to_owned())); score = score.max(0.75); }
            }
            let left_dept = left.pointer("/organization/department").and_then(serde_json::Value::as_str).unwrap_or("").trim().to_lowercase();
            let right_dept = right.pointer("/organization/department").and_then(serde_json::Value::as_str).unwrap_or("").trim().to_lowercase();
            if !left_dept.is_empty() && left_dept == right_dept && bigram_similarity(&left_name, &right_name) >= 0.7 { reasons.push(serde_json::Value::String("dept+name".to_owned())); score = score.max(0.65); }
            if !reasons.is_empty() { let left_summary = record_summary(left); let right_summary = record_summary(right); summaries.entry(left_id.to_owned()).or_insert_with(|| left_summary.clone()); summaries.entry(right_id.to_owned()).or_insert_with(|| right_summary.clone()); pairs.push(serde_json::json!({ "id": if left_id < right_id { format!("{left_id}:{right_id}") } else { format!("{right_id}:{left_id}") }, "recordA": left_summary, "recordB": right_summary, "reasons": reasons, "score": score })); }
        }
    }
    pairs.sort_by(|left, right| right["score"].as_f64().partial_cmp(&left["score"].as_f64()).unwrap_or(std::cmp::Ordering::Equal));
    serde_json::json!({ "pairs": pairs, "records": summaries, "checkedCount": records.len(), "pairCount": pairs.len() })
}

fn missing(value: Option<&serde_json::Value>) -> bool {
    value.is_none_or(|value| value.is_null() || value.as_str().is_some_and(str::is_empty))
}

fn merge_object_missing(keep: &mut serde_json::Map<String, serde_json::Value>, discard: &serde_json::Map<String, serde_json::Value>) {
    for (key, value) in discard { if missing(keep.get(key)) { keep.insert(key.clone(), value.clone()); } }
}

fn union_array(keep: &mut serde_json::Value, discard: &serde_json::Value) {
    let (Some(keep), Some(discard)) = (keep.as_array_mut(), discard.as_array()) else { return; };
    for item in discard { if !keep.iter().any(|current| current == item) { keep.push(item.clone()); } }
}

fn union_tags(keep: &mut serde_json::Value, discard: &serde_json::Value) {
    let (Some(keep), Some(discard)) = (keep.as_array_mut(), discard.as_array()) else { return; };
    let mut tags = keep.iter().filter_map(serde_json::Value::as_str).map(|tag| tag.trim().to_lowercase()).collect::<std::collections::HashSet<_>>();
    for tag in discard.iter().filter_map(serde_json::Value::as_str) {
        if tags.insert(tag.trim().to_lowercase()) { keep.push(serde_json::Value::String(tag.to_owned())); }
    }
}

fn merge_custom_fields(keep: &mut serde_json::Value, discard: &serde_json::Value) {
    let (Some(keep), Some(discard)) = (keep.as_array_mut(), discard.as_array()) else { return; };
    let mut keys = keep.iter().filter_map(|field| field["key"].as_str()).map(|key| key.trim().to_lowercase()).collect::<std::collections::HashSet<_>>();
    for field in discard {
        let key = field["key"].as_str().unwrap_or_default().trim().to_lowercase();
        if keys.insert(key) { keep.push(field.clone()); }
    }
}

fn method_key(kind: &str, entry: &serde_json::Value) -> String {
    match kind {
        // The Electron merge treats country-code variants as one number.
        "phones" => {
            let number = normalized_phone(entry["number"].as_str().unwrap_or_default());
            number[number.len().saturating_sub(9)..].to_owned()
        }
        "emails" => entry["address"].as_str().unwrap_or_default().trim().to_lowercase(),
        "socials" => format!("{}|{}|{}", entry["platform"].as_str().unwrap_or_default(), entry["handle"].as_str().unwrap_or_default().trim().to_lowercase(), entry["url"].as_str().unwrap_or_default().trim().to_lowercase()),
        _ => serde_json::to_string(entry).unwrap_or_default(),
    }
}

fn merge_methods(kind: &str, keep: &mut serde_json::Value, discard: &serde_json::Value) {
    let (Some(keep), Some(discard)) = (keep.as_array_mut(), discard.as_array()) else { return; };
    let mut keys = keep.iter().map(|entry| method_key(kind, entry)).collect::<std::collections::HashSet<_>>();
    for entry in discard { if keys.insert(method_key(kind, entry)) { keep.push(entry.clone()); } }
    let mut primary_found = false;
    for entry in keep {
        if let Some(object) = entry.as_object_mut() {
            if object.get("isPrimary").and_then(serde_json::Value::as_bool).unwrap_or(false) {
                if primary_found { object.insert("isPrimary".to_owned(), serde_json::Value::Bool(false)); } else { primary_found = true; }
            }
        }
    }
}

fn merge_contacts_at_paths(paths: &ManagedPaths, request: &serde_json::Value) -> Result<(serde_json::Value, serde_json::Value, serde_json::Value), String> {
    let keep_id = request["keepId"].as_str().ok_or_else(|| "keepId is required".to_owned())?;
    let discard_id = request["discardId"].as_str().ok_or_else(|| "discardId is required".to_owned())?;
    if keep_id == discard_id { return Err("contacts must differ".to_owned()); }
    let settings = contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())?;
    let editor = editor_name(&settings);
    let timestamp = contact_timestamp();
    let mut contacts = contacts_settings::read_configured_contacts(paths).map_err(|error| error.to_string())?;
    let records = contacts.get_mut("records").and_then(serde_json::Value::as_array_mut).ok_or_else(|| "contacts dataset is invalid".to_owned())?;
    let keep = records.iter().find(|record| record["id"] == keep_id).cloned().ok_or_else(|| "Contact not found".to_owned())?;
    let discard = records.iter().find(|record| record["id"] == discard_id).cloned().ok_or_else(|| "Contact not found".to_owned())?;
    let mut merged = keep.as_object().cloned().ok_or_else(|| "Contact not found".to_owned())?;
    let discarded = discard.as_object().ok_or_else(|| "Contact not found".to_owned())?;
    for key in ["externalId", "notes", "source"] { if missing(merged.get(key)) { if let Some(value) = discarded.get(key) { merged.insert(key.to_owned(), value.clone()); } } }
    for key in ["person", "organization", "location"] { if let (Some(keep_value), Some(discard_value)) = (merged.get_mut(key).and_then(serde_json::Value::as_object_mut), discarded.get(key).and_then(serde_json::Value::as_object)) { merge_object_missing(keep_value, discard_value); } else if missing(merged.get(key)) { if let Some(value) = discarded.get(key) { merged.insert(key.to_owned(), value.clone()); } } }
    for key in ["aliases", "beepers"] { if let Some(value) = discarded.get(key) { if let Some(current) = merged.get_mut(key) { union_array(current, value); } else { merged.insert(key.to_owned(), value.clone()); } } }
    if let Some(value) = discarded.get("tags") { if let Some(current) = merged.get_mut("tags") { union_tags(current, value); } else { merged.insert("tags".to_owned(), value.clone()); } }
    if let Some(value) = discarded.get("customFields") { if let Some(current) = merged.get_mut("customFields") { merge_custom_fields(current, value); } else { merged.insert("customFields".to_owned(), value.clone()); } }
    if let (Some(current), Some(other)) = (merged.get_mut("contactMethods").and_then(serde_json::Value::as_object_mut), discarded.get("contactMethods").and_then(serde_json::Value::as_object)) { for key in ["phones", "emails", "socials"] { if let Some(value) = other.get(key) { if let Some(methods) = current.get_mut(key) { merge_methods(key, methods, value); } } } }
    if let Some(overrides) = request.get("overrides").and_then(serde_json::Value::as_object) { for (key, value) in overrides { match key.as_str() { "id" | "audit" | "source" => {}, "person" | "organization" | "location" => { if let (Some(current), Some(next)) = (merged.get_mut(key).and_then(serde_json::Value::as_object_mut), value.as_object()) { for (field, value) in next { current.insert(field.clone(), value.clone()); } } else { merged.insert(key.clone(), value.clone()); } }, "contactMethods" => { if let (Some(current), Some(next)) = (merged.get_mut(key).and_then(serde_json::Value::as_object_mut), value.as_object()) { for method in ["phones", "emails", "socials"] { if let Some(value) = next.get(method) { current.insert(method.to_owned(), value.clone()); } } } }, _ => { merged.insert(key.clone(), value.clone()); } } } }
    let audit = merged.entry("audit".to_owned()).or_insert_with(|| serde_json::json!({})).as_object_mut().ok_or_else(|| "contact audit is invalid".to_owned())?;
    audit.insert("updatedAt".to_owned(), serde_json::Value::String(timestamp.clone())); audit.insert("updatedBy".to_owned(), serde_json::Value::String(editor.to_owned()));
    let position = records.iter().position(|record| record["id"] == keep_id).expect("keep contact exists");
    records[position] = serde_json::Value::Object(merged.clone()); records.retain(|record| record["id"] != discard_id);
    rebuild_metadata(&mut contacts, editor, &timestamp)?;
    write_configured_contacts(paths, &contacts)?;
    Ok((contacts, contacts_settings::editable_settings(&settings), serde_json::Value::Object(merged)))
}

#[tauri::command]
fn merge_contacts(
    app: tauri::AppHandle, request: serde_json::Value,
    write_lock: State<'_, ContactWriteLock>, edit_count: State<'_, EditCount>, audit_log: State<'_, Mutex<audit_log::AuditLog>>,
) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "contact write lock failed".to_owned())?;
    let keep_id = request["keepId"].as_str().ok_or_else(|| "keepId is required".to_owned())?;
    let discard_id = request["discardId"].as_str().ok_or_else(|| "discardId is required".to_owned())?;
    if keep_id == discard_id { return Err("contacts must differ".to_owned()); }
    let paths = current_managed_paths(&app)?;
    let (_, settings, merged) = merge_contacts_at_paths(&paths, &request)?;
    note_auto_backup_edit(&app, &paths, &edit_count);
    append_contact_audit(&audit_log, &paths, "update", keep_id, &contact_timestamp(), editor_name(&settings));
    Ok(merged)
}

const NAME_MERGE_PATHS: &str = "No se pudo acceder a los datos de la aplicación. No se ha cambiado nada.";
const NAME_MERGE_BUSY: &str = "Otra operación está guardando contactos. Inténtalo de nuevo.";

#[tauri::command]
fn preview_name_merge(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    stored_merge::preview(&current_managed_paths(&app).map_err(|_| NAME_MERGE_PATHS.to_owned())?)
}

#[tauri::command]
fn confirm_name_merge(
    app: tauri::AppHandle, fingerprint: String,
    write_lock: State<'_, ContactWriteLock>, edit_count: State<'_, EditCount>, audit_log: State<'_, Mutex<audit_log::AuditLog>>,
) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| NAME_MERGE_BUSY.to_owned())?;
    let paths = current_managed_paths(&app).map_err(|_| NAME_MERGE_PATHS.to_owned())?;
    let confirmed = stored_merge::confirm(&paths, &fingerprint, &audit_log)?;
    // A merge that wrote nothing is not an edit; one that did counts once.
    if confirmed.wrote {
        note_auto_backup_edit(&app, &paths, &edit_count);
    }
    Ok(confirmed.result)
}

#[tauri::command]
async fn browse_for_path(app: tauri::AppHandle, path_type: String) -> Result<Option<String>, String> {
    let dialog = app.dialog().file();
    let selected = match path_type.as_str() {
        "dataFile" => dialog.add_filter("JSON", &["json"]).blocking_pick_file(),
        "backupDirectory" => dialog.blocking_pick_folder(),
        _ => return Err("invalid path selection type".to_owned()),
    };
    Ok(selected.map(|path| path.to_string()))
}

#[tauri::command]
async fn pick_and_import_dataset(
    app: tauri::AppHandle,
    pending: State<'_, json_import::PendingJsonImports>,
    pending_tabular: State<'_, tabular_import::PendingTabularImports>,
) -> Result<serde_json::Value, String> {
    let selected = app
        .dialog()
        .file()
        .set_title("Importar directorio")
        .add_filter("Archivos importables", &["json", "csv", "ods", "xlsx", "xls"])
        .blocking_pick_file();
    let Some(selected) = selected else {
        return Ok(serde_json::json!({ "kind": "cancelled" }));
    };
    let source_path = selected.into_path().map_err(|_| "No se pudo acceder al archivo seleccionado. Elige el archivo de nuevo y comprueba que no esté abierto en otro programa.".to_owned())?;
    tabular_import::preview_selected_file(&current_managed_paths(&app)?, &pending, &pending_tabular, &source_path)
}

#[tauri::command]
async fn preview_csv_import(
    app: tauri::AppHandle,
    pending: State<'_, tabular_import::PendingTabularImports>,
) -> Result<Option<serde_json::Value>, String> {
    let selected = app
        .dialog()
        .file()
        .set_title("Preparar importación de agenda")
        .add_filter("Hojas de cálculo", &["csv", "ods", "xlsx", "xls"])
        .blocking_pick_file();
    let Some(selected) = selected else {
        return Ok(None);
    };
    let source_path = selected.into_path().map_err(|_| "No se pudo acceder al archivo seleccionado. Elige el archivo de nuevo y comprueba que no esté abierto en otro programa.".to_owned())?;
    tabular_import::preview_csv_file(&current_managed_paths(&app)?, &pending, &source_path).map(Some)
}

#[tauri::command]
fn cancel_csv_import_preview(import_token: Option<String>, pending: State<'_, tabular_import::PendingTabularImports>) {
    if let Some(import_token) = import_token {
        tabular_import::cancel_import(&pending, &import_token);
    }
}

#[tauri::command]
fn resolve_csv_import_counts(
    app: tauri::AppHandle,
    import_token: String,
    policies: Vec<serde_json::Value>,
    pending: State<'_, tabular_import::PendingTabularImports>,
) -> Result<serde_json::Value, String> {
    tabular_import::resolve_import_counts(&current_managed_paths(&app)?, &pending, &import_token, &policies)
}

#[tauri::command]
fn import_csv_dataset(
    app: tauri::AppHandle,
    import_token: String,
    policies: Vec<serde_json::Value>,
    pending: State<'_, tabular_import::PendingTabularImports>,
    audit_log: State<'_, Mutex<audit_log::AuditLog>>,
    write_lock: State<'_, ContactWriteLock>,
    edit_count: State<'_, EditCount>,
) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "contact write lock failed".to_owned())?;
    let paths = current_managed_paths(&app)?;
    let outcome = tabular_import::confirm_import(&paths, &pending, &import_token, &policies, &audit_log);
    // An import that wrote nothing is not an edit.
    if outcome.as_ref().map_or_else(|error| error.data_changed, |confirmed| confirmed.wrote) {
        note_auto_backup_edit(&app, &paths, &edit_count);
    }
    outcome.map(|confirmed| confirmed.result).map_err(|error| error.message)
}

#[tauri::command]
fn confirm_json_import(
    app: tauri::AppHandle,
    import_token: String,
    pending: State<'_, json_import::PendingJsonImports>,
    audit_log: State<'_, Mutex<audit_log::AuditLog>>,
    write_lock: State<'_, ContactWriteLock>,
    edit_count: State<'_, EditCount>,
) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "contact write lock failed".to_owned())?;
    let paths = current_managed_paths(&app)?;
    json_import::confirm_json_import(&paths, &pending, &import_token, &audit_log, &edit_count)
}

#[tauri::command]
fn cancel_json_import(import_token: String, pending: State<'_, json_import::PendingJsonImports>) {
    json_import::cancel_json_import(&pending, &import_token);
}

#[tauri::command]
fn create_backup(app: tauri::AppHandle) -> Result<(), String> {
    backups::create_backup(&current_managed_paths(&app)?).map(|_| ()).map_err(|error| error.to_string())
}

const EXPORT_DESTINATION_MESSAGE: &str = "Elige una ubicación fuera de los datos de HospiAgenda para exportar.";

fn empty_beepers_dataset() -> serde_json::Value {
    serde_json::json!({ "version": "1.0.0", "records": [], "importedRecords": [], "teams": [], "teamMemberships": [] })
}

fn read_beepers_for_export(paths: &ManagedPaths) -> Result<serde_json::Value, String> {
    for path in [&paths.beepers_file_path, &paths.legacy_beepers_file_path] {
        match fs_json::read_file_up_to(path, contacts_settings::MAX_JSON_FILE_SIZE_BYTES) {
            Ok(contents) => {
                let mut dataset: serde_json::Value = serde_json::from_slice(&contents).map_err(|_| "invalid beepers JSON".to_owned())?;
                let Some(object) = dataset.as_object_mut() else { return Err("invalid beepers dataset".to_owned()); };
                for key in ["importedRecords", "teams", "teamMemberships"] {
                    if object.get(key).is_none_or(serde_json::Value::is_null) { object.insert(key.to_owned(), serde_json::Value::Array(Vec::new())); }
                }
                validate_beepers_for_export(&dataset)?;
                return Ok(dataset);
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        }
    }
    Ok(empty_beepers_dataset())
}

fn valid_trimmed_string(value: Option<&serde_json::Value>, minimum: usize, maximum: usize) -> bool {
    value.and_then(serde_json::Value::as_str).is_some_and(|value| {
        let length = value.trim().chars().count();
        length >= minimum && length <= maximum
    })
}

fn valid_optional_trimmed_string(value: Option<&serde_json::Value>, maximum: usize) -> bool {
    value.is_none_or(|value| value.as_str().is_some_and(|value| value.trim().chars().count() <= maximum))
}

fn valid_optional_nonempty_trimmed_string(value: Option<&serde_json::Value>, maximum: usize) -> bool {
    value.is_none_or(|value| valid_trimmed_string(Some(value), 1, maximum))
}

fn valid_id(value: Option<&serde_json::Value>, prefix: &str) -> bool {
    value.and_then(serde_json::Value::as_str).is_some_and(|value| {
        value.len() == prefix.len() + 8 && value.starts_with(prefix) && value[prefix.len()..].bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    })
}

fn validate_beepers_for_export(dataset: &serde_json::Value) -> Result<(), String> {
    const MAX_RECORDS: usize = 10_000;
    let object = dataset.as_object().ok_or_else(|| "invalid beepers dataset".to_owned())?;
    if object.get("version") != Some(&serde_json::Value::String("1.0.0".to_owned())) { return Err("invalid beepers dataset".to_owned()); }
    let records = object.get("records").and_then(serde_json::Value::as_array).filter(|items| items.len() <= MAX_RECORDS).ok_or_else(|| "invalid beepers dataset".to_owned())?;
    let imported = object.get("importedRecords").and_then(serde_json::Value::as_array).filter(|items| items.len() <= MAX_RECORDS).ok_or_else(|| "invalid beepers dataset".to_owned())?;
    let teams = object.get("teams").and_then(serde_json::Value::as_array).filter(|items| items.len() <= MAX_RECORDS).ok_or_else(|| "invalid beepers dataset".to_owned())?;
    let memberships = object.get("teamMemberships").and_then(serde_json::Value::as_array).filter(|items| items.len() <= MAX_RECORDS).ok_or_else(|| "invalid beepers dataset".to_owned())?;
    let mut beeper_ids = std::collections::HashSet::new();
    for record in records {
        let record = record.as_object().ok_or_else(|| "invalid beepers dataset".to_owned())?;
        if !valid_id(record.get("id"), "bsc_") || !valid_trimmed_string(record.get("deviceNumber"), 1, 255)
            || !valid_trimmed_string(record.get("assignedTo"), 1, 255) || !valid_trimmed_string(record.get("department"), 1, 255)
            || !valid_trimmed_string(record.get("role"), 1, 255) || !matches!(record.get("shift").and_then(serde_json::Value::as_str), Some("mañana" | "tarde" | "noche"))
            || !valid_optional_trimmed_string(record.get("group"), 255) { return Err("invalid beepers dataset".to_owned()); }
        beeper_ids.insert(record["id"].as_str().expect("validated ID"));
    }
    for record in imported {
        let record = record.as_object().ok_or_else(|| "invalid beepers dataset".to_owned())?;
        if !valid_id(record.get("id"), "ibsc_") || !valid_trimmed_string(record.get("deviceNumber"), 1, 255)
            || !valid_trimmed_string(record.get("department"), 1, 255) || !valid_optional_nonempty_trimmed_string(record.get("holderType"), 255)
            || !valid_optional_trimmed_string(record.get("name"), 255) || !valid_optional_trimmed_string(record.get("category"), 255)
            || !valid_optional_trimmed_string(record.get("service"), 255) || !valid_optional_trimmed_string(record.get("schedule"), 1000)
            || !valid_optional_trimmed_string(record.get("notes"), 4000) || !valid_trimmed_string(record.get("sourceSheet"), 1, 255)
            || !record.get("sourceRow").and_then(serde_json::Value::as_u64).is_some() || !valid_optional_nonempty_trimmed_string(record.get("sourceId"), 255)
            || record.get("manuallyEdited").is_some_and(|value| !value.is_boolean())
            || record.get("sourceFingerprint").is_some_and(|value| !value.as_str().is_some_and(|value| value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase()))) { return Err("invalid beepers dataset".to_owned()); }
        beeper_ids.insert(record["id"].as_str().expect("validated ID"));
    }
    let mut team_ids = std::collections::HashSet::new();
    let mut display_ids = std::collections::HashSet::new();
    for team in teams {
        let team = team.as_object().ok_or_else(|| "invalid beepers dataset".to_owned())?;
        if !valid_trimmed_string(team.get("id"), 1, 255) || !valid_trimmed_string(team.get("name"), 1, 255) || !valid_trimmed_string(team.get("displayId"), 1, 255) { return Err("invalid beepers dataset".to_owned()); }
        let id = team["id"].as_str().expect("validated team ID");
        let display_id = team["displayId"].as_str().expect("validated display ID").trim().to_lowercase();
        if !team_ids.insert(id) || !display_ids.insert(display_id) { return Err("invalid beepers dataset".to_owned()); }
    }
    let mut membership_keys = std::collections::HashSet::new();
    for membership in memberships {
        let membership = membership.as_object().ok_or_else(|| "invalid beepers dataset".to_owned())?;
        if !valid_trimmed_string(membership.get("teamId"), 1, 255) || !valid_trimmed_string(membership.get("beeperId"), 1, 255) { return Err("invalid beepers dataset".to_owned()); }
        let team_id = membership["teamId"].as_str().expect("validated team ID");
        let beeper_id = membership["beeperId"].as_str().expect("validated beeper ID");
        if !team_ids.contains(team_id) || !beeper_ids.contains(beeper_id) || !membership_keys.insert((team_id, beeper_id)) { return Err("invalid beepers dataset".to_owned()); }
    }
    Ok(())
}

fn is_inside(path: &Path, directory: &Path) -> bool {
    path == directory || path.starts_with(directory)
}

fn export_target(paths: &ManagedPaths, contacts_path: &Path, configured_backup_path: &Path, target: &Path) -> Result<PathBuf, String> {
    let parent = target.parent().ok_or_else(|| EXPORT_DESTINATION_MESSAGE.to_owned())?;
    let parent = fs::canonicalize(parent).map_err(|_| EXPORT_DESTINATION_MESSAGE.to_owned())?;
    let name = target.file_name().ok_or_else(|| EXPORT_DESTINATION_MESSAGE.to_owned())?;
    let target = parent.join(name);
    let active_contacts = fs::canonicalize(contacts_path).unwrap_or_else(|_| contacts_path.to_path_buf());
    let data_directory = fs::canonicalize(&paths.data_directory).unwrap_or_else(|_| paths.data_directory.clone());
    let backup_directory = fs::canonicalize(&paths.backup_directory).unwrap_or_else(|_| paths.backup_directory.clone());
    let configured_backup_directory = fs::canonicalize(configured_backup_path).unwrap_or_else(|_| configured_backup_path.to_path_buf());
    if target == active_contacts || is_inside(&target, &data_directory) || is_inside(&target, &backup_directory) || is_inside(&target, &configured_backup_directory) {
        return Err(EXPORT_DESTINATION_MESSAGE.to_owned());
    }
    Ok(target)
}

fn redact_export_metadata_paths(contacts: &mut serde_json::Value) {
    if let Some(metadata) = contacts.get_mut("metadata").and_then(serde_json::Value::as_object_mut) {
        for field in ["generatedFrom", "generatedBy"] {
            if metadata.get(field).and_then(serde_json::Value::as_str).is_some_and(|value| Path::new(value).is_absolute()) {
                metadata.insert(field.to_owned(), serde_json::Value::String("local path redacted".to_owned()));
            }
        }
    }
}

#[tauri::command]
fn export_dataset(app: tauri::AppHandle) -> Result<Option<serde_json::Value>, String> {
    let Some(file) = app.dialog().file().add_filter("JSON", &["json"]).set_file_name("hospiagenda-export.json").blocking_save_file() else { return Ok(None); };
    let path = file.into_path().map_err(|error| error.to_string())?;
    let paths = current_managed_paths(&app)?;
    export_dataset_at_paths(&paths, &path).map(Some)
}

fn export_dataset_at_paths(paths: &ManagedPaths, path: &Path) -> Result<serde_json::Value, String> {
    let mut contacts = contacts_settings::read_configured_contacts_without_writing(&paths).map_err(|error| error.to_string())?;
    redact_export_metadata_paths(&mut contacts);
    let exported_at = contact_timestamp();
    let beepers = read_beepers_for_export(&paths)?;
    let (contacts_path, backup_path, _) = contacts_settings::configured_paths_without_writing(&paths).map_err(|error| error.to_string())?;
    let target = export_target(&paths, &contacts_path, &backup_path, &path)?;
    let output = serde_json::to_vec_pretty(&serde_json::json!({ "format": "hospiagenda-data", "version": "1.0.0", "exportedAt": exported_at, "contacts": contacts, "beepers": beepers }))
        .map_err(|error| error.to_string())?;
    fs_json::write_file_atomically(&target, &output).map_err(|error| error.to_string())?;
    Ok(serde_json::json!({ "fileName": target.file_name().and_then(|name| name.to_str()).unwrap_or("hospiagenda-export.json"), "exportedAt": exported_at, "recordCount": contacts["records"].as_array().map_or(0, Vec::len), "beeperRecordCount": beepers["records"].as_array().map_or(0, Vec::len), "importedBeeperRecordCount": beepers["importedRecords"].as_array().map_or(0, Vec::len) }))
}

#[tauri::command]
fn list_backups(app: tauri::AppHandle) -> Result<Vec<serde_json::Value>, String> {
    let paths = current_managed_paths(&app).map_err(|_| "no se pudo resolver la carpeta de datos".to_owned())?;
    list_backups_at_paths(&paths)
}

fn list_backups_at_paths(paths: &ManagedPaths) -> Result<Vec<serde_json::Value>, String> {
    backups::list_backups(paths)
        .map(|items| items.into_iter().map(backup_item_value).collect())
        .map_err(|error| error.technical_detail())
}

#[tauri::command]
fn restore_backup(
    app: tauri::AppHandle,
    backup_file_name: String,
    audit_log: State<'_, Mutex<audit_log::AuditLog>>,
    write_lock: State<'_, ContactWriteLock>,
) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "contact write lock failed".to_owned())?;
    let paths = current_managed_paths(&app)?;
    restore_backup_at_paths(&paths, &backup_file_name, &audit_log)
}

#[tauri::command]
fn reset_dataset(
    app: tauri::AppHandle,
    audit_log: State<'_, Mutex<audit_log::AuditLog>>,
    write_lock: State<'_, ContactWriteLock>,
) -> Result<serde_json::Value, String> {
    let _guard = write_lock.0.lock().map_err(|_| "contact write lock failed".to_owned())?;
    let paths = current_managed_paths(&app)?;
    reset_dataset_at_paths(&paths, &audit_log)
}

fn restore_backup_at_paths(
    paths: &ManagedPaths,
    backup_file_name: &str,
    audit_log: &Mutex<audit_log::AuditLog>,
) -> Result<serde_json::Value, String> {
    restore_backup_at_paths_with(paths, backup_file_name, audit_log, || {})
}

fn restore_backup_at_paths_with<F>(
    paths: &ManagedPaths,
    backup_file_name: &str,
    audit_log: &Mutex<audit_log::AuditLog>,
    after_restore: F,
) -> Result<serde_json::Value, String>
where
    F: FnOnce(),
{
    let settings = contacts_settings::read_managed_settings(&paths).map_err(|error| error.to_string())?;
    let contacts = backups::restore_backup(paths, backup_file_name).map_err(|error| error.to_string())?;
    after_restore();
    record_restore_audit(audit_log, paths, &settings, contacts["records"].as_array().map_or(0, Vec::len), backup_file_name);
    import_result_value(contacts, &settings)
}

fn reset_dataset_at_paths(
    paths: &ManagedPaths,
    audit_log: &Mutex<audit_log::AuditLog>,
) -> Result<serde_json::Value, String> {
    reset_dataset_at_paths_with(paths, audit_log, || {})
}

fn reset_dataset_at_paths_with<F>(
    paths: &ManagedPaths,
    audit_log: &Mutex<audit_log::AuditLog>,
    after_reset: F,
) -> Result<serde_json::Value, String>
where
    F: FnOnce(),
{
    let settings = contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())?;
    let (contacts, _) = backups::reset_dataset(paths).map_err(|error| error.to_string())?;
    after_reset();
    record_reset_audit(audit_log, paths, &settings);
    bootstrap_value(contacts, &settings)
}

#[tauri::command]
fn recover_audit_log(app: tauri::AppHandle, audit_log: State<'_, Mutex<audit_log::AuditLog>>) -> Result<(), String> {
    let paths = current_managed_paths(&app)?;
    let mut audit_log = audit_log.lock().map_err(|_| "audit log state is unavailable".to_owned())?;
    match audit_log.read_entries(&paths) {
        Ok(_) => Ok(()),
        Err(audit_log::AuditLogError::Integrity { .. }) => audit_log.recover(&paths).map_err(|error| error.to_string()),
        Err(error) => Err(error.to_string()),
    }
}

fn backup_item_value(item: backups::BackupItem) -> serde_json::Value {
    serde_json::json!({
        "fileName": item.file_name,
        "createdAt": item.created_at,
        "sizeBytes": item.size_bytes,
    })
}

fn bootstrap_value(contacts: contacts_settings::ContactsDataset, settings: &serde_json::Value) -> Result<serde_json::Value, String> {
    Ok(serde_json::json!({
        "contacts": contacts,
        "settings": contacts_settings::editable_settings(settings),
    }))
}

fn import_result_value(contacts: contacts_settings::ContactsDataset, settings: &serde_json::Value) -> Result<serde_json::Value, String> {
    let record_count = contacts["records"].as_array().map_or(0, Vec::len);
    let mut result = bootstrap_value(contacts, settings)?;
    result["recordCount"] = serde_json::Value::from(record_count);
    Ok(result)
}

fn record_restore_audit(
    audit_log: &Mutex<audit_log::AuditLog>,
    paths: &ManagedPaths,
    settings: &serde_json::Value,
    records_affected: usize,
    import_source: &str,
) {
    append_audit_nonblocking(audit_log, paths, settings, "restore-from-backup", records_affected, Some(import_source));
}

fn record_reset_audit(audit_log: &Mutex<audit_log::AuditLog>, paths: &ManagedPaths, settings: &serde_json::Value) {
    append_audit_nonblocking(audit_log, paths, settings, "reset", 0, None);
}

fn append_audit_nonblocking(
    audit_log: &Mutex<audit_log::AuditLog>,
    paths: &ManagedPaths,
    settings: &serde_json::Value,
    action: &str,
    records_affected: usize,
    import_source: Option<&str>,
) {
    append_audit_at(audit_log, paths, settings, action, records_affected, import_source, &backups::format_rfc3339(std::time::SystemTime::now()));
}

fn append_audit_at(
    audit_log: &Mutex<audit_log::AuditLog>,
    paths: &ManagedPaths,
    settings: &serde_json::Value,
    action: &str,
    records_affected: usize,
    import_source: Option<&str>,
    timestamp: &str,
) {
    let Ok(mut audit_log) = audit_log.lock() else { return; };
    let mut entry = serde_json::json!({
        "timestamp": timestamp,
        "editor": settings["editorName"].as_str().filter(|name| !name.trim().is_empty()).unwrap_or("Editor local"),
        "action": action,
        "recordsAffected": records_affected,
    });
    if let Some(import_source) = import_source {
        entry["importSource"] = serde_json::Value::String(import_source.to_owned());
    }
    let _ = audit_log.append(paths, entry);
}

fn auto_backup_delay(settings: &serde_json::Value) -> Option<Duration> {
    let backup = settings.pointer("/ui/autoBackup")?;
    if !backup.get("enabled")?.as_bool()? || backup.get("trigger")?.as_str()? != "intervalHours" {
        return None;
    }
    Some(Duration::from_secs(backup.get("intervalHours")?.as_u64()?.saturating_mul(60 * 60)))
}

fn starts_backup_on_launch(settings: &serde_json::Value) -> bool {
    settings.pointer("/ui/autoBackup/enabled").and_then(serde_json::Value::as_bool).unwrap_or(false)
        && settings.pointer("/ui/autoBackup/trigger").and_then(serde_json::Value::as_str) == Some("launch")
}

fn run_auto_backup_schedule<F, S, E>(settings: &serde_json::Value, mut backup: F, mut sleep: S, mut emit_failure: E)
where
    F: FnMut() -> Result<(), String>,
    S: FnMut(Duration) -> bool,
    E: FnMut(serde_json::Value),
{
    if starts_backup_on_launch(settings) {
        emit_auto_backup_result(&mut backup, &mut emit_failure);
        return;
    }

    let Some(delay) = auto_backup_delay(settings) else { return; };
    while sleep(delay) {
        emit_auto_backup_result(&mut backup, &mut emit_failure);
    }
}

fn emit_auto_backup_result<F, E>(backup: &mut F, emit_failure: &mut E)
where
    F: FnMut() -> Result<(), String>,
    E: FnMut(serde_json::Value),
{
    if let Err(message) = backup() {
        emit_failure(serde_json::json!({ "message": message }));
    }
}

fn create_auto_backup(paths: &ManagedPaths) -> Result<(), String> {
    backups::create_auto_backup(paths).map(|_| ()).map_err(|error| error.to_string())
}

fn initialize_auto_backup_settings(paths: &ManagedPaths) -> Result<serde_json::Value, String> {
    contacts_settings::bootstrap(paths).map_err(|error| error.to_string())?;
    contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())
}

fn initialize_and_run_auto_backup<F, S, E>(
    paths: &ManagedPaths,
    backup: F,
    sleep: S,
    emit_failure: E,
) -> Result<(), String>
where
    F: FnMut() -> Result<(), String>,
    S: FnMut(Duration) -> bool,
    E: FnMut(serde_json::Value),
{
    let settings = initialize_auto_backup_settings(paths)?;
    run_auto_backup_schedule(&settings, backup, sleep, emit_failure);
    Ok(())
}

fn start_auto_backup_once<F>(started: &Mutex<bool>, launch: F) -> Result<(), String>
where
    F: FnOnce(),
{
    let mut started = started.lock().map_err(|_| "automatic backup scheduler is unavailable".to_owned())?;
    if *started {
        return Ok(());
    }
    *started = true;
    drop(started);
    launch();
    Ok(())
}

#[tauri::command(async)]
fn check_directory_update(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    directory_update::check_release(&current_managed_paths(&app)?)
}

#[tauri::command(async)]
fn preview_directory_update(
    app: tauri::AppHandle,
    pending: State<'_, json_import::PendingJsonImports>,
    audit_log: State<'_, Mutex<audit_log::AuditLog>>,
    edit_count: State<'_, EditCount>,
) -> Result<serde_json::Value, String> {
    let paths = current_managed_paths(&app)?;
    let flow = directory_update::JsonImportAdapter { paths: &paths, pending: &pending, audit_log: &audit_log, edit_count: &edit_count };
    directory_update::preview_release(&paths, &flow)
}

#[tauri::command(async)]
fn confirm_directory_update(
    app: tauri::AppHandle,
    release: String,
    import_token: String,
    pending: State<'_, json_import::PendingJsonImports>,
    audit_log: State<'_, Mutex<audit_log::AuditLog>>,
    write_lock: State<'_, ContactWriteLock>,
    edit_count: State<'_, EditCount>,
) -> Result<serde_json::Value, String> {
    let paths = current_managed_paths(&app)?;
    let flow = directory_update::JsonImportAdapter { paths: &paths, pending: &pending, audit_log: &audit_log, edit_count: &edit_count };
    directory_update::apply_release(&paths, &write_lock.0, &flow, &release, &import_token)
}

#[tauri::command]
fn cancel_directory_update(import_token: String, pending: State<'_, json_import::PendingJsonImports>) {
    json_import::cancel_json_import(&pending, &import_token);
}

#[tauri::command(async)]
fn defer_directory_update(app: tauri::AppHandle, release: String, until_ms: u64, write_lock: State<'_, ContactWriteLock>) -> Result<(), String> {
    directory_update::defer_release(&current_managed_paths(&app)?, &write_lock.0, &release, until_ms)
}

#[tauri::command(async)]
fn clear_skipped_directory_update(app: tauri::AppHandle, write_lock: State<'_, ContactWriteLock>) -> Result<(), String> {
    directory_update::clear_skipped(&current_managed_paths(&app)?, &write_lock.0)
}

#[tauri::command(async)]
fn skip_directory_update(app: tauri::AppHandle, release: String, write_lock: State<'_, ContactWriteLock>) -> Result<(), String> {
    directory_update::skip_release(&current_managed_paths(&app)?, &write_lock.0, &release)
}

#[tauri::command]
fn start_auto_backup(app: tauri::AppHandle, started: State<'_, Mutex<bool>>) -> Result<(), String> {
    start_auto_backup_once(&started, || run_auto_backup(app))?;
    Ok(())
}

fn run_auto_backup(app: tauri::AppHandle) {
    thread::spawn(move || {
        let paths = match current_managed_paths(&app) {
            Ok(paths) => paths,
            Err(message) => {
                let _ = app.emit(AUTO_BACKUP_FAILURE_EVENT, serde_json::json!({ "message": message }));
                return;
            }
        };
        let result = initialize_and_run_auto_backup(
            &paths,
            || create_auto_backup(&paths),
            |delay| { thread::sleep(delay); true },
            |payload| { let _ = app.emit(AUTO_BACKUP_FAILURE_EVENT, payload); },
        );
        if let Err(error) = result {
            let _ = app.emit(AUTO_BACKUP_FAILURE_EVENT, serde_json::json!({ "message": error }));
        }
    });
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(Mutex::new(audit_log::AuditLog::new()))
        .manage(Mutex::new(false))
        .manage(ContactWriteLock(Mutex::new(())))
        .manage(EditCount(Mutex::new(0)))
        .manage(json_import::PendingJsonImports::default())
        .manage(tabular_import::PendingTabularImports::default())
        .setup(|app| {
            if let Ok(paths) = current_managed_paths(app.handle()) {
                let _ = app.state::<Mutex<audit_log::AuditLog>>().lock()
                    .map(|mut audit_log| audit_log.ensure_initialized(&paths));
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_bootstrap_data,
            get_settings_defaults,
            list_beepers,
            add_beeper,
            update_beeper,
            delete_beeper,
            list_imported_beepers,
            update_imported_beeper,
            list_beeper_teams,
            list_beeper_team_memberships,
            add_beeper_team,
            update_beeper_team,
            delete_beeper_team,
            set_beeper_team_members,
            save_settings,
            browse_for_path,
            create_record,
            update_record,
            delete_record,
            detect_duplicates,
            merge_contacts,
            preview_name_merge,
            confirm_name_merge,
            create_backup,
            export_dataset,
            list_backups,
            restore_backup,
            reset_dataset,
            recover_audit_log,
            start_auto_backup,
            check_directory_update,
            preview_directory_update,
            confirm_directory_update,
            cancel_directory_update,
            defer_directory_update,
            skip_directory_update,
            clear_skipped_directory_update,
            pick_and_import_dataset,
            confirm_json_import,
            cancel_json_import,
            preview_csv_import,
            cancel_csv_import_preview,
            resolve_csv_import_counts,
            import_csv_dataset,
        ])
        .run(tauri::generate_context!())
        .expect("error while running HospiAgenda")
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::{atomic::{AtomicU64, AtomicUsize, Ordering}, Mutex},
    };

    use serde_json::{json, Value};

    use super::{
        auto_backup_delay, initialize_and_run_auto_backup, initialize_auto_backup_settings,
        reset_dataset_at_paths_with, resolve_app_data_root, restore_backup_at_paths_with, run_auto_backup_schedule,
        start_auto_backup_once, starts_backup_on_launch,
    };

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);

    fn initialized_paths() -> crate::data_paths::ManagedPaths {
        let directory = std::env::temp_dir().join(format!(
            "hospiagenda-main-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed),
        ));
        let paths = crate::data_paths::managed_paths(&directory);
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::create_dir_all(&paths.backup_directory).unwrap();
        crate::contacts_settings::write_settings(
            &paths.settings_file_path,
            &crate::contacts_settings::default_settings(&paths),
        )
        .unwrap();
        crate::contacts_settings::write_contacts(
            &paths.contacts_file_path,
            &crate::contacts_settings::default_contacts(),
        )
        .unwrap();
        paths
    }

    #[test]
    fn portable_root_does_not_call_the_platform_fallback() {
        let portable_root = Path::new("/Volumes/HospiAgenda");

        let root = resolve_app_data_root(
            &portable_root.join("HospiAgenda"),
            None,
            true,
            || Err("platform data directory is unavailable".to_owned()),
        )
        .unwrap();

        assert_eq!(root, portable_root.join("portable-data"));
    }

    #[test]
    fn development_uses_the_platform_fallback() {
        let fallback = PathBuf::from("/tmp/hospiagenda-data");

        let root = resolve_app_data_root(
            Path::new("/tmp/HospiAgenda"),
            None,
            false,
            || Ok(fallback.clone()),
        )
        .unwrap();

        assert_eq!(root, fallback);
    }

    #[test]
    fn schedules_enabled_interval_backups() {
        let settings = json!({ "ui": { "autoBackup": { "enabled": true, "trigger": "intervalHours", "intervalHours": 2 } } });

        assert_eq!(auto_backup_delay(&settings), Some(std::time::Duration::from_secs(7_200)));
    }

    #[test]
    fn starts_enabled_launch_backups_once() {
        let settings = json!({ "ui": { "autoBackup": { "enabled": true, "trigger": "launch" } } });

        assert!(starts_backup_on_launch(&settings));
        assert!(auto_backup_delay(&settings).is_none());
    }

    #[test]
    fn fresh_profile_initializes_before_launch_backup_runs() {
        let directory = std::env::temp_dir().join(format!(
            "hospiagenda-scheduler-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed),
        ));
        let paths = crate::data_paths::managed_paths(&directory);
        fs::create_dir_all(&paths.app_data_root).unwrap();

        initialize_and_run_auto_backup(
            &paths,
            || panic!("default backup is disabled"),
            |_| panic!("default backup is disabled"),
            |_| panic!("default backup is disabled"),
        )
        .unwrap();

        let mut settings = initialize_auto_backup_settings(&paths).unwrap();
        settings["ui"]["autoBackup"]["enabled"] = Value::Bool(true);
        settings["ui"]["autoBackup"]["trigger"] = Value::String("launch".to_owned());
        crate::contacts_settings::write_settings(&paths.settings_file_path, &settings).unwrap();
        let mut backups = 0;
        initialize_and_run_auto_backup(
            &paths,
            || { backups += 1; Ok(()) },
            |_| panic!("launch must not sleep"),
            |_| panic!("backup must succeed"),
        )
        .unwrap();

        assert_eq!(backups, 1);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn does_not_schedule_disabled_or_edit_count_backups() {
        let disabled = json!({ "ui": { "autoBackup": { "enabled": false, "trigger": "intervalHours", "intervalHours": 2 } } });
        let edit_count = json!({ "ui": { "autoBackup": { "enabled": true, "trigger": "editCount", "intervalHours": 2 } } });

        assert!(auto_backup_delay(&disabled).is_none());
        assert!(!starts_backup_on_launch(&edit_count));
        assert!(auto_backup_delay(&edit_count).is_none());
    }

    #[test]
    fn restore_and_reset_record_audit_entries_through_their_operations() {
        let paths = initialized_paths();
        crate::backups::create_backup(&paths).unwrap();
        let backup_name = crate::backups::list_backups(&paths).unwrap().remove(0).file_name;
        let audit_log = Mutex::new(crate::audit_log::AuditLog::new());
        audit_log.lock().unwrap().ensure_initialized(&paths).unwrap();

        let restored = restore_backup_at_paths_with(&paths, &backup_name, &audit_log, || {}).unwrap();
        assert_eq!(restored["recordCount"], restored["contacts"]["records"].as_array().unwrap().len());
        reset_dataset_at_paths_with(&paths, &audit_log, || {}).unwrap();

        let entries = audit_log.lock().unwrap().read_entries(&paths).unwrap();
        assert_eq!(entries.iter().map(|entry| entry["action"].as_str()).collect::<Vec<_>>(), [Some("restore-from-backup"), Some("reset")]);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn corrupt_audit_does_not_block_a_completed_reset_operation() {
        let paths = initialized_paths();
        let audit_log = Mutex::new(crate::audit_log::AuditLog::new());
        fs::write(&paths.audit_log_file_path, b"{ corrupt").unwrap();

        let result = reset_dataset_at_paths_with(&paths, &audit_log, || {}).unwrap();

        assert_eq!(result["contacts"]["records"], json!([]));
        assert_eq!(crate::contacts_settings::read_contacts(&paths.contacts_file_path).unwrap()["records"], json!([]));
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn does_not_reread_settings_after_restore_or_reset() {
        let paths = initialized_paths();
        crate::backups::create_backup(&paths).unwrap();
        let backup_name = crate::backups::list_backups(&paths).unwrap().remove(0).file_name;
        let audit_log = Mutex::new(crate::audit_log::AuditLog::new());

        let restored = restore_backup_at_paths_with(&paths, &backup_name, &audit_log, || {
            fs::remove_file(&paths.settings_file_path).unwrap();
        });

        assert!(restored.is_ok());
        crate::contacts_settings::write_settings(&paths.settings_file_path, &crate::contacts_settings::default_settings(&paths)).unwrap();
        let reset = reset_dataset_at_paths_with(&paths, &audit_log, || {
            fs::remove_file(&paths.settings_file_path).unwrap();
        });
        assert!(reset.is_ok());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn launch_and_interval_schedule_execute_automatic_backups() {
        let launch = json!({ "ui": { "autoBackup": { "enabled": true, "trigger": "launch" } } });
        let interval = json!({ "ui": { "autoBackup": { "enabled": true, "trigger": "intervalHours", "intervalHours": 2 } } });
        let mut launches = 0;
        let mut intervals = 0;

        run_auto_backup_schedule(&launch, || { launches += 1; Ok(()) }, |_| panic!("launch must not sleep"), |_| panic!("launch backup succeeded"));
        let mut sleeps = 0;
        run_auto_backup_schedule(&interval, || { intervals += 1; Ok(()) }, |_| {
            sleeps += 1;
            sleeps == 1
        }, |_| panic!("interval backup succeeded"));

        assert_eq!((launches, intervals), (1, 1));
    }

    #[test]
    fn automatic_backup_failures_emit_the_failure_payload() {
        let mut payload = Value::Null;

        run_auto_backup_schedule(
            &json!({ "ui": { "autoBackup": { "enabled": true, "trigger": "launch" } } }),
            || Err("backup unavailable".to_owned()),
            |_| panic!("launch must not sleep"),
            |failure| payload = failure,
        );

        assert_eq!(payload, json!({ "message": "backup unavailable" }));
    }

    #[test]
    fn starts_the_automatic_backup_scheduler_once_after_listener_registration() {
        let started = Mutex::new(false);
        let launches = AtomicUsize::new(0);

        start_auto_backup_once(&started, || { launches.fetch_add(1, Ordering::Relaxed); }).unwrap();
        start_auto_backup_once(&started, || { launches.fetch_add(1, Ordering::Relaxed); }).unwrap();

        assert_eq!(launches.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn merge_methods_deduplicates_normalized_entries_and_keeps_one_primary() {
        let mut phones = json!([
            { "id": "one", "number": "+34 600 000 000", "isPrimary": true },
            { "id": "two", "number": "700", "isPrimary": true }
        ]);
        let discarded = json!([
            { "id": "three", "number": "600000000", "isPrimary": true },
            { "id": "four", "number": "800", "isPrimary": true }
        ]);

        super::merge_methods("phones", &mut phones, &discarded);

        let values = phones.as_array().unwrap();
        assert_eq!(values.len(), 3);
        assert_eq!(values.iter().filter(|entry| entry["isPrimary"] == true).count(), 1);
    }

    #[test]
    fn merge_custom_fields_and_tags_keep_the_existing_normalized_value() {
        let mut fields = json!([{ "id": "one", "key": "Local", "value": "A" }]);
        let discarded_fields = json!([
            { "id": "two", "key": " local ", "value": "B" },
            { "id": "three", "key": "Extension", "value": "2" }
        ]);
        let mut tags = json!(["Urgente"]);
        let discarded_tags = json!([" urgente ", "Nuevo"]);

        super::merge_custom_fields(&mut fields, &discarded_fields);
        super::union_tags(&mut tags, &discarded_tags);

        assert_eq!(fields, json!([
            { "id": "one", "key": "Local", "value": "A" },
            { "id": "three", "key": "Extension", "value": "2" }
        ]));
        assert_eq!(tags, json!(["Urgente", "Nuevo"]));
    }

    #[test]
    fn record_id_avoids_existing_ids() {
        let existing = vec![json!({ "id": "cnt_00000000" })];
        let id = super::record_id(&existing).unwrap();
        assert_ne!(id, "cnt_00000000");
    }

    #[test]
    fn rebuild_metadata_updates_record_and_catalog_counts() {
        let mut dataset = json!({
            "records": [
                { "type": "person", "organization": { "area": "sanitaria-asistencial" } },
                { "type": "person", "organization": { "area": "gestion-administracion" } },
                { "type": "service", "organization": {} }
            ],
            "metadata": {}
        });

        super::rebuild_metadata(&mut dataset, "Editor", "2026-11-28T00:00:00.000Z").unwrap();

        assert_eq!(dataset["metadata"]["recordCount"], 3);
        assert_eq!(dataset["metadata"]["typeCounts"], json!({ "person": 2, "service": 1 }));
        assert_eq!(dataset["metadata"]["areaCounts"], json!({ "sanitaria-asistencial": 1, "gestion-administracion": 1 }));
    }

    #[test]
    fn duplicate_detection_reports_persisted_record_pairs() {
        let mut contacts = crate::contacts_settings::default_contacts();
        let records = contacts["records"].as_array_mut().unwrap();
        records[1]["externalId"] = records[0]["externalId"].clone();

        let detected = super::detect_duplicates_in_records(records);

        assert_eq!(detected["checkedCount"], 2);
        assert_eq!(detected["pairCount"], 1);
        assert_eq!(detected["pairs"][0]["reasons"][0], "externalId");
    }

    #[test]
    fn duplicate_detection_normalizes_accented_precomposed_and_decomposed_names() {
        let mut records = crate::contacts_settings::default_contacts()["records"].as_array().unwrap().clone();
        records[0]["id"] = json!("first");
        records[0]["displayName"] = json!("Juan García");
        records[1]["id"] = json!("second");
        records[1]["displayName"] = json!("Juan Garcia");
        let mut decomposed = records[0].clone();
        decomposed["id"] = json!("third");
        decomposed["displayName"] = json!("Juan Garci\u{301}a");
        records.push(decomposed);

        let detected = super::detect_duplicates_in_records(&records);

        assert_eq!(detected["pairCount"], 3);
        assert!(detected["pairs"].as_array().unwrap().iter().all(|pair| pair["reasons"].as_array().unwrap().contains(&json!("displayName"))));
    }

    #[test]
    fn contact_mutations_persist_create_update_and_delete() {
        let paths = initialized_paths();
        let mut record = crate::contacts_settings::default_contacts()["records"][0].clone();
        record.as_object_mut().unwrap().remove("id");
        record.as_object_mut().unwrap().remove("audit");
        record["displayName"] = json!("Nueva persona");

        let (_, _, id) = super::create_record_at_paths(&paths, &record).unwrap();
        let mut edited = crate::contacts_settings::read_configured_contacts(&paths).unwrap()["records"].as_array().unwrap().iter().find(|item| item["id"] == id).unwrap().clone();
        edited["displayName"] = json!("Persona editada");
        super::update_record_at_paths(&paths, &id, &edited).unwrap();
        assert_eq!(crate::contacts_settings::read_configured_contacts(&paths).unwrap()["records"].as_array().unwrap().iter().find(|item| item["id"] == id).unwrap()["displayName"], "Persona editada");
        super::delete_record_at_paths(&paths, &id).unwrap();
        assert!(!crate::contacts_settings::read_configured_contacts(&paths).unwrap()["records"].as_array().unwrap().iter().any(|item| item["id"] == id));
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn merge_mutation_persists_survivor() {
        let paths = initialized_paths();
        let contacts = crate::contacts_settings::read_configured_contacts(&paths).unwrap();
        let records = contacts["records"].as_array().unwrap();
        let request = json!({ "keepId": records[0]["id"], "discardId": records[1]["id"] });

        let (_, _, survivor) = super::merge_contacts_at_paths(&paths, &request).unwrap();

        let persisted = crate::contacts_settings::read_configured_contacts(&paths).unwrap();
        assert_eq!(persisted["records"].as_array().unwrap().len(), 1);
        assert_eq!(persisted["records"][0]["id"], survivor["id"]);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn failed_contact_write_keeps_previous_json() {
        let paths = initialized_paths();
        let before = fs::read(&paths.contacts_file_path).unwrap();
        let mut record = crate::contacts_settings::default_contacts()["records"][0].clone();
        record.as_object_mut().unwrap().remove("id");
        record.as_object_mut().unwrap().remove("audit");
        record["type"] = json!("invalid");

        assert!(super::create_record_at_paths(&paths, &record).is_err());
        assert_eq!(fs::read(&paths.contacts_file_path).unwrap(), before);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn export_reads_legacy_beepers_without_migrating_it() {
        let paths = initialized_paths();
        fs::write(&paths.legacy_beepers_file_path, serde_json::to_vec(&json!({
            "version": "1.0.0", "records": [], "importedRecords": null, "teams": null, "teamMemberships": null
        })).unwrap()).unwrap();

        let beepers = super::read_beepers_for_export(&paths).unwrap();

        assert_eq!(beepers["importedRecords"], json!([]));
        assert!(!paths.beepers_file_path.exists());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    fn valid_beepers() -> Value {
        json!({
            "version": "1.0.0",
            "records": [{
                "id": "bsc_1234abcd", "deviceNumber": "100", "assignedTo": "Ana",
                "department": "UCI", "role": "Nurse", "shift": "mañana"
            }],
            "importedRecords": [],
            "teams": [{ "id": "team-1", "name": "UCI", "displayId": "uci" }],
            "teamMemberships": [{ "teamId": "team-1", "beeperId": "bsc_1234abcd" }]
        })
    }

    fn write_oversized_beepers(path: &Path) {
        let mut beepers = valid_beepers();
        beepers["padding"] = json!("x".repeat(crate::contacts_settings::MAX_JSON_FILE_SIZE_BYTES));
        fs::write(path, serde_json::to_vec(&beepers).unwrap()).unwrap();
    }

    #[test]
    fn export_rejects_oversized_current_beepers_without_replacing_destination() {
        let paths = initialized_paths();
        let external = std::env::temp_dir().join(format!("hospiagenda-export-{}", SEQUENCE.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&external).unwrap();
        let destination = external.join("export.json");
        fs::write(&destination, b"keep").unwrap();
        write_oversized_beepers(&paths.beepers_file_path);

        assert!(super::export_dataset_at_paths(&paths, &destination).is_err());
        assert_eq!(fs::read(&destination).unwrap(), b"keep");

        fs::remove_dir_all(paths.app_data_root).unwrap();
        fs::remove_dir_all(external).unwrap();
    }

    #[test]
    fn export_rejects_oversized_legacy_beepers_without_replacing_destination() {
        let paths = initialized_paths();
        let external = std::env::temp_dir().join(format!("hospiagenda-export-{}", SEQUENCE.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&external).unwrap();
        let destination = external.join("export.json");
        fs::write(&destination, b"keep").unwrap();
        write_oversized_beepers(&paths.legacy_beepers_file_path);

        assert!(super::export_dataset_at_paths(&paths, &destination).is_err());
        assert_eq!(fs::read(&destination).unwrap(), b"keep");

        fs::remove_dir_all(paths.app_data_root).unwrap();
        fs::remove_dir_all(external).unwrap();
    }

    #[test]
    fn export_beeper_validation_rejects_invalid_record_ids() {
        let mut beepers = valid_beepers();
        beepers["records"][0]["id"] = json!("invalid");

        assert!(super::validate_beepers_for_export(&beepers).is_err());
    }

    #[test]
    fn export_beeper_validation_rejects_dangling_memberships() {
        let mut beepers = valid_beepers();
        beepers["teamMemberships"][0]["beeperId"] = json!("bsc_deadbeef");

        assert!(super::validate_beepers_for_export(&beepers).is_err());
    }

    #[test]
    fn export_beeper_validation_accepts_valid_dataset() {
        assert!(super::validate_beepers_for_export(&valid_beepers()).is_ok());
    }

    #[test]
    fn listing_backups_reports_the_technical_detail_of_a_failure() {
        let paths = initialized_paths();
        fs::remove_dir_all(&paths.backup_directory).unwrap();
        fs::write(&paths.backup_directory, b"x").unwrap();

        let message = super::list_backups_at_paths(&paths).unwrap_err();

        assert!(message.starts_with("operación: "), "{message}");
        assert!(message.contains("código del sistema:"), "{message}");
    }

    #[test]
    fn changing_data_path_copies_contacts_before_persisting_settings() {
        let paths = initialized_paths();
        let external = std::env::temp_dir().join(format!("hospiagenda-external-{}", SEQUENCE.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&external).unwrap();
        let destination = external.join("contacts.json");
        let mut settings = crate::contacts_settings::editable_settings(&crate::contacts_settings::read_managed_settings(&paths).unwrap());
        settings["dataFilePath"] = json!(destination);

        let (_, changed) = super::save_settings_at_paths(&paths, &settings).unwrap();

        assert!(changed);
        assert_eq!(crate::contacts_settings::read_contacts(&destination).unwrap(), crate::contacts_settings::read_contacts(&paths.contacts_file_path).unwrap());
        assert_eq!(crate::contacts_settings::read_managed_settings(&paths).unwrap()["managedPaths"]["dataFilePath"], false);
        fs::remove_dir_all(paths.app_data_root).unwrap();
        fs::remove_dir_all(external).unwrap();
    }

    #[test]
    fn saving_auto_backup_settings_resets_edit_count_when_backup_mode_changes() {
        let paths = initialized_paths();
        let edit_count = super::EditCount(Mutex::new(7));
        let mut settings = crate::contacts_settings::editable_settings(
            &crate::contacts_settings::read_managed_settings(&paths).unwrap(),
        );
        settings["ui"]["autoBackup"]["enabled"] = Value::Bool(true);
        settings["ui"]["autoBackup"]["trigger"] = Value::String("editCount".to_owned());
        settings["ui"]["autoBackup"]["editCountThreshold"] = json!(2);

        super::save_settings_and_reset_edit_count_at_paths(&paths, &settings, &edit_count).unwrap();
        assert_eq!(*edit_count.0.lock().unwrap(), 0);

        *edit_count.0.lock().unwrap() = 7;
        settings["editorName"] = json!("Different editor");
        super::save_settings_and_reset_edit_count_at_paths(&paths, &settings, &edit_count).unwrap();
        assert_eq!(*edit_count.0.lock().unwrap(), 7);

        *edit_count.0.lock().unwrap() = 7;
        settings["ui"]["autoBackup"]["trigger"] = Value::String("launch".to_owned());
        super::save_settings_and_reset_edit_count_at_paths(&paths, &settings, &edit_count).unwrap();
        assert_eq!(*edit_count.0.lock().unwrap(), 0);

        *edit_count.0.lock().unwrap() = 7;
        settings["ui"]["autoBackup"]["trigger"] = Value::String("editCount".to_owned());
        super::save_settings_and_reset_edit_count_at_paths(&paths, &settings, &edit_count).unwrap();
        assert_eq!(*edit_count.0.lock().unwrap(), 0);

        *edit_count.0.lock().unwrap() = 7;
        settings["ui"]["autoBackup"]["editCountThreshold"] = json!(3);
        super::save_settings_and_reset_edit_count_at_paths(&paths, &settings, &edit_count).unwrap();
        assert_eq!(*edit_count.0.lock().unwrap(), 0);

        *edit_count.0.lock().unwrap() = 7;
        settings["ui"]["autoBackup"]["enabled"] = Value::Bool(false);
        super::save_settings_and_reset_edit_count_at_paths(&paths, &settings, &edit_count).unwrap();
        assert_eq!(*edit_count.0.lock().unwrap(), 0);

        settings["ui"]["autoBackup"]["enabled"] = Value::Bool(true);
        settings["ui"]["autoBackup"]["trigger"] = Value::String("editCount".to_owned());
        super::save_settings_and_reset_edit_count_at_paths(&paths, &settings, &edit_count).unwrap();
        let external = std::env::temp_dir().join(format!("hospiagenda-external-{}", SEQUENCE.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&external).unwrap();
        settings["dataFilePath"] = json!(external.join("contacts.json"));
        *edit_count.0.lock().unwrap() = 7;
        super::save_settings_and_reset_edit_count_at_paths(&paths, &settings, &edit_count).unwrap();
        assert_eq!(*edit_count.0.lock().unwrap(), 0);

        fs::remove_dir_all(paths.app_data_root).unwrap();
        fs::remove_dir_all(external).unwrap();
    }

    #[test]
    fn failed_settings_save_keeps_edit_count_and_previous_data() {
        let paths = initialized_paths();
        let edit_count = super::EditCount(Mutex::new(7));
        let previous = crate::contacts_settings::read_managed_settings(&paths).unwrap();
        let contacts = crate::contacts_settings::read_contacts(&paths.contacts_file_path).unwrap();
        let mut settings = crate::contacts_settings::editable_settings(&previous);
        settings["dataFilePath"] = json!(paths.app_data_root.join("missing").join("contacts.json"));
        settings["ui"]["autoBackup"]["enabled"] = Value::Bool(true);
        settings["ui"]["autoBackup"]["trigger"] = Value::String("editCount".to_owned());
        settings["ui"]["autoBackup"]["editCountThreshold"] = json!(2);

        assert!(super::save_settings_and_reset_edit_count_at_paths(&paths, &settings, &edit_count).is_err());
        assert_eq!(*edit_count.0.lock().unwrap(), 7);
        assert_eq!(crate::contacts_settings::read_managed_settings(&paths).unwrap(), previous);
        assert_eq!(crate::contacts_settings::read_contacts(&paths.contacts_file_path).unwrap(), contacts);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn settings_reject_data_path_collision_before_writes() {
        let paths = initialized_paths();
        let previous = crate::contacts_settings::read_managed_settings(&paths).unwrap();
        let mut settings = crate::contacts_settings::editable_settings(&previous);
        settings["dataFilePath"] = json!(paths.settings_file_path);

        assert!(super::save_settings_at_paths(&paths, &settings).is_err());
        assert_eq!(crate::contacts_settings::read_managed_settings(&paths).unwrap(), previous);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn settings_reject_data_path_collision_through_normalized_alias() {
        let paths = initialized_paths();
        let previous = crate::contacts_settings::read_managed_settings(&paths).unwrap();
        let mut settings = crate::contacts_settings::editable_settings(&previous);
        let alias = paths.data_directory.join("..").join(paths.data_directory.file_name().unwrap()).join("settings.json");
        settings["dataFilePath"] = json!(alias);

        assert!(super::save_settings_at_paths(&paths, &settings).is_err());
        assert_eq!(crate::contacts_settings::read_managed_settings(&paths).unwrap(), previous);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn export_path_redaction_keeps_metadata_importable() {
        let mut contacts = crate::contacts_settings::default_contacts();
        contacts["metadata"]["generatedFrom"] = json!("/private/contacts.json");
        contacts["metadata"]["generatedBy"] = json!("/private/HospiAgenda");

        super::redact_export_metadata_paths(&mut contacts);
        let round_trip = serde_json::to_vec(&contacts).unwrap();
        let parsed = crate::contacts_settings::parse_contacts_bytes(&round_trip, Path::new("contacts.json")).unwrap();

        assert_eq!(parsed["metadata"]["generatedFrom"], "local path redacted");
        assert_eq!(parsed["metadata"]["generatedBy"], "local path redacted");
    }

    #[test]
    fn export_rejects_active_and_managed_destinations() {
        let paths = initialized_paths();
        let external = std::env::temp_dir().join(format!("hospiagenda-export-{}", SEQUENCE.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&external).unwrap();

        assert!(super::export_target(&paths, &paths.contacts_file_path, &paths.backup_directory, &paths.contacts_file_path).is_err());
        assert!(super::export_target(&paths, &paths.contacts_file_path, &paths.backup_directory, &paths.data_directory.join("copy.json")).is_err());
        assert!(super::export_target(&paths, &paths.contacts_file_path, &paths.backup_directory, &paths.backup_directory.join("copy.json")).is_err());
        assert_eq!(
            super::export_target(&paths, &paths.contacts_file_path, &paths.backup_directory, &external.join("copy.json")).unwrap(),
            fs::canonicalize(&external).unwrap().join("copy.json")
        );

        fs::remove_dir_all(paths.app_data_root).unwrap();
        fs::remove_dir_all(external).unwrap();
    }

    #[test]
    fn exporting_leaves_stale_settings_untouched() {
        let paths = initialized_paths();
        let external = std::env::temp_dir().join(format!("hospiagenda-export-{}", SEQUENCE.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir_all(&external).unwrap();
        let before = crate::contacts_settings::stale_settings::make_stale(&paths);

        super::export_dataset_at_paths(&paths, &external.join("export.json")).unwrap();

        before.assert_untouched(&paths);
        fs::remove_dir_all(paths.app_data_root).unwrap();
        fs::remove_dir_all(external).unwrap();
    }

    #[test]
    fn detecting_duplicates_leaves_stale_settings_untouched() {
        let paths = initialized_paths();
        let before = crate::contacts_settings::stale_settings::make_stale(&paths);

        super::detect_duplicates_at_paths(&paths).unwrap();

        before.assert_untouched(&paths);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
}
