//! Parser for the pager ("Buscas") sheets.
//!
//! Two layouts exist. The current one has a row per holder with named
//! `Busca 1` / `Busca 2` columns. The older one has a row per service and a
//! column per holder type (`PRINCIPAL`, `ADJUNTO 1`, …). A sheet is read with
//! the current layout when it has a `Busca 1` header, otherwise with the old one.

use std::collections::{hash_map::Entry, HashMap};

use serde_json::{json, Map, Value};
use unicode_normalization::UnicodeNormalization;

use super::text::{is_js_whitespace, js_trim};

const HEADER_SCAN_ROWS: usize = 5;
const MAX_PAGER_NUMBER_LENGTH: usize = 20;
const HOLDER_TYPE_KEYWORDS: [&str; 6] = ["PRINCIPAL", "RESIDENTE", "ADJUNTO", "SUPLENTE", "GUARDIA", "LOCALIZADOR"];
const SPANISH_LETTERS: &str = "áéíóúüñÁÉÍÓÚÜÑ";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBeeperRecord {
    pub device_number: String,
    pub department: String,
    pub name: Option<String>,
    pub category: Option<String>,
    pub holder_type: Option<String>,
    pub source_sheet: String,
    /// Zero-based position among the sheet's rows after its header.
    pub source_row: usize,
}

impl ParsedBeeperRecord {
    pub fn to_json(&self) -> Value {
        let mut record = Map::new();
        record.insert("deviceNumber".to_owned(), json!(self.device_number));
        record.insert("department".to_owned(), json!(self.department));
        record.insert("sourceSheet".to_owned(), json!(self.source_sheet));
        record.insert("sourceRow".to_owned(), json!(self.source_row));

        for (key, value) in [("name", &self.name), ("category", &self.category), ("holderType", &self.holder_type)] {
            if let Some(value) = value {
                record.insert(key.to_owned(), json!(value));
            }
        }

        Value::Object(record)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BeepersParseResult {
    /// One record per pager; a pager listed on several rows is merged.
    pub records: Vec<ParsedBeeperRecord>,
    /// Pager cells recognized in the workbook, before merging.
    pub parsed_cell_count: usize,
    /// Rows that yielded no pager: blank, or holding only comments.
    pub skipped_row_count: usize,
}

pub struct BeeperSheet<'a> {
    pub name: &'a str,
    pub rows: &'a [Vec<String>],
}

fn collapse_whitespace(value: &str) -> String {
    value.split(is_js_whitespace).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

/// Uppercase without accents, for exact column-name matching.
fn normalize_column_name(cell: &str) -> String {
    let unaccented: String = cell.nfd().filter(|c| !('\u{0300}'..='\u{036F}').contains(c)).collect();
    collapse_whitespace(&unaccented.to_uppercase())
}

/// Uppercase with punctuation removed, for holder-type keyword matching.
fn normalize_holder_header(cell: &str) -> String {
    let kept: String = cell
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || SPANISH_LETTERS.contains(*c) || is_js_whitespace(*c) || *c == '/')
        .collect();

    collapse_whitespace(&kept)
}

fn is_spanish_letter(c: char) -> bool {
    c.is_ascii_alphabetic() || SPANISH_LETTERS.contains(c)
}

/// "CIRUGÍA GENERAL" becomes "Cirugía General"; separators are kept.
fn prettify(raw: &str) -> String {
    let collapsed = collapse_whitespace(raw);
    let mut pretty = String::with_capacity(collapsed.len());
    let mut in_word = false;

    for c in collapsed.chars() {
        if !is_spanish_letter(c) {
            pretty.push(c);
            in_word = false;
        } else if in_word {
            pretty.extend(c.to_lowercase());
        } else {
            pretty.extend(c.to_uppercase());
            in_word = true;
        }
    }

    pretty
}

/// A pager code: starts with a digit and holds only digits, spaces, dots and
/// hyphens. Anything with letters is a comment.
fn is_pager_number(value: &str) -> bool {
    value.starts_with(|c: char| c.is_ascii_digit())
        && value.chars().all(|c| c.is_ascii_digit() || is_js_whitespace(c) || c == '.' || c == '-')
        && value.encode_utf16().count() <= MAX_PAGER_NUMBER_LENGTH
}

fn normalize_pager_number(value: &str) -> String {
    value.chars().filter(|c| !is_js_whitespace(*c)).collect()
}

/// Identity of a pager: spacing and case never tell two pagers apart.
fn beeper_device_key(value: &str) -> String {
    normalize_pager_number(value).to_lowercase()
}

fn non_blank(value: &str) -> Option<String> {
    let trimmed = js_trim(value);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

struct PerPersonColumns {
    beepers: [Option<usize>; 2],
    name: Option<usize>,
    category: Option<usize>,
    service: usize,
}

/// Finds the header of the per-person layout: a row with both a `Busca 1` and a
/// `Servicio` column. Returns its row index and columns.
fn detect_per_person_header(rows: &[Vec<String>]) -> Option<(usize, PerPersonColumns)> {
    rows.iter().take(HEADER_SCAN_ROWS).enumerate().find_map(|(index, row)| {
        let names: Vec<String> = row.iter().map(|cell| normalize_column_name(cell)).collect();
        let column = |name: &str| names.iter().position(|candidate| candidate == name);
        let first_beeper = column("BUSCA 1")?;

        Some((index, PerPersonColumns { beepers: [Some(first_beeper), column("BUSCA 2")], name: column("NOMBRE"), category: column("CATEGORIA"), service: column("SERVICIO")? }))
    })
}

fn cell_at(row: &[String], column: Option<usize>) -> &str {
    column.and_then(|index| row.get(index)).map(String::as_str).unwrap_or_default()
}

fn parse_per_person_sheet(sheet: &BeeperSheet<'_>, header_index: usize, columns: &PerPersonColumns) -> BeepersParseResult {
    let mut result = BeepersParseResult::default();

    for (source_row, row) in sheet.rows.iter().skip(header_index + 1).enumerate() {
        let service = js_trim(cell_at(row, Some(columns.service)));
        let pager_numbers: Vec<&str> = if service.is_empty() {
            Vec::new()
        } else {
            columns.beepers.iter().map(|column| js_trim(cell_at(row, *column))).filter(|value| is_pager_number(value)).collect()
        };

        if pager_numbers.is_empty() {
            result.skipped_row_count += 1;
            continue;
        }

        for pager_number in pager_numbers {
            result.records.push(ParsedBeeperRecord {
                device_number: normalize_pager_number(pager_number),
                department: prettify(service),
                name: non_blank(cell_at(row, columns.name)),
                category: non_blank(cell_at(row, columns.category)),
                holder_type: None,
                source_sheet: sheet.name.to_owned(),
                source_row,
            });
            result.parsed_cell_count += 1;
        }
    }

    result
}

fn is_holder_type_header(cell: &str) -> bool {
    let header = normalize_holder_header(cell);
    HOLDER_TYPE_KEYWORDS.iter().any(|keyword| header.contains(keyword))
}

fn detect_holder_type_header(rows: &[Vec<String>]) -> Option<usize> {
    rows.iter().take(HEADER_SCAN_ROWS).position(|row| row.iter().skip(1).any(|cell| is_holder_type_header(cell)))
}

fn parse_holder_type_sheet(sheet: &BeeperSheet<'_>) -> BeepersParseResult {
    let Some(header_index) = detect_holder_type_header(sheet.rows) else {
        return BeepersParseResult { skipped_row_count: sheet.rows.len(), ..BeepersParseResult::default() };
    };
    // The first column names the service; columns such as comments are ignored.
    let holder_types: Vec<(usize, String)> = sheet.rows[header_index]
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(_, cell)| is_holder_type_header(cell))
        .map(|(index, cell)| (index, prettify(cell)))
        .collect();
    let mut result = BeepersParseResult::default();

    for (source_row, row) in sheet.rows.iter().skip(header_index + 1).enumerate() {
        let service = js_trim(cell_at(row, Some(0)));
        let pagers: Vec<(&str, &String)> = if service.is_empty() {
            Vec::new()
        } else {
            holder_types.iter().map(|(column, holder_type)| (js_trim(cell_at(row, Some(*column))), holder_type)).filter(|(value, _)| is_pager_number(value)).collect()
        };

        if pagers.is_empty() {
            result.skipped_row_count += 1;
            continue;
        }

        for (pager_number, holder_type) in pagers {
            result.records.push(ParsedBeeperRecord {
                device_number: normalize_pager_number(pager_number),
                department: prettify(service),
                name: None,
                category: None,
                holder_type: Some(holder_type.clone()),
                source_sheet: sheet.name.to_owned(),
                source_row,
            });
            result.parsed_cell_count += 1;
        }
    }

    result
}

fn parse_beeper_sheet(sheet: &BeeperSheet<'_>) -> BeepersParseResult {
    match detect_per_person_header(sheet.rows) {
        Some((header_index, columns)) => parse_per_person_sheet(sheet, header_index, &columns),
        None => parse_holder_type_sheet(sheet),
    }
}

fn first_non_blank(current: Option<String>, incoming: Option<String>) -> Option<String> {
    let is_filled = |value: &Option<String>| value.as_deref().is_some_and(|text| !js_trim(text).is_empty());

    if is_filled(&current) {
        current
    } else if is_filled(&incoming) {
        incoming
    } else {
        None
    }
}

/// Completes the first record of a pager with what a later row adds, without
/// replacing anything the first row already said.
fn merge_beeper_fields(current: ParsedBeeperRecord, incoming: ParsedBeeperRecord) -> ParsedBeeperRecord {
    ParsedBeeperRecord {
        department: if js_trim(&current.department).is_empty() { incoming.department } else { current.department },
        name: first_non_blank(current.name, incoming.name),
        category: first_non_blank(current.category, incoming.category),
        holder_type: first_non_blank(current.holder_type, incoming.holder_type),
        source_sheet: if js_trim(&current.source_sheet).is_empty() { incoming.source_sheet } else { current.source_sheet },
        ..current
    }
}

pub fn parse_beeper_sheets(sheets: &[BeeperSheet<'_>]) -> BeepersParseResult {
    let mut combined = BeepersParseResult::default();
    let mut index_by_key: HashMap<String, usize> = HashMap::new();

    for sheet in sheets {
        let parsed = parse_beeper_sheet(sheet);
        combined.parsed_cell_count += parsed.parsed_cell_count;
        combined.skipped_row_count += parsed.skipped_row_count;

        for record in parsed.records {
            match index_by_key.entry(beeper_device_key(&record.device_number)) {
                Entry::Occupied(known) => {
                    let current = combined.records[*known.get()].clone();
                    combined.records[*known.get()] = merge_beeper_fields(current, record);
                }
                Entry::Vacant(unknown) => {
                    unknown.insert(combined.records.len());
                    combined.records.push(record);
                }
            }
        }
    }

    combined
}
