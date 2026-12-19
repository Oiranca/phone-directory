//! Reads CSV text the way the Electron import did with Papa Parse 5 defaults:
//! guessed line ending and delimiter, double-quote escaping, cells trimmed and
//! blank lines skipped. Files are decoded as UTF-8 by the caller.

use std::fmt;

use crate::contacts_settings::is_ecmascript_whitespace;

const QUOTE: char = '"';
const BYTE_ORDER_MARK: char = '\u{feff}';
const DEFAULT_DELIMITER: char = ',';
const DELIMITER_CANDIDATES: [char; 6] = [',', '\t', '|', ';', '\u{1e}', '\u{1f}'];
const DELIMITER_SAMPLE_ROWS: usize = 10;
const LINE_ENDING_SAMPLE_CHARS: usize = 1024 * 1024;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum CsvError {
    UnterminatedQuote,
    MalformedQuote,
    UndetectableDelimiter,
    FieldCount { expected: usize, parsed: usize },
}

impl fmt::Display for CsvError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnterminatedQuote => formatter.write_str("hay un campo entre comillas sin cerrar"),
            Self::MalformedQuote => formatter.write_str("hay comillas mal colocadas dentro de un campo"),
            Self::UndetectableDelimiter => formatter.write_str("no se pudo detectar el separador de columnas"),
            Self::FieldCount { expected, parsed } => {
                write!(formatter, "una fila tiene {parsed} columnas y la cabecera tiene {expected}")
            }
        }
    }
}

pub(crate) struct CsvRecords {
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub(crate) struct CsvText {
    characters: Vec<char>,
    newline: &'static [char],
    delimiter: char,
    delimiter_detected: bool,
}

struct RawRows {
    rows: Vec<Vec<String>>,
    errors: Vec<CsvError>,
}

impl CsvText {
    pub(crate) fn new(source: &str) -> Self {
        let characters: Vec<char> = source.strip_prefix(BYTE_ORDER_MARK).unwrap_or(source).chars().collect();
        let newline = guess_line_ending(&characters);
        let guessed = guess_delimiter(&characters, newline);
        Self { characters, newline, delimiter: guessed.unwrap_or(DEFAULT_DELIMITER), delimiter_detected: guessed.is_some() }
    }

    /// The first physical line as column names, empty when that line is blank,
    /// with the first problem found while reading it.
    pub(crate) fn header(&self) -> (Vec<String>, Option<CsvError>) {
        let mut raw = parse_rows(&self.characters, self.delimiter, self.newline, Some(1));
        let fields = raw.rows.pop().filter(|row| !is_blank(row)).map(|row| clean_row(&row)).unwrap_or_default();
        (fields, self.first_error(raw.errors))
    }

    /// The first physical row as the header, as Papa Parse reads it, and every
    /// non-blank row after it. A row whose column count differs from the
    /// header is an error for the whole file.
    pub(crate) fn records(&self) -> Result<CsvRecords, CsvError> {
        let raw = parse_rows(&self.characters, self.delimiter, self.newline, None);
        if let Some(error) = self.first_error(raw.errors) {
            return Err(error);
        }
        let mut physical_rows = raw.rows.iter();
        let header = physical_rows.next().map(|row| clean_row(row)).unwrap_or_default();
        let rows: Vec<Vec<String>> = physical_rows.filter(|row| !is_blank(row)).map(|row| clean_row(row)).collect();
        match rows.iter().find(|row| row.len() != header.len()) {
            Some(row) => Err(CsvError::FieldCount { expected: header.len(), parsed: row.len() }),
            None => Ok(CsvRecords { header, rows }),
        }
    }

    /// Every non-blank row, header included, whatever its column count: a
    /// sheet saved as CSV has no template header to hold its rows to.
    pub(crate) fn sheet_rows(&self) -> Result<Vec<Vec<String>>, CsvError> {
        let raw = parse_rows(&self.characters, self.delimiter, self.newline, None);
        match self.first_error(raw.errors) {
            Some(error) => Err(error),
            None => Ok(raw.rows.into_iter().filter(|row| !is_blank(row)).collect()),
        }
    }

    fn first_error(&self, mut errors: Vec<CsvError>) -> Option<CsvError> {
        if errors.is_empty() {
            return (!self.delimiter_detected).then_some(CsvError::UndetectableDelimiter);
        }
        Some(errors.swap_remove(0))
    }
}

fn js_trimmed(value: &str) -> &str {
    value.trim_matches(is_ecmascript_whitespace)
}

fn clean_row(row: &[String]) -> Vec<String> {
    row.iter().map(|cell| js_trimmed(cell).to_owned()).collect()
}

fn is_blank(row: &[String]) -> bool {
    row.iter().all(|cell| js_trimmed(cell).is_empty())
}

fn find_char(input: &[char], needle: char, from: usize) -> Option<usize> {
    input.get(from..)?.iter().position(|character| *character == needle).map(|offset| from + offset)
}

fn find_sequence(input: &[char], needle: &[char], from: usize) -> Option<usize> {
    input.get(from..)?.windows(needle.len()).position(|window| window == needle).map(|offset| from + offset)
}

fn text(characters: &[char]) -> String {
    characters.iter().collect()
}

fn unescaped(characters: &[char]) -> String {
    text(characters).replace("\"\"", "\"")
}

/// Counts the whitespace between a closing quote and `until`, when nothing
/// else sits between them.
fn padding_after_quote(input: &[char], quote: usize, until: Option<usize>) -> usize {
    let between = until.and_then(|until| input.get(quote + 1..until)).unwrap_or_default();
    if between.iter().all(|character| is_ecmascript_whitespace(*character)) { between.len() } else { 0 }
}

fn parse_unquoted_rows(input: &[char], delimiter: char, newline: &[char], preview: Option<usize>) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut start = 0;
    loop {
        let end = find_sequence(input, newline, start);
        let line = &input[start..end.unwrap_or(input.len())];
        rows.push(line.split(|character| *character == delimiter).map(text).collect());
        if preview.is_some_and(|limit| rows.len() > limit) {
            rows.truncate(preview.unwrap_or_default());
            return rows;
        }
        match end {
            Some(end) => start = end + newline.len(),
            None => return rows,
        }
    }
}

fn parse_rows(input: &[char], delimiter: char, newline: &[char], preview: Option<usize>) -> RawRows {
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut errors = Vec::new();
    if input.is_empty() {
        return RawRows { rows, errors };
    }
    if !input.contains(&QUOTE) {
        return RawRows { rows: parse_unquoted_rows(input, delimiter, newline, preview), errors };
    }

    let length = input.len();
    let mut cursor = 0;
    let mut row: Vec<String> = Vec::new();
    let mut next_delimiter = find_char(input, delimiter, cursor);
    let mut next_newline = find_sequence(input, newline, cursor);
    let reached_preview = |rows: &Vec<Vec<String>>| preview.is_some_and(|limit| rows.len() >= limit);

    loop {
        if input.get(cursor) == Some(&QUOTE) {
            let mut quote = cursor;
            cursor += 1;
            loop {
                let Some(found) = find_char(input, QUOTE, quote + 1) else {
                    errors.push(CsvError::UnterminatedQuote);
                    row.push(text(&input[cursor.min(length)..]));
                    rows.push(row);
                    return RawRows { rows, errors };
                };
                quote = found;
                if quote == length - 1 {
                    row.push(unescaped(&input[cursor..quote]));
                    rows.push(row);
                    return RawRows { rows, errors };
                }
                if input[quote + 1] == QUOTE {
                    quote += 1;
                    continue;
                }
                if next_delimiter.is_some_and(|position| position <= quote) {
                    next_delimiter = find_char(input, delimiter, quote + 1);
                }
                if next_newline.is_some_and(|position| position <= quote) {
                    next_newline = find_sequence(input, newline, quote + 1);
                }
                let nearest = match (next_delimiter, next_newline) {
                    (Some(delimiter), Some(newline)) => Some(delimiter.min(newline)),
                    (delimiter, None) => delimiter,
                    (None, Some(_)) => None,
                };
                let padding = padding_after_quote(input, quote, nearest);
                if input.get(quote + 1 + padding) == Some(&delimiter) {
                    row.push(unescaped(&input[cursor..quote]));
                    cursor = quote + 2 + padding;
                    next_delimiter = find_char(input, delimiter, cursor);
                    next_newline = find_sequence(input, newline, cursor);
                    break;
                }
                let padding = padding_after_quote(input, quote, next_newline);
                let line_end = quote + 1 + padding;
                if input.get(line_end..line_end + newline.len()) == Some(newline) {
                    row.push(unescaped(&input[cursor..quote]));
                    rows.push(std::mem::take(&mut row));
                    cursor = line_end + newline.len();
                    next_newline = find_sequence(input, newline, cursor);
                    next_delimiter = find_char(input, delimiter, cursor);
                    if reached_preview(&rows) {
                        return RawRows { rows, errors };
                    }
                    break;
                }
                errors.push(CsvError::MalformedQuote);
                quote += 1;
            }
            continue;
        }

        if let Some(position) = next_delimiter.filter(|position| next_newline.is_none_or(|newline| *position < newline)) {
            row.push(text(&input[cursor..position]));
            cursor = position + 1;
            next_delimiter = find_char(input, delimiter, cursor);
            continue;
        }

        let Some(position) = next_newline else { break };
        row.push(text(&input[cursor..position]));
        rows.push(std::mem::take(&mut row));
        cursor = position + newline.len();
        next_newline = find_sequence(input, newline, cursor);
        if reached_preview(&rows) {
            return RawRows { rows, errors };
        }
    }

    row.push(text(&input[cursor.min(length)..]));
    rows.push(row);
    RawRows { rows, errors }
}

/// Picks `\n`, `\r\n` or `\r` from the text outside quoted fields.
fn guess_line_ending(input: &[char]) -> &'static [char] {
    let sample = &input[..input.len().min(LINE_ENDING_SAMPLE_CHARS)];
    let mut unquoted = Vec::with_capacity(sample.len());
    let mut index = 0;
    while index < sample.len() {
        if sample[index] == QUOTE {
            if let Some(closing) = find_char(sample, QUOTE, index + 1) {
                index = closing + 1;
                continue;
            }
        }
        unquoted.push(sample[index]);
        index += 1;
    }

    let by_carriage_return: Vec<&[char]> = unquoted.split(|character| *character == '\r').collect();
    let before_first_line_feed = unquoted.iter().position(|character| *character == '\n');
    let line_feed_comes_first = before_first_line_feed.is_some_and(|position| position < by_carriage_return[0].len());
    if by_carriage_return.len() == 1 || line_feed_comes_first {
        return &['\n'];
    }
    let followed_by_line_feed = by_carriage_return.iter().filter(|piece| piece.first() == Some(&'\n')).count();
    if followed_by_line_feed * 2 >= by_carriage_return.len() { &['\r', '\n'] } else { &['\r'] }
}

/// Picks the candidate that splits the first rows into the most columns with
/// the steadiest column count. `None` when no candidate yields two columns.
fn guess_delimiter(input: &[char], newline: &[char]) -> Option<char> {
    let mut best: Option<(char, usize, f64)> = None;
    for candidate in DELIMITER_CANDIDATES {
        let sample = parse_rows(input, candidate, newline, Some(DELIMITER_SAMPLE_ROWS)).rows;
        let mut variation = 0_usize;
        let mut total_fields = 0_usize;
        let mut blank_rows = 0_usize;
        let mut previous: Option<usize> = None;
        for row in &sample {
            if is_blank(row) {
                blank_rows += 1;
                continue;
            }
            total_fields += row.len();
            if let Some(previous) = previous {
                variation += row.len().abs_diff(previous);
            }
            previous = Some(row.len());
        }
        let average = if sample.is_empty() { 0.0 } else { total_fields as f64 / (sample.len() - blank_rows) as f64 };
        let steadier = best.is_none_or(|(_, best_variation, _)| variation <= best_variation);
        let wider = best.is_none_or(|(_, _, best_average)| average > best_average);
        if steadier && wider && average > 1.99 {
            best = Some((candidate, variation, average));
        }
    }
    best.map(|(delimiter, _, _)| delimiter)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records(source: &str) -> Result<(Vec<String>, Vec<Vec<String>>), CsvError> {
        CsvText::new(source).records().map(|records| (records.header, records.rows))
    }

    fn row(cells: &[&str]) -> Vec<String> {
        cells.iter().map(|cell| (*cell).to_owned()).collect()
    }

    #[test]
    fn reads_comma_separated_rows_and_trims_cells() {
        let (header, rows) = records("type, displayName \nperson,  Ana Pérez\n").unwrap();

        assert_eq!(header, row(&["type", "displayName"]));
        assert_eq!(rows, vec![row(&["person", "Ana Pérez"])]);
    }

    #[test]
    fn strips_a_byte_order_mark_before_a_plain_or_quoted_header() {
        assert_eq!(records("\u{feff}type,displayName\n").unwrap().0, row(&["type", "displayName"]));
        assert_eq!(records("\u{feff}\"type\",\"displayName\"\n").unwrap().0, row(&["type", "displayName"]));
    }

    #[test]
    fn detects_semicolon_and_tab_delimiters() {
        assert_eq!(records("type;displayName\nperson;Ana\n").unwrap().1, vec![row(&["person", "Ana"])]);
        assert_eq!(records("type\tdisplayName\nperson\tAna\n").unwrap().1, vec![row(&["person", "Ana"])]);
    }

    #[test]
    fn prefers_the_comma_when_cells_contain_pipe_separated_lists() {
        let (_, rows) = records("type,displayName,tags\nperson,Ana,uci|planta|noche\nperson,Luis,uci\n").unwrap();

        assert_eq!(rows[0], row(&["person", "Ana", "uci|planta|noche"]));
    }

    #[test]
    fn reads_pipe_separated_rows() {
        assert_eq!(records("type|displayName\nperson|Ana\n").unwrap().1, vec![row(&["person", "Ana"])]);
    }

    #[test]
    fn takes_the_first_physical_row_as_the_header_even_when_it_is_blank() {
        // As Papa Parse does: the blank line is the header, so the rows below do not fit it.
        assert_eq!(records("\ntype,displayName\nperson,Ana\n").unwrap_err(), CsvError::FieldCount { expected: 1, parsed: 2 });
        assert_eq!(CsvText::new("\ntype,displayName\nperson,Ana\n").header().0, Vec::<String>::new());
    }

    #[test]
    fn reads_windows_and_old_mac_line_endings() {
        assert_eq!(records("type,displayName\r\nperson,Ana\r\n").unwrap().1, vec![row(&["person", "Ana"])]);
        assert_eq!(records("type,displayName\rperson,Ana\r").unwrap().1, vec![row(&["person", "Ana"])]);
    }

    #[test]
    fn keeps_delimiters_line_breaks_and_doubled_quotes_inside_quoted_cells() {
        let (_, rows) = records("type,displayName,notes\nperson,\"Pérez, Ana\",\"dice \"\"hola\"\"\nsegunda línea\"\n").unwrap();

        assert_eq!(rows, vec![row(&["person", "Pérez, Ana", "dice \"hola\"\nsegunda línea"])]);
    }

    #[test]
    fn a_line_break_inside_quotes_does_not_decide_the_line_ending() {
        let (_, rows) = records("type,displayName\r\nperson,\"Ana\nPérez\"\r\nperson,Luis\r\n").unwrap();

        assert_eq!(rows, vec![row(&["person", "Ana\nPérez"]), row(&["person", "Luis"])]);
    }

    #[test]
    fn accepts_spaces_between_a_closing_quote_and_the_delimiter() {
        let (_, rows) = records("type,displayName\n\"person\" ,\"Ana\"\n").unwrap();

        assert_eq!(rows, vec![row(&["person", "Ana"])]);
    }

    #[test]
    fn reads_a_quoted_last_cell_without_a_final_line_break() {
        assert_eq!(records("type,displayName\nperson,\"Ana\"").unwrap().1, vec![row(&["person", "Ana"])]);
    }

    #[test]
    fn skips_blank_and_whitespace_only_lines() {
        let (_, rows) = records("type,displayName\n\n , \nperson,Ana\n\n").unwrap();

        assert_eq!(rows, vec![row(&["person", "Ana"])]);
    }

    #[test]
    fn a_header_only_file_has_no_rows() {
        let (header, rows) = records("type,displayName\n").unwrap();

        assert_eq!(header.len(), 2);
        assert!(rows.is_empty());
    }

    #[test]
    fn the_header_is_the_first_physical_line_even_when_it_is_blank() {
        assert_eq!(CsvText::new("\ntype,displayName\n").header(), (Vec::new(), None));
        assert_eq!(CsvText::new("type,displayName\nperson,Ana\n").header(), (row(&["type", "displayName"]), None));
    }

    #[test]
    fn reports_rows_with_too_few_or_too_many_columns() {
        assert_eq!(records("type,displayName,notes\nperson,Ana\nperson,Luis,x\n").unwrap_err(), CsvError::FieldCount { expected: 3, parsed: 2 });
        assert_eq!(records("type,displayName\nperson,Ana,extra\n").unwrap_err(), CsvError::FieldCount { expected: 2, parsed: 3 });
    }

    #[test]
    fn reports_an_unterminated_quoted_cell() {
        assert_eq!(records("type,displayName\nperson,\"Ana\n").unwrap_err(), CsvError::UnterminatedQuote);
    }

    #[test]
    fn reports_text_after_a_closing_quote() {
        assert_eq!(records("type,displayName\nperson,\"Ana\"x\nperson,Luis\n").unwrap_err(), CsvError::MalformedQuote);
    }

    #[test]
    fn reports_a_single_column_file_as_having_no_detectable_delimiter() {
        assert_eq!(records("type\nperson\n").unwrap_err(), CsvError::UndetectableDelimiter);
        assert_eq!(CsvText::new("type\nperson\n").header(), (row(&["type"]), Some(CsvError::UndetectableDelimiter)));
    }

    #[test]
    fn a_quote_problem_below_the_header_does_not_affect_reading_the_header() {
        assert_eq!(CsvText::new("type,displayName\nperson,\"Ana\n").header(), (row(&["type", "displayName"]), None));
    }
}
