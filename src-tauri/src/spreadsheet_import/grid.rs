//! Turns the cells of one sheet into the rows the sheet parsers read.
//!
//! Rows follow the layout the Electron importer got from SheetJS: dense over
//! the sheet's range, blank rows dropped, every cell cleaned to plain text.

use super::{deadline::Deadline, profile::score_centers_header, text::clean, MAX_CELLS, MAX_CELL_TEXT_BYTES};

/// Rows inspected when deciding whether a sheet is the health-centers sheet.
const CENTERS_HEADER_SCAN_ROWS: usize = 5;
const CENTERS_HEADER_MIN_SCORE: u32 = 6;

/// `(first_row, first_column, last_row, last_column)`, all inclusive.
pub type Bounds = (u32, u32, u32, u32);

/// A cell at its absolute sheet position.
pub struct PositionedCell {
    pub row: u32,
    pub column: u32,
    /// `None` for an error cell: it occupies the sheet but shows no text.
    pub text: Option<String>,
}

pub fn too_many_cells() -> String {
    format!("El archivo supera el límite máximo de {MAX_CELLS} celdas. Divide el archivo antes de importarlo.")
}

pub fn too_much_text() -> String {
    "El archivo contiene demasiado texto en sus celdas. Divide el archivo antes de importarlo.".to_owned()
}

/// Sums sheet areas and cell text as they are read, and fails once either
/// limit is passed. The cell limit bounds how many cells a file unfolds into;
/// the text limit bounds how many bytes they hold, which a repeated cell or a
/// shared string multiplies without adding cells.
pub struct CellBudget {
    used: u64,
    used_text_bytes: u64,
    max_text_bytes: u64,
    deadline: Deadline,
}

impl Default for CellBudget {
    fn default() -> Self {
        Self::with_deadline(Deadline::for_import())
    }
}

impl CellBudget {
    pub fn with_deadline(deadline: Deadline) -> Self {
        CellBudget { used: 0, used_text_bytes: 0, max_text_bytes: MAX_CELL_TEXT_BYTES, deadline }
    }

    #[cfg(test)]
    pub fn with_text_limit(max_text_bytes: u64) -> Self {
        CellBudget { max_text_bytes, ..Self::default() }
    }

    /// Fails once the import has run past its time limit.
    pub fn check_time(&self) -> Result<(), String> {
        self.deadline.check()
    }

    pub fn spend(&mut self, cells: u64) -> Result<(), String> {
        self.used = self.used.saturating_add(cells);
        if self.used > MAX_CELLS as u64 { Err(too_many_cells()) } else { Ok(()) }
    }

    /// Whether `bytes` more of cell text would still fit, without counting them.
    pub fn check_text_fits(&self, bytes: u64) -> Result<(), String> {
        if self.used_text_bytes.saturating_add(bytes) > self.max_text_bytes { Err(too_much_text()) } else { Ok(()) }
    }

    /// Counts `bytes` of cell text, once for every cell that will hold them.
    pub fn spend_text(&mut self, bytes: u64) -> Result<(), String> {
        self.used_text_bytes = self.used_text_bytes.saturating_add(bytes);
        if self.used_text_bytes > self.max_text_bytes { Err(too_much_text()) } else { Ok(()) }
    }
}

pub fn extend_bounds(bounds: Option<Bounds>, row: u32, column: u32) -> Option<Bounds> {
    Some(match bounds {
        Some((top, left, bottom, right)) => (top.min(row), left.min(column), bottom.max(row), right.max(column)),
        None => (row, column, row, column),
    })
}

pub fn bounding_box(cells: &[PositionedCell]) -> Option<Bounds> {
    cells.iter().fold(None, |bounds, cell| extend_bounds(bounds, cell.row, cell.column))
}

/// Lays cells out as dense rows over `bounds`, dropping cells outside it and
/// rows with no value. Missing and error cells are `None`.
fn dense_rows(cells: Vec<PositionedCell>, bounds: Option<Bounds>, budget: &mut CellBudget) -> Result<Vec<Vec<Option<String>>>, String> {
    let Some((top, left, bottom, right)) = bounds else { return Ok(Vec::new()) };
    let height = u64::from(bottom - top) + 1;
    let width = u64::from(right - left) + 1;
    budget.spend(height.saturating_mul(width))?;

    let mut rows: Vec<Option<Vec<Option<String>>>> = vec![None; height as usize];

    for cell in cells {
        budget.check_time()?;
        let is_inside = (top..=bottom).contains(&cell.row) && (left..=right).contains(&cell.column);
        let Some(text) = cell.text.filter(|_| is_inside) else { continue };
        let row = rows[(cell.row - top) as usize].get_or_insert_with(|| vec![None; width as usize]);
        row[(cell.column - left) as usize] = Some(text);
    }

    Ok(rows.into_iter().flatten().collect())
}

/// Keeps the line breaks of a centers-sheet first cell, where the second line
/// is the center's address.
fn clean_lines(value: &str) -> String {
    value.split('\n').map(clean).filter(|line| !line.is_empty()).collect::<Vec<_>>().join("\n")
}

fn clean_rows(dense: Vec<Vec<Option<String>>>) -> Vec<Vec<String>> {
    let text_of = |cell: &Option<String>| cell.as_deref().map(clean).unwrap_or_default();
    let is_centers_sheet = dense
        .iter()
        .take(CENTERS_HEADER_SCAN_ROWS)
        .any(|row| score_centers_header(&row.iter().map(text_of).collect::<Vec<_>>()) >= CENTERS_HEADER_MIN_SCORE);

    dense
        .into_iter()
        .map(|row| {
            row.into_iter()
                .enumerate()
                .map(|(index, cell)| match cell {
                    Some(text) if is_centers_sheet && index == 0 => clean_lines(&text),
                    Some(text) => clean(&text),
                    None => String::new(),
                })
                .collect::<Vec<_>>()
        })
        .filter(|row| row.iter().any(|cell| !cell.is_empty()))
        .collect()
}

/// Rows of a sheet whose cells lie within `bounds`. The sheet's area counts
/// against `budget` whether or not its cells hold values.
pub fn sheet_rows(cells: Vec<PositionedCell>, bounds: Option<Bounds>, budget: &mut CellBudget) -> Result<Vec<Vec<String>>, String> {
    dense_rows(cells, bounds, budget).map(clean_rows)
}

/// Rows of a sheet that is already text, such as a CSV file.
pub fn text_rows(rows: Vec<Vec<String>>) -> Vec<Vec<String>> {
    clean_rows(rows.into_iter().map(|row| row.into_iter().map(Some).collect()).collect())
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn laying_out_a_sheet_past_the_deadline_is_stopped() {
        let cells = vec![PositionedCell { row: 0, column: 0, text: Some("Servicio".to_owned()) }];
        let mut budget = CellBudget::with_deadline(Deadline::after(Duration::ZERO));

        assert_eq!(sheet_rows(cells, Some((0, 0, 0, 0)), &mut budget), Err(super::super::deadline::timed_out()));
    }
}
