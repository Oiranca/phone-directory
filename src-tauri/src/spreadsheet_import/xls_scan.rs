//! Bounds the text an XLS workbook unfolds into, before calamine opens it.
//!
//! calamine builds every cell of every sheet while opening, and a cell that
//! refers to a shared string gets its own copy of it. One long string referred
//! to by many cells therefore costs `length x references` in memory, long before
//! any budget could see a cell. This walks the same BIFF records calamine will
//! walk and adds up that cost first, so a workbook over the text limit is
//! refused without being opened.
//!
//! The walk mirrors calamine's own, record for record: the same record and
//! CONTINUE handling, the same shared-string layout, and the same sheet
//! offsets (a sheet is walked once per BoundSheet entry, as calamine does). Where
//! calamine would fail, the walk stops and leaves the failure to calamine.

use std::io::{Cursor, Read};

use super::grid::CellBudget;

const BOF: u16 = 0x0809;
const EOF: u16 = 0x000A;
const BOUND_SHEET: u16 = 0x0085;
const SHARED_STRING_TABLE: u16 = 0x00FC;
const CONTINUE: u16 = 0x003C;
const LABEL_SST: u16 = 0x00FD;
/// Records that carry their own text inline.
const INLINE_TEXT: [u16; 3] = [0x0204, 0x00D6, 0x0207];
/// A character is at most three bytes once decoded to UTF-8.
const MAX_BYTES_PER_CHAR: u64 = 3;

fn u16_at(bytes: &[u8]) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(..2)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(..4)?.try_into().ok()?))
}

/// A record and the CONTINUE records that follow it.
struct Record<'a> {
    typ: u16,
    data: &'a [u8],
    cont: Vec<&'a [u8]>,
}

impl Record<'_> {
    fn continue_record(&mut self) -> bool {
        if self.cont.is_empty() {
            false
        } else {
            self.data = self.cont.remove(0);
            true
        }
    }

    fn skip(&mut self, mut length: usize) -> Option<()> {
        while length > 0 {
            if self.data.is_empty() && !self.continue_record() {
                return None;
            }
            let skipped = length.min(self.data.len());
            self.data = &self.data[skipped..];
            length -= skipped;
        }
        Some(())
    }

    fn inline_bytes(&self) -> u64 {
        (self.data.len() + self.cont.iter().map(|part| part.len()).sum::<usize>()) as u64
    }
}

struct Records<'a> {
    stream: &'a [u8],
}

impl<'a> Iterator for Records<'a> {
    /// `Err` where calamine would fail to read the stream.
    type Item = Result<Record<'a>, ()>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.stream.len() < 4 {
            return if self.stream.is_empty() { None } else { Some(Err(())) };
        }
        let typ = u16_at(self.stream)?;
        let length = usize::from(u16_at(&self.stream[2..])?);
        if self.stream.len() < length + 4 {
            return Some(Err(()));
        }
        let (record, next) = self.stream.split_at(length + 4);
        self.stream = next;
        let mut cont = Vec::new();
        if next.len() > 4 && u16_at(next) == Some(CONTINUE) {
            while self.stream.len() > 4 && u16_at(self.stream) == Some(CONTINUE) {
                let length = usize::from(u16_at(&self.stream[2..])?);
                if self.stream.len() < length + 4 {
                    return Some(Err(()));
                }
                let (part, rest) = self.stream.split_at(length + 4);
                cont.push(&part[4..]);
                self.stream = rest;
            }
        }
        Some(Ok(Record { typ, data: &record[4..], cont }))
    }
}

/// The decoded size, at most, of one shared string, advancing past it.
fn string_weight(record: &mut Record<'_>) -> Option<u64> {
    if record.data.is_empty() {
        return Some(0);
    }
    if record.data.len() < 3 {
        return None;
    }
    let characters = usize::from(u16_at(record.data)?);
    let flags = record.data[2];
    record.data = &record.data[3..];
    let mut high_byte = flags & 0x1 != 0;
    let mut runs = 0;
    let mut extension = 0;

    if flags & 0x8 != 0 {
        runs = usize::from(u16_at(record.data)?);
        record.data = &record.data[2..];
    }

    if flags & 0x4 != 0 {
        extension = u32_at(record.data)? as i32 as usize;
        record.data = &record.data[4..];
    }

    let mut left = characters;
    while left > 0 {
        let width = if high_byte { 2 } else { 1 };
        let taken = (record.data.len() / width).min(left);
        record.data = &record.data[taken * width..];
        left -= taken;
        if left > 0 {
            if !record.continue_record() {
                return None;
            }
            high_byte = record.data.first()? & 0x1 != 0;
            record.data = &record.data[1..];
        }
    }

    record.skip(runs * 4)?;
    record.skip(extension)?;
    Some(characters as u64 * MAX_BYTES_PER_CHAR)
}

/// The decoded size of each shared string, in table order.
fn shared_string_weights(mut record: Record<'_>) -> Option<Vec<u64>> {
    if record.data.len() < 8 {
        return None;
    }
    record.data = &record.data[8..];
    let mut weights = Vec::new();

    while !record.data.is_empty() || record.continue_record() {
        weights.push(string_weight(&mut record)?);
    }

    Some(weights)
}

fn workbook_stream(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut compound = cfb::CompoundFile::open(Cursor::new(bytes)).ok()?;
    let mut stream = compound.open_stream("Workbook").or_else(|_| compound.open_stream("Book")).ok()?;
    let mut content = Vec::new();
    stream.read_to_end(&mut content).ok()?;
    Some(content)
}

/// Fails with the text-limit message when the cells of the workbook would
/// hold more text than `budget` allows, counting each reference to a shared
/// string in full.
pub fn check_xls_text(bytes: &[u8], budget: &CellBudget) -> Result<(), String> {
    let Some(stream) = workbook_stream(bytes) else { return Ok(()) };
    let mut weights: Vec<u64> = Vec::new();
    let mut sheet_offsets = Vec::new();

    for record in (Records { stream: &stream }) {
        budget.check_time()?;
        let Ok(record) = record else { return Ok(()) };

        match record.typ {
            SHARED_STRING_TABLE => match shared_string_weights(record) {
                Some(parsed) => weights = parsed,
                None => return Ok(()),
            },
            BOUND_SHEET => match u32_at(record.data) {
                Some(offset) if record.data.len() >= 6 => sheet_offsets.push(offset as usize),
                _ => return Ok(()),
            },
            EOF => break,
            _ => {}
        }
    }

    let mut total: u64 = 0;

    for offset in sheet_offsets {
        let Some(sheet) = stream.get(offset..) else { return Ok(()) };
        let mut has_sheet_start = false;
        let mut nested = 0usize;

        for record in (Records { stream: sheet }) {
            budget.check_time()?;
            let Ok(record) = record else { break };

            if nested > 0 {
                match record.typ {
                    BOF => nested += 1,
                    EOF => nested -= 1,
                    _ => {}
                }
                continue;
            }

            match record.typ {
                BOF if has_sheet_start => nested += 1,
                BOF => has_sheet_start = true,
                LABEL_SST => {
                    if let Some(index) = record.data.get(6..).and_then(u32_at) {
                        total = total.saturating_add(weights.get(index as usize).copied().unwrap_or(0));
                    }
                }
                typ if INLINE_TEXT.contains(&typ) => total = total.saturating_add(record.inline_bytes().saturating_mul(MAX_BYTES_PER_CHAR)),
                EOF => break,
                _ => {}
            }

            budget.check_text_fits(total)?;
        }
    }

    Ok(())
}

#[cfg(test)]
pub mod test_support {
    //! Writes small BIFF8 workbooks, so tests can build the shapes calamine allows.

    use std::io::{Cursor, Write};

    use super::{BOF, BOUND_SHEET, CONTINUE, EOF, LABEL_SST, SHARED_STRING_TABLE};

    const MAX_RECORD_DATA: usize = 8224;

    pub struct XlsSheet {
        pub name: &'static str,
        /// `(row, column, shared string index)`
        pub cells: Vec<(u16, u16, usize)>,
    }

    fn record(typ: u16, data: &[u8]) -> Vec<u8> {
        let mut bytes = typ.to_le_bytes().to_vec();
        bytes.extend((data.len() as u16).to_le_bytes());
        bytes.extend(data);
        bytes
    }

    fn bof(kind: u16) -> Vec<u8> {
        let mut data = 0x0600u16.to_le_bytes().to_vec();
        data.extend(kind.to_le_bytes());
        data.extend([0; 12]);
        record(BOF, &data)
    }

    fn bound_sheet(offset: u32, name: &str) -> Vec<u8> {
        let mut data = offset.to_le_bytes().to_vec();
        data.extend([0, 0, name.len() as u8, 0]);
        data.extend(name.as_bytes());
        record(BOUND_SHEET, &data)
    }

    /// The SST record and its CONTINUE records, splitting long strings as Excel does.
    fn shared_strings(strings: &[String], references: usize) -> Vec<u8> {
        let mut parts: Vec<Vec<u8>> = Vec::new();
        let mut current = (references as u32).to_le_bytes().to_vec();
        current.extend((strings.len() as u32).to_le_bytes());

        for text in strings {
            if current.len() + 3 > MAX_RECORD_DATA {
                parts.push(std::mem::take(&mut current));
            }
            // Text outside ASCII is stored as UTF-16, with every continuation saying so. An ASCII
            // prefix stays one byte per character, and the record then ends where the width changes.
            let narrow_length = text.find(|c: char| !c.is_ascii()).unwrap_or(text.len());
            let (narrow, wide) = text.split_at(narrow_length);
            current.extend((text.chars().count() as u16).to_le_bytes());
            current.push(u8::from(narrow.is_empty() && !wide.is_empty()));
            for (part, is_wide) in [(narrow, false), (wide, true)] {
                let encoded: Vec<u8> = if is_wide { part.encode_utf16().flat_map(u16::to_le_bytes).collect() } else { part.as_bytes().to_vec() };
                let mut characters = encoded.as_slice();
                if is_wide && !narrow.is_empty() && !part.is_empty() {
                    parts.push(std::mem::replace(&mut current, vec![1]));
                }
                while !characters.is_empty() {
                    // A wide character is two bytes and is never split between records.
                    if MAX_RECORD_DATA - current.len() < if is_wide { 2 } else { 1 } {
                        parts.push(std::mem::replace(&mut current, vec![u8::from(is_wide)]));
                    }
                    let room = MAX_RECORD_DATA - current.len();
                    let taken = (room - if is_wide { room % 2 } else { 0 }).min(characters.len());
                    current.extend(&characters[..taken]);
                    characters = &characters[taken..];
                }
            }
        }
        parts.push(current);

        parts.iter().enumerate().flat_map(|(index, part)| record(if index == 0 { SHARED_STRING_TABLE } else { CONTINUE }, part)).collect()
    }

    fn worksheet(cells: &[(u16, u16, usize)]) -> Vec<u8> {
        let mut bytes = bof(0x0010);
        for (row, column, index) in cells {
            let mut data = row.to_le_bytes().to_vec();
            data.extend(column.to_le_bytes());
            data.extend([0, 0]);
            data.extend((*index as u32).to_le_bytes());
            bytes.extend(record(LABEL_SST, &data));
        }
        bytes.extend(record(EOF, &[]));
        bytes
    }

    /// A workbook whose cells show `strings` by index.
    pub fn xls(strings: &[String], sheets: &[XlsSheet]) -> Vec<u8> {
        let references = sheets.iter().map(|sheet| sheet.cells.len()).sum();
        let tail: Vec<u8> = [shared_strings(strings, references), record(EOF, &[])].concat();
        let globals_length = bof(0x0005).len() + sheets.iter().map(|sheet| bound_sheet(0, sheet.name).len()).sum::<usize>() + tail.len();
        let mut stream = bof(0x0005);
        let mut offset = globals_length;
        for sheet in sheets {
            stream.extend(bound_sheet(offset as u32, sheet.name));
            offset += worksheet(&sheet.cells).len();
        }
        stream.extend(tail);
        for sheet in sheets {
            stream.extend(worksheet(&sheet.cells));
        }
        // A short stream would live in the mini stream, which calamine reads as well; padding keeps the layout plain.
        stream.resize(stream.len().max(4096), 0);

        let mut compound = cfb::CompoundFile::create(Cursor::new(Vec::new())).expect("compound file is created in memory");
        compound.create_stream("/Workbook").expect("stream is created").write_all(&stream).expect("stream is written");
        compound.into_inner().into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::{super::grid::too_much_text, test_support::*, *};

    fn sheet_showing(index: usize, cells: usize) -> XlsSheet {
        XlsSheet { name: "Listado", cells: (0..cells).map(|row| (row as u16, 0, index)).collect() }
    }

    #[test]
    fn refuses_one_long_string_shown_by_many_cells() {
        // 1000 cells x 32 767 characters: about 33 MB once every cell holds its copy.
        let workbook = xls(&["a".repeat(32_767)], &[sheet_showing(0, 1000)]);

        assert_eq!(check_xls_text(&workbook, &CellBudget::default()), Err(too_much_text()));
    }

    #[test]
    fn counts_every_reference_to_a_string_at_its_full_size() {
        // 10 references x 100 characters x 3 bytes.
        let workbook = xls(&["a".repeat(100)], &[sheet_showing(0, 10)]);

        assert_eq!(check_xls_text(&workbook, &CellBudget::with_text_limit(2999)), Err(too_much_text()));
        assert_eq!(check_xls_text(&workbook, &CellBudget::with_text_limit(3000)), Ok(()));
    }

    #[test]
    fn weighs_a_string_that_is_continued_across_records_as_one() {
        // 20 000 characters do not fit one record, so the table continues.
        let workbook = xls(&["a".repeat(20_000)], &[sheet_showing(0, 1)]);

        assert_eq!(check_xls_text(&workbook, &CellBudget::with_text_limit(59_999)), Err(too_much_text()));
        assert_eq!(check_xls_text(&workbook, &CellBudget::with_text_limit(60_000)), Ok(()));
    }

    #[test]
    fn weighs_a_wide_string_whose_continuations_keep_their_width() {
        // 20 000 two-byte characters span several records, each starting with a width flag.
        let workbook = xls(&["é".repeat(20_000)], &[sheet_showing(0, 1)]);

        assert_eq!(check_xls_text(&workbook, &CellBudget::with_text_limit(59_999)), Err(too_much_text()));
        assert_eq!(check_xls_text(&workbook, &CellBudget::with_text_limit(60_000)), Ok(()));
    }

    #[test]
    fn weighs_a_string_that_turns_wide_in_a_continuation() {
        let workbook = xls(&[format!("{}{}", "a".repeat(100), "é".repeat(20_000))], &[sheet_showing(0, 1)]);

        assert_eq!(check_xls_text(&workbook, &CellBudget::with_text_limit(60_299)), Err(too_much_text()));
        assert_eq!(check_xls_text(&workbook, &CellBudget::with_text_limit(60_300)), Ok(()));
    }

    #[test]
    fn weighs_each_reference_by_the_string_it_names() {
        let workbook = xls(&["a".repeat(10), "b".repeat(1000)], &[XlsSheet { name: "Listado", cells: vec![(0, 0, 0), (1, 0, 0), (2, 0, 1)] }]);

        // 10 x 3 x 2 + 1000 x 3
        assert_eq!(check_xls_text(&workbook, &CellBudget::with_text_limit(3059)), Err(too_much_text()));
        assert_eq!(check_xls_text(&workbook, &CellBudget::with_text_limit(3060)), Ok(()));
    }

    #[test]
    fn leaves_a_file_it_cannot_read_to_the_workbook_reader() {
        assert_eq!(check_xls_text(b"not a compound file", &CellBudget::default()), Ok(()));
    }
}
