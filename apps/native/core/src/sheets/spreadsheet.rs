//! A spreadsheet for display: sheets of cells with their text, alignment and weight. Delimited
//! text (`.csv`, `.tsv`, `.tab`) is read here into a one-sheet workbook. The delimiter comes
//! from the first line, fields split per RFC 4180, numbers align to the end of their cells, and
//! each column fits its longest text. Excel workbooks are read in `workbook.rs`.

use super::delimited::{delimiter_of, parse_delimited};

/// How a cell's text sits in its column.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alignment {
    Start,
    Center,
    End,
}

/// One cell as it is shown: its text, where it sits and whether it is bold.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cell {
    pub text: String,
    pub alignment: Alignment,
    pub bold: bool,
}

/// A spreadsheet file read for display: an Excel workbook's sheets, or delimited text as one.
#[derive(Clone, Debug, PartialEq)]
pub struct Workbook {
    pub sheets: Vec<Sheet>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Sheet {
    pub name: String,
    pub column_count: usize,
    pub column_widths: Vec<f64>,
    /// Each column's header: its letters (`A`, `B`, … `AA`), or a database table's column name.
    pub column_names: Vec<String>,
    /// Each row's cells by column, `None` for an empty field. Rows may be short. A file read
    /// whole holds every row; a database table holds only the rows in view, or none.
    pub rows: Vec<Vec<Option<Cell>>>,
    /// Where `rows` starts among the sheet's rows.
    pub first_row: usize,
    /// How many rows the sheet has.
    pub row_count: usize,
    /// The charts the sheet places over its cells, in the order they are drawn.
    pub charts: Vec<super::chart::drawing::Placed>,
}

const CHARACTER_WIDTH: f64 = 8.5;
const CELL_PADDING: f64 = 20.0;
/// The narrowest and widest a column can be.
pub const COLUMN_MIN_WIDTH: f64 = 56.0;
pub const COLUMN_MAX_WIDTH: f64 = 360.0;

/// Whether `text` is a hexadecimal, binary or octal literal as JavaScript's `Number` reads it.
fn is_radix_literal(text: &str) -> bool {
    let (Some(prefix), Some(digits)) = (text.get(..2), text.get(2..)) else {
        return false;
    };
    let is_digit: fn(char) -> bool = match prefix {
        "0x" | "0X" => |c| c.is_ascii_hexdigit(),
        "0b" | "0B" => |c| c == '0' || c == '1',
        "0o" | "0O" => |c| ('0'..='7').contains(&c),
        _ => return false,
    };
    !digits.is_empty() && digits.chars().all(is_digit)
}

/// Whether `text` is a decimal with an optional sign, point and exponent.
pub(super) fn is_decimal(text: &str) -> bool {
    let body = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (mantissa, exponent) = match body.find(['e', 'E']) {
        Some(at) => (&body[..at], Some(&body[at + 1..])),
        None => (body, None),
    };
    let (whole, fraction) = match mantissa.find('.') {
        Some(at) => (&mantissa[..at], Some(&mantissa[at + 1..])),
        None => (mantissa, None),
    };
    let digits = |part: &str| part.chars().all(|c| c.is_ascii_digit());
    let mantissa_ok = digits(whole)
        && fraction.is_none_or(digits)
        && !(whole.is_empty() && fraction.is_none_or(str::is_empty));
    let exponent_ok = exponent.is_none_or(|part| {
        let part = part.strip_prefix(['+', '-']).unwrap_or(part);
        !part.is_empty() && digits(part)
    });
    mantissa_ok && exponent_ok
}

/// Whether JavaScript's `Number(text.trim())` is a finite number: a decimal with an optional
/// sign, point and exponent, or a hexadecimal, binary or octal literal.
fn is_numeric(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty() && (is_radix_literal(trimmed) || is_decimal(trimmed))
}

/// Column widths that fit a sheet's text: each column fits its longest text, counted in UTF-16
/// units, between `COLUMN_MIN_WIDTH` and `COLUMN_MAX_WIDTH`.
pub fn measure_column_widths(rows: &[Vec<Option<Cell>>], column_count: usize) -> Vec<f64> {
    let mut longest = vec![0usize; column_count];
    for row in rows {
        for (column, cell) in row.iter().enumerate().take(column_count) {
            if let Some(cell) = cell {
                longest[column] = longest[column].max(cell.text.encode_utf16().count());
            }
        }
    }
    longest.into_iter().map(column_width).collect()
}

/// The width of a column whose longest text is `units` UTF-16 units long.
pub fn column_width(units: usize) -> f64 {
    ((units as f64 * CHARACTER_WIDTH).ceil() + CELL_PADDING)
        .clamp(COLUMN_MIN_WIDTH, COLUMN_MAX_WIDTH)
}

/// A sheet named `name` with these rows and columns sized to fit them.
pub fn sheet(
    name: &str,
    rows: Vec<Vec<Option<Cell>>>,
    column_count: usize,
    column_widths: Vec<f64>,
) -> Sheet {
    Sheet {
        name: name.to_owned(),
        column_count,
        column_widths,
        column_names: (0..column_count).map(column_name).collect(),
        first_row: 0,
        row_count: rows.len(),
        rows,
        charts: Vec::new(),
    }
}

/// A field of delimited text that says `text` as a cell: a number at the end of its column.
/// `None` when it says nothing.
pub fn cell_of(text: String) -> Option<Cell> {
    (!text.is_empty()).then(|| Cell {
        alignment: if is_numeric(&text) {
            Alignment::End
        } else {
            Alignment::Start
        },
        bold: false,
        text,
    })
}

/// Delimited text as one sheet named `name`.
pub fn build(name: &str, text: &str, delimiter: char) -> Sheet {
    let rows: Vec<Vec<Option<Cell>>> = parse_delimited(text, delimiter)
        .into_iter()
        .map(|row| row.into_iter().map(cell_of).collect())
        .collect();
    let column_count = rows.iter().map(Vec::len).max().unwrap_or(0);
    let widths = measure_column_widths(&rows, column_count);
    sheet(name, rows, column_count, widths)
}

/// Whether a file's extension, in lower case, is a tab-separated table's: `.tsv` or `.tab`.
pub fn is_tab_separated(extension: &str) -> bool {
    matches!(extension, "tsv" | "tab")
}

/// Whether a file's extension, in lower case, is a delimited table's: `.csv` or a tab-separated
/// one.
pub fn is_delimited(extension: &str) -> bool {
    extension == "csv" || is_tab_separated(extension)
}

/// The workbook for a delimited file named `name`: tab-separated for `.tsv` and `.tab`, and for
/// `.csv` whatever its first line uses. Its one sheet is named after the file.
pub fn read(name: &str, text: &str) -> Workbook {
    Workbook {
        sheets: vec![build(name, text, delimiter_of(name, text))],
    }
}

/// Shown in place of a workbook that cannot be read.
pub const UNREADABLE: &str = "Couldn’t read this workbook. It may be damaged or not an Excel file.";
/// Shown for a sheet with no rows.
pub const EMPTY_SHEET: &str = "This sheet is empty.";
/// Shown for an unreadable database, a database with no tables, and a table with no rows.
pub const UNREADABLE_DATABASE: &str =
    "Couldn’t read this database. It may be damaged or not a SQLite file.";
pub const EMPTY_DATABASE: &str = "This database has no tables.";
pub const EMPTY_TABLE: &str = "This table is empty.";

/// The column where the cell that covers `column` of `row` starts. Text at the start of its
/// column runs over the empty cells after it, so an empty cell is covered by the last text
/// before it that does; every other cell covers only its own column.
pub fn covering_start(row: &[Option<Cell>], column: usize) -> usize {
    let held = &row[..(column + 1).min(row.len())];
    let Some(at) = held.iter().rposition(Option::is_some) else {
        return column;
    };
    let runs_on = held[at]
        .as_ref()
        .is_some_and(|cell| cell.alignment == Alignment::Start);
    if at == column || runs_on {
        at
    } else {
        column
    }
}

/// How many of a sheet's `columns` the cell at `column` of `row` spans: text at the start of
/// its column runs over the empty cells after it, to the next cell with something in it or the
/// sheet's last column, past the row's own end; anything else, an empty cell too, takes one.
pub fn span(row: &[Option<Cell>], column: usize, columns: usize) -> usize {
    let runs_on = row
        .get(column)
        .and_then(Option::as_ref)
        .is_some_and(|cell| cell.alignment == Alignment::Start);
    if !runs_on {
        return 1;
    }
    let after = row.get(column + 1..).unwrap_or(&[]);
    let next = after
        .iter()
        .position(Option::is_some)
        .map_or(columns, |empty| column + 1 + empty);
    next.min(columns).saturating_sub(column).max(1)
}

/// A column's name: 0 is `A`, 25 is `Z`, 26 is `AA`.
pub fn column_name(index: usize) -> String {
    let mut name = Vec::new();
    let mut rest = index as i64;
    while rest >= 0 {
        name.push((b'A' + (rest % 26) as u8) as char);
        rest = rest / 26 - 1;
    }
    name.iter().rev().collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sheets::delimited::detect_csv_delimiter;

    fn text(text: &str, alignment: Alignment) -> Option<Cell> {
        Some(Cell {
            text: text.into(),
            alignment,
            bold: false,
        })
    }

    #[test]
    fn a_starting_text_runs_over_the_empty_cells_after_it() {
        let row = vec![
            text("a long title", Alignment::Start),
            None,
            None,
            text("4", Alignment::End),
            None,
            text("x", Alignment::Center),
            None,
        ];
        let spans: Vec<usize> = (0..7).map(|column| span(&row, column, 7)).collect();
        assert_eq!(spans, [3, 1, 1, 1, 1, 1, 1]);
        // A text at the row's end runs on to the sheet's last column, past the row's own end.
        let ending = [None, text("note", Alignment::Start)];
        assert_eq!(span(&ending, 1, 5), 4);
        assert_eq!(span(&ending, 1, 1_000), 999);
        // The sheet's columns end every run.
        assert_eq!(span(&row, 0, 2), 2);
        // The empty cells a text runs over are covered from where it starts; the empty cells
        // after a number or a centred text, and a filled cell, start their own.
        let starts: Vec<usize> = (0..9).map(|column| covering_start(&row, column)).collect();
        assert_eq!(starts, [0, 0, 0, 3, 4, 5, 6, 7, 8]);
        assert_eq!(covering_start(&ending, 600), 1);
        assert_eq!(covering_start(&[], 3), 3);
    }

    /// Delimited text, with JavaScript's number parsing deciding alignment.
    #[test]
    fn reads_delimited_text_and_aligns_numbers_to_the_end() {
        assert_eq!(detect_csv_delimiter("a;b;c\n1,5;2,5;3\n"), ';');
        assert_eq!(detect_csv_delimiter("\"a,b\";c\n"), ';');
        assert_eq!(detect_csv_delimiter("one\n"), ',');
        assert_eq!(
            parse_delimited(
                "name,\"note, with comma\"\r\n\"say \"\"hi\"\"\",\"two\nlines\"\n",
                ','
            ),
            [
                vec!["name", "note, with comma"],
                vec!["say \"hi\"", "two\nlines"]
            ]
        );
        assert_eq!(
            parse_delimited("\u{feff}a\rb\r\n", ','),
            [vec!["a"], vec!["b"]]
        );
        assert_eq!(
            parse_delimited("a,\n,b", ','),
            [vec!["a", ""], vec!["", "b"]]
        );
        for numeric in [
            "1", " 2.5 ", "-3", "+4", ".5", "5.", "1e3", "2E-2", "0x1F", "0b11", "0o7",
        ] {
            assert!(is_numeric(numeric), "{numeric}");
        }
        for text in [
            "", " ", "Infinity", "1,5", "12px", "e5", ".", "-", "1e", "0x", "--1", "0xG", "00ff",
            "x012", "xx12", "bb01", "o0o7",
        ] {
            assert!(!is_numeric(text), "{text}");
        }
        let workbook = read(
            "data.csv",
            "Name,Value\nalpha,1\nA much longer name than the rest,22\n",
        );
        let sheet = &workbook.sheets[0];
        assert_eq!(sheet.name, "data.csv");
        assert_eq!(sheet.column_count, 2);
        // 32 letters, and "Value" (5) wider than the minimum.
        assert_eq!(
            sheet.column_widths,
            [(32.0f64 * 8.5).ceil() + 20.0, (5.0f64 * 8.5).ceil() + 20.0]
        );
        assert_eq!(read("x.csv", "a\n").sheets[0].column_widths, [56.0]);
        assert_eq!(
            sheet.rows[1][1],
            Some(Cell {
                text: "1".into(),
                alignment: Alignment::End,
                bold: false
            })
        );
        assert_eq!(
            sheet.rows[0][0],
            Some(Cell {
                text: "Name".into(),
                alignment: Alignment::Start,
                bold: false
            })
        );
        assert_eq!(read("data.tsv", "a,b\tc\n").sheets[0].rows[0].len(), 2);
        assert_eq!(
            (
                column_name(0),
                column_name(25),
                column_name(26),
                column_name(701),
                column_name(702)
            ),
            (
                "A".into(),
                "Z".into(),
                "AA".into(),
                "ZZ".into(),
                "AAA".into()
            )
        );
    }
}
