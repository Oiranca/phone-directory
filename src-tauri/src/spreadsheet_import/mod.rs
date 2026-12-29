//! Import of XLSX, XLS and ODS workbooks: turns the hospital's spreadsheet
//! layouts into flat import rows and pager records.
//!
//! This is the Tauri port of the Electron spreadsheet importer and is held to
//! its output by the golden files under `tests/fixtures/spreadsheet-parity`.

mod agenda;
mod beepers;
mod centers;
mod deadline;
mod general_format;
mod grid;
mod merge;
mod ods;
mod profile;
mod row;
mod service;
mod text;
mod workbook;
mod xls_scan;
mod zip_preflight;

#[cfg(test)]
use serde_json::{json, Value};

use crate::import_rows::{build_rows_preview, ParsedRows};
use beepers::{parse_beeper_sheets, BeeperSheet, BeepersParseResult, ParsedBeeperRecord};
use deadline::Deadline;
use grid::CellBudget;
pub(crate) use merge::GENERIC_AGENDA_DISPLAY_NAME;
use profile::{detect_sheet_profile, is_beepers_sheet, summarize_detected_format, DetectionConfidence, SheetParser};
use row::ImportRow;
pub(crate) use text::{canonical_department, is_shouted, normalize_display_name};
use workbook::SheetData;

pub(crate) const MAX_IMPORT_SIZE_BYTES: usize = 5 * 1024 * 1024;
const MAX_IMPORT_ROWS: usize = 5000;
/// The tab name a spreadsheet gives a CSV file it opens.
const CSV_SHEET_NAME: &str = "Sheet1";
const MAX_SHEETS: usize = 100;
const MAX_CELLS: usize = 250_000;
/// The text of every cell of a workbook, repeats and shared strings counted
/// once per cell. Real directories hold a fraction of this.
const MAX_CELL_TEXT_BYTES: u64 = 25 * 1024 * 1024;
const SUPPORTED_EXTENSIONS: [&str; 3] = [".ods", ".xlsx", ".xls"];

const TOO_LARGE: &str = "El archivo supera el tamaño máximo permitido de 5 MB. Divide el archivo antes de importarlo.";
const UNSUPPORTED_EXTENSION: &str = "Formato no soportado. Usa CSV, ODS, XLSX o XLS.";
const NO_SUPPORTED_SHEETS: &str =
    "No se encontraron hojas soportadas para importar. Usa Admisión Central, Urgencias, Rayos, Secretarías, Hospitales de día, UMI o Centros de salud.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpreadsheetNormalization {
    pub rows: Vec<ImportRow>,
    pub detected_format: &'static str,
    pub detection_confidence: DetectionConfidence,
    pub beepers: BeepersParseResult,
}

impl SpreadsheetNormalization {
    /// The result in the shape the import preview was built from in Electron.
    #[cfg(test)]
    pub fn to_json(&self) -> Value {
        json!({
            "rows": self.rows.iter().map(ImportRow::to_columns).collect::<Vec<_>>(),
            "detectedFormat": self.detected_format,
            "detectionConfidence": self.detection_confidence.as_str(),
            "beepersParseResult": {
                "records": self.beepers.records.iter().map(ParsedBeeperRecord::to_json).collect::<Vec<_>>(),
                "parsedCellCount": self.beepers.parsed_cell_count,
                "skippedRowCount": self.beepers.skipped_row_count,
            },
            "beepersSkippedRowCount": self.beepers.skipped_row_count,
            // Social handles are imported as contacts, so none is ever skipped.
            "socialHandleSkippedRowCount": 0,
        })
    }
}

/// A sheet that is imported must not have shifted columns; one that is ignored may.
fn refuse_shifted_start(sheet: &SheetData) -> Result<(), String> {
    if sheet.shifted_start { Err(workbook::XLS_STARTS_AFTER_FIRST_COLUMN.to_owned()) } else { Ok(()) }
}

/// Normalizes every supported sheet, with no cap on the rows.
fn normalize_sheets(sheets: &[SheetData], deadline: Deadline) -> Result<SpreadsheetNormalization, String> {
    let mut records = Vec::new();
    let mut profiles = Vec::new();
    let mut beeper_sheets = Vec::new();

    for sheet in sheets.iter().filter(|sheet| !sheet.rows.is_empty()) {
        deadline.check()?;
        if is_beepers_sheet(&sheet.slug) {
            refuse_shifted_start(sheet)?;
            beeper_sheets.push(BeeperSheet { name: &sheet.name, rows: &sheet.rows });
            continue;
        }

        let Some(profile) = detect_sheet_profile(sheet) else { continue };
        refuse_shifted_start(sheet)?;

        records.extend(match profile.parser {
            SheetParser::Centers => centers::normalize_centers_sheet(sheet, &profile),
            SheetParser::Tabular => agenda::normalize_tabular_agenda_sheet(sheet, &profile),
            SheetParser::Service => service::normalize_service_sheet(sheet, &profile),
        });
        profiles.push(profile);
    }

    let beepers = parse_beeper_sheets(&beeper_sheets);

    // A workbook of pager sheets alone is a valid import.
    if records.is_empty() && beepers.parsed_cell_count == 0 {
        return Err(NO_SUPPORTED_SHEETS.to_owned());
    }

    let (detected_format, detection_confidence) = summarize_detected_format(&profiles);

    Ok(SpreadsheetNormalization { rows: merge::merge_records_by_display_name(records, deadline)?, detected_format, detection_confidence, beepers })
}

fn normalize_workbook_before(file_name: &str, bytes: &[u8], deadline: Deadline) -> Result<SpreadsheetNormalization, String> {
    let sheets = workbook::read_workbook_sheets(file_name, bytes, &mut CellBudget::with_deadline(deadline))?;
    normalize_sheets(&sheets, deadline)
}

fn normalize_workbook(file_name: &str, bytes: &[u8]) -> Result<SpreadsheetNormalization, String> {
    normalize_workbook_before(file_name, bytes, Deadline::for_import())
}

fn check_row_count(normalized: SpreadsheetNormalization) -> Result<SpreadsheetNormalization, String> {
    if normalized.rows.len() > MAX_IMPORT_ROWS {
        return Err(format!("El archivo supera el límite máximo de {MAX_IMPORT_ROWS} filas. Divide el archivo e importa en lotes."));
    }

    Ok(normalized)
}

fn has_supported_extension(file_name: &str) -> bool {
    let lowered = file_name.to_lowercase();
    SUPPORTED_EXTENSIONS.iter().any(|extension| lowered.ends_with(extension))
}

/// Reads a workbook selected for import, enforcing the file-size and row limits.
fn read_spreadsheet_import(file_name: &str, bytes: &[u8]) -> Result<SpreadsheetNormalization, String> {
    if bytes.len() > MAX_IMPORT_SIZE_BYTES {
        return Err(TOO_LARGE.to_owned());
    }

    if !has_supported_extension(file_name) {
        return Err(UNSUPPORTED_EXTENSION.to_owned());
    }

    check_row_count(normalize_workbook(file_name, bytes)?)
}

/// Validated records and preview of the normalized rows, with the pagers the
/// workbook carries beside its contacts.
fn rows_preview(normalized: &SpreadsheetNormalization, file_name: &str, editor: &str) -> ParsedRows {
    let rows: Vec<_> = normalized.rows.iter().map(ImportRow::to_columns).collect();
    let mut parsed = build_rows_preview(&rows, file_name, editor);
    parsed.preview["detectedFormat"] = normalized.detected_format.into();
    parsed.preview["detectionConfidence"] = normalized.detection_confidence.as_str().into();
    parsed.preview["beepersSkippedRowCount"] = normalized.beepers.skipped_row_count.into();
    parsed.preview["parsedBeepersCellCount"] = normalized.beepers.parsed_cell_count.into();
    parsed.preview["incomingBeeperRecordCount"] = normalized.beepers.records.len().into();
    parsed.beepers = normalized.beepers.records.iter().map(ParsedBeeperRecord::to_json).collect();
    parsed
}

pub(crate) fn too_large() -> String {
    TOO_LARGE.to_owned()
}

/// Reads an ODS, XLS or XLSX file into validated records and its preview.
pub(crate) fn parse_spreadsheet(contents: &[u8], file_name: &str, editor: &str) -> Result<ParsedRows, String> {
    Ok(rows_preview(&read_spreadsheet_import(file_name, contents)?, file_name, editor))
}

/// Reads a CSV that is a sheet saved as text rather than the import template.
/// It is one sheet named after its file and goes through the sheet heuristics.
pub(crate) fn parse_sheet_csv(rows: Vec<Vec<String>>, file_name: &str, editor: &str) -> Result<ParsedRows, String> {
    // Electron held a CSV to the same sheet-area limit as any workbook.
    let width = rows.iter().map(Vec::len).max().unwrap_or(0);
    let deadline = Deadline::for_import();
    CellBudget::with_deadline(deadline).spend((rows.len() as u64).saturating_mul(width as u64))?;
    let sheet = SheetData { name: CSV_SHEET_NAME.to_owned(), slug: workbook::sheet_slug(CSV_SHEET_NAME, file_name), rows: grid::text_rows(rows), shifted_start: false };

    Ok(rows_preview(&check_row_count(normalize_sheets(&[sheet], deadline)?)?, file_name, editor))
}

#[cfg(test)]
mod parity_tests;

#[cfg(test)]
mod test_support {
    use std::{fs, path::PathBuf};

    use serde_json::Value;

    /// `(input, expected)` pairs the Electron helper `name` produced.
    pub fn electron_helper_cases(name: &str) -> Vec<(String, Value)> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spreadsheet-parity/helpers.golden.json");
        let goldens: Value = serde_json::from_slice(&fs::read(path).expect("helper golden file exists")).expect("helper golden file is JSON");

        goldens[name]
            .as_array()
            .unwrap_or_else(|| panic!("helper golden {name} exists"))
            .iter()
            .map(|case| (case[0].as_str().expect("helper input is text").to_owned(), case[1].clone()))
            .collect()
    }

    /// Inputs of helper `name` for which `actual` differs from Electron.
    pub fn inputs_differing_from_electron(name: &str, actual: impl Fn(&str) -> Value) -> Vec<String> {
        let cases = electron_helper_cases(name);
        assert!(!cases.is_empty(), "helper golden {name} has cases");

        cases.into_iter().filter(|(input, expected)| actual(input) != *expected).map(|(input, _)| input).collect()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{
        xls_scan::test_support::{xls, XlsSheet},
        zip_preflight::test_support::{build_zip, unicode_path_extra, EntrySpec},
        *,
    };

    const TOO_MANY_CELLS: &str = "El archivo supera el límite máximo de 250000 celdas. Divide el archivo antes de importarlo.";
    const TOO_MANY_SHEETS: &str = "El archivo supera el límite máximo de 100 hojas. Divide el archivo antes de importarlo.";
    const TOO_MANY_ROWS: &str = "El archivo supera el límite máximo de 5000 filas. Divide el archivo e importa en lotes.";

    pub(super) fn stored(name: &'static str, content: &str) -> EntrySpec {
        EntrySpec { deflate: false, ..EntrySpec::deflated(name, content.as_bytes()) }
    }

    pub(super) fn ods(tables: &str) -> Vec<u8> {
        let content = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?><office:document-content xmlns:office="urn:oasis:names:tc:opendocument:xmlns:office:1.0" xmlns:table="urn:oasis:names:tc:opendocument:xmlns:table:1.0" xmlns:text="urn:oasis:names:tc:opendocument:xmlns:text:1.0"><office:body><office:spreadsheet>{tables}</office:spreadsheet></office:body></office:document-content>"#
        );
        build_zip(&[stored("mimetype", "application/vnd.oasis.opendocument.spreadsheet"), stored("content.xml", &content)])
    }

    pub(super) fn text_cell(text: &str) -> String {
        format!(r#"<table:table-cell office:value-type="string"><text:p>{text}</text:p></table:table-cell>"#)
    }

    pub(super) fn contact_row(index: usize, row_attributes: &str) -> String {
        format!("<table:table-row{row_attributes}>{}{}</table:table-row>", text_cell(&format!("Servicio de prueba {index}")), text_cell(&format!("7{index:04}")))
    }

    pub(super) fn contact_table(name: &str, rows: &str) -> String {
        format!(r#"<table:table table:name="{name}">{rows}</table:table>"#)
    }

    pub(super) fn contact_rows(count: usize) -> String {
        (0..count).map(|index| contact_row(index, "")).collect()
    }

    /// The entries of a one-sheet workbook named `Listado`.
    fn xlsx_entries(sheet_xml: &str) -> Vec<EntrySpec> {
        let sheet = format!(r#"<?xml version="1.0" encoding="UTF-8"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{sheet_xml}</worksheet>"#);
        let workbook = r#"<?xml version="1.0" encoding="UTF-8"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Listado" sheetId="1" r:id="rId1"/></sheets></workbook>"#;
        let relationships = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/></Relationships>"#;

        let root_relationships = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>"#;

        vec![stored("_rels/.rels", root_relationships), stored("xl/workbook.xml", workbook), stored("xl/_rels/workbook.xml.rels", relationships), EntrySpec::deflated("xl/worksheets/sheet1.xml", sheet.as_bytes())]
    }

    pub(super) fn xlsx(sheet_xml: &str) -> Vec<u8> {
        build_zip(&xlsx_entries(sheet_xml))
    }

    /// A workbook whose only shared string is `text`, shown by `cells` cells of column A.
    pub(super) fn xlsx_repeating_shared_string(text: &str, cells: usize) -> Vec<u8> {
        let shared_strings = format!(r#"<?xml version="1.0" encoding="UTF-8"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" count="1" uniqueCount="1"><si><t>{text}</t></si></sst>"#);
        let rows: String = (1..=cells).map(|row| format!(r#"<row r="{row}"><c r="A{row}" t="s"><v>0</v></c></row>"#)).collect();
        let mut entries = xlsx_entries(&format!("<sheetData>{rows}</sheetData>"));
        entries.push(EntrySpec::deflated("xl/sharedStrings.xml", shared_strings.as_bytes()));
        build_zip(&entries)
    }

    /// Letters that deflate poorly, so a test file stays under the compression-ratio limit.
    pub(super) fn noise(length: usize) -> String {
        let mut state: u64 = 88172645463325252;
        (0..length)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                char::from(b'a' + (state % 26) as u8)
            })
            .collect()
    }

    pub(super) fn inline_cell(reference: &str, text: &str) -> String {
        format!(r#"<c r="{reference}" t="inlineStr"><is><t>{text}</t></is></c>"#)
    }

    fn error_of(result: Result<SpreadsheetNormalization, String>) -> String {
        result.expect_err("import is refused")
    }

    #[test]
    fn reads_contacts_from_a_flat_ods_sheet() {
        let normalized = normalize_workbook("listado.ods", &ods(&contact_table("Listado", &contact_rows(3)))).expect("flat sheet imports");

        assert_eq!(normalized.rows.iter().map(|row| row.display_name.as_str()).collect::<Vec<_>>(), ["Servicio de prueba 0", "Servicio de prueba 1", "Servicio de prueba 2"]);
    }

    #[test]
    fn expands_a_repeated_ods_row_into_one_contact_per_copy() {
        let rows = format!("{}{}", contact_rows(2), contact_row(2, r#" table:number-rows-repeated="2""#));

        let normalized = normalize_workbook("listado.ods", &ods(&contact_table("Listado", &rows))).expect("repeated row imports");

        // Both copies share name and number, so they merge into one contact.
        assert_eq!(normalized.rows.len(), 3);
        assert_eq!(normalized.rows[2].merged_source_ids, None);
    }

    #[test]
    fn ignores_the_empty_filler_row_a_spreadsheet_appends_to_a_sheet() {
        let filler = r#"<table:table-row table:number-rows-repeated="1048000"><table:table-cell table:number-columns-repeated="16384"/></table:table-row>"#;

        let normalized = normalize_workbook("listado.ods", &ods(&contact_table("Listado", &format!("{}{filler}", contact_rows(3)))));

        assert_eq!(normalized.map(|result| result.rows.len()), Ok(3));
    }

    #[test]
    fn refuses_an_ods_row_repeated_past_the_cell_limit() {
        let rows = format!("{}{}", contact_rows(2), contact_row(2, r#" table:number-rows-repeated="1000000""#));

        assert_eq!(error_of(normalize_workbook("listado.ods", &ods(&contact_table("Listado", &rows)))), TOO_MANY_CELLS);
    }

    #[test]
    fn refuses_an_ods_cell_repeated_past_the_cell_limit() {
        let wide = r#"<table:table-row><table:table-cell table:number-columns-repeated="250001" office:value-type="string"><text:p>x</text:p></table:table-cell></table:table-row>"#;

        assert_eq!(error_of(normalize_workbook("listado.ods", &ods(&contact_table("Listado", wide)))), TOO_MANY_CELLS);
    }

    #[test]
    fn refuses_an_ods_sheet_whose_cells_span_more_than_the_cell_limit() {
        let far = format!(r#"{}<table:table-row table:number-rows-repeated="125000"><table:table-cell/></table:table-row>{}"#, contact_rows(3), contact_row(3, ""));

        assert_eq!(error_of(normalize_workbook("listado.ods", &ods(&contact_table("Listado", &far)))), TOO_MANY_CELLS);
    }

    #[test]
    fn counts_the_cells_of_every_sheet_against_one_limit() {
        // Each sheet spans 2 x 62 501 cells: within the limit alone, not together.
        let sheet = |name: &str| contact_table(name, &format!(r#"{}<table:table-row table:number-rows-repeated="62497"><table:table-cell/></table:table-row>{}"#, contact_rows(3), contact_row(3, "")));

        assert!(normalize_workbook("listado.ods", &ods(&sheet("Uno"))).is_ok());
        assert_eq!(error_of(normalize_workbook("listado.ods", &ods(&format!("{}{}", sheet("Uno"), sheet("Dos"))))), TOO_MANY_CELLS);
    }

    #[test]
    fn refuses_more_sheets_than_the_sheet_limit() {
        let tables = |count: usize| (0..count).map(|index| contact_table(&format!("Listado {index}"), &contact_rows(3))).collect::<String>();

        assert!(normalize_workbook("listado.ods", &ods(&tables(MAX_SHEETS))).is_ok());
        assert_eq!(error_of(normalize_workbook("listado.ods", &ods(&tables(MAX_SHEETS + 1)))), TOO_MANY_SHEETS);
    }

    #[test]
    fn refuses_an_ods_cell_whose_repeated_text_passes_the_text_limit() {
        // 300 copies of a 100 KB text: 300 cells, but 30 MB of text.
        let cell = format!(r#"<table:table-row><table:table-cell table:number-columns-repeated="300" office:value-type="string"><text:p>{}</text:p></table:table-cell></table:table-row>"#, noise(100_000));

        assert_eq!(error_of(normalize_workbook("listado.ods", &ods(&contact_table("Listado", &cell)))), grid::too_much_text());
    }

    #[test]
    fn refuses_an_xlsx_shared_string_whose_uses_pass_the_text_limit() {
        // One 100 KB shared string shown by 300 cells: 30 MB of text.
        let workbook = xlsx_repeating_shared_string(&noise(100_000), 300);

        assert_eq!(error_of(normalize_workbook("listado.xlsx", &workbook)), grid::too_much_text());
    }

    #[test]
    fn stops_an_import_that_has_run_past_its_deadline() {
        let workbook = ods(&contact_table("Listado", &contact_rows(3)));

        assert_eq!(error_of(normalize_workbook_before("listado.ods", &workbook, Deadline::after(Duration::ZERO))), deadline::timed_out());
    }

    #[test]
    fn stops_a_normalization_that_has_run_past_its_deadline() {
        let sheet = SheetData { name: "Listado".to_owned(), slug: "listado".to_owned(), rows: vec![vec!["Servicio".to_owned(), "71000".to_owned()]], shifted_start: false };

        assert_eq!(normalize_sheets(&[sheet], Deadline::after(Duration::ZERO)).map(|_| ()), Err(deadline::timed_out()));
    }

    #[test]
    fn refuses_an_ods_entity_that_is_not_predefined() {
        let table = contact_table("Listado", &format!("{}<table:table-row>{}</table:table-row>", contact_rows(3), text_cell("&bomb;")));

        assert_eq!(error_of(normalize_workbook("listado.ods", &ods(&table))), zip_preflight::READ_ERROR);
    }

    #[test]
    fn refuses_an_ods_attribute_entity_that_is_not_predefined() {
        let cell = r#"<table:table-row><table:table-cell office:value-type="string" office:string-value="&bomb;"/></table:table-row>"#;
        let table = contact_table("Listado", &format!("{}{cell}", contact_rows(3)));

        assert_eq!(error_of(normalize_workbook("listado.ods", &ods(&table))), zip_preflight::READ_ERROR);
    }

    #[test]
    fn refuses_a_sheet_shaped_csv_whose_cells_pass_the_cell_limit() {
        let rows = vec![vec!["Servicio".to_owned(), "71000".to_owned()]; MAX_CELLS / 2 + 1];

        assert_eq!(parse_sheet_csv(rows, "listado.csv", "Editor").map(|_| ()), Err(TOO_MANY_CELLS.to_owned()));
    }

    #[test]
    fn counts_a_csv_sheet_by_its_widest_row() {
        let mut rows = vec![vec!["Servicio".to_owned()]; MAX_CELLS / 2];
        rows.push(vec!["Servicio".to_owned(), "a".to_owned(), "b".to_owned()]);

        assert_eq!(parse_sheet_csv(rows, "listado.csv", "Editor").map(|_| ()), Err(TOO_MANY_CELLS.to_owned()));
    }

    #[test]
    fn refuses_an_xlsx_sheet_whose_cells_span_more_than_the_cell_limit() {
        let sheet = format!("<sheetData><row r=\"1\">{}</row><row r=\"250001\">{}</row></sheetData>", inline_cell("A1", "Servicio"), inline_cell("B250001", "71000"));

        assert_eq!(error_of(normalize_workbook("listado.xlsx", &xlsx(&sheet))), TOO_MANY_CELLS);
    }

    #[test]
    fn refuses_an_xlsx_sheet_that_declares_a_range_past_the_cell_limit() {
        let sheet = format!("<dimension ref=\"A1:XFD1048576\"/><sheetData><row r=\"1\">{}</row></sheetData>", inline_cell("A1", "Servicio"));

        assert_eq!(error_of(normalize_workbook("listado.xlsx", &xlsx(&sheet))), TOO_MANY_CELLS);
    }

    #[test]
    fn refuses_a_zip_archive_that_is_not_a_workbook() {
        let archive = build_zip(&[stored("notes.txt", "not a spreadsheet")]);

        assert_eq!(error_of(normalize_workbook("listado.xlsx", &archive)), zip_preflight::UNSUPPORTED_FORMAT);
    }

    #[test]
    fn refuses_two_workbooks_laid_end_to_end_that_a_reader_could_open_differently() {
        let first = xlsx(&format!("<sheetData><row r=\"1\">{}</row></sheetData>", inline_cell("A1", "FROM_FIRST")));
        let mut second = xlsx(&format!("<sheetData><row r=\"1\">{}</row></sheetData>", inline_cell("A1", "FROM_SECOND")));
        // The second end record claims a comment the file does not hold.
        let length_field = second.len() - 2;
        second[length_field] = 5;
        let polyglot = [first, second].concat();

        assert_eq!(error_of(normalize_workbook("listado.xlsx", &polyglot)), zip_preflight::INVALID_ZIP);
    }

    #[test]
    fn opens_an_xlsx_by_the_names_it_was_validated_under_not_a_unicode_path_override() {
        let rows: String = (1..=3).map(|row| format!("<row r=\"{row}\">{}{}</row>", inline_cell(&format!("A{row}"), &format!("Servicio de prueba {row}")), inline_cell(&format!("B{row}"), &format!("7{row:04}")))).collect();
        let sheet = format!("<sheetData>{rows}</sheetData>");
        let plain = xlsx(&sheet);
        // The central directory renames the sheet for a reader that honours the
        // Unicode Path field; the name validated here is the raw one.
        let mut entries = xlsx_entries(&sheet);
        let sheet_entry = entries.last_mut().expect("the sheet is the last entry");
        sheet_entry.central_extra = unicode_path_extra(sheet_entry.name, "xl/worksheets/elsewhere.xml");
        let renamed = build_zip(&entries);

        let imported = normalize_workbook("listado.xlsx", &plain).expect("the plain workbook imports");

        assert_eq!(imported.rows.len(), 3);
        assert_eq!(normalize_workbook("listado.xlsx", &renamed), Ok(imported));
    }

    /// An XLS whose `Listado` sheet holds three contacts from `first_column`, beside
    /// a `Notas` sheet holding one note at C3.
    fn xls_with_notes(first_column: u16) -> Vec<u8> {
        let strings: Vec<String> = (0..3).flat_map(|row| [format!("Servicio de prueba {row}"), format!("7{row:04}")]).chain(["nota".to_owned()]).collect();
        let contacts = XlsSheet { name: "Listado", cells: (0..3u16).flat_map(|row| [(row, first_column, usize::from(row) * 2), (row, first_column + 1, usize::from(row) * 2 + 1)]).collect() };
        let notes = XlsSheet { name: "Notas", cells: vec![(2, 2, 6)] };
        xls(&strings, &[contacts, notes])
    }

    #[test]
    fn imports_an_xls_whose_ignored_sheet_does_not_start_in_column_a() {
        let normalized = normalize_workbook("listado.xls", &xls_with_notes(0)).expect("the contacts import");

        assert_eq!(normalized.rows.len(), 3);
    }

    #[test]
    fn refuses_the_xls_fixture_whose_data_starts_after_column_a() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spreadsheet-parity/cells/offset-range.xls");

        assert_eq!(error_of(normalize_workbook("offset-range.xls", &std::fs::read(path).expect("fixture exists"))), workbook::XLS_STARTS_AFTER_FIRST_COLUMN);
    }

    #[test]
    fn refuses_an_xls_whose_pager_sheet_does_not_start_in_column_a() {
        let strings = ["Servicio".to_owned(), "7101".to_owned()];
        let pagers = XlsSheet { name: "Buscas", cells: vec![(0, 1, 0), (0, 2, 1)] };

        assert_eq!(error_of(normalize_workbook("buscas.xls", &xls(&strings, &[pagers]))), workbook::XLS_STARTS_AFTER_FIRST_COLUMN);
    }

    #[test]
    fn refuses_an_xls_whose_imported_sheet_does_not_start_in_column_a() {
        assert_eq!(error_of(normalize_workbook("listado.xls", &xls_with_notes(1))), workbook::XLS_STARTS_AFTER_FIRST_COLUMN);
    }

    #[test]
    fn refuses_a_workbook_entry_that_inflates_past_its_declared_size() {
        let lying = EntrySpec { declared_uncompressed_size: Some(64), ..EntrySpec::deflated("xl/worksheets/sheet1.xml", &vec![b' '; 3000]) };
        let archive = build_zip(&[stored("xl/workbook.xml", "<workbook/>"), lying]);

        assert_eq!(error_of(normalize_workbook("listado.xlsx", &archive)), "No se pudo validar la hoja de cálculo seleccionada. Los tamaños internos del ZIP no coinciden.");
    }

    #[test]
    fn accepts_exactly_the_maximum_number_of_rows() {
        let workbook = ods(&contact_table("Listado", &contact_rows(MAX_IMPORT_ROWS)));

        assert_eq!(read_spreadsheet_import("listado.ods", &workbook).map(|result| result.rows.len()), Ok(MAX_IMPORT_ROWS));
    }

    #[test]
    fn refuses_more_rows_than_the_maximum() {
        let workbook = ods(&contact_table("Listado", &contact_rows(MAX_IMPORT_ROWS + 1)));

        assert_eq!(error_of(read_spreadsheet_import("listado.ods", &workbook)), TOO_MANY_ROWS);
    }

    #[test]
    fn refuses_a_file_larger_than_the_size_limit() {
        assert_eq!(error_of(read_spreadsheet_import("listado.ods", &vec![0; MAX_IMPORT_SIZE_BYTES + 1])), TOO_LARGE);
    }

    #[test]
    fn refuses_an_extension_that_is_not_a_spreadsheet() {
        let workbook = ods(&contact_table("Listado", &contact_rows(3)));

        assert_eq!(error_of(read_spreadsheet_import("listado.txt", &workbook)), UNSUPPORTED_EXTENSION);
    }

    #[test]
    fn accepts_an_uppercase_spreadsheet_extension() {
        let workbook = ods(&contact_table("Listado", &contact_rows(3)));

        assert!(read_spreadsheet_import("LISTADO.ODS", &workbook).is_ok());
    }
}
