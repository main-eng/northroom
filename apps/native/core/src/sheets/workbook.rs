//! Reads a workbook file for display. An OpenDocument spreadsheet (`.ods`) is read in
//! `opendocument.rs`. An Excel workbook (`.xlsx`, `.xlsm`) is read here: a zip of XML parts
//! (`package`) located through their relationship files. Each visible worksheet becomes a sheet
//! of formatted cell text with the file's bold, alignment and column widths, and the charts it
//! places over its cells (`chart`), the sheet reaching as far as they do. Formulas show their
//! saved result and are never calculated; fills, colours, images, merged cells and conditional
//! formatting are ignored.
//!
//! Number formatting follows JavaScript's rules (number-to-string, `Number(text)`, tie rounding)
//! because `tests/files/workbook_parity.rs` pins recorded output formatted that way. Strings are
//! Rust's, so a format code or `_xHHHH_` escape that splits a character outside the Basic
//! Multilingual Plane, which JavaScript would keep as a lone surrogate, is not reproduced.

use crate::package::{
    find_relationship, js_trim, read_part, read_relationships, require_part, PackageError,
    XmlElement, ZipArchive,
};
use crate::sheets::chart::{self, drawing::Placed};
use crate::sheets::formula::Area;
use crate::sheets::spreadsheet::{self, Alignment, Cell, Sheet, Workbook};
use std::collections::HashMap;
use std::ops::RangeInclusive;

/// The file cannot be shown: not a zip, damaged, or missing a part. The view only says the
/// workbook could not be read; the message is for logs and tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkbookError(pub String);

impl std::fmt::Display for WorkbookError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

pub(crate) type Result<T> = std::result::Result<T, WorkbookError>;

pub(crate) fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(WorkbookError(message.into()))
}

impl From<PackageError> for WorkbookError {
    fn from(error: PackageError) -> Self {
        WorkbookError(error.0)
    }
}

/// The largest workbook shown as a table; larger ones open in their own application.
pub const FILE_MAX_BYTES: u64 = 16 * 1024 * 1024;

/// A file name's extension in lower case, if it has one.
pub(crate) fn extension_of(path: &std::path::Path) -> Option<String> {
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase)
}

/// Whether a file name has a workbook extension: Excel's or OpenDocument's, or a contacts or
/// calendar file's, which show as tables too.
pub fn is_workbook_name(name: &str) -> bool {
    let extension = extension_of(std::path::Path::new(name)).unwrap_or_default();
    matches!(extension.as_str(), "xlsx" | "xlsm" | "xls" | "ods")
        || crate::sheets::directory::is_directory_name(&extension)
        || crate::sheets::archive::is_archive_name(&extension)
}

// --- What JavaScript does with numbers and strings -------------------------------------------

/// Hex, octal and binary literal prefixes that `Number(text)` accepts.
const RADIX_PREFIXES: [(&str, u32); 6] = [
    ("0x", 16),
    ("0X", 16),
    ("0o", 8),
    ("0O", 8),
    ("0b", 2),
    ("0B", 2),
];

/// `Number(text)`: a decimal, `Infinity`, or a hexadecimal, octal or binary literal, with white
/// space around it; empty text is 0; anything else is NaN.
pub fn js_number(text: &str) -> f64 {
    let text = js_trim(text);
    if text.is_empty() {
        return 0.0;
    }
    if let Some(value) = read_radix_literal(text) {
        return value;
    }
    let unsigned = text.strip_prefix(['+', '-']).unwrap_or(text);
    if unsigned == "Infinity" {
        return if text.starts_with('-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    // Rust also parses `inf` and `nan`; JavaScript accepts only digits, a point and an
    // exponent.
    if !unsigned
        .bytes()
        .all(|byte| byte.is_ascii_digit() || matches!(byte, b'.' | b'e' | b'E' | b'+' | b'-'))
    {
        return f64::NAN;
    }
    text.parse::<f64>().unwrap_or(f64::NAN)
}

/// The value of a hex, octal or binary literal (NaN for invalid digits); `None` when the text
/// is not one.
fn read_radix_literal(text: &str) -> Option<f64> {
    let (digits, radix) = RADIX_PREFIXES
        .iter()
        .find_map(|&(prefix, radix)| Some((text.strip_prefix(prefix)?, radix)))?;
    if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(radix)) {
        return Some(f64::NAN);
    }
    Some(match u128::from_str_radix(digits, radix) {
        Ok(value) => value as f64,
        Err(_) => digits.chars().fold(0.0, |total, digit| {
            total * radix as f64 + digit.to_digit(radix).unwrap_or(0) as f64
        }),
    })
}

/// `Math.round`: halves go up.
fn js_round(value: f64) -> f64 {
    let floor = value.floor();
    if value - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// The digits (no leading zero) of a number written with an exponent, and the power of ten of
/// the first.
fn digits_and_power(text: &str) -> (Vec<u8>, i32) {
    let (mantissa, exponent) = text.split_once('e').expect("an exponent");
    let digits = mantissa.bytes().filter(u8::is_ascii_digit).collect();
    (digits, exponent.parse().expect("a whole exponent"))
}

/// Whether `magnitude` may be half way between two decimals of `places` places: only a double of
/// at most `places + 1` binary places can be, and as many decimals are then all it has.
///
/// Rust rounds a double's exact value as JavaScript does but for one half way, which JavaScript
/// rounds up. To write out every digit to find that case costs a thousand times more, and a
/// workbook has a number to write in most of its cells.
fn may_be_half_way(magnitude: f64, places: usize) -> bool {
    (magnitude * 2f64.powi(places as i32 + 1)).fract() == 0.0
}

/// The first `count` digits of a positive finite double, rounded half up as `toPrecision` and
/// `toExponential` do, and the power of ten of the first.
fn first_digits(magnitude: f64, count: usize) -> (Vec<u8>, i32) {
    // The power may be one too many: the shortest digits of 9.999…e22 are those of 1e23. One more
    // place covers it.
    let power = digits_and_power(&format!("{magnitude:e}")).1;
    let places = usize::try_from(count as i32 - power).unwrap_or(0);
    if !may_be_half_way(magnitude, places) {
        return digits_and_power(&format!("{magnitude:.*e}", count - 1));
    }
    let all = usize::try_from(power).map_or(count, |power| count.max(power)) + 1;
    let (digits, exponent) = digits_and_power(&format!("{magnitude:.all$e}"));
    round_digits(&digits, exponent, count)
}

/// Adds one to the last decimal digit, carrying left. True when the carry overflows the first
/// digit, leaving all `0`s that need a leading `1`.
fn add_one_to_last_digit(digits: &mut [u8]) -> bool {
    for digit in digits.iter_mut().rev() {
        if *digit != b'9' {
            *digit += 1;
            return false;
        }
        *digit = b'0';
    }
    true
}

/// Rounds `digits` to `count`, half up as `toPrecision` and `toExponential` do, adjusting the
/// exponent on carry.
fn round_digits(digits: &[u8], exponent: i32, count: usize) -> (Vec<u8>, i32) {
    let mut kept: Vec<u8> = digits
        .iter()
        .copied()
        .chain(std::iter::repeat(b'0'))
        .take(count)
        .collect();
    let rounds_up = digits.get(count).is_some_and(|&digit| digit >= b'5');
    if rounds_up && add_one_to_last_digit(&mut kept) {
        kept.insert(0, b'1');
        kept.truncate(count);
        return (kept, exponent + 1);
    }
    (kept, exponent)
}

/// An exponent as JavaScript writes it after `e`, always signed.
fn exponent_text(exponent: i32) -> String {
    if exponent < 0 {
        format!("-{}", -exponent)
    } else {
        format!("+{exponent}")
    }
}

/// The shortest round-tripping digits of a finite non-zero magnitude, laid out as
/// `String(value)` does.
fn lay_out_shortest(magnitude: f64) -> String {
    let shortest = format!("{magnitude:e}");
    let (mantissa, exponent) = shortest.split_once('e').expect("an exponent");
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let k = digits.len() as i32;
    let n = exponent.parse::<i32>().expect("a whole exponent") + 1;
    if k <= n && n <= 21 {
        return format!("{digits}{}", "0".repeat((n - k) as usize));
    }
    if 0 < n && n <= 21 {
        return format!("{}.{}", &digits[..n as usize], &digits[n as usize..]);
    }
    if -6 < n && n <= 0 {
        return format!("0.{}{digits}", "0".repeat((-n) as usize));
    }
    let power = exponent_text(n - 1);
    if k == 1 {
        format!("{digits}e{power}")
    } else {
        format!("{}.{}e{power}", &digits[..1], &digits[1..])
    }
}

/// `String(value)`: shortest round-tripping digits in JavaScript's layout.
pub fn js_to_string(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    if value == 0.0 {
        return "0".into();
    }
    let sign = if value < 0.0 { "-" } else { "" };
    format!("{sign}{}", lay_out_shortest(value.abs()))
}

/// JavaScript's `RangeError` for more than 100 digits, which aborts the read.
fn check_digit_count(count: usize) -> Result<()> {
    if count > 100 {
        return fail("toFixed() digits argument must be between 0 and 100");
    }
    Ok(())
}

/// `value.toFixed(digits)`: the decimal nearest the double, ties to the larger magnitude.
fn js_to_fixed(value: f64, digits: usize) -> Result<String> {
    check_digit_count(digits)?;
    if !value.is_finite() || value.abs() >= 1e21 {
        return Ok(js_to_string(value));
    }
    let sign = if value < 0.0 { "-" } else { "" };
    let magnitude = value.abs();
    if !may_be_half_way(magnitude, digits) {
        return Ok(format!("{sign}{magnitude:.digits$}"));
    }
    let exact = format!("{magnitude:.*}", digits + 1);
    let mut kept: Vec<u8> = exact.bytes().filter(u8::is_ascii_digit).collect();
    if kept.pop() >= Some(b'5') && add_one_to_last_digit(&mut kept) {
        kept.insert(0, b'1');
    }
    let kept = String::from_utf8(kept).expect("digits");
    let (whole, fraction) = kept.split_at(kept.len() - digits);
    let point = if digits > 0 { "." } else { "" };
    Ok(format!("{sign}{whole}{point}{fraction}"))
}

/// `value.toExponential(digits)` for a non-negative value.
fn js_to_exponential(value: f64, digits: usize) -> Result<String> {
    if !value.is_finite() {
        return Ok(js_to_string(value));
    }
    check_digit_count(digits)?;
    let (kept, exponent) = if value == 0.0 {
        (vec![b'0'; digits + 1], 0)
    } else {
        first_digits(value, digits + 1)
    };
    let kept = String::from_utf8(kept).expect("digits");
    let power = exponent_text(exponent);
    Ok(if digits == 0 {
        format!("{kept}e{power}")
    } else {
        format!("{}.{}e{power}", &kept[..1], &kept[1..])
    })
}

/// `Number(value.toPrecision(10))`: the double nearest the value rounded to ten digits.
fn round_to_ten_digits(value: f64) -> f64 {
    if value == 0.0 || !value.is_finite() {
        return value;
    }
    let (kept, exponent) = first_digits(value.abs(), 10);
    let rounded: f64 = format!(
        "{}e{}",
        String::from_utf8(kept).expect("digits"),
        exponent - 9
    )
    .parse()
    .expect("a number");
    if value < 0.0 {
        -rounded
    } else {
        rounded
    }
}

/// Decodes Excel's `_xHHHH_` escapes for characters XML cannot carry, joining split surrogate
/// pairs.
pub(super) fn decode_escaped_characters(text: &str) -> String {
    if !text.contains("_x") {
        return text.to_owned();
    }
    let bytes = text.as_bytes();
    let mut units: Vec<u16> = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        if bytes[at..].starts_with(b"_x")
            && bytes.len() >= at + 7
            && bytes[at + 2..at + 6].iter().all(u8::is_ascii_hexdigit)
            && bytes[at + 6] == b'_'
        {
            units.push(u16::from_str_radix(&text[at + 2..at + 6], 16).expect("hex digits"));
            at += 7;
            continue;
        }
        let character = text[at..].chars().next().expect("a character");
        let mut buffer = [0u16; 2];
        units.extend_from_slice(character.encode_utf16(&mut buffer));
        at += character.len_utf8();
    }
    String::from_utf16_lossy(&units)
}

// --- Number formats ----------------------------------------------------------------------

const GENERAL: &str = "General";

/// Excel's built-in format codes by id; custom codes start at 164.
pub(crate) fn built_in_format(id: f64) -> Option<&'static str> {
    if id.fract() != 0.0 || !(0.0..=49.0).contains(&id) {
        return None;
    }
    Some(match id as u32 {
        0 => GENERAL,
        1 => "0",
        2 => "0.00",
        3 => "#,##0",
        4 => "#,##0.00",
        9 => "0%",
        10 => "0.00%",
        11 => "0.00E+00",
        12 => "# ?/?",
        13 => "# ??/??",
        14 => "m/d/yyyy",
        15 => "d-mmm-yy",
        16 => "d-mmm",
        17 => "mmm-yy",
        18 => "h:mm AM/PM",
        19 => "h:mm:ss AM/PM",
        20 => "h:mm",
        21 => "h:mm:ss",
        22 => "m/d/yyyy h:mm",
        37 | 38 => "#,##0;(#,##0)",
        39 | 40 => "#,##0.00;(#,##0.00)",
        45 => "mm:ss",
        46 => "[h]:mm:ss",
        47 => "mm:ss.0",
        48 => "##0.0E+0",
        49 => "@",
        _ => return None,
    })
}

/// The epoch for serial dates: the 1900 system, or the 1904 system of early Mac Excel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DateSystem {
    From1900,
    From1904,
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Literal(String),
    /// A pattern character: a digit placeholder, date letter or separator.
    Pattern(char),
    /// `[h]`, `[m]` or `[s]`: an elapsed total that does not wrap at a day, hour or minute.
    Elapsed(char, usize),
}

/// Tokenizes a format code's `;`-separated sections.
fn tokenize_sections(code: &str) -> Vec<Vec<Token>> {
    let characters: Vec<char> = code.chars().collect();
    let mut sections: Vec<Vec<Token>> = vec![Vec::new()];
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index];
        let section = sections.last_mut().expect("a section");
        match character {
            '"' => {
                let close = (index + 1..characters.len())
                    .find(|&at| characters[at] == '"')
                    .unwrap_or(characters.len());
                section.push(Token::Literal(
                    characters[index + 1..close].iter().collect(),
                ));
                index = close;
            }
            '\\' => {
                section.push(Token::Literal(
                    characters
                        .get(index + 1)
                        .map(char::to_string)
                        .unwrap_or_default(),
                ));
                index += 1;
            }
            // Reserves the width of the next character; a space is close enough.
            '_' => {
                section.push(Token::Literal(" ".into()));
                index += 1;
            }
            // Repeats the next character to fill the column; ignored here.
            '*' => index += 1,
            '[' => {
                let close = (index..characters.len())
                    .find(|&at| characters[at] == ']')
                    .unwrap_or(characters.len());
                let body: String = characters[(index + 1).min(close)..close].iter().collect();
                let first = body.chars().next().map(|first| first.to_ascii_lowercase());
                let elapsed = matches!(first, Some('h' | 'm' | 's'))
                    && body
                        .chars()
                        .all(|letter| same_letter(letter, first.unwrap_or(' ')));
                if elapsed {
                    section.push(Token::Elapsed(
                        first.expect("a letter"),
                        body.chars().count(),
                    ));
                } else if let Some(currency) = body.strip_prefix('$') {
                    // `[$€-407]`: a currency symbol, then a locale id.
                    section.push(Token::Literal(
                        currency.split('-').next().unwrap_or("").to_owned(),
                    ));
                }
                index = close;
            }
            ';' => sections.push(Vec::new()),
            _ => section.push(Token::Pattern(character)),
        }
        index += 1;
    }
    sections
}

fn join_pattern(tokens: &[Token]) -> String {
    tokens
        .iter()
        .filter_map(|token| {
            if let Token::Pattern(character) = token {
                Some(*character)
            } else {
                None
            }
        })
        .collect()
}

/// Whether the pattern contains "general", case-insensitively.
fn holds_general(pattern: &str) -> bool {
    pattern.to_ascii_lowercase().contains("general")
}

fn is_date_section(tokens: &[Token]) -> bool {
    if tokens
        .iter()
        .any(|token| matches!(token, Token::Elapsed(..)))
    {
        return true;
    }
    let pattern = join_pattern(tokens);
    // `/[dmyhs]/iu`, under which the long s (U+017F) folds to `s`.
    !holds_general(&pattern)
        && pattern.chars().any(|letter| {
            matches!(letter.to_ascii_lowercase(), 'd' | 'm' | 'y' | 'h' | 's')
                || letter == '\u{17f}'
        })
}

/// Whether the number format `code` shows a positive number as a date or time.
pub(super) fn is_date_code(code: &str) -> bool {
    is_date_section(&tokenize_sections(code)[0])
}

/// A plain number as Excel's General shows it: up to ten significant digits.
fn format_general(value: f64) -> String {
    if !value.is_finite() {
        return js_to_string(value);
    }
    js_to_string(round_to_ten_digits(value)).replacen('e', "E", 1)
}

/// `value` rounded half away from zero to `decimals` places, as fixed-point text.
fn format_fixed(value: f64, decimals: usize) -> Result<String> {
    let shifted = js_number(&format!("{}e{decimals}", js_to_string(value)));
    // A value written with an exponent cannot be shifted as text, and has no fraction left.
    if !shifted.is_finite() {
        return js_to_fixed(value, decimals);
    }
    js_to_fixed(
        js_number(&format!("{}e-{decimals}", js_to_string(js_round(shifted)))),
        decimals,
    )
}

/// `/\B(?=(\d{3})+(?!\d))/g` replaced with commas: a comma before each run of three digits
/// that ends a run of digits, where the character before is a word character.
fn group_thousands(text: &str) -> String {
    let characters: Vec<char> = text.chars().collect();
    let word = |character: char| character.is_ascii_alphanumeric() || character == '_';
    let mut out = String::with_capacity(text.len() + text.len() / 3);
    for (index, &character) in characters.iter().enumerate() {
        if index > 0 && word(characters[index - 1]) && character.is_ascii_digit() {
            let run = characters[index..]
                .iter()
                .take_while(|digit| digit.is_ascii_digit())
                .count();
            if run % 3 == 0 {
                out.push(',');
            }
        }
        out.push(character);
    }
    out
}

/// A section's literal text and percent signs, split into prefix and suffix around its digit
/// pattern.
fn read_affixes(tokens: &[Token]) -> (String, String) {
    let (mut prefix, mut suffix) = (String::new(), String::new());
    let mut seen_digits = false;
    for token in tokens {
        let text = match token {
            Token::Elapsed(..) => continue,
            Token::Pattern('0' | '#' | '?' | '@') => {
                seen_digits = true;
                suffix.clear();
                continue;
            }
            // Separators belong to the digit pattern. An exponent's `E+` is dropped with them,
            // and the placeholders after it restart the suffix.
            Token::Pattern('.' | ',') => continue,
            Token::Pattern(character) => character.to_string(),
            Token::Literal(text) => text.clone(),
        };
        if seen_digits {
            suffix.push_str(&text);
        } else {
            prefix.push_str(&text);
        }
    }
    (prefix, suffix)
}

/// `/[0#?]/`: a character that stands for a digit.
fn is_digit_placeholder(character: char) -> bool {
    matches!(character, '0' | '#' | '?')
}

/// A section's digit pattern (`#,##0.00`), split at its point.
struct DigitPattern<'a> {
    integer: &'a str,
    fraction: &'a str,
    /// Commas after the last integer placeholder; each divides the number by 1000.
    scale_commas: usize,
}

impl<'a> DigitPattern<'a> {
    fn new(digits: &'a str) -> Self {
        let mut parts = digits.split('.');
        let integer = parts.next().unwrap_or("");
        DigitPattern {
            integer,
            fraction: parts.next().unwrap_or(""),
            scale_commas: integer.len() - integer.trim_end_matches(',').len(),
        }
    }

    fn max_decimals(&self) -> usize {
        self.fraction.replace(',', "").len()
    }

    fn min_decimals(&self) -> usize {
        self.fraction.matches('0').count()
    }

    fn min_integer_digits(&self) -> usize {
        self.integer.matches('0').count()
    }

    /// Whether a comma among the integer placeholders asks for thousands separators.
    fn groups_thousands(&self) -> bool {
        self.integer[..self.integer.len() - self.scale_commas].contains(',')
    }
}

/// Formats `scaled` in scientific notation: mantissa to the pattern's decimals, exponent signed
/// and zero-padded to the placeholder count after `E`.
fn format_scientific(scaled: f64, digits: &DigitPattern, pattern: &str) -> Result<String> {
    let written = js_to_exponential(scaled, digits.max_decimals())?;
    let (mantissa, exponent) = written.split_once('e').unwrap_or((&written, "0"));
    let sign = if exponent.starts_with('-') { "-" } else { "+" };
    let exponent_digits = pattern
        .split('E')
        .nth(1)
        .unwrap_or("")
        .chars()
        .filter(|&character| is_digit_placeholder(character))
        .count();
    let exponent = exponent.replacen(['+', '-'], "", 1);
    Ok(format!("{mantissa}E{sign}{exponent:0>exponent_digits$}"))
}

/// Formats `scaled` in fixed point: rounded to the pattern's maximum decimals, trailing zeros
/// trimmed to its minimum, the integer zero-padded and grouped when the pattern asks.
fn format_decimal(scaled: f64, digits: &DigitPattern) -> Result<String> {
    let fixed = format_fixed(scaled, digits.max_decimals())?;
    let mut pieces = fixed.split('.');
    let mut integer = pieces.next().unwrap_or("0").to_owned();
    let mut fraction = pieces.next().unwrap_or("").to_owned();
    let min_decimals = digits.min_decimals();
    while fraction.len() > min_decimals && fraction.ends_with('0') {
        fraction.pop();
    }
    let min_integer_digits = digits.min_integer_digits();
    if min_integer_digits == 0 && integer == "0" && !fraction.is_empty() {
        integer.clear();
    }
    let integer_digits = integer.encode_utf16().count();
    if integer_digits < min_integer_digits {
        integer = format!(
            "{}{integer}",
            "0".repeat(min_integer_digits - integer_digits)
        );
    }
    if digits.groups_thousands() {
        integer = group_thousands(&integer);
    }
    if fraction.is_empty() {
        return Ok(integer);
    }
    Ok(format!("{integer}.{fraction}"))
}

/// A section's literal text, joined.
fn join_literals(tokens: &[Token]) -> String {
    tokens
        .iter()
        .filter_map(|token| {
            if let Token::Literal(text) = token {
                Some(text.as_str())
            } else {
                None
            }
        })
        .collect()
}

/// `/[0#?][0#?.,]*/`: the first run of digit placeholders with their separators.
fn find_digit_pattern(pattern: &str) -> Option<&str> {
    let start = pattern.find(is_digit_placeholder)?;
    let length = pattern[start..]
        .find(|character: char| {
            !is_digit_placeholder(character) && character != '.' && character != ','
        })
        .unwrap_or(pattern.len() - start);
    Some(&pattern[start..start + length])
}

fn format_number_section(magnitude: f64, tokens: &[Token]) -> Result<String> {
    let pattern = join_pattern(tokens);
    let (prefix, suffix) = read_affixes(tokens);
    if holds_general(&pattern) {
        return Ok(format!(
            "{}{}",
            join_literals(tokens),
            format_general(magnitude)
        ));
    }
    let Some(digits) = find_digit_pattern(&pattern) else {
        // No digit placeholder: the section is literal text, or `@` for the raw value.
        return Ok(if pattern.contains('@') {
            format!("{prefix}{}{suffix}", format_general(magnitude))
        } else {
            prefix
        });
    };
    if pattern.contains('/') {
        return Ok(format_general(magnitude));
    }
    let digits = DigitPattern::new(digits);
    let percent_signs = pattern.matches('%').count();
    let scaled =
        (magnitude * 100f64.powf(percent_signs as f64)) / 1000f64.powf(digits.scale_commas as f64);
    let number = if pattern.contains("E+") || pattern.contains("E-") {
        format_scientific(scaled, &digits, &pattern)?
    } else {
        format_decimal(scaled, &digits)?
    };
    Ok(format!("{prefix}{number}{suffix}"))
}

#[derive(Clone, Debug, PartialEq)]
enum DatePart {
    Literal(String),
    /// A date or time letter (`M` months, `m` minutes) and its repeat count.
    Field(char, usize),
    Elapsed(char, usize),
    Meridiem {
        short: bool,
    },
    Fraction(usize),
}

/// Whether two letters match under a case-insensitive JavaScript regex.
fn same_letter(a: char, b: char) -> bool {
    let fold = |letter: char| {
        if letter == '\u{17f}' {
            's'
        } else if letter == '\u{212a}' {
            'k'
        } else {
            letter.to_lowercase().next().unwrap_or(letter)
        }
    };
    fold(a) == fold(b)
}

/// Groups a date section's characters into fields; an `m` run next to hours or seconds is
/// minutes.
fn read_date_parts(tokens: &[Token]) -> Vec<DatePart> {
    let mut parts: Vec<DatePart> = Vec::new();
    let mut index = 0;
    while index < tokens.len() {
        let (part, used) = match &tokens[index] {
            Token::Literal(text) => (DatePart::Literal(text.clone()), 1),
            Token::Elapsed(unit, width) => (DatePart::Elapsed(*unit, *width), 1),
            Token::Pattern(character) => {
                read_pattern_part(*character, &pattern_characters(&tokens[index..]))
            }
        };
        parts.push(part);
        index += used;
    }
    mark_minutes(&mut parts);
    parts
}

/// The leading pattern characters of `tokens`, up to the first literal or elapsed total.
fn pattern_characters(tokens: &[Token]) -> Vec<char> {
    tokens
        .iter()
        .map_while(|token| {
            if let Token::Pattern(character) = token {
                Some(*character)
            } else {
                None
            }
        })
        .collect()
}

/// Whether `characters` start with lowercase `word`, case-insensitively.
fn starts_with_word(characters: &[char], word: &str) -> bool {
    characters.len() >= word.len()
        && characters
            .iter()
            .zip(word.chars())
            .all(|(&a, b)| a.to_ascii_lowercase() == b)
}

/// The date part starting at `character` (the first of `rest`) and how many characters it
/// consumes.
fn read_pattern_part(character: char, rest: &[char]) -> (DatePart, usize) {
    if starts_with_word(rest, "am/pm") {
        return (DatePart::Meridiem { short: false }, 5);
    }
    if starts_with_word(rest, "a/p") {
        return (DatePart::Meridiem { short: true }, 3);
    }
    let letter = character.to_lowercase().collect::<String>();
    if matches!(letter.as_str(), "y" | "m" | "d" | "h" | "s") {
        let width = rest
            .iter()
            .take_while(|&&next| same_letter(next, rest[0]))
            .count();
        let letter = letter.chars().next().expect("a letter");
        return (
            DatePart::Field(if letter == 'm' { 'M' } else { letter }, width),
            width,
        );
    }
    if character == '.' && rest.get(1) == Some(&'0') {
        let digits = rest[1..].iter().take_while(|&&zero| zero == '0').count();
        return (DatePart::Fraction(digits), digits + 1);
    }
    (DatePart::Literal(character.to_string()), 1)
}

/// Turns each month field into minutes when preceded by hours (or an elapsed total) or followed
/// by seconds.
fn mark_minutes(parts: &mut [DatePart]) {
    let times: Vec<usize> = (0..parts.len())
        .filter(|&at| matches!(parts[at], DatePart::Field(..) | DatePart::Elapsed(..)))
        .collect();
    for (position, &at) in times.iter().enumerate() {
        let DatePart::Field('M', width) = parts[at] else {
            continue;
        };
        let after_hours = position.checked_sub(1).is_some_and(|before| {
            matches!(
                parts[times[before]],
                DatePart::Elapsed(..) | DatePart::Field('h', _)
            )
        });
        let before_seconds = times
            .get(position + 1)
            .is_some_and(|&after| matches!(parts[after], DatePart::Field('s', _)));
        if after_hours || before_seconds {
            parts[at] = DatePart::Field('m', width);
        }
    }
}

const MS_PER_DAY: f64 = 86_400_000.0;
/// 1 January 1970 as a 1900-system serial.
const UNIX_EPOCH_SERIAL: f64 = 25_569.0;
/// Days between the 1900 and 1904 epochs.
const DATE_1904_OFFSET_DAYS: f64 = 1462.0;
/// Excel counts a nonexistent 29 February 1900, so serials before it are one day early.
const FIRST_SERIAL_AFTER_PHANTOM_LEAP_DAY: f64 = 61.0;
const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
const WEEKDAY_NAMES: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

/// UTC fields as JavaScript's `Date` gives them; `None` for an invalid date, whose fields are
/// NaN.
#[derive(Clone, Copy)]
struct UtcDate {
    year: i64,
    month: usize,
    day: i64,
    weekday: usize,
    hours: i64,
    minutes: i64,
    seconds: i64,
    milliseconds: i64,
}

fn utc_date(milliseconds: f64) -> Option<UtcDate> {
    if !milliseconds.is_finite() || milliseconds.abs() > 8.64e15 {
        return None;
    }
    let time = milliseconds.trunc() as i64;
    let days = time.div_euclid(86_400_000);
    let within = time.rem_euclid(86_400_000);
    let (year, month, day) = crate::calendar::civil_from_days(days);
    Some(UtcDate {
        year,
        month: (month - 1) as usize,
        day,
        weekday: (days + 4).rem_euclid(7) as usize,
        hours: within / 3_600_000,
        minutes: within / 60_000 % 60,
        seconds: within / 1000 % 60,
        milliseconds: within % 1000,
    })
}

/// `String(value).padStart(width, "0")`, with NaN for a field of an invalid date.
fn pad(value: Option<i64>, width: usize) -> String {
    let text = value.map_or_else(|| "NaN".to_owned(), |value| value.to_string());
    format!("{text:0>width$}")
}

/// `names[index]`, or JavaScript's `TypeError` for slicing an invalid date's name, which aborts
/// the read.
fn name_at(names: &[&'static str], index: Option<usize>) -> Result<&'static str> {
    index
        .map(|index| names[index])
        .ok_or_else(|| WorkbookError("Cannot read properties of undefined (reading '0')".into()))
}

/// Values for a date section: the serial's moment, its whole seconds for elapsed totals, and
/// whether the clock is 12-hour.
struct DateFields {
    date: Option<UtcDate>,
    elapsed_seconds: f64,
    twelve_hours: bool,
}

impl DateFields {
    fn new(serial: f64, parts: &[DatePart], system: DateSystem) -> Self {
        let fraction_digits = parts
            .iter()
            .find_map(|part| {
                if let DatePart::Fraction(digits) = part {
                    Some(*digits)
                } else {
                    None
                }
            })
            .unwrap_or(0);
        // Round to the shown precision, so 0.999999 s never reads as :59.
        let unit = 1000.0 / 10f64.powi(fraction_digits.min(3) as i32);
        let serial_1900 = match system {
            DateSystem::From1904 => serial + DATE_1904_OFFSET_DAYS,
            DateSystem::From1900 => serial,
        };
        let days = if serial_1900 < FIRST_SERIAL_AFTER_PHANTOM_LEAP_DAY {
            serial_1900 + 1.0
        } else {
            serial_1900
        };
        DateFields {
            date: utc_date(js_round(((days - UNIX_EPOCH_SERIAL) * MS_PER_DAY) / unit) * unit),
            elapsed_seconds: ((js_round((serial * MS_PER_DAY) / unit) * unit) / 1000.0).floor(),
            twelve_hours: parts
                .iter()
                .any(|part| matches!(part, DatePart::Meridiem { .. })),
        }
    }

    fn write_part(&self, part: &DatePart, out: &mut String) -> Result<()> {
        match *part {
            DatePart::Literal(ref text) => out.push_str(text),
            DatePart::Meridiem { short } => {
                let name = self.meridiem();
                out.push_str(if short { &name[..1] } else { name });
            }
            DatePart::Fraction(digits) => {
                out.push('.');
                let milliseconds = pad(self.date.map(|date| date.milliseconds), 3);
                out.extend(milliseconds.chars().take(digits));
            }
            DatePart::Elapsed(unit, width) => {
                let unit_seconds = match unit {
                    'h' => 3600.0,
                    'm' => 60.0,
                    _ => 1.0,
                };
                let total = (self.elapsed_seconds / unit_seconds).floor();
                out.push_str(&format!("{:0>width$}", js_to_string(total)));
            }
            DatePart::Field(letter, width) => self.write_field(letter, width, out)?,
        }
        Ok(())
    }

    fn meridiem(&self) -> &'static str {
        if self.date.is_some_and(|date| date.hours < 12) {
            "AM"
        } else {
            "PM"
        }
    }

    /// The displayed hour: `hour % 12 || 12` on a 12-hour clock. NaN is falsy, so an invalid
    /// date's hour reads 12.
    fn hour(&self) -> Option<i64> {
        match (self.date, self.twelve_hours) {
            (Some(date), true) if date.hours % 12 == 0 => Some(12),
            (Some(date), true) => Some(date.hours % 12),
            (None, true) => Some(12),
            (date, false) => date.map(|date| date.hours),
        }
    }

    fn write_field(&self, letter: char, width: usize, out: &mut String) -> Result<()> {
        let date = self.date;
        match letter {
            'y' if width <= 2 => out.push_str(&pad(date.map(|date| date.year % 100), 2)),
            'y' => out.push_str(&pad(date.map(|date| date.year), 0)),
            'M' if width >= 5 => {
                out.push_str(&name_at(&MONTH_NAMES, date.map(|date| date.month))?[..1])
            }
            // For an invalid date the bare name is undefined and joins as empty; slicing it
            // throws.
            'M' if width == 4 => out.push_str(date.map_or("", |date| MONTH_NAMES[date.month])),
            'M' if width == 3 => {
                out.push_str(&name_at(&MONTH_NAMES, date.map(|date| date.month))?[..3])
            }
            'M' => out.push_str(&pad(date.map(|date| date.month as i64 + 1), width)),
            'd' if width >= 4 => out.push_str(date.map_or("", |date| WEEKDAY_NAMES[date.weekday])),
            'd' if width == 3 => {
                out.push_str(&name_at(&WEEKDAY_NAMES, date.map(|date| date.weekday))?[..3])
            }
            'd' => out.push_str(&pad(date.map(|date| date.day), width)),
            'h' => out.push_str(&pad(self.hour(), width.min(2))),
            'm' => out.push_str(&pad(date.map(|date| date.minutes), width.min(2))),
            _ => out.push_str(&pad(date.map(|date| date.seconds), width.min(2))),
        }
        Ok(())
    }
}

fn format_date_section(serial: f64, tokens: &[Token], system: DateSystem) -> Result<String> {
    let parts = read_date_parts(tokens);
    let fields = DateFields::new(serial, &parts, system);
    let mut out = String::new();
    for part in &parts {
        fields.write_part(part, &mut out)?;
    }
    Ok(out)
}

/// Formats a number under a format code with up to three sections, `positive;negative;zero`. A
/// negative number without its own section keeps its minus sign.
pub fn format_number(value: f64, code: &str, system: DateSystem) -> Result<String> {
    if !value.is_finite() {
        return Ok(js_to_string(value));
    }
    let sections = tokenize_sections(code);
    let positive = &sections[0];
    if is_date_section(positive) {
        // A negative serial is not a date; Excel fills the cell with # signs.
        return if value < 0.0 {
            Ok(format_general(value))
        } else {
            format_date_section(value, positive, system)
        };
    }
    if value < 0.0 {
        return match sections.get(1).filter(|negative| !negative.is_empty()) {
            Some(negative) => format_number_section(-value, negative),
            None => Ok(format!("-{}", format_number_section(-value, positive)?)),
        };
    }
    if let Some(zero) = sections
        .get(2)
        .filter(|zero| value == 0.0 && !zero.is_empty())
    {
        return format_number_section(0.0, zero);
    }
    format_number_section(value, positive)
}

// --- The workbook ------------------------------------------------------------------------

/// How a cell style renders its cell.
#[derive(Clone, Debug)]
pub(super) struct CellFormat {
    pub(super) code: String,
    bold: bool,
    /// `None` for `general`: text left, numbers right, booleans and errors centred.
    alignment: Option<Alignment>,
}

struct Context {
    shared_strings: Vec<String>,
    cell_formats: Vec<CellFormat>,
    system: DateSystem,
}

/// Indexes like JavaScript's `array[Number(text)]`.
fn at_index<T>(items: &[T], index: f64) -> Option<&T> {
    (index.fract() == 0.0 && index >= 0.0 && index < items.len() as f64)
        .then(|| &items[index as usize])
}

/// The texts of a workbook's shared strings part, in order; none for a workbook without one.
pub(super) fn read_shared_strings(part: Option<&XmlElement>) -> Vec<String> {
    part.map(|strings| strings.children_named("si").map(read_string_item).collect())
        .unwrap_or_default()
}

/// A string item's text: its `<t>`, or its rich-text runs joined, skipping phonetic guides.
pub(super) fn read_string_item(item: &XmlElement) -> String {
    let mut text = item.child("t").map(|t| t.text.clone()).unwrap_or_default();
    for run in item.children_named("r") {
        text.push_str(run.child("t").map_or("", |t| t.text.as_str()));
    }
    decode_escaped_characters(&text)
}

fn is_flag_set(flag: Option<&XmlElement>) -> bool {
    flag.is_some_and(|flag| !matches!(flag.attribute("val"), Some("0" | "false")))
}

fn read_alignment(horizontal: Option<&str>) -> Option<Alignment> {
    match horizontal? {
        "left" => Some(Alignment::Start),
        "right" => Some(Alignment::End),
        "center" | "centerContinuous" => Some(Alignment::Center),
        _ => None,
    }
}

/// Whether two `Number(numFmtId)` values name the same format; NaN is one id.
fn same_format_id(a: f64, b: f64) -> bool {
    a == b || (a.is_nan() && b.is_nan())
}

/// The styles part's custom format codes by `Number(numFmtId)`; a later code replaces an
/// earlier one with the same id.
fn read_format_codes(styles: &XmlElement) -> Vec<(f64, String)> {
    let mut codes: Vec<(f64, String)> = Vec::new();
    for format in styles
        .child("numFmts")
        .unwrap_or(styles)
        .children_named("numFmt")
    {
        let (Some(id), Some(code)) = (format.attribute("numFmtId"), format.attribute("formatCode"))
        else {
            continue;
        };
        let id = js_number(id);
        match codes
            .iter_mut()
            .find(|(known, _)| same_format_id(*known, id))
        {
            Some(known) => known.1 = code.to_owned(),
            None => codes.push((id, code.to_owned())),
        }
    }
    codes
}

/// The styles part's cell formats, in the index order cells use.
pub(super) fn read_cell_formats(styles: Option<&XmlElement>) -> Vec<CellFormat> {
    let Some(styles) = styles else {
        return Vec::new();
    };
    let codes = read_format_codes(styles);
    let bold_fonts: Vec<bool> = styles
        .child("fonts")
        .unwrap_or(styles)
        .children_named("font")
        .map(|font| is_flag_set(font.child("b")))
        .collect();
    let Some(formats) = styles.child("cellXfs") else {
        return Vec::new();
    };
    formats
        .children_named("xf")
        .map(|format| {
            let id = js_number(format.attribute("numFmtId").unwrap_or("0"));
            let code = codes
                .iter()
                .find(|(known, _)| same_format_id(*known, id))
                .map(|(_, code)| code.clone())
                .or_else(|| built_in_format(id).map(str::to_owned))
                .unwrap_or_else(|| GENERAL.to_owned());
            CellFormat {
                code,
                bold: at_index(
                    &bold_fonts,
                    js_number(format.attribute("fontId").unwrap_or("0")),
                )
                .copied()
                .unwrap_or(false),
                alignment: read_alignment(
                    format
                        .child("alignment")
                        .and_then(|alignment| alignment.attribute("horizontal")),
                ),
            }
        })
        .collect()
}

/// The zero-based column of a reference such as `B12`; `None` if it is not one.
fn column_index(reference: Option<&str>) -> Option<f64> {
    let reference = reference?;
    let letters = reference.bytes().take_while(u8::is_ascii_uppercase).count();
    let digits = &reference[letters..];
    if letters == 0 || digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    Some(
        reference[..letters]
            .bytes()
            .fold(0.0, |column, letter| column * 26.0 + (letter - 64) as f64)
            - 1.0,
    )
}

/// A cell's text and its type's default alignment.
fn read_cell_text(
    cell: &XmlElement,
    format: &CellFormat,
    context: &Context,
) -> Result<(String, Alignment)> {
    let raw = cell.child("v").map_or("", |v| v.text.as_str());
    Ok(match cell.attribute("t") {
        Some("s") => (
            at_index(&context.shared_strings, js_number(raw))
                .cloned()
                .unwrap_or_default(),
            Alignment::Start,
        ),
        Some("inlineStr") => (
            cell.child("is").map(read_string_item).unwrap_or_default(),
            Alignment::Start,
        ),
        Some("b") => (
            (if raw == "1" { "TRUE" } else { "FALSE" }).to_owned(),
            Alignment::Center,
        ),
        Some("e") => (raw.to_owned(), Alignment::Center),
        None | Some("n") => (
            if raw.is_empty() {
                String::new()
            } else {
                format_number(js_number(raw), &format.code, context.system)?
            },
            Alignment::End,
        ),
        // `str` (a formula's text result), `d` (an ISO date) and unknown types show the value
        // as written.
        Some(_) => (decode_escaped_characters(raw), Alignment::Start),
    })
}

/// Excel's limits: 16,384 columns (XFD) and 1,048,576 rows. A file past them is refused rather
/// than filled with empty cells.
pub(crate) const COLUMN_LIMIT: f64 = 16_384.0;
pub(crate) const ROW_LIMIT: f64 = 1_048_576.0;

/// Converts Excel column widths: points per character, plus padding. Excel measures columns in
/// default-font characters; the grid's text is a little wider and its padding larger, so a
/// column that fits in Excel still fits here.
const COLUMN_WIDTH_CHARACTER: f64 = 8.0;
const COLUMN_WIDTH_PADDING: f64 = 17.0;

/// Sets `items[index]`, padding with defaults up to it.
pub(crate) fn place_at<T: Clone + Default>(items: &mut Vec<T>, index: usize, item: T) {
    if items.len() <= index {
        items.resize(index + 1, T::default());
    }
    items[index] = item;
}

/// The empty cells a workbook's rows hold up to each one's last cell, which take room (32 bytes
/// each) and are not in the file: a few bytes there can put a cell in the last of 16,384 columns.
/// A workbook is given `EMPTY_FREE` of them, a gigabyte, which is more than a table of a day a
/// column and 65,536 rows needs, and `EMPTY_EACH` more for each cell that holds something.
#[derive(Default)]
pub(crate) struct Spread {
    empty: usize,
    full: usize,
}

const EMPTY_FREE: usize = 32_000_000;
const EMPTY_EACH: usize = 32;

impl Spread {
    /// Counts a cell put in `column` of a row that is `length` long. False when the workbook is
    /// spread wider than it is shown. It is then refused whole: nothing would say that cells were
    /// left out.
    pub(crate) fn takes(&mut self, length: usize, column: usize) -> bool {
        self.full += 1;
        self.empty += column.saturating_sub(length);
        self.empty <= EMPTY_FREE + EMPTY_EACH * self.full
    }
}

/// A row's zero-based index; a row without a number follows the previous one.
fn read_row_index(sheet: &str, row: &XmlElement, next: usize) -> Result<usize> {
    let index = match row.attribute("r") {
        None => next as f64,
        Some(number) => js_number(number) - 1.0,
    };
    if index.fract() != 0.0 || index < 0.0 || !index.is_finite() || index >= ROW_LIMIT {
        return fail(format!(
            "Sheet \"{sheet}\" has a row numbered \"{}\".",
            row.attribute("r").unwrap_or("undefined")
        ));
    }
    Ok(index as usize)
}

/// The style a cell element names, when the workbook has it.
fn style_of<'a>(element: &XmlElement, context: &'a Context) -> Option<&'a CellFormat> {
    at_index(
        &context.cell_formats,
        js_number(element.attribute("s").unwrap_or("0")),
    )
}

/// A cell element as the grid shows it: its text in its style's format, alignment and weight.
fn read_cell(element: &XmlElement, context: &Context) -> Result<Cell> {
    let general = CellFormat {
        code: GENERAL.to_owned(),
        bold: false,
        alignment: None,
    };
    let format = style_of(element, context).unwrap_or(&general);
    let (text, alignment) = read_cell_text(element, format, context)?;
    Ok(Cell {
        text,
        alignment: format.alignment.unwrap_or(alignment),
        bold: format.bold,
    })
}

/// A row's cells by column. A cell without a reference follows the previous one; empty cells
/// are skipped.
fn read_row_cells(
    sheet: &str,
    row: &XmlElement,
    context: &Context,
    spread: &mut Spread,
) -> Result<Vec<Option<Cell>>> {
    let mut cells: Vec<Option<Cell>> = Vec::new();
    for element in row.children_named("c") {
        let column = column_index(element.attribute("r")).unwrap_or(cells.len() as f64);
        let cell = read_cell(element, context)?;
        if cell.text.is_empty() {
            continue;
        }
        if column >= COLUMN_LIMIT {
            return fail(format!(
                "Sheet \"{sheet}\" has a cell past the last column."
            ));
        }
        if !spread.takes(cells.len(), column as usize) {
            return fail(format!(
                "Sheet \"{sheet}\" has cells too far apart for this reader."
            ));
        }
        place_at(&mut cells, column as usize, Some(cell));
    }
    Ok(cells)
}

/// Applies a `<col>` width to the columns it spans, up to the last column with a cell.
fn apply_column_width(widths: &mut [f64], column: &XmlElement, column_count: usize) {
    let first = js_number(column.attribute("min").unwrap_or("undefined"));
    let max = js_number(column.attribute("max").unwrap_or("undefined"));
    // `Math.min`: NaN stays NaN.
    let last = if max.is_nan() {
        max
    } else {
        max.min(column_count as f64)
    };
    let width = js_number(column.attribute("width").unwrap_or("undefined"));
    if !first.is_finite() || !last.is_finite() || !width.is_finite() {
        return;
    }
    let mut index = first.max(1.0);
    while index <= last {
        // A fractional index names no column (JavaScript would set a non-index property).
        if index.fract() == 0.0 {
            widths[index as usize - 1] =
                js_round(width * COLUMN_WIDTH_CHARACTER) + COLUMN_WIDTH_PADDING;
        }
        index += 1.0;
    }
}

/// A worksheet's sheet, reaching at least `reach` rows and columns: as far as its charts do.
fn read_sheet(
    name: &str,
    worksheet: &XmlElement,
    context: &Context,
    reach: (usize, usize),
    spread: &mut Spread,
) -> Result<Sheet> {
    let mut rows: Vec<Vec<Option<Cell>>> = Vec::new();
    let mut column_count = reach.1;
    let row_elements = worksheet
        .child("sheetData")
        .into_iter()
        .flat_map(|data| data.children_named("row"));
    for row in row_elements {
        let index = read_row_index(name, row, rows.len())?;
        let cells = read_row_cells(name, row, context, spread)?;
        column_count = column_count.max(cells.len());
        place_at(&mut rows, index, cells);
    }
    if rows.len() < reach.0 {
        rows.resize(reach.0, Vec::new());
    }
    let mut widths = spreadsheet::measure_column_widths(&rows, column_count);
    for column in worksheet
        .child("cols")
        .into_iter()
        .flat_map(|columns| columns.children_named("col"))
    {
        apply_column_width(&mut widths, column, column_count);
    }
    Ok(spreadsheet::sheet(name, rows, column_count, widths))
}

/// A workbook's relationships: each one's id, kind and part path.
type Relationships = [(String, String, String)];

/// Every worksheet of `workbook` as its name, its part's path and whether it is visible, in the
/// workbook's order. Chart and macro sheets are not cell grids and are left out.
pub(super) fn worksheets<'a>(
    workbook: &'a XmlElement,
    relationships: &'a Relationships,
) -> impl Iterator<Item = (&'a str, &'a str, bool)> {
    workbook
        .child("sheets")
        .into_iter()
        .flat_map(|list| list.children_named("sheet"))
        .filter_map(|sheet| {
            let (_, _, path) = relationships
                .iter()
                .find(|(id, _, _)| id == sheet.attribute("r:id").unwrap_or(""))
                .filter(|(_, kind, _)| kind.ends_with("/worksheet"))?;
            Some((
                sheet.attribute("name").unwrap_or(""),
                path.as_str(),
                sheet.attribute("state").unwrap_or("visible") == "visible",
            ))
        })
}

/// The worksheets a workbook's view shows, in order: the visible ones, each as its name and its
/// part's path.
pub(super) fn shown_worksheets<'a>(
    workbook: &'a XmlElement,
    relationships: &'a Relationships,
) -> impl Iterator<Item = (&'a str, &'a str)> {
    worksheets(workbook, relationships)
        .filter(|(_, _, visible)| *visible)
        .map(|(name, path, _)| (name, path))
}

/// Reads the visible sheets of a workbook held in memory: an OpenDocument spreadsheet when the
/// zip is one (`opendocument::is_spreadsheet`), else an Excel workbook.
pub fn parse(bytes: &[u8]) -> Result<Workbook> {
    let archive = ZipArchive::open(bytes)?;
    if crate::sheets::opendocument::is_spreadsheet(&archive) {
        return crate::sheets::opendocument::parse(&archive);
    }
    let Some(workbook_path) =
        find_relationship(&read_relationships(&archive, "")?, "/officeDocument").map(str::to_owned)
    else {
        return fail("The file is a zip, but not an Excel workbook.");
    };
    let workbook = require_part(&archive, &workbook_path)?;
    let relationships = read_relationships(&archive, &workbook_path)?;
    let shared_strings = match find_relationship(&relationships, "/sharedStrings") {
        Some(path) => read_part(&archive, path)?,
        None => None,
    };
    let styles = match find_relationship(&relationships, "/styles") {
        Some(path) => read_part(&archive, path)?,
        None => None,
    };
    let date_1904 = workbook
        .child("workbookPr")
        .and_then(|properties| properties.attribute("date1904"));
    let context = Context {
        shared_strings: read_shared_strings(shared_strings.as_ref()),
        cell_formats: read_cell_formats(styles.as_ref()),
        system: if matches!(date_1904, Some("1" | "true")) {
            DateSystem::From1904
        } else {
            DateSystem::From1900
        },
    };
    let theme = match find_relationship(&relationships, "/theme") {
        Some(path) => read_part(&archive, path).ok().flatten(),
        None => None,
    };
    let mut charted = Charted {
        archive: &archive,
        context: &context,
        palette: crate::deck::pptx::Palette::of_workbook(theme.as_ref()),
        parts: worksheets(&workbook, &relationships)
            .map(|(name, path, _)| (name.to_owned(), path.to_owned()))
            .collect(),
        read: HashMap::new(),
        spread: Spread::default(),
    };
    let mut sheets = Vec::new();
    for (name, path) in shown_worksheets(&workbook, &relationships) {
        sheets.push(charted.sheet(name, path)?);
    }
    if sheets.is_empty() {
        return fail("The workbook has no visible worksheet.");
    }
    Ok(Workbook { sheets })
}

/// A workbook's worksheets read with their charts, and the cells those charts read.
struct Charted<'a> {
    archive: &'a ZipArchive<'a>,
    context: &'a Context,
    palette: crate::deck::pptx::Palette,
    /// Every worksheet, hidden ones too, by name and part: a chart may read any of them.
    parts: Vec<(String, String)>,
    /// The worksheets read so far for their charts, by part.
    read: HashMap<String, Option<XmlElement>>,
    spread: Spread,
}

impl Charted<'_> {
    /// The worksheet named `name` at part `path`, with its charts.
    fn sheet(&mut self, name: &str, path: &str) -> Result<Sheet> {
        let worksheet = require_part(self.archive, path)?;
        let drawing = worksheet
            .child("drawing")
            .and_then(|drawing| drawing.attribute("r:id"))
            .map(str::to_owned);
        let Some(drawing) = drawing else {
            return read_sheet(name, &worksheet, self.context, (0, 0), &mut self.spread);
        };
        self.read.insert(path.to_owned(), Some(worksheet));
        let mut cells = ChartCells {
            archive: self.archive,
            context: self.context,
            parts: &self.parts,
            read: &mut self.read,
        };
        let mut reading = chart::Reading {
            palette: &self.palette,
            system: self.context.system,
            cells: &mut cells,
        };
        let charts = chart::drawing::read_charts(self.archive, path, &drawing, &mut reading);
        let worksheet = self.read.get(path).and_then(Option::as_ref);
        let worksheet = worksheet.ok_or_else(|| WorkbookError(format!("\"{path}\" was lost")))?;
        let reach = reach_of(&charts);
        let mut sheet = read_sheet(name, worksheet, self.context, reach, &mut self.spread)?;
        sheet.charts = charts;
        Ok(sheet)
    }
}

/// The rows and columns a sheet reaches to hold `charts`: past the last cell each one reaches
/// into, and no further than a sheet goes.
fn reach_of(charts: &[Placed]) -> (usize, usize) {
    charts.iter().fold((0, 0), |(rows, columns), placed| {
        let (row, column) = placed.anchor.last_cell();
        let row = row.saturating_add(1).min(ROW_LIMIT as usize);
        let column = column.saturating_add(1).min(COLUMN_LIMIT as usize);
        (rows.max(row), columns.max(column))
    })
}

/// The worksheets as a chart reads their cells, each read once.
struct ChartCells<'a, 'b> {
    archive: &'a ZipArchive<'a>,
    context: &'a Context,
    parts: &'b [(String, String)],
    read: &'b mut HashMap<String, Option<XmlElement>>,
}

impl chart::Cells for ChartCells<'_, '_> {
    fn read(&mut self, area: &Area) -> Option<Vec<Option<chart::Value>>> {
        let sheet = area.sheet.as_deref()?;
        // Excel's sheet names are the same in any case.
        let (_, path) = self
            .parts
            .iter()
            .find(|(name, _)| name.to_lowercase() == sheet.to_lowercase())?;
        let archive = self.archive;
        let worksheet = self
            .read
            .entry(path.clone())
            .or_insert_with(|| read_part(archive, path).ok().flatten())
            .as_ref()?;
        Some(values_in(worksheet, area, self.context))
    }
}

/// What each cell of `area` in `worksheet` holds, row by row, at most `chart::POINTS_MOST`. A
/// whole column or row reaches that many, as Excel draws one to the sheet's end.
fn values_in(worksheet: &XmlElement, area: &Area, context: &Context) -> Vec<Option<chart::Value>> {
    let count = count_cells(&area.rows)
        .saturating_mul(count_cells(&area.columns))
        .min(chart::POINTS_MOST);
    let mut values = vec![None; count];
    let row_elements = worksheet
        .child("sheetData")
        .into_iter()
        .flat_map(|data| data.children_named("row"));
    let mut next = 0;
    for row in row_elements {
        let Ok(index) = read_row_index("", row, next) else {
            continue;
        };
        next = index + 1;
        if !area.rows.contains(&index) {
            continue;
        }
        for (column, element) in placed_cells(row) {
            if let Some(slot) = place_in(area, index, column).and_then(|at| values.get_mut(at)) {
                *slot = chart_value(element, context);
            }
        }
    }
    values
}

/// How many rows or columns `reach` covers; a whole column's rows or a whole row's columns,
/// which reach `usize::MAX`, count as `usize::MAX`.
fn count_cells(reach: &RangeInclusive<usize>) -> usize {
    (reach.end() - reach.start()).saturating_add(1)
}

/// Where the cell at `row` and `column` falls among `area`'s cells read row by row; `None` for
/// a cell outside the area, or one further along than any count.
fn place_in(area: &Area, row: usize, column: usize) -> Option<usize> {
    if !(area.rows.contains(&row) && area.columns.contains(&column)) {
        return None;
    }
    (row - area.rows.start())
        .checked_mul(count_cells(&area.columns))?
        .checked_add(column - area.columns.start())
}

/// A row's cell elements, each with its column: its reference's, or the one after the cell
/// before it.
fn placed_cells(row: &XmlElement) -> impl Iterator<Item = (usize, &XmlElement)> {
    row.children_named("c").scan(0usize, |next, element| {
        let column = column_index(element.attribute("r")).map_or(*next, |column| column as usize);
        *next = column.saturating_add(1);
        Some((column, element))
    })
}

/// What a cell element holds as a chart reads it: the number it holds, if it holds one, its
/// text as the grid shows it, and its number's format code. `None` for an empty cell.
fn chart_value(element: &XmlElement, context: &Context) -> Option<chart::Value> {
    let text = read_cell(element, context).ok()?.text;
    let number = match element.attribute("t") {
        None | Some("n") => element
            .child("v")
            .map(|value| js_number(&value.text))
            .filter(|number| number.is_finite() && !text.is_empty()),
        Some(_) => None,
    };
    let format = number.map(|_| {
        style_of(element, context).map_or_else(|| GENERAL.to_owned(), |style| style.code.clone())
    });
    (number.is_some() || !text.is_empty()).then_some(chart::Value {
        number,
        text,
        format,
    })
}

/// Reads the workbook at `path` for display.
pub fn read(path: &std::path::Path) -> Result<Workbook> {
    crate::contained::contained(|| read_file(path))
        .unwrap_or_else(|| fail("The workbook could not be read."))
}

fn read_file(path: &std::path::Path) -> Result<Workbook> {
    // An archive lists from its index, however large it is.
    if crate::sheets::archive::is_archive_name(&extension_of(path).unwrap_or_default()) {
        return crate::sheets::archive::read(path);
    }
    let bytes = std::fs::read(path)
        .map_err(|error| WorkbookError(format!("The workbook could not be read ({error})")))?;
    let extension = extension_of(path).unwrap_or_default();
    if extension == "xls" {
        return crate::sheets::xls::parse(&bytes);
    }
    if crate::sheets::directory::is_directory_name(&extension) {
        return Ok(crate::sheets::directory::read(
            &extension,
            &String::from_utf8_lossy(&bytes),
        ));
    }
    // What a change to a cell left is read already.
    match super::workbook_edit::last_left(&bytes) {
        Some(left) => Ok(left.workbook.clone()),
        None => parse(&bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The first `count` digits of `magnitude`, rounded half up from its every digit.
    fn first_of_every_digit(magnitude: f64, count: usize) -> (Vec<u8>, i32) {
        let (digits, exponent) = digits_and_power(&format!("{magnitude:.780e}"));
        round_digits(&digits, exponent, count)
    }

    /// The digits of `magnitude` to `places` decimals, rounded half up from its every digit.
    fn fixed_of_every_digit(magnitude: f64, places: usize) -> Vec<u8> {
        let every = format!("{magnitude:.1100}");
        let end = every.find('.').expect("a decimal point") + places;
        let mut kept: Vec<u8> = every.bytes().filter(u8::is_ascii_digit).collect();
        let up = kept[end] >= b'5';
        kept.truncate(end);
        if up && add_one_to_last_digit(&mut kept) {
            kept.insert(0, b'1');
        }
        kept
    }

    /// Halves, whole numbers, thirds and cents, each over many powers of ten and of two, and the
    /// ends of what a double holds.
    fn many_numbers() -> Vec<f64> {
        let mut numbers = vec![5e-324, f64::MIN_POSITIVE, 1e22, 1e23, 1.7e308, f64::MAX];
        for at in 1..240_i32 {
            let whole = f64::from(at * at * 37 + 5);
            numbers.extend([whole, whole * 5.0, whole / 2.0, whole / 3.0, whole / 100.0]);
            numbers.push(whole * 2f64.powi(at % 90 - 40));
            numbers.push((whole + 0.5) * 10f64.powi(at % 40 - 20));
            numbers.push(12_345_678_901_234.5 + whole);
        }
        numbers
    }

    #[test]
    fn a_number_is_rounded_to_so_many_digits_as_its_every_digit_says() {
        for number in many_numbers() {
            for count in [1, 2, 3, 6, 10, 15, 17, 25] {
                let rounded = first_digits(number, count);
                let every = first_of_every_digit(number, count);
                assert_eq!(rounded, every, "{number:e} {count}");
            }
        }
    }

    #[test]
    fn a_number_is_rounded_to_so_many_places_as_its_every_digit_says() {
        for number in many_numbers().into_iter().filter(|number| *number < 1e21) {
            for places in [0, 1, 2, 5, 12] {
                let written = js_to_fixed(number, places).unwrap();
                let digits: Vec<u8> = written.bytes().filter(u8::is_ascii_digit).collect();
                let every = fixed_of_every_digit(number, places);
                assert_eq!(digits, every, "{number:e} to {places} places: {written}");
            }
        }
    }

    /// A limit of 4,000,000 on each sheet, meant for files made to do harm, refused the first
    /// three of these, and an old Excel file lost its last rows without a word.
    #[test]
    fn a_wide_sheet_with_little_in_it_is_shown_and_one_made_to_fill_the_memory_is_not() {
        let fits = |rows: usize, columns: &[usize]| {
            let mut spread = Spread::default();
            (0..rows).all(|_| {
                let lengths = std::iter::once(0).chain(columns.iter().map(|column| column + 1));
                let mut cells = lengths.zip(columns);
                cells.all(|(length, column)| spread.takes(length, *column))
            })
        };
        assert!(fits(65_536, &[0, 1, 255]), "an old Excel file's all");
        assert!(fits(65_536, &[0, 1, 364]), "a day a column");
        let answers: Vec<usize> = (0..20).map(|at| at * 100).collect();
        assert!(fits(10_000, &answers), "a survey");
        assert!(fits(1_048_576, &[0, 1, 30]), "every row there is");
        assert!(!fits(3_000, &[16_383]));
    }

    #[test]
    fn reads_numbers_and_writes_them_as_javascript() {
        for (text, value) in [
            ("", 0.0),
            ("  12 ", 12.0),
            ("0x1F", 31.0),
            ("1e3", 1000.0),
            (".5", 0.5),
            ("5.", 5.0),
            ("-Infinity", f64::NEG_INFINITY),
            ("\u{feff}7\u{2028}", 7.0),
        ] {
            assert_eq!(js_number(text), value, "{text:?}");
        }
        for text in [
            "inf", "nan", "NaN", "1_0", "-0x1", "0x", "e5", "1e", "--1", "12px", "infinity",
        ] {
            assert!(js_number(text).is_nan(), "{text:?}");
        }
        for (value, text) in [
            (1e21, "1e+21"),
            (1.5e-7, "1.5e-7"),
            (123456.789, "123456.789"),
            (0.000001, "0.000001"),
            (1e-7, "1e-7"),
            (-0.0, "0"),
            (2f64.powi(70), "1.1805916207174113e+21"),
            (1e20, "100000000000000000000"),
        ] {
            assert_eq!(js_to_string(value), text);
        }
        assert_eq!(js_to_fixed(0.5, 0).unwrap(), "1");
        assert_eq!(js_to_fixed(999.5, 0).unwrap(), "1000");
        assert_eq!(js_to_fixed(0.125, 2).unwrap(), "0.13");
        assert_eq!(js_to_fixed(2.5, 0).unwrap(), "3");
        assert_eq!(js_to_fixed(1.005, 2).unwrap(), "1.00");
        assert_eq!(js_to_fixed(-0.001, 2).unwrap(), "-0.00");
        assert!(js_to_fixed(1.0, 101).is_err());
        assert_eq!(js_to_exponential(12345.0, 2).unwrap(), "1.23e+4");
        assert_eq!(js_to_exponential(0.0, 2).unwrap(), "0.00e+0");
        assert_eq!(js_to_exponential(9.995, 2).unwrap(), "9.99e+0");
        assert_eq!(js_to_exponential(99.5, 1).unwrap(), "1.0e+2");
        assert_eq!(round_to_ten_digits(1_234_567_890.5), 1_234_567_891.0);
        assert_eq!(group_thousands("1234567"), "1,234,567");
        assert_eq!(group_thousands("123"), "123");
        assert_eq!(group_thousands("1e+21"), "1e+21");
    }

    #[test]
    fn a_chart_reads_its_area_s_cells_alone_and_a_whole_column_or_row_to_the_most_it_holds() {
        // A cell beside the area in a later row; an empty cell whose reference no sheet can
        // hold, then one with no reference, which follows it and so is past every column.
        let worksheet = crate::package::parse_xml(
            r#"<worksheet><sheetData>
              <row r="1"><c r="A1"><v>1</v></c><c r="B1"><v>2</v></c></row>
              <row r="2"><c r="A2"><v>3</v></c><c r="B2"><v>4</v></c><c r="ZZZZZZZZZZZZZZZZ2"/><c><v>6</v></c></row>
            </sheetData></worksheet>"#,
        )
        .expect("a worksheet");
        let context = Context {
            shared_strings: Vec::new(),
            cell_formats: Vec::new(),
            system: DateSystem::From1900,
        };
        let numbers = |rows, columns| -> Vec<Option<f64>> {
            let area = Area {
                sheet: Some("Data".to_owned()),
                rows,
                columns,
            };
            values_in(&worksheet, &area, &context)
                .into_iter()
                .map(|value| value.and_then(|value| value.number))
                .collect()
        };
        assert_eq!(numbers(0..=1, 1..=1), [Some(2.0), Some(4.0)]);
        assert_eq!(numbers(0..=1, 0..=0), [Some(1.0), Some(3.0)]);
        let column = numbers(0..=usize::MAX, 1..=1);
        assert_eq!(column.len(), chart::POINTS_MOST);
        assert_eq!(column[..3], [Some(2.0), Some(4.0), None]);
        let row = numbers(1..=1, 0..=usize::MAX);
        assert_eq!(row.len(), chart::POINTS_MOST);
        assert_eq!(row[..3], [Some(3.0), Some(4.0), None]);
        // Two whole rows: the first fills every point, so the second has none.
        let rows = numbers(0..=1, 0..=usize::MAX);
        assert_eq!(rows.len(), chart::POINTS_MOST);
        assert_eq!(rows[..3], [Some(1.0), Some(2.0), None]);
    }

    #[test]
    fn decodes_escaped_characters() {
        assert_eq!(
            decode_escaped_characters("a_x000D_b_xD83D__xDE00_"),
            "a\rb😀"
        );
    }
}
