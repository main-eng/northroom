//! A long delimited file's rows, by the rules `sheets::delimited` reads a short one by: a
//! quoted field may hold line breaks, so a row may be many lines.

use super::{words, Kind, Scan};
use crate::sheets::delimited;
use crate::sheets::spreadsheet::{cell_of, Cell};
use std::ops::{ControlFlow, Range};

/// The most columns counted, and the most cells a row holds. A file with more is not a table a person reads, and each column
/// takes a place in the grid.
const COLUMNS_MOST: usize = 100_000;

/// How many characters of a field its cell holds: more than a cell shows. The whole field is
/// read again when it is copied.
const SHOWN_CHARACTERS: usize = 400;

/// How a delimited file's rows are found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Records {
    /// One of the delimiters `delimited::delimiter_of` gives, each a single byte.
    pub delimiter: u8,
}

/// A row's cells by column, `None` for an empty field.
pub type Cells = Vec<Option<Cell>>;

impl Kind for Records {
    type Scan = RecordScan;
    type Row = Cells;

    fn scan(&self, longest: Vec<usize>) -> RecordScan {
        RecordScan {
            delimiter: self.delimiter,
            place: Place::Start,
            started: false,
            column: 0,
            units: 0,
            longest,
        }
    }

    fn row(&self, _: Range<u64>, held: &[u8]) -> Cells {
        self.fields(held)
            .into_iter()
            .take(COLUMNS_MOST)
            .map(|text| cell_of(text).map(shortened))
            .collect()
    }
}

impl Records {
    /// What each field of the row `held` says.
    pub fn fields(&self, held: &[u8]) -> Vec<String> {
        delimited::rows(&words::text(held), char::from(self.delimiter))
            .into_iter()
            .next()
            .map(|row| row.fields.into_iter().map(|field| field.text).collect())
            .unwrap_or_default()
    }
}

/// `cell` holding no more of its text than a grid shows.
fn shortened(mut cell: Cell) -> Cell {
    if let Some((cut, _)) = cell.text.char_indices().nth(SHOWN_CHARACTERS) {
        cell.text.truncate(cut);
        cell.text.push('…');
    }
    cell
}

/// Where in a field the scan stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    /// At a field's first byte, where a quote opens it.
    Start,
    Plain,
    Quoted,
    /// After a quote inside a quoted field: its end, or the first of two that say one.
    QuoteMet,
    /// After the carriage return that ended a row, whose line feed is part of the break.
    ReturnMet,
}

/// Finds where rows start, and how long each column's longest field is.
pub struct RecordScan {
    delimiter: u8,
    place: Place,
    /// Whether the row has anything in it.
    started: bool,
    column: usize,
    /// The length of the field so far, in UTF-16 units (`spreadsheet::column_width`).
    units: usize,
    longest: Vec<usize>,
}

/// How many UTF-16 units `bytes` say: one for each character, two for one of four bytes. They
/// may end inside a character, which is counted where it begins, and those `inside` a field may
/// begin in one.
fn count_units(bytes: &[u8], inside: bool) -> usize {
    let goes_on = |byte: &&u8| inside && **byte & 0xc0 == 0x80;
    let whole = &bytes[bytes.iter().take_while(goes_on).count().min(3)..];
    let broken = std::str::from_utf8(whole).is_err_and(|error| error.error_len().is_some());
    if broken {
        return words::characters(bytes)
            .map(|(_, character)| character.len_utf16())
            .sum();
    }
    bytes
        .iter()
        .map(|byte| usize::from(byte & 0xc0 != 0x80) + usize::from(*byte >= 0xf0))
        .sum()
}

impl RecordScan {
    fn end_field(&mut self) {
        if let Some(longest) = self.longest.get_mut(self.column) {
            *longest = (*longest).max(self.units);
        } else if self.column < COLUMNS_MOST {
            self.longest.push(self.units);
        }
        self.column += 1;
        self.units = 0;
    }

    fn end_row(&mut self) {
        self.end_field();
        self.column = 0;
        self.started = false;
    }

    /// Takes what stands before the next quote. Returns the bytes taken.
    fn take_quoted(&mut self, rest: &[u8]) -> usize {
        let quote = rest.iter().position(|byte| *byte == b'"');
        let before = quote.unwrap_or(rest.len());
        self.units += count_units(&rest[..before], self.units > 0);
        if quote.is_some() {
            self.place = Place::QuoteMet;
            before + 1
        } else {
            before
        }
    }

    /// Takes what stands before the next delimiter or line break, and that too. Returns the
    /// bytes taken, and whether a row starts after them.
    fn take_plain(&mut self, rest: &[u8]) -> (usize, bool) {
        let delimiter = self.delimiter;
        let end = rest
            .iter()
            .position(|byte| *byte == delimiter || *byte == b'\n' || *byte == b'\r');
        let before = end.unwrap_or(rest.len());
        self.units += count_units(&rest[..before], self.units > 0);
        self.started |= before > 0;
        let Some(end) = end else {
            return (before, false);
        };
        match rest[end] {
            b'\n' => {
                self.end_row();
                self.place = Place::Start;
                (end + 1, true)
            }
            b'\r' => {
                self.end_row();
                self.place = Place::ReturnMet;
                (end + 1, false)
            }
            _ => {
                self.end_field();
                self.place = Place::Start;
                self.started = true;
                (end + 1, false)
            }
        }
    }

    /// Takes the next bytes of `rest`. Returns how many, and whether a row starts after them.
    fn step(&mut self, rest: &[u8]) -> (usize, bool) {
        match (self.place, rest[0]) {
            (Place::ReturnMet, first) => {
                self.place = Place::Start;
                (usize::from(first == b'\n'), true)
            }
            (Place::Quoted, _) => (self.take_quoted(rest), false),
            (Place::QuoteMet, b'"') => {
                self.units += 1;
                self.place = Place::Quoted;
                (1, false)
            }
            (Place::Start, b'"') => {
                self.place = Place::Quoted;
                self.started = true;
                (1, false)
            }
            (Place::Start | Place::Plain | Place::QuoteMet, _) => {
                self.place = Place::Plain;
                self.take_plain(rest)
            }
        }
    }
}

impl Scan for RecordScan {
    /// The length of the longest field of each column, in UTF-16 units.
    type Tally = Vec<usize>;

    fn take(
        &mut self,
        at: u64,
        bytes: &[u8],
        _: bool,
        mut found: impl FnMut(u64) -> ControlFlow<()>,
    ) -> usize {
        let mut index = 0;
        while index < bytes.len() {
            let (taken, starts) = self.step(&bytes[index..]);
            index += taken;
            if starts && found(at + index as u64).is_break() {
                break;
            }
        }
        index
    }

    /// A final line break adds no row.
    fn finish(&mut self) -> bool {
        let ended = self.place == Place::ReturnMet;
        if self.started {
            self.end_row();
            return true;
        }
        ended
    }

    fn tally(&self) -> &Vec<usize> {
        &self.longest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::long::test_reads::{rows_of, tally_of};
    use crate::sheets::spreadsheet;

    const COMMAS: Records = Records { delimiter: b',' };

    /// Every text of up to six of the bytes that matter to a delimited file.
    fn every_short_text() -> Vec<String> {
        let parts = ["a", ",", "\"", "\n", "\r", "\u{1f600}"];
        let mut texts = vec![String::new()];
        let mut last = texts.clone();
        for _ in 0..6 {
            last = last
                .iter()
                .flat_map(|text| parts.iter().map(move |part| format!("{text}{part}")))
                .collect();
            texts.extend(last.iter().cloned());
        }
        texts
    }

    #[test]
    fn rows_cells_and_widths_are_those_of_a_file_read_whole() {
        for text in every_short_text().iter().filter(|text| !text.is_empty()) {
            let whole = spreadsheet::build("a.csv", text, ',');
            assert_eq!(rows_of(&COMMAS, text.as_bytes()), whole.rows, "{text:?}");
            let widths: Vec<f64> = tally_of(&COMMAS, text.as_bytes())
                .into_iter()
                .map(spreadsheet::column_width)
                .collect();
            assert_eq!(widths, whole.column_widths, "{text:?}");
        }
    }

    #[test]
    fn a_row_holds_no_more_cells_than_are_counted() {
        let row = COMMAS.row(0..9, ",".repeat(2 * COLUMNS_MOST).as_bytes());
        assert_eq!(row.len(), COLUMNS_MOST);
    }

    #[test]
    fn bytes_that_are_not_utf_8_have_a_width() {
        assert_eq!(count_units(b"\x80\x80\x80", false), 3);
        assert_eq!(count_units(b"\xe9t\xe9", false), 3);
        // A character cut in two is one.
        let cut = "\u{e9}t".as_bytes().split_at(1);
        assert_eq!(
            (count_units(cut.0, false), count_units(cut.1, true)),
            (1, 1)
        );
        assert_eq!(tally_of(&COMMAS, "\u{e9}\u{1f600},a\n".as_bytes()), [3, 1]);
    }

    #[test]
    fn a_cell_holds_only_what_a_grid_shows_of_a_long_field() {
        let long = "\u{e9}".repeat(SHOWN_CHARACTERS + 5);
        let row = COMMAS.row(0..9, format!("{long},2").as_bytes());
        let text = &row[0].as_ref().unwrap().text;
        assert_eq!(text.chars().count(), SHOWN_CHARACTERS + 1);
        assert!(text.ends_with('…'));
        assert_eq!(
            COMMAS.fields(format!("{long},2").as_bytes()),
            [long.as_str(), "2"]
        );
    }
}
