use std::{
    io,
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::{
    data_paths::ManagedPaths,
    fs_json::{ensure_private_directory, read_file_up_to, write_file_atomically},
};

const MAX_FILE_SIZE: usize = 10 * 1024 * 1024;
const MAX_RECORDS: usize = 10_000;
static ID_SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub fn list(paths: &ManagedPaths) -> Result<Value, String> {
    Ok(read_dataset(paths)?["records"].clone())
}
pub fn list_imported(paths: &ManagedPaths) -> Result<Value, String> {
    Ok(read_dataset(paths)?["importedRecords"].clone())
}
pub fn list_teams(paths: &ManagedPaths) -> Result<Value, String> {
    Ok(read_dataset(paths)?["teams"].clone())
}
pub fn list_memberships(paths: &ManagedPaths) -> Result<Value, String> {
    Ok(read_dataset(paths)?["teamMemberships"].clone())
}

pub fn add(paths: &ManagedPaths, record: &Value) -> Result<Value, String> {
    let mut dataset = read_dataset(paths)?;
    validate_editable_record(record)?;
    let records = array_mut(&mut dataset, "records")?;
    ensure_unique_device_number(records, required_string(record, "deviceNumber")?, None)?;
    let mut next = editable_record(record)?;
    next.insert("id".to_owned(), Value::String(next_id("bsc", records)?));
    let next = Value::Object(next);
    records.insert(0, next.clone());
    write_dataset(paths, &dataset)?;
    Ok(next)
}

pub fn update(paths: &ManagedPaths, id: &str, record: &Value) -> Result<Value, String> {
    validate_id(id)?;
    validate_editable_record(record)?;
    let mut dataset = read_dataset(paths)?;
    let records = array_mut(&mut dataset, "records")?;
    let index = record_index(records, id, "No se encontró el busca. Vuelve a la lista y comprueba que sigue ahí.")?;
    ensure_unique_device_number(records, required_string(record, "deviceNumber")?, Some(id))?;
    let mut next = editable_record(record)?;
    next.insert("id".to_owned(), Value::String(id.to_owned()));
    let next = Value::Object(next);
    records[index] = next.clone();
    write_dataset(paths, &dataset)?;
    Ok(next)
}

pub fn delete(paths: &ManagedPaths, id: &str) -> Result<(), String> {
    validate_id(id)?;
    let mut dataset = read_dataset(paths)?;
    let records = array_mut(&mut dataset, "records")?;
    record_index(records, id, "No se encontró el busca. Vuelve a la lista y comprueba que sigue ahí.")?;
    crate::backups::create_beepers_delete_backup(paths).map_err(|error| error.to_string())?;
    records.retain(|record| record["id"] != id);
    array_mut(&mut dataset, "teamMemberships")?.retain(|membership| membership["beeperId"] != id);
    write_dataset(paths, &dataset)
}

pub fn update_imported(paths: &ManagedPaths, id: &str, changes: &Value) -> Result<Value, String> {
    validate_id(id)?;
    let changes = editable_imported(changes)?;
    let mut dataset = read_dataset(paths)?;
    let imported = array_mut(&mut dataset, "importedRecords")?;
    let index = record_index(
        imported,
        id,
        "No se encontró el busca importado. Vuelve a la lista y comprueba que sigue ahí.",
    )?;
    let current = imported[index]
        .as_object()
        .ok_or_else(|| "invalid imported beeper record".to_owned())?
        .clone();
    let source_fingerprint = current
        .get("sourceFingerprint")
        .cloned()
        .unwrap_or(Value::String(imported_source_fingerprint(&current)?));
    let named_layout = current.contains_key("name")
        || current.contains_key("category")
        || !current.contains_key("holderType");
    if !named_layout && !changes.contains_key("assignedTo") {
        return Err("El titular del busca es obligatorio. Escribe quién lo tiene asignado.".to_owned());
    }
    let mut next = current;
    for field in ["deviceNumber", "department"] {
        next.insert(field.to_owned(), changes[field].clone());
    }
    next.insert("sourceFingerprint".to_owned(), source_fingerprint);
    next.insert("manuallyEdited".to_owned(), Value::Bool(true));
    if named_layout {
        replace_optional_string(&mut next, "name", changes.get("assignedTo"));
    } else {
        replace_optional_string(&mut next, "holderType", changes.get("assignedTo"));
    }
    replace_optional_string(&mut next, "category", changes.get("role"));
    let next = Value::Object(next);
    validate_imported_record(&next)?;
    imported[index] = next.clone();
    write_dataset(paths, &dataset)?;
    Ok(next)
}

pub fn add_team(paths: &ManagedPaths, team: &Value) -> Result<Value, String> {
    validate_editable_team(team)?;
    let mut dataset = read_dataset(paths)?;
    let teams = array_mut(&mut dataset, "teams")?;
    ensure_unique_team_display_id(teams, required_string(team, "displayId")?, None)?;
    let mut next = editable_team(team)?;
    next.insert("id".to_owned(), Value::String(next_id("team", teams)?));
    let next = Value::Object(next);
    teams.push(next.clone());
    write_dataset(paths, &dataset)?;
    Ok(next)
}

pub fn update_team(paths: &ManagedPaths, id: &str, team: &Value) -> Result<Value, String> {
    validate_id(id)?;
    validate_editable_team(team)?;
    let mut dataset = read_dataset(paths)?;
    let teams = array_mut(&mut dataset, "teams")?;
    let index = record_index(teams, id, "No se encontró el equipo. Vuelve a la lista y comprueba que sigue ahí.")?;
    ensure_unique_team_display_id(teams, required_string(team, "displayId")?, Some(id))?;
    let mut next = editable_team(team)?;
    next.insert("id".to_owned(), Value::String(id.to_owned()));
    let next = Value::Object(next);
    teams[index] = next.clone();
    write_dataset(paths, &dataset)?;
    Ok(next)
}

pub fn delete_team(paths: &ManagedPaths, id: &str) -> Result<(), String> {
    validate_id(id)?;
    let mut dataset = read_dataset(paths)?;
    let teams = array_mut(&mut dataset, "teams")?;
    record_index(teams, id, "No se encontró el equipo. Vuelve a la lista y comprueba que sigue ahí.")?;
    crate::backups::create_beepers_delete_backup(paths).map_err(|error| error.to_string())?;
    teams.retain(|team| team["id"] != id);
    array_mut(&mut dataset, "teamMemberships")?.retain(|membership| membership["teamId"] != id);
    write_dataset(paths, &dataset)
}

pub fn set_team_members(
    paths: &ManagedPaths,
    team_id: &str,
    beeper_ids: &[String],
) -> Result<Value, String> {
    validate_id(team_id)?;
    if beeper_ids.len() > MAX_RECORDS
        || beeper_ids
            .iter()
            .any(|id| id.trim().is_empty() || utf16_len(id) > 255)
    {
        return Err("Los miembros del equipo no son válidos. Revisa los buscas elegidos e inténtalo de nuevo.".to_owned());
    }
    let mut dataset = read_dataset(paths)?;
    if !array(&dataset, "teams")?
        .iter()
        .any(|team| team["id"] == team_id)
    {
        return Err("No se encontró el equipo. Vuelve a la lista y comprueba que sigue ahí.".to_owned());
    }
    let available: std::collections::HashSet<&str> = array(&dataset, "records")?
        .iter()
        .chain(array(&dataset, "importedRecords")?.iter())
        .filter_map(|record| record["id"].as_str())
        .collect();
    let mut members = Vec::new();
    for beeper_id in beeper_ids {
        if !available.contains(beeper_id.as_str()) {
            return Err("No se encontró el busca. Vuelve a la lista y comprueba que sigue ahí.".to_owned());
        }
        if !members
            .iter()
            .any(|member: &Value| member["beeperId"].as_str() == Some(beeper_id))
        {
            members.push(json!({ "teamId": team_id, "beeperId": beeper_id }));
        }
    }
    let memberships = array_mut(&mut dataset, "teamMemberships")?;
    memberships.retain(|membership| membership["teamId"] != team_id);
    memberships.extend(members.clone());
    write_dataset(paths, &dataset)?;
    Ok(Value::Array(members))
}

/// Identity of a pager across imports: spacing and case never tell two apart.
fn device_key(record: &Value) -> String {
    record["deviceNumber"].as_str().unwrap_or_default().chars().filter(|c| !crate::contacts_settings::is_ecmascript_whitespace(*c)).collect::<String>().to_lowercase()
}

fn is_blank_text(value: Option<&Value>) -> bool {
    value.and_then(Value::as_str).is_none_or(|text| text.trim().is_empty())
}

/// The stored record completed with what the sheet adds. Nothing the stored
/// record already says is replaced, so manual corrections survive a re-import.
fn merge_sheet_record(stored: &Map<String, Value>, incoming: &Map<String, Value>, fingerprint: String) -> Map<String, Value> {
    let mut merged = stored.clone();
    for field in ["department", "holderType", "name", "category", "service", "sourceSheet"] {
        if is_blank_text(merged.get(field)) {
            match incoming.get(field).filter(|value| !is_blank_text(Some(value))) {
                Some(value) => merged.insert(field.to_owned(), value.clone()),
                None => merged.remove(field),
            };
        }
    }
    merged.entry("sourceFingerprint").or_insert(Value::String(fingerprint));
    merged
}

/// Updates the imported pagers from a workbook's pager sheets, adds the new
/// ones and returns how many the file holds, and whether the store was written
/// (a file that leaves it as it is writes and backs up nothing). A pager already
/// stored keeps its id and its values, and one the file does not mention is kept
/// as it is, with its team memberships, after the file's pagers. The previous
/// file is backed up under `backup_prefix` first.
pub(crate) fn import_sheet_records(paths: &ManagedPaths, incoming: &[Value], backup_prefix: &str) -> Result<(usize, bool), String> {
    let mut dataset = read_dataset(paths)?;
    let stored = array(&dataset, "importedRecords")?.clone();
    let mut known: Vec<Value> = array(&dataset, "records")?.iter().chain(&stored).cloned().collect();
    let mut imported = Vec::with_capacity(incoming.len());
    let mut matched_ids: std::collections::HashSet<String> = std::collections::HashSet::new();

    for raw in incoming {
        let raw = raw.as_object().ok_or_else(|| "invalid imported beeper record".to_owned())?;
        let fingerprint = imported_source_fingerprint(raw)?;
        let key = device_key(&Value::Object(raw.clone()));
        // By pager number first; a manually corrected number is found by its source.
        let matching = stored
            .iter()
            .find(|record| device_key(record) == key)
            .or_else(|| stored.iter().find(|record| record["manuallyEdited"] == Value::Bool(true) && record["sourceFingerprint"] == fingerprint.as_str()));
        let record = match matching.and_then(Value::as_object) {
            Some(existing) => {
                matched_ids.extend(existing.get("id").and_then(Value::as_str).map(str::to_owned));
                merge_sheet_record(existing, raw, fingerprint)
            }
            None => {
                let mut created = raw.clone();
                created.insert("id".to_owned(), Value::String(next_id("ibsc", &known)?));
                created.insert("sourceFingerprint".to_owned(), Value::String(fingerprint));
                known.push(Value::Object(created.clone()));
                created
            }
        };
        imported.push(Value::Object(record));
    }

    let previous = serde_json::to_vec_pretty(&dataset).map_err(|_| "cannot serialize beepers JSON".to_owned())?;
    let count = imported.len();
    imported.extend(stored.iter().filter(|record| !record["id"].as_str().is_some_and(|id| matched_ids.contains(id))).cloned());
    let available: std::collections::HashSet<String> =
        array(&dataset, "records")?.iter().chain(&imported).filter_map(|record| record["id"].as_str().map(str::to_owned)).collect();
    dataset["importedRecords"] = Value::Array(imported);
    array_mut(&mut dataset, "teamMemberships")?.retain(|membership| membership["beeperId"].as_str().is_some_and(|id| available.contains(id)));
    let dataset = validated_dataset(&dataset)?;
    // A file that adds and changes no pager leaves the store, and its backups, as they are.
    if serde_json::to_vec_pretty(&dataset).map_err(|_| "cannot serialize beepers JSON".to_owned())? == previous {
        return Ok((count, false));
    }
    crate::backups::create_prefixed_backup(paths, backup_prefix, &previous).map_err(|error| error.to_string())?;
    write_dataset(paths, &dataset)?;
    Ok((count, true))
}

pub fn read_dataset(paths: &ManagedPaths) -> Result<Value, String> {
    match read_dataset_file(&paths.beepers_file_path) {
        Ok(dataset) => Ok(dataset),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            match read_dataset_file(&paths.legacy_beepers_file_path) {
                Ok(dataset) => {
                    write_dataset(paths, &dataset)?;
                    Ok(dataset)
                }
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(empty_dataset()),
                Err(error) => Err(error.to_string()),
            }
        }
        Err(error) => Err(error.to_string()),
    }
}

fn read_dataset_file(path: &Path) -> Result<Value, crate::fs_json::FileAccessError> {
    let bytes = read_file_up_to(path, MAX_FILE_SIZE)?;
    let mut dataset = serde_json::from_slice(&bytes).map_err(|_| {
        crate::fs_json::filesystem_error(
            "parse JSON",
            path,
            io::Error::from(io::ErrorKind::InvalidData),
        )
    })?;
    normalize_dataset(&mut dataset).map_err(|_| {
        crate::fs_json::filesystem_error(
            "validate JSON",
            path,
            io::Error::from(io::ErrorKind::InvalidData),
        )
    })?;
    Ok(dataset)
}

/// Validates and normalizes a beepers dataset without touching storage.
pub(crate) fn validated_dataset(dataset: &Value) -> Result<Value, String> {
    let mut normalized = dataset.clone();
    normalize_dataset(&mut normalized)?;
    Ok(normalized)
}

pub(crate) fn write_dataset(paths: &ManagedPaths, dataset: &Value) -> Result<(), String> {
    let normalized = validated_dataset(dataset)?;
    ensure_private_directory(&paths.data_directory).map_err(|error| error.to_string())?;
    let bytes = serde_json::to_vec_pretty(&normalized)
        .map_err(|_| "cannot serialize beepers JSON".to_owned())?;
    if bytes.len() > MAX_FILE_SIZE {
        return Err("beepers JSON is too large".to_owned());
    }
    write_file_atomically(&paths.beepers_file_path, &bytes).map_err(|error| error.to_string())
}

fn empty_dataset() -> Value {
    json!({ "version": "1.0.0", "records": [], "importedRecords": [], "teams": [], "teamMemberships": [] })
}

fn normalize_dataset(dataset: &mut Value) -> Result<(), String> {
    {
        let object = dataset
            .as_object_mut()
            .ok_or_else(|| "invalid beepers dataset".to_owned())?;
        if object.get("version").and_then(Value::as_str) != Some("1.0.0") {
            return Err("invalid beepers dataset".to_owned());
        }
        for field in ["importedRecords", "teams", "teamMemberships"] {
            if object.get(field).is_none_or(Value::is_null) {
                object.insert(field.to_owned(), Value::Array(Vec::new()));
            }
        }
        retain_fields(
            object,
            &[
                "version",
                "records",
                "importedRecords",
                "teams",
                "teamMemberships",
            ],
        );
    }
    for record in array_mut(dataset, "records")? {
        normalize_record(record);
    }
    for record in array_mut(dataset, "importedRecords")? {
        normalize_imported_record(record);
    }
    for team in array_mut(dataset, "teams")? {
        normalize_team(team);
    }
    for membership in array_mut(dataset, "teamMemberships")? {
        normalize_membership(membership);
    }
    let records = array(dataset, "records")?;
    if records.len() > MAX_RECORDS {
        return Err("invalid beepers dataset".to_owned());
    }
    for record in records {
        validate_record(record)?;
    }
    let imported = array(dataset, "importedRecords")?;
    if imported.len() > MAX_RECORDS {
        return Err("invalid beepers dataset".to_owned());
    }
    for record in imported {
        validate_imported_record(record)?;
    }
    let teams = array(dataset, "teams")?;
    if teams.len() > MAX_RECORDS {
        return Err("invalid beepers dataset".to_owned());
    }
    let mut team_ids = std::collections::HashSet::new();
    let mut display_ids = std::collections::HashSet::new();
    for team in teams {
        validate_team(team)?;
        if !team_ids.insert(team["id"].as_str().unwrap())
            || !display_ids.insert(normalize_display_id(team["displayId"].as_str().unwrap()))
        {
            return Err("invalid beepers dataset".to_owned());
        }
    }
    let beeper_ids: std::collections::HashSet<&str> = records
        .iter()
        .chain(imported.iter())
        .filter_map(|record| record["id"].as_str())
        .collect();
    let memberships = array(dataset, "teamMemberships")?;
    if memberships.len() > MAX_RECORDS {
        return Err("invalid beepers dataset".to_owned());
    }
    let mut seen = std::collections::HashSet::new();
    for membership in memberships {
        let team_id = bounded_string(membership.get("teamId"), 1, 255)?;
        let beeper_id = bounded_string(membership.get("beeperId"), 1, 255)?;
        if !team_ids.contains(team_id)
            || !beeper_ids.contains(beeper_id)
            || !seen.insert((team_id, beeper_id))
        {
            return Err("invalid beepers dataset".to_owned());
        }
    }
    Ok(())
}

fn validate_record(record: &Value) -> Result<(), String> {
    validate_editable_record(record)?;
    let id = required_string(record, "id")?;
    if !valid_prefixed_hex_id(id, "bsc_") {
        return Err("invalid beeper record".to_owned());
    }
    Ok(())
}
fn validate_editable_record(record: &Value) -> Result<(), String> {
    for field in ["deviceNumber", "assignedTo", "department", "role"] {
        bounded_string(record.get(field), 1, 255)?;
    }
    if !matches!(
        record.get("shift").and_then(Value::as_str),
        Some("mañana" | "tarde" | "noche")
    ) {
        return Err("invalid beeper record".to_owned());
    }
    optional_string(record.get("group"), 255)?;
    Ok(())
}
fn editable_record(record: &Value) -> Result<Map<String, Value>, String> {
    validate_editable_record(record)?;
    let mut editable = Map::new();
    for field in ["deviceNumber", "assignedTo"] {
        editable.insert(
            field.to_owned(),
            Value::String(trimmed_required(record, field)?),
        );
    }
    for field in ["department", "role"] {
        editable.insert(
            field.to_owned(),
            Value::String(trimmed_required(record, field)?.to_uppercase()),
        );
    }
    editable.insert("shift".to_owned(), record["shift"].clone());
    if let Some(group) = trimmed_optional(record, "group")? {
        editable.insert("group".to_owned(), Value::String(group));
    }
    Ok(editable)
}
fn validate_imported_record(record: &Value) -> Result<(), String> {
    let id = required_string(record, "id")?;
    if !valid_prefixed_hex_id(id, "ibsc_") {
        return Err("invalid imported beeper record".to_owned());
    }
    bounded_string(record.get("deviceNumber"), 1, 255)?;
    bounded_string(record.get("department"), 1, 255)?;
    optional_nonempty_string(record.get("holderType"), 255)?;
    for field in ["name", "category", "service"] {
        optional_string(record.get(field), 255)?;
    }
    optional_string(record.get("schedule"), 1000)?;
    optional_string(record.get("notes"), 4000)?;
    bounded_string(record.get("sourceSheet"), 1, 255)?;
    if !record
        .get("sourceRow")
        .and_then(Value::as_u64)
        .is_some_and(|value| value <= 9_007_199_254_740_991)
    {
        return Err("invalid imported beeper record".to_owned());
    }
    optional_nonempty_string(record.get("sourceId"), 255)?;
    if record.get("sourceFingerprint").is_some_and(|value| {
        !value.as_str().is_some_and(|value| {
            value.len() == 64
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
        })
    }) {
        return Err("invalid imported beeper record".to_owned());
    }
    if record
        .get("manuallyEdited")
        .is_some_and(|value| !value.is_boolean())
    {
        return Err("invalid imported beeper record".to_owned());
    }
    Ok(())
}
fn validate_editable_imported(record: &Value) -> Result<(), String> {
    bounded_string(record.get("deviceNumber"), 1, 255)?;
    bounded_string(record.get("department"), 1, 255)?;
    optional_string(record.get("assignedTo"), 255)?;
    optional_string(record.get("role"), 255)?;
    Ok(())
}
fn editable_imported(record: &Value) -> Result<Map<String, Value>, String> {
    validate_editable_imported(record)?;
    let mut editable = Map::new();
    editable.insert(
        "deviceNumber".to_owned(),
        Value::String(trimmed_required(record, "deviceNumber")?),
    );
    editable.insert(
        "department".to_owned(),
        Value::String(trimmed_required(record, "department")?.to_uppercase()),
    );
    if let Some(assigned_to) = trimmed_optional(record, "assignedTo")? {
        editable.insert("assignedTo".to_owned(), Value::String(assigned_to));
    }
    if let Some(role) = trimmed_optional(record, "role")? {
        editable.insert("role".to_owned(), Value::String(role.to_uppercase()));
    }
    Ok(editable)
}
fn validate_team(team: &Value) -> Result<(), String> {
    bounded_string(team.get("id"), 1, 255)?;
    validate_editable_team(team)
}
fn validate_editable_team(team: &Value) -> Result<(), String> {
    bounded_string(team.get("name"), 1, 255)?;
    bounded_string(team.get("displayId"), 1, 255)?;
    Ok(())
}
fn editable_team(team: &Value) -> Result<Map<String, Value>, String> {
    validate_editable_team(team)?;
    Ok(Map::from_iter([
        (
            "name".to_owned(),
            Value::String(trimmed_required(team, "name")?),
        ),
        (
            "displayId".to_owned(),
            Value::String(trimmed_required(team, "displayId")?),
        ),
    ]))
}
fn normalize_record(record: &mut Value) {
    let Some(record) = record.as_object_mut() else {
        return;
    };
    retain_fields(
        record,
        &[
            "id",
            "deviceNumber",
            "assignedTo",
            "department",
            "role",
            "shift",
            "group",
        ],
    );
    for field in ["deviceNumber", "assignedTo", "group"] {
        trim_field(record, field);
    }
    for field in ["department", "role"] {
        uppercase_trimmed_field(record, field);
    }
}
fn normalize_imported_record(record: &mut Value) {
    let Some(record) = record.as_object_mut() else {
        return;
    };
    retain_fields(
        record,
        &[
            "id",
            "deviceNumber",
            "department",
            "holderType",
            "name",
            "category",
            "service",
            "schedule",
            "notes",
            "sourceSheet",
            "sourceRow",
            "sourceFingerprint",
            "sourceId",
            "manuallyEdited",
        ],
    );
    trim_field(record, "deviceNumber");
    uppercase_trimmed_field(record, "department");
    for field in [
        "holderType",
        "name",
        "service",
        "schedule",
        "notes",
        "sourceSheet",
        "sourceId",
    ] {
        trim_field(record, field);
    }
    uppercase_trimmed_field(record, "category");
    remove_blank_trimmed_field(record, "category");
    normalize_source_row(record);
}
fn normalize_team(team: &mut Value) {
    let Some(team) = team.as_object_mut() else {
        return;
    };
    retain_fields(team, &["id", "name", "displayId"]);
    for field in ["id", "name", "displayId"] {
        trim_field(team, field);
    }
}
fn normalize_membership(membership: &mut Value) {
    let Some(membership) = membership.as_object_mut() else {
        return;
    };
    retain_fields(membership, &["teamId", "beeperId"]);
    for field in ["teamId", "beeperId"] {
        trim_field(membership, field);
    }
}
fn retain_fields(object: &mut Map<String, Value>, fields: &[&str]) {
    object.retain(|field, _| fields.contains(&field.as_str()));
}
fn trim_field(object: &mut Map<String, Value>, field: &str) {
    if let Some(Value::String(value)) = object.get_mut(field) {
        *value = value.trim().to_owned();
    }
}
fn uppercase_trimmed_field(object: &mut Map<String, Value>, field: &str) {
    if let Some(Value::String(value)) = object.get_mut(field) {
        *value = value.trim().to_uppercase();
    }
}
fn remove_blank_trimmed_field(object: &mut Map<String, Value>, field: &str) {
    if object
        .get(field)
        .is_some_and(|value| value.as_str() == Some(""))
    {
        object.remove(field);
    }
}
fn normalize_source_row(record: &mut Map<String, Value>) {
    let Some(value) = record.get_mut("sourceRow").and_then(|value| value.as_f64()) else {
        return;
    };
    if value.is_finite() && value >= 0.0 && value.fract() == 0.0 && value <= 9_007_199_254_740_991.0
    {
        record.insert("sourceRow".to_owned(), Value::from(value as u64));
    }
}
fn bounded_string<'a>(
    value: Option<&'a Value>,
    minimum: usize,
    maximum: usize,
) -> Result<&'a str, String> {
    let value = value
        .and_then(Value::as_str)
        .ok_or_else(|| "invalid beepers dataset".to_owned())?;
    let trimmed = value.trim();
    if utf16_len(trimmed) < minimum || utf16_len(trimmed) > maximum {
        return Err("invalid beepers dataset".to_owned());
    }
    Ok(value)
}
fn optional_string(value: Option<&Value>, maximum: usize) -> Result<(), String> {
    if let Some(value) = value {
        if value
            .as_str()
            .is_none_or(|value| utf16_len(value.trim()) > maximum)
        {
            return Err("invalid beepers dataset".to_owned());
        }
    }
    Ok(())
}
fn optional_nonempty_string(value: Option<&Value>, maximum: usize) -> Result<(), String> {
    if value.is_some() {
        bounded_string(value, 1, maximum)?;
    }
    Ok(())
}
fn trimmed_required(value: &Value, field: &str) -> Result<String, String> {
    Ok(required_string(value, field)?.trim().to_owned())
}
fn trimmed_optional(value: &Value, field: &str) -> Result<Option<String>, String> {
    let Some(value) = value.get(field) else {
        return Ok(None);
    };
    let value = value
        .as_str()
        .ok_or_else(|| "invalid beepers dataset".to_owned())?
        .trim();
    Ok((!value.is_empty()).then(|| value.to_owned()))
}
fn required_string<'a>(value: &'a Value, field: &str) -> Result<&'a str, String> {
    bounded_string(value.get(field), 1, 255)
}
fn valid_prefixed_hex_id(value: &str, prefix: &str) -> bool {
    value.strip_prefix(prefix).is_some_and(|id| {
        id.len() == 8
            && id
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
    })
}
fn array<'a>(dataset: &'a Value, field: &str) -> Result<&'a Vec<Value>, String> {
    dataset
        .get(field)
        .and_then(Value::as_array)
        .ok_or_else(|| "invalid beepers dataset".to_owned())
}
fn array_mut<'a>(dataset: &'a mut Value, field: &str) -> Result<&'a mut Vec<Value>, String> {
    dataset
        .get_mut(field)
        .and_then(Value::as_array_mut)
        .ok_or_else(|| "invalid beepers dataset".to_owned())
}
fn record_index(records: &[Value], id: &str, message: &str) -> Result<usize, String> {
    records
        .iter()
        .position(|record| record["id"] == id)
        .ok_or_else(|| message.to_owned())
}
fn validate_id(id: &str) -> Result<(), String> {
    if id.trim().is_empty() || utf16_len(id) > 255 {
        Err("ID de busca inválido.".to_owned())
    } else {
        Ok(())
    }
}
fn utf16_len(value: &str) -> usize {
    value.encode_utf16().count()
}
fn normalize_display_id(value: &str) -> String {
    value.trim().to_lowercase()
}
fn ensure_unique_device_number(
    records: &[Value],
    number: &str,
    current_id: Option<&str>,
) -> Result<(), String> {
    if records.iter().any(|record| {
        record["id"].as_str() != current_id
            && normalize_display_id(record["deviceNumber"].as_str().unwrap_or_default())
                == normalize_display_id(number)
    }) {
        Err(format!(
            "El número de busca \"{number}\" ya está registrado. Usa otro número."
        ))
    } else {
        Ok(())
    }
}
fn ensure_unique_team_display_id(
    teams: &[Value],
    display_id: &str,
    current_id: Option<&str>,
) -> Result<(), String> {
    if teams.iter().any(|team| {
        team["id"].as_str() != current_id
            && normalize_display_id(team["displayId"].as_str().unwrap_or_default())
                == normalize_display_id(display_id)
    }) {
        Err(format!(
            "El número de equipo \"{display_id}\" ya está registrado. Usa otro número."
        ))
    } else {
        Ok(())
    }
}
fn next_id(prefix: &str, records: &[Value]) -> Result<String, String> {
    for _ in 0..1000 {
        let sequence = ID_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| "clock unavailable".to_owned())?
            .as_nanos() as u64;
        let id = format!("{prefix}_{:08x}", now.wrapping_add(sequence) as u32);
        if !records.iter().any(|record| record["id"] == id) {
            return Ok(id);
        }
    }
    Err("No se pudo crear el busca. Inténtalo de nuevo; si vuelve a pasar, avisa a informática.".to_owned())
}
fn replace_optional_string(object: &mut Map<String, Value>, field: &str, value: Option<&Value>) {
    match value.and_then(Value::as_str) {
        Some(value) => {
            object.insert(field.to_owned(), Value::String(value.to_owned()));
        }
        None => {
            object.remove(field);
        }
    };
}
fn imported_source_fingerprint(record: &Map<String, Value>) -> Result<String, String> {
    let fields = json!([
        normalized_imported_field(record.get("sourceSheet"))?,
        record
            .get("sourceRow")
            .cloned()
            .ok_or_else(|| "invalid imported beeper record".to_owned())?,
        normalized_imported_field(record.get("deviceNumber"))?,
        normalized_imported_field(record.get("department"))?,
        normalized_optional_imported_field(record.get("holderType")),
        normalized_optional_imported_field(record.get("name")),
        normalized_optional_imported_field(record.get("category")),
        normalized_optional_imported_field(record.get("service"))
    ]);
    let encoded = serde_json::to_string(&fields)
        .map_err(|_| "cannot serialize imported beeper fingerprint".to_owned())?;
    Ok(format!("{:x}", Sha256::digest(encoded.as_bytes())))
}
fn normalized_imported_field(value: Option<&Value>) -> Result<String, String> {
    Ok(value
        .and_then(Value::as_str)
        .ok_or_else(|| "invalid imported beeper record".to_owned())?
        .trim()
        .to_lowercase())
}
fn normalized_optional_imported_field(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .map(|value| value.trim().to_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::{
        add, delete, list, list_imported, list_memberships, list_teams, read_dataset,
        set_team_members, update, update_imported,
    };
    use crate::{
        contacts_settings::{default_settings, write_settings},
        data_paths::managed_paths,
    };
    use serde_json::json;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);
    fn paths() -> crate::data_paths::ManagedPaths {
        let root = std::env::temp_dir().join(format!(
            "hospiagenda-beepers-{}-{}",
            std::process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("data")).unwrap();
        let paths = managed_paths(&root);
        write_settings(&paths.settings_file_path, &default_settings(&paths)).unwrap();
        paths
    }
    fn record() -> serde_json::Value {
        json!({ "deviceNumber": "1234", "assignedTo": "Ana", "department": "UCI", "role": "MEDICA", "shift": "mañana" })
    }

    #[test]
    fn reads_electron_normalized_values_before_checking_memberships() {
        let paths = paths();
        fs::write(&paths.beepers_file_path, serde_json::to_vec(&json!({
            "version": "1.0.0",
            "unexpectedDatasetField": "drop me",
            "records": [{ "id": "bsc_1234abcd", "deviceNumber": " 1234 ", "assignedTo": " Ana ", "department": " uci ", "role": " medica ", "shift": "mañana", "group": "   ", "unexpectedRecordField": "drop me" }],
            "importedRecords": [{ "id": "ibsc_1234abcd", "deviceNumber": " 4321 ", "department": " urgencias ", "name": " Bea ", "category": " enfermera ", "service": " Planta 2 ", "sourceSheet": " Buscas ", "sourceRow": 9 }],
            "teams": [{ "id": " team_1 ", "name": " UCI ", "displayId": " 9001 " }],
            "teamMemberships": [{ "teamId": " team_1 ", "beeperId": " bsc_1234abcd " }]
        })).unwrap()).unwrap();

        assert_eq!(
            list(&paths).unwrap()[0],
            json!({ "id": "bsc_1234abcd", "deviceNumber": "1234", "assignedTo": "Ana", "department": "UCI", "role": "MEDICA", "shift": "mañana", "group": "" })
        );
        assert_eq!(
            list_imported(&paths).unwrap()[0],
            json!({ "id": "ibsc_1234abcd", "deviceNumber": "4321", "department": "URGENCIAS", "name": "Bea", "category": "ENFERMERA", "service": "Planta 2", "sourceSheet": "Buscas", "sourceRow": 9 })
        );
        assert_eq!(
            list_teams(&paths).unwrap()[0],
            json!({ "id": "team_1", "name": "UCI", "displayId": "9001" })
        );
        assert_eq!(
            list_memberships(&paths).unwrap(),
            json!([{ "teamId": "team_1", "beeperId": "bsc_1234abcd" }])
        );
        assert!(read_dataset(&paths)
            .unwrap()
            .get("unexpectedDatasetField")
            .is_none());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn rejects_imported_source_rows_above_the_javascript_safe_integer_limit() {
        let paths = paths();
        let mut dataset = json!({ "version": "1.0.0", "records": [], "importedRecords": [{ "id": "ibsc_1234abcd", "deviceNumber": "1234", "department": "UCI", "sourceSheet": "Buscas", "sourceRow": 9007199254740991u64 }], "teams": [], "teamMemberships": [] });
        fs::write(
            &paths.beepers_file_path,
            serde_json::to_vec(&dataset).unwrap(),
        )
        .unwrap();
        assert!(read_dataset(&paths).is_ok());
        dataset["importedRecords"][0]["sourceRow"] = json!(9007199254740992u64);
        fs::write(
            &paths.beepers_file_path,
            serde_json::to_vec(&dataset).unwrap(),
        )
        .unwrap();
        assert!(read_dataset(&paths).is_err());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn accepts_integral_float_source_rows_and_rejects_fractional_ones() {
        let paths = paths();
        let mut dataset = json!({ "version": "1.0.0", "records": [], "importedRecords": [{ "id": "ibsc_1234abcd", "deviceNumber": "1234", "department": "UCI", "sourceSheet": "Buscas", "sourceRow": 1.0 }], "teams": [], "teamMemberships": [] });
        fs::write(
            &paths.beepers_file_path,
            serde_json::to_vec(&dataset).unwrap(),
        )
        .unwrap();
        assert_eq!(
            read_dataset(&paths).unwrap()["importedRecords"][0]["sourceRow"],
            json!(1)
        );
        dataset["importedRecords"][0]["sourceRow"] = json!(1.5);
        fs::write(
            &paths.beepers_file_path,
            serde_json::to_vec(&dataset).unwrap(),
        )
        .unwrap();
        assert!(read_dataset(&paths).is_err());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }

    #[test]
    fn reads_legacy_dataset_without_replacing_it() {
        let paths = paths();
        let legacy = serde_json::to_vec(&json!({ "version": "1.0.0", "records": [], "importedRecords": null, "teams": null, "teamMemberships": null })).unwrap();
        fs::write(&paths.legacy_beepers_file_path, &legacy).unwrap();
        assert_eq!(list(&paths).unwrap(), json!([]));
        assert_eq!(fs::read(&paths.legacy_beepers_file_path).unwrap(), legacy);
        assert!(paths.beepers_file_path.exists());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn deleting_a_beeper_removes_its_memberships() {
        let paths = paths();
        let beeper = add(&paths, &record()).unwrap();
        let team = super::add_team(&paths, &json!({ "name": "UCI", "displayId": "uci" })).unwrap();
        set_team_members(
            &paths,
            team["id"].as_str().unwrap(),
            &[beeper["id"].as_str().unwrap().to_owned()],
        )
        .unwrap();
        delete(&paths, beeper["id"].as_str().unwrap()).unwrap();
        assert_eq!(read_dataset(&paths).unwrap()["teamMemberships"], json!([]));
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn deleting_a_beeper_creates_a_backup_before_mutating_data() {
        let paths = paths();
        let beeper = add(&paths, &record()).unwrap();
        delete(&paths, beeper["id"].as_str().unwrap()).unwrap();
        let backups = fs::read_dir(&paths.backup_directory)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(backups.len(), 1);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(backups[0].path()).unwrap())
                .unwrap()["records"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn failed_beeper_backup_leaves_records_and_memberships_intact() {
        let paths = paths();
        let beeper = add(&paths, &record()).unwrap();
        let team = super::add_team(&paths, &json!({ "name": "UCI", "displayId": "uci" })).unwrap();
        set_team_members(
            &paths,
            team["id"].as_str().unwrap(),
            &[beeper["id"].as_str().unwrap().to_owned()],
        )
        .unwrap();
        let blocked_backup_path = paths.app_data_root.join("blocked-backups");
        fs::write(&blocked_backup_path, b"not a directory").unwrap();
        let mut settings = default_settings(&paths);
        settings["backupDirectoryPath"] = json!(blocked_backup_path);
        settings["managedPaths"]["backupDirectoryPath"] = json!(false);
        write_settings(&paths.settings_file_path, &settings).unwrap();
        let before = fs::read(&paths.beepers_file_path).unwrap();
        assert!(delete(&paths, beeper["id"].as_str().unwrap()).is_err());
        assert_eq!(fs::read(&paths.beepers_file_path).unwrap(), before);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn failed_team_backup_leaves_team_and_memberships_intact() {
        let paths = paths();
        let beeper = add(&paths, &record()).unwrap();
        let team = super::add_team(&paths, &json!({ "name": "UCI", "displayId": "uci" })).unwrap();
        set_team_members(
            &paths,
            team["id"].as_str().unwrap(),
            &[beeper["id"].as_str().unwrap().to_owned()],
        )
        .unwrap();
        let blocked_backup_path = paths.app_data_root.join("blocked-backups");
        fs::write(&blocked_backup_path, b"not a directory").unwrap();
        let mut settings = default_settings(&paths);
        settings["backupDirectoryPath"] = json!(blocked_backup_path);
        settings["managedPaths"]["backupDirectoryPath"] = json!(false);
        write_settings(&paths.settings_file_path, &settings).unwrap();
        let before = fs::read(&paths.beepers_file_path).unwrap();
        assert!(super::delete_team(&paths, team["id"].as_str().unwrap()).is_err());
        assert_eq!(fs::read(&paths.beepers_file_path).unwrap(), before);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn updates_and_lists_manual_beepers() {
        let paths = paths();
        let beeper = add(&paths, &record()).unwrap();
        let updated = update(&paths, beeper["id"].as_str().unwrap(), &json!({ "deviceNumber": "4321", "assignedTo": "Bea", "department": "ER", "role": "MEDICA", "shift": "tarde" })).unwrap();
        assert_eq!(list(&paths).unwrap(), json!([updated]));
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn creating_a_beeper_drops_unknown_fields_before_persistence() {
        let paths = paths();
        let mut payload = record();
        payload["unexpected"] = json!("x".repeat(super::MAX_FILE_SIZE));
        let created = add(&paths, &payload).unwrap();
        assert!(created.get("unexpected").is_none());
        assert!(read_dataset(&paths).unwrap()["records"][0]
            .get("unexpected")
            .is_none());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn updating_a_beeper_drops_unknown_fields_before_persistence() {
        let paths = paths();
        let beeper = add(&paths, &record()).unwrap();
        let mut payload = record();
        payload["unexpected"] = json!("x".repeat(super::MAX_FILE_SIZE));
        let updated = update(&paths, beeper["id"].as_str().unwrap(), &payload).unwrap();
        assert!(updated.get("unexpected").is_none());
        assert!(read_dataset(&paths).unwrap()["records"][0]
            .get("unexpected")
            .is_none());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn manual_beeper_mutations_match_electron_string_transforms() {
        let paths = paths();
        let created = add(&paths, &json!({ "deviceNumber": " 1234 ", "assignedTo": " Ana ", "department": " uci ", "role": " medica ", "shift": "mañana", "group": "   " })).unwrap();
        assert_eq!(
            created,
            json!({ "id": created["id"], "deviceNumber": "1234", "assignedTo": "Ana", "department": "UCI", "role": "MEDICA", "shift": "mañana" })
        );
        let updated = update(&paths, created["id"].as_str().unwrap(), &json!({ "deviceNumber": " 4321 ", "assignedTo": " Bea ", "department": " urgencias ", "role": " enfermera ", "shift": "tarde", "group": " Planta 2 " })).unwrap();
        assert_eq!(updated["deviceNumber"], "4321");
        assert_eq!(updated["assignedTo"], "Bea");
        assert_eq!(updated["department"], "URGENCIAS");
        assert_eq!(updated["role"], "ENFERMERA");
        assert_eq!(updated["group"], "Planta 2");
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn string_limits_use_utf16_code_units_like_zod() {
        let paths = paths();
        let accepted = "é".repeat(255);
        let mut payload = record();
        payload["assignedTo"] = json!(format!("  {accepted}  "));
        payload["group"] = json!("é".repeat(255));
        let created = add(&paths, &payload).unwrap();
        assert_eq!(created["assignedTo"], accepted);
        payload["assignedTo"] = json!("é".repeat(256));
        assert!(add(&paths, &payload).is_err());
        payload["assignedTo"] = json!("Ana");
        payload["group"] = json!("é".repeat(256));
        assert!(add(&paths, &payload).is_err());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn team_mutations_drop_unknown_fields_before_persistence() {
        let paths = paths();
        let mut team = json!({ "name": " UCI ", "displayId": " uci ", "unexpected": "x".repeat(super::MAX_FILE_SIZE) });
        let created = super::add_team(&paths, &team).unwrap();
        assert!(created.get("unexpected").is_none());
        assert_eq!(created["name"], "UCI");
        assert_eq!(created["displayId"], "uci");
        team["name"] = json!(" Urgencias ");
        team["displayId"] = json!(" urgencias ");
        let updated = super::update_team(&paths, created["id"].as_str().unwrap(), &team).unwrap();
        assert!(updated.get("unexpected").is_none());
        assert_eq!(updated["name"], "Urgencias");
        assert_eq!(updated["displayId"], "urgencias");
        assert!(read_dataset(&paths).unwrap()["teams"][0]
            .get("unexpected")
            .is_none());
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn oversized_serialized_dataset_preserves_the_previous_file() {
        let paths = paths();
        let beeper = add(&paths, &record()).unwrap();
        let before = fs::read(&paths.beepers_file_path).unwrap();
        let mut oversized = read_dataset(&paths).unwrap();
        let imported = oversized["importedRecords"].as_array_mut().unwrap();
        for index in 0..3_000 {
            imported.push(json!({ "id": format!("ibsc_{index:08x}"), "deviceNumber": index.to_string(), "department": "UCI", "notes": "x".repeat(4_000), "sourceSheet": "Buscas", "sourceRow": index }));
        }
        assert!(super::write_dataset(&paths, &oversized).is_err());
        assert_eq!(fs::read(&paths.beepers_file_path).unwrap(), before);
        assert_eq!(
            read_dataset(&paths).unwrap()["records"][0]["id"],
            beeper["id"]
        );
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn deleting_a_team_removes_its_memberships() {
        let paths = paths();
        let beeper = add(&paths, &record()).unwrap();
        let team = super::add_team(&paths, &json!({ "name": "UCI", "displayId": "uci" })).unwrap();
        set_team_members(
            &paths,
            team["id"].as_str().unwrap(),
            &[beeper["id"].as_str().unwrap().to_owned()],
        )
        .unwrap();
        super::delete_team(&paths, team["id"].as_str().unwrap()).unwrap();
        let backups = fs::read_dir(&paths.backup_directory)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&fs::read(backups[0].path()).unwrap())
                .unwrap()["teams"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(list_teams(&paths).unwrap(), json!([]));
        assert_eq!(list_memberships(&paths).unwrap(), json!([]));
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn invalid_membership_keeps_existing_file() {
        let paths = paths();
        let beeper = add(&paths, &record()).unwrap();
        let team = super::add_team(&paths, &json!({ "name": "UCI", "displayId": "uci" })).unwrap();
        let before = fs::read(&paths.beepers_file_path).unwrap();
        assert!(set_team_members(
            &paths,
            team["id"].as_str().unwrap(),
            &[
                beeper["id"].as_str().unwrap().to_owned(),
                "missing".to_owned()
            ]
        )
        .is_err());
        assert_eq!(fs::read(&paths.beepers_file_path).unwrap(), before);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn member_id_limit_uses_utf16_code_units() {
        let paths = paths();
        let team = super::add_team(&paths, &json!({ "name": "UCI", "displayId": "uci" })).unwrap();
        let valid_length = "é".repeat(255);
        let invalid_length = "é".repeat(256);
        assert_eq!(
            set_team_members(&paths, team["id"].as_str().unwrap(), &[valid_length]).unwrap_err(),
            "No se encontró el busca. Vuelve a la lista y comprueba que sigue ahí."
        );
        assert_eq!(
            set_team_members(&paths, team["id"].as_str().unwrap(), &[invalid_length]).unwrap_err(),
            "Los miembros del equipo no son válidos. Revisa los buscas elegidos e inténtalo de nuevo."
        );
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn imported_update_preserves_legacy_fields() {
        let paths = paths();
        fs::write(&paths.beepers_file_path, serde_json::to_vec(&json!({ "version": "1.0.0", "records": [], "importedRecords": [{ "id": "ibsc_1234abcd", "deviceNumber": "1234", "department": "UCI", "holderType": "Principal", "sourceSheet": "Sheet", "sourceRow": 1 }], "teams": [], "teamMemberships": [] })).unwrap()).unwrap();
        let updated = update_imported(&paths, "ibsc_1234abcd", &json!({ "deviceNumber": " 4321 ", "department": " er ", "assignedTo": " Guardia ", "role": " medica " })).unwrap();
        assert_eq!(updated["sourceSheet"], "Sheet");
        assert_eq!(updated["deviceNumber"], "4321");
        assert_eq!(updated["department"], "ER");
        assert_eq!(updated["holderType"], "Guardia");
        assert_eq!(updated["category"], "MEDICA");
        assert_eq!(
            updated["sourceFingerprint"],
            "ae9d203f0910c9c2c06e8b42ee58148537a1d6838a209679ac27bf4f7bb51b29"
        );
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
    #[test]
    fn imported_update_drops_blank_optional_values() {
        let paths = paths();
        let fingerprint = "a".repeat(64);
        fs::write(&paths.beepers_file_path, serde_json::to_vec(&json!({ "version": "1.0.0", "records": [], "importedRecords": [{ "id": "ibsc_1234abcd", "deviceNumber": "1234", "department": "UCI", "name": "Ana", "category": "MEDICA", "sourceSheet": "Sheet", "sourceRow": 1, "sourceFingerprint": fingerprint }], "teams": [], "teamMemberships": [] })).unwrap()).unwrap();
        let updated = update_imported(&paths, "ibsc_1234abcd", &json!({ "deviceNumber": " 4321 ", "department": " er ", "assignedTo": "   ", "role": "   " })).unwrap();
        assert!(updated.get("name").is_none());
        assert!(updated.get("category").is_none());
        assert_eq!(updated["department"], "ER");
        assert_eq!(updated["sourceFingerprint"], fingerprint);
        fs::remove_dir_all(paths.app_data_root).unwrap();
    }
}
