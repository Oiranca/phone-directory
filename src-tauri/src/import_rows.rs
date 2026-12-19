//! Turns normalized import rows (one map of template column to cell per row)
//! into validated contact records and the row-level part of the import preview.
//!
//! Any tabular source reduces to these rows. Besides the template columns, a
//! row from a spreadsheet may carry its full phone list, its pager codes and
//! the ids of the rows merged into it as JSON text in the `phones`, `beepers`
//! and `mergedSourceIds` columns.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Map, Value};

use crate::{
    contacts_settings::{is_ecmascript_whitespace, validated_record},
    json_import::{dedupe_phones, label_phones_sequentially},
};

pub(crate) type ImportRow = HashMap<String, String>;

/// The records the valid rows produced, and the preview fields that depend
/// only on the file. Counts that depend on the stored contacts are filled in later.
pub(crate) struct ParsedRows {
    pub records: Vec<Value>,
    pub preview: Value,
    /// Pager records the file carries beside its contacts; only workbooks with
    /// pager sheets have any.
    pub beepers: Vec<Value>,
}

pub(crate) const RECORD_TYPES: [&str; 8] = ["person", "service", "department", "control", "supervision", "room", "external-center", "other"];
pub(crate) const AREAS: [&str; 4] = ["sanitaria-asistencial", "gestion-administracion", "especialidades", "otros"];
const SOCIAL_PLATFORMS: [&str; 8] = ["instagram", "twitter", "facebook", "linkedin", "youtube", "tiktok", "web", "other"];
const PHONE_KINDS: [&str; 6] = ["internal", "external", "mobile", "fax", "corporativo", "other"];
const STATUSES: [&str; 2] = ["active", "inactive"];
const MAX_PREVIEW_DETAILS: usize = 100;
const HEALTH_CENTERS_PREFIX: &str = "centros-de-salud-";
const INVALID_RECORD: &str = "La fila no se pudo convertir en un registro válido.";

pub(crate) fn js_trim(value: &str) -> &str {
    value.trim_matches(is_ecmascript_whitespace)
}

/// One spreadsheet row being read, with the warnings it has raised so far.
struct RowReader<'a> {
    row: &'a ImportRow,
    row_number: usize,
    display_name: Option<String>,
    warnings: Vec<Value>,
}

impl RowReader<'_> {
    fn cell(&self, column: &str) -> Option<String> {
        self.row.get(column).map(|value| js_trim(value)).filter(|value| !value.is_empty()).map(str::to_owned)
    }

    fn lowered(&self, column: &str) -> Option<String> {
        self.cell(column).map(|value| value.to_lowercase())
    }

    fn flag(&self, column: &str) -> bool {
        self.lowered(column).as_deref() == Some("true")
    }

    fn warn(&mut self, message: String) {
        let mut warning = json!({ "rowNumber": self.row_number, "message": message });
        set_optional(&mut warning, "displayName", self.display_name.clone());
        self.warnings.push(warning);
    }

    fn warning_messages(&self) -> Option<Vec<Value>> {
        (!self.warnings.is_empty()).then(|| self.warnings.iter().map(|warning| warning["message"].clone()).collect())
    }

    /// The `|`-separated values of a cell without case-insensitive repeats.
    fn list(&mut self, column: &str, consolidated: &str) -> Vec<String> {
        let raw = self.row.get(column).cloned().unwrap_or_default();
        let mut seen = HashSet::new();
        let values: Vec<String> = raw.split('|').map(js_trim).filter(|part| !part.is_empty() && seen.insert(part.to_lowercase())).map(str::to_owned).collect();
        if raw.contains('|') && values.len() != raw.split('|').filter(|part| !part.is_empty()).count() {
            self.warn(consolidated.to_owned());
        }
        values
    }

    /// Keeps only the first entry marked primary. An entry is never promoted:
    /// "primary" stays a choice the user makes on the contact form.
    fn keep_single_primary(&mut self, entries: &mut [Value], warning: &str) {
        let mut primaries = entries.iter_mut().filter(|entry| entry["isPrimary"] == Value::Bool(true));
        primaries.next();
        let extras: Vec<&mut Value> = primaries.collect();
        if extras.is_empty() {
            return;
        }
        for entry in extras {
            entry["isPrimary"] = Value::Bool(false);
        }
        self.warn(warning.to_owned());
    }

    /// Phones of the structured `phones` column: every valid entry, however
    /// many. `None` when the row has no such list and uses the two phone slots.
    fn listed_phones(&self) -> Option<Vec<Value>> {
        let listed: Value = serde_json::from_str(&self.cell("phones")?).ok()?;
        let phones: Vec<Value> = listed
            .as_array()?
            .iter()
            .filter(|entry| is_listed_phone(entry))
            .enumerate()
            .map(|(index, entry)| {
                let kind = entry["kind"].as_str().filter(|kind| PHONE_KINDS.contains(kind)).unwrap_or("internal");
                let mut phone = json!({
                    "id": format!("ph_{}_{}", self.row_number, index + 1),
                    "number": entry["number"],
                    "kind": kind,
                    "isPrimary": entry["isPrimary"],
                    "confidential": entry["confidential"],
                    "noPatientSharing": entry["noPatientSharing"],
                });
                for field in ["label", "extension", "notes"] {
                    set_optional(&mut phone, field, entry[field].as_str().filter(|value| !value.is_empty()).map(str::to_owned));
                }
                if let Some(external_numbers) = entry.get("externalNumbers") {
                    phone["externalNumbers"] = external_numbers.clone();
                }
                phone
            })
            .collect();
        (!phones.is_empty()).then_some(phones)
    }

    fn slot_phones(&mut self) -> Vec<Value> {
        let mut phones = Vec::new();
        for prefix in ["phone1", "phone2"] {
            let Some(number) = self.cell(&format!("{prefix}Number")) else { continue };
            let raw_kind = self.lowered(&format!("{prefix}Kind"));
            let mut kind = raw_kind.clone().unwrap_or_else(|| "other".to_owned());
            if !PHONE_KINDS.contains(&kind.as_str()) {
                self.warn(format!("El tipo de teléfono \"{}\" no está soportado y se normalizó como \"other\".", raw_kind.unwrap_or_default()));
                kind = "other".to_owned();
            }
            let mut phone = json!({
                "id": format!("ph_{}_{}", self.row_number, phones.len() + 1),
                "number": number,
                "kind": kind,
                "isPrimary": self.flag(&format!("{prefix}IsPrimary")),
                "confidential": self.flag(&format!("{prefix}Confidential")),
                "noPatientSharing": self.flag(&format!("{prefix}NoPatientSharing")),
            });
            for (field, column) in [("label", "Label"), ("extension", "Extension"), ("notes", "Notes")] {
                set_optional(&mut phone, field, self.cell(&format!("{prefix}{column}")));
            }
            phones.push(phone);
        }
        phones
    }

    fn phones(&mut self) -> Vec<Value> {
        let phones = match self.listed_phones() {
            Some(phones) => phones,
            None => self.slot_phones(),
        };
        let mut phones = dedupe_phones(phones);
        label_phones_sequentially(&mut phones);
        self.keep_single_primary(&mut phones, "Se marcaron varios teléfonos como principales. Solo el primero se conservará como principal.");
        phones
    }

    /// Pager codes of the structured `beepers` column.
    fn beepers(&mut self) -> Vec<Value> {
        let Some(text) = self.cell("beepers") else { return Vec::new() };
        let Ok(listed) = serde_json::from_str::<Value>(&text) else {
            self.warn("El campo de buscas no se pudo interpretar y se omitió.".to_owned());
            return Vec::new();
        };
        let Some(entries) = listed.as_array() else { return Vec::new() };
        let valid: Vec<&Value> = entries.iter().filter(|entry| is_listed_beeper(entry)).collect();
        if valid.len() != entries.len() {
            self.warn("Se descartaron uno o más buscas con formato inválido.".to_owned());
        }
        valid
            .into_iter()
            .map(|entry| {
                let mut beeper = json!({ "number": entry["number"] });
                set_optional(&mut beeper, "label", entry["label"].as_str().filter(|label| !label.is_empty()).map(str::to_owned));
                beeper
            })
            .collect()
    }

    /// Ids of the rows merged into this one, from the `mergedSourceIds` column.
    fn merged_source_ids(&self) -> Vec<Value> {
        let listed = self.row.get("mergedSourceIds").and_then(|text| serde_json::from_str::<Value>(text).ok());
        listed.as_ref().and_then(Value::as_array).map(|ids| ids.iter().filter(|id| id.is_string()).cloned().collect()).unwrap_or_default()
    }

    fn emails(&mut self) -> Vec<Value> {
        let mut emails = Vec::new();
        for prefix in ["email1", "email2"] {
            let Some(address) = self.cell(prefix) else { continue };
            let mut email = json!({
                "id": format!("em_{}_{}", self.row_number, emails.len() + 1),
                "address": address,
                "isPrimary": self.flag(&format!("{prefix}IsPrimary")),
            });
            set_optional(&mut email, "label", self.cell(&format!("{prefix}Label")));
            emails.push(email);
        }
        self.keep_single_primary(&mut emails, "Se marcaron varios correos como principales. Solo el primero se conservará como principal.");
        emails
    }

    fn socials(&mut self) -> Vec<Value> {
        let mut socials = Vec::new();
        for prefix in ["social1", "social2"] {
            let raw_platform = self.lowered(&format!("{prefix}Platform"));
            let handle = self.cell(&format!("{prefix}Handle"));
            let url = self.cell(&format!("{prefix}Url"));
            if handle.is_none() && url.is_none() {
                if let Some(platform) = raw_platform {
                    self.warn(format!("La entrada de red social \"{platform}\" no tiene handle ni URL y se omitirá."));
                }
                continue;
            }
            let recognized = raw_platform.as_deref().is_none_or(|platform| SOCIAL_PLATFORMS.contains(&platform));
            if !recognized {
                self.warn(format!("La plataforma social \"{}\" no está reconocida y se normalizó como \"other\".", raw_platform.clone().unwrap_or_default()));
            }
            let mut social = json!({
                "id": format!("soc_{}_{}", self.row_number, socials.len() + 1),
                "platform": raw_platform.filter(|_| recognized).unwrap_or_else(|| "other".to_owned()),
                "isPrimary": self.flag(&format!("{prefix}IsPrimary")),
            });
            set_optional(&mut social, "handle", handle);
            set_optional(&mut social, "url", url);
            set_optional(&mut social, "label", self.cell(&format!("{prefix}Label")));
            socials.push(social);
        }
        self.keep_single_primary(&mut socials, "Se marcaron varias redes sociales como principales. Solo la primera se conservará como principal.");
        socials
    }

    fn fields(&self, columns: &[(&str, &str)]) -> Map<String, Value> {
        columns.iter().filter_map(|(field, column)| self.cell(column).map(|value| ((*field).to_owned(), Value::String(value)))).collect()
    }
}

fn is_optional_string(value: &Value) -> bool {
    value.is_null() || value.is_string()
}

/// A phone entry of the `phones` column with every field of the right type.
fn is_listed_phone(entry: &Value) -> bool {
    let is_external_number = |number: &Value| number["number"].is_string() && number["confidential"].is_boolean() && number["noPatientSharing"].is_boolean();

    entry.is_object()
        && ["number", "label", "kind"].iter().all(|field| entry[*field].is_string())
        && ["isPrimary", "confidential", "noPatientSharing"].iter().all(|field| entry[*field].is_boolean())
        && is_optional_string(&entry["extension"])
        && (entry["externalNumbers"].is_null() || entry["externalNumbers"].as_array().is_some_and(|numbers| numbers.iter().all(is_external_number)))
}

fn is_listed_beeper(entry: &Value) -> bool {
    entry.is_object() && entry["number"].is_string() && is_optional_string(&entry["label"])
}

fn set_optional(target: &mut Value, field: &str, value: Option<String>) {
    if let Some(value) = value {
        target[field] = Value::String(value);
    }
}

/// Where an imported row came from, read back from its `sheet-row` external id.
fn source_of(external_id: &str) -> Value {
    if let Some(sheet_row) = external_id.strip_prefix(HEALTH_CENTERS_PREFIX) {
        return json!({ "externalId": external_id, "sheetSlug": "centros-de-salud", "sheetRow": sheet_row });
    }
    let mut source = json!({ "externalId": external_id });
    if let Some((sheet_slug, sheet_row)) = external_id.rsplit_once('-') {
        for (field, value) in [("sheetSlug", sheet_slug), ("sheetRow", sheet_row)] {
            if !value.is_empty() {
                source[field] = Value::String(value.to_owned());
            }
        }
    }
    source
}

fn counts_by(records: &[Value], pointer: &str) -> Value {
    let mut counts = Map::new();
    for value in records.iter().filter_map(|record| record.pointer(pointer).and_then(Value::as_str)) {
        let count = counts.get(value).and_then(Value::as_u64).unwrap_or(0);
        counts.insert(value.to_owned(), Value::from(count + 1));
    }
    Value::Object(counts)
}

fn push_capped(target: &mut Vec<Value>, entries: impl IntoIterator<Item = Value>) {
    let remaining = MAX_PREVIEW_DETAILS.saturating_sub(target.len());
    target.extend(entries.into_iter().take(remaining));
}

fn rejected_preview_row(reader: &RowReader<'_>, messages: &[&str]) -> Value {
    let mut preview_row = json!({ "rowNumber": reader.row_number, "status": "rejected", "errorMessages": messages });
    for (field, column) in [("displayName", "displayName"), ("type", "type"), ("department", "department"), ("area", "area"), ("phone1Number", "phone1Number"), ("email1", "email1")] {
        set_optional(&mut preview_row, field, reader.cell(column));
    }
    if let Some(messages) = reader.warning_messages() {
        preview_row["warningMessages"] = Value::Array(messages);
    }
    preview_row
}

fn accepted_preview_row(reader: &RowReader<'_>, record: &Value) -> Value {
    let status = if reader.warnings.is_empty() { "accepted" } else { "warning" };
    let mut preview_row = json!({ "rowNumber": reader.row_number, "status": status });
    let shown = [
        ("displayName", "/displayName"),
        ("type", "/type"),
        ("department", "/organization/department"),
        ("area", "/organization/area"),
        ("phone1Number", "/contactMethods/phones/0/number"),
        ("email1", "/contactMethods/emails/0/address"),
    ];
    for (field, pointer) in shown {
        set_optional(&mut preview_row, field, record.pointer(pointer).and_then(Value::as_str).map(str::to_owned));
    }
    if let Some(messages) = reader.warning_messages() {
        preview_row["warningMessages"] = Value::Array(messages);
    }
    preview_row
}

/// Reads one row into a record, or into the reasons it is rejected.
fn read_row(reader: &mut RowReader<'_>, record_number: usize, editor: &str, timestamp: &str) -> Result<Value, Vec<String>> {
    let mut issues = Vec::new();
    let record_type = reader.lowered("type");
    match record_type.as_deref() {
        None => issues.push("El tipo es obligatorio.".to_owned()),
        Some(value) if !RECORD_TYPES.contains(&value) => issues.push(format!("El tipo \"{value}\" no está soportado.")),
        Some(_) => {}
    }
    if reader.display_name.is_none() {
        issues.push("El nombre visible es obligatorio.".to_owned());
    }

    let raw_area = reader.lowered("area");
    let area = raw_area.clone().filter(|area| AREAS.contains(&area.as_str()));
    if let (Some(raw_area), None) = (&raw_area, &area) {
        reader.warn(format!("El área \"{raw_area}\" no está soportada y se omitirá."));
    }
    let tags = reader.list("tags", "Las etiquetas duplicadas se consolidaron.");
    let aliases = reader.list("aliases", "Los alias duplicados se consolidaron.");
    let phones = reader.phones();
    let beepers = reader.beepers();
    let emails = reader.emails();
    let socials = reader.socials();
    let location = reader.fields(&[
        ("center", "locationCenter"),
        ("building", "building"),
        ("floor", "floor"),
        ("room", "room"),
        ("text", "locationText"),
        ("sector", "sector"),
        ("section", "section"),
    ]);
    if phones.is_empty() && beepers.is_empty() && emails.is_empty() && socials.is_empty() && location.is_empty() {
        issues.push("Cada fila necesita al menos un teléfono, un busca, un correo, una red social o un dato de ubicación.".to_owned());
    }
    let raw_status = reader.lowered("status");
    if let Some(status) = raw_status.as_deref().filter(|status| !STATUSES.contains(status)) {
        issues.push(format!("El estado \"{status}\" no está soportado."));
    }
    if !issues.is_empty() {
        return Err(issues);
    }

    let mut organization = reader.fields(&[("department", "department"), ("service", "service"), ("specialty", "specialty"), ("role", "role"), ("schedule", "schedule")]);
    if let Some(area) = area {
        organization.insert("area".to_owned(), Value::String(area));
    }
    let mut record = json!({
        "id": format!("cnt_csv_{record_number:04}"),
        "mergedSourceIds": reader.merged_source_ids(),
        "type": record_type,
        "displayName": reader.display_name,
        "person": reader.fields(&[("firstName", "firstName"), ("lastName", "lastName")]),
        "organization": organization,
        "contactMethods": { "phones": phones, "emails": emails, "socials": socials },
        "beepers": beepers,
        "aliases": aliases,
        "tags": tags,
        "status": raw_status.unwrap_or_else(|| "active".to_owned()),
        "audit": { "createdAt": timestamp, "updatedAt": timestamp, "createdBy": editor, "updatedBy": editor },
    });
    if !location.is_empty() {
        record["location"] = Value::Object(location);
    }
    set_optional(&mut record, "notes", reader.cell("notes"));
    if let Some(external_id) = reader.cell("externalId") {
        record["source"] = source_of(&external_id);
        record["externalId"] = Value::String(external_id);
    }
    validated_record(&record).ok_or_else(|| vec![INVALID_RECORD.to_owned()])
}

/// Validates every row. Rejected rows are reported and left out of `records`;
/// the row details sent to the renderer are capped, the counts are not.
pub(crate) fn build_rows_preview(rows: &[ImportRow], file_name: &str, editor: &str) -> ParsedRows {
    let timestamp = crate::contact_timestamp();
    let mut records: Vec<Value> = Vec::new();
    let mut row_issues = Vec::new();
    let mut warnings = Vec::new();
    let mut preview_rows = Vec::new();
    let mut invalid_row_count = 0_usize;
    let mut warning_count = 0_usize;

    for (index, row) in rows.iter().enumerate() {
        let mut reader = RowReader { row, row_number: index + 2, display_name: None, warnings: Vec::new() };
        reader.display_name = reader.cell("displayName");
        match read_row(&mut reader, records.len() + 1, editor, &timestamp) {
            Ok(record) => {
                push_capped(&mut preview_rows, [accepted_preview_row(&reader, &record)]);
                records.push(record);
            }
            Err(messages) => {
                invalid_row_count += 1;
                let mut issue = json!({ "rowNumber": reader.row_number, "messages": messages });
                set_optional(&mut issue, "displayName", reader.display_name.clone());
                push_capped(&mut row_issues, [issue]);
                let messages: Vec<&str> = messages.iter().map(String::as_str).collect();
                push_capped(&mut preview_rows, [rejected_preview_row(&reader, &messages)]);
            }
        }
        warning_count += reader.warnings.len();
        push_capped(&mut warnings, reader.warnings);
    }

    let preview = json!({
        "importToken": "",
        "fileName": file_name,
        "totalRowCount": rows.len(),
        "validRowCount": records.len(),
        "invalidRowCount": invalid_row_count,
        "warningCount": warning_count,
        "recordCount": records.len(),
        "mergedRecordCount": records.len(),
        "createdCount": records.len(),
        "updatedCount": 0,
        "unchangedCount": 0,
        "beepersSkippedRowCount": 0,
        "socialHandleSkippedRowCount": 0,
        "parsedBeepersCellCount": 0,
        "incomingBeeperRecordCount": 0,
        "currentBeeperRecordCount": null,
        "typeCounts": counts_by(&records, "/type"),
        "areaCounts": counts_by(&records, "/organization/area"),
        "rowIssues": row_issues,
        "warnings": warnings,
        "previewRows": preview_rows,
    });
    ParsedRows { records, preview, beepers: Vec::new() }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(cells: &[(&str, &str)]) -> ImportRow {
        cells.iter().map(|(column, value)| ((*column).to_owned(), (*value).to_owned())).collect()
    }

    fn parse(rows: &[ImportRow]) -> ParsedRows {
        build_rows_preview(rows, "agenda.csv", "Marta")
    }

    fn parse_one(cells: &[(&str, &str)]) -> ParsedRows {
        parse(&[row(cells)])
    }

    fn messages(values: &Value) -> Vec<String> {
        values.as_array().unwrap().iter().map(|value| value["message"].as_str().unwrap().to_owned()).collect()
    }

    const LISTED_PHONE: &str = r#"{"number":"1000","label":"Urgencias","kind":"fax","isPrimary":false,"confidential":true,"noPatientSharing":false}"#;

    fn phones_of(parsed: &ParsedRows) -> Vec<Value> {
        parsed.records[0]["contactMethods"]["phones"].as_array().unwrap().clone()
    }

    #[test]
    fn reads_every_phone_of_the_structured_phone_list_instead_of_the_two_slots() {
        let listed = format!(r#"[{LISTED_PHONE},{{"number":"1001","label":"","kind":"desconocido","isPrimary":false,"confidential":false,"noPatientSharing":true}},{{"number":"1002","label":"x","kind":"internal","isPrimary":false,"confidential":false,"noPatientSharing":false}}]"#);

        let parsed = parse_one(&[("type", "other"), ("displayName", "Urgencias"), ("phones", &listed), ("phone1Number", "9999")]);

        let phones = phones_of(&parsed);
        assert_eq!(phones.iter().map(|phone| phone["number"].as_str().unwrap()).collect::<Vec<_>>(), ["1000", "1001", "1002"]);
        assert_eq!(phones[0], json!({ "id": "ph_2_1", "label": "Número 1", "number": "1000", "kind": "fax", "isPrimary": false, "confidential": true, "noPatientSharing": false }));
        assert_eq!(phones[1]["kind"], "internal");
        assert_eq!(phones[1]["noPatientSharing"], true);
        assert_eq!(parsed.preview["warningCount"], 0);
    }

    #[test]
    fn drops_listed_phones_with_fields_of_the_wrong_type() {
        let listed = format!(r#"[{{"number":null,"label":"a","kind":"fax","isPrimary":false,"confidential":false,"noPatientSharing":false}},{LISTED_PHONE},"texto"]"#);

        let parsed = parse_one(&[("type", "other"), ("displayName", "Urgencias"), ("phones", &listed)]);

        assert_eq!(phones_of(&parsed).len(), 1);
    }

    #[test]
    fn falls_back_to_the_phone_slots_when_the_phone_list_holds_no_valid_phone() {
        for listed in ["[]", "no es json", r#"[{"number":1}]"#, r#"{"number":"1"}"#] {
            let parsed = parse_one(&[("type", "other"), ("displayName", "Urgencias"), ("phones", listed), ("phone1Number", "9999")]);

            assert_eq!(phones_of(&parsed)[0]["number"], "9999", "{listed}");
        }
    }

    #[test]
    fn stores_the_pager_codes_of_a_row_and_accepts_a_row_that_has_nothing_else() {
        let parsed = parse_one(&[("type", "other"), ("displayName", "Guardia"), ("beepers", r#"[{"number":"7001"},{"number":"7002","label":"Noche"}]"#)]);

        assert_eq!(parsed.records[0]["beepers"], json!([{ "number": "7001" }, { "number": "7002", "label": "Noche" }]));
        assert_eq!(parsed.preview["invalidRowCount"], 0);
    }

    #[test]
    fn warns_about_pager_codes_that_cannot_be_read() {
        let malformed = parse_one(&[("type", "other"), ("displayName", "Guardia"), ("phone1Number", "1"), ("beepers", "no es json")]);
        let invalid = parse_one(&[("type", "other"), ("displayName", "Guardia"), ("phone1Number", "1"), ("beepers", r#"[{"number":7001},{"number":"7002"}]"#)]);

        assert_eq!(messages(&malformed.preview["warnings"]), ["El campo de buscas no se pudo interpretar y se omitió."]);
        assert_eq!(malformed.records[0]["beepers"], json!([]));
        assert_eq!(messages(&invalid.preview["warnings"]), ["Se descartaron uno o más buscas con formato inválido."]);
        assert_eq!(invalid.records[0]["beepers"], json!([{ "number": "7002" }]));
    }

    #[test]
    fn keeps_the_ids_of_the_rows_merged_into_a_row() {
        let merged = parse_one(&[("type", "other"), ("displayName", "Urgencias"), ("phone1Number", "1"), ("mergedSourceIds", r#"["urgencias-a","rayos-b",3]"#)]);
        let plain = parse_one(&[("type", "other"), ("displayName", "Urgencias"), ("phone1Number", "1"), ("mergedSourceIds", "no es json")]);

        assert_eq!(merged.records[0]["mergedSourceIds"], json!(["urgencias-a", "rayos-b"]));
        assert_eq!(plain.records[0]["mergedSourceIds"], json!([]));
    }

    #[test]
    fn builds_a_record_from_a_minimal_row() {
        let parsed = parse_one(&[("type", "Person"), ("displayName", " Ana Pérez "), ("phone1Number", "123 45")]);

        let record = &parsed.records[0];
        assert_eq!(record["id"], "cnt_csv_0001");
        assert_eq!(record["type"], "person");
        assert_eq!(record["displayName"], "Ana Pérez");
        assert_eq!(record["status"], "active");
        assert_eq!(record["contactMethods"]["phones"][0], json!({
            "id": "ph_2_1", "label": "Número 1", "number": "12345", "kind": "other",
            "isPrimary": false, "confidential": false, "noPatientSharing": false
        }));
        assert_eq!(record["audit"]["createdBy"], "Marta");
        assert_eq!(parsed.preview["totalRowCount"], 1);
        assert_eq!(parsed.preview["validRowCount"], 1);
        assert_eq!(parsed.preview["invalidRowCount"], 0);
        assert_eq!(parsed.preview["previewRows"][0], json!({
            "rowNumber": 2, "status": "accepted", "displayName": "Ana Pérez", "type": "person", "phone1Number": "12345"
        }));
    }

    #[test]
    fn maps_every_template_column() {
        let parsed = parse_one(&[
            ("externalId", "urgencias-12"), ("type", "service"), ("displayName", "Admisión"), ("firstName", "Ana"), ("lastName", "Pérez"),
            ("area", "Gestion-Administracion"), ("department", "Urgencias"), ("service", "Admisión"), ("specialty", "Triaje"),
            ("role", "Supervisora"), ("schedule", "L-V 8-15"), ("building", "General"), ("floor", "0"), ("room", "2"),
            ("locationCenter", "Hospital"), ("locationText", "Entrada"), ("sector", "Norte"), ("section", "A"),
            ("phone1Label", "Mostrador"), ("phone1Number", "922000000"), ("phone1Extension", "1234"), ("phone1Kind", "Internal"),
            ("phone1IsPrimary", "TRUE"), ("phone1Confidential", "true"), ("phone1NoPatientSharing", "true"), ("phone1Notes", "Solo interno"),
            ("phone2Number", "600000000"), ("phone2Kind", "mobile"),
            ("email1", "admision@hospital.local"), ("email1Label", "General"), ("email1IsPrimary", "true"), ("email2", "otro@hospital.local"),
            ("social1Platform", "Instagram"), ("social1Handle", "@hospital"), ("social1Label", "Oficial"), ("social1IsPrimary", "true"),
            ("social2Url", "https://hospital.example"),
            ("tags", "urgencias|admisión"), ("aliases", "adm urg"), ("notes", "Operativo"), ("status", "Inactive"),
        ]);

        let record = &parsed.records[0];
        assert_eq!(record["externalId"], "urgencias-12");
        assert_eq!(record["source"], json!({ "externalId": "urgencias-12", "sheetSlug": "urgencias", "sheetRow": "12" }));
        assert_eq!(record["person"], json!({ "firstName": "Ana", "lastName": "Pérez" }));
        assert_eq!(record["organization"], json!({
            "department": "Urgencias", "service": "Admisión", "specialty": "Triaje", "role": "Supervisora",
            "schedule": "L-V 8-15", "area": "gestion-administracion"
        }));
        assert_eq!(record["location"], json!({
            "center": "Hospital", "building": "General", "floor": "0", "room": "2", "text": "Entrada", "sector": "Norte", "section": "A"
        }));
        let phones = &record["contactMethods"]["phones"];
        assert_eq!(phones[0], json!({
            "id": "ph_2_1", "label": "Número 1", "number": "922000000", "extension": "1234", "kind": "internal",
            "isPrimary": true, "confidential": true, "noPatientSharing": true, "notes": "Solo interno"
        }));
        assert_eq!(phones[1]["kind"], "mobile");
        assert_eq!(phones[1]["label"], "Número 2");
        assert_eq!(record["contactMethods"]["emails"], json!([
            { "id": "em_2_1", "address": "admision@hospital.local", "label": "General", "isPrimary": true },
            { "id": "em_2_2", "address": "otro@hospital.local", "isPrimary": false }
        ]));
        assert_eq!(record["contactMethods"]["socials"], json!([
            { "id": "soc_2_1", "platform": "instagram", "handle": "@hospital", "label": "Oficial", "isPrimary": true },
            { "id": "soc_2_2", "platform": "other", "url": "https://hospital.example", "isPrimary": false }
        ]));
        assert_eq!(record["tags"], json!(["urgencias", "admisión"]));
        assert_eq!(record["aliases"], json!(["adm urg"]));
        assert_eq!(record["notes"], "Operativo");
        assert_eq!(record["status"], "inactive");
        assert_eq!(parsed.preview["warningCount"], 0);
        assert_eq!(parsed.preview["typeCounts"], json!({ "service": 1 }));
        assert_eq!(parsed.preview["areaCounts"], json!({ "gestion-administracion": 1 }));
    }

    #[test]
    fn reads_the_source_sheet_from_the_external_id() {
        assert_eq!(source_of("centros-de-salud-ingenio-3"), json!({ "externalId": "centros-de-salud-ingenio-3", "sheetSlug": "centros-de-salud", "sheetRow": "ingenio-3" }));
        assert_eq!(source_of("row7"), json!({ "externalId": "row7" }));
        assert_eq!(source_of("urgencias-"), json!({ "externalId": "urgencias-", "sheetSlug": "urgencias" }));
    }

    #[test]
    fn rejects_rows_without_type_name_or_any_contact_data_and_keeps_the_valid_ones() {
        let parsed = parse(&[
            row(&[("type", "person"), ("displayName", ""), ("phone1Number", "1")]),
            row(&[("type", ""), ("displayName", "Sin tipo"), ("phone1Number", "2")]),
            row(&[("type", "robot"), ("displayName", "Tipo raro"), ("phone1Number", "3")]),
            row(&[("type", "person"), ("displayName", "Sin datos"), ("department", "UCI")]),
            row(&[("type", "person"), ("displayName", "Estado raro"), ("phone1Number", "4"), ("status", "Archived")]),
            row(&[("type", "person"), ("displayName", "Válida"), ("locationText", "Planta 2")]),
        ]);

        assert_eq!(parsed.records.len(), 1);
        assert_eq!(parsed.records[0]["displayName"], "Válida");
        assert_eq!(parsed.records[0]["id"], "cnt_csv_0001");
        assert_eq!(parsed.preview["invalidRowCount"], 5);
        assert_eq!(parsed.preview["validRowCount"], 1);
        assert_eq!(parsed.preview["rowIssues"], json!([
            { "rowNumber": 2, "messages": ["El nombre visible es obligatorio."] },
            { "rowNumber": 3, "displayName": "Sin tipo", "messages": ["El tipo es obligatorio."] },
            { "rowNumber": 4, "displayName": "Tipo raro", "messages": ["El tipo \"robot\" no está soportado."] },
            { "rowNumber": 5, "displayName": "Sin datos", "messages": ["Cada fila necesita al menos un teléfono, un busca, un correo, una red social o un dato de ubicación."] },
            { "rowNumber": 6, "displayName": "Estado raro", "messages": ["El estado \"archived\" no está soportado."] },
        ]));
        assert_eq!(parsed.preview["previewRows"][3], json!({
            "rowNumber": 5, "status": "rejected", "displayName": "Sin datos", "type": "person", "department": "UCI",
            "errorMessages": ["Cada fila necesita al menos un teléfono, un busca, un correo, una red social o un dato de ubicación."]
        }));
        assert_eq!(parsed.preview["previewRows"][5]["status"], "accepted");
    }

    #[test]
    fn a_row_that_fails_record_validation_is_rejected_with_a_generic_reason() {
        let parsed = parse_one(&[("type", "person"), ("displayName", "Ana"), ("social1Platform", "web"), ("social1Url", "javascript:alert(1)")]);

        assert!(parsed.records.is_empty());
        assert_eq!(parsed.preview["rowIssues"][0]["messages"], json!([INVALID_RECORD]));
    }

    #[test]
    fn unsupported_phone_kind_area_and_platform_are_normalized_with_warnings() {
        let parsed = parse_one(&[
            ("type", "person"), ("displayName", "Ana"), ("area", "Marte"), ("phone1Number", "1"), ("phone1Kind", "Satélite"),
            ("social1Platform", "Mastodon"), ("social1Handle", "@ana"), ("social2Platform", "web"),
        ]);

        let record = &parsed.records[0];
        assert_eq!(record["contactMethods"]["phones"][0]["kind"], "other");
        assert!(record["organization"].get("area").is_none());
        assert_eq!(record["contactMethods"]["socials"], json!([{ "id": "soc_2_1", "platform": "other", "handle": "@ana", "isPrimary": false }]));
        assert_eq!(messages(&parsed.preview["warnings"]), vec![
            "El área \"marte\" no está soportada y se omitirá.",
            "El tipo de teléfono \"satélite\" no está soportado y se normalizó como \"other\".",
            "La plataforma social \"mastodon\" no está reconocida y se normalizó como \"other\".",
            "La entrada de red social \"web\" no tiene handle ni URL y se omitirá.",
        ]);
        assert_eq!(parsed.preview["warnings"][0]["rowNumber"], 2);
        assert_eq!(parsed.preview["warnings"][0]["displayName"], "Ana");
        assert_eq!(parsed.preview["warningCount"], 4);
        assert_eq!(parsed.preview["previewRows"][0]["status"], "warning");
        assert_eq!(parsed.preview["previewRows"][0]["warningMessages"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn accepts_corporativo_as_a_phone_kind() {
        let parsed = parse_one(&[("type", "person"), ("displayName", "Ana"), ("phone1Number", "1"), ("phone1Kind", "corporativo")]);

        assert_eq!(parsed.records[0]["contactMethods"]["phones"][0]["kind"], "corporativo");
        assert_eq!(parsed.preview["warningCount"], 0);
    }

    #[test]
    fn consolidates_repeated_tags_and_aliases_with_a_warning() {
        let parsed = parse_one(&[("type", "person"), ("displayName", "Ana"), ("phone1Number", "1"), ("tags", "UCI| uci |planta"), ("aliases", "ana|Ana")]);

        assert_eq!(parsed.records[0]["tags"], json!(["UCI", "planta"]));
        assert_eq!(parsed.records[0]["aliases"], json!(["ana"]));
        assert_eq!(messages(&parsed.preview["warnings"]), vec!["Las etiquetas duplicadas se consolidaron.", "Los alias duplicados se consolidaron."]);
    }

    #[test]
    fn never_invents_a_primary_phone_and_keeps_only_the_first_of_several() {
        let none = parse_one(&[("type", "person"), ("displayName", "Ana"), ("phone1Number", "1"), ("phone2Number", "2")]);
        let phones = &none.records[0]["contactMethods"]["phones"];
        assert_eq!((&phones[0]["isPrimary"], &phones[1]["isPrimary"]), (&json!(false), &json!(false)));
        assert_eq!(none.preview["warningCount"], 0);

        let both = parse_one(&[
            ("type", "person"), ("displayName", "Ana"), ("phone1Number", "1"), ("phone1IsPrimary", "true"), ("phone2Number", "2"), ("phone2IsPrimary", "true"),
            ("email1", "a@h.local"), ("email1IsPrimary", "true"), ("email2", "b@h.local"), ("email2IsPrimary", "true"),
        ]);
        let methods = &both.records[0]["contactMethods"];
        assert_eq!((&methods["phones"][0]["isPrimary"], &methods["phones"][1]["isPrimary"]), (&json!(true), &json!(false)));
        assert_eq!((&methods["emails"][0]["isPrimary"], &methods["emails"][1]["isPrimary"]), (&json!(true), &json!(false)));
        assert_eq!(messages(&both.preview["warnings"]), vec![
            "Se marcaron varios teléfonos como principales. Solo el primero se conservará como principal.",
            "Se marcaron varios correos como principales. Solo el primero se conservará como principal.",
        ]);
    }

    #[test]
    fn merges_two_phone_columns_with_the_same_number_and_extension() {
        let same = parse_one(&[
            ("type", "person"), ("displayName", "Ana"), ("phone1Number", "922 000 000"), ("phone1Extension", "12"),
            ("phone2Number", "922000000"), ("phone2Extension", "12"), ("phone2Confidential", "true"),
        ]);
        let phones = same.records[0]["contactMethods"]["phones"].as_array().unwrap();
        assert_eq!(phones.len(), 1);
        assert_eq!(phones[0]["confidential"], true);

        let different = parse_one(&[
            ("type", "person"), ("displayName", "Ana"), ("phone1Number", "922000000"), ("phone1Extension", "12"),
            ("phone2Number", "922000000"), ("phone2Extension", "13"),
        ]);
        assert_eq!(different.records[0]["contactMethods"]["phones"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn counts_every_issue_and_warning_but_caps_the_details_sent_to_the_renderer() {
        let mut rows: Vec<ImportRow> = (0..150).map(|_| row(&[("type", "person"), ("displayName", "Sin datos")])).collect();
        rows.extend((0..150).map(|index| row(&[("type", "person"), ("displayName", "Ana"), ("phone1Number", &index.to_string()), ("area", "marte")])));

        let parsed = parse(&rows);

        assert_eq!(parsed.preview["invalidRowCount"], 150);
        assert_eq!(parsed.preview["warningCount"], 150);
        assert_eq!(parsed.records.len(), 150);
        assert_eq!(parsed.preview["rowIssues"].as_array().unwrap().len(), MAX_PREVIEW_DETAILS);
        assert_eq!(parsed.preview["warnings"].as_array().unwrap().len(), MAX_PREVIEW_DETAILS);
        assert_eq!(parsed.preview["previewRows"].as_array().unwrap().len(), MAX_PREVIEW_DETAILS);
    }
}
