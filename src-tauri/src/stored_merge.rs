//! Merges the contacts already stored that the import would treat as one: same
//! name, service and department (`import_merge::name_service_key`).
//!
//! A preview reads and reports; only the confirmation writes, and only for the
//! contacts file it previewed.

use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
};

use serde_json::{json, Map, Value};

use crate::{
    audit_log::AuditLog,
    backups,
    data_paths::ManagedPaths,
    import_merge::{canonicalise_department, email_key, unify_department, fill_missing, phone_key, social_key, kept_differences, merge_record_fields_labelling, name_service_key},
    spreadsheet_import::normalize_display_name,
    json_import::sha256_hex,
};

const STALE_CONTACTS: &str = "Los contactos han cambiado desde la vista previa. Vuelve a preparar la fusión.";
const READ_FAILED: &str = "No se pudieron leer los contactos guardados. No se ha cambiado nada. Inténtalo de nuevo.";
const BACKUP_FAILED: &str = "No se pudo crear la copia de seguridad. No se ha cambiado nada. Inténtalo de nuevo.";
const WRITE_FAILED: &str = "No se pudieron guardar los contactos. Antes se hizo una copia de seguridad. Inténtalo de nuevo.";
const INVALID_DATASET: &str = "Los contactos guardados no tienen un formato válido. No se ha cambiado nada. Avisa a informática.";

/// Groups of two or more stored records with the same name-service key, as
/// record indexes. The first index of a group is the survivor; groups are in
/// order of their survivors.
fn duplicate_groups(records: &[Value]) -> Vec<Vec<usize>> {
    let mut by_key: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, record) in records.iter().enumerate() {
        if let Some(key) = name_service_key(record) {
            by_key.entry(key).or_default().push(index);
        }
    }
    let mut groups: Vec<Vec<usize>> = by_key.into_values().filter(|group| group.len() > 1).collect();
    groups.sort_by_key(|group| group[0]);
    groups
}

/// A group whose discarded cards held filled values that differ from the
/// survivor's. The survivor keeps its own; the others are lost.
struct LossyGroup {
    survivor_name: String,
    card_count: usize,
    fields: Vec<&'static str>,
}

struct Merged {
    contacts: Value,
    group_count: usize,
    removed_count: usize,
    added_phone_count: usize,
    lossy_groups: Vec<LossyGroup>,
}

fn phone_count(record: &Value) -> usize {
    record.pointer("/contactMethods/phones").and_then(Value::as_array).map_or(0, Vec::len)
}

fn strings_at(record: &Value, field: &str) -> Vec<String> {
    record.get(field).and_then(Value::as_array).map_or_else(Vec::new, |ids| ids.iter().filter_map(Value::as_str).map(str::to_owned).collect())
}

/// What `merge_record_fields` does not carry: the person and source gaps, and
/// the ids the discarded card was known by, so the file that listed it still
/// finds its contact (the import matches through `mergedSourceIds`).
fn absorb(survivor: &mut Value, discarded: &Value) {
    for field in ["person", "source"] {
        let Some(other) = discarded.get(field).and_then(Value::as_object) else { continue };
        if !survivor.get(field).is_some_and(Value::is_object) {
            survivor[field] = Value::Object(Map::new());
        }
        let keys: Vec<&str> = other.keys().map(String::as_str).filter(|key| field != "source" || fills_source_key(survivor, key)).collect();
        fill_missing(&mut survivor[field], &discarded[field], &keys);
    }
    let mut ids = strings_at(survivor, "mergedSourceIds");
    let kept = survivor.get("externalId").and_then(Value::as_str).unwrap_or_default().to_owned();
    let lost = discarded.get("externalId").and_then(Value::as_str).map(str::to_owned).into_iter().chain(strings_at(discarded, "mergedSourceIds"));
    for id in lost {
        if !id.is_empty() && id != kept && !ids.contains(&id) {
            ids.push(id);
        }
    }
    if !ids.is_empty() {
        survivor["mergedSourceIds"] = json!(ids);
    }
}

/// The `source` keys that name the row of a sheet, which differ between any two imported cards.
const SOURCE_ROW_KEYS: [&str; 2] = ["externalId", "sheetRow"];

/// Whether a discarded card's `source` key may fill a gap in the survivor's. The row keys never
/// do: they name a row of the discarded card. The rest (the sheet) only fills a survivor that is
/// not tied to a row yet (by its source or its own external id), so the merged source never
/// pairs a sheet with a row of another one.
fn fills_source_key(survivor: &Value, key: &str) -> bool {
    let tied_to_a_row = survivor.get("externalId").and_then(Value::as_str).is_some_and(|id| !id.is_empty()) || SOURCE_ROW_KEYS.iter().any(|row_key| survivor.pointer(&format!("/source/{row_key}")).is_some());
    !SOURCE_ROW_KEYS.contains(&key) && !tied_to_a_row
}

fn text_of(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).map(normalize_display_name).unwrap_or_default()
}

/// Both texts are filled in and say different things.
fn texts_differ(kept: Option<&Value>, other: Option<&Value>) -> bool {
    let (kept, other) = (text_of(kept), text_of(other));
    !kept.is_empty() && !other.is_empty() && kept != other
}

/// The filled values of the discarded card that the survivor's own values hide,
/// beyond the ones `kept_differences` names: the type and the person and source data.
fn hidden_differences(survivor: &Value, discarded: &Value) -> Vec<&'static str> {
    // The row an import read a card from is not information about the contact.
    let group_differs = |field: &str| {
        discarded.get(field).and_then(Value::as_object).is_some_and(|other| {
            other.iter().filter(|(key, _)| field != "source" || !SOURCE_ROW_KEYS.contains(&key.as_str())).any(|(key, value)| texts_differ(survivor.get(field).and_then(|kept| kept.get(key)), Some(value)))
        })
    };
    let mut named = Vec::new();
    if texts_differ(survivor.get("type"), discarded.get("type")) {
        named.push("type");
    }
    named.extend(["person", "source"].into_iter().filter(|field| group_differs(field)));
    named.extend(lost_entry_details(survivor, discarded));
    named
}

/// The discarded cards' entries that repeat one of the survivor's (same number,
/// address or account) are dropped whole, so what only they say is lost: a phone's
/// label, notes and external numbers, and the label of an email or social account.
fn lost_entry_details(survivor: &Value, discarded: &Value) -> Vec<&'static str> {
    fn repeated<'a>(survivor: &'a Value, discarded: &'a Value, list: &str, key: fn(&Value) -> String) -> Vec<(&'a Value, &'a Value)> {
        let kept = survivor.pointer(list).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        let other = discarded.pointer(list).and_then(Value::as_array).map_or(&[][..], Vec::as_slice);
        other.iter().filter(|entry| !key(entry).is_empty()).filter_map(|entry| kept.iter().find(|stored| key(stored) == key(entry)).map(|stored| (stored, entry))).collect()
    }
    // A text the discarded entry has that the kept one does not say.
    let lost_text = |kept: &Value, other: &Value, field: &str, generic_is_nothing: bool| {
        let text = text_of(other.get(field));
        let says_something = !text.is_empty() && !(generic_is_nothing && is_generic_label(other[field].as_str().unwrap_or_default()));
        says_something && text != text_of(kept.get(field))
    };
    let numbers = |entry: &Value| -> HashSet<String> {
        entry.get("externalNumbers").and_then(Value::as_array).map_or_else(HashSet::new, |list| list.iter().filter_map(|item| item["number"].as_str()).map(crate::normalized_phone).filter(|number| !number.is_empty()).collect())
    };
    let phones = repeated(survivor, discarded, "/contactMethods/phones", phone_key);
    let emails = repeated(survivor, discarded, "/contactMethods/emails", email_key);
    let socials = repeated(survivor, discarded, "/contactMethods/socials", social_key);
    let mut named = Vec::new();
    if phones.iter().any(|(kept, other)| lost_text(kept, other, "label", true)) {
        named.push("phoneLabel");
    }
    if phones.iter().any(|(kept, other)| lost_text(kept, other, "notes", false)) {
        named.push("phoneNotes");
    }
    if phones.iter().any(|(kept, other)| !numbers(other).is_subset(&numbers(kept))) {
        named.push("phoneExternalNumbers");
    }
    if emails.iter().any(|(kept, other)| lost_text(kept, other, "label", false)) {
        named.push("emailLabel");
    }
    if socials.iter().any(|(kept, other)| lost_text(kept, other, "label", false)) {
        named.push("socialLabel");
    }
    named
}

/// A label that says nothing the phone's position does not: blank or "Número N".
fn is_generic_label(label: &str) -> bool {
    let label = label.trim();
    label.is_empty() || label.strip_prefix("Número ").is_some_and(|number| !number.is_empty() && number.chars().all(|digit| digit.is_ascii_digit()))
}

/// Gives the phones a card gained (from `first_added` on) their own ids and, when their label is
/// generic, the number of their position, so a card never holds two phones with
/// the same id or label "Número 1" twice.
fn tidy_phones(record: &mut Value, first_added: usize) {
    let Some(phones) = record.pointer_mut("/contactMethods/phones").and_then(Value::as_array_mut) else { return };
    // A merged card always has exactly one primary phone: when none is left (the only primary
    // one was a repeat of a survivor phone) the first is promoted. The import does not promote.
    if !phones.is_empty() && !phones.iter().any(|phone| phone["isPrimary"] == Value::Bool(true)) {
        phones[0]["isPrimary"] = Value::Bool(true);
    }
    let mut ids: HashSet<String> = HashSet::new();
    for (index, phone) in phones.iter_mut().enumerate() {
        let mut id = phone["id"].as_str().unwrap_or_default().to_owned();
        let mut suffix = 1;
        while id.is_empty() || ids.contains(&id) {
            id = format!("{}_{suffix}", phone["id"].as_str().unwrap_or("ph"));
            suffix += 1;
        }
        ids.insert(id.clone());
        phone["id"] = Value::String(id);
        if index >= first_added && is_generic_label(phone["label"].as_str().unwrap_or_default()) {
            phone["label"] = Value::String(format!("Número {}", index + 1));
        }
    }
}

fn merge_stored_duplicates(current: &Value, editor: &str, timestamp: &str) -> Result<Merged, String> {
    let records = current["records"].as_array().ok_or_else(|| INVALID_DATASET.to_owned())?;
    let groups = duplicate_groups(records);
    let mut merged = Merged { contacts: Value::Null, group_count: groups.len(), removed_count: 0, added_phone_count: 0, lossy_groups: Vec::new() };
    let mut next = records.clone();
    let mut discarded = vec![false; records.len()];
    for group in &groups {
        let mut survivor = records[group[0]].clone();
        let phones_before = phone_count(&survivor);
        let mut lost_fields: Vec<&'static str> = Vec::new();
        for &index in &group[1..] {
            for field in kept_differences(&survivor, &records[index]).into_iter().chain(hidden_differences(&survivor, &records[index])) {
                if !lost_fields.contains(&field) {
                    lost_fields.push(field);
                }
            }
            survivor = merge_record_fields_labelling(&survivor, &records[index], timestamp, editor, false);
            unify_department(&mut survivor, &records[index]);
            absorb(&mut survivor, &records[index]);
            discarded[index] = true;
        }
        // The phones of an active card must not end up on an inactive one.
        if group.iter().any(|&index| records[index]["status"] == "active") {
            survivor["status"] = json!("active");
        }
        canonicalise_department(&mut survivor);
        tidy_phones(&mut survivor, phones_before);
        merged.removed_count += group.len() - 1;
        merged.added_phone_count += phone_count(&survivor).saturating_sub(phones_before);
        if !lost_fields.is_empty() {
            merged.lossy_groups.push(LossyGroup { survivor_name: survivor["displayName"].as_str().unwrap_or_default().to_owned(), card_count: group.len(), fields: lost_fields });
        }
        next[group[0]] = survivor;
    }
    let kept: Vec<Value> = next.into_iter().zip(&discarded).filter(|(_, gone)| !**gone).map(|(record, _)| record).collect();
    let mut contacts = current.clone();
    contacts["records"] = Value::Array(kept);
    if merged.group_count > 0 {
        crate::rebuild_metadata(&mut contacts, editor, timestamp).map_err(|_| INVALID_DATASET.to_owned())?;
    }
    merged.contacts = contacts;
    Ok(merged)
}

fn fingerprint(contacts: &Value) -> Result<String, String> {
    serde_json::to_vec(contacts).map(|bytes| sha256_hex(&bytes)).map_err(|_| INVALID_DATASET.to_owned())
}

fn counts(merged: &Merged) -> Value {
    json!({
        "groupCount": merged.group_count,
        "removedCount": merged.removed_count,
        "addedPhoneCount": merged.added_phone_count,
        "differingGroupCount": merged.lossy_groups.len(),
    })
}

/// What merging would do, without writing anything.
pub fn preview(paths: &ManagedPaths) -> Result<Value, String> {
    let contacts = crate::contacts_settings::read_configured_contacts_without_writing(paths).map_err(|_| READ_FAILED.to_owned())?;
    let merged = merge_stored_duplicates(&contacts, "", "")?;
    let mut result = counts(&merged);
    result["differingGroups"] = merged.lossy_groups.iter().map(|group| json!({ "displayName": group.survivor_name, "cardCount": group.card_count, "fields": group.fields })).collect();
    result["fingerprint"] = Value::String(fingerprint(&contacts)?);
    Ok(result)
}

pub struct Confirmed {
    pub result: Value,
    pub wrote: bool,
}

/// Merges the groups of the contacts the preview described. A file that
/// changed since gets an error and nothing is written; one with nothing to
/// merge is left alone, with no backup.
pub fn confirm(paths: &ManagedPaths, expected_fingerprint: &str, audit_log: &Mutex<AuditLog>) -> Result<Confirmed, String> {
    let contacts = crate::contacts_settings::read_configured_contacts(paths).map_err(|_| READ_FAILED.to_owned())?;
    if fingerprint(&contacts)? != expected_fingerprint {
        return Err(STALE_CONTACTS.to_owned());
    }
    let settings = crate::contacts_settings::read_managed_settings(paths).map_err(|_| READ_FAILED.to_owned())?;
    let editor = crate::editor_name(&settings);
    let timestamp = crate::contact_timestamp();
    let merged = merge_stored_duplicates(&contacts, editor, &timestamp)?;
    let mut result = counts(&merged);
    if merged.group_count == 0 {
        result["contacts"] = contacts;
        return Ok(Confirmed { result, wrote: false });
    }
    backups::create_backup(paths).map_err(|_| BACKUP_FAILED.to_owned())?;
    crate::write_configured_contacts(paths, &merged.contacts).map_err(|_| WRITE_FAILED.to_owned())?;
    if let Ok(mut log) = audit_log.lock() {
        let _ = log.append(paths, json!({
            "timestamp": timestamp, "editor": editor, "action": "bulk-merge",
            "recordsAffected": merged.group_count + merged.removed_count,
            "changes": {
                "groupCount": { "new": merged.group_count },
                "removedCount": { "new": merged.removed_count },
            },
        }));
    }
    result["contacts"] = crate::contacts_settings::read_configured_contacts(paths).map_err(|_| READ_FAILED.to_owned())?;
    Ok(Confirmed { result, wrote: true })
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
    };

    use super::*;
    use crate::{
        contacts_settings::{default_contacts, default_settings, write_contacts, write_settings},
        data_paths::managed_paths,
    };

    static SEQUENCE: AtomicU64 = AtomicU64::new(0);

    struct Workspace {
        directory: PathBuf,
        paths: ManagedPaths,
        audit_log: Mutex<AuditLog>,
    }

    impl Drop for Workspace {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.directory);
        }
    }

    fn card(id: &str, name: &str, service: &str, department: &str, phones: &[&str]) -> Value {
        let phones: Vec<Value> = phones.iter().enumerate().map(|(index, number)| json!({ "id": format!("{id}_p{index}"), "label": format!("Número {}", index + 1), "number": number, "kind": "other", "isPrimary": index == 0, "confidential": false, "noPatientSharing": false })).collect();
        json!({
            "id": id, "type": "service", "displayName": name, "person": {}, "organization": { "service": service, "department": department },
            "contactMethods": { "phones": phones, "emails": [], "socials": [] },
            "beepers": [], "aliases": [], "tags": [], "status": "active",
            "audit": { "createdAt": "2026-01-01T00:00:00.000Z", "updatedAt": "2026-01-01T00:00:00.000Z", "createdBy": "Antes", "updatedBy": "Antes" }
        })
    }

    fn with(mut record: Value, pointer: &str, value: Value) -> Value {
        let (parent, field) = pointer.rsplit_once('/').unwrap();
        let target = if parent.is_empty() { &mut record } else { record.pointer_mut(parent).unwrap() };
        target[field] = value;
        record
    }

    fn workspace(records: Vec<Value>) -> Workspace {
        let directory = std::env::temp_dir().join(format!("hospiagenda-stored-merge-{}-{}", std::process::id(), SEQUENCE.fetch_add(1, Ordering::Relaxed)));
        let paths = managed_paths(&directory.join("app"));
        fs::create_dir_all(&paths.data_directory).unwrap();
        fs::create_dir_all(&paths.backup_directory).unwrap();
        let mut settings = default_settings(&paths);
        settings["editorName"] = "Marta".into();
        write_settings(&paths.settings_file_path, &settings).unwrap();
        let mut contacts = default_contacts();
        contacts["records"] = Value::Array(records);
        contacts["metadata"]["recordCount"] = contacts["records"].as_array().unwrap().len().into();
        write_contacts(&paths.contacts_file_path, &contacts).unwrap();
        Workspace { directory, paths, audit_log: Mutex::new(AuditLog::new()) }
    }

    impl Workspace {
        fn bytes(&self) -> Vec<u8> {
            fs::read(&self.paths.contacts_file_path).unwrap()
        }

        fn records(&self) -> Vec<Value> {
            serde_json::from_slice::<Value>(&self.bytes()).unwrap()["records"].as_array().unwrap().clone()
        }

        fn backups(&self) -> Vec<Vec<u8>> {
            let mut files: Vec<PathBuf> = fs::read_dir(&self.paths.backup_directory).unwrap().map(|entry| entry.unwrap().path()).collect();
            files.sort();
            files.into_iter().map(|path| fs::read(path).unwrap()).collect()
        }

        fn preview(&self) -> Value {
            preview(&self.paths).unwrap()
        }

        fn confirm(&self, fingerprint: &str) -> Result<Confirmed, String> {
            confirm(&self.paths, fingerprint, &self.audit_log)
        }

        fn confirm_previewed(&self) -> Confirmed {
            let fingerprint = self.preview()["fingerprint"].as_str().unwrap().to_owned();
            self.confirm(&fingerprint).unwrap()
        }
    }

    fn numbers(record: &Value) -> Vec<&str> {
        record["contactMethods"]["phones"].as_array().unwrap().iter().map(|phone| phone["number"].as_str().unwrap()).collect()
    }

    #[test]
    fn two_cards_with_the_same_name_service_and_department_become_the_first() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), card("b", "Otra", "Otra", "HJC", &["999"]), card("c", "admision", "URGENCIAS", "hjc", &["222"])]);

        let preview = workspace.preview();
        assert_eq!((preview["groupCount"].clone(), preview["removedCount"].clone(), preview["addedPhoneCount"].clone()), (json!(1), json!(1), json!(1)));
        workspace.confirm_previewed();

        let records = workspace.records();
        assert_eq!(records.iter().map(|record| record["id"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(numbers(&records[0]), ["111", "222"]);
    }

    #[test]
    fn the_survivor_of_a_merge_has_the_canonical_department() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "QUIROFANOS", &["111"]), card("b", "admision", "URGENCIAS", "quirofanos", &["222"])]);

        workspace.preview();
        workspace.confirm_previewed();

        let records = workspace.records();
        assert_eq!((records.len(), records[0]["organization"]["department"].clone()), (1, json!("Quirofanos")));
    }

    #[test]
    fn the_survivor_keeps_the_accents_a_discarded_card_writes_in_its_department() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "QUIROFANOS", &["111"]), card("b", "admision", "URGENCIAS", "quirófanos", &["222"])]);

        workspace.preview();
        workspace.confirm_previewed();

        assert_eq!(workspace.records()[0]["organization"]["department"], json!("Quirófanos"));
    }

    #[test]
    fn three_cards_collapse_into_the_lowest_index_with_every_phone_once() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), card("b", "Admisión", "Urgencias", "HJC", &["222", "111"]), card("c", "Admisión", "Urgencias", "HJC", &["333"])]);

        let preview = workspace.preview();
        assert_eq!((preview["groupCount"].clone(), preview["removedCount"].clone(), preview["addedPhoneCount"].clone()), (json!(1), json!(2), json!(2)));
        workspace.confirm_previewed();

        let records = workspace.records();
        assert_eq!(records.len(), 1);
        assert_eq!(numbers(&records[0]), ["111", "222", "333"]);
    }

    #[test]
    fn the_survivor_keeps_its_primary_phone_and_only_one_phone_is_primary() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), card("b", "Admisión", "Urgencias", "HJC", &["222"])]);
        workspace.confirm_previewed();

        let phones = workspace.records()[0]["contactMethods"]["phones"].clone();
        assert_eq!(phones.as_array().unwrap().iter().map(|phone| phone["isPrimary"].as_bool().unwrap()).collect::<Vec<_>>(), [true, false]);
    }

    #[test]
    fn a_different_department_stays_a_separate_card() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), card("b", "Admisión", "Urgencias", "HJCI", &["222"])]);

        assert_eq!(workspace.preview()["groupCount"], 0);
    }

    #[test]
    fn an_empty_department_matches_only_an_empty_department() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "", &["111"]), card("b", "Admisión", "Urgencias", "HJC", &["222"]), card("c", "Admisión", "Urgencias", "", &["333"])]);
        workspace.confirm_previewed();

        let records = workspace.records();
        assert_eq!(records.iter().map(|record| record["id"].as_str().unwrap()).collect::<Vec<_>>(), ["a", "b"]);
        assert_eq!(numbers(&records[0]), ["111", "333"]);
    }

    #[test]
    fn a_card_without_service_or_phones_or_with_the_placeholder_name_is_never_grouped() {
        let workspace = workspace(vec![
            card("a", "Admisión", "", "HJC", &["111"]), card("b", "Admisión", "", "HJC", &["222"]),
            card("c", "Admisión", "Urgencias", "HJC", &[]), card("d", "Admisión", "Urgencias", "HJC", &[]),
            card("e", "Facultativo/a", "Urgencias", "HJC", &["555"]), card("f", "Facultativo/a", "Urgencias", "HJC", &["666"]),
        ]);

        assert_eq!(workspace.preview()["groupCount"], 0);
    }

    #[test]
    fn differing_filled_fields_are_listed_and_the_survivor_keeps_its_value() {
        let first = with(card("a", "Admisión", "Urgencias", "HJC", &["111"]), "/organization/role", json!("Jefe"));
        let second = with(with(card("b", "Admisión", "Urgencias", "HJC", &["222"]), "/organization/role", json!("Adjunto")), "/organization/schedule", json!("Mañanas"));
        let workspace = workspace(vec![first, second]);

        let preview = workspace.preview();
        assert_eq!(preview["differingGroupCount"], 1);
        assert_eq!(preview["differingGroups"], json!([{ "displayName": "Admisión", "cardCount": 2, "fields": ["role"] }]));
        workspace.confirm_previewed();

        let survivor = &workspace.records()[0];
        assert_eq!((survivor["organization"]["role"].clone(), survivor["organization"]["schedule"].clone()), (json!("Jefe"), json!("Mañanas")));
    }

    #[test]
    fn gaps_aliases_tags_custom_fields_and_beepers_are_carried_over() {
        let first = with(card("a", "Admisión", "Urgencias", "HJC", &["111"]), "/aliases", json!(["Admisión central"]));
        let second = with(with(with(with(card("b", "Admisión", "Urgencias", "HJC", &["222"]), "/aliases", json!(["Admisión central", "Citas"])), "/tags", json!(["cita"])), "/customFields", json!([{ "id": "cf", "key": "Web", "value": "x" }])), "/beepers", json!([{ "id": "bp", "number": "4444", "label": "Guardia" }]));
        let second = with(second, "/notes", json!("Nota"));
        let workspace = workspace(vec![first, second]);
        workspace.confirm_previewed();

        let survivor = &workspace.records()[0];
        assert_eq!(survivor["aliases"], json!(["Admisión central", "Citas"]));
        assert_eq!(survivor["tags"], json!(["cita"]));
        assert_eq!(survivor["customFields"][0]["key"], "Web");
        assert_eq!(survivor["beepers"][0]["number"], "4444");
        assert_eq!(survivor["notes"], "Nota");
    }

    #[test]
    fn the_discarded_external_ids_are_recorded_on_the_survivor() {
        let first = with(card("a", "Admisión", "Urgencias", "HJC", &["111"]), "/externalId", json!("ext-a"));
        let second = with(with(card("b", "Admisión", "Urgencias", "HJC", &["222"]), "/externalId", json!("ext-b")), "/mergedSourceIds", json!(["old-b"]));
        let third = with(card("c", "Admisión", "Urgencias", "HJC", &["333"]), "/externalId", json!("ext-a"));
        let workspace = workspace(vec![first, second, third]);
        workspace.confirm_previewed();

        let survivor = &workspace.records()[0];
        assert_eq!(survivor["externalId"], "ext-a");
        assert_eq!(survivor["mergedSourceIds"], json!(["ext-b", "old-b"]));
    }

    #[test]
    fn a_survivor_without_an_external_id_takes_the_discarded_one() {
        let second = with(card("b", "Admisión", "Urgencias", "HJC", &["222"]), "/externalId", json!("ext-b"));
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), second]);
        workspace.confirm_previewed();

        let survivor = &workspace.records()[0];
        assert_eq!(survivor["externalId"], "ext-b");
        assert!(survivor.get("mergedSourceIds").is_none());
    }

    #[test]
    fn a_stale_fingerprint_writes_nothing() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), card("b", "Admisión", "Urgencias", "HJC", &["222"])]);
        let fingerprint = workspace.preview()["fingerprint"].as_str().unwrap().to_owned();
        let mut contacts: Value = serde_json::from_slice(&workspace.bytes()).unwrap();
        contacts["records"].as_array_mut().unwrap().push(card("z", "Otro", "Otro", "HJC", &["999"]));
        write_contacts(&workspace.paths.contacts_file_path, &contacts).unwrap();
        let before = workspace.bytes();

        let error = workspace.confirm(&fingerprint).err().unwrap();

        assert_eq!(error, STALE_CONTACTS);
        assert_eq!(workspace.bytes(), before);
        assert!(workspace.backups().is_empty());
    }

    #[test]
    fn the_preview_writes_nothing() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), card("b", "Admisión", "Urgencias", "HJC", &["222"])]);
        let before = workspace.bytes();

        workspace.preview();

        assert_eq!(workspace.bytes(), before);
        assert!(workspace.backups().is_empty());
    }

    #[test]
    fn the_backup_holds_the_data_from_before_the_merge() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), card("b", "Admisión", "Urgencias", "HJC", &["222"])]);
        let before = workspace.bytes();

        let confirmed = workspace.confirm_previewed();

        assert!(confirmed.wrote);
        assert_eq!(workspace.backups(), vec![before]);
        assert_ne!(workspace.bytes(), workspace.backups()[0]);
        assert_eq!(confirmed.result["contacts"]["records"].as_array().unwrap().len(), 1);
        assert_eq!(confirmed.result["contacts"]["metadata"]["recordCount"], 1);
    }

    #[test]
    fn a_second_merge_finds_nothing_and_writes_no_backup() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), card("b", "Admisión", "Urgencias", "HJC", &["222"])]);
        let fingerprint = workspace.preview()["fingerprint"].as_str().unwrap().to_owned();
        workspace.confirm(&fingerprint).unwrap();
        let after = workspace.bytes();
        let backups = workspace.backups();

        assert_eq!(workspace.preview()["groupCount"], 0);
        let second = workspace.confirm_previewed();

        assert!(!second.wrote);
        assert_eq!(second.result["groupCount"], 0);
        assert_eq!(workspace.bytes(), after);
        assert_eq!(workspace.backups(), backups);
    }

    #[test]
    fn a_dataset_without_duplicates_is_left_untouched() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"])]);
        let before = workspace.bytes();

        let confirmed = workspace.confirm_previewed();

        assert!(!confirmed.wrote);
        assert_eq!(workspace.bytes(), before);
    }

    #[test]
    fn groups_are_listed_in_the_order_of_their_survivors() {
        let lossy = |id: &str, name: &str, role: &str, phone: &str| with(card(id, name, "Urgencias", "HJC", &[phone]), "/organization/role", json!(role));
        let workspace = workspace(vec![lossy("a", "Alfa", "x", "1"), lossy("b", "Beta", "x", "2"), lossy("c", "Beta", "y", "3"), lossy("d", "Alfa", "y", "4")]);

        let names: Vec<Value> = workspace.preview()["differingGroups"].as_array().unwrap().iter().map(|group| group["displayName"].clone()).collect();

        assert_eq!(names, [json!("Alfa"), json!("Beta")]);
    }

    #[test]
    fn a_confirmed_merge_leaves_exactly_one_audit_entry() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), card("b", "Admisión", "Urgencias", "HJC", &["222"])]);
        workspace.confirm_previewed();

        let entries = workspace.audit_log.lock().unwrap().read_entries(&workspace.paths).unwrap();

        assert_eq!(entries.iter().map(|entry| entry["action"].as_str().unwrap()).collect::<Vec<_>>(), ["bulk-merge"]);
    }

    #[test]
    fn an_active_card_makes_the_merged_card_active() {
        let inactive = with(card("a", "Admisión", "Urgencias", "HJC", &["111"]), "/status", json!("inactive"));
        let workspace = workspace(vec![inactive, card("b", "Admisión", "Urgencias", "HJC", &["222"])]);
        workspace.confirm_previewed();

        assert_eq!(workspace.records()[0]["status"], "active");
    }

    #[test]
    fn a_group_of_inactive_cards_stays_inactive() {
        let inactive = |id: &str, phone: &str| with(card(id, "Admisión", "Urgencias", "HJC", &[phone]), "/status", json!("inactive"));
        let workspace = workspace(vec![inactive("a", "111"), inactive("b", "222")]);
        workspace.confirm_previewed();

        assert_eq!(workspace.records()[0]["status"], "inactive");
    }

    #[test]
    fn an_added_phone_keeps_its_own_label_and_kind() {
        let other = with(with(card("b", "Admisión", "Urgencias", "HJC", &["222"]), "/contactMethods/phones/0/label", json!("Fax")), "/contactMethods/phones/0/kind", json!("fax"));
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), other]);
        workspace.confirm_previewed();

        let phones = workspace.records()[0]["contactMethods"]["phones"].clone();
        assert_eq!((phones[1]["label"].clone(), phones[1]["kind"].clone()), (json!("Fax"), json!("fax")));
    }

    #[test]
    fn an_added_phone_with_a_generic_label_is_numbered_after_the_survivor_phones() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), card("b", "Admisión", "Urgencias", "HJC", &["222"])]);
        workspace.confirm_previewed();

        let phones = workspace.records()[0]["contactMethods"]["phones"].clone();
        assert_eq!((phones[0]["label"].clone(), phones[1]["label"].clone()), (json!("Número 1"), json!("Número 2")));
    }

    #[test]
    fn added_phones_never_share_an_id_with_the_survivor_phones() {
        let same_id = with(card("b", "Admisión", "Urgencias", "HJC", &["222"]), "/contactMethods/phones/0/id", json!("a_p0"));
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), same_id]);
        workspace.confirm_previewed();

        let ids: Vec<Value> = workspace.records()[0]["contactMethods"]["phones"].as_array().unwrap().iter().map(|phone| phone["id"].clone()).collect();
        assert_ne!(ids[0], ids[1]);
    }

    #[test]
    fn a_different_type_is_listed_as_a_lost_field() {
        let other = with(card("b", "Admisión", "Urgencias", "HJC", &["222"]), "/type", json!("department"));
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), other]);

        assert_eq!(workspace.preview()["differingGroups"][0]["fields"], json!(["type"]));
        workspace.confirm_previewed();
        assert_eq!(workspace.records()[0]["type"], "service");
    }

    #[test]
    fn a_different_person_or_source_value_is_listed_as_a_lost_field() {
        let first = with(with(card("a", "Admisión", "Urgencias", "HJC", &["111"]), "/person", json!({ "firstName": "Ana" })), "/source", json!({ "sheetSlug": "uno" }));
        let second = with(with(card("b", "Admisión", "Urgencias", "HJC", &["222"]), "/person", json!({ "firstName": "Eva", "lastName": "Sosa" })), "/source", json!({ "sheetSlug": "dos", "sheetRow": "4" }));
        let workspace = workspace(vec![first, second]);

        assert_eq!(workspace.preview()["differingGroups"][0]["fields"], json!(["person", "source"]));
        workspace.confirm_previewed();
        let survivor = &workspace.records()[0];
        assert_eq!((survivor["person"].clone(), survivor["source"].clone()), (json!({ "firstName": "Ana", "lastName": "Sosa" }), json!({ "sheetSlug": "uno" })));
    }

    #[test]
    fn a_person_value_only_the_discarded_card_has_is_not_a_lost_field() {
        let second = with(card("b", "Admisión", "Urgencias", "HJC", &["222"]), "/person", json!({ "firstName": "Eva" }));
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), second]);

        assert_eq!(workspace.preview()["differingGroupCount"], 0);
    }

    #[test]
    fn importing_the_same_rows_after_the_merge_creates_nothing() {
        let first = with(card("a", "Admisión", "Urgencias", "HJC", &["111"]), "/externalId", json!("ext-a"));
        let second = with(card("b", "Admisión", "Urgencias", "HJC", &["222"]), "/externalId", json!("ext-b"));
        let workspace = workspace(vec![first.clone(), second.clone()]);
        workspace.confirm_previewed();

        let stored: Value = serde_json::from_slice(&workspace.bytes()).unwrap();
        let outcome = crate::import_merge::merge_imported_records(&stored, &[first, second], "Marta", "2026-03-01T10:00:00.000Z", &HashMap::new()).unwrap();

        assert_eq!(outcome.created_count, 0);
    }

    #[test]
    fn the_merged_card_keeps_one_primary_phone_when_only_the_repeated_phone_was_primary() {
        let survivor = with(card("a", "Admisión", "Urgencias", "HJC", &["111"]), "/contactMethods/phones/0/isPrimary", json!(false));
        let workspace = workspace(vec![survivor, card("b", "Admisión", "Urgencias", "HJC", &["111", "222"])]);
        workspace.confirm_previewed();

        let primaries: Vec<bool> = workspace.records()[0]["contactMethods"]["phones"].as_array().unwrap().iter().map(|phone| phone["isPrimary"].as_bool().unwrap()).collect();
        assert_eq!(primaries, [true, false]);
    }

    #[test]
    fn cards_read_from_different_sheet_rows_do_not_differ_in_their_source() {
        let from = |id: &str, row: &str, phone: &str| with(card(id, "Admisión", "Urgencias", "HJC", &[phone]), "/source", json!({ "externalId": format!("hoja-{row}"), "sheetSlug": "hoja", "sheetRow": row }));
        let workspace = workspace(vec![from("a", "3", "111"), from("b", "9", "222")]);

        assert_eq!(workspace.preview()["differingGroupCount"], 0);
    }

    fn merged_source(sources: [Value; 2]) -> Value {
        let [first, second] = sources;
        let workspace = workspace(vec![with(card("a", "Admisión", "Urgencias", "HJC", &["111"]), "/source", first), with(card("b", "Admisión", "Urgencias", "HJC", &["222"]), "/source", second)]);
        workspace.confirm_previewed();
        workspace.records()[0]["source"].clone()
    }

    #[test]
    fn a_survivor_tied_to_a_row_does_not_gain_the_sheet_of_another_one() {
        let source = merged_source([json!({ "externalId": "uno-3", "sheetRow": "3" }), json!({ "externalId": "dos-8", "sheetSlug": "dos", "sheetRow": "8" })]);

        assert_eq!(source, json!({ "externalId": "uno-3", "sheetRow": "3" }));
    }

    #[test]
    fn a_survivor_known_by_an_external_id_does_not_gain_the_sheet_of_another_one() {
        let first = with(card("a", "Admisión", "Urgencias", "HJC", &["111"]), "/externalId", json!("uno-3"));
        let second = with(card("b", "Admisión", "Urgencias", "HJC", &["222"]), "/source", json!({ "externalId": "dos-8", "sheetSlug": "dos", "sheetRow": "8" }));
        let workspace = workspace(vec![first, second]);
        workspace.confirm_previewed();

        assert_eq!(workspace.records()[0]["source"], json!({}));
    }

    #[test]
    fn a_survivor_never_gains_the_row_of_a_discarded_card() {
        let source = merged_source([json!({ "externalId": "uno-", "sheetSlug": "uno" }), json!({ "externalId": "dos-8", "sheetSlug": "dos", "sheetRow": "8" })]);

        assert_eq!(source, json!({ "externalId": "uno-", "sheetSlug": "uno" }));
    }

    #[test]
    fn a_survivor_without_a_row_still_gains_the_sheet_it_lacks() {
        let source = merged_source([json!({}), json!({ "externalId": "dos-8", "sheetSlug": "dos", "sheetRow": "8" })]);

        assert_eq!(source, json!({ "sheetSlug": "dos" }));
    }

    #[test]
    fn cards_read_from_different_sheets_differ_in_their_source() {
        let from = |id: &str, sheet: &str, phone: &str| with(card(id, "Admisión", "Urgencias", "HJC", &[phone]), "/source", json!({ "externalId": format!("{sheet}-3"), "sheetSlug": sheet, "sheetRow": "3" }));
        let workspace = workspace(vec![from("a", "uno", "111"), from("b", "dos", "222")]);

        assert_eq!(workspace.preview()["differingGroups"][0]["fields"], json!(["source"]));
    }

    #[test]
    fn the_spanish_messages_the_renderer_lets_through_are_pinned() {
        assert_eq!(
            [STALE_CONTACTS, INVALID_DATASET, READ_FAILED, BACKUP_FAILED, WRITE_FAILED],
            [
                "Los contactos han cambiado desde la vista previa. Vuelve a preparar la fusión.",
                "Los contactos guardados no tienen un formato válido. No se ha cambiado nada. Avisa a informática.",
                "No se pudieron leer los contactos guardados. No se ha cambiado nada. Inténtalo de nuevo.",
                "No se pudo crear la copia de seguridad. No se ha cambiado nada. Inténtalo de nuevo.",
                "No se pudieron guardar los contactos. Antes se hizo una copia de seguridad. Inténtalo de nuevo.",
            ]
        );
        assert_eq!(
            [crate::NAME_MERGE_PATHS, crate::NAME_MERGE_BUSY],
            ["No se pudo acceder a los datos de la aplicación. No se ha cambiado nada. Inténtalo de nuevo.", "Otra operación está guardando contactos. Inténtalo de nuevo."]
        );
    }

    #[test]
    fn what_only_a_repeated_phone_says_is_listed_as_lost() {
        let other = with(with(with(card("b", "Admisión", "Urgencias", "HJC", &["111"]), "/contactMethods/phones/0/label", json!("Citas")), "/contactMethods/phones/0/notes", json!("Solo mañanas")), "/contactMethods/phones/0/externalNumbers", json!([{ "number": "928000003" }]));
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), other]);

        assert_eq!(workspace.preview()["differingGroups"][0]["fields"], json!(["phoneLabel", "phoneNotes", "phoneExternalNumbers"]));
    }

    #[test]
    fn a_repeated_phone_with_a_generic_label_or_nothing_extra_loses_nothing() {
        let same = with(with(card("b", "Admisión", "Urgencias", "HJC", &["111"]), "/contactMethods/phones/0/label", json!("Número 3")), "/contactMethods/phones/0/externalNumbers", json!([]));
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), same]);

        assert_eq!(workspace.preview()["differingGroupCount"], 0);
    }

    #[test]
    fn the_label_of_a_repeated_email_or_social_account_is_listed_as_lost() {
        let account = |id: &str, email_label: &str, social_label: &str| {
            let record = with(card(id, "Admisión", "Urgencias", "HJC", &["1"]), "/contactMethods/emails", json!([{ "id": "e", "label": email_label, "address": "a@b.es", "isPrimary": false }]));
            with(record, "/contactMethods/socials", json!([{ "id": "s", "label": social_label, "platform": "web", "handle": "h", "isPrimary": false }]))
        };
        let workspace = workspace(vec![account("a", "Principal", "Oficial"), account("b", "Secundario", "Antigua")]);

        assert_eq!(workspace.preview()["differingGroups"][0]["fields"], json!(["emailLabel", "socialLabel"]));
    }

    #[test]
    fn a_row_with_the_name_and_phones_of_a_merged_card_joins_it_only_when_the_service_matches() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), card("b", "Admisión", "Urgencias", "HJC", &["222"])]);
        workspace.confirm_previewed();
        let stored: Value = serde_json::from_slice(&workspace.bytes()).unwrap();
        let created = |row: Value| crate::import_merge::merge_imported_records(&stored, &[row], "Marta", "2026-03-01T10:00:00.000Z", &HashMap::new()).unwrap().created_count;

        let same_service = card("file", "Admisión", "Urgencias", "HJC", &["222"]);
        let other_service = card("file", "Admisión", "Citas", "HJC", &["222"]);

        assert_eq!((created(same_service), created(other_service)), (0, 1));
    }

    #[test]
    fn a_blank_external_number_of_a_repeated_phone_is_not_a_lost_field() {
        let other = with(card("b", "Admisión", "Urgencias", "HJC", &["111"]), "/contactMethods/phones/0/externalNumbers", json!([{ "number": "" }]));
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"]), other]);

        assert_eq!(workspace.preview()["differingGroupCount"], 0);
    }

    #[test]
    fn previewing_leaves_stale_settings_untouched() {
        let workspace = workspace(vec![card("a", "Admisión", "Urgencias", "HJC", &["111"])]);
        let before = crate::contacts_settings::stale_settings::make_stale(&workspace.paths);

        workspace.preview();

        before.assert_untouched(&workspace.paths);
    }
}
