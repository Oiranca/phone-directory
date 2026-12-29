use std::{fmt, io, path::Path, sync::OnceLock};

use regex::Regex;
use serde_json::Value;
use url::Url;

use crate::{
    data_paths::ManagedPaths,
    fs_json::{ensure_private_directory, read_file_up_to, write_file_atomically, FileAccessError},
};

pub(crate) const MAX_JSON_FILE_SIZE_BYTES: usize = 10 * 1024 * 1024;
pub(crate) const MAX_DATASET_RECORDS: usize = 10_000;
pub(crate) const MAX_JSON_DEPTH: usize = 20;
const MAX_JSON_OBJECT_FIELDS: usize = 100;
const MAX_JSON_TOTAL_FIELDS: usize = 500_000;
const RECORD_TYPES: [&str; 8] = ["person", "service", "department", "control", "supervision", "room", "external-center", "other"];
const AREAS: [&str; 4] = ["sanitaria-asistencial", "gestion-administracion", "especialidades", "otros"];
const SOCIAL_PLATFORMS: [&str; 8] = ["instagram", "twitter", "facebook", "linkedin", "youtube", "tiktok", "web", "other"];

pub type ContactsDataset = Value;
pub type AppSettings = Value;

#[derive(Debug)]
pub enum ContactsSettingsError {
    File(FileAccessError),
    InvalidJson { file_name: String },
    InvalidData { file_name: String, reason: &'static str },
}

impl fmt::Display for ContactsSettingsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(error) => error.fmt(formatter),
            Self::InvalidJson { file_name } => write!(formatter, "invalid JSON in {file_name}"),
            Self::InvalidData { file_name, reason } => write!(formatter, "invalid data in {file_name}: {reason}"),
        }
    }
}

impl std::error::Error for ContactsSettingsError {}

impl From<FileAccessError> for ContactsSettingsError {
    fn from(error: FileAccessError) -> Self {
        Self::File(error)
    }
}

pub fn read_contacts(path: &Path) -> Result<ContactsDataset, ContactsSettingsError> {
    parse_contacts_bytes(&read_file_up_to(path, MAX_JSON_FILE_SIZE_BYTES)?, path)
}

pub fn parse_contacts_bytes(contents: &[u8], path: &Path) -> Result<ContactsDataset, ContactsSettingsError> {
    let file_name = file_name(path)?;
    if contents.len() > MAX_JSON_FILE_SIZE_BYTES {
        return Err(ContactsSettingsError::InvalidData { file_name, reason: "file is too large" });
    }
    let mut contacts = serde_json::from_slice(contents)
        .map_err(|_| ContactsSettingsError::InvalidJson { file_name: file_name.clone() })?;
    assert_bounded_structure(&contacts, &file_name)?;
    normalize_contacts(&mut contacts, file_name.clone())?;
    validate_contacts(&contacts, file_name)?;
    Ok(contacts)
}

pub fn write_contacts(path: &Path, contacts: &ContactsDataset) -> Result<(), ContactsSettingsError> {
    let mut normalized = contacts.clone();
    normalize_contacts(&mut normalized, file_name(path)?)?;
    validate_contacts(&normalized, file_name(path)?)?;
    write_json(path, &normalized)
}

pub fn read_settings(path: &Path) -> Result<AppSettings, ContactsSettingsError> {
    let mut settings = read_json(path)?;
    normalize_settings(&mut settings, file_name(path)?)?;
    validate_settings(&settings, file_name(path)?)?;
    Ok(settings)
}

/// Validates and normalizes a settings document that did not come from the settings file.
pub(crate) fn validated_settings(settings: &Value, file_name: &str) -> Result<AppSettings, ContactsSettingsError> {
    let mut normalized = settings.clone();
    normalize_settings(&mut normalized, file_name.to_owned())?;
    validate_settings(&normalized, file_name.to_owned())?;
    Ok(normalized)
}

pub fn write_settings(path: &Path, settings: &AppSettings) -> Result<(), ContactsSettingsError> {
    let mut normalized = settings.clone();
    normalize_settings(&mut normalized, file_name(path)?)?;
    validate_settings(&normalized, file_name(path)?)?;
    write_json(path, &normalized)
}

/// Normalizes and validates one record the way a record of a stored dataset is.
pub(crate) fn validated_record(record: &Value) -> Option<Value> {
    let mut dataset = serde_json::json!({ "records": [record] });
    normalize_contacts(&mut dataset, "import".to_owned()).ok()?;
    let record = dataset["records"][0].take();
    validate_record(&record, "import").ok()?;
    Some(record)
}

pub fn default_contacts() -> ContactsDataset {
    serde_json::from_str(include_str!("../../data/contacts.example.json"))
        .expect("the bundled contacts fixture is valid JSON")
}

pub fn default_settings(paths: &ManagedPaths) -> AppSettings {
    serde_json::json!({
        "editorName": "",
        "dataFilePath": paths.contacts_file_path,
        "backupDirectoryPath": paths.backup_directory,
        "managedPaths": { "dataFilePath": true, "backupDirectoryPath": true },
        "ui": {
            "showInactiveByDefault": false,
            "autoBackup": {
                "enabled": false,
                "trigger": "launch",
                "intervalHours": 2,
                "editCountThreshold": 10,
                "retentionCount": 5
            }
        }
    })
}

pub fn editable_settings(settings: &AppSettings) -> AppSettings {
    let mut editable = serde_json::Map::new();
    for field in ["editorName", "dataFilePath", "backupDirectoryPath", "ui", "lastImportedAt", "updateSourcePath"] {
        if let Some(value) = settings.get(field) {
            editable.insert(field.to_owned(), value.clone());
        }
    }
    Value::Object(editable)
}

pub fn bootstrap(paths: &ManagedPaths) -> Result<Value, ContactsSettingsError> {
    bootstrap_with_contacts_reader(paths, read_contacts)
}

fn bootstrap_with_contacts_reader<F>(
    paths: &ManagedPaths,
    read_configured_contacts: F,
) -> Result<Value, ContactsSettingsError>
where
    F: Fn(&Path) -> Result<ContactsDataset, ContactsSettingsError>,
{
    ensure_private_directory(&paths.data_directory)?;
    ensure_private_directory(&paths.backup_directory)?;

    if is_missing(read_contacts(&paths.contacts_file_path)) {
        write_contacts(&paths.contacts_file_path, &default_contacts())?;
    }
    if is_missing(read_settings(&paths.settings_file_path)) {
        write_settings(&paths.settings_file_path, &default_settings(paths))?;
    }

    let (contacts_path, _, settings) = configured_paths(paths)?;
    match read_configured_contacts(&contacts_path) {
        Ok(contacts) => Ok(serde_json::json!({ "contacts": contacts, "settings": editable_settings(&settings) })),
        Err(error) if is_recoverable_contacts_error(&error) => Ok(serde_json::json!({
            "recovery": {
                "reason": "invalid-contacts-json",
                "contactsFilePath": contacts_path,
                "message": recovery_message(&error),
                "details": recovery_details(&error),
            },
            "settings": editable_settings(&settings)
        })),
        Err(error) => Err(error),
    }
}

fn is_recoverable_contacts_error(error: &ContactsSettingsError) -> bool {
    match error {
        ContactsSettingsError::InvalidJson { .. } | ContactsSettingsError::InvalidData { .. } => true,
        ContactsSettingsError::File(file_error) => matches!(
            file_error.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::NotADirectory | io::ErrorKind::IsADirectory | io::ErrorKind::Unsupported
                | io::ErrorKind::FileTooLarge
        ),
    }
}

fn recovery_message(error: &ContactsSettingsError) -> &'static str {
    match error {
        ContactsSettingsError::File(file_error) if file_error.kind() == io::ErrorKind::NotFound =>
            "El archivo de datos configurado no existe o ya no está disponible.",
        ContactsSettingsError::File(file_error) if matches!(file_error.kind(), io::ErrorKind::NotADirectory | io::ErrorKind::IsADirectory | io::ErrorKind::Unsupported) =>
            "La ruta de datos configurada no apunta a un archivo utilizable.",
        _ => "El archivo local contacts.json está dañado o tiene un formato no válido.",
    }
}

fn recovery_details(error: &ContactsSettingsError) -> &'static str {
    match error {
        ContactsSettingsError::File(file_error) if file_error.kind() == io::ErrorKind::FileTooLarge =>
            "El archivo supera el tamaño máximo permitido.",
        ContactsSettingsError::InvalidData { .. } =>
            "El archivo tiene una estructura inválida. Utiliza la plantilla oficial para importar contactos.",
        ContactsSettingsError::File(file_error) if file_error.kind() == io::ErrorKind::NotFound =>
            "El archivo configurado no existe. Importa una copia JSON válida o restablece un directorio vacío para volver a trabajar.",
        ContactsSettingsError::File(file_error) if matches!(file_error.kind(), io::ErrorKind::NotADirectory | io::ErrorKind::IsADirectory | io::ErrorKind::Unsupported) =>
            "La ruta configurada no apunta a un archivo JSON válido. Corrige la ruta o restablece un directorio vacío para volver a trabajar.",
        _ => "El archivo no es un JSON válido. Verifica que el archivo no esté corrupto.",
    }
}

pub fn read_managed_contacts(paths: &ManagedPaths) -> Result<ContactsDataset, ContactsSettingsError> {
    read_contacts(&paths.contacts_file_path)
}

pub fn read_managed_settings(paths: &ManagedPaths) -> Result<AppSettings, ContactsSettingsError> {
    let settings = read_settings(&paths.settings_file_path)?;
    let rebased = rebase_managed_settings(&settings, paths)?;
    if rebased != settings {
        write_settings(&paths.settings_file_path, &rebased)?;
    }
    Ok(rebased)
}

pub fn read_configured_contacts(paths: &ManagedPaths) -> Result<ContactsDataset, ContactsSettingsError> {
    let (data_file_path, _, _) = configured_paths(paths)?;
    read_contacts(&data_file_path)
}

/// Same settings `read_managed_settings` returns, with a stale managed path rebased in memory
/// only. For commands that only read: the next write persists the same rebased paths.
pub fn read_managed_settings_without_writing(paths: &ManagedPaths) -> Result<AppSettings, ContactsSettingsError> {
    rebase_managed_settings(&read_settings(&paths.settings_file_path)?, paths)
}

/// `read_configured_contacts` for commands that only read; never rewrites settings.json.
pub fn read_configured_contacts_without_writing(paths: &ManagedPaths) -> Result<ContactsDataset, ContactsSettingsError> {
    let (data_file_path, _, _) = configured_paths_without_writing(paths)?;
    read_contacts(&data_file_path)
}

pub fn configured_paths(paths: &ManagedPaths) -> Result<(std::path::PathBuf, std::path::PathBuf, AppSettings), ContactsSettingsError> {
    resolve_configured_paths(read_managed_settings(paths)?, paths)
}

/// Same result as `configured_paths`, but a stale managed path is rebased in memory only: the
/// settings file is never rewritten, so read-only operations work on a read-only volume.
pub fn configured_paths_without_writing(paths: &ManagedPaths) -> Result<(std::path::PathBuf, std::path::PathBuf, AppSettings), ContactsSettingsError> {
    resolve_configured_paths(read_managed_settings_without_writing(paths)?, paths)
}

fn resolve_configured_paths(settings: AppSettings, paths: &ManagedPaths) -> Result<(std::path::PathBuf, std::path::PathBuf, AppSettings), ContactsSettingsError> {
    let configured_data_path = required_absolute_path(&settings, "dataFilePath", &paths.settings_file_path)?;
    let configured_backup_path = required_absolute_path(&settings, "backupDirectoryPath", &paths.settings_file_path)?;
    let data_file_path = if settings["managedPaths"]["dataFilePath"].as_bool().unwrap_or(false) {
        paths.contacts_file_path.clone()
    } else {
        configured_data_path
    };
    let backup_directory = if settings["managedPaths"]["backupDirectoryPath"].as_bool().unwrap_or(false) {
        paths.backup_directory.clone()
    } else {
        configured_backup_path
    };
    Ok((data_file_path, backup_directory, settings))
}

fn required_absolute_path(settings: &AppSettings, field: &str, settings_path: &Path) -> Result<std::path::PathBuf, ContactsSettingsError> {
    let path = settings.get(field).and_then(Value::as_str).map(std::path::PathBuf::from).ok_or(
        ContactsSettingsError::InvalidData { file_name: file_name(settings_path)?, reason: "managed path must be absolute" },
    )?;
    if path.is_absolute() { Ok(path) } else {
        Err(ContactsSettingsError::InvalidData { file_name: file_name(settings_path)?, reason: "managed path must be absolute" })
    }
}

pub fn rebase_managed_settings(settings: &AppSettings, paths: &ManagedPaths) -> Result<AppSettings, ContactsSettingsError> {
    let mut rebased = settings.clone();
    let settings_file_name = file_name(&paths.settings_file_path)?;
    normalize_settings(&mut rebased, settings_file_name.clone())?;
    validate_settings(&rebased, settings_file_name)?;
    let object = rebased.as_object_mut().expect("validated settings are an object");
    let data_file_path = Path::new(object["dataFilePath"].as_str().expect("validated dataFilePath is a string"));
    let backup_directory_path = Path::new(object["backupDirectoryPath"].as_str().expect("validated backupDirectoryPath is a string"));
    let managed_paths = object.get("managedPaths").and_then(Value::as_object);
    let legacy_managed = legacy_paths_are_managed(data_file_path, backup_directory_path, paths);
    let managed_data_file = managed_paths
        .and_then(|managed_paths| managed_paths.get("dataFilePath"))
        .and_then(Value::as_bool)
        .unwrap_or(legacy_managed);
    let managed_backup_directory = managed_paths
        .and_then(|managed_paths| managed_paths.get("backupDirectoryPath"))
        .and_then(Value::as_bool)
        .unwrap_or(legacy_managed);

    if managed_data_file {
        object.insert("dataFilePath".to_owned(), Value::String(paths.contacts_file_path.to_string_lossy().into_owned()));
    }
    if managed_backup_directory {
        object.insert("backupDirectoryPath".to_owned(), Value::String(paths.backup_directory.to_string_lossy().into_owned()));
    }
    object.insert("managedPaths".to_owned(), serde_json::json!({
        "dataFilePath": managed_data_file,
        "backupDirectoryPath": managed_backup_directory
    }));
    Ok(rebased)
}

fn legacy_paths_are_managed(data_file_path: &Path, backup_directory: &Path, paths: &ManagedPaths) -> bool {
    let Some(data_directory) = data_file_path.parent() else { return false; };
    let Some(legacy_root) = data_directory.parent() else { return false; };
    let Some(current_root_name) = paths.app_data_root.file_name() else { return false; };

    data_file_path.file_name().is_some_and(|name| name == "contacts.json")
        && data_directory.file_name().is_some_and(|name| name == "data")
        && backup_directory.file_name().is_some_and(|name| name == "backups")
        && backup_directory.parent() == Some(legacy_root)
        && is_supported_legacy_root(legacy_root, current_root_name)
        && !data_file_path.exists()
        && !backup_directory.exists()
}

fn is_missing(result: Result<Value, ContactsSettingsError>) -> bool {
    matches!(result, Err(ContactsSettingsError::File(error)) if error.kind() == io::ErrorKind::NotFound)
}

fn is_supported_legacy_root(legacy_root: &Path, current_root_name: &std::ffi::OsStr) -> bool {
    let legacy_root_name = legacy_root.file_name().map(|name| name.to_string_lossy().to_lowercase());
    let current_root_name = current_root_name.to_string_lossy().to_lowercase();
    matches!(legacy_root_name.as_deref(), Some("win" | "linux" | "mac"))
        && (legacy_root_name.as_deref() == Some(current_root_name.as_str()) || current_root_name == "portable-data")
}

fn read_json(path: &Path) -> Result<Value, ContactsSettingsError> {
    let contents = read_file_up_to(path, MAX_JSON_FILE_SIZE_BYTES)?;
    let file_name = file_name(path)?;

    let value = serde_json::from_slice(&contents)
        .map_err(|_| ContactsSettingsError::InvalidJson { file_name: file_name.clone() })?;
    assert_bounded_structure(&value, &file_name)?;
    Ok(value)
}

fn write_json(path: &Path, value: &Value) -> Result<(), ContactsSettingsError> {
    let file_name = file_name(path)?;
    assert_bounded_structure(value, &file_name)?;
    let contents = serde_json::to_vec_pretty(value)
        .map_err(|_| ContactsSettingsError::InvalidData { file_name: file_name.clone(), reason: "cannot serialize JSON" })?;

    if contents.len() > MAX_JSON_FILE_SIZE_BYTES {
        return Err(ContactsSettingsError::InvalidData { file_name, reason: "file is too large" });
    }

    write_file_atomically(path, &contents)?;
    Ok(())
}

fn normalize_contacts(value: &mut Value, file_name: String) -> Result<(), ContactsSettingsError> {
    let records = required_array_mut(value, file_name.clone(), "contacts dataset must be an object", "records")?;
    for record in records {
        let record = record.as_object_mut().ok_or(ContactsSettingsError::InvalidData {
            file_name: file_name.clone(),
            reason: "record must be an object",
        })?;
        if !record.contains_key("beepers") {
            if let Some(buscas) = record.get("buscas").cloned() {
                record.insert("beepers".to_owned(), buscas);
            } else {
                record.insert("beepers".to_owned(), Value::Array(Vec::new()));
            }
        }
        let contact_methods = record.get_mut("contactMethods").and_then(Value::as_object_mut).ok_or(
            ContactsSettingsError::InvalidData {
                file_name: file_name.clone(),
                reason: "contactMethods must be an object",
            },
        )?;
        contact_methods
            .entry("socials")
            .or_insert_with(|| Value::Array(Vec::new()));
        if let Some(phones) = contact_methods.get_mut("phones").and_then(Value::as_array_mut) {
            for phone in phones {
                if let Some(number) = phone.get("number").and_then(Value::as_str) {
                    let normalized: String = number
                        .trim_matches(is_ecmascript_whitespace)
                        .chars()
                        .filter(|character| !is_ecmascript_whitespace(*character) && !matches!(character, '(' | ')' | '.' | '-'))
                        .collect();
                    phone["number"] = Value::String(normalized);
                }
            }
        }
    }
    Ok(())
}

fn normalize_settings(value: &mut Value, file_name: String) -> Result<(), ContactsSettingsError> {
    let object = value.as_object_mut().ok_or(ContactsSettingsError::InvalidData {
        file_name: file_name.clone(),
        reason: "settings must be an object",
    })?;
    for field in ["dataFilePath", "backupDirectoryPath", "updateSourcePath"] {
        if let Some(value) = object.get(field).and_then(Value::as_str) {
            object.insert(field.to_owned(), Value::String(value.trim_matches(is_ecmascript_whitespace).to_owned()));
        }
    }
    let ui = object.get_mut("ui").and_then(Value::as_object_mut).ok_or(
        ContactsSettingsError::InvalidData {
            file_name,
            reason: "ui must be an object",
        },
    )?;
    ui.entry("autoBackup").or_insert_with(|| {
        serde_json::json!({
            "enabled": false,
            "trigger": "launch",
            "intervalHours": 2,
            "editCountThreshold": 10,
            "retentionCount": 5
        })
    });
    if let Some(auto_backup) = ui.get_mut("autoBackup").and_then(Value::as_object_mut) {
        if auto_backup
            .get("retentionCount")
            .and_then(Value::as_i64)
            .is_some_and(|retention_count| (6..=100).contains(&retention_count))
        {
            auto_backup.insert("retentionCount".to_owned(), Value::from(5));
        }
    }
    Ok(())
}

fn validate_contacts(value: &Value, file_name: String) -> Result<(), ContactsSettingsError> {
    let object = required_object(value, file_name.clone(), "contacts dataset must be an object")?;
    required_string(object, "version", &file_name)?;
    required_iso_datetime(object, "exportedAt", &file_name)?;
    let metadata = required_object_field(object, "metadata", &file_name)?;
    required_number(metadata, "recordCount", &file_name)?;
    required_string(metadata, "generatedFrom", &file_name)?;
    required_string(metadata, "generatedBy", &file_name)?;
    required_string(metadata, "editorName", &file_name)?;
    validate_count_map(required_object_field(metadata, "typeCounts", &file_name)?, &RECORD_TYPES, &file_name)?;
    validate_count_map(required_object_field(metadata, "areaCounts", &file_name)?, &AREAS, &file_name)?;
    let catalogs = required_object_field(object, "catalogs", &file_name)?;
    validate_enum_array(required_array(catalogs, "recordTypes", &file_name)?, &RECORD_TYPES, &file_name)?;
    validate_enum_array(required_array(catalogs, "areas", &file_name)?, &AREAS, &file_name)?;
    let records = required_array(object, "records", &file_name)?;
    if records.len() > MAX_DATASET_RECORDS {
        return invalid_data(file_name, "too many records");
    }
    for record in records {
        validate_record(record, &file_name)?;
    }
    Ok(())
}

fn validate_settings(value: &Value, file_name: String) -> Result<(), ContactsSettingsError> {
    let object = required_object(value, file_name.clone(), "settings must be an object")?;
    required_string(object, "editorName", &file_name)?;
    required_nonempty_string(object, "dataFilePath", &file_name)?;
    required_nonempty_string(object, "backupDirectoryPath", &file_name)?;
    let ui = required_object_field(object, "ui", &file_name)?;
    if !ui.get("showInactiveByDefault").is_some_and(Value::is_boolean) {
        return invalid_data(file_name, "showInactiveByDefault must be a boolean");
    }
    let auto_backup = required_object_field(ui, "autoBackup", &file_name)?;
    if !auto_backup.get("enabled").is_some_and(Value::is_boolean)
        || !matches!(auto_backup.get("trigger").and_then(Value::as_str), Some("launch" | "intervalHours" | "editCount"))
        || !is_integer_in_range(auto_backup.get("intervalHours"), 1, 168)
        || !is_integer_in_range(auto_backup.get("editCountThreshold"), 1, 1000)
        || !is_integer_in_range(auto_backup.get("retentionCount"), 1, 5)
    {
        return invalid_data(file_name, "autoBackup is invalid");
    }
    if let Some(managed_paths) = object.get("managedPaths") {
        let managed_paths = managed_paths.as_object().ok_or(ContactsSettingsError::InvalidData {
            file_name: file_name.clone(),
            reason: "managedPaths must be an object",
        })?;
        if !managed_paths.get("dataFilePath").is_some_and(Value::is_boolean)
            || !managed_paths.get("backupDirectoryPath").is_some_and(Value::is_boolean)
        {
            return invalid_data(file_name, "managedPaths is invalid");
        }
    }
    if object.get("lastImportedAt").is_some() {
        required_iso_datetime(object, "lastImportedAt", &file_name)?;
    }
    if object.get("updateSourcePath").is_some() {
        required_nonempty_string(object, "updateSourcePath", &file_name)?;
    }
    for field in ["appliedRelease", "skippedRelease"] {
        if object.get(field).is_some_and(|value| !value.as_str().is_some_and(is_sha256_hex)) {
            return invalid_data(file_name, "release id must be a SHA-256 hex digest");
        }
    }
    if let Some(deferred) = object.get("deferredRelease") {
        let valid = deferred.as_object().is_some_and(|deferred| {
            deferred.get("release").and_then(Value::as_str).is_some_and(is_sha256_hex)
                && deferred.get("until").is_some_and(Value::is_u64)
        });
        if !valid {
            return invalid_data(file_name, "deferredRelease is invalid");
        }
    }
    Ok(())
}

fn validate_record(value: &Value, file_name: &str) -> Result<(), ContactsSettingsError> {
    let record = value.as_object().ok_or(ContactsSettingsError::InvalidData {
        file_name: file_name.to_owned(),
        reason: "record must be an object",
    })?;
    required_string(record, "id", file_name)?;
    if !matches_enum(record.get("type").and_then(Value::as_str), &RECORD_TYPES) {
        return invalid_data(file_name.to_owned(), "record type is invalid");
    }
    required_min_length_string(record, "displayName", file_name)?;
    validate_optional_strings(record, &["externalId", "notes"], file_name)?;
    let organization = required_object_field(record, "organization", file_name)?;
    validate_optional_strings(organization, &["department", "service", "specialty", "role", "schedule"], file_name)?;
    if organization.get("area").is_some_and(|area| !matches_enum(area.as_str(), &AREAS)) {
        return invalid_data(file_name.to_owned(), "organization area is invalid");
    }
    if let Some(person) = record.get("person") {
        validate_optional_strings(person.as_object().ok_or(ContactsSettingsError::InvalidData { file_name: file_name.to_owned(), reason: "person must be an object" })?, &["firstName", "lastName"], file_name)?;
    }
    if let Some(location) = record.get("location") {
        validate_optional_strings(location.as_object().ok_or(ContactsSettingsError::InvalidData { file_name: file_name.to_owned(), reason: "location must be an object" })?, &["center", "building", "floor", "room", "text", "sector", "section"], file_name)?;
    }
    let contact_methods = required_object_field(record, "contactMethods", file_name)?;
    validate_phones(required_array(contact_methods, "phones", file_name)?, file_name)?;
    let emails = required_array(contact_methods, "emails", file_name)?;
    validate_contacts_array(emails, &["id", "address"], &["isPrimary"], file_name)?;
    for email in emails {
        validate_optional_strings(email.as_object().expect("validated email is an object"), &["label"], file_name)?;
    }
    validate_socials(required_array(contact_methods, "socials", file_name)?, file_name)?;
    validate_string_array(required_array(record, "aliases", file_name)?, file_name)?;
    validate_string_array(required_array(record, "tags", file_name)?, file_name)?;
    validate_beepers(required_array(record, "beepers", file_name)?, file_name)?;
    if !matches_enum(record.get("status").and_then(Value::as_str), &["active", "inactive"]) {
        return invalid_data(file_name.to_owned(), "record status is invalid");
    }
    let audit = required_object_field(record, "audit", file_name)?;
    required_iso_datetime(audit, "createdAt", file_name)?;
    required_iso_datetime(audit, "updatedAt", file_name)?;
    required_string(audit, "createdBy", file_name)?;
    required_string(audit, "updatedBy", file_name)?;
    if let Some(source) = record.get("source") {
        validate_optional_strings(source.as_object().ok_or(ContactsSettingsError::InvalidData { file_name: file_name.to_owned(), reason: "source must be an object" })?, &["externalId", "sheetSlug", "sheetRow"], file_name)?;
    }
    if let Some(custom_fields) = record.get("customFields") {
        validate_contacts_array(custom_fields.as_array().ok_or(ContactsSettingsError::InvalidData { file_name: file_name.to_owned(), reason: "customFields must be an array" })?, &["id", "key", "value"], &[], file_name)?;
    }
    if let Some(merged_source_ids) = record.get("mergedSourceIds") {
        validate_string_array(merged_source_ids.as_array().ok_or(ContactsSettingsError::InvalidData { file_name: file_name.to_owned(), reason: "mergedSourceIds must be an array" })?, file_name)?;
    }
    Ok(())
}

fn validate_contacts_array(items: &[Value], strings: &[&str], booleans: &[&str], file_name: &str) -> Result<(), ContactsSettingsError> {
    if items.len() > 100 { return invalid_data(file_name.to_owned(), "nested collection is too large"); }
    for item in items {
        let item = item.as_object().ok_or(ContactsSettingsError::InvalidData { file_name: file_name.to_owned(), reason: "nested record must be an object" })?;
        for field in strings { required_string(item, field, file_name)?; }
        for field in booleans {
            if !item.get(*field).is_some_and(Value::is_boolean) { return invalid_data(file_name.to_owned(), "nested boolean field is invalid"); }
        }
    }
    Ok(())
}

fn validate_phones(items: &[Value], file_name: &str) -> Result<(), ContactsSettingsError> {
    validate_contacts_array(items, &["id", "number", "kind"], &["isPrimary"], file_name)?;
    // The legacy confidential / noPatientSharing flags are neither required nor checked.
    for item in items {
        let item = item.as_object().expect("validated phone is an object");
        required_min_length_string(item, "number", file_name)?;
        validate_optional_strings(item, &["label", "extension", "notes"], file_name)?;
        if let Some(external_numbers) = item.get("externalNumbers") {
            validate_contacts_array(
                external_numbers.as_array().ok_or(ContactsSettingsError::InvalidData { file_name: file_name.to_owned(), reason: "externalNumbers must be an array" })?,
                &["number"],
                &[],
                file_name,
            )?;
        }
    }
    Ok(())
}

fn validate_socials(items: &[Value], file_name: &str) -> Result<(), ContactsSettingsError> {
    validate_contacts_array(items, &["id", "platform"], &["isPrimary"], file_name)?;
    for item in items {
        let item = item.as_object().expect("validated social entry is an object");
        if !matches_enum(item.get("platform").and_then(Value::as_str), &SOCIAL_PLATFORMS) {
            return invalid_data(file_name.to_owned(), "social platform is invalid");
        }
        validate_optional_strings(item, &["handle", "url", "label"], file_name)?;
        let has_handle_or_url = item
            .get("handle")
            .and_then(Value::as_str)
            .or_else(|| item.get("url").and_then(Value::as_str))
            .is_some_and(|value| !value.is_empty());
        if !has_handle_or_url {
            return invalid_data(file_name.to_owned(), "social entry needs a handle or URL");
        }
        if let Some(url) = item.get("url").and_then(Value::as_str) {
            if !url.trim().is_empty() && !Url::parse(url).is_ok_and(|parsed| matches!(parsed.scheme(), "http" | "https")) {
                return invalid_data(file_name.to_owned(), "social URL is invalid");
            }
        }
    }
    Ok(())
}

fn validate_beepers(items: &[Value], file_name: &str) -> Result<(), ContactsSettingsError> {
    if items.len() > 100 { return invalid_data(file_name.to_owned(), "nested collection is too large"); }
    for item in items {
        let item = item.as_object().ok_or(ContactsSettingsError::InvalidData { file_name: file_name.to_owned(), reason: "beeper must be an object" })?;
        required_string(item, "number", file_name)?;
        validate_optional_strings(item, &["label"], file_name)?;
    }
    Ok(())
}

fn validate_string_array(items: &[Value], file_name: &str) -> Result<(), ContactsSettingsError> {
    if items.len() > 100 { return invalid_data(file_name.to_owned(), "nested collection is too large"); }
    if items.iter().all(Value::is_string) { Ok(()) } else { invalid_data(file_name.to_owned(), "array contains a non-string value") }
}

fn validate_enum_array(items: &[Value], allowed: &[&str], file_name: &str) -> Result<(), ContactsSettingsError> {
    if items.len() > MAX_DATASET_RECORDS || !items.iter().all(|item| matches_enum(item.as_str(), allowed)) {
        return invalid_data(file_name.to_owned(), "array contains an invalid enum value");
    }
    Ok(())
}

fn validate_count_map(map: &serde_json::Map<String, Value>, allowed: &[&str], file_name: &str) -> Result<(), ContactsSettingsError> {
    if map.iter().all(|(key, value)| allowed.contains(&key.as_str()) && value.is_number()) {
        Ok(())
    } else {
        invalid_data(file_name.to_owned(), "count map is invalid")
    }
}

fn matches_enum(value: Option<&str>, allowed: &[&str]) -> bool {
    value.is_some_and(|value| allowed.contains(&value))
}

fn validate_optional_strings(object: &serde_json::Map<String, Value>, fields: &[&str], file_name: &str) -> Result<(), ContactsSettingsError> {
    if fields.iter().all(|field| object.get(*field).is_none_or(Value::is_string)) { Ok(()) } else { invalid_data(file_name.to_owned(), "optional field must be a string") }
}

fn required_number(object: &serde_json::Map<String, Value>, field: &str, file_name: &str) -> Result<(), ContactsSettingsError> {
    if object.get(field).is_some_and(Value::is_number) { Ok(()) } else { invalid_data(file_name.to_owned(), "required number field is missing or invalid") }
}

pub(crate) fn is_sha256_hex(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_integer_in_range(value: Option<&Value>, minimum: i64, maximum: i64) -> bool {
    value.and_then(Value::as_i64).is_some_and(|value| (minimum..=maximum).contains(&value))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BoundsViolation {
    TooDeep,
    TooManyItems,
    TooManyFields,
}

pub(crate) fn check_bounded_structure(value: &Value) -> Result<(), BoundsViolation> {
    let mut pending = vec![(value, 0_usize)];
    let mut total_fields = 0_usize;

    while let Some((current, depth)) = pending.pop() {
        if depth > MAX_JSON_DEPTH {
            return Err(BoundsViolation::TooDeep);
        }
        match current {
            Value::Array(items) => {
                if items.len() > MAX_DATASET_RECORDS {
                    return Err(BoundsViolation::TooManyItems);
                }
                pending.extend(items.iter().map(|item| (item, depth + 1)));
            }
            Value::Object(fields) => {
                if fields.len() > MAX_JSON_OBJECT_FIELDS {
                    return Err(BoundsViolation::TooManyFields);
                }
                total_fields += fields.len();
                if total_fields > MAX_JSON_TOTAL_FIELDS {
                    return Err(BoundsViolation::TooManyFields);
                }
                pending.extend(fields.values().map(|item| (item, depth + 1)));
            }
            _ => {}
        }
    }

    Ok(())
}

fn assert_bounded_structure(value: &Value, file_name: &str) -> Result<(), ContactsSettingsError> {
    check_bounded_structure(value).or_else(|violation| {
        let reason = match violation {
            BoundsViolation::TooDeep => "JSON is too deeply nested",
            BoundsViolation::TooManyItems => "JSON array has too many items",
            BoundsViolation::TooManyFields => "JSON has too many fields",
        };
        invalid_data(file_name.to_owned(), reason)
    })
}

fn required_object<'a>(value: &'a Value, file_name: String, reason: &'static str) -> Result<&'a serde_json::Map<String, Value>, ContactsSettingsError> {
    value.as_object().ok_or(ContactsSettingsError::InvalidData { file_name, reason })
}

fn required_object_field<'a>(object: &'a serde_json::Map<String, Value>, field: &str, file_name: &str) -> Result<&'a serde_json::Map<String, Value>, ContactsSettingsError> {
    object.get(field).and_then(Value::as_object).ok_or(ContactsSettingsError::InvalidData {
        file_name: file_name.to_owned(),
        reason: "required object field is missing or invalid",
    })
}

fn required_array<'a>(object: &'a serde_json::Map<String, Value>, field: &str, file_name: &str) -> Result<&'a Vec<Value>, ContactsSettingsError> {
    object.get(field).and_then(Value::as_array).ok_or(ContactsSettingsError::InvalidData {
        file_name: file_name.to_owned(),
        reason: "required array field is missing or invalid",
    })
}

fn required_array_mut<'a>(value: &'a mut Value, file_name: String, reason: &'static str, field: &str) -> Result<&'a mut Vec<Value>, ContactsSettingsError> {
    value
        .as_object_mut()
        .ok_or(ContactsSettingsError::InvalidData { file_name: file_name.clone(), reason })?
        .get_mut(field)
        .and_then(Value::as_array_mut)
        .ok_or(ContactsSettingsError::InvalidData {
            file_name,
            reason: "required array field is missing or invalid",
        })
}

fn required_string(object: &serde_json::Map<String, Value>, field: &str, file_name: &str) -> Result<(), ContactsSettingsError> {
    if object.get(field).is_some_and(Value::is_string) {
        return Ok(());
    }
    invalid_data(file_name.to_owned(), "required string field is missing or invalid")
}

fn required_iso_datetime(object: &serde_json::Map<String, Value>, field: &str, file_name: &str) -> Result<(), ContactsSettingsError> {
    if object.get(field).and_then(Value::as_str).is_some_and(is_rfc3339_without_leap_second) {
        return Ok(());
    }
    invalid_data(file_name.to_owned(), "required date-time field is missing or invalid")
}

pub(crate) fn is_rfc3339_without_leap_second(value: &str) -> bool {
    static ZOD_DATE: OnceLock<Regex> = OnceLock::new();
    static ZOD_QUALIFIED_TIME: OnceLock<Regex> = OnceLock::new();
    let Some((date, time)) = value.split_once('T') else { return false; };

    ZOD_DATE
        .get_or_init(|| Regex::new(r"^(?:(?:[0-9][0-9][2468][048]|[0-9][0-9][13579][26]|[0-9][0-9]0[48]|[02468][048]00|[13579][26]00)-02-29|[0-9]{4}-(?:(?:0[13578]|1[02])-(?:0[1-9]|[12][0-9]|3[01])|(?:0[469]|11)-(?:0[1-9]|[12][0-9]|30)|(?:02)-(?:0[1-9]|1[0-9]|2[0-8])))$").expect("Zod date regex is valid"))
        .is_match(date)
        && ZOD_QUALIFIED_TIME
            .get_or_init(|| Regex::new(r"^(?:[01][0-9]|2[0-3]):[0-5][0-9]:[0-5][0-9](?:\.[0-9]+)?(?:Z|[+-](?:[01][0-9]|2[0-3]):[0-5][0-9])$").expect("Zod time regex is valid"))
            .is_match(time)
}

pub(crate) fn is_ecmascript_whitespace(character: char) -> bool {
    matches!(character,
        '\u{0009}'..='\u{000d}' | '\u{0020}' | '\u{00a0}' | '\u{1680}' |
        '\u{2000}'..='\u{200a}' | '\u{2028}' | '\u{2029}' | '\u{202f}' |
        '\u{205f}' | '\u{3000}' | '\u{feff}'
    )
}

fn required_nonempty_string(object: &serde_json::Map<String, Value>, field: &str, file_name: &str) -> Result<(), ContactsSettingsError> {
    if object.get(field).and_then(Value::as_str).is_some_and(|value| !value.trim_matches(is_ecmascript_whitespace).is_empty()) {
        return Ok(());
    }
    invalid_data(file_name.to_owned(), "required nonempty string field is missing or invalid")
}

fn required_min_length_string(object: &serde_json::Map<String, Value>, field: &str, file_name: &str) -> Result<(), ContactsSettingsError> {
    if object.get(field).and_then(Value::as_str).is_some_and(|value| !value.is_empty()) {
        return Ok(());
    }
    invalid_data(file_name.to_owned(), "required nonempty string field is missing or invalid")
}

fn invalid_data<T>(file_name: String, reason: &'static str) -> Result<T, ContactsSettingsError> {
    Err(ContactsSettingsError::InvalidData { file_name, reason })
}

fn file_name(path: &Path) -> Result<String, ContactsSettingsError> {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .ok_or(ContactsSettingsError::InvalidData {
            file_name: "data".to_owned(),
            reason: "file name is missing",
        })
}

/// Shared by the tests of every read-only command: settings that a load would rewrite.
#[cfg(test)]
pub(crate) mod stale_settings {
    use std::{fs, time::{Duration, SystemTime}};

    use super::{read_settings, rebase_managed_settings, write_settings};
    use crate::data_paths::ManagedPaths;

    /// What settings.json looked like before the command under test ran.
    pub(crate) struct Snapshot {
        bytes: Vec<u8>,
        modified: SystemTime,
    }

    impl Snapshot {
        pub(crate) fn assert_untouched(&self, paths: &ManagedPaths) {
            assert!(fs::read(&paths.settings_file_path).unwrap() == self.bytes, "settings.json bytes changed");
            assert_eq!(fs::metadata(&paths.settings_file_path).unwrap().modified().unwrap(), self.modified, "settings.json was rewritten");
        }
    }

    /// Drops the managed-path flags, as a settings file from before they existed has none, so
    /// loading it has to rewrite it; ages the file so any rewrite changes its modification time.
    pub(crate) fn make_stale(paths: &ManagedPaths) -> Snapshot {
        let mut settings = read_settings(&paths.settings_file_path).unwrap();
        settings.as_object_mut().unwrap().remove("managedPaths");
        write_settings(&paths.settings_file_path, &settings).unwrap();
        let aged = SystemTime::now() - Duration::from_secs(3600);
        fs::File::options().write(true).open(&paths.settings_file_path).unwrap().set_modified(aged).unwrap();
        let stored = read_settings(&paths.settings_file_path).unwrap();
        assert_ne!(rebase_managed_settings(&stored, paths).unwrap(), stored, "the fixture must need rebasing");
        Snapshot { bytes: fs::read(&paths.settings_file_path).unwrap(), modified: fs::metadata(&paths.settings_file_path).unwrap().modified().unwrap() }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        sync::atomic::{AtomicU64, Ordering},
    };

    use serde_json::{json, Value};

    use crate::data_paths::{managed_paths, resolve_portable_data_root};

    use super::{
        bootstrap, bootstrap_with_contacts_reader, default_settings, editable_settings, read_configured_contacts, read_configured_contacts_without_writing,
        read_contacts, read_managed_settings, read_managed_settings_without_writing, read_settings, rebase_managed_settings, write_contacts, write_settings,
    };

    static TEMPORARY_DIRECTORY_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    fn temporary_directory() -> PathBuf {
        let sequence = TEMPORARY_DIRECTORY_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "hospiagenda-contacts-settings-{}-{sequence}",
            std::process::id()
        ));
        fs::create_dir_all(&directory).unwrap();
        directory
    }

    fn contacts() -> serde_json::Value {
        json!({
            "version": "1.0.0",
            "exportedAt": "2026-04-13T00:00:00Z",
            "metadata": {
                "recordCount": 1,
                "generatedFrom": "fixture",
                "generatedBy": "test",
                "editorName": "System",
                "typeCounts": {},
                "areaCounts": {}
            },
            "catalogs": { "recordTypes": [], "areas": [] },
            "records": [{
                "id": "cnt_1",
                "type": "service",
                "displayName": "Directory",
                "organization": {},
                "contactMethods": { "phones": [], "emails": [], "socials": [] },
                "beepers": [{ "number": "1234", "label": "legacy-safe" }],
                "customFields": [{ "id": "field_1", "key": "ward", "value": "A" }],
                "unknownLegacyField": { "nested": true },
                "aliases": [],
                "tags": [],
                "status": "active",
                "audit": {
                    "createdAt": "2026-04-13T00:00:00Z",
                    "updatedAt": "2026-04-13T00:00:00Z",
                    "createdBy": "System",
                    "updatedBy": "System"
                }
            }]
        })
    }

    fn settings() -> serde_json::Value {
        json!({
            "editorName": "System",
            "dataFilePath": "/data/contacts.json",
            "backupDirectoryPath": "/data/backups",
            "managedPaths": { "dataFilePath": true, "backupDirectoryPath": true },
            "ui": { "showInactiveByDefault": false }
        })
    }

    #[test]
    fn reads_the_existing_contacts_and_settings_fixtures() {
        let repository_root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();

        let contacts = read_contacts(&repository_root.join("data/contacts.example.json")).unwrap();
        let settings = read_settings(&repository_root.join("data/settings.example.json")).unwrap();

        assert_eq!(contacts["records"][0]["beepers"], json!([]));
        assert_eq!(contacts["records"][0]["contactMethods"]["socials"], json!([]));
        assert_eq!(settings["ui"]["autoBackup"]["trigger"], "launch");
    }

    #[test]
    fn bootstrap_creates_managed_defaults_and_returns_them() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);

        let loaded = bootstrap(&paths).unwrap();

        assert_eq!(loaded["contacts"]["records"].as_array().unwrap().len(), 2);
        assert_eq!(loaded["settings"], editable_settings(&default_settings(&paths)));
        assert!(loaded["settings"].get("managedPaths").is_none());
        assert!(paths.contacts_file_path.is_file());
        assert!(paths.settings_file_path.is_file());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn bootstrap_keeps_existing_managed_contacts() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        let mut existing = contacts();
        existing["records"][0]["displayName"] = json!("Existing contact");
        fs::create_dir_all(&paths.data_directory).unwrap();
        write_contacts(&paths.contacts_file_path, &existing).unwrap();
        write_settings(&paths.settings_file_path, &default_settings(&paths)).unwrap();

        let loaded = bootstrap(&paths).unwrap();

        assert_eq!(loaded["contacts"]["records"][0]["displayName"], "Existing contact");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn bootstrap_returns_recovery_for_a_corrupt_configured_contacts_file() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        let custom_contacts = directory.join("custom").join("contacts.json");
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::create_dir_all(&paths.backup_directory).unwrap();
        fs::create_dir_all(custom_contacts.parent().unwrap()).unwrap();
        fs::write(&custom_contacts, b"{ bad json").unwrap();
        let mut settings = default_settings(&paths);
        settings["dataFilePath"] = Value::String(custom_contacts.to_string_lossy().into_owned());
        settings["managedPaths"]["dataFilePath"] = Value::Bool(false);
        write_settings(&paths.settings_file_path, &settings).unwrap();
        write_contacts(&paths.contacts_file_path, &contacts()).unwrap();

        let result = bootstrap(&paths).unwrap();

        assert_eq!(result["recovery"]["reason"], "invalid-contacts-json");
        assert_eq!(result["recovery"]["contactsFilePath"], custom_contacts.to_string_lossy().as_ref());
        assert!(result.get("contacts").is_none());
        fs::remove_dir_all(directory).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn bootstrap_returns_recovery_for_a_fifo_configured_contacts_file_without_overwrite() {
        use std::{ffi::CString, os::unix::{ffi::OsStrExt, fs::FileTypeExt}, sync::mpsc, time::Duration};

        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        let custom_contacts = directory.join("custom").join("contacts.json");
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::create_dir_all(&paths.backup_directory).unwrap();
        fs::create_dir_all(custom_contacts.parent().unwrap()).unwrap();
        let path_bytes = CString::new(custom_contacts.as_os_str().as_bytes()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(path_bytes.as_ptr(), 0o600) }, 0);
        let mut settings = default_settings(&paths);
        settings["dataFilePath"] = Value::String(custom_contacts.to_string_lossy().into_owned());
        settings["managedPaths"]["dataFilePath"] = Value::Bool(false);
        write_settings(&paths.settings_file_path, &settings).unwrap();
        write_contacts(&paths.contacts_file_path, &contacts()).unwrap();
        let (sender, receiver) = mpsc::channel();
        let bootstrap_directory = directory.clone();

        std::thread::spawn(move || sender.send(bootstrap(&managed_paths(&bootstrap_directory))).unwrap());

        let result = receiver
            .recv_timeout(Duration::from_secs(2))
            .expect("bootstrapping a FIFO must not block")
            .unwrap();
        assert_eq!(result["recovery"]["reason"], "invalid-contacts-json");
        assert_eq!(result["recovery"]["contactsFilePath"], custom_contacts.to_string_lossy().as_ref());
        assert!(fs::symlink_metadata(&custom_contacts).unwrap().file_type().is_fifo());
        assert_eq!(read_contacts(&paths.contacts_file_path).unwrap(), contacts());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn bootstrap_returns_permission_errors_without_recovery_or_overwrite() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        let custom_contacts = directory.join("custom").join("contacts.json");
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::create_dir_all(&paths.backup_directory).unwrap();
        fs::create_dir_all(custom_contacts.parent().unwrap()).unwrap();
        let original = serde_json::to_vec(&contacts()).unwrap();
        fs::write(&custom_contacts, &original).unwrap();
        let mut settings = default_settings(&paths);
        settings["dataFilePath"] = Value::String(custom_contacts.to_string_lossy().into_owned());
        settings["managedPaths"]["dataFilePath"] = Value::Bool(false);
        write_settings(&paths.settings_file_path, &settings).unwrap();
        write_contacts(&paths.contacts_file_path, &contacts()).unwrap();

        let error = bootstrap_with_contacts_reader(&paths, |path| {
            Err(crate::contacts_settings::ContactsSettingsError::from(
                crate::fs_json::filesystem_error("read file", path, std::io::Error::from(std::io::ErrorKind::PermissionDenied)),
            ))
        })
        .unwrap_err();

        assert!(matches!(error, crate::contacts_settings::ContactsSettingsError::File(error) if error.kind() == std::io::ErrorKind::PermissionDenied));
        assert_eq!(fs::read(&custom_contacts).unwrap(), original);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn editable_settings_omits_persistence_metadata() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory);
        let mut settings = default_settings(&paths);
        settings["lastImportedAt"] = json!("2026-04-13T00:00:00Z");

        let editable = editable_settings(&settings);

        assert_eq!(editable["lastImportedAt"], settings["lastImportedAt"]);
        assert!(editable.get("managedPaths").is_none());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn contacts_round_trip_without_dropping_legacy_or_custom_fields() {
        let directory = temporary_directory();
        let path = directory.join("contacts.json");
        let expected = contacts();

        write_contacts(&path, &expected).unwrap();

        assert_eq!(read_contacts(&path).unwrap(), expected);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn settings_round_trip_without_dropping_managed_paths() {
        let directory = temporary_directory();
        let path = directory.join("settings.json");
        let expected = settings();

        write_settings(&path, &expected).unwrap();

        let saved = read_settings(&path).unwrap();
        assert_eq!(saved["managedPaths"], expected["managedPaths"]);
        assert_eq!(saved["ui"]["autoBackup"]["retentionCount"], 5);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn invalid_contacts_leave_the_previous_file_intact() {
        let directory = temporary_directory();
        let path = directory.join("contacts.json");
        let original = contacts();
        write_contacts(&path, &original).unwrap();

        let error = write_contacts(&path, &json!({ "records": [] })).unwrap_err();

        assert!(error.to_string().contains("contacts.json"));
        assert_eq!(read_contacts(&path).unwrap(), original);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn settings_require_nonempty_persisted_paths() {
        let directory = temporary_directory();
        let path = directory.join("settings.json");

        let error = write_settings(&path, &json!({
            "editorName": "System",
            "dataFilePath": " ",
            "backupDirectoryPath": "/data/backups",
            "ui": { "showInactiveByDefault": false }
        })).unwrap_err();

        assert!(error.to_string().contains("settings.json"));
        assert!(!Path::new(&path).exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn reads_contacts_at_the_absolute_path_saved_in_settings() {
        let directory = temporary_directory();
        let configured_contacts_path = directory.join("custom-contacts.json");
        let paths = managed_paths(&directory);
        let contacts = contacts();
        let mut configured_settings = settings();
        configured_settings["dataFilePath"] = Value::String(configured_contacts_path.to_string_lossy().into_owned());
        configured_settings["managedPaths"]["dataFilePath"] = Value::Bool(false);

        fs::create_dir_all(&paths.data_directory).unwrap();
        write_contacts(&configured_contacts_path, &contacts).unwrap();
        write_settings(&paths.settings_file_path, &configured_settings).unwrap();

        assert_eq!(read_configured_contacts(&paths).unwrap(), contacts);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rebases_both_legacy_managed_paths_after_the_root_moves() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory.join("win"));
        let legacy_root = directory.join("old-usb").join("win");
        let mut legacy_settings = settings();
        legacy_settings["dataFilePath"] = Value::String(legacy_root.join("data/contacts.json").to_string_lossy().into_owned());
        legacy_settings["backupDirectoryPath"] = Value::String(legacy_root.join("backups").to_string_lossy().into_owned());
        legacy_settings.as_object_mut().unwrap().remove("managedPaths");

        let rebased = rebase_managed_settings(&legacy_settings, &paths).unwrap();

        assert_eq!(rebased["dataFilePath"], paths.contacts_file_path.to_string_lossy().as_ref());
        assert_eq!(rebased["backupDirectoryPath"], paths.backup_directory.to_string_lossy().as_ref());
        assert_eq!(rebased["managedPaths"], json!({ "dataFilePath": true, "backupDirectoryPath": true }));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn keeps_custom_paths_when_settings_mark_them_unmanaged() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory.join("win"));
        let mut custom_settings = settings();
        custom_settings["dataFilePath"] = Value::String(directory.join("shared/custom.json").to_string_lossy().into_owned());
        custom_settings["backupDirectoryPath"] = Value::String(directory.join("shared/backups").to_string_lossy().into_owned());
        custom_settings["managedPaths"] = json!({ "dataFilePath": false, "backupDirectoryPath": false });

        let rebased = rebase_managed_settings(&custom_settings, &paths).unwrap();
        assert_eq!(rebased["dataFilePath"], custom_settings["dataFilePath"]);
        assert_eq!(rebased["backupDirectoryPath"], custom_settings["backupDirectoryPath"]);
        assert_eq!(rebased["managedPaths"], custom_settings["managedPaths"]);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rejects_invalid_nested_contact_data_without_replacing_existing_file() {
        let directory = temporary_directory();
        let path = directory.join("contacts.json");
        let original = contacts();
        let mut malformed = contacts();
        malformed["records"][0]["contactMethods"]["phones"] = json!([{ "id": "phone", "number": "123" }]);
        write_contacts(&path, &original).unwrap();

        assert!(write_contacts(&path, &malformed).is_err());
        assert_eq!(read_contacts(&path).unwrap(), original);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn persists_rebased_legacy_paths_when_loading_managed_settings() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory.join("win"));
        let legacy_root = directory.join("old-usb").join("win");
        let mut legacy_settings = settings();
        legacy_settings["dataFilePath"] = Value::String(legacy_root.join("data/contacts.json").to_string_lossy().into_owned());
        legacy_settings["backupDirectoryPath"] = Value::String(legacy_root.join("backups").to_string_lossy().into_owned());
        legacy_settings.as_object_mut().unwrap().remove("managedPaths");
        fs::create_dir_all(&paths.data_directory).unwrap();
        write_settings(&paths.settings_file_path, &legacy_settings).unwrap();

        let loaded = read_managed_settings(&paths).unwrap();
        let persisted = read_settings(&paths.settings_file_path).unwrap();

        assert_eq!(loaded, persisted);
        assert_eq!(persisted["dataFilePath"], paths.contacts_file_path.to_string_lossy().as_ref());
        assert_eq!(persisted["backupDirectoryPath"], paths.backup_directory.to_string_lossy().as_ref());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn reading_without_writing_returns_what_loading_would_persist() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory.join("win"));
        let legacy_root = directory.join("old-usb").join("win");
        let mut legacy_settings = settings();
        legacy_settings["dataFilePath"] = Value::String(legacy_root.join("data/contacts.json").to_string_lossy().into_owned());
        legacy_settings["backupDirectoryPath"] = Value::String(legacy_root.join("backups").to_string_lossy().into_owned());
        legacy_settings.as_object_mut().unwrap().remove("managedPaths");
        fs::create_dir_all(&paths.data_directory).unwrap();
        write_settings(&paths.settings_file_path, &legacy_settings).unwrap();
        write_contacts(&paths.contacts_file_path, &contacts()).unwrap();
        let stale = crate::contacts_settings::stale_settings::make_stale(&paths);

        let without_writing = read_managed_settings_without_writing(&paths).unwrap();
        let contacts_without_writing = read_configured_contacts_without_writing(&paths).unwrap();
        stale.assert_untouched(&paths);

        assert_eq!(without_writing["dataFilePath"], paths.contacts_file_path.to_string_lossy().as_ref());
        assert_eq!(contacts_without_writing, read_configured_contacts(&paths).unwrap());
        assert_eq!(without_writing, read_managed_settings(&paths).unwrap());
        assert_eq!(without_writing, read_settings(&paths.settings_file_path).unwrap());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn keeps_live_legacy_shaped_paths_custom() {
        let directory = temporary_directory();
        let paths = managed_paths(&directory.join("win"));
        let legacy_root = directory.join("old-usb").join("win");
        let legacy_contacts = legacy_root.join("data/contacts.json");
        let legacy_backups = legacy_root.join("backups");
        let mut legacy_settings = settings();
        legacy_settings["dataFilePath"] = Value::String(legacy_contacts.to_string_lossy().into_owned());
        legacy_settings["backupDirectoryPath"] = Value::String(legacy_backups.to_string_lossy().into_owned());
        legacy_settings.as_object_mut().unwrap().remove("managedPaths");
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::create_dir_all(legacy_contacts.parent().unwrap()).unwrap();
        fs::create_dir_all(&legacy_backups).unwrap();
        write_contacts(&legacy_contacts, &contacts()).unwrap();
        write_settings(&paths.settings_file_path, &legacy_settings).unwrap();

        let loaded = read_managed_settings(&paths).unwrap();

        assert_eq!(loaded["dataFilePath"], legacy_settings["dataFilePath"]);
        assert_eq!(loaded["backupDirectoryPath"], legacy_settings["backupDirectoryPath"]);
        assert_eq!(loaded["managedPaths"], json!({ "dataFilePath": false, "backupDirectoryPath": false }));
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rebases_absent_legacy_paths_into_the_actual_portable_data_root() {
        let directory = temporary_directory();
        let usb_root = directory.join("HospiAgenda-USB");
        let portable_root = resolve_portable_data_root(&usb_root.join("HospiAgenda"), None, true).unwrap();
        let paths = managed_paths(&portable_root);
        let legacy_root = usb_root.join("win");
        let mut legacy_settings = settings();
        legacy_settings["dataFilePath"] = Value::String(legacy_root.join("data/contacts.json").to_string_lossy().into_owned());
        legacy_settings["backupDirectoryPath"] = Value::String(legacy_root.join("backups").to_string_lossy().into_owned());
        legacy_settings.as_object_mut().unwrap().remove("managedPaths");

        let rebased = rebase_managed_settings(&legacy_settings, &paths).unwrap();

        assert_eq!(rebased["dataFilePath"], paths.contacts_file_path.to_string_lossy().as_ref());
        assert_eq!(rebased["backupDirectoryPath"], paths.backup_directory.to_string_lossy().as_ref());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn clamps_historical_backup_retention_to_five() {
        let directory = temporary_directory();
        let path = directory.join("settings.json");
        let mut historical = settings();
        historical["ui"]["autoBackup"] = json!({
            "enabled": true,
            "trigger": "launch",
            "intervalHours": 2,
            "editCountThreshold": 10,
            "retentionCount": 6
        });

        write_settings(&path, &historical).unwrap();

        assert_eq!(read_settings(&path).unwrap()["ui"]["autoBackup"]["retentionCount"], 5);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn matches_persisted_transforms_for_paths_phones_and_socials() {
        let directory = temporary_directory();
        let contacts_path = directory.join("contacts.json");
        let settings_path = directory.join("settings.json");
        let mut dataset = contacts();
        dataset["records"][0]["displayName"] = json!(" ");
        dataset["records"][0]["contactMethods"]["phones"] = json!([{
            "id": "phone", "number": " (928) 000-000. ", "kind": "internal",
            "isPrimary": true, "confidential": false, "noPatientSharing": false
        }]);
        dataset["records"][0]["contactMethods"]["socials"] = json!([{
            "id": "social", "platform": "web", "url": "https://example.test/path", "isPrimary": true
        }]);
        let mut settings = settings();
        settings["dataFilePath"] = json!(" /data/contacts.json ");
        settings["backupDirectoryPath"] = json!(" /data/backups ");

        write_contacts(&contacts_path, &dataset).unwrap();
        write_settings(&settings_path, &settings).unwrap();

        let stored_contacts = read_contacts(&contacts_path).unwrap();
        let stored_settings = read_settings(&settings_path).unwrap();
        assert_eq!(stored_contacts["records"][0]["displayName"], " ");
        assert_eq!(stored_contacts["records"][0]["contactMethods"]["phones"][0]["number"], "928000000");
        assert_eq!(stored_settings["dataFilePath"], "/data/contacts.json");
        assert_eq!(stored_settings["backupDirectoryPath"], "/data/backups");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn phones_load_with_or_without_the_legacy_hidden_phone_flags() {
        let directory = temporary_directory();
        let path = directory.join("contacts.json");
        let mut dataset = contacts();
        dataset["records"][0]["contactMethods"]["phones"] = json!([
            { "id": "plain", "number": "928000001", "kind": "internal", "isPrimary": true },
            {
                "id": "legacy", "number": "928000002", "kind": "internal", "isPrimary": false,
                "confidential": true, "noPatientSharing": true,
                "externalNumbers": [{ "number": "928000003", "confidential": true, "noPatientSharing": false }, { "number": "928000004" }]
            }
        ]);

        write_contacts(&path, &dataset).unwrap();

        let phones = read_contacts(&path).unwrap()["records"][0]["contactMethods"]["phones"].clone();
        assert_eq!(phones.as_array().unwrap().len(), 2);
        assert!(phones[0].get("confidential").is_none());
        // The store only tolerates the legacy fields: it neither strips nor rewrites them.
        // Dropping them is the job of the renderer and of imports.
        assert_eq!(phones[1]["confidential"], true);
        assert_eq!(phones[1]["externalNumbers"].as_array().unwrap().len(), 2);
        assert_eq!(phones[1]["externalNumbers"][0]["confidential"], true);
        assert!(phones[1]["externalNumbers"][1].get("confidential").is_none());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rejects_empty_social_entries_and_invalid_phone_numbers() {
        let directory = temporary_directory();
        let path = directory.join("contacts.json");
        let mut empty_social = contacts();
        empty_social["records"][0]["contactMethods"]["socials"] = json!([{
            "id": "social", "platform": "web", "handle": "", "isPrimary": true
        }]);
        let mut empty_phone = contacts();
        empty_phone["records"][0]["contactMethods"]["phones"] = json!([{
            "id": "phone", "number": " ()-. ", "kind": "internal",
            "isPrimary": true, "confidential": false, "noPatientSharing": false
        }]);

        assert!(write_contacts(&path, &empty_social).is_err());
        assert!(write_contacts(&path, &empty_phone).is_err());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn accepts_catalog_arrays_above_nested_collection_limit() {
        let directory = temporary_directory();
        let path = directory.join("contacts.json");
        let mut dataset = contacts();
        dataset["catalogs"]["recordTypes"] = Value::Array(
            std::iter::repeat_with(|| Value::String("service".to_owned())).take(101).collect(),
        );

        write_contacts(&path, &dataset).unwrap();

        assert_eq!(read_contacts(&path).unwrap()["catalogs"]["recordTypes"].as_array().unwrap().len(), 101);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn matches_unicode_phone_social_nullish_and_leap_second_parity() {
        let directory = temporary_directory();
        let path = directory.join("contacts.json");
        let mut unicode_phone = contacts();
        unicode_phone["records"][0]["contactMethods"]["phones"] = json!([{
            "id": "phone", "number": "\u{00a0}(928)\t000-000\u{feff}", "kind": "internal",
            "isPrimary": true, "confidential": false, "noPatientSharing": false
        }]);
        write_contacts(&path, &unicode_phone).unwrap();
        assert_eq!(read_contacts(&path).unwrap()["records"][0]["contactMethods"]["phones"][0]["number"], "928000000");

        let mut next_line_phone = contacts();
        next_line_phone["records"][0]["contactMethods"]["phones"] = json!([{
            "id": "phone", "number": "928\u{0085}000", "kind": "internal",
            "isPrimary": true, "confidential": false, "noPatientSharing": false
        }]);
        write_contacts(&path, &next_line_phone).unwrap();
        assert_eq!(read_contacts(&path).unwrap()["records"][0]["contactMethods"]["phones"][0]["number"], "928\u{0085}000");

        let mut empty_handle = contacts();
        empty_handle["records"][0]["contactMethods"]["socials"] = json!([{
            "id": "social", "platform": "web", "handle": "", "url": "https://example.test", "isPrimary": true
        }]);
        let mut leap_second = contacts();
        leap_second["records"][0]["audit"]["createdAt"] = json!("2026-04-13T00:00:60Z");
        let mut lowercase_datetime = contacts();
        lowercase_datetime["records"][0]["audit"]["createdAt"] = json!("2026-04-13t00:00:00z");
        let mut spaced_datetime = contacts();
        spaced_datetime["records"][0]["audit"]["createdAt"] = json!("2026-04-13 00:00:00Z");
        let mut compact_offset = contacts();
        compact_offset["records"][0]["audit"]["createdAt"] = json!("2026-04-13T00:00:00+0100");
        let mut no_seconds_offset = contacts();
        no_seconds_offset["records"][0]["audit"]["createdAt"] = json!("2026-04-13T00:00+01:00");
        let mut colon_offset = contacts();
        colon_offset["records"][0]["audit"]["createdAt"] = json!("2026-04-13T00:00:00+01:00");

        assert!(write_contacts(&path, &empty_handle).is_err());
        assert!(write_contacts(&path, &leap_second).is_err());
        assert!(write_contacts(&path, &lowercase_datetime).is_err());
        assert!(write_contacts(&path, &spaced_datetime).is_err());
        assert!(write_contacts(&path, &compact_offset).is_err());
        assert!(write_contacts(&path, &no_seconds_offset).is_err());
        assert!(write_contacts(&path, &colon_offset).is_ok());
        fs::remove_dir_all(directory).unwrap();
    }
}
