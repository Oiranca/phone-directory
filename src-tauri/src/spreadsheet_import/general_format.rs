//! Text of a numeric cell under the spreadsheet "General" number format.
//!
//! The Electron importer read every numeric cell through SheetJS's General
//! formatter, so a twelve-digit number arrives as `1.23457E+11`, not as its
//! digits. This is a port of that formatter (`SSF_general_num`), built on exact
//! ports of `Number.prototype.toFixed`, `toPrecision` and `toExponential`.

use std::sync::OnceLock;

use regex::Regex;

/// Digits kept when asking for the exact decimal expansion of a double.
/// No finite double has more fractional digits than this.
const EXACT_FRACTION_DIGITS: usize = 1100;

/// Significant decimal digits of a positive double, with its decimal exponent:
/// the value is `d.ddd… × 10^exponent`.
struct Decimal {
    digits: Vec<u8>,
    exponent: i32,
}

impl Decimal {
    fn of(magnitude: f64) -> Self {
        let exact = format!("{magnitude:.EXACT_FRACTION_DIGITS$}");
        let (integer, fraction) = exact.split_once('.').expect("fixed formatting has a fraction");
        let all: Vec<u8> = integer.bytes().chain(fraction.bytes()).map(|b| b - b'0').collect();
        let first_significant = all.iter().position(|digit| *digit != 0).unwrap_or(all.len());
        let last_significant = all.iter().rposition(|digit| *digit != 0).map_or(first_significant, |index| index + 1);

        Decimal {
            digits: all[first_significant..last_significant].to_vec(),
            exponent: integer.len() as i32 - 1 - first_significant as i32,
        }
    }

    /// Rounds half up to `count` significant digits; `count` may be zero or negative.
    fn round_to(mut self, count: i32) -> Self {
        if count < 0 {
            self.digits.clear();
            return self;
        }

        let count = count as usize;
        let round_up = self.digits.get(count).is_some_and(|digit| *digit >= 5);
        self.digits.truncate(count);

        if round_up {
            let mut index = self.digits.len();
            loop {
                if index == 0 {
                    self.digits.insert(0, 1);
                    self.exponent += 1;
                    break;
                }
                index -= 1;
                if self.digits[index] == 9 {
                    self.digits[index] = 0;
                } else {
                    self.digits[index] += 1;
                    break;
                }
            }
        }

        self
    }

    /// Digit at decimal position `position`, where 0 is the units digit.
    fn digit_at(&self, position: i32) -> char {
        let index = self.exponent - position;
        let digit = if index < 0 { 0 } else { self.digits.get(index as usize).copied().unwrap_or(0) };
        (b'0' + digit) as char
    }
}

fn sign_of(value: f64) -> &'static str {
    if value < 0.0 { "-" } else { "" }
}

/// `Number.prototype.toString` for a magnitude of 1e21 or more.
fn to_js_string_large(value: f64) -> String {
    format!("{value:e}").replacen('e', "e+", 1)
}

fn to_fixed(value: f64, fraction_digits: i32) -> String {
    if value.abs() >= 1e21 {
        return to_js_string_large(value);
    }

    let decimal = Decimal::of(value.abs());
    let decimal = if decimal.digits.is_empty() { decimal } else { let keep = decimal.exponent + 1 + fraction_digits; decimal.round_to(keep) };
    let mut text = String::from(sign_of(value));

    for position in (0..=decimal.exponent.max(0)).rev() {
        text.push(decimal.digit_at(position));
    }

    if fraction_digits > 0 {
        text.push('.');
        for position in 1..=fraction_digits {
            text.push(decimal.digit_at(-position));
        }
    }

    text
}

fn exponential_notation(sign: &str, decimal: &Decimal, significant_digits: i32) -> String {
    let mut text = String::from(sign);
    text.push(decimal.digit_at(decimal.exponent));

    if significant_digits > 1 {
        text.push('.');
        for offset in 1..significant_digits {
            text.push(decimal.digit_at(decimal.exponent - offset));
        }
    }

    text.push('e');
    text.push(if decimal.exponent < 0 { '-' } else { '+' });
    text.push_str(&decimal.exponent.abs().to_string());
    text
}

fn to_exponential(value: f64, fraction_digits: i32) -> String {
    let decimal = Decimal::of(value.abs()).round_to(fraction_digits + 1);
    exponential_notation(sign_of(value), &decimal, fraction_digits + 1)
}

fn to_precision(value: f64, precision: i32) -> String {
    let decimal = Decimal::of(value.abs()).round_to(precision);
    let exponent = decimal.exponent;

    if exponent < -6 || exponent >= precision {
        return exponential_notation(sign_of(value), &decimal, precision);
    }

    let mut text = String::from(sign_of(value));

    for position in (0..=exponent.max(0)).rev() {
        text.push(decimal.digit_at(position));
    }

    let fraction_digits = precision - 1 - exponent;
    if fraction_digits > 0 {
        text.push('.');
        for position in 1..=fraction_digits {
            text.push(decimal.digit_at(-position));
        }
    }

    text
}

fn strip_decimal(text: &str) -> String {
    static TRAILING_ZEROS: OnceLock<Regex> = OnceLock::new();

    if !text.contains('.') {
        return text.to_owned();
    }

    TRAILING_ZEROS
        .get_or_init(|| Regex::new(r"(?:\.0*|(\.[0-9]*[1-9])0+)$").expect("trailing zero regex is valid"))
        .replace(text, "${1}")
        .into_owned()
}

/// Trims the mantissa and pads the exponent to two digits.
fn normalize_exponent(text: &str) -> String {
    static MANTISSA_ZEROS: OnceLock<Regex> = OnceLock::new();
    static SHORT_EXPONENT: OnceLock<Regex> = OnceLock::new();

    if !text.contains('E') {
        return text.to_owned();
    }

    let trimmed = MANTISSA_ZEROS
        .get_or_init(|| Regex::new(r"(?:\.0*|(\.[0-9]*[1-9])0+)[Ee]").expect("mantissa regex is valid"))
        .replace(text, "${1}E");

    SHORT_EXPONENT
        .get_or_init(|| Regex::new(r"(E[+-])([0-9])$").expect("exponent regex is valid"))
        .replace(&trimmed, "${1}0${2}")
        .into_owned()
}

fn max_width(value: f64) -> usize {
    if value < 0.0 { 12 } else { 11 }
}

fn small_exponent(value: f64) -> String {
    let fixed = strip_decimal(&to_fixed(value, 12));
    if fixed.len() <= max_width(value) {
        return fixed;
    }

    let precise = to_precision(value, 10);
    if precise.len() <= max_width(value) {
        return precise;
    }

    to_exponential(value, 5)
}

fn large_exponent(value: f64) -> String {
    let fixed = strip_decimal(&to_fixed(value, 11));

    if fixed.len() > max_width(value) || fixed == "0" || fixed == "-0" {
        to_precision(value, 6)
    } else {
        fixed
    }
}

fn general_fraction(value: f64) -> String {
    let magnitude = (value.abs().ln() * std::f64::consts::LOG10_E).floor() as i32;
    let text = if (-4..=-1).contains(&magnitude) {
        to_precision(value, 10 + magnitude)
    } else if magnitude.abs() <= 9 {
        small_exponent(value)
    } else if magnitude == 10 {
        to_fixed(value, 10).chars().take(12).collect()
    } else {
        large_exponent(value)
    };

    strip_decimal(&normalize_exponent(&text.to_uppercase()))
}

fn is_int32(value: f64) -> bool {
    value.fract() == 0.0 && (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&value)
}

/// Text a numeric cell holding `value` shows under the General format.
pub fn general_format(value: f64) -> String {
    if !value.is_finite() {
        return if value.is_nan() { "#NUM!".to_owned() } else { "#DIV/0!".to_owned() };
    }

    if is_int32(value) {
        return format!("{}", value as i32);
    }

    general_fraction(value)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::spreadsheet_import::test_support::inputs_differing_from_electron;

    const NONE: Vec<String> = Vec::new();

    #[test]
    fn general_format_matches_electron() {
        assert_eq!(inputs_differing_from_electron("generalFormat", |input| json!(general_format(input.parse().expect("golden input is a number")))), NONE);
    }
}
