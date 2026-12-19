//! Replays the Electron spreadsheet fixtures through the Tauri parser.
//!
//! The crate is a binary, so the module is compiled into this test by path.
//! Each fixture has a golden file holding the Electron parser's output;
//! `scripts/tauri-spreadsheet-parity` checks the same goldens from that side.

#![allow(dead_code)]

#[path = "../src/spreadsheet_import/mod.rs"]
mod spreadsheet_import;

use std::{fs, path::PathBuf};

use serde_json::{json, Value};

fn fixtures_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/spreadsheet-parity")
}

fn is_workbook(path: &PathBuf) -> bool {
    path.extension().and_then(|extension| extension.to_str()).is_some_and(|extension| ["ods", "xls", "xlsx"].contains(&extension))
}

fn tauri_outcome(source_name: &str, bytes: &[u8]) -> Value {
    match spreadsheet_import::normalize_workbook(source_name, bytes) {
        Ok(normalized) => json!({ "ok": normalized.to_json() }),
        Err(message) => json!({ "error": message }),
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

            tauri_outcome(source_name, &fs::read(workbook).expect("fixture is readable")) != golden["outcome"]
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
    assert_directory_matches("electron", 103, &[]);
}

#[test]
fn ods_and_xls_variants_match_the_electron_output() {
    assert_directory_matches("variants", 189, &[]);
}

#[test]
fn typed_cell_workbooks_match_the_electron_output() {
    // An XLS sheet declares its own range and SheetJS kept the blank columns
    // inside it; the XLS reader used here reports valued cells only, so a
    // sheet that opens with a blank column starts one column later.
    assert_directory_matches("cells", 24, &["offset-range.xls"]);
}

#[test]
fn libreoffice_and_excel_style_workbooks_match_the_electron_output() {
    assert_directory_matches("handmade", 3, &[]);
}
