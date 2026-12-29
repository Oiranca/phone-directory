//! Matches imported contact records against the stored ones, reports the
//! matches that need a decision, and merges the import under those decisions.
//!
//! Independent of the file format: it only sees validated records.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};
use unicode_normalization::UnicodeNormalization;

use crate::{
    import_rows::js_trim,
    json_import::{dedupe_phones, strip_legacy_phone_flags},
    normalized_phone,
    spreadsheet_import::{canonical_department, normalize_display_name, GENERIC_AGENDA_DISPLAY_NAME},
};

pub(crate) const INVALID_POLICIES: &str = "Las políticas de conflicto no tienen un formato válido.";
const STALE_POLICIES: &str = "Hay políticas de conflicto para filas que ya no tienen conflicto. Vuelve a preparar la importación.";
/// One selection per conflicting row at most, and an import has at most this many rows.
const MAX_POLICY_SELECTIONS: usize = 5000;

/// What an import does with a conflict the user has not decided: fill the
/// stored record's gaps and keep everything it already says. The preview, the
/// counts and the confirmation all fall back to it, so they cannot disagree.
pub(crate) const DEFAULT_POLICY: MergePolicy = MergePolicy::MergeFields;

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(crate) enum MergePolicy {
    Overwrite,
    Skip,
    MergeFields,
}

impl MergePolicy {
    fn parse(value: &str) -> Option<Self> {
        match value {
            "overwrite" => Some(Self::Overwrite),
            "skip" => Some(Self::Skip),
            "merge-fields" => Some(Self::MergeFields),
            _ => None,
        }
    }

    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Overwrite => "overwrite",
            Self::Skip => "skip",
            Self::MergeFields => "merge-fields",
        }
    }
}

/// A policy chosen for the imported record at `record_index`.
pub(crate) type PolicySelection = (i64, MergePolicy);

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ConflictType {
    ExternalId,
    Phone,
    Email,
    NameService,
}

impl ConflictType {
    fn as_str(self) -> &'static str {
        match self {
            Self::ExternalId => "external-id-match",
            Self::Phone => "phone-match",
            Self::Email => "email-match",
            Self::NameService => "name-service-match",
        }
    }

    fn reason_key(self) -> &'static str {
        match self {
            Self::ExternalId => "conflict_reason.external_id",
            Self::Phone => "conflict_reason.phone_match",
            Self::Email => "conflict_reason.email_match",
            Self::NameService => "conflict_reason.name_service",
        }
    }

    /// A key built from phones, or from phones and emails, counts as a phone match.
    fn of_stable_key(stable_key: &str) -> Self {
        if stable_key.starts_with(NAME_SERVICE_KEY_PREFIX) {
            Self::NameService
        } else if stable_key.contains("emails:") && !stable_key.contains("phones:") { Self::Email } else { Self::Phone }
    }
}

pub(crate) struct MergeOutcome {
    pub contacts: Value,
    pub created_count: usize,
    pub updated_count: usize,
    pub unchanged_count: usize,
    pub policy_counts: Map<String, Value>,
    /// Per row: the stored card it reached and whether it updated one (the preview's twin, for tests).
    #[cfg(test)]
    pub trace: Vec<(Option<usize>, bool)>,
    /// The rows whose only update was a department rewrite: the preview lists no conflict for them.
    #[cfg(test)]
    pub department_only: Vec<usize>,
}

fn string_at<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value.pointer(pointer).and_then(Value::as_str).unwrap_or_default()
}

fn list_at<'a>(value: &'a Value, pointer: &str) -> &'a [Value] {
    value.pointer(pointer).and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn lowered(value: &str) -> String {
    js_trim(value).to_lowercase()
}

fn external_id(record: &Value) -> Option<&str> {
    record["externalId"].as_str().filter(|id| !id.is_empty())
}

/// `None` for a value JavaScript's `??` would replace: absent or null.
fn present(value: Option<&Value>) -> Option<&Value> {
    value.filter(|value| !value.is_null())
}

/// Starts the key built from name, service and department, and nothing else:
/// the other keys start with a record type or with `name:`. It is how
/// `ConflictType::of_stable_key` tells that key apart.
const NAME_SERVICE_KEY_PREFIX: &str = "name-service:";

/// The keys under which a record is considered the same contact as another:
/// its type, placement and phones or emails, or its name (compared without
/// case, accents or extra spaces) and phones, or its name, service and department.
///
/// The name key leaves out the type, the department and the placement: those
/// change between imports of the same sheet, and the same name with the same
/// set of phones is the same contact.
pub(crate) fn stable_merge_keys(record: &Value) -> Vec<String> {
    let mut phones: Vec<String> = list_at(record, "/contactMethods/phones").iter().map(|phone| normalized_phone(string_at(phone, "/number"))).filter(|number| !number.is_empty()).collect();
    phones.sort();
    phones.dedup();
    let mut emails: Vec<String> = list_at(record, "/contactMethods/emails").iter().map(|email| lowered(string_at(email, "/address"))).filter(|address| !address.is_empty()).collect();
    emails.sort();
    let record_type = lowered(string_at(record, "/type"));
    let display_name = normalize_display_name(string_at(record, "/displayName"));
    let base = [record_type.clone(), lowered(&canonical_department(string_at(record, "/organization/department"))), lowered(string_at(record, "/organization/service")), lowered(string_at(record, "/location/text"))].join("|");

    let mut keys = Vec::new();
    if !phones.is_empty() {
        keys.push(format!("{base}|phones:{}", phones.join(",")));
    }
    if !emails.is_empty() {
        keys.push(format!("{base}|emails:{}", emails.join(",")));
    }
    // A placeholder name shared by unrelated contacts is never an identity.
    if !display_name.is_empty() && display_name != GENERIC_AGENDA_DISPLAY_NAME && !phones.is_empty() {
        let by_name = format!("name:{display_name}|phones:{}", phones.join(","));
        if !keys.contains(&by_name) {
            keys.push(by_name);
        }
    }
    // Last, so a phone or email match always wins.
    keys.extend(name_service_key(record));
    keys
}

/// The key under which the same name, service and department identify one
/// contact whatever its phones: a file may list a service's numbers on several
/// rows, or leave out its placement. The department is part of the identity, as
/// in the spreadsheet importer, so one role in two department books stays two
/// contacts; an empty department is a value of its own (empty matches empty,
/// never a filled one). `None` when the record has no name, only the generic
/// placeholder name, no service or no phones.
pub(crate) fn name_service_key(record: &Value) -> Option<String> {
    let display_name = normalize_display_name(string_at(record, "/displayName"));
    let service = normalize_display_name(string_at(record, "/organization/service"));
    let has_phones = list_at(record, "/contactMethods/phones").iter().any(|phone| !normalized_phone(string_at(phone, "/number")).is_empty());
    if display_name.is_empty() || display_name == GENERIC_AGENDA_DISPLAY_NAME || service.is_empty() || !has_phones {
        return None;
    }
    let department = normalize_display_name(string_at(record, "/organization/department"));
    Some(format!("{NAME_SERVICE_KEY_PREFIX}{display_name}|service:{service}|department:{department}"))
}

/// The first record index for each external id and stable key.
#[derive(Default)]
struct MatchIndexes {
    by_external_id: HashMap<String, usize>,
    /// The ids of the cards merged into a stored one; an external id of its own wins over them.
    by_merged_source_id: HashMap<String, usize>,
    by_stable_key: HashMap<String, usize>,
}

impl MatchIndexes {
    fn of(records: &[Value]) -> Self {
        let mut indexes = Self::default();
        for (index, record) in records.iter().enumerate() {
            indexes.add(record, index);
        }
        indexes
    }

    fn add(&mut self, record: &Value, index: usize) {
        if let Some(id) = external_id(record) {
            self.by_external_id.entry(id.to_owned()).or_insert(index);
        }
        for id in list_at(record, "/mergedSourceIds").iter().filter_map(Value::as_str).filter(|id| !id.is_empty()) {
            self.by_merged_source_id.entry(id.to_owned()).or_insert(index);
        }
        for key in stable_merge_keys(record) {
            self.by_stable_key.entry(key).or_insert(index);
        }
    }

    fn find(&self, record: &Value) -> Option<usize> {
        external_id(record)
            .and_then(|id| self.by_external_id.get(id).or_else(|| self.by_merged_source_id.get(id)))
            .or_else(|| stable_merge_keys(record).iter().find_map(|key| self.by_stable_key.get(key)))
            .copied()
    }
}

/// Trims strings and drops empty ones, so an empty cell and a missing field compare equal.
fn canonical(value: &Value) -> Option<Value> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(js_trim(text)).filter(|text| !text.is_empty()).map(|text| Value::String(text.to_owned())),
        Value::Array(items) => Some(Value::Array(items.iter().map(|item| canonical(item).unwrap_or(Value::Null)).collect())),
        Value::Object(fields) => Some(Value::Object(fields.iter().filter_map(|(key, value)| canonical(value).map(|value| (key.clone(), value))).collect())),
        other => Some(other.clone()),
    }
}

/// Serializes with sorted object keys, so two equal values give equal text.
fn canonical_text(value: &Value) -> String {
    match value {
        Value::Array(items) => format!("[{}]", items.iter().map(canonical_text).collect::<Vec<_>>().join(",")),
        Value::Object(fields) => {
            let mut entries: Vec<(&String, &Value)> = fields.iter().collect();
            entries.sort_by_key(|(key, _)| *key);
            format!("{{{}}}", entries.iter().map(|(key, value)| format!("{}:{}", Value::String((*key).clone()), canonical_text(value))).collect::<Vec<_>>().join(","))
        }
        scalar => scalar.to_string(),
    }
}

/// The phones of a record as they are compared: the legacy flags of old data do not count.
fn phones_without_legacy_flags(record: &Value) -> Vec<Value> {
    list_at(record, "/contactMethods/phones")
        .iter()
        .cloned()
        .map(|mut phone| {
            strip_legacy_phone_flags(&mut phone);
            phone
        })
        .collect()
}

/// Entries compared as a set: list order and each entry's own `id` do not count.
fn canonical_entries(entries: &[Value]) -> String {
    let mut texts: Vec<String> = entries
        .iter()
        .map(|entry| {
            let mut entry = entry.clone();
            if let Some(fields) = entry.as_object_mut() {
                fields.remove("id");
            }
            canonical_text(&canonical(&entry).unwrap_or(Value::Null))
        })
        .collect();
    texts.sort();
    texts.join("\n")
}

fn canonical_strings(values: &[Value]) -> Value {
    let mut texts: Vec<&str> = values.iter().filter_map(Value::as_str).map(js_trim).filter(|text| !text.is_empty()).collect();
    texts.sort_unstable();
    json!(texts)
}

/// What a record says, without its id, audit trail and import provenance.
/// Beepers and custom fields are kept apart because callers compare them separately.
struct Comparable {
    content: String,
    custom_fields: String,
    beepers: String,
}

impl Comparable {
    fn of(record: &Value) -> Self {
        let mut content = json!({
            "type": record["type"],
            "status": record["status"],
            "contactMethods": {
                "phones": canonical_entries(&phones_without_legacy_flags(record)),
                "emails": canonical_entries(list_at(record, "/contactMethods/emails")),
                "socials": canonical_entries(list_at(record, "/contactMethods/socials")),
            },
            "aliases": canonical_strings(list_at(record, "/aliases")),
            "tags": canonical_strings(list_at(record, "/tags")),
        });
        for field in ["externalId", "displayName", "person", "organization", "location", "notes"] {
            if let Some(value) = record.get(field).and_then(canonical) {
                content[field] = value;
            }
        }
        Self {
            content: canonical_text(&content),
            custom_fields: canonical_entries(list_at(record, "/customFields")),
            beepers: canonical_entries(list_at(record, "/beepers")),
        }
    }
}

/// True when merging `imported` into `existing` under the default policy would
/// change nothing a user sees. The comparison is made on the merge result, not
/// on the imported record: merging keeps the stored external id, type, name and
/// notes, so a row that differs from the stored record only in those is not a
/// conflict, and importing the same file again finds nothing to decide.
fn merge_changes_nothing(existing: &Value, imported: &Value) -> bool {
    same_content(existing, &merge_record_fields(existing, imported, "", ""))
}

/// The text of a value as it is compared: without case, accents or extra spaces.
fn compared_text(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(normalize_display_name).filter(|text| !text.is_empty())
}

/// Both texts are filled in and say different things.
fn texts_differ(stored: Option<&Value>, imported: Option<&Value>) -> bool {
    matches!((compared_text(stored), compared_text(imported)), (Some(stored), Some(imported)) if stored != imported)
}

const ORGANIZATION_FIELDS: [&str; 6] = ["department", "service", "area", "specialty", "role", "schedule"];
const LOCATION_FIELDS: [&str; 7] = ["center", "building", "floor", "room", "text", "sector", "section"];

/// The values the file gives that differ from a stored one merging keeps, named
/// as the renderer labels them: the name and notes, the placement fields, the
/// location, the value of a custom field with the same key, and the kind of a
/// phone the record already holds.
///
/// Never named: an empty value or one equal after normalisation (they say
/// nothing), the generic placeholder name and the kind "other" (the importers
/// fill those in when the sheet has nothing), and the external id and type
/// (not what a user reads; merging keeps the stored ones).
pub(crate) fn kept_differences(existing: &Value, imported: &Value) -> Vec<&'static str> {
    let differs_at = |pointer: &str| texts_differ(existing.pointer(pointer), imported.pointer(pointer));
    let mut named = Vec::new();
    if compared_text(imported.get("displayName")).is_some_and(|name| name != GENERIC_AGENDA_DISPLAY_NAME) && differs_at("/displayName") {
        named.push("displayName");
    }
    if differs_at("/notes") {
        named.push("notes");
    }
    named.extend(ORGANIZATION_FIELDS.into_iter().filter(|field| differs_at(&format!("/organization/{field}"))));
    named.extend(LOCATION_FIELDS.into_iter().filter(|field| differs_at(&format!("/location/{field}"))).map(|field| if field == "text" { "locationText" } else { field }));
    let custom_differs = list_at(imported, "/customFields").iter().any(|field| {
        let key = lowered(string_at(field, "/key"));
        list_at(existing, "/customFields").iter().any(|stored| lowered(string_at(stored, "/key")) == key && texts_differ(stored.get("value"), field.get("value")))
    });
    if custom_differs {
        named.push("customFields");
    }
    let kind_differs = list_at(imported, "/contactMethods/phones").iter().any(|phone| {
        let key = phone_key(phone);
        !key.is_empty()
            && compared_text(phone.get("kind")).is_some_and(|kind| kind != "other")
            && list_at(existing, "/contactMethods/phones").iter().filter(|stored| phone_key(stored) == key).any(|stored| texts_differ(stored.get("kind"), phone.get("kind")))
    });
    if kind_differs {
        named.push("phoneKind");
    }
    named
}

/// True when importing `imported` over `existing` would change nothing a user
/// sees. Beepers never count: a pager code can coincide with an unrelated extension.
fn same_content(existing: &Value, imported: &Value) -> bool {
    let (existing, imported) = (Comparable::of(existing), Comparable::of(imported));
    existing.content == imported.content && existing.custom_fields == imported.custom_fields
}

fn differs_only_in_custom_fields(existing: &Value, imported: &Value) -> bool {
    let (existing, imported) = (Comparable::of(existing), Comparable::of(imported));
    existing.content == imported.content && existing.custom_fields != imported.custom_fields
}

fn same_beepers(existing: &Value, imported: &Value) -> bool {
    Comparable::of(existing).beepers == Comparable::of(imported).beepers
}

fn picked(source: &Value, fields: &[&str]) -> Value {
    Value::Object(fields.iter().filter_map(|field| present(source.get(*field)).map(|value| ((*field).to_owned(), value.clone()))).collect())
}

fn location_summary(record: &Value) -> Option<String> {
    let location = &record["location"];
    let part = |field: &str, prefix: &str| location[field].as_str().filter(|value| !value.is_empty()).map(|value| format!("{prefix}{value}"));
    let mut parts: Vec<String> = [part("building", ""), part("floor", "Planta "), part("room", "Hab ")].into_iter().flatten().collect();
    if parts.is_empty() {
        parts.extend(part("text", ""));
    }
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// The fields of a record the conflict screen shows side by side.
fn conflict_summary(record: &Value) -> Value {
    let entries = |pointer: &str, fields: &[&str]| -> Value { list_at(record, pointer).iter().map(|entry| picked(entry, fields)).collect() };
    let mut summary = json!({
        "id": record["id"],
        "displayName": record["displayName"],
        "phones": entries("/contactMethods/phones", &["number", "label", "kind"]),
        "emails": entries("/contactMethods/emails", &["address", "label"]),
        "socials": entries("/contactMethods/socials", &["platform", "handle", "url", "label"]),
        "beepers": entries("/beepers", &["number", "label"]),
    });
    for field in ["department", "service", "specialty"] {
        if let Some(value) = present(record["organization"].get(field)) {
            summary[field] = value.clone();
        }
    }
    if let Some(location) = location_summary(record) {
        summary["locationSummary"] = Value::String(location);
    }
    summary
}

/// The phone or email both records share, as written in the imported record.
fn shared_contact_value(conflict_type: ConflictType, imported: &Value, existing: &Value) -> Option<String> {
    let (pointer, field, normalize): (&str, &str, fn(&str) -> String) = match conflict_type {
        ConflictType::Phone => ("/contactMethods/phones", "/number", normalized_phone),
        ConflictType::Email => ("/contactMethods/emails", "/address", lowered),
        ConflictType::ExternalId | ConflictType::NameService => return None,
    };
    let existing_values: HashSet<String> = list_at(existing, pointer).iter().map(|entry| normalize(string_at(entry, field))).filter(|value| !value.is_empty()).collect();
    list_at(imported, pointer).iter().map(|entry| string_at(entry, field)).find(|value| existing_values.contains(&normalize(value))).map(str::to_owned)
}

/// The stored record an external id or stable key leads to.
#[derive(Clone, Copy)]
struct StoredMatch {
    record_index: usize,
    conflict_type: ConflictType,
}

/// The reason of a row that shares an external id with an earlier row of the same file: the
/// renderer cannot say the contact already exists in the agenda for it.
const IN_FILE_EXTERNAL_ID_REASON: &str = "conflict_reason.external_id_in_file";

/// What an imported row collided with, for the conflict entry.
struct ConflictOrigin {
    /// The matching record's index among the stored records, or the index of
    /// the first imported row of the card the rows joined.
    index: usize,
    /// `"existing"` for a stored record, `"import"` for rows of the same file.
    source: &'static str,
    conflict_type: ConflictType,
    /// The i18n key the renderer labels the conflict with.
    reason_key: &'static str,
}

fn conflict_entry(import_index: usize, imported: &Value, existing: &Value, origin: &ConflictOrigin, kept: Vec<&'static str>) -> Value {
    json!({
        "recordIndex": import_index,
        "importedRecord": conflict_summary(imported),
        "matchingRecord": conflict_summary(existing),
        "matchingRecordIndex": origin.index,
        "matchingRecordSource": origin.source,
        "conflictType": origin.conflict_type.as_str(),
        "conflictReasonKey": origin.reason_key,
        "selectedPolicy": DEFAULT_POLICY.as_str(),
        "differingFields": kept,
        "customFieldsOnlyDiff": differs_only_in_custom_fields(existing, imported),
    })
}

/// How a row joined the card of the file at `slot`: by external id when it is known,
/// as `MatchIndexes::find` decides before any key, then by name and service when that
/// key reaches the card, otherwise by the first phone or email key that does.
fn in_file_join_type(file_cards: &MatchIndexes, stable_keys: &[String], record: &Value, slot: usize) -> ConflictType {
    let by_id = external_id(record).is_some_and(|id| file_cards.by_external_id.contains_key(id) || file_cards.by_merged_source_id.contains_key(id));
    if by_id {
        return ConflictType::ExternalId;
    }
    let reaches = |key: &&String| file_cards.by_stable_key.get(*key) == Some(&slot);
    let by_name_and_service = stable_keys.last().filter(|key| key.starts_with(NAME_SERVICE_KEY_PREFIX)).filter(reaches).is_some();
    if by_name_and_service {
        return ConflictType::NameService;
    }
    // The row joined the card, so a key reaches it; a phone match is the total fallback.
    stable_keys.iter().find(reaches).map_or(ConflictType::Phone, |key| ConflictType::of_stable_key(key))
}

/// Lists the imported records that match a stored record and differ from it.
///
/// A row that joins an earlier row of the same file (by external id, phone,
/// email, or name, service and department) is a conflict only when it gives a
/// differing value the joined card keeps; a join with nothing to lose is not.
/// The rows that match no stored record are indexed as the merge indexes the
/// cards it creates (a joined row adds the keys of the merged card, not its
/// own), so a later row reaches the same card here as in the merge. What every row indexes is the card it reached or
/// made as the default merge leaves it (the stored values win), never its own
/// keys: `None` for a card of the file, the stored record otherwise.
pub(crate) fn detect_conflicts(stored: &[Value], imported: &[Value]) -> Vec<Value> {
    detect_conflicts_reaching(stored, imported).0
}

/// The conflicts, and for each row the stored card it reaches (`None`: a new
/// card, in the file or not).
fn detect_conflicts_reaching(stored: &[Value], imported: &[Value]) -> (Vec<Value>, Vec<Option<usize>>) {
    let mut reaching = Vec::with_capacity(imported.len());
    let stored_indexes = MatchIndexes::of(stored);
    // The ids of merged cards are looked up after the stored external ids, as `MatchIndexes::find` does.
    let mut by_external_id: HashMap<String, Option<StoredMatch>> = HashMap::new();
    for (id, record_index) in stored_indexes.by_external_id.into_iter().chain(stored_indexes.by_merged_source_id) {
        by_external_id.entry(id).or_insert(Some(StoredMatch { record_index, conflict_type: ConflictType::ExternalId }));
    }
    let mut by_stable_key: HashMap<String, Option<StoredMatch>> = stored_indexes
        .by_stable_key
        .into_iter()
        .map(|(key, record_index)| {
            let conflict_type = ConflictType::of_stable_key(&key);
            (key, Some(StoredMatch { record_index, conflict_type }))
        })
        .collect();

    // The cards the rows that match no stored record make: the index of each
    // card's first row and the card the rows joined to it make by default.
    let mut file_cards = MatchIndexes::default();
    let mut file_card_rows: Vec<(usize, Value)> = Vec::new();
    let mut conflicts = Vec::new();
    // The stored cards as the default merge leaves them after the rows that joined them.
    let mut working: Vec<Value> = stored.to_vec();
    for (import_index, record) in imported.iter().enumerate() {
        let stable_keys = stable_merge_keys(record);
        // One lookup, as `MatchIndexes::find`: the first id or key that is known decides, and a
        // card of the file (`None`) stops the search as much as a stored one.
        let matched = match external_id(record).and_then(|id| by_external_id.get(id).copied()) {
            Some(hit) => hit.map(|found| (found, ConflictType::ExternalId)),
            None => stable_keys.iter().find_map(|key| by_stable_key.get(key).copied()).and_then(|hit| hit.map(|found| (found, found.conflict_type))),
        };
        reaching.push(matched.map(|(found, _)| found.record_index));

        let mut in_file_card: Option<Value> = None;
        if let Some((found, matched_by)) = matched {
            let existing = &stored[found.record_index];
            let kept = kept_differences(existing, record);
            // As the merge decides: against the card an earlier row changed, or as stored.
            let changes_nothing = merge_changes_nothing(&working[found.record_index], record) || merge_changes_nothing(existing, record);
            if !changes_nothing || !kept.is_empty() {
                let origin = ConflictOrigin { index: found.record_index, source: "existing", conflict_type: found.conflict_type, reason_key: matched_by.reason_key() };
                let mut conflict = conflict_entry(import_index, record, existing, &origin, kept);
                if let Some(value) = shared_contact_value(matched_by, record, existing) {
                    conflict["matchingFieldValue"] = Value::String(value);
                }
                conflicts.push(conflict);
            }
        } else {
            match file_cards.find(record) {
                Some(slot) => {
                    let (first_index, joined) = &file_card_rows[slot];
                    // A row that joins an earlier row of the file by external id,
                    // name and service, phones or emails loses the fields that differ from
                    // it, so they are named here and the second import, which
                    // meets the stored card, says the same.
                    let kept = kept_differences(joined, record);
                    if !kept.is_empty() {
                        let joined_by = in_file_join_type(&file_cards, &stable_keys, record, slot);
                        let reason_key = if joined_by == ConflictType::ExternalId { IN_FILE_EXTERNAL_ID_REASON } else { joined_by.reason_key() };
                        let origin = ConflictOrigin { index: *first_index, source: "import", conflict_type: joined_by, reason_key };
                        conflicts.push(conflict_entry(import_index, record, joined, &origin, kept));
                    }
                    let mut merged = merge_record_fields(joined, record, "", "");
                    unify_department(&mut merged, record);
                    file_cards.add(&merged, slot);
                    file_card_rows[slot].1 = merged.clone();
                    in_file_card = Some(merged);
                }
                None => {
                    file_cards.add(record, file_card_rows.len());
                    file_card_rows.push((import_index, record.clone()));
                }
            }
        }

        let reached = matched.map(|(found, _)| found);
        // What the merge indexes: the card a row joined, with the stored values winning, not the
        // row itself. A policy other than the default (Overwrite, Skip) is not simulated.
        let indexed = match matched {
            Some((found, _)) => {
                let mut merged = merge_record_fields(&working[found.record_index], record, "", "");
                unify_department(&mut merged, record);
                working[found.record_index] = merged.clone();
                merged
            }
            None => in_file_card.unwrap_or_else(|| record.clone()),
        };
        if let Some(id) = external_id(&indexed) {
            by_external_id.entry(id.to_owned()).or_insert(reached);
        }
        for key in stable_merge_keys(&indexed) {
            let conflict_type = ConflictType::of_stable_key(&key);
            by_stable_key.entry(key).or_insert(reached.map(|found| StoredMatch { conflict_type, ..found }));
        }
    }
    (conflicts, reaching)
}

/// Checks the shape of the selections the renderer sent.
pub(crate) fn parse_policy_selections(selections: &[Value]) -> Result<Vec<PolicySelection>, String> {
    if selections.len() > MAX_POLICY_SELECTIONS {
        return Err(INVALID_POLICIES.to_owned());
    }
    selections
        .iter()
        .map(|selection| Some((selection["recordIndex"].as_i64()?, MergePolicy::parse(selection["policy"].as_str()?)?)))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| INVALID_POLICIES.to_owned())
}

/// The policy of every conflict: the selection when there is one, the default
/// otherwise. A selection for a row that is not a conflict is refused.
pub(crate) fn resolve_policies(conflicts: &[Value], selections: &[PolicySelection]) -> Result<HashMap<usize, MergePolicy>, String> {
    let conflict_indexes: HashSet<usize> = conflicts.iter().filter_map(|conflict| conflict["recordIndex"].as_u64()).map(|index| index as usize).collect();
    let mut policies: HashMap<usize, MergePolicy> = conflict_indexes.iter().map(|index| (*index, DEFAULT_POLICY)).collect();
    for (record_index, policy) in selections {
        let record_index = usize::try_from(*record_index).ok().filter(|index| conflict_indexes.contains(index)).ok_or_else(|| STALE_POLICIES.to_owned())?;
        policies.insert(record_index, *policy);
    }
    Ok(policies)
}

fn touch(record: &mut Value, timestamp: &str, editor: &str) {
    record["audit"]["updatedAt"] = Value::String(timestamp.to_owned());
    record["audit"]["updatedBy"] = Value::String(editor.to_owned());
}

/// Keeps only the first entry marked primary, without ever promoting one.
fn keep_first_primary(entries: &mut [Value]) {
    for entry in entries.iter_mut().filter(|entry| entry["isPrimary"] == Value::Bool(true)).skip(1) {
        entry["isPrimary"] = Value::Bool(false);
    }
}

pub(crate) fn phone_key(phone: &Value) -> String {
    let number = normalized_phone(string_at(phone, "/number"));
    if number.is_empty() { number } else { format!("{number}|{}", normalized_phone(string_at(phone, "/extension"))) }
}

/// A pager is keyed on its digits when its code is plain numeric text ("22-22"
/// equals "2222"), and on the trimmed lowercase text when it has letters or no
/// digits ("A12" differs from "B12", "S/N" is kept). Only a blank code has an
/// empty key, and blank codes are never added. A stored pager annotated with
/// letters ("1111 (noche)") therefore has a text key and does not match the
/// file's plain "1111": that one is added once, then stays stable.
fn beeper_key(beeper: &Value) -> String {
    let text = lowered(string_at(beeper, "/number"));
    let digits = normalized_phone(&text);
    if digits.is_empty() || text.chars().any(char::is_alphabetic) { text } else { digits }
}

pub(crate) fn email_key(email: &Value) -> String {
    lowered(string_at(email, "/address"))
}

pub(crate) fn social_key(social: &Value) -> String {
    format!("{}|{}|{}", string_at(social, "/platform"), lowered(string_at(social, "/handle")), lowered(string_at(social, "/url")))
}

/// The stored entries followed by the imported ones the stored list lacks.
/// With `once_per_key` an entry repeated inside the file is added once; the
/// contact methods keep every row, as `keep_first_primary` settles their flags.
fn with_missing_entries(stored: &[Value], imported: &[Value], key: fn(&Value) -> String, once_per_key: bool) -> Vec<Value> {
    let mut known: HashSet<String> = stored.iter().map(key).collect();
    let missing: Vec<&Value> = imported.iter().filter(|entry| {
        let key = key(entry);
        !key.is_empty() && !known.contains(&key) && (!once_per_key || known.insert(key))
    }).collect();
    stored.iter().chain(missing).cloned().collect()
}

/// The stored fields followed by the imported ones whose key is not taken yet.
fn merged_custom_fields(stored: &[Value], imported: &[Value]) -> Vec<Value> {
    let key = |field: &Value| lowered(string_at(field, "/key"));
    let mut keys: HashSet<String> = stored.iter().map(key).collect();
    let mut merged = stored.to_vec();
    for field in imported {
        if keys.insert(key(field)) {
            merged.push(field.clone());
        }
    }
    merged
}

fn union_of_strings(stored: &[Value], imported: &[Value]) -> Value {
    let mut union: Vec<&Value> = Vec::new();
    for value in stored.iter().chain(imported) {
        if !union.contains(&value) {
            union.push(value);
        }
    }
    json!(union)
}

/// A value that says something: not absent, null or blank text.
fn filled(value: Option<&Value>) -> Option<&Value> {
    present(value).filter(|value| value.as_str().is_none_or(|text| !js_trim(text).is_empty()))
}

pub(crate) fn fill_missing(target: &mut Value, source: &Value, fields: &[&str]) {
    for field in fields {
        if filled(target.get(*field)).is_none() {
            if let Some(value) = filled(source.get(*field)) {
                target[*field] = value.clone();
            }
        }
    }
}

const DEPARTMENT_FIELD: &str = "/organization/department";

fn department_text(record: &Value) -> Option<&str> {
    record.pointer(DEPARTMENT_FIELD).and_then(Value::as_str).filter(|text| !js_trim(text).is_empty())
}

/// Writes the department of the record in its canonical writing.
pub(crate) fn canonicalise_department(record: &mut Value) {
    let Some(canonical) = department_text(record).map(canonical_department) else { return };
    if department_text(record) != Some(canonical.as_str()) {
        record["organization"]["department"] = Value::String(canonical);
    }
}

fn non_ascii_count(text: &str) -> usize {
    text.chars().filter(|c| !c.is_ascii()).count()
}

/// The writing a stored department takes when the imported one names the same
/// department (they differ only in case, accents or spaces), or `None` when the
/// stored writing stays. The rewrite is monotonic: a stored department that is
/// already canonical changes only to gain accents, so alternating writings of
/// one department never flip it back and forth. An imported writing with more
/// accents replaces the stored one, except a shouted one over a stored one that
/// is not: that gives only its accents, so a stored acronym is not lost.
fn unified_department(stored: &str, imported: &str) -> Option<String> {
    if normalize_display_name(stored) != normalize_display_name(imported) {
        return None;
    }
    let is_shouted = |text: &str| !text.chars().any(|c| c.is_lowercase() && !matches!(c, 'ª' | 'º'));
    let source = if non_ascii_count(imported) <= non_ascii_count(stored) {
        stored.to_owned()
    } else if is_shouted(imported) && !is_shouted(stored) {
        with_accents_of(stored, imported)
    } else {
        imported.to_owned()
    };
    Some(canonical_department(&source)).filter(|canonical| canonical != stored)
}

/// The stored words with the accents the imported words have, in the case of the stored ones.
/// A word that cannot be matched letter by letter stays as stored.
fn with_accents_of(stored: &str, imported: &str) -> String {
    let (stored_words, imported_words): (Vec<&str>, Vec<&str>) = (stored.split_whitespace().collect(), imported.split_whitespace().collect());
    if stored_words.len() != imported_words.len() {
        return stored.to_owned();
    }
    let word = |kept: &str, incoming: &str| -> String {
        let (kept_letters, incoming_letters): (Vec<char>, Vec<char>) = (kept.nfc().collect(), incoming.nfc().collect());
        if non_ascii_count(incoming) <= non_ascii_count(kept) || kept_letters.len() != incoming_letters.len() {
            return kept.to_owned();
        }
        kept_letters.iter().zip(&incoming_letters).map(|(kept, incoming)| if kept.is_uppercase() { incoming.to_uppercase().to_string() } else { incoming.to_lowercase().to_string() }).collect()
    };
    stored_words.iter().zip(&imported_words).map(|(kept, incoming)| word(kept, incoming)).collect::<Vec<_>>().join(" ")
}

/// Writes the unified department into the stored record. True when it changed.
pub(crate) fn unify_department(stored: &mut Value, imported: &Value) -> bool {
    let (Some(kept), Some(incoming)) = (department_text(stored), department_text(imported)) else { return false };
    let Some(unified) = unified_department(kept, incoming) else { return false };
    stored["organization"]["department"] = Value::String(unified);
    true
}

/// Fills the gaps of the stored record from the imported one. Stored values
/// win, and so do the stored beepers: the file only adds the ones missing.
pub(crate) fn merge_record_fields(current: &Value, imported: &Value, timestamp: &str, editor: &str) -> Value {
    merge_record_fields_labelling(current, imported, timestamp, editor, true)
}

/// `merge_record_fields`, where `renumber_added_phones` says whether the phones
/// the file adds are labelled "Número N" (an import) or keep the label they have
/// (cards already stored).
pub(crate) fn merge_record_fields_labelling(current: &Value, imported: &Value, timestamp: &str, editor: &str, renumber_added_phones: bool) -> Value {
    let imported_phones = dedupe_phones(list_at(imported, "/contactMethods/phones").to_vec());
    let phones = dedupe_phones(list_at(current, "/contactMethods/phones").to_vec());
    let stored_phone_count = phones.len();
    let mut phones = with_missing_entries(&phones, &imported_phones, phone_key, false);
    if renumber_added_phones {
        for (index, phone) in phones.iter_mut().enumerate().skip(stored_phone_count) {
            phone["label"] = Value::String(format!("Número {}", index + 1));
        }
    }
    let mut emails = with_missing_entries(list_at(current, "/contactMethods/emails"), list_at(imported, "/contactMethods/emails"), email_key, false);
    let mut socials = with_missing_entries(list_at(current, "/contactMethods/socials"), list_at(imported, "/contactMethods/socials"), social_key, false);
    for entries in [&mut phones, &mut emails, &mut socials] {
        keep_first_primary(entries);
    }

    let mut merged = current.clone();
    fill_missing(&mut merged, imported, &["externalId", "notes"]);
    fill_missing(&mut merged["organization"], &imported["organization"], &ORGANIZATION_FIELDS);
    if present(imported.get("location")).is_some() {
        if present(merged.get("location")).is_none() {
            merged["location"] = json!({});
        }
        fill_missing(&mut merged["location"], &imported["location"], &LOCATION_FIELDS);
    }
    merged["contactMethods"] = json!({ "phones": phones, "emails": emails, "socials": socials });
    merged["aliases"] = union_of_strings(list_at(current, "/aliases"), list_at(imported, "/aliases"));
    merged["tags"] = union_of_strings(list_at(current, "/tags"), list_at(imported, "/tags"));
    let custom_fields = merged_custom_fields(list_at(current, "/customFields"), list_at(imported, "/customFields"));
    if !custom_fields.is_empty() {
        merged["customFields"] = Value::Array(custom_fields);
    }
    if !list_at(imported, "/beepers").is_empty() {
        merged["beepers"] = json!(with_missing_entries(list_at(current, "/beepers"), list_at(imported, "/beepers"), beeper_key, true));
    }
    touch(&mut merged, timestamp, editor);
    merged
}

/// The imported record under the stored record's id and audit trail. An import
/// without beepers means the source has no beeper column, not that they were removed.
fn overwritten_record(current: &Value, imported: &Value, timestamp: &str, editor: &str) -> Value {
    let mut record = imported.clone();
    canonicalise_department(&mut record);
    record["id"] = current["id"].clone();
    record["audit"] = current["audit"].clone();
    if list_at(imported, "/beepers").is_empty() {
        record["beepers"] = current["beepers"].clone();
    }
    // The ids the card was known by stay known, so a later file still finds it.
    let mut known: Vec<Value> = list_at(current, "/mergedSourceIds").to_vec();
    for id in list_at(imported, "/mergedSourceIds").iter().cloned().chain(current.get("externalId").cloned()) {
        if !id.as_str().is_none_or(str::is_empty) && !known.contains(&id) {
            known.push(id);
        }
    }
    // The row's own id is the card's external id now, not a former one.
    known.retain(|id| imported.get("externalId") != Some(id));
    if known.is_empty() {
        if let Some(fields) = record.as_object_mut() {
            fields.remove("mergedSourceIds");
        }
    } else {
        record["mergedSourceIds"] = Value::Array(known);
    }
    touch(&mut record, timestamp, editor);
    record
}

/// Applies the imported records to the stored dataset in file order and
/// returns the dataset that would be written, with what changed.
///
/// `policies` holds the decision for each conflicting imported record. A
/// matched record without a policy is applied only if it differs.
pub(crate) fn merge_imported_records(
    current: &Value,
    imported: &[Value],
    editor: &str,
    timestamp: &str,
    policies: &HashMap<usize, MergePolicy>,
) -> Result<MergeOutcome, String> {
    let stored = current["records"].as_array().ok_or_else(|| "contacts dataset is invalid".to_owned())?;
    let mut records = stored.clone();
    let mut indexes = MatchIndexes::of(&records);
    let mut outcome = MergeOutcome {
        contacts: Value::Null,
        created_count: 0,
        updated_count: 0,
        unchanged_count: 0,
        policy_counts: Map::new(),
        #[cfg(test)]
        trace: Vec::new(),
        #[cfg(test)]
        department_only: Vec::new(),
    };
    #[cfg(test)]
    let mut pending: Option<(Option<usize>, usize)> = None;

    for (import_index, record) in imported.iter().enumerate() {
        #[cfg(test)]
        if let Some((reached, before)) = pending.take() {
            outcome.trace.push((reached, outcome.updated_count > before));
        }
        let found = indexes.find(record);
        #[cfg(test)]
        {
            pending = Some((found.filter(|index| *index < stored.len()), outcome.updated_count));
        }
        let Some(match_index) = found else {
            let mut created = record.clone();
            canonicalise_department(&mut created);
            created["id"] = Value::String(crate::record_id(&records)?);
            created["audit"] = json!({ "createdAt": timestamp, "updatedAt": timestamp, "createdBy": editor, "updatedBy": editor });
            indexes.add(&created, records.len());
            records.push(created);
            outcome.created_count += 1;
            continue;
        };

        let selected = policies.get(&import_index).copied();
        // An earlier row may already have changed this record, so a row equal
        // to what was stored before the import is as much a no-op as one equal
        // to the record as it stands now.
        let changes_nothing = merge_changes_nothing(&records[match_index], record) || stored.get(match_index).is_some_and(|original| merge_changes_nothing(original, record));
        if selected.is_none() && changes_nothing {
            let beepers = with_missing_entries(list_at(&records[match_index], "/beepers"), list_at(record, "/beepers"), beeper_key, true);
            let department_unified = unify_department(&mut records[match_index], record);
            let beepers_added = beepers.len() > list_at(&records[match_index], "/beepers").len();
            if beepers_added || department_unified {
                #[cfg(test)]
                if !beepers_added {
                    outcome.department_only.push(import_index);
                }
                if beepers_added {
                    records[match_index]["beepers"] = Value::Array(beepers);
                }
                if department_unified {
                    // The keys of the stored card changed with its department, as the preview indexes them.
                    indexes.add(&records[match_index], match_index);
                }
                touch(&mut records[match_index], timestamp, editor);
                outcome.updated_count += 1;
            } else {
                outcome.unchanged_count += 1;
            }
            continue;
        }

        let policy = selected.unwrap_or(DEFAULT_POLICY);
        let applied = outcome.policy_counts.get(policy.as_str()).and_then(Value::as_u64).unwrap_or(0);
        outcome.policy_counts.insert(policy.as_str().to_owned(), Value::from(applied + 1));
        let next = match policy {
            MergePolicy::Skip => continue,
            MergePolicy::Overwrite => overwritten_record(&records[match_index], record, timestamp, editor),
            MergePolicy::MergeFields => {
                let mut merged = merge_record_fields(&records[match_index], record, timestamp, editor);
                let nothing_else_changed = same_content(&records[match_index], &merged) && same_beepers(&records[match_index], &merged);
                if !unify_department(&mut merged, record) && nothing_else_changed {
                    continue;
                }
                #[cfg(test)]
                if nothing_else_changed {
                    outcome.department_only.push(import_index);
                }
                merged
            }
        };
        indexes.add(&next, match_index);
        records[match_index] = next;
        outcome.updated_count += 1;
    }

    #[cfg(test)]
    if let Some((reached, before)) = pending.take() {
        outcome.trace.push((reached, outcome.updated_count > before));
    }
    let mut contacts = current.clone();
    contacts["records"] = Value::Array(records);
    crate::rebuild_metadata(&mut contacts, editor, timestamp)?;
    outcome.contacts = contacts;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: &str = "2026-03-01T10:00:00.000Z";
    const BEFORE: &str = "2026-01-01T00:00:00.000Z";

    fn record(id: &str, name: &str, phone: &str) -> Value {
        json!({
            "id": id, "type": "person", "displayName": name, "person": {}, "organization": { "department": "UCI" },
            "contactMethods": {
                "phones": [{ "id": "ph_1", "label": "Número 1", "number": phone, "kind": "internal", "isPrimary": false, "confidential": false, "noPatientSharing": false }],
                "emails": [], "socials": []
            },
            "beepers": [], "aliases": [], "tags": [], "status": "active",
            "audit": { "createdAt": BEFORE, "updatedAt": BEFORE, "createdBy": "Antes", "updatedBy": "Antes" }
        })
    }

    fn with(mut record: Value, pointer: &str, value: Value) -> Value {
        let (parent, field) = pointer.rsplit_once('/').unwrap();
        let target = if parent.is_empty() { &mut record } else { record.pointer_mut(parent).unwrap() };
        target[field] = value;
        record
    }

    fn dataset(records: Vec<Value>) -> Value {
        json!({ "version": "1.0.0", "exportedAt": BEFORE, "metadata": { "recordCount": records.len(), "editorName": "Antes", "typeCounts": {}, "areaCounts": {} }, "records": records })
    }

    fn merge(stored: Vec<Value>, imported: &[Value], policies: &[(usize, MergePolicy)]) -> MergeOutcome {
        merge_imported_records(&dataset(stored), imported, "Marta", NOW, &policies.iter().copied().collect()).unwrap()
    }

    fn counts(outcome: &MergeOutcome) -> (usize, usize, usize) {
        (outcome.created_count, outcome.updated_count, outcome.unchanged_count)
    }

    #[test]
    fn stable_keys_ignore_phone_formatting_case_and_order() {
        let left = with(record("a", "Ana Pérez", "922 000-001"), "/contactMethods/emails", json!([{ "id": "e", "address": " Ana@Hospital.local ", "isPrimary": false }]));
        let right = with(record("b", "ANA PÉREZ", "(922)000001"), "/contactMethods/emails", json!([{ "id": "x", "address": "ana@hospital.local", "isPrimary": false }]));

        assert_eq!(stable_merge_keys(&left), stable_merge_keys(&right));
        assert_eq!(stable_merge_keys(&left), vec!["person|uci|||phones:922000001", "person|uci|||emails:ana@hospital.local", "name:ana perez|phones:922000001"]);
    }

    #[test]
    fn the_name_key_keeps_a_leading_word_and_ignores_case_accents_and_spacing() {
        let name_key = |name: &str| stable_merge_keys(&record("a", name, "111")).pop().unwrap();

        assert_eq!(name_key("  A Coruña   Salud "), "name:a coruna salud|phones:111");
        assert_eq!(name_key("A. Coruña"), "name:a. coruna|phones:111");
        assert_eq!(name_key("ANTICOAGULACIÓN"), name_key("Anticoagulacio\u{301}n"));
    }

    #[test]
    fn the_generic_placeholder_name_has_no_name_key() {
        let keys = stable_merge_keys(&record("a", "Facultativo/a", "111"));

        assert!(keys.iter().all(|key| !key.starts_with("name:")));
        assert_eq!(keys.len(), 1);
    }

    #[test]
    fn two_placeholder_rows_with_the_same_phones_are_not_merged_by_name() {
        let stored = agenda_record("cnt_old", "agenda-1-x", "Facultativo/a", "other", Some("UCI"), &["111"]);
        let incoming = agenda_record("cnt_csv_0001", "agenda-9-y", "FACULTATIVO/A", "other", Some("Urgencias"), &["111"]);

        assert_eq!(merge(vec![stored], &[incoming], &[]).created_count, 1);
    }

    #[test]
    fn a_record_without_phones_or_emails_has_no_stable_key() {
        assert!(stable_merge_keys(&with(record("a", "Ana", "1"), "/contactMethods/phones", json!([]))).is_empty());
    }

    #[test]
    fn a_row_with_the_id_of_a_merged_card_finds_the_surviving_card_even_when_renamed() {
        let survivor = with(with(record("cnt_a", "Admisión", "111"), "/externalId", json!("ext-a")), "/mergedSourceIds", json!(["ext-b"]));
        let renamed = with(record("file-b", "Admisión central", "999"), "/externalId", json!("ext-b"));

        let outcome = merge(vec![survivor], &[renamed], &[]);

        assert_eq!(counts(&outcome).0, 0);
        assert_eq!(outcome.contacts["records"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn the_external_id_of_a_stored_card_wins_over_a_merged_source_id() {
        let listing = with(record("cnt_a", "Admisión", "111"), "/mergedSourceIds", json!(["ext-x"]));
        let owner = with(record("cnt_b", "Urgencias", "222"), "/externalId", json!("ext-x"));
        let row = with(record("file", "Otro nombre", "333"), "/externalId", json!("ext-x"));

        let outcome = merge(vec![listing, owner], &[row], &[]);

        let phones = |index: usize| outcome.contacts["records"][index]["contactMethods"]["phones"].as_array().unwrap().len();
        assert_eq!((phones(0), phones(1)), (1, 2));
    }

    #[test]
    fn an_empty_merged_source_id_list_changes_no_matching() {
        let stored = with(record("cnt_a", "Admisión", "111"), "/mergedSourceIds", json!([]));
        let row = with(record("file", "Otro nombre", "333"), "/externalId", json!("ext-x"));

        assert_eq!(counts(&merge(vec![stored], &[row], &[])).0, 1);
    }

    #[test]
    fn the_preview_reports_a_conflict_for_a_row_the_merge_reaches_through_a_merged_source_id() {
        let survivor = with(with(record("cnt_a", "Admisión", "111"), "/externalId", json!("ext-a")), "/mergedSourceIds", json!(["ext-b"]));
        let renamed = with(record("file-b", "Admisión central", "999"), "/externalId", json!("ext-b"));

        let conflicts = detect_conflicts(std::slice::from_ref(&survivor), std::slice::from_ref(&renamed));
        let outcome = merge(vec![survivor], &[renamed], &[]);

        assert_eq!((conflicts.len(), counts(&outcome).1), (1, 1));
    }

    #[test]
    fn overwrite_keeps_the_merged_source_ids_and_records_the_replaced_external_id() {
        let stored = with(with(record("cnt_a", "Admisión", "111"), "/externalId", json!("ext-a")), "/mergedSourceIds", json!(["ext-b"]));
        let row = with(with(record("file", "Admisión central", "111"), "/externalId", json!("ext-c")), "/mergedSourceIds", json!(["ext-d", "ext-b"]));

        let outcome = merge(vec![stored], &[row.clone()], &[(0, MergePolicy::Overwrite)]);

        let saved = &outcome.contacts["records"][0];
        assert_eq!((saved["externalId"].clone(), saved["mergedSourceIds"].clone()), (json!("ext-c"), json!(["ext-b", "ext-d", "ext-a"])));
        let again = merge_imported_records(&outcome.contacts, &[row, with(record("file-a", "Admisión", "111"), "/externalId", json!("ext-a"))], "Marta", NOW, &HashMap::new()).unwrap();
        assert_eq!(again.created_count, 0);
    }

    #[test]
    fn the_preview_names_the_card_whose_external_id_matches_before_one_listing_it_as_merged() {
        let listing = with(record("cnt_a", "Admisión", "111"), "/mergedSourceIds", json!(["ext-x"]));
        let owner = with(record("cnt_b", "Urgencias", "222"), "/externalId", json!("ext-x"));
        let row = with(record("file", "Otro nombre", "333"), "/externalId", json!("ext-x"));

        let conflicts = detect_conflicts(&[listing, owner], &[row]);

        assert_eq!(conflicts.iter().map(|conflict| conflict["matchingRecordIndex"].clone()).collect::<Vec<_>>(), [json!(1)]);
    }

    #[test]
    fn overwriting_through_the_same_external_id_adds_no_merged_source_id() {
        let stored = with(record("cnt_a", "Admisión", "111"), "/externalId", json!("ext-a"));
        let row = with(record("file", "Admisión central", "222"), "/externalId", json!("ext-a"));

        let outcome = merge(vec![stored], &[row], &[(0, MergePolicy::Overwrite)]);

        assert!(outcome.contacts["records"][0].get("mergedSourceIds").is_none());
    }

    #[test]
    fn overwriting_through_a_merged_source_id_swaps_it_with_the_replaced_external_id() {
        let stored = with(with(record("cnt_a", "Admisión", "111"), "/externalId", json!("ext-a")), "/mergedSourceIds", json!(["ext-b"]));
        let row = with(record("file", "Admisión central", "222"), "/externalId", json!("ext-b"));

        let outcome = merge(vec![stored], &[row], &[(0, MergePolicy::Overwrite)]);

        let saved = &outcome.contacts["records"][0];
        assert_eq!((saved["externalId"].clone(), saved["mergedSourceIds"].clone()), (json!("ext-b"), json!(["ext-a"])));
    }

    #[test]
    fn overwriting_leaves_no_merged_source_ids_field_when_none_remain() {
        for row_ids in [json!(["ext-a"]), json!([])] {
            let stored = with(record("cnt_a", "Admisión", "111"), "/externalId", json!("ext-a"));
            let row = with(with(record("file", "Admisión central", "222"), "/externalId", json!("ext-a")), "/mergedSourceIds", row_ids);

            let outcome = merge(vec![stored], &[row], &[(0, MergePolicy::Overwrite)]);

            assert!(outcome.contacts["records"][0].get("mergedSourceIds").is_none());
        }
    }

    #[test]
    fn a_later_row_reaches_the_stored_card_through_the_keys_the_merge_indexes_not_the_ones_of_the_row_that_joined_it() {
        let named = |id: &str, name: &str, service: &str, phone: &str| with(with(record(id, name, phone), "/organization/service", json!(service)), "/type", json!("service"));
        let stored = with(named("cnt_s", "Alfa", "SECRETARÍA", "111"), "/externalId", json!("ext-cnt_s"));
        let row_one = with(named("file-1", "Beta", "ADMISIÓN", "333"), "/externalId", json!("ext-cnt_s"));
        let row_two = with(named("file-2", "Beta", "ADMISIÓN", "222"), "/externalId", json!("other"));

        let preview: Vec<Value> = detect_conflicts(std::slice::from_ref(&stored), &[row_one.clone(), row_two.clone()]).iter().map(|conflict| conflict["recordIndex"].clone()).collect();
        let outcome = merge(vec![stored], &[row_one, row_two], &[]);

        assert_eq!((outcome.created_count, preview), (1, vec![json!(0)]));
    }

    fn service_card(id: &str, service: &str, phones: &[&str]) -> Value {
        let entries: Vec<Value> = phones.iter().enumerate().map(|(index, number)| json!({ "id": format!("{id}_{index}"), "label": format!("Número {}", index + 1), "number": number, "kind": "other", "isPrimary": false })).collect();
        with(with(record(id, "Admisión", "0"), "/organization/service", json!(service)), "/contactMethods/phones", json!(entries))
    }

    /// The conflicts the preview lists and the contacts the merge creates must agree on which rows join a stored card.
    fn preview_and_merge(stored: Vec<Value>, rows: Vec<Value>) -> (Vec<Value>, usize) {
        let preview = detect_conflicts(&stored, &rows).iter().map(|conflict| conflict["recordIndex"].clone()).collect();
        (preview, merge(stored, &rows, &[]).created_count)
    }

    #[test]
    fn a_row_of_another_service_does_not_reach_the_stored_card_through_the_keys_of_a_row_that_joined_it() {
        let stored = service_card("cnt_s", "URG", &["1", "2"]);
        let (preview, created) = preview_and_merge(vec![stored], vec![service_card("f1", "URG", &["1"]), service_card("f2", "CITAS", &["1"])]);

        assert_eq!((preview.contains(&json!(1)), created), (false, 1));
    }

    #[test]
    fn the_phones_several_rows_add_to_a_stored_card_are_all_reachable_by_a_later_row() {
        let stored = service_card("cnt_s", "URG", &["1"]);
        let rows = vec![service_card("f1", "URG", &["2"]), service_card("f2", "URG", &["3"]), service_card("f3", "CITAS", &["1", "2", "3"])];

        let (preview, created) = preview_and_merge(vec![stored], rows);

        assert_eq!((preview.contains(&json!(2)), created), (true, 0));
    }

    #[test]
    fn a_row_that_creates_a_file_card_stops_the_search_before_a_later_key_reaches_a_stored_card() {
        let stored = service_card("cnt_s", "SY", &["9"]);
        let rows = vec![service_card("f0", "", &["1"]), service_card("f1", "SY", &["1"])];

        let (preview, created) = preview_and_merge(vec![stored], rows);

        assert_eq!((preview.contains(&json!(1)), created), (false, 1));
    }

    #[test]
    fn a_row_that_joins_a_file_card_leaves_the_keys_of_the_merged_card_not_its_own() {
        let card = |id: &str, service: &str, department: &str, phone: &str, external_id: Option<&str>| {
            let card = with(service_card(id, service, &[phone]), "/organization/department", json!(department));
            external_id.map_or(card.clone(), |external_id| with(card, "/externalId", json!(external_id)))
        };
        let stored = card("cnt_s", "SY", "UCI", "1", None);
        // The first row creates a card, the second joins it by id (the card keeps service SY and no
        // department), and the third reaches the stored card by name, service and department, not the file card.
        let rows = vec![card("f1", "SY", "", "2", Some("e2")), card("f2", "SZ", "UCI", "3", Some("e2")), card("f3", "SY", "UCI", "3", None)];

        let (preview, created) = preview_and_merge(vec![stored], rows);

        assert_eq!((preview.contains(&json!(2)), created), (true, 1));
    }

    /// Small deterministic generator, so the parity test needs no dependency and always runs the same cases.
    struct Lcg(u64);

    impl Lcg {
        fn below(&mut self, bound: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((self.0 >> 33) as usize) % bound
        }
    }

    fn random_card(random: &mut Lcg, id: &str) -> Value {
        let service = ["", "SY", "SZ"][random.below(3)];
        let phone_count = 1 + random.below(2);
        let phones: Vec<String> = (0..phone_count).map(|_| (1 + random.below(3)).to_string()).collect();
        let phones: Vec<&str> = phones.iter().map(String::as_str).collect();
        let mut card = with(service_card(id, service, &phones), "/displayName", json!(["Admisión", "Citas"][random.below(2)]));
        card = with(card, "/organization/department", json!(["", "UCI", "Quirófanos", "QUIROFANOS", "quirófanos", "Quirofanos", "Planta  2", "PLANTA 2", "UVI Pediatrica", "UVI PEDIÁTRICA"][random.below(10)]));
        // Three ids for up to seven cards: ids repeat between the stored cards and inside the file.
        if random.below(4) != 0 {
            card = with(card, "/externalId", json!(format!("e{}", random.below(3))));
        }
        card
    }

    /// The cases of one seed where the preview and the default merge disagree.
    fn diverging_cases(seed: u64, cases: usize) -> Vec<usize> {
        let mut random = Lcg(seed);
        let mut divergences = Vec::new();
        for case in 0..cases {
            let stored: Vec<Value> = (0..1 + random.below(3)).map(|index| random_card(&mut random, &format!("cnt_{index}"))).collect();
            let rows: Vec<Value> = (0..1 + random.below(4)).map(|index| random_card(&mut random, &format!("file_{index}"))).collect();

            let (conflicts, reaching) = detect_conflicts_reaching(&stored, &rows);
            let outcome = merge(stored.clone(), &rows, &[]);

            let listed = |row: usize| conflicts.iter().any(|conflict| conflict["recordIndex"] == row);
            // A row that only rewrote a department lists no conflict by design: the writings differ in case
            // or spaces only, and the preview names no difference there.
            let unlisted_update = |row: usize, updated: bool, reached: Option<usize>| updated && reached.is_some() && !listed(row) && !outcome.department_only.contains(&row);
            let diverges = outcome.trace.iter().enumerate().any(|(row, (reached, updated))| reaching[row] != *reached || unlisted_update(row, *updated, *reached));
            if diverges {
                divergences.push(case);
            }
        }
        divergences
    }

    /// The preview and the default merge must reach the same stored card for every row, and a row
    /// that updates a stored card must be a conflict. External ids repeat on every case, also
    /// inside the file.
    #[test]
    fn the_preview_reaches_the_same_stored_cards_as_the_default_merge() {
        for seed in [0x5eed, 0xbeef, 0xcafe, 0xf00d, 0x1234] {
            let divergences = diverging_cases(seed, 1500);
            assert_eq!(divergences.len(), 0, "seed {seed:#x}, diverging cases: {:?}", &divergences[..divergences.len().min(5)]);
        }
    }

    #[test]
    fn a_new_record_is_not_a_conflict_and_is_created_with_a_fresh_id_and_audit() {
        let imported = [record("cnt_csv_0001", "Luis", "222")];

        assert!(detect_conflicts(&[record("cnt_a", "Ana", "111")], &imported).is_empty());
        let outcome = merge(vec![record("cnt_a", "Ana", "111")], &imported, &[]);

        assert_eq!(counts(&outcome), (1, 0, 0));
        let created = &outcome.contacts["records"][1];
        assert_ne!(created["id"], "cnt_csv_0001");
        assert!(created["id"].as_str().unwrap().starts_with("cnt_"));
        assert_eq!(created["audit"], json!({ "createdAt": NOW, "updatedAt": NOW, "createdBy": "Marta", "updatedBy": "Marta" }));
        assert_eq!(outcome.contacts["records"][0], record("cnt_a", "Ana", "111"));
        assert_eq!(outcome.contacts["metadata"]["recordCount"], 2);
        assert_eq!(outcome.contacts["metadata"]["typeCounts"], json!({ "person": 2 }));
        assert_eq!(outcome.contacts["exportedAt"], NOW);
    }

    #[test]
    fn an_identical_match_is_neither_a_conflict_nor_an_update() {
        let stored = record("cnt_a", "Ana", "111");
        let imported = [with(with(record("cnt_csv_0001", " Ana ", "111"), "/notes", json!("")), "/contactMethods/phones/0/id", json!("ph_9_1"))];

        assert!(detect_conflicts(std::slice::from_ref(&stored), &imported).is_empty());
        let outcome = merge(vec![stored.clone()], &imported, &[]);

        assert_eq!(counts(&outcome), (0, 0, 1));
        assert_eq!(outcome.contacts["records"], json!([stored]));
        assert!(outcome.policy_counts.is_empty());
    }

    #[test]
    fn a_differing_match_is_reported_with_both_summaries_and_the_shared_phone() {
        let stored = with(record("cnt_a", "Ana", "111"), "/location", json!({ "building": "General", "floor": "2", "room": "14", "text": "Ala norte" }));
        let imported = [with(record("cnt_csv_0001", "Ana", "1-1-1"), "/notes", json!("Turno de noche"))];

        let conflicts = detect_conflicts(&[record("cnt_z", "Zoe", "999"), stored], &imported);

        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0], json!({
            "recordIndex": 0,
            "importedRecord": { "id": "cnt_csv_0001", "displayName": "Ana", "department": "UCI", "phones": [{ "number": "1-1-1", "label": "Número 1", "kind": "internal" }], "emails": [], "socials": [], "beepers": [] },
            "matchingRecord": { "id": "cnt_a", "displayName": "Ana", "department": "UCI", "locationSummary": "General · Planta 2 · Hab 14", "phones": [{ "number": "111", "label": "Número 1", "kind": "internal" }], "emails": [], "socials": [], "beepers": [] },
            "matchingRecordIndex": 1,
            "matchingRecordSource": "existing",
            "conflictType": "phone-match",
            "conflictReasonKey": "conflict_reason.phone_match",
            "selectedPolicy": "merge-fields",
            "differingFields": [],
            "matchingFieldValue": "1-1-1",
            "customFieldsOnlyDiff": false
        }));
    }

    #[test]
    fn an_external_id_match_wins_over_a_phone_match_and_hides_the_matched_value() {
        let by_id = with(record("cnt_a", "Ana", "111"), "/externalId", json!("uci-1"));
        let by_phone = record("cnt_b", "Luis", "222");
        let imported = [with(record("cnt_csv_0001", "Luis", "222"), "/externalId", json!("uci-1"))];

        let conflicts = detect_conflicts(&[by_phone, by_id], &imported);

        assert_eq!(conflicts[0]["matchingRecord"]["id"], "cnt_a");
        assert_eq!(conflicts[0]["conflictType"], "external-id-match");
        assert_eq!(conflicts[0]["conflictReasonKey"], "conflict_reason.external_id");
        assert!(conflicts[0].get("matchingFieldValue").is_none());
    }

    #[test]
    fn an_email_only_match_is_reported_as_an_email_match() {
        let email = |address: &str| json!([{ "id": "e", "address": address, "isPrimary": false }]);
        let stored = with(with(record("cnt_a", "Ana", "1"), "/contactMethods/phones", json!([])), "/contactMethods/emails", email("ana@hospital.local"));
        let imported = [with(with(with(record("cnt_csv_0001", "Ana María", "1"), "/contactMethods/phones", json!([])), "/contactMethods/emails", email("ANA@hospital.local")), "/notes", json!("x"))];

        let conflicts = detect_conflicts(&[stored], &imported);

        assert_eq!(conflicts[0]["conflictType"], "email-match");
        assert_eq!(conflicts[0]["matchingFieldValue"], "ANA@hospital.local");
    }

    #[test]
    fn a_difference_only_in_custom_fields_is_flagged() {
        let imported = with(record("cnt_csv_0001", "Ana", "111"), "/customFields", json!([{ "id": "cf_1", "key": "Turno", "value": "Noche" }]));

        let conflicts = detect_conflicts(&[record("cnt_a", "Ana", "111")], &[imported]);

        assert_eq!(conflicts[0]["customFieldsOnlyDiff"], true);
    }

    #[test]
    fn a_beeper_difference_alone_is_not_a_conflict_and_is_applied_silently() {
        let stored = with(record("cnt_a", "Ana", "111"), "/beepers", json!([{ "number": "1111" }]));
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/beepers", json!([{ "number": "2222" }]))];

        assert!(detect_conflicts(std::slice::from_ref(&stored), &imported).is_empty());
        let outcome = merge(vec![stored], &imported, &[]);

        assert_eq!(counts(&outcome), (0, 1, 0));
        assert_eq!(outcome.contacts["records"][0]["beepers"], json!([{ "number": "1111" }, { "number": "2222" }]));
        assert_eq!(outcome.contacts["records"][0]["audit"]["updatedBy"], "Marta");
        assert_eq!(outcome.contacts["records"][0]["audit"]["createdBy"], "Antes");
    }

    #[test]
    fn rows_repeated_inside_one_file_are_merged_together_without_being_conflicts() {
        let imported = [record("cnt_csv_0001", "Ana", "111"), with(record("cnt_csv_0002", "Ana", "111"), "/notes", json!("Segunda"))];

        assert!(detect_conflicts(&[], &imported).is_empty());
        let outcome = merge(vec![], &imported, &[]);

        assert_eq!(counts(&outcome), (1, 1, 0));
        assert_eq!(outcome.contacts["records"].as_array().unwrap().len(), 1);
        assert_eq!(outcome.contacts["records"][0]["notes"], "Segunda");
    }

    #[test]
    fn rows_of_one_file_joined_by_phone_name_the_fields_the_later_row_loses() {
        let first = with(record("cnt_csv_0001", "Ana", "111"), "/notes", json!("Primera"));
        let second = with(record("cnt_csv_0002", "Ana", "111"), "/notes", json!("Segunda"));

        let conflicts = detect_conflicts(&[], &[first, second]);

        assert_eq!(conflicts.len(), 1);
        assert_eq!((conflicts[0]["recordIndex"].clone(), conflicts[0]["matchingRecordSource"].clone()), (json!(1), json!("import")));
        assert_eq!((conflicts[0]["conflictType"].clone(), conflicts[0]["differingFields"].clone()), (json!("phone-match"), json!(["notes"])));
    }

    #[test]
    fn rows_of_one_file_joined_by_email_name_the_fields_the_later_row_loses() {
        let email = json!([{ "id": "e", "address": "ana@hospital.local", "isPrimary": false }]);
        let first = with(with(record("cnt_csv_0001", "Ana", "111"), "/contactMethods/emails", email.clone()), "/notes", json!("Primera"));
        let second = with(with(record("cnt_csv_0002", "Ana", "222"), "/contactMethods/emails", email), "/notes", json!("Segunda"));

        let conflicts = detect_conflicts(&[], &[first, second]);

        assert_eq!(conflicts.len(), 1);
        assert_eq!((conflicts[0]["conflictType"].clone(), conflicts[0]["differingFields"].clone()), (json!("email-match"), json!(["notes"])));
    }

    fn row_with_id(id: &str, name: &str, phone: &str, external_id: &str, notes: Option<&str>) -> Value {
        let row = with(record(id, name, phone), "/externalId", json!(external_id));
        notes.map_or(row.clone(), |notes| with(row, "/notes", json!(notes)))
    }

    #[test]
    fn rows_of_one_file_joined_by_external_id_name_the_fields_the_later_row_loses() {
        let rows = [row_with_id("cnt_csv_0001", "Ana", "111", "e1", Some("Primera")), row_with_id("cnt_csv_0002", "Ana", "222", "e1", Some("Segunda"))];

        let conflicts = detect_conflicts(&[], &rows);

        assert_eq!(conflicts.len(), 1);
        assert_eq!((conflicts[0]["recordIndex"].clone(), conflicts[0]["matchingRecordSource"].clone()), (json!(1), json!("import")));
        assert_eq!((conflicts[0]["conflictType"].clone(), conflicts[0]["differingFields"].clone()), (json!("external-id-match"), json!(["notes"])));
        assert_eq!(conflicts[0]["conflictReasonKey"], "conflict_reason.external_id_in_file");
    }

    #[test]
    fn rows_of_one_file_joined_by_external_id_that_lose_nothing_are_no_conflict() {
        let identical = [row_with_id("cnt_csv_0001", "Ana", "111", "e1", Some("Nota")), row_with_id("cnt_csv_0002", "Ana", "111", "e1", Some("Nota"))];
        let gap_only = [row_with_id("cnt_csv_0001", "Ana", "111", "e1", None), row_with_id("cnt_csv_0002", "Ana", "222", "e1", Some("Nota"))];

        assert!(detect_conflicts(&[], &identical).is_empty());
        assert!(detect_conflicts(&[], &gap_only).is_empty());
    }

    fn phone_join_rows() -> Vec<Value> {
        vec![with(record("cnt_csv_0001", "Ana", "111"), "/notes", json!("Primera")), with(record("cnt_csv_0002", "Ana", "111"), "/notes", json!("Segunda"))]
    }

    #[test]
    fn skipping_an_in_file_conflict_drops_the_later_row_and_changes_nothing_else() {
        let rows = phone_join_rows();
        assert_eq!(detect_conflicts(&[], &rows)[0]["recordIndex"], 1);

        let outcome = merge(vec![], &rows, &[(1, MergePolicy::Skip)]);

        assert_eq!(record_count(&outcome), 1);
        assert_eq!(outcome.contacts["records"][0]["notes"], "Primera");
        assert_eq!(Value::Object(outcome.policy_counts), json!({ "skip": 1 }));
    }

    #[test]
    fn a_skip_selected_for_an_in_file_conflict_lands_on_the_later_row_through_resolve_policies() {
        let rows = phone_join_rows();
        let conflicts = detect_conflicts(&[], &rows);

        let policies = resolve_policies(&conflicts, &[(1, MergePolicy::Skip)]).unwrap();
        let outcome = merge_imported_records(&dataset(vec![]), &rows, "Marta", NOW, &policies).unwrap();

        assert_eq!(policies, HashMap::from([(1, MergePolicy::Skip)]));
        assert_eq!((record_count(&outcome), outcome.contacts["records"][0]["notes"].clone()), (1, json!("Primera")));
    }

    #[test]
    fn overwriting_an_in_file_conflict_keeps_one_card_with_the_later_row() {
        let rows = phone_join_rows();

        let outcome = merge(vec![], &rows, &[(1, MergePolicy::Overwrite)]);

        assert_eq!(record_count(&outcome), 1);
        assert_eq!(outcome.contacts["records"][0]["notes"], "Segunda");
        assert_eq!(Value::Object(outcome.policy_counts), json!({ "overwrite": 1 }));
    }

    #[test]
    fn a_row_reachable_only_if_an_earlier_row_overwrites_the_stored_record_is_a_new_contact_by_default() {
        let stored = with(record("cnt_a", "Ana", "111"), "/externalId", json!("uci-1"));
        let first = with(with(record("cnt_csv_0001", "Ana", "111"), "/externalId", json!("uci-1")), "/contactMethods/phones/0/number", json!("555"));
        let second = with(record("cnt_csv_0002", "Ana", "555"), "/notes", json!("Otra"));
        let rows = [first, second];

        // The default merge gives the card the phones 111 and 555, which row 2 alone does not match.
        let conflicts = detect_conflicts(std::slice::from_ref(&stored), &rows);
        assert_eq!(conflicts.iter().map(|conflict| conflict["recordIndex"].clone()).collect::<Vec<_>>(), [json!(0)]);
        assert_eq!(merge(vec![stored.clone()], &rows, &[]).created_count, 1);
        // Overwriting row 1 makes the card hold 555 only, which row 2 then reaches: a choice the preview does not simulate.
        assert_eq!(merge(vec![stored], &rows, &[(0, MergePolicy::Overwrite)]).created_count, 0);
    }

    #[test]
    fn overwrite_replaces_the_record_but_keeps_its_id_creation_audit_and_beepers() {
        let stored = with(with(record("cnt_a", "Ana", "111"), "/beepers", json!([{ "number": "1111" }])), "/notes", json!("Vieja"));
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/organization/service", json!("Admisión"))];

        let outcome = merge(vec![stored], &imported, &[(0, MergePolicy::Overwrite)]);

        assert_eq!(counts(&outcome), (0, 1, 0));
        let updated = &outcome.contacts["records"][0];
        assert_eq!(updated["id"], "cnt_a");
        assert_eq!(updated["organization"]["service"], "Admisión");
        assert!(updated.get("notes").is_none());
        assert_eq!(updated["beepers"], json!([{ "number": "1111" }]));
        assert_eq!(updated["audit"], json!({ "createdAt": BEFORE, "updatedAt": NOW, "createdBy": "Antes", "updatedBy": "Marta" }));
        assert_eq!(Value::Object(outcome.policy_counts), json!({ "overwrite": 1 }));
    }

    #[test]
    fn legacy_phone_flags_of_stored_data_do_not_make_an_identical_import_differ() {
        let stored = with(record("cnt_a", "Ana", "111"), "/contactMethods/phones/0/confidential", json!(true));
        let mut imported = record("cnt_csv_0001", "Ana", "111");
        imported["contactMethods"]["phones"][0].as_object_mut().unwrap().remove("confidential");
        imported["contactMethods"]["phones"][0].as_object_mut().unwrap().remove("noPatientSharing");

        assert!(same_content(&stored, &imported));
    }

    #[test]
    fn merging_fields_writes_no_legacy_phone_flags() {
        let stored = with(record("cnt_a", "Ana", "111"), "/contactMethods/phones/0/noPatientSharing", json!(true));
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/notes", json!("Nueva"))];

        let outcome = merge(vec![stored], &imported, &[(0, MergePolicy::MergeFields)]);

        assert_eq!(counts(&outcome), (0, 1, 0));
        let phone = &outcome.contacts["records"][0]["contactMethods"]["phones"][0];
        assert!(phone.get("confidential").is_none() && phone.get("noPatientSharing").is_none());
    }

    #[test]
    fn skip_leaves_the_stored_record_untouched_and_counts_nothing() {
        let stored = record("cnt_a", "Ana", "111");
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/notes", json!("Nueva"))];

        let outcome = merge(vec![stored.clone()], &imported, &[(0, MergePolicy::Skip)]);

        assert_eq!(counts(&outcome), (0, 0, 0));
        assert_eq!(outcome.contacts["records"], json!([stored]));
        assert_eq!(Value::Object(outcome.policy_counts), json!({ "skip": 1 }));
    }

    #[test]
    fn merge_fields_fills_gaps_appends_new_methods_and_keeps_stored_values() {
        let stored = with(with(with(record("cnt_a", "Ana", "111"), "/notes", json!("Vieja")), "/location", json!({ "building": "General" })), "/externalId", json!("uci-1"));
        let mut incoming = record("cnt_csv_0001", "Ana Cambiada", "111");
        incoming["externalId"] = json!("uci-1");
        incoming["notes"] = json!("Nueva");
        incoming["organization"] = json!({ "department": "Otro", "service": "Admisión", "area": "otros" });
        incoming["location"] = json!({ "building": "Anexo", "floor": "3" });
        incoming["contactMethods"]["phones"] = json!([
            { "id": "ph_2_1", "number": "1 1 1", "kind": "internal", "isPrimary": true, "confidential": true, "noPatientSharing": true },
            { "id": "ph_2_2", "number": "222", "kind": "mobile", "isPrimary": true, "confidential": false, "noPatientSharing": false }
        ]);
        incoming["contactMethods"]["emails"] = json!([{ "id": "em_2_1", "address": "ana@hospital.local", "isPrimary": false }]);
        incoming["contactMethods"]["socials"] = json!([{ "id": "soc_2_1", "platform": "web", "url": "https://hospital.example", "isPrimary": false }]);
        incoming["aliases"] = json!(["anita"]);
        incoming["tags"] = json!(["uci"]);
        incoming["customFields"] = json!([{ "id": "cf_1", "key": "Turno", "value": "Noche" }]);
        incoming["beepers"] = json!([{ "number": "4321" }]);

        let outcome = merge(vec![stored], &[incoming], &[(0, MergePolicy::MergeFields)]);

        assert_eq!(counts(&outcome), (0, 1, 0));
        let merged = &outcome.contacts["records"][0];
        assert_eq!(merged["displayName"], "Ana");
        assert_eq!(merged["notes"], "Vieja");
        assert_eq!(merged["organization"], json!({ "department": "UCI", "service": "Admisión", "area": "otros" }));
        assert_eq!(merged["location"], json!({ "building": "General", "floor": "3" }));
        let phones = merged["contactMethods"]["phones"].as_array().unwrap();
        assert_eq!(phones.len(), 2);
        assert_eq!(phones[0]["number"], "111");
        assert!(phones[0].get("confidential").is_none() && phones[0].get("noPatientSharing").is_none());
        assert_eq!(phones[0]["isPrimary"], false);
        assert_eq!(phones[1]["number"], "222");
        assert_eq!(phones[1]["label"], "Número 2");
        assert_eq!(phones[1]["isPrimary"], true);
        assert_eq!(merged["contactMethods"]["emails"][0]["address"], "ana@hospital.local");
        assert_eq!(merged["contactMethods"]["socials"][0]["url"], "https://hospital.example");
        assert_eq!(merged["aliases"], json!(["anita"]));
        assert_eq!(merged["tags"], json!(["uci"]));
        assert_eq!(merged["customFields"][0]["key"], "Turno");
        assert_eq!(merged["beepers"], json!([{ "number": "4321" }]));
        assert_eq!(merged["audit"]["updatedAt"], NOW);
        assert_eq!(merged["audit"]["createdAt"], BEFORE);
        assert_eq!(Value::Object(outcome.policy_counts), json!({ "merge-fields": 1 }));
    }

    #[test]
    fn merge_fields_that_adds_nothing_changes_nothing_and_does_not_touch_the_audit() {
        let stored = with(record("cnt_a", "Ana", "111"), "/notes", json!("Vieja"));
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/notes", json!("Nueva"))];

        let outcome = merge(vec![stored.clone()], &imported, &[(0, MergePolicy::MergeFields)]);

        assert_eq!(counts(&outcome), (0, 0, 0), "a decided conflict is not also counted as unchanged");
        assert_eq!(outcome.contacts["records"], json!([stored]));
    }

    #[test]
    fn merge_fields_does_not_relabel_stored_phones_when_none_is_added() {
        let stored = with(record("cnt_a", "Ana", "111"), "/contactMethods/phones/0/label", json!("Centralita"));
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/organization/service", json!("Admisión"))];

        let outcome = merge(vec![stored], &imported, &[(0, MergePolicy::MergeFields)]);

        assert_eq!(outcome.contacts["records"][0]["contactMethods"]["phones"][0]["label"], "Centralita");
        assert_eq!(outcome.contacts["records"][0]["organization"]["service"], "Admisión");
    }

    #[test]
    fn two_rows_targeting_one_record_each_apply_their_own_policy() {
        let stored = record("cnt_a", "Ana", "111");
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/notes", json!("Primera")), with(record("cnt_csv_0002", "Ana", "111"), "/notes", json!("Primera"))];
        // The default merge fills the notes with row 1, so row 2 changes nothing and is no conflict.
        let conflicts = detect_conflicts(std::slice::from_ref(&stored), &imported);
        assert_eq!(conflicts.len(), 1);

        let both = merge(vec![stored.clone()], &imported, &[(0, MergePolicy::Overwrite), (1, MergePolicy::Overwrite)]);
        assert_eq!(counts(&both), (0, 2, 0));
        assert_eq!(Value::Object(both.policy_counts), json!({ "overwrite": 2 }));

        let second_skipped = merge(vec![stored], &imported, &[(0, MergePolicy::Overwrite), (1, MergePolicy::Skip)]);
        assert_eq!(counts(&second_skipped), (0, 1, 0));
        assert_eq!(second_skipped.contacts["records"][0]["notes"], "Primera");
    }

    #[test]
    fn a_later_row_equal_to_the_original_record_does_not_revert_an_earlier_row() {
        let stored = record("cnt_a", "Ana", "111");
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/notes", json!("Nueva")), record("cnt_csv_0002", "Ana", "111")];

        let outcome = merge(vec![stored], &imported, &[(0, MergePolicy::Overwrite)]);

        assert_eq!(counts(&outcome), (0, 1, 1));
        assert_eq!(outcome.contacts["records"][0]["notes"], "Nueva");
    }

    #[test]
    fn the_policy_of_an_earlier_row_decides_whether_a_later_row_updates_or_creates() {
        let stored = with(record("cnt_a", "Ana", "111"), "/externalId", json!("uci-1"));
        let imported = [with(record("cnt_csv_0001", "Berta", "222"), "/externalId", json!("uci-1")), record("cnt_csv_0002", "Berta", "222")];
        // Under the default merge row 2 does not reach the card (it holds 111 and 222), so only row 1 is listed.
        assert_eq!(detect_conflicts(std::slice::from_ref(&stored), &imported).len(), 1);
        assert_eq!(merge(vec![stored.clone()], &imported, &[]).created_count, 1);

        let overwritten = merge(vec![stored.clone()], &imported, &[(0, MergePolicy::Overwrite), (1, MergePolicy::Overwrite)]);
        assert_eq!(counts(&overwritten), (0, 2, 0));
        assert_eq!(overwritten.contacts["records"].as_array().unwrap().len(), 1);

        let skipped = merge(vec![stored.clone()], &imported, &[(0, MergePolicy::Skip), (1, MergePolicy::Overwrite)]);
        assert_eq!(counts(&skipped), (1, 0, 0));
        assert_eq!(skipped.contacts["records"][0], stored);
        assert_eq!(skipped.contacts["records"][1]["displayName"], "Berta");
    }

    #[test]
    fn merge_fields_adds_a_missing_external_id_and_custom_fields_by_key() {
        let stored = with(record("cnt_a", "Ana", "111"), "/customFields", json!([{ "id": "cf_1", "key": "Turno", "value": "Noche" }]));
        let mut incoming = record("cnt_csv_0001", "Ana", "111");
        incoming["externalId"] = json!("uci-1");
        incoming["customFields"] = json!([{ "id": "cf_2", "key": " turno ", "value": "Día" }, { "id": "cf_3", "key": "Planta", "value": "2" }, { "id": "cf_4", "key": "planta", "value": "3" }]);

        let outcome = merge(vec![stored], &[incoming], &[(0, MergePolicy::MergeFields)]);

        let merged = &outcome.contacts["records"][0];
        assert_eq!(merged["externalId"], "uci-1");
        assert_eq!(merged["customFields"], json!([{ "id": "cf_1", "key": "Turno", "value": "Noche" }, { "id": "cf_3", "key": "Planta", "value": "2" }]));
    }

    #[test]
    fn policy_selections_must_be_well_formed() {
        let parsed = parse_policy_selections(&[json!({ "recordIndex": 2, "policy": "merge-fields" }), json!({ "recordIndex": 0, "policy": "skip", "extra": true })]).unwrap();
        assert_eq!(parsed, vec![(2, MergePolicy::MergeFields), (0, MergePolicy::Skip)]);

        for malformed in [json!({ "recordIndex": "0", "policy": "skip" }), json!({ "recordIndex": 1.5, "policy": "skip" }), json!({ "recordIndex": 0, "policy": "replace" }), json!({ "policy": "skip" }), json!("skip")] {
            assert_eq!(parse_policy_selections(&[malformed]).unwrap_err(), INVALID_POLICIES);
        }
        let too_many = vec![json!({ "recordIndex": 0, "policy": "skip" }); MAX_POLICY_SELECTIONS + 1];
        assert_eq!(parse_policy_selections(&too_many).unwrap_err(), INVALID_POLICIES);
    }

    #[test]
    fn a_conflict_without_a_selection_takes_the_default_and_no_other_row_may_have_one() {
        let conflicts = [json!({ "recordIndex": 1 }), json!({ "recordIndex": 4 })];

        assert_eq!(DEFAULT_POLICY, MergePolicy::MergeFields);
        assert_eq!(resolve_policies(&conflicts, &[]).unwrap(), HashMap::from([(1, MergePolicy::MergeFields), (4, MergePolicy::MergeFields)]));
        assert_eq!(resolve_policies(&conflicts, &[(1, MergePolicy::Skip), (4, MergePolicy::Skip), (2, MergePolicy::Skip)]).unwrap_err(), STALE_POLICIES);
        assert_eq!(resolve_policies(&conflicts, &[(-1, MergePolicy::Skip)]).unwrap_err(), STALE_POLICIES);
        let resolved = resolve_policies(&conflicts, &[(1, MergePolicy::Skip), (4, MergePolicy::Overwrite)]).unwrap();
        assert_eq!(resolved, HashMap::from([(1, MergePolicy::Skip), (4, MergePolicy::Overwrite)]));
        assert!(resolve_policies(&[], &[]).unwrap().is_empty());
    }

    #[test]
    fn every_detected_conflict_carries_the_default_policy_as_its_selection() {
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/notes", json!("Nueva"))];

        let conflicts = detect_conflicts(&[record("cnt_a", "Ana", "111")], &imported);

        assert_eq!(conflicts[0]["selectedPolicy"], "merge-fields");
    }

    #[test]
    fn a_row_without_a_selection_is_merged_not_overwritten() {
        let stored = with(with(record("cnt_a", "Ana", "111"), "/notes", json!("Vieja")), "/externalId", json!("uci-1"));
        let imported = [with(with(with(record("cnt_csv_0001", "Ana Cambiada", "111"), "/externalId", json!("uci-1")), "/notes", json!("Nueva")), "/organization/service", json!("Admisión"))];

        let outcome = merge(vec![stored], &imported, &[]);

        assert_eq!(counts(&outcome), (0, 1, 0));
        let merged = &outcome.contacts["records"][0];
        assert_eq!((merged["displayName"].as_str(), merged["notes"].as_str(), merged["organization"]["service"].as_str()), (Some("Ana"), Some("Vieja"), Some("Admisión")));
        assert_eq!(Value::Object(outcome.policy_counts), json!({ "merge-fields": 1 }));
    }

    #[test]
    fn a_value_the_file_gives_differently_from_a_stored_one_is_a_conflict_that_merging_leaves_unchanged() {
        let stored = with(record("cnt_a", "Ana", "111"), "/notes", json!("Vieja"));
        let imported = with(record("cnt_csv_0001", "Ana", "111"), "/notes", json!("Nueva"));

        let conflicts = detect_conflicts(std::slice::from_ref(&stored), std::slice::from_ref(&imported));
        let policies = resolve_policies(&conflicts, &[]).unwrap();
        let kept = merge_imported_records(&dataset(vec![stored.clone()]), std::slice::from_ref(&imported), "Marta", NOW, &policies).unwrap();

        assert_eq!((conflicts.len(), conflicts[0]["selectedPolicy"].as_str()), (1, Some("merge-fields")));
        assert_eq!(counts(&kept), (0, 0, 0));
        assert_eq!(kept.contacts["records"], json!([stored]));
    }

    #[test]
    fn overwriting_a_differing_value_takes_the_file_and_the_next_import_finds_no_conflict() {
        let stored = with(record("cnt_a", "Ana", "111"), "/notes", json!("Vieja"));
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/notes", json!("Nueva"))];

        let overwritten = merge(vec![stored], &imported, &[(0, MergePolicy::Overwrite)]);

        assert_eq!(counts(&overwritten), (0, 1, 0));
        assert_eq!(overwritten.contacts["records"][0]["notes"], "Nueva");
        let stored_after: Vec<Value> = overwritten.contacts["records"].as_array().unwrap().clone();
        assert!(detect_conflicts(&stored_after, &imported).is_empty());
    }

    #[test]
    fn each_kept_value_that_differs_is_a_conflict_and_is_named() {
        let plain = || record("cnt_a", "Ana", "111");
        let incoming = || record("cnt_csv_0001", "Ana", "111");
        let stored_with = |pointer: &str, value: Value| with(plain(), pointer, value);
        let incoming_with = |pointer: &str, value: Value| with(incoming(), pointer, value);
        let mut cases = vec![
            ("displayName", plain(), with(incoming(), "/displayName", json!("Ana María"))),
            ("notes", stored_with("/notes", json!("Vieja")), incoming_with("/notes", json!("Nueva"))),
            ("department", plain(), incoming_with("/organization/department", json!("Urgencias"))),
            ("customFields", stored_with("/customFields", json!([{ "id": "cf_1", "key": "Turno", "value": "Noche" }])), incoming_with("/customFields", json!([{ "id": "cf_2", "key": " turno ", "value": "Día" }]))),
            ("phoneKind", plain(), incoming_with("/contactMethods/phones/0/kind", json!("mobile"))),
        ];
        for field in ["service", "area", "specialty", "role", "schedule"] {
            cases.push((field, stored_with(&format!("/organization/{field}"), json!("Uno")), incoming_with(&format!("/organization/{field}"), json!("Dos"))));
        }
        for field in ["center", "building", "floor", "room", "sector", "section"] {
            cases.push((field, stored_with("/location", json!({ field: "Uno" })), incoming_with("/location", json!({ field: "Dos" }))));
        }
        cases.push(("locationText", stored_with("/location", json!({ "text": "Ala norte" })), incoming_with("/location", json!({ "text": "Ala sur" }))));
        for (name, stored, imported) in cases {
            let conflicts = detect_conflicts(&[stored], &[imported]);
            assert_eq!(conflicts.len(), 1, "{name} was not flagged");
            assert!(conflicts[0]["differingFields"].as_array().unwrap().contains(&json!(name)), "{name} was not named: {}", conflicts[0]["differingFields"]);
        }
    }

    #[test]
    fn a_phone_kind_the_importer_defaulted_is_not_something_the_file_said() {
        let stored = with(record("cnt_a", "Ana", "111"), "/contactMethods/phones/0/kind", json!("internal"));
        let defaulted = with(record("cnt_csv_0001", "Ana", "111"), "/contactMethods/phones/0/kind", json!("other"));

        assert!(detect_conflicts(std::slice::from_ref(&stored), &[defaulted]).is_empty());
    }

    #[test]
    fn the_generic_placeholder_name_never_differs_from_a_stored_name() {
        let stored = record("cnt_a", "Dra. Pérez", "111");
        let imported = record("cnt_csv_0001", "Facultativo/a", "111");

        assert!(detect_conflicts(&[stored], &[imported]).is_empty());
    }

    #[test]
    fn a_stored_blank_value_counts_as_missing_and_is_filled() {
        let stored = with(with(with(with(record("cnt_a", "Ana", "111"), "/organization/service", json!("")), "/notes", json!("  ")), "/externalId", json!("")), "/location", json!({ "text": "" }));
        let mut incoming = with(with(record("cnt_csv_0001", "Ana", "111"), "/organization/service", json!("Citas")), "/notes", json!("Nota"));
        incoming["externalId"] = json!("uci-1");
        incoming["location"] = json!({ "text": "Ala sur" });

        let conflicts = detect_conflicts(std::slice::from_ref(&stored), std::slice::from_ref(&incoming));
        let outcome = merge(vec![stored], &[incoming], &[]);

        assert_eq!(conflicts.len(), 1);
        assert_eq!(counts(&outcome), (0, 1, 0));
        let merged = &outcome.contacts["records"][0];
        assert_eq!((merged["organization"]["service"].as_str(), merged["notes"].as_str(), merged["externalId"].as_str(), merged["location"]["text"].as_str()), (Some("Citas"), Some("Nota"), Some("uci-1"), Some("Ala sur")));
        assert!(conflicts[0]["differingFields"].as_array().unwrap().is_empty());
    }

    #[test]
    fn a_conflict_that_merging_leaves_unchanged_is_counted_as_neither_updated_nor_unchanged() {
        let stored = with(record("cnt_a", "Ana", "111"), "/notes", json!("Vieja"));
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/notes", json!("Nueva")), record("cnt_csv_0002", "Luis", "222")];

        let conflicts = detect_conflicts(std::slice::from_ref(&stored), &imported);
        let policies = resolve_policies(&conflicts, &[]).unwrap();
        let outcome = merge_imported_records(&dataset(vec![stored]), &imported, "Marta", NOW, &policies).unwrap();

        assert_eq!(conflicts.len(), 1);
        assert_eq!(counts(&outcome), (1, 0, 0));
    }

    #[test]
    fn merging_keeps_the_stored_beepers_and_adds_the_ones_the_file_has_that_are_missing() {
        let stored = with(record("cnt_a", "Ana", "111"), "/beepers", json!([{ "number": "1111" }, { "number": "3333", "label": "Noche" }]));
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/beepers", json!([{ "number": " 3333 " }, { "number": "2222" }]))];

        assert!(detect_conflicts(std::slice::from_ref(&stored), &imported).is_empty());
        let first = merge(vec![stored], &imported, &[]);

        assert_eq!(counts(&first), (0, 1, 0));
        assert_eq!(first.contacts["records"][0]["beepers"], json!([{ "number": "1111" }, { "number": "3333", "label": "Noche" }, { "number": "2222" }]));
        let second = merge_imported_records(&first.contacts, &imported, "Marta", NOW, &HashMap::new()).unwrap();
        assert_eq!(counts(&second), (0, 0, 1));
        assert_eq!(second.contacts["records"], first.contacts["records"]);
    }

    #[test]
    fn a_pager_code_without_digits_or_with_letters_is_kept_and_compared_as_written() {
        let stored = with(record("cnt_a", "Ana", "111"), "/beepers", json!([{ "number": "A12" }, { "number": "22-22" }]));
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/beepers", json!([{ "number": " a12 " }, { "number": "B12" }, { "number": "S/N" }, { "number": "2222" }]))];

        let outcome = merge(vec![stored], &imported, &[]);

        let numbers: Vec<&str> = outcome.contacts["records"][0]["beepers"].as_array().unwrap().iter().map(|b| b["number"].as_str().unwrap()).collect();
        assert_eq!(numbers, ["A12", "22-22", "B12", "S/N"]);
    }

    #[test]
    fn an_email_repeated_in_the_file_keeps_the_primary_flag_of_the_later_row() {
        let stored = record("cnt_a", "Ana", "111");
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/contactMethods/emails", json!([{ "address": "a@x.es", "isPrimary": false }, { "address": "a@x.es", "isPrimary": true }]))];

        let outcome = merge(vec![stored], &imported, &[]);

        let emails = outcome.contacts["records"][0]["contactMethods"]["emails"].as_array().unwrap();
        assert!(emails.iter().any(|email| email["isPrimary"] == json!(true)), "{emails:?}");
    }

    #[test]
    fn kept_differences_names_exactly_the_fields_the_renderer_labels() {
        let stored = json!({
            "displayName": "Ana", "notes": "a",
            "organization": { "department": "a", "service": "a", "area": "a", "specialty": "a", "role": "a", "schedule": "a" },
            "location": { "center": "a", "building": "a", "floor": "a", "room": "a", "text": "a", "sector": "a", "section": "a" },
            "customFields": [{ "key": "Turno", "value": "a" }],
            "contactMethods": { "phones": [{ "number": "111", "kind": "internal" }] }
        });
        let mut imported = stored.clone();
        imported["displayName"] = json!("Beatriz");
        imported["notes"] = json!("b");
        for field in ORGANIZATION_FIELDS { imported["organization"][field] = json!("b"); }
        for field in LOCATION_FIELDS { imported["location"][field] = json!("b"); }
        imported["customFields"][0]["value"] = json!("b");
        imported["contactMethods"]["phones"][0]["kind"] = json!("mobile");

        let mut named = kept_differences(&stored, &imported);
        named.sort_unstable();

        // The renderer labels these in CsvImportPreviewPanel (differing-field labels test).
        let mut expected = vec!["displayName", "notes", "department", "service", "area", "specialty", "role", "schedule", "center", "building", "floor", "room", "locationText", "sector", "section", "customFields", "phoneKind"];
        expected.sort_unstable();
        assert_eq!(named, expected);
    }

    #[test]
    fn a_blank_pager_number_is_never_added() {
        let stored = with(record("cnt_a", "Ana", "111"), "/beepers", json!([{ "number": "1111" }]));
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/beepers", json!([{ "number": "  " }]))];

        assert_eq!(counts(&merge(vec![stored], &imported, &[])), (0, 0, 1));
    }

    #[test]
    fn a_pager_repeated_inside_the_file_is_added_once() {
        let stored = with(record("cnt_a", "Ana", "111"), "/beepers", json!([{ "number": "1111" }]));
        let imported = [with(record("cnt_csv_0001", "Ana", "111"), "/beepers", json!([{ "number": "2222" }, { "number": "22-22" }]))];

        let outcome = merge(vec![stored], &imported, &[]);

        assert_eq!(outcome.contacts["records"][0]["beepers"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn a_conflict_merged_by_default_also_keeps_the_stored_beepers() {
        let stored = with(with(record("cnt_a", "Ana", "111"), "/notes", json!("Vieja")), "/beepers", json!([{ "number": "1111" }]));
        let imported = [with(with(record("cnt_csv_0001", "Ana", "111"), "/organization/service", json!("Citas")), "/beepers", json!([{ "number": "2222" }]))];

        let outcome = merge(vec![stored], &imported, &[(0, MergePolicy::MergeFields)]);

        assert_eq!(outcome.contacts["records"][0]["beepers"], json!([{ "number": "1111" }, { "number": "2222" }]));
    }

    #[test]
    fn values_that_are_empty_or_equal_after_normalisation_do_not_make_a_conflict() {
        let stored = with(with(with(record("cnt_a", "Ana", "111"), "/notes", json!("Turno de Noche")), "/organization/service", json!("Admisión")), "/location", json!({ "text": "Ala norte" }));
        let mut imported = with(record("cnt_csv_0001", " ANA ", "111"), "/notes", json!(" turno de noche "));
        imported["organization"] = json!({ "department": "UCI", "service": "ADMISION", "area": "" });
        imported["location"] = json!({ "text": "", "floor": "" });

        assert!(detect_conflicts(&[stored], &[imported]).is_empty());
    }

    #[test]
    fn rows_that_differ_only_in_external_id_or_type_stay_quiet() {
        let stored = with(with(record("cnt_a", "Ana", "111"), "/externalId", json!("uci-1")), "/type", json!("service"));
        let imported = [with(with(record("cnt_csv_0001", "Ana", "111"), "/externalId", json!("moved-9")), "/type", json!("other"))];

        assert!(detect_conflicts(std::slice::from_ref(&stored), &imported).is_empty());
        let outcome = merge(vec![stored.clone()], &imported, &[]);
        assert_eq!(counts(&outcome), (0, 0, 1));
        assert!(outcome.policy_counts.is_empty());
        assert_eq!(outcome.contacts["records"], json!([stored]));
    }

    #[test]
    fn merging_a_new_phone_keeps_the_label_of_the_stored_ones_and_numbers_the_added_one() {
        let stored = with(with(record("cnt_a", "Ana", "111"), "/contactMethods/phones/0/label", json!("Secretaría")), "/externalId", json!("uci-1"));
        let mut incoming = with(record("cnt_csv_0001", "Ana", "111"), "/externalId", json!("uci-1"));
        incoming["contactMethods"]["phones"] = json!([
            { "id": "p1", "label": "Número 1", "number": "111", "kind": "internal", "isPrimary": false },
            { "id": "p2", "label": "Número 2", "number": "222", "kind": "internal", "isPrimary": false }
        ]);

        let outcome = merge(vec![stored], &[incoming], &[]);

        let labels: Vec<&str> = outcome.contacts["records"][0]["contactMethods"]["phones"].as_array().unwrap().iter().map(|phone| phone["label"].as_str().unwrap()).collect();
        assert_eq!(labels, ["Secretaría", "Número 2"]);
    }

    #[test]
    fn importing_moved_and_retyped_rows_twice_under_the_default_changes_nothing_the_second_time() {
        let stored: Vec<Value> = agenda_fixture(1, false).into_iter().map(|record| with(with(record, "/type", json!("service")), "/organization/department", Value::Null)).collect();
        let moved: Vec<Value> = agenda_fixture(7, true).into_iter().map(|record| with(record, "/notes", json!("Nota del archivo"))).collect();
        let dataset = dataset(stored);

        let conflicts = detect_conflicts(dataset["records"].as_array().unwrap(), &moved);
        let first = merge_imported_records(&dataset, &moved, "Marta", NOW, &resolve_policies(&conflicts, &[]).unwrap()).unwrap();
        let second_conflicts = detect_conflicts(first.contacts["records"].as_array().unwrap(), &moved);
        let second = merge_imported_records(&first.contacts, &moved, "Marta", "2026-03-02T10:00:00.000Z", &resolve_policies(&second_conflicts, &[]).unwrap()).unwrap();

        assert_eq!((counts(&first), conflicts.len()), ((0, 3, 0), 3));
        assert_eq!((counts(&second), second_conflicts.len()), ((0, 0, 3), 0));
        assert!(second.policy_counts.is_empty());
        assert_eq!(second.contacts["records"], first.contacts["records"]);
        let kept = &first.contacts["records"][0];
        assert_eq!((kept["type"].as_str(), kept["externalId"].as_str()), (Some("service"), Some("a-1-ANTICOAGULACIÓN")));
        assert_eq!(kept["organization"]["department"], "A");
    }

    fn agenda_record(id: &str, external_id: &str, name: &str, record_type: &str, department: Option<&str>, phones: &[&str]) -> Value {
        let numbers: Vec<Value> = phones.iter().enumerate().map(|(index, number)| json!({ "id": format!("ph_{index}"), "label": format!("Número {}", index + 1), "number": number, "kind": "internal", "isPrimary": false, "confidential": false, "noPatientSharing": false })).collect();
        let mut organization = json!({ "service": name });
        if let Some(department) = department {
            organization["department"] = json!(department);
        }
        let mut record = with(record(id, name, "0"), "/contactMethods/phones", Value::Array(numbers));
        record = with(record, "/type", json!(record_type));
        record = with(record, "/organization", organization);
        with(record, "/externalId", json!(external_id))
    }

    /// The shape the earlier import stored: no department, and a type the sheet no longer yields.
    fn legacy_anticoagulation() -> Value {
        agenda_record("cnt_old", "agenda-36-anticoagulacion-anticoagulacion", "Anticoagulación", "service", None, &["79425", "70319"])
    }

    #[test]
    fn a_row_matches_the_stored_contact_with_the_same_name_and_phones_whatever_its_department_type_or_row() {
        let incoming = agenda_record("cnt_csv_0001", "a-a-370-79425-70319", "ANTICOAGULACIÓN", "other", Some("A"), &["70319", "79425"]);

        let outcome = merge(vec![legacy_anticoagulation()], &[incoming], &[(0, MergePolicy::Overwrite)]);

        assert_eq!(outcome.created_count, 0);
        assert_eq!(outcome.contacts["records"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn names_match_across_case_accents_composition_and_spacing() {
        for incoming_name in ["ATENCIÓN AL PACIENTE", "atencion al paciente", "Atencio\u{301}n  al   Paciente ", "Atención al Paciente"] {
            let stored = agenda_record("cnt_old", "agenda-1-x", "Atención al paciente", "service", None, &["111"]);
            let incoming = agenda_record("cnt_csv_0001", "other-id", incoming_name, "other", Some("A"), &["111"]);

            assert_eq!(merge(vec![stored], &[incoming], &[(0, MergePolicy::Overwrite)]).created_count, 0, "{incoming_name:?} did not match");
        }
    }

    #[test]
    fn a_name_that_differs_beyond_accents_does_not_match() {
        let stored = agenda_record("cnt_old", "agenda-1-x", "Atención al paciente", "service", None, &["111"]);
        let incoming = agenda_record("cnt_csv_0001", "other-id", "Atención al usuario", "service", None, &["111"]);

        assert_eq!(merge(vec![stored], &[incoming], &[]).created_count, 1);
    }

    #[test]
    fn a_number_repeated_in_a_phone_list_does_not_change_the_phone_set() {
        let stored = agenda_record("cnt_old", "agenda-1-x", "Atención al paciente", "service", None, &["111", "222", "111"]);
        let incoming = agenda_record("cnt_csv_0001", "other-id", "Atención al paciente", "other", Some("A"), &["222", "111"]);

        assert_eq!(merge(vec![stored], &[incoming], &[(0, MergePolicy::Overwrite)]).created_count, 0);
    }

    /// `agenda_record` gives the contact its name as its service, which is what
    /// the agenda import does for a row with a blank name, so a file row with
    /// the same name, the same (empty) department and any phone set joins it.
    #[test]
    fn the_same_name_with_another_phone_set_joins_the_stored_contact_when_the_service_is_the_name() {
        for phones in [&["79425"][..], &["70319", "11111"][..], &["11111"][..]] {
            let incoming = agenda_record("cnt_csv_0001", "a-a-370", "ANTICOAGULACIÓN", "service", None, phones);

            let outcome = merge(vec![legacy_anticoagulation()], &[incoming], &[]);

            assert_eq!((outcome.created_count, record_count(&outcome)), (0, 1), "{phones:?} did not join");
            assert!(phone_numbers(&outcome, 0).starts_with(&["79425".to_owned(), "70319".to_owned()]), "{phones:?} lost a stored phone");
        }
    }

    #[test]
    fn the_same_name_with_another_phone_set_is_a_new_contact_when_the_service_differs() {
        let incoming = with(agenda_record("cnt_csv_0001", "a-a-370", "ANTICOAGULACIÓN", "service", Some("A"), &["11111"]), "/organization/service", json!("Hematología"));

        assert_eq!(merge(vec![legacy_anticoagulation()], &[incoming], &[]).created_count, 1);
    }

    #[test]
    fn another_name_with_the_same_phones_is_not_matched_by_name() {
        let incoming = agenda_record("cnt_csv_0001", "a-a-370", "A Coruña", "service", Some("A"), &["79425", "70319"]);

        assert_eq!(merge(vec![legacy_anticoagulation()], &[incoming], &[]).created_count, 1);
    }

    /// A card whose name and service are given apart, unlike `agenda_record`, which makes them one text.
    fn card(id: &str, name: &str, service: &str, phones: &[&str]) -> Value {
        with(agenda_record(id, &format!("ext-{id}"), name, "other", None, phones), "/organization/service", json!(service))
    }

    fn phone_numbers(outcome: &MergeOutcome, index: usize) -> Vec<String> {
        outcome.contacts["records"][index]["contactMethods"]["phones"].as_array().unwrap().iter().map(|phone| phone["number"].as_str().unwrap().to_owned()).collect()
    }

    fn record_count(outcome: &MergeOutcome) -> usize {
        outcome.contacts["records"].as_array().unwrap().len()
    }

    #[test]
    fn the_same_name_and_service_with_another_phone_set_joins_the_stored_contact() {
        let stored = card("cnt_old", "Hospital X - Secretaría", "SECRETARÍA", &["111", "222"]);
        let incoming = card("cnt_csv_0001", "Hospital X - Secretaría", "SECRETARÍA", &["333"]);

        let outcome = merge(vec![stored], &[incoming], &[]);

        assert_eq!((counts(&outcome), record_count(&outcome)), ((0, 1, 0), 1));
        assert_eq!(phone_numbers(&outcome, 0), ["111", "222", "333"]);
        assert_eq!(outcome.contacts["records"][0]["id"], "cnt_old");
    }

    #[test]
    fn the_same_name_with_another_service_is_another_contact() {
        let stored = card("cnt_old", "Hospital X - Secretaría", "SECRETARÍA", &["111"]);
        let incoming = card("cnt_csv_0001", "Hospital X - Secretaría", "ADMISIÓN", &["333"]);

        assert_eq!(merge(vec![stored], &[incoming], &[]).created_count, 1);
    }

    #[test]
    fn the_same_name_without_a_service_is_not_joined_by_name() {
        let stored = card("cnt_old", "Hospital X - Secretaría", "", &["111"]);
        let incoming = card("cnt_csv_0001", "Hospital X - Secretaría", "  ", &["333"]);

        assert_eq!(merge(vec![stored], &[incoming], &[]).created_count, 1);
    }

    #[test]
    fn the_generic_placeholder_name_is_never_joined_even_with_the_same_service() {
        let stored = card("cnt_old", "Facultativo/a", "UCI", &["111"]);
        let incoming = card("cnt_csv_0001", "FACULTATIVO/A", "UCI", &["333"]);

        assert_eq!(merge(vec![stored], &[incoming], &[]).created_count, 1);
    }

    #[test]
    fn name_and_service_match_across_case_accents_and_spacing() {
        let stored = card("cnt_old", "Atención al paciente", "Secretaría", &["111"]);
        let incoming = card("cnt_csv_0001", "ATENCIO\u{301}N  al Paciente", " SECRETARIA ", &["333"]);

        let outcome = merge(vec![stored], &[incoming], &[]);

        assert_eq!((outcome.created_count, record_count(&outcome)), (0, 1));
    }

    /// Accepted: when two stored contacts share a name and a service, the one
    /// stored first receives the phones and the other is left as it was.
    #[test]
    fn when_two_stored_contacts_match_the_first_one_receives_the_phones() {
        let first = card("cnt_a", "Hospital X - Secretaría", "SECRETARÍA", &["111"]);
        let second = card("cnt_b", "Hospital X - Secretaría", "SECRETARÍA", &["222"]);
        let incoming = card("cnt_csv_0001", "Hospital X - Secretaría", "SECRETARÍA", &["333"]);

        let outcome = merge(vec![first, second], &[incoming], &[]);

        assert_eq!((outcome.created_count, record_count(&outcome)), (0, 2));
        assert_eq!(phone_numbers(&outcome, 0), ["111", "333"]);
        assert_eq!(phone_numbers(&outcome, 1), ["222"]);
    }

    #[test]
    fn three_rows_of_one_file_with_the_same_name_and_service_become_one_contact_and_a_second_import_changes_nothing() {
        let rows = [
            card("cnt_csv_0000", "Hospital X - Secretaría", "SECRETARÍA", &["111"]),
            card("cnt_csv_0001", "Hospital X - Secretaría", "SECRETARÍA", &["222", "333"]),
            card("cnt_csv_0002", "Hospital X - Secretaría", "SECRETARÍA", &["444"]),
        ];

        let first = merge(vec![], &rows, &[]);
        let second = merge_imported_records(&first.contacts, &rows, "Marta", NOW, &HashMap::new()).unwrap();

        assert_eq!((counts(&first), record_count(&first)), ((1, 2, 0), 1));
        assert_eq!(phone_numbers(&first, 0), ["111", "222", "333", "444"]);
        assert_eq!((counts(&second), record_count(&second)), ((0, 0, 3), 1));
        assert_eq!(second.contacts["records"], first.contacts["records"]);
    }

    fn secretariat(id: &str, phone: &str, building: &str, floor: &str) -> Value {
        with(card(id, "Hospital X - Secretaría", "SECRETARÍA", &[phone]), "/location", json!({ "building": building, "floor": floor }))
    }

    /// The first import names what the second one names, and both keep the first row's placement.
    #[test]
    fn rows_of_one_file_joined_by_name_and_service_name_the_placement_they_lose_and_the_second_import_says_the_same() {
        let rows = [secretariat("cnt_csv_0000", "111", "A", "1"), secretariat("cnt_csv_0001", "222", "B", "2")];

        let first_conflicts = detect_conflicts(&[], &rows);
        let first = merge(vec![], &rows, &[]);
        let second_conflicts = detect_conflicts(first.contacts["records"].as_array().unwrap(), &rows);
        let second = merge_imported_records(&first.contacts, &rows, "Marta", NOW, &HashMap::new()).unwrap();

        assert_eq!((counts(&first), record_count(&first)), ((1, 1, 0), 1));
        assert_eq!(first.contacts["records"][0]["location"], json!({ "building": "A", "floor": "1" }));
        for (conflicts, source) in [(&first_conflicts, "import"), (&second_conflicts, "existing")] {
            assert_eq!(conflicts.len(), 1);
            assert_eq!((conflicts[0]["recordIndex"].clone(), conflicts[0]["matchingRecordSource"].clone()), (json!(1), json!(source)));
            assert_eq!(conflicts[0]["conflictType"], "name-service-match");
            assert_eq!(conflicts[0]["differingFields"], json!(["building", "floor"]));
        }
        assert_eq!(second.contacts["records"], first.contacts["records"]);
    }

    #[test]
    fn rows_of_one_file_joined_by_name_and_service_that_differ_only_in_phones_are_no_conflict() {
        let rows = [secretariat("cnt_csv_0000", "111", "A", "1"), secretariat("cnt_csv_0001", "222", "A", "1")];

        assert!(detect_conflicts(&[], &rows).is_empty());
    }

    #[test]
    fn a_third_row_is_compared_with_what_the_earlier_rows_already_gave() {
        let blank = with(card("cnt_csv_0000", "Hospital X - Secretaría", "SECRETARÍA", &["111"]), "/location", json!({ "building": "A" }));
        let rows = [blank, secretariat("cnt_csv_0001", "222", "A", "1"), secretariat("cnt_csv_0002", "333", "A", "2")];

        let conflicts = detect_conflicts(&[], &rows);

        assert_eq!(conflicts.len(), 1);
        assert_eq!((conflicts[0]["recordIndex"].clone(), conflicts[0]["differingFields"].clone()), (json!(2), json!(["floor"])));
    }

    /// The row's name differs from the first row's, so the merge joins it by phones and
    /// never indexes its own name and service: the third row is a new card, not a join.
    #[test]
    fn a_row_joined_by_phones_does_not_make_a_later_row_join_it_by_name_and_service() {
        let first = with(card("cnt_csv_0000", "Alfa", "SECRETARÍA", &["111"]), "/location", json!({ "building": "A" }));
        let joined_by_phones = with(card("cnt_csv_0001", "Beta", "SECRETARÍA", &["111"]), "/location", json!({ "building": "A" }));
        let later = with(card("cnt_csv_0002", "Beta", "SECRETARÍA", &["222"]), "/location", json!({ "building": "B" }));
        let rows = [first, joined_by_phones, later];

        let conflicts = detect_conflicts(&[], &rows);
        let outcome = merge(vec![], &rows, &[]);

        // The second row loses its name to the first one, which the preview names; the third row joins nothing.
        assert_eq!(conflicts.iter().map(|conflict| (conflict["recordIndex"].clone(), conflict["differingFields"].clone())).collect::<Vec<_>>(), [(json!(1), json!(["displayName"]))]);
        assert_eq!((outcome.created_count, record_count(&outcome)), (2, 2));
    }

    /// Accepted: rows sharing the whole phone set are labelled by the name-service key in
    /// the first import (the stored card does not exist yet) and by the phone key in the second.
    #[test]
    fn rows_sharing_every_phone_and_differing_in_placement_change_label_between_the_first_and_second_import() {
        let rows = [secretariat("cnt_csv_0000", "111", "A", "1"), secretariat("cnt_csv_0001", "111", "B", "2")];

        let first_conflicts = detect_conflicts(&[], &rows);
        let first = merge(vec![], &rows, &[]);
        let second_conflicts = detect_conflicts(first.contacts["records"].as_array().unwrap(), &rows);

        assert_eq!((first_conflicts.len(), second_conflicts.len()), (1, 1));
        assert_eq!((first_conflicts[0]["conflictType"].clone(), second_conflicts[0]["conflictType"].clone()), (json!("name-service-match"), json!("phone-match")));
        for conflict in [&first_conflicts[0], &second_conflicts[0]] {
            assert_eq!((conflict["recordIndex"].clone(), conflict["differingFields"].clone()), (json!(1), json!(["building", "floor"])));
        }
    }

    fn in_department(record: Value, department: &str) -> Value {
        if department.is_empty() { record } else { with(record, "/organization/department", json!(department)) }
    }

    #[test]
    fn one_role_in_two_departments_stays_two_contacts_in_a_file_and_against_a_stored_card() {
        let secretariat = |id: &str, department: &str, phone: &str| in_department(card(id, "Secretaría", "SECRETARÍA", &[phone]), department);

        let within_file = merge(vec![], &[secretariat("cnt_csv_0000", "Cardiología", "111"), secretariat("cnt_csv_0001", "Neumología", "222")], &[]);
        let against_stored = merge(vec![secretariat("cnt_old", "Cardiología", "111")], &[secretariat("cnt_csv_0000", "Neumología", "222")], &[]);

        assert_eq!((within_file.created_count, record_count(&within_file)), (2, 2));
        assert_eq!((against_stored.created_count, record_count(&against_stored)), (1, 2));
    }

    #[test]
    fn the_same_department_joins_whatever_its_case_and_accents() {
        let stored = in_department(card("cnt_old", "Secretaría", "SECRETARÍA", &["111"]), "Cardiología");
        let incoming = in_department(card("cnt_csv_0000", "Secretaría", "SECRETARÍA", &["222"]), "CARDIOLOGIA");

        let outcome = merge(vec![stored], &[incoming], &[]);

        assert_eq!((outcome.created_count, record_count(&outcome)), (0, 1));
        assert_eq!(phone_numbers(&outcome, 0), ["111", "222"]);
    }

    fn department_of(outcome: &MergeOutcome, index: usize) -> String {
        outcome.contacts["records"][index]["organization"]["department"].as_str().unwrap_or_default().to_owned()
    }

    fn secretariat_in(id: &str, department: &str, phones: &[&str]) -> Value {
        in_department(card(id, "Secretaría", "SECRETARÍA", phones), department)
    }

    #[test]
    fn combining_writes_the_canonical_department_over_a_stored_one_that_differs_only_in_case_and_accents() {
        let stored = secretariat_in("cnt_old", "QUIROFANOS", &["111"]);
        let incoming = secretariat_in("cnt_csv_0000", "Quirófanos", &["222"]);

        let outcome = merge(vec![stored], &[incoming], &[]);

        assert_eq!((record_count(&outcome), department_of(&outcome, 0)), (1, "Quirófanos".to_owned()));
    }

    #[test]
    fn a_department_that_differs_only_in_case_is_no_conflict_and_is_still_written_canonical() {
        let stored = secretariat_in("cnt_old", "QUIRÓFANOS", &["111"]);
        let incoming = secretariat_in("cnt_csv_0000", "Quirófanos", &["111"]);

        assert!(detect_conflicts(std::slice::from_ref(&stored), std::slice::from_ref(&incoming)).is_empty());
        let outcome = merge(vec![stored], &[incoming], &[]);

        assert_eq!((counts(&outcome), department_of(&outcome, 0)), ((0, 1, 0), "Quirófanos".to_owned()));
    }

    #[test]
    fn a_canonical_department_already_stored_leaves_the_row_unchanged() {
        let stored = secretariat_in("cnt_old", "Quirófanos", &["111"]);
        let incoming = secretariat_in("cnt_csv_0000", "QUIRÓFANOS", &["111"]);

        let outcome = merge(vec![stored], &[incoming], &[]);

        assert_eq!((counts(&outcome), department_of(&outcome, 0)), ((0, 0, 1), "Quirófanos".to_owned()));
    }

    #[test]
    fn the_accented_writing_wins_over_one_that_lost_its_accents() {
        let stored = secretariat_in("cnt_old", "QUIRÓFANOS", &["111"]);
        let incoming = secretariat_in("cnt_csv_0000", "Quirofanos", &["222"]);

        assert_eq!(department_of(&merge(vec![stored], &[incoming], &[]), 0), "Quirófanos");
    }

    #[test]
    fn a_genuinely_different_department_keeps_the_stored_one_and_still_conflicts() {
        let stored = with(secretariat_in("cnt_old", "CARDIOLOGÍA", &["111"]), "/externalId", json!("same"));
        let incoming = with(secretariat_in("cnt_csv_0000", "Neumología", &["111"]), "/externalId", json!("same"));

        assert_eq!(detect_conflicts(std::slice::from_ref(&stored), std::slice::from_ref(&incoming)).len(), 1);
        assert_eq!(department_of(&merge(vec![stored], &[incoming], &[]), 0), "CARDIOLOGÍA");
    }

    #[test]
    fn a_new_card_gets_the_canonical_department() {
        let outcome = merge(vec![], &[secretariat_in("cnt_csv_0000", "QUIRÓFANOS Y sala", &["111"])], &[]);

        assert_eq!(department_of(&outcome, 0), "Quirófanos y Sala");
    }

    #[test]
    fn a_department_filled_into_a_gap_is_canonical() {
        let stored = secretariat_in("cnt_old", "", &["111"]);
        let incoming = with(secretariat_in("cnt_csv_0000", "", &["111"]), "/organization/department", json!("ADMISIÓN CENTRAL"));
        let stored = with(stored, "/externalId", json!("same"));
        let incoming = with(incoming, "/externalId", json!("same"));

        assert_eq!(department_of(&merge(vec![stored], &[incoming], &[]), 0), "Admisión Central");
    }

    #[test]
    fn overwriting_writes_the_canonical_department() {
        let stored = with(secretariat_in("cnt_old", "QUIROFANOS", &["111"]), "/externalId", json!("same"));
        let incoming = with(secretariat_in("cnt_csv_0000", "QUIRÓFANOS", &["222"]), "/externalId", json!("same"));

        let outcome = merge(vec![stored], &[incoming], &[(0, MergePolicy::Overwrite)]);

        assert_eq!(department_of(&outcome, 0), "Quirófanos");
    }

    #[test]
    fn skipping_leaves_the_stored_department_as_written() {
        let stored = with(secretariat_in("cnt_old", "QUIROFANOS", &["111"]), "/externalId", json!("same"));
        let incoming = with(secretariat_in("cnt_csv_0000", "Quirófanos", &["222"]), "/externalId", json!("same"));

        let outcome = merge(vec![stored], &[incoming], &[(0, MergePolicy::Skip)]);

        assert_eq!(department_of(&outcome, 0), "QUIROFANOS");
    }

    /// Imports `rows` over `stored` and returns what is stored afterwards.
    fn stored_after(stored: Vec<Value>, rows: &[Value]) -> (Vec<Value>, (usize, usize, usize)) {
        let outcome = merge(stored, rows, &[]);
        (outcome.contacts["records"].as_array().unwrap().clone(), counts(&outcome))
    }

    #[test]
    fn a_stored_department_that_is_already_canonical_is_never_rewritten_by_another_writing() {
        let mut stored = vec![secretariat_in("cnt_old", "UVI Pediátrica", &["111"])];
        let mut updated = Vec::new();
        for department in ["UVI PEDIÁTRICA", "UVI Pediátrica", "UVI PEDIÁTRICA", "UVI Pediátrica"] {
            let (records, (_, changed, _)) = stored_after(stored, &[secretariat_in("cnt_csv_0000", department, &["111"])]);
            updated.push(changed);
            stored = records;
        }

        assert_eq!((updated, stored[0]["organization"]["department"].clone()), (vec![0, 0, 0, 0], json!("UVI Pediátrica")));
    }

    #[test]
    fn two_rows_of_one_file_writing_a_department_differently_settle_it_for_good() {
        let rows = [secretariat_in("cnt_csv_0000", "SALA ABC", &["111"]), secretariat_in("cnt_csv_0001", "Sala ABC", &["111"])];
        let (first, _) = stored_after(vec![], &rows);

        let (second, counts) = stored_after(first.clone(), &rows);

        assert_eq!((counts, second), ((0, 0, 2), first));
    }

    #[test]
    fn a_department_in_two_unicode_forms_of_one_accent_is_left_as_stored() {
        let composed = "UVI Pedi\u{e1}trica";
        let decomposed = "UVI Pedia\u{301}trica";
        for (stored, incoming) in [(composed, decomposed), (decomposed, composed)] {
            let (records, counts) = stored_after(vec![secretariat_in("cnt_old", stored, &["111"])], &[secretariat_in("cnt_csv_0000", incoming, &["111"])]);

            assert_eq!((counts, records[0]["organization"]["department"].as_str().unwrap()), ((0, 0, 1), stored));
        }
    }

    #[test]
    fn rows_whose_departments_differ_only_in_inner_spaces_join_one_card() {
        let row = |id: &str, name: &str, department: &str| in_department(card(id, name, "SECRETARÍA", &["111"]), department);

        let outcome = merge(vec![], &[row("cnt_csv_0000", "Ana", "Planta  2"), row("cnt_csv_0001", "Luis", "Planta  2")], &[]);

        assert_eq!((outcome.created_count, record_count(&outcome)), (1, 1));
    }

    #[test]
    fn a_row_with_the_stored_department_spelled_with_two_spaces_still_joins_the_stored_card() {
        let row = |id: &str, name: &str, department: &str| in_department(card(id, name, "SECRETARÍA", &["111"]), department);

        let outcome = merge(vec![row("cnt_old", "Ana", "Planta  2")], &[row("cnt_csv_0000", "Luis", "Planta  2")], &[]);

        assert_eq!(outcome.created_count, 0);
    }

    #[test]
    fn a_row_that_only_gives_a_stored_card_its_accents_still_leads_a_later_row_to_that_card() {
        let stored = vec![card("cnt_old", "Ana", "SECRETARÍA", &["111"])];
        let stored = vec![in_department(stored[0].clone(), "Quirofanos")];
        let rows = [secretariat_named("cnt_csv_0000", "Ana", "Quirófanos"), secretariat_named("cnt_csv_0001", "Luis", "Quirófanos")];

        let (_, reaching) = detect_conflicts_reaching(&stored, &rows);
        let outcome = merge(stored, &rows, &[]);

        let merged_reaching: Vec<Option<usize>> = outcome.trace.iter().map(|(reached, _)| *reached).collect();
        assert_eq!((outcome.created_count, merged_reaching), (0, reaching));
    }

    fn secretariat_named(id: &str, name: &str, department: &str) -> Value {
        in_department(card(id, name, "SECRETARÍA", &["111"]), department)
    }

    #[test]
    fn a_shouted_writing_gives_a_stored_acronym_card_only_its_accents() {
        let mut stored = vec![secretariat_in("cnt_old", "UVI Pediatrica", &["111"])];
        let mut writings = Vec::new();
        for _ in 0..2 {
            let (records, counts) = stored_after(stored, &[secretariat_in("cnt_csv_0000", "UVI PEDIÁTRICA", &["111"])]);
            writings.push((records[0]["organization"]["department"].as_str().unwrap().to_owned(), counts.1));
            stored = records;
        }

        assert_eq!(writings, [("UVI Pediátrica".to_owned(), 1), ("UVI Pediátrica".to_owned(), 0)]);
    }

    #[test]
    fn an_empty_department_matches_only_an_empty_one() {
        let secretariat = |id: &str, department: &str, phone: &str| in_department(card(id, "Secretaría", "SECRETARÍA", &[phone]), department);

        let both_empty = merge(vec![secretariat("cnt_old", "", "111")], &[secretariat("cnt_csv_0000", "", "222")], &[]);
        let stored_empty = merge(vec![secretariat("cnt_old", "", "111")], &[secretariat("cnt_csv_0000", "Cardiología", "222")], &[]);
        let incoming_empty = merge(vec![secretariat("cnt_old", "Cardiología", "111")], &[secretariat("cnt_csv_0000", "", "222")], &[]);

        assert_eq!((both_empty.created_count, record_count(&both_empty)), (0, 1));
        assert_eq!(stored_empty.created_count, 1);
        assert_eq!(incoming_empty.created_count, 1);
    }

    #[test]
    fn a_name_and_service_match_names_the_building_and_floor_that_differ_and_keeps_the_stored_ones() {
        let stored = with(card("cnt_old", "Hospital X - Secretaría", "SECRETARÍA", &["111"]), "/location", json!({ "building": "A", "floor": "1" }));
        let incoming = with(card("cnt_csv_0001", "Hospital X - Secretaría", "SECRETARÍA", &["222"]), "/location", json!({ "building": "B", "floor": "2" }));

        let conflicts = detect_conflicts(std::slice::from_ref(&stored), std::slice::from_ref(&incoming));
        let outcome = merge(vec![stored], &[incoming], &[]);

        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0]["conflictType"], "name-service-match");
        assert_eq!(conflicts[0]["conflictReasonKey"], "conflict_reason.name_service");
        assert_eq!(conflicts[0]["differingFields"], json!(["building", "floor"]));
        assert!(conflicts[0].get("matchingFieldValue").is_none());
        assert_eq!(outcome.contacts["records"][0]["location"], json!({ "building": "A", "floor": "1" }));
        assert_eq!(phone_numbers(&outcome, 0), ["111", "222"]);
    }

    #[test]
    fn the_name_and_service_key_comes_last_and_only_with_a_name_a_service_and_phones() {
        let with_service = |record: Value| with(record, "/organization/service", json!(" Secretaría "));

        assert_eq!(
            stable_merge_keys(&with_service(record("a", "Ana Pérez", "922"))),
            vec!["person|uci|secretaría||phones:922", "name:ana perez|phones:922", "name-service:ana perez|service:secretaria|department:uci"]
        );
        assert_eq!(stable_merge_keys(&with_service(record("a", "Facultativo/a", "922"))).len(), 1);
        assert_eq!(stable_merge_keys(&with_service(record("a", "Ana", "922"))).iter().filter(|key| key.contains("|service:")).count(), 1);
        assert!(stable_merge_keys(&with(with_service(record("a", "Ana", "922")), "/contactMethods/phones", json!([]))).is_empty());
        assert!(stable_merge_keys(&with(record("a", "Ana", "922"), "/organization/service", json!("  "))).iter().all(|key| !key.contains("|service:")));
    }

    fn agenda_fixture(first_row: usize, reversed: bool) -> Vec<Value> {
        let mut rows = vec![("ANTICOAGULACIÓN", vec!["79425", "70319"]), ("COAGULACIÓN", vec!["79425"]), ("URGENCIAS", vec!["222", "223"])];
        if reversed {
            rows.reverse();
        }
        rows.iter()
            .enumerate()
            .map(|(offset, (name, phones))| agenda_record(&format!("cnt_csv_{offset:04}"), &format!("a-{}-{name}", first_row + offset), name, "other", Some("A"), phones))
            .collect()
    }

    #[test]
    fn importing_the_same_rows_again_creates_nothing_even_when_their_type_department_and_position_changed() {
        let first = merge(vec![], &agenda_fixture(1, false), &[]);
        let changed: Vec<Value> = agenda_fixture(7, true).into_iter().map(|record| with(with(record, "/type", json!("service")), "/organization/department", json!("B"))).collect();

        let second = merge_imported_records(&first.contacts, &changed, "Marta", NOW, &(0..3).map(|index| (index, MergePolicy::Overwrite)).collect()).unwrap();

        assert_eq!(counts(&first), (3, 0, 0));
        assert_eq!((second.created_count, second.contacts["records"].as_array().unwrap().len()), (0, 3));
    }

    /// Accepted: inside one file the later row replaces the earlier one when
    /// both share a name and a phone set, whatever their type or department.
    #[test]
    fn two_rows_of_one_file_with_the_same_name_and_phones_become_one_contact() {
        let earlier = agenda_record("cnt_csv_0000", "a-1-x", "URGENCIAS", "service", Some("A"), &["222"]);
        let later = agenda_record("cnt_csv_0001", "b-2-x", "Urgencias", "other", Some("B"), &["222"]);

        let outcome = merge(vec![], &[earlier, later], &[(1, MergePolicy::Overwrite)]);

        assert_eq!((outcome.created_count, outcome.updated_count), (1, 1));
        assert_eq!(outcome.contacts["records"][0]["type"], "other");
    }

    #[test]
    fn rows_inserted_on_top_and_reordered_still_match_the_stored_contacts() {
        let stored: Vec<Value> = agenda_fixture(1, false)
            .into_iter()
            .map(|record| with(with(record, "/type", json!("service")), "/organization", json!({ "service": "legacy" })))
            .collect();
        let moved = agenda_fixture(7, true);

        let outcome = merge(stored, &moved, &moved.iter().enumerate().map(|(index, _)| (index, MergePolicy::Overwrite)).collect::<Vec<_>>());

        assert_eq!(outcome.created_count, 0);
        assert_eq!(outcome.contacts["records"].as_array().unwrap().len(), 3);
    }
}
