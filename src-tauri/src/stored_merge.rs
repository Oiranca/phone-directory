//! Merges the contacts already stored that the import would treat as one: same
//! name, service and department (`import_merge::name_service_key`).
//!
//! A preview reads and reports; only the confirmation writes, and only for the
//! contacts file it previewed.

use std::{collections::HashMap, sync::Mutex};

use serde_json::{json, Map, Value};

use crate::{
    audit_log::AuditLog,
    backups,
    data_paths::ManagedPaths,
    import_merge::{fill_missing, kept_differences, merge_record_fields, name_service_key},
    json_import::sha256_hex,
};

const STALE_CONTACTS: &str = "Los contactos han cambiado desde la vista previa. Vuelve a preparar la unión.";
const INVALID_DATASET: &str = "Los contactos guardados no tienen un formato válido.";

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
/// finds its contact. Nothing reads `mergedSourceIds` to match yet.
fn absorb(survivor: &mut Value, discarded: &Value) {
    for field in ["person", "source"] {
        let Some(other) = discarded.get(field).and_then(Value::as_object) else { continue };
        if !survivor.get(field).is_some_and(Value::is_object) {
            survivor[field] = Value::Object(Map::new());
        }
        let keys: Vec<&str> = other.keys().map(String::as_str).collect();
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
            for field in kept_differences(&survivor, &records[index]) {
                if !lost_fields.contains(&field) {
                    lost_fields.push(field);
                }
            }
            survivor = merge_record_fields(&survivor, &records[index], timestamp, editor);
            absorb(&mut survivor, &records[index]);
            discarded[index] = true;
        }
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
        crate::rebuild_metadata(&mut contacts, editor, timestamp)?;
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
    let contacts = crate::contacts_settings::read_configured_contacts(paths).map_err(|error| error.to_string())?;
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
    let contacts = crate::contacts_settings::read_configured_contacts(paths).map_err(|error| error.to_string())?;
    if fingerprint(&contacts)? != expected_fingerprint {
        return Err(STALE_CONTACTS.to_owned());
    }
    let settings = crate::contacts_settings::read_managed_settings(paths).map_err(|error| error.to_string())?;
    let editor = crate::editor_name(&settings);
    let timestamp = crate::contact_timestamp();
    let merged = merge_stored_duplicates(&contacts, editor, &timestamp)?;
    let mut result = counts(&merged);
    if merged.group_count == 0 {
        result["contacts"] = contacts;
        return Ok(Confirmed { result, wrote: false });
    }
    backups::create_backup(paths).map_err(|error| error.to_string())?;
    crate::write_configured_contacts(paths, &merged.contacts)?;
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
    result["contacts"] = crate::contacts_settings::read_configured_contacts(paths).map_err(|error| error.to_string())?;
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
}
