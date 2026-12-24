//! Replays the Electron spreadsheet fixtures through the Tauri parser.
//!
//! Each fixture has a golden file holding the output of the Electron parser,
//! which no longer exists. The goldens are frozen references; see
//! `scripts/tauri-spreadsheet-parity/README.md`.

use std::{fs, path::PathBuf};

use serde_json::{json, Value};

fn fixtures_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spreadsheet-parity")
}

fn is_workbook(path: &PathBuf) -> bool {
    path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| ["ods", "xls", "xlsx"].contains(&extension))
}

fn tauri_outcome(source_name: &str, bytes: &[u8]) -> Value {
    match super::normalize_workbook(source_name, bytes) {
        Ok(normalized) => json!({ "ok": normalized.to_json() }),
        Err(message) => json!({ "error": message }),
    }
}

/// The department Electron wrote for a sheet name: lowercase, with a capital
/// after every non-word character, so a letter after an accented one was
/// capitalised too ("QuiróFanos") and acronyms were lowered ("Umi").
fn electron_title_case(value: &str) -> String {
    let mut out = String::new();
    let mut previous_is_word = false;
    for c in value.to_lowercase().chars().map(|c| if c == '_' || c == '-' { ' ' } else { c }) {
        let is_word = c.is_ascii_alphanumeric() || c == '_';
        out.push(if is_word && !previous_is_word { c.to_ascii_uppercase() } else { c });
        previous_is_word = is_word;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the Tauri output equals the Electron golden, except that a sheet's
/// department may be the properly title-cased spelling of the golden's. A
/// department differs only when the golden is exactly what Electron would have
/// written for the Tauri value; every other difference still counts.
fn equals_golden(tauri: &Value, golden: &Value) -> bool {
    match (tauri, golden) {
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len()
                && a.iter().all(|(key, value)| match (key.as_str(), value, b.get(key)) {
                    ("department", Value::String(text), Some(Value::String(old))) => text == old || electron_title_case(text) == *old,
                    (_, value, Some(other)) => equals_golden(value, other),
                    (_, _, None) => false,
                })
        }
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(x, y)| equals_golden(x, y)),
        _ => tauri == golden,
    }
}

/// Names of the fixtures in `directory` whose output differs from the golden.
fn mismatched_fixtures(directory: &str) -> (usize, Vec<String>) {
    let mut workbooks: Vec<PathBuf> = fs::read_dir(fixtures_root().join(directory))
        .expect("fixture directory exists")
        .map(|entry| entry.expect("fixture entry is readable").path())
        .filter(is_workbook)
        .collect();
    workbooks.sort();

    let mismatched = workbooks
        .iter()
        .filter(|workbook| {
            let golden_path = format!("{}.golden.json", workbook.display());
            let golden: Value = serde_json::from_slice(&fs::read(golden_path).expect("golden file exists")).expect("golden file is JSON");
            let source_name = golden["sourceName"].as_str().expect("golden names its source file");

            !equals_golden(&tauri_outcome(source_name, &fs::read(workbook).expect("fixture is readable")), &golden["outcome"])
        })
        .map(|workbook| workbook.file_name().expect("fixture has a name").to_string_lossy().into_owned())
        .collect();

    (workbooks.len(), mismatched)
}

fn assert_directory_matches(directory: &str, expected_fixture_count: usize, known_divergences: &[&str]) {
    let (fixture_count, mismatched) = mismatched_fixtures(directory);

    assert_eq!(fixture_count, expected_fixture_count, "fixture count of {directory}");
    assert_eq!(mismatched, known_divergences, "fixtures of {directory} that differ from the Electron output");
}

#[test]
fn electron_test_workbooks_match_the_electron_output() {
    // `prefixed.xls` is an archive behind five bytes of junk. Electron read it
    // and refused it for its compression ratio; the Tauri importer refuses any
    // prefixed archive up front, since a reader may disagree on where it starts.
    // Both refuse; only the message differs.
    assert_directory_matches("electron", 103, &["6da611dc998d9028.xls"]);
}

#[test]
fn ods_and_xls_variants_match_the_electron_output() {
    assert_directory_matches("variants", 189, &[]);
}

#[test]
fn typed_cell_workbooks_match_the_electron_output() {
    // An XLS sheet declares its own range and SheetJS kept the blank columns
    // inside it; the XLS reader used here reports valued cells only and hides
    // the declared range, so a sheet that opens with a blank column would shift
    // left. It is refused instead (`an_xls_sheet_whose_first_used_column...`).
    assert_directory_matches("cells", 24, &["offset-range.xls"]);
}

#[test]
fn libreoffice_and_excel_style_workbooks_match_the_electron_output() {
    assert_directory_matches("handmade", 3, &[]);
}

const PREVIEW_EDITOR: &str = "Editor de prueba";
const PREVIEW_FIELDS: [&str; 17] = [
    "fileName",
    "totalRowCount",
    "validRowCount",
    "invalidRowCount",
    "warningCount",
    "recordCount",
    "typeCounts",
    "areaCounts",
    "rowIssues",
    "warnings",
    "previewRows",
    "detectedFormat",
    "detectionConfidence",
    "beepersSkippedRowCount",
    "socialHandleSkippedRowCount",
    "parsedBeepersCellCount",
    "incomingBeeperRecordCount",
];

/// Records and preview built from a workbook, without the audit stamps; the
/// refusal when the workbook is not imported.
fn tauri_preview(source_name: &str, bytes: &[u8]) -> Result<Value, String> {
    let parsed = super::parse_spreadsheet(bytes, source_name, PREVIEW_EDITOR)?;
    let records: Vec<Value> = parsed
        .records
        .into_iter()
        .map(|mut record| {
            record.as_object_mut().expect("record is an object").remove("audit");
            record
        })
        .collect();
    let preview: serde_json::Map<String, Value> = PREVIEW_FIELDS.iter().map(|field| ((*field).to_owned(), parsed.preview[*field].clone())).collect();

    Ok(json!({ "records": records, "preview": preview }))
}

/// Fixtures of `directory` whose records or preview differ from Electron's.
fn mismatched_previews(directory: &str) -> (usize, Vec<String>) {
    let mut goldens: Vec<PathBuf> = fs::read_dir(fixtures_root().join(directory))
        .expect("fixture directory exists")
        .map(|entry| entry.expect("fixture entry is readable").path())
        .filter(|path| path.to_string_lossy().ends_with(".preview.golden.json"))
        .collect();
    goldens.sort();

    let mismatched = goldens
        .iter()
        .map(|golden| golden.to_string_lossy().trim_end_matches(".preview.golden.json").to_owned())
        .filter(|workbook| {
            let expected: Value = serde_json::from_slice(&fs::read(format!("{workbook}.preview.golden.json")).expect("preview golden exists")).expect("preview golden is JSON");
            let golden: Value = serde_json::from_slice(&fs::read(format!("{workbook}.golden.json")).expect("golden file exists")).expect("golden file is JSON");
            let source_name = golden["sourceName"].as_str().expect("golden names its source file");

            !tauri_preview(source_name, &fs::read(workbook).expect("fixture is readable")).is_ok_and(|actual| equals_golden(&actual, &expected))
        })
        .map(|workbook| PathBuf::from(workbook).file_name().expect("fixture has a name").to_string_lossy().into_owned())
        .collect();

    (goldens.len(), mismatched)
}

#[test]
fn records_and_preview_of_typed_cell_workbooks_match_electron() {
    assert_eq!(mismatched_previews("cells"), (24, vec!["offset-range.xls".to_owned()]));
}

#[test]
fn records_and_preview_of_libreoffice_and_excel_style_workbooks_match_electron() {
    assert_eq!(mismatched_previews("handmade"), (3, Vec::new()));
}
