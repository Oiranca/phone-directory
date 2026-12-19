//! Reads the sheets of an ODS workbook from its `content.xml`.
//!
//! The file is walked once, and the sheet and cell limits are applied while
//! repeated rows and columns are expanded, so a small file cannot unfold into
//! a huge grid. A number shows its General text unless its cell carries a
//! number format, in which case the text the spreadsheet stored for it is
//! used: that is how a time typed as `8:00` stays `08:00`.

use std::collections::HashSet;

use quick_xml::{
    escape::resolve_xml_entity,
    events::{BytesStart, Event},
    Reader,
};

use super::{
    general_format::general_format,
    grid::{extend_bounds, sheet_rows, too_many_cells, Bounds, CellBudget, PositionedCell},
    workbook::{check_sheet_count, NamedRows},
    zip_preflight::READ_ERROR,
    MAX_CELLS,
};

const TABLE: &str = "table:table";
const ROW: &str = "table:table-row";
const CELL: &str = "table:table-cell";
const COVERED_CELL: &str = "table:covered-table-cell";
const ANNOTATION: &str = "office:annotation";
const CELL_STYLE: &str = "style:style";
/// Number styles that change how a value reads. `number:text-style` is absent:
/// a number formatted as text still shows its General text.
const FORMATTING_STYLES: [&str; 6] = [
    "number:number-style",
    "number:currency-style",
    "number:percentage-style",
    "number:date-style",
    "number:time-style",
    "number:boolean-style",
];
const SECONDS_PER_DAY: u64 = 86_400;

fn read_error<E>(_: E) -> String {
    READ_ERROR.to_owned()
}

/// Date part of an ISO date-time as `m/d/yy`, the default date format.
pub fn short_date(iso: &str) -> Option<String> {
    let mut parts = iso.get(..10)?.split('-');
    let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
    let (year, month, day): (u32, u32, u32) = (year.parse().ok()?, month.parse().ok()?, day.parse().ok()?);

    Some(format!("{month}/{day}/{:02}", year % 100))
}

/// An ISO duration such as `PT08H30M00S` as `HH:MM:SS`, the default time format.
fn clock_time(iso: &str) -> Option<String> {
    let mut seconds: f64 = 0.0;
    let mut number = String::new();

    for c in iso.strip_prefix("PT")?.chars() {
        let unit = match c {
            'H' => 3600.0,
            'M' => 60.0,
            'S' => 1.0,
            _ => {
                number.push(if c == ',' { '.' } else { c });
                continue;
            }
        };
        seconds += number.parse::<f64>().ok()? * unit;
        number.clear();
    }

    let seconds = seconds.round() as u64 % SECONDS_PER_DAY;
    Some(format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60))
}

fn attribute(element: &BytesStart<'_>, name: &str) -> Result<Option<String>, String> {
    for candidate in element.attributes() {
        let candidate = candidate.map_err(read_error)?;
        if candidate.key.as_ref() == name {
            return quick_xml::escape::unescape(&candidate.value).map(|value| Some(value.into_owned())).map_err(read_error);
        }
    }

    Ok(None)
}

/// A repeat count; anything that is not a positive number counts once.
fn repeat_count(element: &BytesStart<'_>, name: &str) -> Result<u32, String> {
    Ok(attribute(element, name)?.and_then(|value| value.parse::<u32>().ok()).filter(|count| *count > 0).unwrap_or(1))
}

/// Number styles and the cell styles that apply one of them.
#[derive(Default)]
struct Styles {
    formatting_number_styles: HashSet<String>,
    formatted_cell_styles: HashSet<String>,
}

impl Styles {
    fn record(&mut self, element: &BytesStart<'_>) -> Result<(), String> {
        let name = element.name();

        if FORMATTING_STYLES.contains(&name.as_ref()) {
            self.formatting_number_styles.extend(attribute(element, "style:name")?);
        } else if name.as_ref() == CELL_STYLE && attribute(element, "style:family")?.as_deref() == Some("table-cell") {
            let applies_format = attribute(element, "style:data-style-name")?.is_some_and(|data_style| self.formatting_number_styles.contains(&data_style));
            if applies_format {
                self.formatted_cell_styles.extend(attribute(element, "style:name")?);
            }
        }

        Ok(())
    }

    /// Number styles of `styles.xml`, which cell styles of the content may use.
    fn read_document_styles(&mut self, xml: &[u8]) -> Result<(), String> {
        let mut reader = Reader::from_reader(xml);

        loop {
            match reader.read_event().map_err(read_error)? {
                Event::Start(element) | Event::Empty(element) if FORMATTING_STYLES.contains(&element.name().as_ref()) => self.record(&element)?,
                Event::Eof => return Ok(()),
                _ => {}
            }
        }
    }
}

/// The value attributes of a cell element.
struct CellValue {
    value_type: Option<String>,
    number: Option<String>,
    date: Option<String>,
    time: Option<String>,
    boolean: Option<String>,
    string: Option<String>,
    is_error: bool,
    has_format: bool,
}

impl CellValue {
    fn read(element: &BytesStart<'_>, styles: &Styles) -> Result<Self, String> {
        Ok(CellValue {
            value_type: attribute(element, "office:value-type")?,
            number: attribute(element, "office:value")?,
            date: attribute(element, "office:date-value")?,
            time: attribute(element, "office:time-value")?,
            boolean: attribute(element, "office:boolean-value")?,
            string: attribute(element, "office:string-value")?,
            is_error: attribute(element, "calcext:value-type")?.as_deref() == Some("error"),
            has_format: attribute(element, "table:style-name")?.is_some_and(|style| styles.formatted_cell_styles.contains(&style)),
        })
    }

    /// The text stored with the cell, when its format makes that the text to show.
    fn formatted<'a>(&self, shown: Option<&'a str>) -> Option<&'a str> {
        shown.filter(|text| self.has_format && !text.is_empty())
    }

    /// `Ok(None)` for a cell without a value; `Some(None)` inside for an error cell.
    fn text(&self, shown: Option<&str>) -> Result<Option<Option<String>>, String> {
        if self.is_error {
            return Ok(Some(None));
        }

        let text = match self.value_type.as_deref() {
            None | Some("string") => self.string.clone().or_else(|| shown.map(str::to_owned)),
            Some("float" | "percentage" | "currency") => {
                let number: f64 = self.number.as_deref().and_then(|value| value.trim().parse().ok()).ok_or_else(|| READ_ERROR.to_owned())?;
                Some(self.formatted(shown).map_or_else(|| general_format(number), str::to_owned))
            }
            Some("date") => {
                let date = self.date.as_deref().ok_or_else(|| READ_ERROR.to_owned())?;
                Some(self.formatted(shown).map(str::to_owned).or_else(|| short_date(date)).unwrap_or_else(|| date.to_owned()))
            }
            Some("time") => {
                let time = self.time.as_deref().ok_or_else(|| READ_ERROR.to_owned())?;
                Some(self.formatted(shown).map(str::to_owned).or_else(|| clock_time(time)).unwrap_or_else(|| time.to_owned()))
            }
            Some("boolean") => {
                let is_true = self.boolean.as_deref().is_some_and(|value| value.eq_ignore_ascii_case("true") || value.parse::<f64>().is_ok_and(|number| number >= 1.0));
                Some(if is_true { "TRUE" } else { "FALSE" }.to_owned())
            }
            Some(_) => return Err(READ_ERROR.to_owned()),
        };

        Ok(text.map(Some))
    }
}

/// One table being read: its cells so far and where the next cell goes.
struct OdsTable {
    name: String,
    cells: Vec<PositionedCell>,
    bounds: Option<Bounds>,
    row: u32,
    row_repeat: u32,
    column: u32,
}

impl OdsTable {
    fn start_row(&mut self, element: &BytesStart<'_>) -> Result<(), String> {
        self.row_repeat = repeat_count(element, "table:number-rows-repeated")?;
        self.column = 0;
        Ok(())
    }

    fn end_row(&mut self) {
        self.row = self.row.saturating_add(self.row_repeat);
        self.row_repeat = 1;
    }

    fn last_repeated_row(&self) -> u32 {
        self.row.saturating_add(self.row_repeat - 1)
    }

    /// Places `text` in every row and column the cell is repeated over.
    /// The text is counted once per copy before any copy is made.
    fn add_cell(&mut self, text: Option<String>, column_repeat: u32, budget: &mut CellBudget) -> Result<(), String> {
        let copies = u64::from(self.row_repeat) * u64::from(column_repeat);
        if self.cells.len() as u64 + copies > MAX_CELLS as u64 {
            return Err(too_many_cells());
        }

        budget.spend_text(copies.saturating_mul(text.as_deref().map_or(0, str::len) as u64))?;

        let last_column = self.column.saturating_add(column_repeat - 1);
        self.bounds = extend_bounds(extend_bounds(self.bounds, self.row, self.column), self.last_repeated_row(), last_column);

        for row in self.row..=self.last_repeated_row() {
            for column in self.column..=last_column {
                self.cells.push(PositionedCell { row, column, text: text.clone() });
            }
        }

        Ok(())
    }

    /// A cell element with content but no value still marks the sheet's range.
    fn mark_position(&mut self) {
        self.bounds = extend_bounds(extend_bounds(self.bounds, self.row, self.column), self.last_repeated_row(), self.column);
    }
}

struct OdsReader<'a> {
    reader: Reader<&'a [u8]>,
    styles: Styles,
}

impl OdsReader<'_> {
    fn skip_to_end(&mut self, name: &str) -> Result<(), String> {
        let mut depth = 1;

        while depth > 0 {
            match self.reader.read_event().map_err(read_error)? {
                Event::Start(element) if element.name().as_ref() == name => depth += 1,
                Event::End(element) if element.name().as_ref() == name => depth -= 1,
                Event::Eof => return Err(READ_ERROR.to_owned()),
                _ => {}
            }
        }

        Ok(())
    }

    /// Text of the cell being read, or `None` when it has no paragraph.
    /// Paragraphs and line breaks become `\n`; comments are left out.
    fn read_cell_text(&mut self, cell_name: &str) -> Result<Option<String>, String> {
        let mut text = String::new();
        let mut paragraphs = 0;

        loop {
            match self.reader.read_event().map_err(read_error)? {
                Event::Start(element) | Event::Empty(element) if element.name().as_ref() == "text:p" => {
                    if paragraphs > 0 {
                        text.push('\n');
                    }
                    paragraphs += 1;
                }
                Event::Start(element) if element.name().as_ref() == ANNOTATION => self.skip_to_end(ANNOTATION)?,
                Event::Start(element) | Event::Empty(element) => match element.name().as_ref() {
                    // Any run of spaces reads as one once the cell is cleaned.
                    "text:s" => text.push(' '),
                    "text:tab" => text.push('\t'),
                    "text:line-break" => text.push('\n'),
                    _ => {}
                },
                Event::Text(content) => text.extend(content.xml10_content().chars().map(|c| if matches!(c, '\t' | '\r' | '\n') { ' ' } else { c })),
                Event::GeneralRef(reference) => match reference.resolve_char_ref().map_err(read_error)? {
                    Some(character) => text.push(character),
                    // Only the predefined entities exist: nothing can expand.
                    None => text.push_str(resolve_xml_entity(&reference.xml10_content()).ok_or_else(|| READ_ERROR.to_owned())?),
                },
                Event::End(element) if element.name().as_ref() == cell_name => return Ok((paragraphs > 0).then_some(text)),
                Event::Eof => return Err(READ_ERROR.to_owned()),
                _ => {}
            }
        }
    }

    fn read_cell(&mut self, table: &mut OdsTable, element: &BytesStart<'_>, has_content: bool, budget: &mut CellBudget) -> Result<(), String> {
        let column_repeat = repeat_count(element, "table:number-columns-repeated")?;
        let is_covered = element.name().as_ref() == COVERED_CELL;
        let value = CellValue::read(element, &self.styles)?;
        let shown = if has_content { self.read_cell_text(if is_covered { COVERED_CELL } else { CELL })? } else { None };

        // A covered cell lies under a merged one and shows nothing.
        if !is_covered {
            match value.text(shown.as_deref())? {
                Some(text) => table.add_cell(text, column_repeat, budget)?,
                None if has_content => table.mark_position(),
                None => {}
            }
        }

        table.column = table.column.saturating_add(column_repeat);
        Ok(())
    }

    fn read_table(&mut self, name: String, budget: &mut CellBudget) -> Result<OdsTable, String> {
        let mut table = OdsTable { name, cells: Vec::new(), bounds: None, row: 0, row_repeat: 1, column: 0 };

        loop {
            budget.check_time()?;
            let event = self.reader.read_event().map_err(read_error)?;
            let (element, has_content) = match &event {
                Event::Start(element) => (element, true),
                Event::Empty(element) => (element, false),
                Event::End(end) if end.name().as_ref() == ROW => {
                    table.end_row();
                    continue;
                }
                Event::End(end) if end.name().as_ref() == TABLE => return Ok(table),
                Event::Eof => return Err(READ_ERROR.to_owned()),
                _ => continue,
            };

            match element.name().as_ref() {
                ROW => {
                    table.start_row(element)?;
                    if !has_content {
                        table.end_row();
                    }
                }
                CELL | COVERED_CELL => self.read_cell(&mut table, element, has_content, budget)?,
                _ => {}
            }
        }
    }
}

/// Reads every table of `content`. `document_styles` is the workbook's
/// `styles.xml`, whose number styles the cells may refer to.
pub fn read_ods_sheets(document_styles: Option<&[u8]>, content: &[u8], budget: &mut CellBudget) -> Result<Vec<NamedRows>, String> {
    let mut styles = Styles::default();
    if let Some(xml) = document_styles {
        styles.read_document_styles(xml)?;
    }

    let mut ods = OdsReader { reader: Reader::from_reader(content), styles };
    let mut sheets = Vec::new();

    loop {
        match ods.reader.read_event().map_err(read_error)? {
            Event::Start(element) if element.name().as_ref() == TABLE => {
                check_sheet_count(sheets.len() + 1)?;
                let table = ods.read_table(attribute(&element, "table:name")?.unwrap_or_default(), budget)?;
                sheets.push((table.name, sheet_rows(table.cells, table.bounds, budget)?));
            }
            Event::Empty(element) if element.name().as_ref() == TABLE => {
                check_sheet_count(sheets.len() + 1)?;
                sheets.push((attribute(&element, "table:name")?.unwrap_or_default(), Vec::new()));
            }
            Event::Start(element) | Event::Empty(element) => ods.styles.record(&element)?,
            Event::Eof => return Ok(sheets),
            _ => {}
        }
    }
}
