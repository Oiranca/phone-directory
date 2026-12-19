//! Parser for the "Centros de salud" sheet: one row per service of a health
//! center, with the center's name and address only on its first row.

use super::{
    profile::SheetProfile,
    row::{build_stable_external_id, flag, ImportRow},
    text::{clean, extract_numbers, is_excluded_label, is_js_whitespace},
    workbook::SheetData,
};

const SERVICE_LABELS: [(&str, &str); 6] = [
    ("INF.", "Información"),
    ("ADM.", "Administración"),
    ("URG.", "Urgencias"),
    ("URGENCIAS", "Urgencias"),
    ("FAX.", "Fax"),
    ("FAX", "Fax"),
];
const ADDRESS_MARKERS: [&str; 9] = ["c/", "carretera", "avda", "calle", "plaza", "paseo", "doctor", "médico", "medico"];
const MAX_CENTER_PHONES: usize = 2;
const DEFAULT_PHONE_DIGITS: usize = 4;

struct Center {
    name: String,
    address: String,
}

struct CenterPhone {
    number: String,
    extension: String,
}

fn normalize_service(value: &str) -> String {
    let text = clean(value);
    let upper = text.to_uppercase();

    SERVICE_LABELS.iter().find(|(abbreviation, _)| *abbreviation == upper).map_or(text, |(_, label)| (*label).to_owned())
}

fn is_known_service(service: &str) -> bool {
    SERVICE_LABELS.iter().any(|(_, label)| *label == service)
}

/// True when a row opens a new center: a known service beside a first cell
/// that looks like a name with an address.
fn looks_like_center_header(first: &str, second: &str) -> bool {
    if first.is_empty() || second.is_empty() || !is_known_service(&normalize_service(second)) {
        return false;
    }

    let lowered = first.to_lowercase();
    first.chars().any(|c| c.is_ascii_digit()) || ADDRESS_MARKERS.iter().any(|marker| lowered.contains(marker))
}

fn is_center_name_char(c: char) -> bool {
    c.is_ascii_uppercase() || "ÁÉÍÓÚÜÑ ,.-".contains(c)
}

fn is_spanish_lowercase_letter(c: char) -> bool {
    c.is_ascii_lowercase() || "áéíóúüñ".contains(c)
}

/// "EJEMPLO NORTE, ANEXO" becomes "Ejemplo Norte, Anexo"; "C.L." keeps its capitals.
fn title_case_center(raw: &str) -> String {
    let mut spaced = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();

    while let Some(c) = chars.next() {
        spaced.push(c);
        if c == ',' {
            while chars.next_if(|next| is_js_whitespace(*next)).is_some() {}
            spaced.push(' ');
        }
    }

    let mut titled = String::with_capacity(spaced.len());
    let mut starts_word = true;

    for c in spaced.to_lowercase().chars() {
        if starts_word && c.is_alphabetic() {
            titled.extend(c.to_uppercase());
        } else {
            titled.push(c);
        }
        starts_word = is_js_whitespace(c) || c == '-';
    }

    replace_ascii_case_insensitive(&titled, "c.l.", "C.L.")
}

fn replace_ascii_case_insensitive(text: &str, needle: &str, replacement: &str) -> String {
    let mut replaced = String::with_capacity(text.len());
    let mut rest = text;

    while let Some(index) = rest.to_ascii_lowercase().find(needle) {
        replaced.push_str(&rest[..index]);
        replaced.push_str(replacement);
        rest = &rest[index + needle.len()..];
    }

    replaced.push_str(rest);
    replaced
}

/// Splits a single-line cell such as "EJEMPLO SURAvda. Ficticia 3", where the
/// uppercase name runs straight into the address.
fn split_single_line_center(value: &str) -> Center {
    let name_end = value.find(|c| !is_center_name_char(c)).unwrap_or(value.len());

    if name_end == 0 {
        return Center { name: value.to_owned(), address: String::new() };
    }

    let mut name_raw = value[..name_end].trim_end_matches(is_js_whitespace).to_owned();
    let mut address = value[name_end..].trim_start_matches(is_js_whitespace).to_owned();
    let address_opens_lowercase = address.chars().take(3).filter(|c| is_spanish_lowercase_letter(*c)).count() == 3;

    // The capital that starts the address was read as the name's last letter.
    if address_opens_lowercase {
        if let Some(borrowed) = name_raw.chars().last().filter(|c| c.is_ascii_uppercase() || "ÁÉÍÓÚÜÑ".contains(*c)) {
            address.insert(0, borrowed);
            name_raw.truncate(name_raw.len() - borrowed.len_utf8());
            name_raw.truncate(name_raw.trim_end_matches(is_js_whitespace).len());
        }
    }

    let name = title_case_center(&name_raw);
    Center { name: if name.is_empty() { value.to_owned() } else { name }, address: clean(&address) }
}

/// Splits the first cell of a center row into the center's name and address.
fn split_center_address(raw: &str) -> Center {
    let lines: Vec<String> = raw.split('\n').map(clean).filter(|line| !line.is_empty()).collect();

    match lines.split_first() {
        Some((name, address_lines)) if !address_lines.is_empty() => Center { name: title_case_center(name), address: clean(&address_lines.join(" ")) },
        _ => split_single_line_center(&clean(raw)),
    }
}

/// Up to two outside numbers, each paired with the short number in its position.
fn build_center_phones(long_number: &str, short_number: &str) -> Vec<CenterPhone> {
    let mut extensions = extract_numbers(short_number, DEFAULT_PHONE_DIGITS).into_iter();

    extract_numbers(long_number, DEFAULT_PHONE_DIGITS)
        .into_iter()
        .take(MAX_CENTER_PHONES)
        .map(|number| CenterPhone { number, extension: extensions.next().unwrap_or_default() })
        .collect()
}

fn center_record(profile: &SheetProfile, center: &Center, service: String, phones: &[CenterPhone]) -> ImportRow {
    let number_of = |index: usize| phones.get(index).map_or("", |phone| phone.number.as_str());
    let mut record = ImportRow {
        external_id: format!("{}-{}", profile.canonical_slug, build_stable_external_id(&[&center.name, &service, number_of(0), number_of(1)])),
        record_type: "external-center".to_owned(),
        display_name: format!("{} - {service}", center.name),
        location_center: center.name.clone(),
        area: "otros".to_owned(),
        department: "Centros de salud".to_owned(),
        location_text: center.address.clone(),
        aliases: center.name.to_lowercase(),
        status: "active".to_owned(),
        service,
        ..ImportRow::default()
    };

    if let Some(phone) = phones.first() {
        record.phone1_label = "General".to_owned();
        record.phone1_number = phone.number.clone();
        record.phone1_extension = phone.extension.clone();
        record.phone1_kind = "external".to_owned();
        record.phone1_is_primary = flag(true);
        record.phone1_confidential = flag(false);
        record.phone1_no_patient_sharing = flag(false);
    }

    if let Some(phone) = phones.get(1) {
        record.phone2_label = "Secundario".to_owned();
        record.phone2_number = phone.number.clone();
        record.phone2_extension = phone.extension.clone();
        record.phone2_kind = "external".to_owned();
        record.phone2_is_primary = flag(false);
        record.phone2_confidential = flag(false);
        record.phone2_no_patient_sharing = flag(false);
    }

    record
}

pub fn normalize_centers_sheet(sheet: &SheetData, profile: &SheetProfile) -> Vec<ImportRow> {
    let mut records = Vec::new();
    let mut current: Option<Center> = None;

    for row in sheet.rows.iter().skip(profile.rows_to_skip) {
        let cell = |index: usize| row.get(index).map(|value| clean(value)).unwrap_or_default();
        let (first, second) = (cell(0), cell(1));

        if !first.is_empty() && is_excluded_label(&first) {
            continue;
        }

        if looks_like_center_header(&first, &second) {
            current = Some(split_center_address(row.first().map(String::as_str).unwrap_or_default()));
        }

        let Some(center) = &current else { continue };
        let service = normalize_service(&second);

        if service.is_empty() {
            continue;
        }

        let phones = build_center_phones(&cell(2), &cell(3));
        records.push(center_record(profile, center, service, &phones));
    }

    records
}
