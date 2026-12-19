//! Reads an XLSX, XLS or ODS file into rows of cell text, under the import limits.
//!
//! The container is identified by its content, never by its extension. Cells
//! become the text the Electron importer saw: numbers go through the General
//! number format, and rows keep the layout SheetJS produced.

use std::io::Cursor;

use calamine::{Data, Dimensions, Reader, SheetType, Xls, XlsError, XlsOptions, Xlsx};

use super::{
    general_format::general_format,
    grid::{bounding_box, sheet_rows, too_many_cells, Bounds, CellBudget, PositionedCell},
    ods::{read_ods_sheets, short_date},
    text::normalize_ascii,
    xls_scan::check_xls_text,
    zip_preflight::{check_zip_structure, inflate_entries, is_zip, rebuild_stored_zip, too_many_sheets, READ_ERROR, UNSUPPORTED_FORMAT},
    MAX_CELLS, MAX_SHEETS,
};

const CFB_SIGNATURE: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];
const XLSX_WORKBOOK_ENTRY: &str = "xl/workbook.xml";
const ODS_CONTENT_ENTRY: &str = "content.xml";
const ODS_STYLES_ENTRY: &str = "styles.xml";
const XLS_STARTS_AFTER_FIRST_COLUMN: &str =
    "No se pudo leer la hoja de cálculo seleccionada. Una hoja XLS empieza en una columna distinta de la A y no se puede importar con seguridad. Guarda el archivo como XLSX u ODS.";

/// Name and rows of one sheet, before it is given a slug.
pub type NamedRows = (String, Vec<Vec<String>>);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetData {
    pub name: String,
    pub slug: String,
    pub rows: Vec<Vec<String>>,
}

fn read_error<E>(_: E) -> String {
    READ_ERROR.to_owned()
}

pub fn check_sheet_count(count: usize) -> Result<(), String> {
    if count > MAX_SHEETS { Err(too_many_sheets()) } else { Ok(()) }
}

/// Text of an Excel cell. Excel formats are not applied: the Electron importer
/// read these cells without their styles, so a date shows its serial number.
fn cell_text(value: Data) -> Option<String> {
    match value {
        Data::String(text) => Some(text),
        Data::Float(number) => Some(general_format(number)),
        Data::Int(number) => Some(general_format(number as f64)),
        Data::Bool(flag) => Some(if flag { "TRUE" } else { "FALSE" }.to_owned()),
        Data::DateTime(serial) => Some(general_format(serial.as_f64())),
        Data::DateTimeIso(iso) => Some(short_date(&iso).unwrap_or(iso)),
        Data::DurationIso(iso) => Some(iso),
        Data::Error(_) | Data::Empty => None,
    }
}

fn file_stem(file_name: &str) -> &str {
    match file_name.rfind('.') {
        Some(index) if index > 0 => &file_name[..index],
        _ => file_name,
    }
}

/// A default tab name says nothing, so such a sheet is named after its file.
pub fn sheet_slug(sheet_name: &str, file_name: &str) -> String {
    let slug = normalize_ascii(sheet_name);
    if slug == "sheet1" || slug == "hoja1" { normalize_ascii(file_stem(file_name)) } else { slug }
}

/// The range a worksheet declares for itself. It decides which column is the
/// first one, so a sheet whose first columns are blank keeps them. A missing or
/// single-cell declaration says nothing and is ignored.
fn declared_range(dimensions: Dimensions) -> Option<Bounds> {
    (dimensions.start != dimensions.end).then_some((dimensions.start.0, dimensions.start.1, dimensions.end.0, dimensions.end.1))
}

/// Streams XLSX cells, so a sheet with two distant cells never allocates the
/// area between them before the cell limit is checked.
fn read_xlsx_sheets(bytes: &[u8], budget: &mut CellBudget) -> Result<Vec<NamedRows>, String> {
    let mut workbook: Xlsx<_> = Xlsx::new(Cursor::new(bytes)).map_err(read_error)?;
    let metadata = workbook.sheets_metadata().to_vec();
    check_sheet_count(metadata.len())?;
    let mut sheets = Vec::with_capacity(metadata.len());

    for sheet in metadata {
        // Scanning a sheet is the cost, and a sheet of junk returns no cell to
        // check per cell, so a late deadline is noticed before the next scan.
        budget.check_time()?;
        let mut cells = Vec::new();
        let mut declared_bounds = None;

        if sheet.typ == SheetType::WorkSheet {
            let mut reader = workbook.worksheet_cells_reader(&sheet.name).map_err(read_error)?;
            declared_bounds = declared_range(reader.dimensions());

            while let Some(cell) = reader.next_cell().map_err(read_error)? {
                budget.check_time()?;
                if cells.len() >= MAX_CELLS {
                    return Err(too_many_cells());
                }

                let (row, column) = cell.get_position();
                let value = Data::from(cell.get_value().clone());
                if value != Data::Empty {
                    let text = cell_text(value);
                    budget.spend_text(text.as_deref().map_or(0, str::len) as u64)?;
                    cells.push(PositionedCell { row, column, text });
                }
            }
        }

        let bounds = declared_bounds.or_else(|| bounding_box(&cells));
        sheets.push((sheet.name, sheet_rows(cells, bounds, budget)?));
    }

    Ok(sheets)
}

/// XLS loads every sheet on open, which cannot be interrupted; the reader itself
/// enforces the cell limit, and laying the cells out checks the deadline.
fn read_xls_sheets(bytes: &[u8], budget: &mut CellBudget) -> Result<Vec<NamedRows>, String> {
    // calamine copies a shared string into every cell that shows it while
    // opening, so the text is weighed before it is opened.
    check_xls_text(bytes, budget)?;
    let mut options = XlsOptions::default();
    options.max_cells = MAX_CELLS;
    let mut workbook = Xls::new_with_options(Cursor::new(bytes), options).map_err(|error| match error {
        XlsError::CellLimitExceeded { .. } => too_many_cells(),
        _ => READ_ERROR.to_owned(),
    })?;
    let names = workbook.sheet_names();
    check_sheet_count(names.len())?;
    let mut sheets = Vec::with_capacity(names.len());

    for name in names {
        let range = workbook.worksheet_range(&name).map_err(read_error)?;
        let (top, left) = range.start().unwrap_or_default();

        // calamine does not expose the range a sheet declares. A sheet whose
        // first columns are blank may declare them (Electron kept them), so a
        // sheet that starts after column A cannot be told from a shifted one.
        if left > 0 {
            return Err(XLS_STARTS_AFTER_FIRST_COLUMN.to_owned());
        }

        let mut cells = Vec::new();

        for (row, column, value) in range.used_cells() {
            let text = cell_text(value.clone());
            budget.spend_text(text.as_deref().map_or(0, str::len) as u64)?;
            cells.push(PositionedCell { row: top + row as u32, column: left + column as u32, text });
        }

        let bounds = bounding_box(&cells);
        sheets.push((name, sheet_rows(cells, bounds, budget)?));
    }

    Ok(sheets)
}

/// Every entry is inflated and checked first, and an XLSX is opened from a
/// rebuilt archive of those entries: what was validated is what is parsed.
fn read_zip_sheets(bytes: &[u8], budget: &mut CellBudget) -> Result<Vec<NamedRows>, String> {
    let entries = check_zip_structure(bytes)?;
    let inflated = inflate_entries(bytes, &entries)?;
    let content = |name: &str| inflated.iter().find(|entry| entry.file_name == name).map(|entry| entry.content.as_slice());

    if content(XLSX_WORKBOOK_ENTRY).is_some() {
        read_xlsx_sheets(&rebuild_stored_zip(&inflated), budget)
    } else if let Some(sheet_content) = content(ODS_CONTENT_ENTRY) {
        read_ods_sheets(content(ODS_STYLES_ENTRY), sheet_content, budget)
    } else {
        Err(UNSUPPORTED_FORMAT.to_owned())
    }
}

/// Reads every sheet of the workbook in `bytes`. `file_name` only names sheets
/// left with a default tab name.
pub fn read_workbook_sheets(file_name: &str, bytes: &[u8], budget: &mut CellBudget) -> Result<Vec<SheetData>, String> {
    let sheets = if is_zip(bytes) {
        read_zip_sheets(bytes, budget)?
    } else if bytes.starts_with(&CFB_SIGNATURE) {
        read_xls_sheets(bytes, budget)?
    } else {
        // Neither container: there is no sheet to offer.
        Vec::new()
    };

    Ok(sheets
        .into_iter()
        .map(|(name, rows)| SheetData { slug: sheet_slug(&name, file_name), name, rows })
        .collect())
}

#[cfg(test)]
mod tests {
    use std::{fs, path::PathBuf, time::Duration};

    use super::*;
    use crate::spreadsheet_import::deadline::{timed_out, Deadline};
    use crate::spreadsheet_import::grid::too_much_text;
    use crate::spreadsheet_import::xls_scan::test_support::{xls, XlsSheet};
    use crate::spreadsheet_import::tests::{contact_rows, contact_table, ods, xlsx, xlsx_repeating_shared_string};

    fn small_text_budget() -> CellBudget {
        CellBudget::with_text_limit(20)
    }

    #[test]
    fn ods_text_beyond_the_text_limit_is_refused() {
        let workbook = ods(&contact_table("Listado", &contact_rows(3)));

        assert_eq!(read_zip_sheets(&workbook, &mut small_text_budget()).map(|_| ()), Err(too_much_text()));
    }

    #[test]
    fn xlsx_text_beyond_the_text_limit_is_refused() {
        let workbook = xlsx_repeating_shared_string("a shared string", 3);

        assert_eq!(read_zip_sheets(&workbook, &mut small_text_budget()).map(|_| ()), Err(too_much_text()));
    }

    #[test]
    fn xls_text_beyond_the_text_limit_is_refused() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spreadsheet-parity/cells/centers-multiline.xls");
        let workbook = fs::read(path).expect("fixture exists");

        assert_eq!(read_xls_sheets(&workbook, &mut small_text_budget()).map(|_| ()), Err(too_much_text()));
    }

    fn expired_budget() -> CellBudget {
        CellBudget::with_deadline(Deadline::after(Duration::ZERO))
    }

    #[test]
    fn an_ods_read_past_its_deadline_is_stopped() {
        // Rows without cells never reach the grid, so only the reader can stop this.
        let workbook = ods(&contact_table("Listado", "<table:table-row/><table:table-row/>"));

        assert_eq!(read_zip_sheets(&workbook, &mut expired_budget()).map(|_| ()), Err(timed_out()));
    }

    #[test]
    fn an_xlsx_read_past_its_deadline_is_stopped() {
        // Cells without a value never reach the grid, so only the reader can stop this.
        let workbook = xlsx(r#"<sheetData><row r="1"><c r="A1"/><c r="B1"/></row></sheetData>"#);

        assert_eq!(read_zip_sheets(&workbook, &mut expired_budget()).map(|_| ()), Err(timed_out()));
    }

    #[test]
    fn an_xlsx_sheet_without_cells_is_still_stopped_by_the_deadline() {
        // A sheet of junk yields no cell for a per-cell check to see; scanning
        // it is what costs, so the check must come before each sheet.
        let workbook = xlsx(r#"<sheetData><junk/><junk/></sheetData>"#);

        assert_eq!(read_zip_sheets(&workbook, &mut expired_budget()).map(|_| ()), Err(timed_out()));
    }

    #[test]
    fn an_xls_read_past_its_deadline_is_stopped() {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spreadsheet-parity/cells/centers-multiline.xls");
        let workbook = fs::read(path).expect("fixture exists");

        assert_eq!(read_xls_sheets(&workbook, &mut expired_budget()).map(|_| ()), Err(timed_out()));
    }

    #[test]
    fn an_xls_sheet_whose_first_used_column_is_not_the_first_is_refused() {
        // The sheet declares a range this reader cannot see: Electron kept the
        // blank columns inside it, so the cells here may have shifted left.
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spreadsheet-parity/cells/offset-range.xls");
        let workbook = fs::read(path).expect("fixture exists");

        assert_eq!(read_xls_sheets(&workbook, &mut CellBudget::default()).map(|_| ()), Err(XLS_STARTS_AFTER_FIRST_COLUMN.to_owned()));
    }

    #[test]
    fn an_xls_is_weighed_by_its_references_before_it_is_opened() {
        // Opened, the cells hold 10 x 100 bytes; weighed by reference, 10 x 100 x 3.
        let workbook = xls(&["a".repeat(100)], &[XlsSheet { name: "Listado", cells: (0..10).map(|row| (row, 0, 0)).collect() }]);

        assert_eq!(read_xls_sheets(&workbook, &mut CellBudget::with_text_limit(2000)).map(|_| ()), Err(too_much_text()));
        assert!(read_xls_sheets(&workbook, &mut CellBudget::with_text_limit(3000)).is_ok());
    }

    #[test]
    fn text_within_the_limit_is_read() {
        let workbook = ods(&contact_table("Listado", &contact_rows(3)));

        assert!(read_zip_sheets(&workbook, &mut CellBudget::default()).is_ok());
    }
}
