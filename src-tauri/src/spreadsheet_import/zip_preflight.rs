//! Validates the ZIP container of an XLSX or ODS file before any parser sees it.
//!
//! The container must be one unambiguous archive: it starts at byte 0, ends in
//! the end record that closes the file with nothing hidden after it, and names no entry twice. The
//! declared sizes are checked against the import limits, then every entry is
//! inflated once under its declared size. The importer parses the validated
//! entries, not the original bytes (`rebuild_stored_zip`), so a reader that
//! would have interpreted the container differently never sees it.

use std::{collections::HashSet, io::Read};

use flate2::{read::DeflateDecoder, Crc};

use super::MAX_SHEETS;

const MAX_ZIP_UNCOMPRESSED_BYTES: u64 = 25 * 1024 * 1024;
const MAX_XML_UNCOMPRESSED_BYTES: u64 = 20 * 1024 * 1024;
// Text-heavy ODS exports legitimately exceed 30:1; the byte caps above stay the
// primary bounds.
const MAX_ZIP_COMPRESSION_RATIO: f64 = 50.0;

const END_OF_CENTRAL_DIRECTORY: u32 = 0x0605_4b50;
const CENTRAL_FILE_HEADER: u32 = 0x0201_4b50;
const LOCAL_FILE_HEADER: u32 = 0x0403_4b50;
const DATA_DESCRIPTOR: u32 = 0x0807_4b50;
const END_OF_CENTRAL_DIRECTORY_SIZE: usize = 22;
const MAX_ZIP_COMMENT_SIZE: usize = 0xffff;
const FLAG_DATA_DESCRIPTOR: u16 = 0x08;
const METHOD_STORED: u16 = 0;
const METHOD_DEFLATED: u16 = 8;

pub const READ_ERROR: &str = "No se pudo leer la hoja de cálculo seleccionada.";
pub const UNSUPPORTED_FORMAT: &str = "No se pudo leer la hoja de cálculo seleccionada. El formato del archivo no es compatible.";
pub const INVALID_ZIP: &str = "No se pudo validar la hoja de cálculo seleccionada. El archivo ZIP no es válido.";
const DUPLICATE_ENTRY: &str = "No se pudo validar la hoja de cálculo seleccionada. El ZIP contiene nombres internos repetidos.";
const INVALID_DIRECTORY: &str = "No se pudo validar la hoja de cálculo seleccionada. El directorio ZIP no es válido.";
const INVALID_HEADER: &str = "No se pudo validar la hoja de cálculo seleccionada. El encabezado ZIP no es válido.";
const NAME_MISMATCH: &str = "No se pudo validar la hoja de cálculo seleccionada. Los nombres internos del ZIP no coinciden.";
const FLAG_MISMATCH: &str = "No se pudo validar la hoja de cálculo seleccionada. Los indicadores internos del ZIP no coinciden.";
const INCOMPLETE_CONTENT: &str = "No se pudo validar la hoja de cálculo seleccionada. El contenido ZIP está incompleto.";
const SIZE_MISMATCH: &str = "No se pudo validar la hoja de cálculo seleccionada. Los tamaños internos del ZIP no coinciden.";
const INCOMPLETE_DESCRIPTOR: &str = "No se pudo validar la hoja de cálculo seleccionada. El descriptor de datos del ZIP está incompleto.";
const DESCRIPTOR_MISMATCH: &str = "No se pudo validar la hoja de cálculo seleccionada. El descriptor de datos del ZIP no coincide.";
const EXPANDS_TOO_MUCH: &str = "La hoja de cálculo se expande demasiado al abrirse. Divide el archivo antes de importarlo.";
const TOO_MUCH_XML: &str = "La hoja de cálculo contiene demasiado contenido interno. Divide el archivo antes de importarlo.";
const TOO_COMPRESSED: &str = "La hoja de cálculo está demasiado comprimida para importarla con seguridad. Exporta una versión más pequeña.";

pub fn too_many_sheets() -> String {
    format!("El archivo supera el límite máximo de {MAX_SHEETS} hojas. Divide el archivo antes de importarlo.")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ZipEntry {
    pub file_name: String,
    flags: u16,
    method: u16,
    crc32: u32,
    compressed_size: u64,
    uncompressed_size: u64,
    local_header_offset: i64,
    data_start: usize,
}

fn u16_at(bytes: &[u8], offset: usize) -> Result<u16, String> {
    bytes
        .get(offset..offset + 2)
        .map(|slice| u16::from_le_bytes([slice[0], slice[1]]))
        .ok_or_else(|| READ_ERROR.to_owned())
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, String> {
    bytes
        .get(offset..offset + 4)
        .map(|slice| u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
        .ok_or_else(|| READ_ERROR.to_owned())
}

/// A 32-bit size or offset; the ZIP64 placeholder is refused as unreadable.
fn size_at(bytes: &[u8], offset: usize) -> Result<u64, String> {
    match u32_at(bytes, offset)? {
        0xffff_ffff => Err(READ_ERROR.to_owned()),
        value => Ok(u64::from(value)),
    }
}

/// The end record that closes the file: the one whose comment runs exactly to
/// the last byte. Any other end record is not the one a reader would use.
fn find_end_of_central_directory(bytes: &[u8]) -> Option<usize> {
    let last = bytes.len().checked_sub(END_OF_CENTRAL_DIRECTORY_SIZE)?;
    let first = last.saturating_sub(MAX_ZIP_COMMENT_SIZE);

    (first..=last).rev().find(|offset| {
        u32_at(bytes, *offset) == Ok(END_OF_CENTRAL_DIRECTORY)
            && u16_at(bytes, offset + 20).is_ok_and(|comment| offset + END_OF_CENTRAL_DIRECTORY_SIZE + usize::from(comment) == bytes.len())
    })
}

/// A file that starts like an archive is judged as one, so a broken container
/// is refused as such rather than mistaken for something else.
pub fn is_zip(bytes: &[u8]) -> bool {
    bytes.starts_with(&LOCAL_FILE_HEADER.to_le_bytes()) || find_end_of_central_directory(bytes).is_some()
}

/// A second end record in the closing record's comment is what a reader
/// scanning backwards from the end would take instead of the real one. The same
/// bytes inside entry data say nothing: the directory decides where entries are.
fn comment_hides_end_record(bytes: &[u8], end_offset: usize) -> bool {
    bytes[end_offset + 4..].windows(4).any(|window| window == END_OF_CENTRAL_DIRECTORY.to_le_bytes())
}

fn file_name_at(bytes: &[u8], start: usize, end: usize) -> String {
    String::from_utf8_lossy(&bytes[start..end]).into_owned()
}

/// Checks one local header (and data descriptor) against its directory entry,
/// and records where the entry's data starts.
fn check_local_header(bytes: &[u8], entry: &mut ZipEntry, boundary: i64) -> Result<(), String> {
    let invalid_header = || INVALID_HEADER.to_owned();
    let offset = usize::try_from(entry.local_header_offset).map_err(|_| invalid_header())?;

    if offset + 30 > bytes.len() || u32_at(bytes, offset)? != LOCAL_FILE_HEADER {
        return Err(invalid_header());
    }

    let flags = u16_at(bytes, offset + 6)?;
    let local_crc32 = u32_at(bytes, offset + 14)?;
    let local_compressed_size = size_at(bytes, offset + 18)?;
    let local_uncompressed_size = size_at(bytes, offset + 22)?;
    let file_name_start = offset + 30;
    let file_name_end = file_name_start + usize::from(u16_at(bytes, offset + 26)?);
    let data_start = file_name_end + usize::from(u16_at(bytes, offset + 28)?);

    if file_name_end > bytes.len() || data_start > bytes.len() {
        return Err(invalid_header());
    }

    if file_name_at(bytes, file_name_start, file_name_end) != entry.file_name {
        return Err(NAME_MISMATCH.to_owned());
    }

    if flags & FLAG_DATA_DESCRIPTOR != entry.flags & FLAG_DATA_DESCRIPTOR {
        return Err(FLAG_MISMATCH.to_owned());
    }

    let data_end = data_start as u64 + entry.compressed_size;
    let boundary = u64::try_from(boundary).unwrap_or(0);

    if data_end > boundary || data_end > bytes.len() as u64 {
        return Err(INCOMPLETE_CONTENT.to_owned());
    }

    entry.data_start = data_start;
    let data_end = data_end as usize;

    if flags & FLAG_DATA_DESCRIPTOR == 0 {
        let matches = local_crc32 == entry.crc32
            && local_compressed_size == entry.compressed_size
            && local_uncompressed_size == entry.uncompressed_size;
        return if matches { Ok(()) } else { Err(SIZE_MISMATCH.to_owned()) };
    }

    // With a data descriptor the local header may leave these fields at zero.
    if (local_crc32 != 0 && local_crc32 != entry.crc32)
        || (local_compressed_size != 0 && local_compressed_size != entry.compressed_size)
        || (local_uncompressed_size != 0 && local_uncompressed_size != entry.uncompressed_size)
    {
        return Err(SIZE_MISMATCH.to_owned());
    }

    let has_signature = (data_end + 4) as u64 <= boundary && u32_at(bytes, data_end)? == DATA_DESCRIPTOR;
    let descriptor_offset = data_end + if has_signature { 4 } else { 0 };
    let descriptor_end = descriptor_offset + 12;

    if descriptor_end as u64 > boundary || descriptor_end > bytes.len() {
        return Err(INCOMPLETE_DESCRIPTOR.to_owned());
    }

    let matches = u32_at(bytes, descriptor_offset)? == entry.crc32
        && size_at(bytes, descriptor_offset + 4)? == entry.compressed_size
        && size_at(bytes, descriptor_offset + 8)? == entry.uncompressed_size;

    if matches { Ok(()) } else { Err(DESCRIPTOR_MISMATCH.to_owned()) }
}

/// Reads the central directory and checks every local header against it.
fn read_central_directory(bytes: &[u8]) -> Result<Vec<ZipEntry>, String> {
    let invalid_directory = || INVALID_DIRECTORY.to_owned();
    let end_offset = find_end_of_central_directory(bytes).filter(|offset| !comment_hides_end_record(bytes, *offset)).ok_or_else(|| INVALID_ZIP.to_owned())?;
    let entry_count = match u16_at(bytes, end_offset + 10)? {
        0xffff => return Err(READ_ERROR.to_owned()),
        count => usize::from(count),
    };
    let directory_size = size_at(bytes, end_offset + 12)? as i64;
    let directory_offset = size_at(bytes, end_offset + 16)? as i64;

    // The archive starts at byte 0 and its directory ends where the end record
    // begins: data before or between them is data a reader may interpret differently.
    if directory_offset + directory_size != end_offset as i64 {
        return Err(invalid_directory());
    }

    let directory_start = directory_offset;
    let directory_end = end_offset;
    let mut entries = Vec::with_capacity(entry_count.min(1024));
    let mut offset = directory_start as usize;

    for _ in 0..entry_count {
        if offset + 46 > directory_end || u32_at(bytes, offset)? != CENTRAL_FILE_HEADER {
            return Err(invalid_directory());
        }

        let compressed_size = size_at(bytes, offset + 20)?;
        let uncompressed_size = size_at(bytes, offset + 24)?;
        let local_header_offset = size_at(bytes, offset + 42)? as i64;
        let file_name_start = offset + 46;
        let file_name_end = file_name_start + usize::from(u16_at(bytes, offset + 28)?);
        let next_offset = file_name_end + usize::from(u16_at(bytes, offset + 30)?) + usize::from(u16_at(bytes, offset + 32)?);

        if file_name_end > directory_end || next_offset > directory_end {
            return Err(invalid_directory());
        }

        entries.push(ZipEntry {
            file_name: file_name_at(bytes, file_name_start, file_name_end),
            flags: u16_at(bytes, offset + 8)?,
            method: u16_at(bytes, offset + 10)?,
            crc32: u32_at(bytes, offset + 16)?,
            compressed_size,
            uncompressed_size,
            local_header_offset,
            data_start: 0,
        });
        offset = next_offset;
    }

    let mut names = HashSet::new();
    if !entries.iter().all(|entry| names.insert(entry.file_name.as_str())) {
        return Err(DUPLICATE_ENTRY.to_owned());
    }

    // `rebuild_stored_zip` writes the lossily decoded name behind a 16-bit length.
    if entries.iter().any(|entry| entry.file_name.len() > usize::from(u16::MAX)) {
        return Err(invalid_directory());
    }

    let mut by_local_offset: Vec<usize> = (0..entries.len()).collect();
    by_local_offset.sort_by_key(|index| entries[*index].local_header_offset);

    for (position, index) in by_local_offset.iter().enumerate() {
        let boundary = by_local_offset.get(position + 1).map_or(directory_start, |next| entries[*next].local_header_offset);
        check_local_header(bytes, &mut entries[*index], boundary)?;
    }

    Ok(entries)
}

fn is_xml(entry: &ZipEntry) -> bool {
    entry.file_name.to_lowercase().ends_with(".xml")
}

fn is_xlsx_sheet_file(entry: &ZipEntry) -> bool {
    let name = entry.file_name.to_lowercase();
    name.starts_with("xl/worksheets/sheet") && name.ends_with(".xml")
}

fn check_declared_sizes(entries: &[ZipEntry]) -> Result<(), String> {
    let total = |select: fn(&ZipEntry) -> u64| entries.iter().map(select).sum::<u64>();
    let compressed = total(|entry| entry.compressed_size);
    let uncompressed = total(|entry| entry.uncompressed_size);
    let xml_uncompressed: u64 = entries.iter().filter(|entry| is_xml(entry)).map(|entry| entry.uncompressed_size).sum();

    if uncompressed > MAX_ZIP_UNCOMPRESSED_BYTES {
        return Err(EXPANDS_TOO_MUCH.to_owned());
    }

    if xml_uncompressed > MAX_XML_UNCOMPRESSED_BYTES {
        return Err(TOO_MUCH_XML.to_owned());
    }

    if uncompressed as f64 / compressed.max(1) as f64 > MAX_ZIP_COMPRESSION_RATIO {
        return Err(TOO_COMPRESSED.to_owned());
    }

    if entries.iter().filter(|entry| is_xlsx_sheet_file(entry)).count() > MAX_SHEETS {
        return Err(too_many_sheets());
    }

    Ok(())
}

/// Parses the archive structure and applies the declared-size limits.
pub fn check_zip_structure(bytes: &[u8]) -> Result<Vec<ZipEntry>, String> {
    let entries = read_central_directory(bytes)?;
    check_declared_sizes(&entries)?;
    Ok(entries)
}

/// Inflates one entry, failing unless it yields exactly its declared size.
pub fn inflate_entry(bytes: &[u8], entry: &ZipEntry) -> Result<Vec<u8>, String> {
    let data_end = entry.data_start + entry.compressed_size as usize;
    let data = bytes.get(entry.data_start..data_end).ok_or_else(|| INCOMPLETE_CONTENT.to_owned())?;

    match entry.method {
        METHOD_STORED if entry.compressed_size == entry.uncompressed_size => Ok(data.to_vec()),
        METHOD_STORED => Err(SIZE_MISMATCH.to_owned()),
        METHOD_DEFLATED => {
            let mut inflated = Vec::new();
            // One byte past the declared size is enough to prove the header lied.
            DeflateDecoder::new(data)
                .take(entry.uncompressed_size + 1)
                .read_to_end(&mut inflated)
                .map_err(|_| READ_ERROR.to_owned())?;

            if inflated.len() as u64 == entry.uncompressed_size { Ok(inflated) } else { Err(SIZE_MISMATCH.to_owned()) }
        }
        _ => Err(UNSUPPORTED_FORMAT.to_owned()),
    }
}

/// An entry's name and its content, inflated and proven to match its header.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InflatedEntry {
    pub file_name: String,
    pub content: Vec<u8>,
}

/// Inflates every entry once, proving that none expands past the size its
/// header declares.
pub fn inflate_entries(bytes: &[u8], entries: &[ZipEntry]) -> Result<Vec<InflatedEntry>, String> {
    entries
        .iter()
        .map(|entry| Ok(InflatedEntry { file_name: entry.file_name.clone(), content: inflate_entry(bytes, entry)? }))
        .collect()
}

/// A new archive holding `entries` uncompressed. A reader opening it sees exactly
/// the content that was validated, whatever the original container looked like.
pub fn rebuild_stored_zip(entries: &[InflatedEntry]) -> Vec<u8> {
    let mut archive = Vec::new();
    let mut directory = Vec::new();

    for entry in entries {
        let mut checksum = Crc::new();
        checksum.update(&entry.content);
        let (crc32, size) = (checksum.sum(), entry.content.len() as u32);
        let name_length = (entry.file_name.len() as u16).to_le_bytes();
        let local_offset = archive.len() as u32;

        archive.extend(LOCAL_FILE_HEADER.to_le_bytes());
        archive.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        archive.extend(crc32.to_le_bytes());
        archive.extend(size.to_le_bytes());
        archive.extend(size.to_le_bytes());
        archive.extend(name_length);
        archive.extend([0, 0]);
        archive.extend(entry.file_name.as_bytes());
        archive.extend(&entry.content);

        directory.extend(CENTRAL_FILE_HEADER.to_le_bytes());
        directory.extend([20, 0, 20, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        directory.extend(crc32.to_le_bytes());
        directory.extend(size.to_le_bytes());
        directory.extend(size.to_le_bytes());
        directory.extend(name_length);
        directory.extend([0; 12]);
        directory.extend(local_offset.to_le_bytes());
        directory.extend(entry.file_name.as_bytes());
    }

    let directory_offset = archive.len() as u32;
    archive.extend(&directory);
    archive.extend(END_OF_CENTRAL_DIRECTORY.to_le_bytes());
    archive.extend([0; 4]);
    archive.extend((entries.len() as u16).to_le_bytes());
    archive.extend((entries.len() as u16).to_le_bytes());
    archive.extend((directory.len() as u32).to_le_bytes());
    archive.extend(directory_offset.to_le_bytes());
    archive.extend([0, 0]);
    archive
}

#[cfg(test)]
pub mod test_support {
    //! Builds small ZIP archives by hand, so tests can lie in any header field.

    use std::io::Write;

    use flate2::{write::DeflateEncoder, Compression, Crc};

    use super::*;

    pub struct EntrySpec {
        pub name: &'static str,
        pub content: Vec<u8>,
        pub deflate: bool,
        pub use_data_descriptor: bool,
        /// Size written to the headers instead of the real one.
        pub declared_uncompressed_size: Option<u32>,
        pub local_name: Option<&'static str>,
        pub descriptor_uncompressed_size: Option<u32>,
        /// Extra field written after the name in the central directory only.
        pub central_extra: Vec<u8>,
    }

    impl EntrySpec {
        pub fn deflated(name: &'static str, content: &[u8]) -> Self {
            EntrySpec {
                name,
                content: content.to_vec(),
                deflate: true,
                use_data_descriptor: false,
                declared_uncompressed_size: None,
                local_name: None,
                descriptor_uncompressed_size: None,
                central_extra: Vec::new(),
            }
        }
    }

    fn deflate(content: &[u8]) -> Vec<u8> {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(content).expect("deflate writes to memory");
        encoder.finish().expect("deflate finishes in memory")
    }

    /// The Info-ZIP Unicode Path extra field, which a reader may use in place of
    /// the entry's raw name.
    pub fn unicode_path_extra(raw_name: &str, unicode_name: &str) -> Vec<u8> {
        let mut checksum = Crc::new();
        checksum.update(raw_name.as_bytes());
        let mut extra = 0x7075u16.to_le_bytes().to_vec();
        extra.extend(((5 + unicode_name.len()) as u16).to_le_bytes());
        extra.push(1);
        extra.extend(checksum.sum().to_le_bytes());
        extra.extend(unicode_name.as_bytes());
        extra
    }

    pub fn build_zip(specs: &[EntrySpec]) -> Vec<u8> {
        let mut archive = Vec::new();
        let mut directory = Vec::new();

        for spec in specs {
            let data = if spec.deflate { deflate(&spec.content) } else { spec.content.clone() };
            let method = if spec.deflate { METHOD_DEFLATED } else { METHOD_STORED };
            let flags = if spec.use_data_descriptor { FLAG_DATA_DESCRIPTOR } else { 0 };
            let uncompressed_size = spec.declared_uncompressed_size.unwrap_or(spec.content.len() as u32);
            let local_name = spec.local_name.unwrap_or(spec.name);
            let local_offset = archive.len() as u32;
            let header_sizes = if spec.use_data_descriptor { (0, 0) } else { (data.len() as u32, uncompressed_size) };
            let mut checksum = Crc::new();
            checksum.update(&spec.content);
            let crc32 = checksum.sum();
            let header_crc32 = if spec.use_data_descriptor { 0 } else { crc32 };

            archive.extend(LOCAL_FILE_HEADER.to_le_bytes());
            archive.extend(20u16.to_le_bytes());
            archive.extend(flags.to_le_bytes());
            archive.extend(method.to_le_bytes());
            archive.extend([0u8; 4]);
            archive.extend(header_crc32.to_le_bytes());
            archive.extend(header_sizes.0.to_le_bytes());
            archive.extend(header_sizes.1.to_le_bytes());
            archive.extend((local_name.len() as u16).to_le_bytes());
            archive.extend(0u16.to_le_bytes());
            archive.extend(local_name.as_bytes());
            archive.extend(&data);

            if spec.use_data_descriptor {
                archive.extend(DATA_DESCRIPTOR.to_le_bytes());
                archive.extend(crc32.to_le_bytes());
                archive.extend((data.len() as u32).to_le_bytes());
                archive.extend(spec.descriptor_uncompressed_size.unwrap_or(uncompressed_size).to_le_bytes());
            }

            directory.extend(CENTRAL_FILE_HEADER.to_le_bytes());
            directory.extend(20u16.to_le_bytes());
            directory.extend(20u16.to_le_bytes());
            directory.extend(flags.to_le_bytes());
            directory.extend(method.to_le_bytes());
            directory.extend([0u8; 4]);
            directory.extend(crc32.to_le_bytes());
            directory.extend((data.len() as u32).to_le_bytes());
            directory.extend(uncompressed_size.to_le_bytes());
            directory.extend((spec.name.len() as u16).to_le_bytes());
            directory.extend((spec.central_extra.len() as u16).to_le_bytes());
            directory.extend([0u8; 10]);
            directory.extend(local_offset.to_le_bytes());
            directory.extend(spec.name.as_bytes());
            directory.extend(&spec.central_extra);
        }

        let directory_offset = archive.len() as u32;
        archive.extend(&directory);
        archive.extend(END_OF_CENTRAL_DIRECTORY.to_le_bytes());
        archive.extend([0u8; 4]);
        archive.extend((specs.len() as u16).to_le_bytes());
        archive.extend((specs.len() as u16).to_le_bytes());
        archive.extend((directory.len() as u32).to_le_bytes());
        archive.extend(directory_offset.to_le_bytes());
        archive.extend(0u16.to_le_bytes());
        archive
    }
}

#[cfg(test)]
mod tests {
    use super::{test_support::*, *};

    fn sheet(content: &[u8]) -> EntrySpec {
        EntrySpec::deflated("xl/worksheets/sheet1.xml", content)
    }

    #[test]
    fn accepts_an_archive_whose_headers_agree() {
        let archive = build_zip(&[sheet(b"<worksheet/>"), EntrySpec { deflate: false, ..EntrySpec::deflated("mimetype", b"application") }]);

        let entries = check_zip_structure(&archive).expect("consistent archive");

        assert_eq!(entries.iter().map(|entry| entry.file_name.as_str()).collect::<Vec<_>>(), ["xl/worksheets/sheet1.xml", "mimetype"]);
        assert!(inflate_entries(&archive, &entries).is_ok());
    }

    #[test]
    fn accepts_sizes_carried_by_a_data_descriptor() {
        let archive = build_zip(&[EntrySpec { use_data_descriptor: true, ..sheet(b"<worksheet/>") }]);

        assert!(check_zip_structure(&archive).is_ok());
    }

    #[test]
    fn rejects_a_data_descriptor_that_disagrees_with_the_directory() {
        let archive = build_zip(&[EntrySpec { use_data_descriptor: true, descriptor_uncompressed_size: Some(999), ..sheet(b"<worksheet/>") }]);

        assert_eq!(check_zip_structure(&archive), Err(DESCRIPTOR_MISMATCH.to_owned()));
    }

    #[test]
    fn rejects_a_local_name_that_differs_from_the_directory_name() {
        let archive = build_zip(&[EntrySpec { local_name: Some("xl/worksheets/other.xml"), ..sheet(b"<worksheet/>") }]);

        assert_eq!(check_zip_structure(&archive), Err(NAME_MISMATCH.to_owned()));
    }

    #[test]
    fn rejects_a_local_header_whose_sizes_differ_from_the_directory() {
        let mut archive = build_zip(&[sheet(b"<worksheet/>")]);
        // Uncompressed size field of the first local header.
        archive[22] ^= 0x01;

        assert_eq!(check_zip_structure(&archive), Err(SIZE_MISMATCH.to_owned()));
    }

    #[test]
    fn rejects_zip64_placeholders() {
        let mut archive = build_zip(&[sheet(b"<worksheet/>")]);
        let end = archive.len() - END_OF_CENTRAL_DIRECTORY_SIZE;
        archive[end + 10..end + 12].copy_from_slice(&0xffffu16.to_le_bytes());

        assert_eq!(check_zip_structure(&archive), Err(READ_ERROR.to_owned()));
    }

    #[test]
    fn rejects_a_directory_that_runs_past_the_archive() {
        let mut archive = build_zip(&[sheet(b"<worksheet/>")]);
        let end = archive.len() - END_OF_CENTRAL_DIRECTORY_SIZE;
        archive[end + 12..end + 16].copy_from_slice(&0x00ff_ffffu32.to_le_bytes());

        assert_eq!(check_zip_structure(&archive), Err(INVALID_DIRECTORY.to_owned()));
    }

    #[test]
    fn rejects_content_declared_larger_than_the_expansion_limit() {
        let archive = build_zip(&[EntrySpec { declared_uncompressed_size: Some(25 * 1024 * 1024 + 1), deflate: false, ..EntrySpec::deflated("media/image.bin", b"x") }]);

        assert_eq!(check_zip_structure(&archive), Err(EXPANDS_TOO_MUCH.to_owned()));
    }

    #[test]
    fn rejects_xml_declared_larger_than_the_xml_limit() {
        let archive = build_zip(&[EntrySpec { declared_uncompressed_size: Some(20 * 1024 * 1024 + 1), deflate: false, ..sheet(b"x") }]);

        assert_eq!(check_zip_structure(&archive), Err(TOO_MUCH_XML.to_owned()));
    }

    #[test]
    fn rejects_a_compression_ratio_above_fifty_to_one() {
        let archive = build_zip(&[sheet(&vec![b'a'; 200_000])]);

        assert_eq!(check_zip_structure(&archive), Err(TOO_COMPRESSED.to_owned()));
    }

    #[test]
    fn rejects_a_compression_ratio_just_above_fifty_to_one() {
        let archive = build_zip(&[EntrySpec { declared_uncompressed_size: Some(501), deflate: false, ..sheet(&[b'a'; 10]) }]);

        assert_eq!(check_zip_structure(&archive), Err(TOO_COMPRESSED.to_owned()));
    }

    #[test]
    fn accepts_a_compression_ratio_of_exactly_fifty_to_one() {
        let archive = build_zip(&[EntrySpec { declared_uncompressed_size: Some(500), deflate: false, ..sheet(&[b'a'; 10]) }]);

        assert!(check_zip_structure(&archive).is_ok());
    }

    #[test]
    fn rejects_more_worksheet_files_than_the_sheet_limit() {
        let names: Vec<&'static str> = (0..=MAX_SHEETS).map(|index| &*format!("xl/worksheets/sheet{index}.xml").leak()).collect();
        let specs: Vec<EntrySpec> = names.iter().map(|name| EntrySpec { deflate: false, ..EntrySpec::deflated(name, b"<worksheet/>") }).collect();

        assert_eq!(check_zip_structure(&build_zip(&specs)), Err(too_many_sheets()));
    }

    #[test]
    fn rejects_an_entry_that_inflates_past_its_declared_size() {
        let archive = build_zip(&[EntrySpec { declared_uncompressed_size: Some(100), ..sheet(&vec![b'a'; 5_000]) }]);
        let entries = check_zip_structure(&archive).expect("declared sizes are within limits");

        assert_eq!(inflate_entries(&archive, &entries), Err(SIZE_MISMATCH.to_owned()));
    }

    #[test]
    fn rejects_an_entry_that_inflates_to_less_than_its_declared_size() {
        let archive = build_zip(&[EntrySpec { declared_uncompressed_size: Some(200), ..sheet(&[b'a'; 100]) }]);
        let entries = check_zip_structure(&archive).expect("declared sizes are within limits");

        assert_eq!(inflate_entries(&archive, &entries), Err(SIZE_MISMATCH.to_owned()));
    }

    #[test]
    fn rejects_compression_methods_other_than_stored_and_deflate() {
        let archive = build_zip(&[EntrySpec { deflate: false, ..sheet(b"<worksheet/>") }]);
        let entries = check_zip_structure(&archive).expect("consistent archive");
        let mut unsupported = entries[0].clone();
        unsupported.method = 14;

        assert_eq!(inflate_entry(&archive, &unsupported), Err(UNSUPPORTED_FORMAT.to_owned()));
    }

    /// Appends `comment` after the end record and declares its length.
    fn with_comment(mut archive: Vec<u8>, declared_length: u16, comment: &[u8]) -> Vec<u8> {
        let length_field = archive.len() - 2;
        archive[length_field..].copy_from_slice(&declared_length.to_le_bytes());
        archive.extend(comment);
        archive
    }

    #[test]
    fn rejects_an_end_record_that_declares_a_comment_the_file_does_not_hold() {
        let archive = with_comment(build_zip(&[sheet(b"<worksheet/>")]), 5, b"");

        assert_eq!(check_zip_structure(&archive), Err(INVALID_ZIP.to_owned()));
    }

    #[test]
    fn accepts_an_end_record_followed_by_exactly_its_comment() {
        let archive = with_comment(build_zip(&[sheet(b"<worksheet/>")]), 5, b"hello");

        assert!(check_zip_structure(&archive).is_ok());
    }

    #[test]
    fn rejects_a_second_end_record_hidden_in_the_comment() {
        let mut comment = END_OF_CENTRAL_DIRECTORY.to_le_bytes().to_vec();
        // Too short to be a record of its own, so it cannot be mistaken for the closing one.
        comment.extend([0u8; 6]);
        let archive = with_comment(build_zip(&[sheet(b"<worksheet/>")]), comment.len() as u16, &comment);

        assert_eq!(check_zip_structure(&archive), Err(INVALID_ZIP.to_owned()));
    }

    #[test]
    fn accepts_stored_content_that_happens_to_hold_the_end_record_signature() {
        let content = [b"before ".as_slice(), &END_OF_CENTRAL_DIRECTORY.to_le_bytes(), b" after"].concat();
        let archive = build_zip(&[EntrySpec { deflate: false, ..EntrySpec::deflated("mimetype", &content) }]);

        assert!(check_zip_structure(&archive).is_ok());
    }

    /// An archive holding one entry whose name is `length` bytes of 0xFF: invalid
    /// UTF-8, so each byte reads back as a three-byte replacement character.
    fn archive_with_invalid_name_of(length: usize) -> Vec<u8> {
        let placeholder: &'static str = Box::leak("a".repeat(length).into_boxed_str());
        let mut archive = build_zip(&[EntrySpec { deflate: false, ..EntrySpec::deflated(placeholder, b"x") }]);
        let name = placeholder.as_bytes();
        let mut start = 0;
        while let Some(found) = archive[start..].windows(length).position(|window| window == name) {
            archive[start + found..start + found + length].fill(0xff);
            start += found + length;
        }
        archive
    }

    #[test]
    fn accepts_a_name_whose_rebuilt_length_fits_the_header_field() {
        // 21 845 invalid bytes read as 65 535 bytes of replacement characters.
        assert!(check_zip_structure(&archive_with_invalid_name_of(21_845)).is_ok());
    }

    #[test]
    fn rejects_a_name_whose_rebuilt_length_would_wrap_the_header_field() {
        assert_eq!(check_zip_structure(&archive_with_invalid_name_of(21_846)), Err(INVALID_DIRECTORY.to_owned()));
    }

    #[test]
    fn rejects_an_archive_prefixed_by_other_data() {
        let mut archive = b"prefixed".to_vec();
        archive.extend(build_zip(&[sheet(b"<worksheet/>")]));

        assert_eq!(check_zip_structure(&archive), Err(INVALID_DIRECTORY.to_owned()));
    }

    #[test]
    fn rejects_two_entries_with_the_same_name() {
        let archive = build_zip(&[sheet(b"<worksheet/>"), sheet(b"<other/>")]);

        assert_eq!(check_zip_structure(&archive), Err(DUPLICATE_ENTRY.to_owned()));
    }

    #[test]
    fn a_rebuilt_archive_holds_the_inflated_entries_and_nothing_else() {
        let archive = build_zip(&[sheet(b"<worksheet/>"), EntrySpec { deflate: false, ..EntrySpec::deflated("mimetype", b"application") }]);
        let entries = check_zip_structure(&archive).expect("consistent archive");
        let inflated = inflate_entries(&archive, &entries).expect("entries inflate");

        let rebuilt = rebuild_stored_zip(&inflated);
        let rebuilt_entries = check_zip_structure(&rebuilt).expect("rebuilt archive is consistent");

        assert_eq!(inflate_entries(&rebuilt, &rebuilt_entries), Ok(inflated));
        assert!(rebuilt_entries.iter().all(|entry| entry.method == METHOD_STORED));
    }

    #[test]
    fn rejects_stream_data_that_is_not_deflate() {
        let mut archive = build_zip(&[sheet(b"<worksheet/>")]);
        let entries = check_zip_structure(&archive).expect("consistent archive");
        let data_start = entries[0].data_start;
        archive[data_start] = 0xff;
        archive[data_start + 1] = 0xff;

        assert!(inflate_entries(&archive, &entries).is_err());
    }
}
