//! Text normalization shared by the sheet heuristics and the sheet parsers.
//!
//! Each function reproduces a JavaScript helper of the Electron importer, so
//! character classes follow ECMAScript rules (`\s`, `\d`, `\w`, case-insensitive
//! matching), not Rust's Unicode defaults.

use std::sync::OnceLock;

use regex::Regex;
use unicode_normalization::UnicodeNormalization;

const NO_SHARE_MARKERS: [&str; 5] = [
    "NO DAR A LA CALLE",
    "NO PASAR DESPACHO MÉDICO",
    "NO DAR EL NÚMERO LARGO A LA CALLE",
    "NO PASAR LLAMADAS EXTERNAS",
    "NO HACEN CAMBIOS DE CITAS",
];
const CONFIDENTIAL_MARKERS: [&str; 2] = ["DESPACHO MÉDICO", "INTERNAL USE ONLY"];
const INDEX_MARKERS: [&str; 2] = ["INDICEAGENDA", "INDICEAGENDAHOSPITALARIA"];
const MAX_COMPACT_RANGE_SPAN: f64 = 20.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Privacy {
    pub confidential: bool,
    pub no_patient_sharing: bool,
}

/// ECMAScript `\s`.
pub fn is_js_whitespace(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{000B}' | '\u{000C}' | '\r' | ' ' | '\u{00A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{2028}' | '\u{2029}' | '\u{202F}' | '\u{205F}' | '\u{3000}' | '\u{FEFF}'
    )
}

/// Collapses every whitespace run to one space and trims both ends.
pub fn clean(value: &str) -> String {
    value.split(is_js_whitespace).filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ")
}

/// ECMAScript `String.prototype.trim`.
pub fn js_trim(value: &str) -> &str {
    value.trim_matches(is_js_whitespace)
}

fn collapse_js_whitespace(value: &str, replacement: &str) -> String {
    let mut collapsed = String::with_capacity(value.len());
    let mut in_whitespace = false;

    for c in value.chars() {
        if is_js_whitespace(c) {
            if !in_whitespace {
                collapsed.push_str(replacement);
            }
            in_whitespace = true;
        } else {
            collapsed.push(c);
            in_whitespace = false;
        }
    }

    collapsed
}

pub fn has_letters(value: &str) -> bool {
    value.chars().any(|c| c.is_ascii_alphabetic() || "ÁÉÍÓÚáéíóúÑñ".contains(c))
}

fn has_ascii_digit(value: &str) -> bool {
    value.chars().any(|c| c.is_ascii_digit())
}

pub fn ascii_digits(value: &str) -> String {
    value.chars().filter(char::is_ascii_digit).collect()
}

fn strip_diacritics_nfkd(value: &str) -> String {
    static DIACRITIC: OnceLock<Regex> = OnceLock::new();
    let decomposed: String = value.nfkd().collect();

    DIACRITIC
        .get_or_init(|| Regex::new(r"\p{Diacritic}").expect("diacritic regex is valid"))
        .replace_all(&decomposed, "")
        .into_owned()
}

/// Lowercase ASCII slug; falls back to `sheet` when nothing is left.
pub fn normalize_ascii(value: &str) -> String {
    let lowered = strip_diacritics_nfkd(value).to_lowercase();
    let mut slug = String::with_capacity(lowered.len());

    for c in lowered.chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }

    let slug = slug.trim_matches('-');
    if slug.is_empty() { "sheet".to_owned() } else { slug.to_owned() }
}

/// Uppercase, without diacritics or whitespace: the form headers are matched in.
pub fn normalize_marker(value: &str) -> String {
    strip_diacritics_nfkd(value).to_uppercase().chars().filter(|c| !is_js_whitespace(*c)).collect()
}

/// Identity key for a display name: two names that normalize alike are one contact.
pub fn normalize_display_name(value: &str) -> String {
    collapse_js_whitespace(&strip_diacritics_nfkd(js_trim(value)).to_lowercase(), " ")
}

/// Acronyms a department keeps in capitals whatever case they arrive in. In a
/// mixed-case department a token of four letters or fewer that is already all
/// capitals is kept as well; in a shouted one (no lowercase letter) only these stay.
const DEPARTMENT_ACRONYMS: [&str; 9] = ["UCI", "UMI", "HJC", "HJCI", "CCEE", "USM", "CAE", "HSRG", "HUGCDN"];
/// Spanish connectors a department writes in lowercase unless they start it.
const DEPARTMENT_CONNECTORS: [&str; 14] = ["de", "del", "la", "las", "el", "los", "al", "y", "e", "en", "a", "para", "con", "por"];
/// The connectors of one letter. None ends a department, and `A` and `E` are
/// also block letters (`Planta A`), so they are told apart by their position and case.
const SINGLE_LETTER_CONNECTORS: [&str; 3] = ["a", "e", "y"];
/// The nouns of a place a block letter follows (`Planta A`, `Torre B`).
const DEPARTMENT_PLACE_NOUNS: [&str; 14] = ["planta", "bloque", "edificio", "torre", "ala", "módulo", "modulo", "sala", "escalera", "zona", "fase", "pabellón", "pabellon", "sector"];
/// The articles that follow a preposition `a`.
const DEPARTMENT_ARTICLES: [&str; 4] = ["la", "las", "el", "los"];
/// A short all-capitals token is an acronym, not a shouted word.
const MAX_ACRONYM_LETTERS: usize = 4;

/// The one writing of a department: title case, with the acronyms in capitals
/// and the connectors in lowercase. Only letter case changes (and whitespace
/// collapses); accents and spelling are never touched, and the result is its
/// own canonical form. A one-letter conjunction ends nothing: last, it is a block
/// letter (`Planta A`). In the middle of a mixed-case name an uppercase `A` or `E`
/// is a block letter too (`Planta A Norte`); `Y` always joins. In a shouted name `E`
/// joins and `A` joins only before another connector (`A la Espera`), except after the
/// noun of a place (`Bloque E Sur`), where a letter stays a letter. A word of only
/// I, V and X is a roman numeral and stays in capitals.
///
/// A department with no lowercase letter is shouted: only the acronyms keep
/// their capitals. In a mixed-case one a short all-capitals token is a
/// deliberate acronym and is kept.
/// A text with no lowercase letter. The ordinal marks (5ª, 2º) are lowercase
/// letters that say nothing about the case of the words, so they do not count.
pub fn is_shouted(text: &str) -> bool {
    !text.chars().any(|c| c.is_lowercase() && !matches!(c, 'ª' | 'º'))
}

pub fn canonical_department(value: &str) -> String {
    let collapsed = collapse_js_whitespace(js_trim(value), " ");
    let is_shouted = is_shouted(&collapsed);
    // The text as words and the separators between them, so a word knows whether it is the first or the last.
    let mut pieces: Vec<(bool, String)> = Vec::new();
    for c in collapsed.chars() {
        let is_word_char = c.is_alphanumeric() || is_combining_mark(c);
        match pieces.last_mut() {
            Some((is_word, text)) if *is_word == is_word_char && is_word_char => text.push(c),
            _ => pieces.push((is_word_char, c.to_string())),
        }
    }
    let word_count = pieces.iter().filter(|(is_word, _)| *is_word).count();
    let mut word_index: usize = 0;
    pieces
        .iter()
        .map(|(is_word, text)| {
            if !is_word {
                return text.clone();
            }
            word_index += 1;
            let words: Vec<&str> = pieces.iter().filter(|(is_word, _)| *is_word).map(|(_, word)| word.as_str()).collect();
            // The number of a floor (`3`, `5ª`) does not hide the place noun before it.
            let previous_word = words[..word_index - 1].iter().rev().find(|word| !word.chars().all(|c| c.is_numeric() || matches!(c, 'ª' | 'º'))).copied();
            let next_word = words.get(word_index).copied();
            canonical_department_word(text, WordPosition { is_first: word_index == 1, is_last: word_index == word_count, previous_word, next_word }, is_shouted)
        })
        .collect()
}

#[derive(Clone, Copy)]
struct WordPosition<'a> {
    is_first: bool,
    is_last: bool,
    previous_word: Option<&'a str>,
    next_word: Option<&'a str>,
}

/// Whether a word of the department is a connector there. The one-letter ones
/// are also block letters, so their position and case decide.
fn is_department_connector(word: &str, lowered: &str, position: WordPosition, is_shouted: bool) -> bool {
    if !DEPARTMENT_CONNECTORS.contains(&lowered) {
        return false;
    }
    if !SINGLE_LETTER_CONNECTORS.contains(&lowered) {
        return true;
    }
    // A shouted preposition `A` before a word that is not an article (`ATENCIÓN A DOMICILIO`) stays a
    // capital: conservative and cosmetic, since it cannot be told from a block letter.
    match lowered {
        _ if position.is_last => false,
        "y" => true,
        "a" | "e" if is_shouted && position.previous_word.is_some_and(|previous| DEPARTMENT_PLACE_NOUNS.contains(&previous.to_lowercase().as_str())) => {
            lowered == "a" && position.next_word.is_some_and(|next| DEPARTMENT_ARTICLES.contains(&next.to_lowercase().as_str()))
        }
        "a" if is_shouted => position.next_word.is_some_and(|next| DEPARTMENT_CONNECTORS.contains(&next.to_lowercase().as_str())),
        _ => is_shouted || word == lowered,
    }
}

fn canonical_department_word(word: &str, position: WordPosition, is_shouted: bool) -> String {
    let lowered = word.to_lowercase();
    if !position.is_first && is_department_connector(word, &lowered, position, is_shouted) {
        return lowered;
    }
    if let Some(acronym) = DEPARTMENT_ACRONYMS.iter().find(|acronym| acronym.eq_ignore_ascii_case(word)) {
        return (*acronym).to_owned();
    }
    let is_upper = word == word.to_uppercase();
    let is_roman_numeral = word.chars().count() <= MAX_ACRONYM_LETTERS && word.chars().all(|c| matches!(c.to_ascii_uppercase(), 'I' | 'V' | 'X'));
    if is_roman_numeral && (is_shouted || is_upper) {
        return word.to_uppercase();
    }
    let letters = word.chars().filter(|c| c.is_alphabetic()).count();
    if letters > 0 && is_upper && !is_shouted && letters <= MAX_ACRONYM_LETTERS {
        return word.to_owned();
    }
    let mut chars = lowered.chars();
    let Some(first) = chars.next() else { return String::new() };
    // A letter whose capital does not lowercase back to it stays as written.
    let capital: String = first.to_uppercase().collect();
    let first = if capital.to_lowercase() == first.to_string() { capital } else { first.to_string() };
    format!("{first}{}", chars.as_str())
}

pub fn dedupe_keep_order(values: Vec<String>) -> Vec<String> {
    let mut unique: Vec<String> = Vec::with_capacity(values.len());

    for value in values {
        if !unique.contains(&value) {
            unique.push(value);
        }
    }

    unique
}

/// ECMAScript `Number.prototype.toString` for a non-negative integral double.
fn js_integer_to_string(value: f64) -> String {
    if value < 1e21 {
        return format!("{value}");
    }

    let scientific = format!("{value:e}");
    scientific.replacen('e', "e+", 1)
}

fn split_compact_range(part: &str) -> Option<(&str, &str)> {
    let (start, end) = part.split_once('-')?;
    let all_digits = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());

    (all_digits(start) && all_digits(end)).then_some((start, end))
}

/// Expands `928101-15` to `928101..=928115`; `None` unless it is a short range.
fn expand_compact_range(part: &str) -> Option<Vec<String>> {
    let (start_raw, end_suffix) = split_compact_range(part)?;

    if start_raw.len() <= end_suffix.len() {
        return None;
    }

    let prefix = &start_raw[..start_raw.len() - end_suffix.len()];
    let start: f64 = start_raw.parse().ok()?;
    let end: f64 = format!("{prefix}{end_suffix}").parse().ok()?;

    if !start.is_finite() || !end.is_finite() || end < start || end - start > MAX_COMPACT_RANGE_SPAN {
        return None;
    }

    let length = (end - start + 1.0) as usize;
    Some((0..length).map(|index| js_integer_to_string(start + index as f64)).collect())
}

/// Expands `02` after `928101` to `928102` by borrowing the missing prefix.
fn expand_compact_suffix(previous_digits: Option<&str>, current_part: &str) -> Option<String> {
    let previous = previous_digits?;
    let current = ascii_digits(current_part);

    if current.is_empty() || current.len() >= previous.len() {
        return None;
    }

    let candidate = format!("{}{current}", &previous[..previous.len() - current.len()]);
    candidate.bytes().all(|b| b.is_ascii_digit()).then_some(candidate)
}

/// Phone-like digit strings of a cell, in order and without repeats.
pub fn extract_numbers(text: &str, minimum_digits: usize) -> Vec<String> {
    let value = clean(text);
    let mut results: Vec<String> = Vec::new();
    let mut previous_digits: Option<String> = None;

    for part in value.split('/') {
        let part = clean(part);

        if part.is_empty() {
            continue;
        }

        if let Some(expanded) = expand_compact_range(&part) {
            previous_digits = expanded.last().cloned();
            results.extend(expanded);
            continue;
        }

        let digits = ascii_digits(&part);

        if digits.len() >= minimum_digits {
            previous_digits = Some(digits.clone());
            results.push(digits);
            continue;
        }

        if let Some(expanded) = expand_compact_suffix(previous_digits.as_deref(), &part) {
            previous_digits = Some(expanded.clone());
            results.push(expanded);
        }
    }

    dedupe_keep_order(results)
}

pub fn detect_privacy(notes: &str) -> Privacy {
    let upper = notes.to_uppercase();

    Privacy {
        confidential: CONFIDENTIAL_MARKERS.iter().any(|marker| upper.contains(marker)),
        no_patient_sharing: NO_SHARE_MARKERS.iter().any(|marker| upper.contains(marker)),
    }
}

/// True for the "Sí" of a Confidencial column, whatever its case or accent.
pub fn parse_si_no_flag(value: &str) -> bool {
    normalize_marker(value) == "SI"
}

pub fn looks_like_date_value(value: &str) -> bool {
    static DATE: OnceLock<Regex> = OnceLock::new();

    DATE.get_or_init(|| Regex::new(r"^[0-9]{1,4}[/.-][0-9]{1,2}[/.-][0-9]{1,4}$").expect("date regex is valid"))
        .is_match(&clean(value))
}

pub fn is_phone_length(number: &str) -> bool {
    (4..=9).contains(&number.len())
}

pub fn has_phone_like_number(value: &str) -> bool {
    !looks_like_date_value(value) && extract_numbers(value, 4).iter().any(|number| is_phone_length(number))
}

/// True for the "Índice agenda" navigation cells scattered through the sheets.
pub fn is_index_marker(value: &str) -> bool {
    INDEX_MARKERS.contains(&normalize_marker(value).as_str())
}

/// Cleaned, non-empty note fragments without the workbook's index markers.
pub fn clean_note_fragments<S: AsRef<str>>(values: &[S]) -> Vec<String> {
    values
        .iter()
        .map(|value| clean(value.as_ref()))
        .filter(|value| !value.is_empty() && !is_index_marker(value))
        .collect()
}

pub fn aliases_from_label(label: &str) -> String {
    let upper = label.to_uppercase();

    [("TAC", "scanner"), ("RX", "radiologia"), ("UMI", "uci"), ("SECRETAR", "secretaria")]
        .iter()
        .filter(|(marker, _)| upper.contains(marker))
        .map(|(_, alias)| *alias)
        .collect::<Vec<_>>()
        .join("|")
}

/// ECMAScript `Canonicalize` for a case-insensitive, non-Unicode regex.
fn js_canonicalize(c: char) -> char {
    let mut upper = c.to_uppercase();

    match (upper.next(), upper.next()) {
        (Some(single), None) if !(c as u32 >= 128 && (single as u32) < 128) => single,
        _ => c,
    }
}

fn js_case_insensitive_eq(left: char, right: char) -> bool {
    js_canonicalize(left) == js_canonicalize(right)
}

/// Matches `pattern` at the start of `value`; a `ú` in `pattern` stands for `[uú]`.
fn js_case_insensitive_prefix_len(value: &str, pattern: &str) -> Option<usize> {
    let mut consumed = 0;
    let mut chars = value.chars();

    for expected in pattern.chars() {
        let actual = chars.next()?;
        let matches = if expected == '\u{fa}' {
            js_case_insensitive_eq(actual, 'u') || js_case_insensitive_eq(actual, '\u{fa}')
        } else {
            js_case_insensitive_eq(actual, expected)
        };

        if !matches {
            return None;
        }

        consumed += actual.len_utf8();
    }

    Some(consumed)
}

fn js_case_insensitive_full_match(value: &str, pattern: &str) -> bool {
    js_case_insensitive_prefix_len(value, pattern) == Some(value.len())
}

fn is_spanish_uppercase_letter(c: char) -> bool {
    c.is_ascii_uppercase() || "ÁÉÍÓÚÑ".contains(c)
}

/// An all-uppercase heading such as `URGENCIAS` or `BANCO DE SANGRE (2)`.
fn is_uppercase_heading(value: &str) -> bool {
    let mut chars = value.chars();
    let Some(first) = chars.next() else { return false };
    let mut rest_len = 0;

    for c in chars {
        if !(is_spanish_uppercase_letter(c) || is_js_whitespace(c) || c.is_ascii_digit() || "-.()".contains(c)) {
            return false;
        }
        rest_len += 1;
    }

    is_spanish_uppercase_letter(first) && rest_len > 0
}

/// True for structural cells (headers, headings, markers) that name no contact.
pub fn is_excluded_label(label: &str) -> bool {
    let value = clean(label);

    if value.is_empty() || is_index_marker(&value) {
        return true;
    }

    let matches_noise_pattern = js_case_insensitive_full_match(&value, "servicio")
        || js_case_insensitive_prefix_len(&value, "n\u{fa}mero").is_some()
        || js_case_insensitive_full_match(&value, "centros de salud")
        || js_case_insensitive_full_match(&value, "sala")
        || js_case_insensitive_full_match(&value, "salas")
        || is_uppercase_heading(&value);
    // A long label that carries digits is a real entry, not a heading.
    let is_numbered_phrase = has_ascii_digit(&value) && value.split(' ').count() > 3;

    matches_noise_pattern && !is_numbered_phrase
}

pub fn is_meaningful_service_label(value: &str) -> bool {
    let normalized = clean(value);

    !normalized.is_empty()
        && has_letters(&normalized)
        && !is_excluded_label(&normalized)
        && !looks_like_date_value(&normalized)
        && !normalized.starts_with(|c: char| c.is_ascii_digit())
}

/// A combining accent, which belongs to the letter before it ("o" + U+0301).
fn is_combining_mark(c: char) -> bool {
    ('\u{0300}'..='\u{036F}').contains(&c)
}

/// Words a sheet name writes in capitals and a label keeps that way.
const LABEL_ACRONYMS: [&str; 2] = ["UMI", "CCEE"];

/// Title-cases a label, treating `_` and `-` as spaces: the first letter of each
/// word in capitals, the rest lowercase (accented letters included), except the
/// acronyms in `LABEL_ACRONYMS`.
pub fn prettify_label(value: &str) -> String {
    let spaced: String = value.chars().map(|c| if c == '_' || c == '-' { ' ' } else { c }).collect();
    let mut pretty = String::with_capacity(spaced.len());
    let mut word = String::new();
    let flush = |word: &mut String, pretty: &mut String| {
        if word.is_empty() {
            return;
        }
        if let Some(acronym) = LABEL_ACRONYMS.iter().find(|acronym| acronym.eq_ignore_ascii_case(word)) {
            pretty.push_str(acronym);
        } else {
            let lowered = word.to_lowercase();
            let mut letters = lowered.chars();
            if let Some(first) = letters.next() {
                // A letter whose capital does not lowercase back to it (the "ﬁ" ligature, the dotless "ı") stays as written.
                let capital: String = first.to_uppercase().collect();
                if capital.to_lowercase() == first.to_string() {
                    pretty.push_str(&capital);
                } else {
                    pretty.push(first);
                }
                pretty.push_str(letters.as_str());
            }
        }
        word.clear();
    };

    for c in spaced.chars() {
        if c.is_alphanumeric() || is_combining_mark(c) {
            word.push(c);
        } else {
            flush(&mut word, &mut pretty);
            pretty.push(c);
        }
    }
    flush(&mut word, &mut pretty);

    clean(&pretty)
}

pub fn infer_area_from_label(value: &str) -> Option<&'static str> {
    const AREAS: [(&str, &[&str]); 3] = [
        ("sanitaria-asistencial", &["urgencias", "hospitales-de-dia", "hospitalizacion", "planta", "umi", "quirofanos", "criticos", "uci"]),
        ("gestion-administracion", &["admision", "secretarias", "secretaria", "citas", "usuario", "almacenes", "telecomunicaciones"]),
        ("especialidades", &["rayos", "cc-ee", "consulta", "especialidades"]),
    ];
    let normalized = normalize_ascii(value);

    AREAS.iter().find(|(_, keywords)| keywords.iter().any(|keyword| normalized.contains(keyword))).map(|(area, _)| *area)
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};

    use super::*;
    use crate::spreadsheet_import::test_support::inputs_differing_from_electron;

    const NONE: Vec<String> = Vec::new();

    fn privacy_json(privacy: Privacy) -> Value {
        json!({ "confidential": privacy.confidential, "noPatientSharing": privacy.no_patient_sharing })
    }

    #[test]
    fn clean_matches_electron() {
        assert_eq!(inputs_differing_from_electron("clean", |input| json!(clean(input))), NONE);
    }

    #[test]
    fn has_letters_matches_electron() {
        assert_eq!(inputs_differing_from_electron("hasLetters", |input| json!(has_letters(input))), NONE);
    }

    #[test]
    fn normalize_ascii_matches_electron() {
        assert_eq!(inputs_differing_from_electron("normalizeAscii", |input| json!(normalize_ascii(input))), NONE);
    }

    #[test]
    fn normalize_marker_matches_electron() {
        assert_eq!(inputs_differing_from_electron("normalizeMarker", |input| json!(normalize_marker(input))), NONE);
    }

    #[test]
    fn normalize_display_name_matches_electron() {
        assert_eq!(inputs_differing_from_electron("normalizeDisplayNameForMerge", |input| json!(normalize_display_name(input))), NONE);
    }

    #[test]
    fn extract_numbers_matches_electron() {
        assert_eq!(inputs_differing_from_electron("extractNumbers", |input| json!(extract_numbers(input, 4))), NONE);
    }

    #[test]
    fn extract_numbers_with_three_digit_minimum_matches_electron() {
        assert_eq!(inputs_differing_from_electron("extractNumbersMinThree", |input| json!(extract_numbers(input, 3))), NONE);
    }

    #[test]
    fn detect_privacy_matches_electron() {
        assert_eq!(inputs_differing_from_electron("detectPrivacy", |input| privacy_json(detect_privacy(input))), NONE);
    }

    #[test]
    fn parse_si_no_flag_matches_electron() {
        assert_eq!(inputs_differing_from_electron("parseSiNoFlag", |input| json!(parse_si_no_flag(input))), NONE);
    }

    #[test]
    fn looks_like_date_value_matches_electron() {
        assert_eq!(inputs_differing_from_electron("looksLikeDateValue", |input| json!(looks_like_date_value(input))), NONE);
    }

    #[test]
    fn has_phone_like_number_matches_electron() {
        assert_eq!(inputs_differing_from_electron("hasPhoneLikeNumber", |input| json!(has_phone_like_number(input))), NONE);
    }

    #[test]
    fn aliases_from_label_matches_electron() {
        assert_eq!(inputs_differing_from_electron("aliasesFromLabel", |input| json!(aliases_from_label(input))), NONE);
    }

    #[test]
    fn is_excluded_label_matches_electron() {
        assert_eq!(inputs_differing_from_electron("isExcludedLabel", |input| json!(is_excluded_label(input))), NONE);
    }

    #[test]
    fn prettify_label_matches_electron_but_for_casing() {
        // Electron capitalised the letter after an accented one and lowercased the
        // acronyms; only the casing differs, so the words and separators must agree.
        let differing: Vec<String> = crate::spreadsheet_import::test_support::electron_helper_cases("prettifyLabel")
            .into_iter()
            .filter(|(input, expected)| prettify_label(input).to_lowercase() != expected.as_str().unwrap_or_default().to_lowercase())
            .map(|(input, _)| input)
            .collect();

        assert_eq!(differing, NONE);
    }

    #[test]
    fn canonical_department_writes_title_case_and_keeps_acronyms_and_connectors() {
        for (input, expected) in [
            ("QUIROFANOS", "Quirofanos"),
            ("QuiroFanos", "Quirofanos"),
            ("quirófanos", "Quirófanos"),
            ("PLANTAS HOSPITALIZACIÓN", "Plantas Hospitalización"),
            ("uci", "UCI"),
            ("Hjci", "HJCI"),
            ("UCI PEDIÁTRICA", "UCI Pediátrica"),
            ("Adm Citas Ccee Mañana", "Adm Citas CCEE Mañana"),
            ("HOSPITALES DE Día", "Hospitales de Día"),
            // A string with no lowercase letter is shouted: only the acronyms stay capitals.
            ("HOSPITALES DE DÍA", "Hospitales de Día"),
            ("DE LA PLANTA", "De la Planta"),
            ("UCI NEONATAL", "UCI Neonatal"),
            ("SALA", "Sala"),
            ("A LA ESPERA", "A la Espera"),
            ("ATENCIÓN AL USUARIO", "Atención al Usuario"),
            ("Atención Al Usuario", "Atención al Usuario"),
            // A one-letter conjunction never ends a name: at the end it is a block letter.
            ("Planta A", "Planta A"),
            ("PLANTA A", "Planta A"),
            ("Edificio A", "Edificio A"),
            ("Bloque E", "Bloque E"),
            ("BLOQUE E", "Bloque E"),
            ("Planta Y", "Planta Y"),
            ("S.A.", "S.A."),
            ("Planta a", "Planta A"),
            // In the middle of a mixed-case name an uppercase block letter stays; a lowercase conjunction stays lowercase.
            ("Planta A Norte", "Planta A Norte"),
            ("Edificio E Sur", "Edificio E Sur"),
            ("Bloque A y B", "Bloque A y B"),
            ("Anestesia y Reanimación", "Anestesia y Reanimación"),
            // In a shouted name Y and E join two words, and A does when a connector follows it.
            ("PLANTA A NORTE", "Planta A Norte"),
            ("SALA 5ª", "Sala 5ª"),
            ("ÁREA 2º", "Área 2º"),
            ("AREA 2º", "Area 2º"),
            ("HAB 5º", "Hab 5º"),
            ("PLANTA 5ª", "Planta 5ª"),
            // After a place noun a shouted A or E is a letter of the place, not a conjunction.
            ("BLOQUE E SUR", "Bloque E Sur"),
            ("PLANTA 3 E NORTE", "Planta 3 E Norte"),
            ("PLANTA 3 A NORTE", "Planta 3 A Norte"),
            ("PLANTA 5ª E NORTE", "Planta 5ª E Norte"),
            ("BLOQUE 2 A Y B", "Bloque 2 A y B"),
            // Conservative: a shouted preposition before a word that is not an article stays a capital.
            ("ATENCIÓN A DOMICILIO", "Atención A Domicilio"),
            ("BLOQUE A Y B", "Bloque A y B"),
            ("TORRE A Y TORRE B", "Torre A y Torre B"),
            ("PLANTA A DE HOSPITALIZACIÓN", "Planta A de Hospitalización"),
            ("ANESTESIA Y REANIMACIÓN", "Anestesia y Reanimación"),
            ("CIRUGÍA E INVESTIGACIÓN", "Cirugía e Investigación"),
            ("PLANTA A LA ESPERA", "Planta a la Espera"),
            ("Urgencias Y Admisión", "Urgencias y Admisión"),
            // Roman numerals stay capitals, shouted or not; other words made of I, V, X letters do not.
            ("UCI II", "UCI II"),
            ("UNIDAD II", "Unidad II"),
            ("PLANTA IV", "Planta IV"),
            ("Planta IV", "Planta IV"),
            ("UCI Ii", "UCI Ii"),
            ("VÍA XIX", "Vía XIX"),
            ("Mix Via", "Mix Via"),
            ("USM CANALEJAS", "USM Canalejas"),
            ("CAE GÁLDAR", "CAE Gáldar"),
            ("HSRG HUGCDN", "HSRG HUGCDN"),
            // In a mixed-case string a short all-caps token is a deliberate acronym.
            ("Sala ABC", "Sala ABC"),
            ("De La Planta", "De la Planta"),
            ("Atención Y Consulta Por Teléfono", "Atención y Consulta por Teléfono"),
            ("Supervisores-as", "Supervisores-As"),
            ("CCEE 5ª", "CCEE 5ª"),
        ] {
            assert_eq!(canonical_department(input), expected, "{input}");
        }
    }

    #[test]
    fn canonical_department_collapses_whitespace_and_leaves_empty_empty() {
        assert_eq!(canonical_department("  Plantas \t  Hospitalización "), "Plantas Hospitalización");
        assert_eq!(canonical_department(""), "");
        assert_eq!(canonical_department("   "), "");
    }

    #[test]
    fn canonical_department_is_idempotent_and_leaves_a_canonical_writing_byte_identical() {
        for input in ["QUIROFANOS", "HOSPITALES DE DÍA", "DE LA PLANTA", "UCI NEONATAL", "SALA", "A LA ESPERA", "Sala ABC", "Planta A", "PLANTA A", "Bloque E", "S.A.", "UNIDAD II", "PLANTA IV", "Planta a", "Planta A Norte", "PLANTA A NORTE", "SALA 5ª", "ÁREA 2º", "BLOQUE E SUR", "PLANTA 3 E NORTE", "PLANTA 3 A NORTE", "BLOQUE 2 A Y B", "ATENCIÓN A DOMICILIO", "BLOQUE A Y B", "TORRE A Y TORRE B", "PLANTA A DE HOSPITALIZACIÓN", "Edificio E Sur", "Bloque A y B", "ANESTESIA Y REANIMACIÓN", "CIRUGÍA E INVESTIGACIÓN", "PLANTA A LA ESPERA", "USM CANALEJAS", "Hospitales de Día", "De la Planta", "uci pediátrica", "CCEE 5ª", "Adm Citas CCEE Mañana", "Supervisores-as", "Ñandú ÁBC"] {
            let once = canonical_department(input);
            assert_eq!(canonical_department(&once), once, "{input}");
        }
        for canonical in ["Quirófanos", "Hospitales de Día", "UCI", "Direcciones y Subdirecciones"] {
            assert_eq!(canonical_department(canonical), canonical);
        }
    }

    #[test]
    fn canonical_department_only_changes_letter_case_and_spaces() {
        for input in ["QUIRÓFANOS Y  sala 5ª", "Urgencias Pediátricas", "ÁREA del Niño"] {
            let strip = |text: &str| text.to_lowercase().split_whitespace().collect::<String>();
            assert_eq!(strip(&canonical_department(input)), strip(input));
        }
    }

    #[test]
    fn prettify_label_capitalises_each_word_and_lowercases_accented_letters() {
        for (input, expected) in [
            ("QUIRÓFANOS", "Quirófanos"),
            ("atención_al_usuario", "Atención Al Usuario"),
            ("Adm_Citas_CCEE_Mañana", "Adm Citas CCEE Mañana"),
            ("rehabilitación", "Rehabilitación"),
            ("umi", "UMI"),
            ("CCEE_5ª", "CCEE 5ª"),
            ("Quiro\u{301}fanos", "Quiro\u{301}fanos"),
            ("QUIRO\u{301}FANOS", "Quiro\u{301}fanos"),
            ("Hospitales de Día", "Hospitales De Día"),
        ] {
            assert_eq!(prettify_label(input), expected, "{input}");
        }
    }

    #[test]
    fn infer_area_from_label_matches_electron() {
        assert_eq!(inputs_differing_from_electron("inferAreaFromLabel", |input| json!(infer_area_from_label(input))), NONE);
    }
}
