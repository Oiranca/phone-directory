//! Parser for the tabular "Agenda" layout: one contact per row, with
//! `Nombre | Categoría | Servicio`, a variable set of phone columns, and a fixed
//! trailer of schedule, confidentiality and location columns.
//!
//! Columns are located by header name only, never guessed from row content.

use super::{
    profile::SheetProfile,
    row::{build_stable_external_id, flag, BeeperEntry, ImportRow, PhoneEntry},
    text::{aliases_from_label, clean, clean_note_fragments, detect_privacy, extract_numbers, normalize_display_name, normalize_marker, parse_si_no_flag},
    workbook::SheetData,
};

const IDENTITY_HEADERS: [&str; 3] = ["NOMBRE", "CATEGORIA", "SERVICIO"];
/// Required after the identity columns, in this order; other columns may sit
/// between them.
const TRAILER_HEADERS: [&str; 7] = ["HORARIO", "CONFIDENCIAL", "EDIFICIO", "PLANTA", "SECTOR", "SECCION", "COMENTARIOS"];
/// Explicit phone columns accept three-digit extensions.
const AGENDA_PHONE_DIGITS: usize = 3;
const PLANTA_PREFIX: &str = "planta ";

/// Categoría values of the hospital's Agenda export and the record type each
/// one stands for. Keys are display-name normalized.
const CATEGORY_TYPES: [(&str, &str); 22] = [
    ("enfermero/a", "person"),
    ("doctora/or", "person"),
    ("secretario/a", "person"),
    ("jefe/a", "supervision"),
    ("administrativo/a", "person"),
    ("supervisor/a", "supervision"),
    ("tecnico/a", "person"),
    ("fotografo/a", "person"),
    ("informatica/o", "person"),
    ("ilustrador/a", "person"),
    ("dietista", "person"),
    ("auxiliar administrativo/a", "person"),
    ("directora/or", "supervision"),
    ("jefe/a de estudio", "supervision"),
    ("encargado/a", "supervision"),
    ("fisico/a", "person"),
    ("subdirectora/or", "supervision"),
    ("gobernante/a", "supervision"),
    ("auxiliar", "person"),
    ("ingeniera/o", "person"),
    ("periodista", "person"),
    ("axuliar tecnico sanitario/a", "person"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct LabelledColumn {
    index: usize,
    label: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct AgendaColumns {
    numbers: Vec<LabelledColumn>,
    faxes: Vec<LabelledColumn>,
    beepers: Vec<usize>,
    corporate: Vec<LabelledColumn>,
    schedule: usize,
    confidential: usize,
    building: usize,
    floor: usize,
    sector: usize,
    section: usize,
    comments: usize,
}

/// The number of a `NUMERO3`-style header: digits with no leading zero.
fn numbered_suffix<'a>(marker: &'a str, prefix: &str) -> Option<&'a str> {
    let suffix = marker.strip_prefix(prefix)?;
    let is_number = suffix.bytes().all(|b| b.is_ascii_digit()) && suffix.bytes().next().is_some_and(|first| first != b'0');

    is_number.then_some(suffix)
}

fn resolve_agenda_columns(header_row: &[String]) -> Option<AgendaColumns> {
    let markers: Vec<String> = header_row.iter().map(|cell| normalize_marker(cell)).collect();

    if !IDENTITY_HEADERS.iter().enumerate().all(|(index, header)| markers.get(index).is_some_and(|marker| marker == header)) {
        return None;
    }

    let after_identity = IDENTITY_HEADERS.len();
    let trailer: Vec<usize> = TRAILER_HEADERS
        .iter()
        .map(|header| markers.iter().skip(after_identity).position(|marker| marker == header).map(|offset| offset + after_identity))
        .collect::<Option<_>>()?;

    if !trailer.windows(2).all(|pair| pair[0] < pair[1]) {
        return None;
    }

    let mut columns = AgendaColumns {
        numbers: Vec::new(),
        faxes: Vec::new(),
        beepers: Vec::new(),
        corporate: Vec::new(),
        schedule: trailer[0],
        confidential: trailer[1],
        building: trailer[2],
        floor: trailer[3],
        sector: trailer[4],
        section: trailer[5],
        comments: trailer[6],
    };

    for (index, marker) in markers.iter().enumerate().skip(after_identity) {
        if let Some(number) = numbered_suffix(marker, "NUMERO") {
            columns.numbers.push(LabelledColumn { index, label: format!("Número {number}") });
        } else if marker == "FAX" {
            columns.faxes.push(LabelledColumn { index, label: "Fax".to_owned() });
        } else if numbered_suffix(marker, "BUSCA").is_some() {
            columns.beepers.push(index);
        } else if marker == "CORPORATIVO" {
            columns.corporate.push(LabelledColumn { index, label: "Corporativo".to_owned() });
        } else if let Some(number) = numbered_suffix(marker, "CORPORATIVO") {
            columns.corporate.push(LabelledColumn { index, label: format!("Corporativo {number}") });
        }
    }

    let has_contact_column = !(columns.numbers.is_empty() && columns.faxes.is_empty() && columns.beepers.is_empty() && columns.corporate.is_empty());
    has_contact_column.then_some(columns)
}

pub fn is_agenda_tabular_header(header_row: &[String]) -> bool {
    resolve_agenda_columns(header_row).is_some()
}

/// "Planta 4" is stored as "4": the display adds the word back.
fn strip_planta_prefix(value: &str) -> String {
    let trimmed = clean(value);
    let has_prefix = trimmed.get(..PLANTA_PREFIX.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(PLANTA_PREFIX));

    if has_prefix && trimmed.len() > PLANTA_PREFIX.len() { clean(&trimmed[PLANTA_PREFIX.len()..]) } else { trimmed }
}

/// Categoría is the only source of the record type; an unknown one is "other".
fn classify_agenda_type(category: &str) -> &'static str {
    let key = normalize_display_name(category);

    CATEGORY_TYPES.iter().find(|(known, _)| *known == key).map_or("other", |(_, record_type)| record_type)
}

fn is_section_divider(cells: &[String]) -> bool {
    let mut non_empty = cells.iter().enumerate().filter(|(_, cell)| !cell.is_empty());

    matches!((non_empty.next(), non_empty.next()), (Some((0, _)), None))
}

fn agenda_record(profile: &SheetProfile, columns: &AgendaColumns, row_index: usize, cells: &[String]) -> Option<ImportRow> {
    let cell = |index: usize| cells.get(index).map(String::as_str).unwrap_or_default();
    let (name, category, service) = (cell(0), cell(1), cell(2));
    let display_name = if name.is_empty() { service } else { name };

    if display_name.is_empty() {
        return None;
    }

    let comments = cell(columns.comments);
    let privacy = detect_privacy(comments);
    // The row's Confidencial flag covers every phone on the row.
    let confidential = parse_si_no_flag(cell(columns.confidential)) || privacy.confidential;
    let phones_of = |group: &[LabelledColumn], kind: &'static str| -> Vec<PhoneEntry> {
        group
            .iter()
            .flat_map(|column| {
                extract_numbers(cell(column.index), AGENDA_PHONE_DIGITS).into_iter().map(|number| PhoneEntry {
                    number,
                    label: column.label.clone(),
                    kind,
                    // "Principal" is the user's choice; an import never assigns it.
                    is_primary: false,
                    confidential,
                    no_patient_sharing: privacy.no_patient_sharing,
                    is_merged_duplicate: false,
                })
            })
            .collect()
    };
    let phones = [phones_of(&columns.numbers, "internal"), phones_of(&columns.faxes, "fax"), phones_of(&columns.corporate, "corporativo")].concat();
    // A pager code is stored as written and never mixed with the phones.
    let beepers = columns.beepers.iter().map(|index| cell(*index)).filter(|code| !code.is_empty()).map(|code| BeeperEntry { number: code.to_owned() }).collect();
    let floor = cell(columns.floor);

    let mut record = ImportRow {
        external_id: format!("{}-{}", profile.canonical_slug, build_stable_external_id(&[&row_index.to_string(), display_name, service])),
        record_type: classify_agenda_type(category).to_owned(),
        display_name: display_name.to_owned(),
        // The sheet has no area column; the department is the sheet itself.
        department: profile.department.clone(),
        service: service.to_owned(),
        role: category.to_owned(),
        schedule: cell(columns.schedule).to_owned(),
        building: cell(columns.building).to_owned(),
        floor: if floor.is_empty() { String::new() } else { strip_planta_prefix(floor) },
        sector: cell(columns.sector).to_owned(),
        section: cell(columns.section).to_owned(),
        aliases: aliases_from_label(display_name),
        notes: clean_note_fragments(&[comments]).join(" | "),
        status: "active".to_owned(),
        phone1_is_primary: flag(false),
        phone1_confidential: flag(phones.first().is_some_and(|phone| phone.confidential)),
        phone1_no_patient_sharing: flag(phones.first().is_some_and(|phone| phone.no_patient_sharing)),
        beepers: Some(beepers),
        ..ImportRow::default()
    };

    if let Some(first) = phones.first() {
        record.phone1_label = first.label.clone();
        record.phone1_number = first.number.clone();
        record.phone1_kind = first.kind.to_owned();
    }

    if let Some(second) = phones.get(1) {
        record.phone2_label = second.label.clone();
        record.phone2_number = second.number.clone();
        record.phone2_kind = second.kind.to_owned();
        record.phone2_is_primary = flag(false);
        record.phone2_confidential = flag(second.confidential);
        record.phone2_no_patient_sharing = flag(second.no_patient_sharing);
    }

    record.phones = Some(phones);
    Some(record)
}

pub fn normalize_tabular_agenda_sheet(sheet: &SheetData, profile: &SheetProfile) -> Vec<ImportRow> {
    let Some(columns) = sheet.rows.first().and_then(|header| resolve_agenda_columns(header)) else { return Vec::new() };

    sheet
        .rows
        .iter()
        .skip(profile.rows_to_skip)
        .enumerate()
        .filter_map(|(row_index, row)| {
            let cells: Vec<String> = row.iter().map(|cell| clean(cell)).collect();
            // A lone first cell ("Letra A") divides sections; it is no contact.
            if is_section_divider(&cells) { None } else { agenda_record(profile, &columns, row_index, &cells) }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::spreadsheet_import::test_support::inputs_differing_from_electron;

    const NONE: Vec<String> = Vec::new();

    #[test]
    fn strip_planta_prefix_matches_electron() {
        assert_eq!(inputs_differing_from_electron("stripPlantaPrefix", |input| json!(strip_planta_prefix(input))), NONE);
    }
}
