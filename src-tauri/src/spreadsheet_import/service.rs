//! Parser for service sheets: a label in the first column, phone numbers and
//! comments in the others, grouped under single-cell section rows.

use super::{
    profile::SheetProfile,
    row::{build_stable_external_id, flag, ImportRow, PhoneEntry},
    text::{
        aliases_from_label, clean, clean_note_fragments, dedupe_keep_order, detect_privacy, extract_numbers, has_letters, is_excluded_label, is_index_marker, is_js_whitespace, is_phone_length,
        looks_like_date_value, normalize_marker,
    },
    workbook::SheetData,
};

const DEFAULT_PHONE_DIGITS: usize = 4;
const SOCIAL_CONTEXT_TOKENS: [&str; 8] = ["REDESSOCIALES", "RRSS", "INSTAGRAM", "FACEBOOK", "TWITTER", "LINKEDIN", "TIKTOK", "YOUTUBE"];
/// Checked in this order, so a section naming two platforms takes the first.
const SOCIAL_PLATFORMS: [(&str, &str); 6] = [
    ("INSTAGRAM", "instagram"),
    ("TWITTER", "twitter"),
    ("FACEBOOK", "facebook"),
    ("LINKEDIN", "linkedin"),
    ("YOUTUBE", "youtube"),
    ("TIKTOK", "tiktok"),
];
const MIN_SOCIAL_HANDLE_LENGTH: usize = 8;
const FALLBACK_AREA: &str = "otros";

fn mentions_social_media(text: &str) -> bool {
    let marker = normalize_marker(text);
    SOCIAL_CONTEXT_TOKENS.iter().any(|token| marker.contains(token))
}

/// A social-media handle: one lowercase word, long enough, without digits,
/// found where the sheet is talking about social media.
fn is_social_handle(label: &str, in_social_context: bool) -> bool {
    in_social_context
        && !label.chars().any(|c| is_js_whitespace(c) || c.is_ascii_digit())
        && label.encode_utf16().count() >= MIN_SOCIAL_HANDLE_LENGTH
        && label == label.to_lowercase()
        && label.chars().any(|c| c.is_ascii_lowercase())
}

fn infer_social_platform<'a>(sources: impl Iterator<Item = &'a str>) -> &'static str {
    for source in sources {
        let marker = normalize_marker(source);
        if let Some((_, platform)) = SOCIAL_PLATFORMS.iter().find(|(token, _)| marker.contains(token)) {
            return platform;
        }
    }

    "other"
}

/// Label of a service row: its first cell, or failing that the first later
/// cell that is text without a phone number.
pub fn resolve_service_row_label(cells: &[String]) -> String {
    match cells.first() {
        Some(first) if !first.is_empty() && !is_excluded_label(first) => first.clone(),
        _ => cells
            .iter()
            .skip(1)
            .find(|cell| !cell.is_empty() && has_letters(cell) && !is_excluded_label(cell) && extract_numbers(cell, DEFAULT_PHONE_DIGITS).is_empty())
            .cloned()
            .unwrap_or_default(),
    }
}

/// Phone numbers and text found after the first cell of a row.
struct RowTail {
    phone_numbers: Vec<String>,
    note_fragments: Vec<String>,
    has_phone: bool,
}

fn read_row_tail(cells: &[String]) -> RowTail {
    let mut tail = RowTail { phone_numbers: Vec::new(), note_fragments: Vec::new(), has_phone: false };

    for cell in cells.iter().skip(1).filter(|cell| !cell.is_empty()) {
        let extracted = extract_numbers(cell, DEFAULT_PHONE_DIGITS);
        // A date or an over-long digit run is kept as a number but does not
        // make the row a phone row.
        tail.has_phone |= !looks_like_date_value(cell) && extracted.iter().any(|number| is_phone_length(number));
        tail.phone_numbers.extend(extracted);

        if has_letters(cell) {
            tail.note_fragments.push(cell.clone());
        }
    }

    tail
}

struct ServiceSheetParser<'a> {
    sheet_name: &'a str,
    slug: &'a str,
    department: &'a str,
    area: &'static str,
    current_section: String,
    previous_row_mentioned_social_media: bool,
    records: Vec<ImportRow>,
}

impl ServiceSheetParser<'_> {
    fn start_section(&mut self, label: &str) {
        self.current_section = label.to_owned();
        self.previous_row_mentioned_social_media = mentions_social_media(label);
    }

    fn could_be_social_handle(&self, label: &str) -> bool {
        is_social_handle(label, self.previous_row_mentioned_social_media || mentions_social_media(label))
    }

    /// The section a record belongs to, unless it only repeats the department.
    fn distinct_section(&self) -> Option<&str> {
        (!self.current_section.is_empty() && self.current_section != self.department).then_some(self.current_section.as_str())
    }

    fn base_record(&self, label: &str, id_parts: &[&str]) -> ImportRow {
        ImportRow {
            external_id: format!("{}-{}", self.slug, build_stable_external_id(id_parts)),
            // Service sheets have no category column, and the type is never
            // guessed from the name.
            record_type: "other".to_owned(),
            display_name: label.to_owned(),
            area: self.area.to_owned(),
            department: self.department.to_owned(),
            service: self.distinct_section().unwrap_or(label).to_owned(),
            aliases: aliases_from_label(label),
            status: "active".to_owned(),
            ..ImportRow::default()
        }
    }

    fn social_record(&self, label: &str, cells: &[String]) -> ImportRow {
        let platform_sources = std::iter::once(self.current_section.as_str()).chain(cells.iter().map(String::as_str));

        ImportRow {
            notes: self.distinct_section().map(|section| format!("Sección: {section}")).unwrap_or_default(),
            social1_platform: infer_social_platform(platform_sources).to_owned(),
            social1_handle: label.to_owned(),
            social1_is_primary: flag(true),
            ..self.base_record(label, &[self.department, self.distinct_section().unwrap_or("social"), label])
        }
    }

    fn phone_record(&self, label: &str, phone_numbers: &[String], note_fragments: &[String]) -> ImportRow {
        let mut label_notes: Vec<String> = self.distinct_section().map(|section| format!("Sección: {section}")).into_iter().collect();
        if !note_fragments.is_empty() {
            label_notes.push(note_fragments.join(" | "));
        }

        let notes = clean_note_fragments(&label_notes).join(" | ");
        let privacy = detect_privacy(&clean_note_fragments(&[label, self.current_section.as_str(), notes.as_str()]).join(" | "));
        let number_of = |index: usize| phone_numbers.get(index).map_or("", String::as_str);
        let mut record = self.base_record(label, &[self.department, self.distinct_section().unwrap_or(label), number_of(0), number_of(1)]);

        // "Principal" is the user's choice on the edit form; an import never
        // assigns it. Comments stay on the contact, not on each phone.
        record.phones = Some(
            phone_numbers
                .iter()
                .map(|number| PhoneEntry {
                    number: number.clone(),
                    label: self.sheet_name.to_owned(),
                    kind: "internal",
                    is_primary: false,
                    confidential: privacy.confidential,
                    no_patient_sharing: privacy.no_patient_sharing,
                    is_merged_duplicate: false,
                })
                .collect(),
        );
        record.phone1_number = number_of(0).to_owned();
        record.phone1_is_primary = flag(false);
        record.phone1_confidential = flag(privacy.confidential);
        record.phone1_no_patient_sharing = flag(privacy.no_patient_sharing);
        record.phone1_notes = notes.clone();

        if !phone_numbers.is_empty() {
            record.phone1_label = "Principal".to_owned();
            record.phone1_kind = "internal".to_owned();
        }

        if phone_numbers.len() > 1 {
            record.phone2_label = "Secundario".to_owned();
            record.phone2_number = number_of(1).to_owned();
            record.phone2_kind = "internal".to_owned();
            record.phone2_is_primary = flag(false);
            record.phone2_confidential = flag(privacy.confidential);
            record.phone2_no_patient_sharing = flag(privacy.no_patient_sharing);
            record.phone2_notes = notes.clone();
        }

        record.notes = notes;
        record
    }

    fn read_row(&mut self, row: &[String]) {
        let cells: Vec<String> = row.iter().map(|cell| clean(cell)).collect();
        let first_cell = cells.first().map(String::as_str).unwrap_or_default();
        let non_empty: Vec<&str> = cells.iter().map(String::as_str).filter(|cell| !cell.is_empty()).collect();
        let is_single_cell_row = non_empty.len() == 1;

        // A lone first cell heads a section, unless it is a social handle.
        if is_single_cell_row && !first_cell.is_empty() && !is_index_marker(first_cell) && !self.could_be_social_handle(first_cell) {
            self.start_section(first_cell);
            return;
        }

        let tail = read_row_tail(&cells);
        let resolved_label = resolve_service_row_label(&cells);
        let label = if resolved_label.is_empty() && tail.has_phone && has_letters(first_cell) { first_cell } else { resolved_label.as_str() };
        let label_is_first_cell = !cells.is_empty() && first_cell == label;

        if !label.is_empty() && is_excluded_label(label) && !tail.has_phone {
            return;
        }

        if is_single_cell_row && !label.is_empty() && label_is_first_cell && !self.could_be_social_handle(label) {
            self.start_section(label);
            return;
        }

        if !non_empty.is_empty() && !tail.has_phone && non_empty.iter().all(|cell| is_excluded_label(cell)) {
            return;
        }

        // A label followed only by headings or text heads a section too.
        let tail_names_no_number = non_empty.iter().skip(1).all(|cell| is_excluded_label(cell) || extract_numbers(cell, DEFAULT_PHONE_DIGITS).is_empty());
        if !tail.has_phone && label_is_first_cell && non_empty.len() > 1 && tail_names_no_number && extract_numbers(label, DEFAULT_PHONE_DIGITS).is_empty() {
            self.start_section(label);
            return;
        }

        if label.is_empty() {
            return;
        }

        let note_fragments = clean_note_fragments(&tail.note_fragments.iter().filter(|fragment| fragment.as_str() != label).collect::<Vec<_>>());
        let phone_numbers = dedupe_keep_order(tail.phone_numbers);
        let row_mentions_social_media = cells.iter().any(|cell| mentions_social_media(cell));
        let in_social_context = mentions_social_media(&self.current_section) || row_mentions_social_media || self.previous_row_mentioned_social_media;
        self.previous_row_mentioned_social_media = row_mentions_social_media;

        if phone_numbers.is_empty() {
            if is_social_handle(label, in_social_context) {
                self.records.push(self.social_record(label, &cells));
                return;
            }

            if cells.iter().skip(1).all(String::is_empty) {
                return;
            }
        }

        self.records.push(self.phone_record(label, &phone_numbers, &note_fragments));
    }
}

pub fn normalize_service_sheet(sheet: &SheetData, profile: &SheetProfile) -> Vec<ImportRow> {
    let mut parser = ServiceSheetParser {
        sheet_name: &sheet.name,
        slug: &profile.canonical_slug,
        department: &profile.department,
        area: profile.area.unwrap_or(FALLBACK_AREA),
        current_section: String::new(),
        previous_row_mentioned_social_media: false,
        records: Vec::new(),
    };

    for row in sheet.rows.iter().skip(profile.rows_to_skip) {
        parser.read_row(row);
    }

    parser.records
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::spreadsheet_import::test_support::inputs_differing_from_electron;

    const NONE: Vec<String> = Vec::new();

    fn parser<'a>(department: &'a str, section: &str) -> ServiceSheetParser<'a> {
        ServiceSheetParser {
            sheet_name: "sheet",
            slug: "quirofanos",
            department,
            area: FALLBACK_AREA,
            current_section: section.to_owned(),
            previous_row_mentioned_social_media: false,
            records: Vec::new(),
        }
    }

    // The department is now title-cased properly, so a section that repeats the
    // sheet's name in that casing is recognised as repeating it: no section note,
    // and the row's own label becomes its service.
    #[test]
    fn a_section_equal_to_the_title_cased_department_is_not_a_distinct_section() {
        let repeated = parser("Quirófanos", "Quirófanos");
        assert_eq!(repeated.distinct_section(), None);
        assert_eq!(repeated.base_record("Mostrador", &["x"]).service, "Mostrador");

        let other = parser("Quirófanos", "Planta 2");
        assert_eq!(other.distinct_section(), Some("Planta 2"));
        assert_eq!(other.base_record("Mostrador", &["x"]).service, "Planta 2");
    }

    #[test]
    fn resolve_service_row_label_matches_electron() {
        assert_eq!(inputs_differing_from_electron("resolveServiceRowLabel", |input| json!(resolve_service_row_label(&input.split('|').map(clean).collect::<Vec<_>>()))), NONE);
    }
}
