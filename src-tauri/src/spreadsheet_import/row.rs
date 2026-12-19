//! The flat import row every sheet parser produces.
//!
//! It mirrors the normalized CSV template: one string per template column, plus
//! the structured phone and pager lists a spreadsheet row can carry beyond the
//! template's two phone slots.

use serde_json::{Map, Value};

macro_rules! import_row {
    ($($field:ident => $key:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Default, PartialEq, Eq)]
        pub struct ImportRow {
            $(pub $field: String,)+
            /// Every phone of the row. `None` for rows that only fill the
            /// template's phone slots; such rows are never merged.
            pub phones: Option<Vec<PhoneEntry>>,
            pub beepers: Option<Vec<BeeperEntry>>,
            /// External ids of the rows merged into this one.
            pub merged_source_ids: Option<Vec<String>>,
        }

        impl ImportRow {
            fn template_columns(&self) -> Vec<(&'static str, &str)> {
                vec![$(($key, self.$field.as_str())),+]
            }
        }
    };
}

import_row! {
    external_id => "externalId",
    record_type => "type",
    display_name => "displayName",
    first_name => "firstName",
    last_name => "lastName",
    area => "area",
    department => "department",
    service => "service",
    specialty => "specialty",
    role => "role",
    schedule => "schedule",
    building => "building",
    floor => "floor",
    room => "room",
    location_center => "locationCenter",
    location_text => "locationText",
    sector => "sector",
    section => "section",
    phone1_label => "phone1Label",
    phone1_number => "phone1Number",
    phone1_extension => "phone1Extension",
    phone1_kind => "phone1Kind",
    phone1_is_primary => "phone1IsPrimary",
    phone1_confidential => "phone1Confidential",
    phone1_no_patient_sharing => "phone1NoPatientSharing",
    phone1_notes => "phone1Notes",
    phone2_label => "phone2Label",
    phone2_number => "phone2Number",
    phone2_extension => "phone2Extension",
    phone2_kind => "phone2Kind",
    phone2_is_primary => "phone2IsPrimary",
    phone2_confidential => "phone2Confidential",
    phone2_no_patient_sharing => "phone2NoPatientSharing",
    phone2_notes => "phone2Notes",
    email1 => "email1",
    email1_label => "email1Label",
    email1_is_primary => "email1IsPrimary",
    email2 => "email2",
    email2_label => "email2Label",
    email2_is_primary => "email2IsPrimary",
    social1_platform => "social1Platform",
    social1_handle => "social1Handle",
    social1_url => "social1Url",
    social1_label => "social1Label",
    social1_is_primary => "social1IsPrimary",
    social2_platform => "social2Platform",
    social2_handle => "social2Handle",
    social2_url => "social2Url",
    social2_label => "social2Label",
    social2_is_primary => "social2IsPrimary",
    tags => "tags",
    aliases => "aliases",
    notes => "notes",
    status => "status",
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PhoneEntry {
    pub number: String,
    pub label: String,
    pub kind: &'static str,
    pub is_primary: bool,
    pub confidential: bool,
    pub no_patient_sharing: bool,
    /// Set once the same number was found on a second row and folded in.
    pub is_merged_duplicate: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BeeperEntry {
    pub number: String,
}

fn json_string(value: &str) -> String {
    Value::from(value).to_string()
}

pub fn flag(value: bool) -> String {
    value.to_string()
}

impl PhoneEntry {
    /// Key order and the `externalNumbers` of a merged entry follow the JSON
    /// the Electron importer stored in the `phones` column.
    fn to_json_text(&self) -> String {
        format!(
            "{{\"number\":{},\"label\":{},\"kind\":{},\"isPrimary\":{},\"confidential\":{},\"noPatientSharing\":{}{}}}",
            json_string(&self.number),
            json_string(&self.label),
            json_string(self.kind),
            self.is_primary,
            self.confidential,
            self.no_patient_sharing,
            if self.is_merged_duplicate { ",\"externalNumbers\":[]" } else { "" },
        )
    }
}

fn json_array_text<T>(items: &[T], item_text: impl Fn(&T) -> String) -> String {
    format!("[{}]", items.iter().map(item_text).collect::<Vec<_>>().join(","))
}

impl ImportRow {
    /// The row as the flat string record the import preview consumes; the
    /// structured lists travel as JSON text in their own columns.
    pub fn to_json(&self) -> Value {
        let mut record: Map<String, Value> = self.template_columns().into_iter().map(|(key, value)| (key.to_owned(), Value::from(value))).collect();
        let mut insert_list = |key: &str, text: Option<String>| {
            if let Some(text) = text {
                record.insert(key.to_owned(), Value::from(text));
            }
        };

        insert_list("phones", self.phones.as_deref().map(|phones| json_array_text(phones, PhoneEntry::to_json_text)));
        insert_list("beepers", self.beepers.as_deref().map(|beepers| json_array_text(beepers, |beeper| format!("{{\"number\":{}}}", json_string(&beeper.number)))));
        insert_list("mergedSourceIds", self.merged_source_ids.as_deref().map(|ids| json_array_text(ids, |id| json_string(id))));

        Value::Object(record)
    }
}

/// Joins the slugs of `parts` into an id that is stable across imports. An
/// empty part contributes the slug fallback `sheet`, as it always has: changing
/// that would change the ids of rows already imported.
pub fn build_stable_external_id(parts: &[&str]) -> String {
    parts.iter().map(|part| super::text::normalize_ascii(part)).collect::<Vec<_>>().join("-")
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::spreadsheet_import::test_support::inputs_differing_from_electron;

    const NONE: Vec<String> = Vec::new();

    #[test]
    fn build_stable_external_id_matches_electron() {
        assert_eq!(inputs_differing_from_electron("buildStableExternalId", |input| json!(build_stable_external_id(&input.split('|').collect::<Vec<_>>()))), NONE);
    }
}
