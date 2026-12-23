//! A long text file's rows. A row is a line of the file, or part of one: a line longer than the
//! file's columns goes on in the rows under it, broken as `source::row_spans` breaks one, so
//! no row is ever long, whatever the file holds.

use super::words::{self, First};
use super::{Kind, Scan};
use crate::source::expand_tabs;
use std::ops::{ControlFlow, Range};

/// The columns a line of source code or a log has before it goes on in the next row. Lines a
/// person wrote are shorter; a minified file or a log's record is broken here.
pub const COLUMNS: usize = 1_000;

/// How a text file's rows are found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Lines {
    /// The most columns a row has.
    pub columns: usize,
    /// The columns a tab stands for.
    pub tab: usize,
}

/// One row of a text file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// The byte of the file the row starts at.
    pub start: u64,
    /// What the row says, its tabs set out as spaces.
    pub shown: String,
    /// The row's bytes, without its line break.
    bytes: Vec<u8>,
    tab: usize,
}

impl Line {
    /// The byte of the file the row's words end at.
    pub fn end(&self) -> u64 {
        self.start + self.bytes.len() as u64
    }

    /// Where each character starts, as a byte of the row and a byte of what is shown, and last
    /// where the row ends in both.
    fn stops(&self) -> Vec<(usize, usize)> {
        let mut stops = Vec::with_capacity(self.bytes.len() + 1);
        let (mut shown, mut column) = (0, 0);
        for (at, character) in words::characters(&self.bytes) {
            stops.push((at, shown));
            if character == '\t' {
                let wide = self.tab - column % self.tab;
                shown += wide;
                column += wide;
            } else {
                shown += character.len_utf8();
                column += 1;
            }
        }
        stops.push((self.bytes.len(), shown));
        stops
    }

    /// The byte of the file nearest byte `shown` of what the row shows.
    pub fn byte_at(&self, shown: usize) -> u64 {
        let nearest = self
            .stops()
            .into_iter()
            .min_by_key(|(_, at)| at.abs_diff(shown))
            .map_or(0, |(at, _)| at);
        self.start + nearest as u64
    }

    /// The byte of what the row shows where byte `at` of the file stands, kept to the row.
    pub fn shown_at(&self, at: u64) -> usize {
        let at = usize::try_from(at.saturating_sub(self.start)).unwrap_or(usize::MAX);
        let stops = self.stops();
        let found = stops.partition_point(|(start, _)| *start < at);
        stops[found.min(stops.len() - 1)].1
    }
}

impl Kind for Lines {
    type Scan = LineScan;
    type Row = Line;

    fn scan(&self, widest: usize) -> LineScan {
        LineScan {
            rule: *self,
            used: 0,
            after_space: None,
            widest,
        }
    }

    fn row(&self, bytes: Range<u64>, held: &[u8]) -> Line {
        let words = held.strip_suffix(b"\n").unwrap_or(held);
        let words = words.strip_suffix(b"\r").unwrap_or(words);
        Line {
            start: bytes.start,
            shown: expand_tabs(&words::text(words), 0, self.tab),
            bytes: words.to_vec(),
            tab: self.tab,
        }
    }
}

/// Finds where rows start. What it holds is of the row it is in.
pub struct LineScan {
    rule: Lines,
    /// The columns used so far.
    used: usize,
    /// Where the row could end, after its last space, and the columns used up to there.
    after_space: Option<(u64, usize)>,
    /// The most columns any row has had.
    widest: usize,
}

impl LineScan {
    fn end_row(&mut self, used: usize) {
        self.widest = self.widest.max(used);
        self.used = 0;
        self.after_space = None;
    }

    /// The length of a line that starts at `rest` and plainly fits a row, its line break left
    /// out: no longer in bytes than the columns, and with no tab. `None` for any other.
    fn short_line(&self, rest: &[u8]) -> Option<usize> {
        let near = &rest[..rest.len().min(self.rule.columns + 1)];
        let length = near.iter().position(|byte| *byte == b'\n')?;
        (!near[..length].contains(&b'\t')).then_some(length)
    }

    /// Takes the next of `rest`, which stands at `at`: a whole line that plainly fits, or a
    /// character, or nothing of one that does not fit the row. Returns the bytes taken, and
    /// where the next row starts when this one ended. `None` when `rest` ends inside a character
    /// and is not the file's `last`.
    fn step(&mut self, at: u64, rest: &[u8], last: bool) -> Option<(usize, Option<u64>)> {
        let short = (self.used == 0).then(|| self.short_line(rest)).flatten();
        if let Some(length) = short {
            self.end_row(count_characters(&rest[..length]));
            return Some((length + 1, Some(at + length as u64 + 1)));
        }
        let (character, length) = match words::first(rest) {
            First::Whole(character, length) => (character, length),
            First::Broken if last => (char::REPLACEMENT_CHARACTER, 1),
            First::Broken => return None,
        };
        let after = at + length as u64;
        let wide = match character {
            '\n' => {
                self.end_row(self.used);
                return Some((length, Some(after)));
            }
            '\r' => 0,
            '\t' => self.rule.tab,
            _ => 1,
        };
        if self.used > 0 && self.used + wide > self.rule.columns {
            return Some((0, Some(self.wrap(at))));
        }
        self.used += wide;
        if character == ' ' {
            self.after_space = Some((after, self.used));
        }
        Some((length, None))
    }

    /// Ends the row before the character at `at`, which does not fit: after the row's last
    /// space, or where the character is. Returns where the next row starts.
    fn wrap(&mut self, at: u64) -> u64 {
        let (start, before) = self.after_space.unwrap_or((at, self.used));
        let carried = self.used - before;
        self.end_row(before);
        self.used = carried;
        start
    }
}

/// How many characters `bytes`, which are whole ones, say (`words::text`).
fn count_characters(bytes: &[u8]) -> usize {
    match std::str::from_utf8(bytes) {
        Ok(text) => text.chars().count(),
        Err(_) => words::characters(bytes).count(),
    }
}

impl Scan for LineScan {
    /// The most columns any row has.
    type Tally = usize;

    fn take(
        &mut self,
        at: u64,
        bytes: &[u8],
        last: bool,
        mut found: impl FnMut(u64) -> ControlFlow<()>,
    ) -> usize {
        let mut index = 0;
        while index < bytes.len() {
            let Some((taken, start)) = self.step(at + index as u64, &bytes[index..], last) else {
                break;
            };
            index += taken;
            if start.is_some_and(|start| found(start).is_break()) {
                break;
            }
        }
        index
    }

    /// Text ends in a row of its own, empty after a line break.
    fn finish(&mut self) -> bool {
        self.end_row(self.used);
        true
    }

    fn tally(&self) -> &usize {
        &self.widest
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::long::test_reads::rows_of;
    use crate::source::{line_spans, row_spans};

    fn starts(text: &str, columns: usize) -> Vec<u64> {
        rows_of(&Lines { columns, tab: 4 }, text.as_bytes())
            .iter()
            .map(|line| line.start)
            .collect()
    }

    #[test]
    fn a_line_is_a_row_as_in_a_file_read_whole() {
        for text in [
            "one\r\ntwo\n\nlast",
            "a\n",
            "\n\n",
            "caf\u{e9}\n\tx\n",
            "\r\n",
        ] {
            let whole: Vec<u64> = line_spans(text)
                .iter()
                .map(|line| line.start as u64)
                .collect();
            assert_eq!(starts(text, COLUMNS), whole, "{text:?}");
        }
        let rows = rows_of(
            &Lines {
                columns: COLUMNS,
                tab: 4,
            },
            b"one\r\n\ttwo\n",
        );
        let shown: Vec<&str> = rows.iter().map(|line| line.shown.as_str()).collect();
        assert_eq!(shown, ["one", "    two", ""]);
    }

    #[test]
    fn a_line_of_bytes_that_are_not_utf_8_is_as_wide_as_it_shows() {
        let kind = Lines {
            columns: COLUMNS,
            tab: 4,
        };
        let line = [&[0x80; 511][..], b"\n"].concat();
        assert_eq!(rows_of(&kind, &line)[0].shown.chars().count(), 511);
        assert_eq!(crate::long::test_reads::tally_of(&kind, &line), 511);
    }

    #[test]
    fn a_long_line_breaks_where_it_does_in_a_file_read_whole() {
        let words = "the quick brown fox jumps over the lazy dog, ".repeat(9);
        let texts = [
            "one two three",
            "abcdefghij",
            "ab\r\n\ncd ef",
            "d\u{e9}j\u{e0} vu \u{65e5}\u{672c}\u{8a9e}\u{65e5}\u{672c}\u{8a9e} end",
            "exactly8\r\nmore",
            words.as_str(),
        ];
        for text in texts {
            for columns in [4, 5, 8, 21] {
                let whole: Vec<u64> = row_spans(text, columns, 4)
                    .iter()
                    .map(|row| row.start as u64)
                    .collect();
                assert_eq!(starts(text, columns), whole, "{text:?} at {columns}");
            }
        }
    }

    #[test]
    fn a_place_in_a_row_maps_to_the_file_and_back() {
        // A tab, "é" as UTF-8, and "é" as Windows-1252, after ten bytes of file.
        let held = b"\ti\xc3\xa9\xe9x\r\n";
        let line = Lines {
            columns: 80,
            tab: 4,
        }
        .row(10..18, held);
        assert_eq!(line.shown, "    i\u{e9}\u{e9}x");
        assert_eq!(line.end(), 16);
        for (at, shown) in [(10, 0), (11, 4), (12, 5), (14, 7), (15, 9), (16, 10)] {
            assert_eq!(line.shown_at(at), shown, "file {at}");
            assert_eq!(line.byte_at(shown), at, "shown {shown}");
        }
        // Inside a tab's spaces, the nearer end of it; past the row's end, its end.
        assert_eq!((line.byte_at(1), line.byte_at(3)), (10, 11));
        assert_eq!((line.shown_at(0), line.shown_at(99)), (0, 10));
    }
}
