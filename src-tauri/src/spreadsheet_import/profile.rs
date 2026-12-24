//! Decides which parser, if any, reads a sheet.
//!
//! A sheet is recognized by its header and row shapes, never by trust in its
//! name alone: navigation sheets, pager sheets and tables without enough
//! phone-bearing rows yield no profile and are not imported as contacts.

use super::{
    agenda::is_agenda_tabular_header,
    service::resolve_service_row_label,
    text::{clean, has_letters, has_phone_like_number, infer_area_from_label, is_meaningful_service_label, normalize_ascii, normalize_marker, prettify_label},
    workbook::SheetData,
};

const HEADER_SCAN_ROWS: usize = 5;
const HEADER_SCAN_COLUMNS: usize = 4;
const SERVICE_SIGNAL_ROWS: usize = 8;
const FLAT_SIGNAL_ROWS: usize = 20;
/// Fewer label-and-phone rows than this is a table that only looks like a
/// contact list.
const MIN_FLAT_PHONE_BEARING_ROWS: usize = 3;
const MIN_SERVICE_HEADER_SCORE: i32 = 3;
const MIN_CENTERS_HEADER_SCORE: i32 = 7;
const MIN_CANONICAL_CENTERS_HEADER_SCORE: i32 = 6;

const CENTERS_SLUG: &str = "centros-de-salud";
const AGENDA_SLUG: &str = "agenda";
/// A duplicate of the Agenda sheet and its index: they share the Agenda header
/// without being department books.
const AGENDA_HEADER_NON_DEPARTMENT_SLUGS: [&str; 2] = ["agenda-3", "departamentos"];
const NAVIGATION_SLUG_PREFIX: &str = "indice";
/// Reference copies and reconciliation output; never live directory data.
const NAVIGATION_SLUGS: [&str; 3] = ["original", "importacion-json", "conflictos"];
const BEEPERS_SLUG_PREFIX: &str = "buscas";

const FORMAT_AGENDA: &str = "exportación cruda de agenda tabular";
const FORMAT_AGENDA_DEPARTMENT: &str = "exportación cruda de agenda tabular (hoja de departamento)";
const FORMAT_CENTERS: &str = "exportación cruda de centros de salud";
const FORMAT_SERVICE: &str = "exportación cruda de hoja de servicios";
const FORMAT_MIXED: &str = "hoja de cálculo cruda mixta";

/// Slug, area and department of the service sheets known by name.
const SERVICE_SHEETS: [(&str, &str, &str); 6] = [
    ("admision-central", "gestion-administracion", "Admisión Central"),
    ("rayos", "especialidades", "Rayos"),
    ("secretarias", "gestion-administracion", "Secretarías"),
    ("urgencias", "sanitaria-asistencial", "Urgencias"),
    ("hospitales-de-dia", "sanitaria-asistencial", "Hospitales de día"),
    ("umi", "sanitaria-asistencial", "UMI"),
];
const SERVICE_SHEET_ALIASES: [(&str, &str); 1] = [("secretarias-medicas", "secretarias")];

const CENTER_HEADERS: [&str; 4] = ["CENTROSDESALUD", "CENTRO", "CENTRODESALUD", "CENTROYDIRECCION"];
const CENTER_SERVICE_HEADERS: [&str; 4] = ["SERVICIO", "UNIDAD", "AREA", "TIPO"];
const LONG_NUMBER_HEADERS: [&str; 5] = ["NUMEROLARGO", "TELEFONOLARGO", "TLFLARGO", "LARGO", "TELEFONO"];
const SHORT_NUMBER_HEADERS: [&str; 5] = ["NUMEROCORTO", "NUMEROINTERNO", "EXTENSION", "CORTO", "TLFCORTO"];
const SERVICE_LABEL_HEADERS: [&str; 5] = ["SERVICIO", "NOMBRE", "NOMBREVISIBLE", "CONTACTO", "UNIDAD"];
const SERVICE_PHONE_HEADERS: [&str; 5] = ["NUMERO", "NUMEROLARGO", "TELEFONO", "TLF", "EXTENSION"];
const STRICT_SERVICE_LABEL_HEADERS: [&str; 2] = ["SERVICIO", "UNIDAD"];
const INDEX_SECTION_MARKERS: [&str; 2] = ["INDICEAGENDA", "INDICEAGENDAHOSPITALARIA"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SheetParser {
    Centers,
    Service,
    Tabular,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DetectionConfidence {
    High,
    Medium,
    Low,
}

impl DetectionConfidence {
    pub fn as_str(self) -> &'static str {
        match self {
            DetectionConfidence::High => "high",
            DetectionConfidence::Medium => "medium",
            DetectionConfidence::Low => "low",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetProfile {
    pub parser: SheetParser,
    pub canonical_slug: String,
    pub department: String,
    pub area: Option<&'static str>,
    pub rows_to_skip: usize,
    pub detected_format: &'static str,
    pub detection_confidence: DetectionConfidence,
}

/// True for the pager sheets, which feed the beeper store, not the contacts.
pub fn is_beepers_sheet(slug: &str) -> bool {
    slug.starts_with(BEEPERS_SLUG_PREFIX)
}

fn is_navigation_sheet(slug: &str) -> bool {
    NAVIGATION_SLUGS.contains(&slug) || slug.starts_with(NAVIGATION_SLUG_PREFIX)
}

fn header_markers(row: &[String]) -> Vec<String> {
    row.iter().take(HEADER_SCAN_COLUMNS).map(|cell| normalize_marker(cell)).collect()
}

fn marker_in(markers: &[String], index: usize, accepted: &[&str]) -> bool {
    markers.get(index).is_some_and(|marker| accepted.contains(&marker.as_str()))
}

pub fn score_centers_header(row: &[String]) -> u32 {
    let markers = header_markers(row);

    [(&CENTER_HEADERS[..], 3), (&CENTER_SERVICE_HEADERS[..], 2), (&LONG_NUMBER_HEADERS[..], 2), (&SHORT_NUMBER_HEADERS[..], 2)]
        .iter()
        .enumerate()
        .filter(|(index, (accepted, _))| marker_in(&markers, *index, accepted))
        .map(|(_, (_, points))| points)
        .sum()
}

/// A phone column header, including the numbered `Número N` columns.
fn is_service_phone_header(marker: &str) -> bool {
    SERVICE_PHONE_HEADERS.contains(&marker)
        || marker.strip_prefix("NUMERO").is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
}

fn has_phone_header(markers: &[String]) -> bool {
    markers.iter().skip(1).any(|marker| is_service_phone_header(marker))
}

fn score_service_header(row: &[String]) -> u32 {
    let markers = header_markers(row);
    let label_points = if marker_in(&markers, 0, &SERVICE_LABEL_HEADERS) { 2 } else { 0 };
    let phone_points = if has_phone_header(&markers) { 2 } else { 0 };

    label_points + phone_points
}

fn has_strict_service_header(row: &[String]) -> bool {
    let markers = header_markers(row);
    marker_in(&markers, 0, &STRICT_SERVICE_LABEL_HEADERS) && has_phone_header(&markers)
}

/// Best-scoring row among the first rows; `(-1, -1)` for a sheet without rows.
fn detect_header_row(rows: &[Vec<String>], scorer: fn(&[String]) -> u32) -> (i32, i32) {
    let mut best = (-1, -1);

    for (index, row) in rows.iter().take(HEADER_SCAN_ROWS).enumerate() {
        let score = scorer(row) as i32;
        if score > best.1 {
            best = (index as i32, score);
        }
    }

    best
}

#[derive(Debug, Default)]
struct ServiceSignals {
    score: u32,
    phone_bearing_rows: u32,
    continuation_rows: u32,
    section_rows: u32,
    meaningful_label_rows: u32,
}

fn count_phone_like_tail_cells(cells: &[String]) -> usize {
    cells.iter().skip(1).filter(|cell| has_phone_like_number(cell)).count()
}

fn is_section_row(cells: &[String]) -> bool {
    let first = cells.first().map(String::as_str).unwrap_or_default();

    cells.iter().filter(|cell| !cell.is_empty()).count() == 1
        && is_meaningful_service_label(first)
        && !INDEX_SECTION_MARKERS.contains(&normalize_marker(first).as_str())
}

fn analyze_service_rows(rows: &[Vec<String>], start: usize) -> ServiceSignals {
    let mut signals = ServiceSignals::default();

    for row in rows.iter().skip(start).take(SERVICE_SIGNAL_ROWS) {
        let cells: Vec<String> = row.iter().map(|cell| clean(cell)).collect();
        let label_is_meaningful = is_meaningful_service_label(&resolve_service_row_label(&cells));
        let has_phone = count_phone_like_tail_cells(&cells) > 0;

        if label_is_meaningful {
            signals.meaningful_label_rows += 1;
        }

        if label_is_meaningful && has_phone {
            signals.score += 2;
            signals.phone_bearing_rows += 1;
        }

        if cells.first().is_none_or(|cell| cell.is_empty()) && has_phone {
            signals.score += 1;
            signals.continuation_rows += 1;
        }

        if is_section_row(&cells) {
            signals.section_rows += 1;
        }
    }

    signals
}

/// Rows with letters in the first cell and a phone in another. Unlike the
/// service signals, all-uppercase labels count here.
fn count_flat_phone_bearing_rows(rows: &[Vec<String>], start: usize) -> usize {
    rows.iter()
        .skip(start)
        .take(FLAT_SIGNAL_ROWS)
        .filter(|row| {
            let cells: Vec<String> = row.iter().map(|cell| clean(cell)).collect();
            cells.first().is_some_and(|first| has_letters(first)) && count_phone_like_tail_cells(&cells) > 0
        })
        .count()
}

fn canonical_service_slug(sheet: &SheetData) -> Option<&'static str> {
    let lookup = |slug: &str| {
        SERVICE_SHEETS
            .iter()
            .map(|(canonical, _, _)| (*canonical, *canonical))
            .chain(SERVICE_SHEET_ALIASES)
            .find(|(alias, _)| *alias == slug)
            .map(|(_, canonical)| canonical)
    };

    lookup(&normalize_ascii(&sheet.name)).or_else(|| lookup(&sheet.slug))
}

/// "Sheet1", "Hoja 2", "Plan3": tab names the spreadsheet assigned by itself.
fn is_generic_sheet_name(cleaned_name: &str) -> bool {
    if cleaned_name.is_empty() {
        return true;
    }

    let slug = normalize_ascii(cleaned_name);
    ["sheet", "hoja", "plan"]
        .iter()
        .any(|prefix| slug.strip_prefix(prefix).is_some_and(|suffix| suffix.bytes().all(|b| b.is_ascii_digit())))
}

/// Department for a sheet not known by name: its tab name, unless that name is
/// a spreadsheet default, in which case the first labelled row names it.
fn derive_department(sheet: &SheetData, first_data_row: usize) -> String {
    let cleaned_name = clean(&sheet.name);

    if !is_generic_sheet_name(&cleaned_name) {
        return prettify_label(&cleaned_name);
    }

    sheet
        .rows
        .iter()
        .take(SERVICE_SIGNAL_ROWS)
        .skip(first_data_row)
        .map(|row| resolve_service_row_label(&row.iter().map(|cell| clean(cell)).collect::<Vec<_>>()))
        .find(|label| !label.is_empty())
        .map_or_else(|| prettify_label(&sheet.name), |label| prettify_label(&label))
}

fn agenda_profile(sheet: &SheetData) -> Option<SheetProfile> {
    let tabular = |canonical_slug: &str, department: String, detected_format| SheetProfile {
        parser: SheetParser::Tabular,
        canonical_slug: canonical_slug.to_owned(),
        department,
        area: None,
        rows_to_skip: 1,
        detected_format,
        detection_confidence: DetectionConfidence::High,
    };

    if sheet.slug == AGENDA_SLUG {
        Some(tabular(AGENDA_SLUG, String::new(), FORMAT_AGENDA))
    } else if AGENDA_HEADER_NON_DEPARTMENT_SLUGS.contains(&sheet.slug.as_str()) {
        None
    } else {
        // Any other sheet with the Agenda header is one department's book.
        Some(tabular(&sheet.slug, clean(&sheet.name), FORMAT_AGENDA_DEPARTMENT))
    }
}

fn service_profile(canonical_slug: String, department: String, area: Option<&'static str>, rows_to_skip: usize, confidence: DetectionConfidence) -> SheetProfile {
    SheetProfile {
        parser: SheetParser::Service,
        canonical_slug,
        department,
        area,
        rows_to_skip,
        detected_format: FORMAT_SERVICE,
        detection_confidence: confidence,
    }
}

/// Profile of a sheet read with the service-sheet heuristics, or `None`.
fn heuristic_profile(sheet: &SheetData) -> Option<SheetProfile> {
    let (centers_index, centers_score) = detect_header_row(&sheet.rows, score_centers_header);
    let is_canonical_centers_sheet = sheet.slug == CENTERS_SLUG && centers_score >= MIN_CANONICAL_CENTERS_HEADER_SCORE;

    if centers_score >= MIN_CENTERS_HEADER_SCORE || is_canonical_centers_sheet {
        return Some(SheetProfile {
            parser: SheetParser::Centers,
            canonical_slug: CENTERS_SLUG.to_owned(),
            department: "Centros de salud".to_owned(),
            area: Some("otros"),
            rows_to_skip: (centers_index + 1) as usize,
            detected_format: FORMAT_CENTERS,
            detection_confidence: DetectionConfidence::High,
        });
    }

    let (header_index, header_score) = detect_header_row(&sheet.rows, score_service_header);
    let has_header = header_score >= MIN_SERVICE_HEADER_SCORE;
    let header_index = header_index.max(0) as usize;
    let rows_after_header = header_index + 1;
    let signals = analyze_service_rows(&sheet.rows, if has_header { rows_after_header } else { header_index });
    let has_structure = signals.section_rows >= 1 || signals.continuation_rows >= 1;
    let header_backed = has_header && signals.phone_bearing_rows >= 1 && has_structure;
    let raw_evidence = signals.score >= 5 && signals.phone_bearing_rows >= 2 && signals.meaningful_label_rows >= 2 && has_structure;
    let canonical = canonical_service_slug(sheet);
    let minimal_canonical_evidence = has_header
        && sheet.rows.get(header_index).is_some_and(|row| has_strict_service_header(row))
        && signals.phone_bearing_rows >= 1
        && signals.meaningful_label_rows >= 1;

    if let Some(canonical) = canonical.filter(|_| header_backed || raw_evidence || minimal_canonical_evidence) {
        let (_, area, department) = SERVICE_SHEETS.iter().find(|(slug, _, _)| *slug == canonical)?;
        let confidence = if header_backed || raw_evidence { DetectionConfidence::High } else { DetectionConfidence::Medium };

        return Some(service_profile(canonical.to_owned(), (*department).to_owned(), Some(area), if has_header { rows_after_header } else { 1 }, confidence));
    }

    let first_data_row = if has_header { rows_after_header } else { 0 };
    let department = derive_department(sheet, first_data_row);
    let derived = |confidence| service_profile(normalize_ascii(&department), department.clone(), infer_area_from_label(&department), first_data_row, confidence);
    let strong_raw_evidence = signals.score >= 8
        && signals.phone_bearing_rows >= 3
        && signals.meaningful_label_rows >= 2
        && signals.section_rows >= 1
        && signals.continuation_rows >= 1;

    if header_backed || strong_raw_evidence {
        return Some(derived(if has_header { DetectionConfidence::High } else { DetectionConfidence::Medium }));
    }

    // A flat label-and-phone table has no sections or continuation rows, so
    // none of the evidence above applies; enough such rows still make it a list.
    (count_flat_phone_bearing_rows(&sheet.rows, first_data_row) >= MIN_FLAT_PHONE_BEARING_ROWS).then(|| derived(DetectionConfidence::Low))
}

pub fn detect_sheet_profile(sheet: &SheetData) -> Option<SheetProfile> {
    if sheet.rows.is_empty() || is_navigation_sheet(&sheet.slug) {
        return None;
    }

    if is_agenda_tabular_header(&sheet.rows[0]) {
        return agenda_profile(sheet);
    }

    if is_beepers_sheet(&sheet.slug) {
        return None;
    }

    heuristic_profile(sheet)
}

/// One format and confidence for the whole workbook: the format when every
/// sheet agrees, and the lowest confidence found.
pub fn summarize_detected_format(profiles: &[SheetProfile]) -> (&'static str, DetectionConfidence) {
    let has = |confidence| profiles.iter().any(|profile| profile.detection_confidence == confidence);
    let confidence = if has(DetectionConfidence::Low) {
        DetectionConfidence::Low
    } else if has(DetectionConfidence::Medium) {
        DetectionConfidence::Medium
    } else {
        DetectionConfidence::High
    };
    let first_format = profiles.first().map(|profile| profile.detected_format);
    let is_single_format = first_format.is_some() && profiles.iter().all(|profile| Some(profile.detected_format) == first_format);

    (if is_single_format { first_format.unwrap_or(FORMAT_MIXED) } else { FORMAT_MIXED }, confidence)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn department_of(tab: &str) -> String {
        let sheet = SheetData { name: tab.to_owned(), slug: normalize_ascii(tab), rows: Vec::new(), shifted_start: false };
        derive_department(&sheet, 0)
    }

    // The departments the Agenda's service filters (DIRECTORY_INDEX_ITEMS) list
    // are these outputs; the renderer test keeps its fixture in step with them.
    #[test]
    fn tab_names_become_the_departments_the_service_filters_list() {
        for (tab, department) in [
            ("Telefonos_emergencias", "Telefonos Emergencias"),
            ("Corporativos", "Corporativos"),
            ("Plantas_Hospitalización", "Plantas Hospitalización"),
            ("Trabajadores_Sociales", "Trabajadores Sociales"),
            ("Quirófanos", "Quirófanos"),
            ("Atención_Al_Usuario", "Atención Al Usuario"),
            ("Adm_Citas_CCEE_Mañana", "Adm Citas CCEE Mañana"),
            ("Adm_Citas_CCEE_Tarde", "Adm Citas CCEE Tarde"),
            ("Citas_Varios_Servicios", "Citas Varios Servicios"),
            ("CCEE_5ª", "CCEE 5ª"),
            ("CCEE_5_Bloque_Central", "CCEE 5 Bloque Central"),
            ("CCEE_2_A_Izquierda", "CCEE 2 A Izquierda"),
            ("Supervisores_por_planta", "Supervisores Por Planta"),
            ("Supervisores_por_servicios", "Supervisores Por Servicios"),
            ("Direcciones_y_subdirecciones", "Direcciones Y Subdirecciones"),
            ("Rehabilitación", "Rehabilitación"),
            ("Laboratorios", "Laboratorios"),
            ("Almacenes", "Almacenes"),
            ("Sindicatos", "Sindicatos"),
            ("Telecomunicaciones", "Telecomunicaciones"),
        ] {
            assert_eq!(department_of(tab), department, "{tab}");
        }
    }

    // The named service sheets keep the spelling of SERVICE_SHEETS, not the title case.
    #[test]
    fn the_named_service_tabs_keep_their_own_department_spelling() {
        for (tab, department) in [
            ("Admisión_Central", "Admisión Central"),
            ("Hospitales_de_día", "Hospitales de día"),
            ("Rayos", "Rayos"),
            ("UMI", "UMI"),
            ("Urgencias", "Urgencias"),
            ("Secretarías", "Secretarías"),
        ] {
            let sheet = SheetData { name: tab.to_owned(), slug: normalize_ascii(tab), rows: Vec::new(), shifted_start: false };
            let canonical = canonical_service_slug(&sheet).unwrap_or_else(|| panic!("{tab} is a named service sheet"));
            let (_, _, named) = SERVICE_SHEETS.iter().find(|(slug, _, _)| *slug == canonical).unwrap();

            assert_eq!(*named, department, "{tab}");
        }
    }
}
