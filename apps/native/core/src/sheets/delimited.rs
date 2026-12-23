//! Delimited text (`.csv`, `.tsv`, `.tab`) read with each field's place in the file, so that a
//! cell is changed by replacing that field's bytes and nothing else (ADR-0015). The delimiter
//! comes from the first line and fields split per RFC 4180. A change is refused unless the file
//! reads back with that one cell changed and every other cell as it was.

use crate::splice::Splice;
use std::ops::Range;

const BYTE_ORDER_MARK: char = '\u{feff}';
/// The delimiters a `.csv` may use; a comma wins a tie.
const CSV_DELIMITERS: [char; 3] = [',', ';', '\t'];

/// The delimiter a `.csv` uses: whichever of comma, semicolon and tab appears most often
/// outside quotes on its first line, or a comma on a tie.
pub fn detect_csv_delimiter(text: &str) -> char {
    let mut counts = std::collections::HashMap::new();
    let mut quoted = false;
    for character in text.chars() {
        if character == '"' {
            quoted = !quoted;
        } else if !quoted && (character == '\n' || character == '\r') {
            break;
        } else if !quoted {
            *counts.entry(character).or_insert(0usize) += 1;
        }
    }
    let count = |delimiter: &char| counts.get(delimiter).copied().unwrap_or(0);
    let mut best = CSV_DELIMITERS[0];
    for candidate in CSV_DELIMITERS {
        if count(&candidate) > count(&best) {
            best = candidate;
        }
    }
    best
}

/// The delimiter of the delimited file named `name` holding `text`: a tab for `.tsv` and
/// `.tab`, and for `.csv` whatever its first line uses.
pub fn delimiter_of(name: &str, text: &str) -> char {
    let extension = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if super::spreadsheet::is_tab_separated(&extension) {
        '\t'
    } else {
        detect_csv_delimiter(text)
    }
}

/// One field: what it says, and the bytes of the file that say it, quotes included.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub text: String,
    pub span: Range<usize>,
}

/// One row: its fields, and where its line ends (at its line break, or at the end of the file).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub fields: Vec<Field>,
    pub end: usize,
}

/// Reader state: the rows so far, the current row and field, where the field began, whether it
/// is inside quotes, and whether the current row has begun.
#[derive(Default)]
struct Reader {
    rows: Vec<Row>,
    fields: Vec<Field>,
    text: String,
    from: usize,
    quoted: bool,
    started: bool,
}

impl Reader {
    fn end_field(&mut self, at: usize) {
        self.fields.push(Field {
            text: std::mem::take(&mut self.text),
            span: self.from..at,
        });
    }

    fn end_row(&mut self, at: usize) {
        self.end_field(at);
        self.rows.push(Row {
            fields: std::mem::take(&mut self.fields),
            end: at,
        });
    }

    /// Takes `character` inside quotes, with `next` after it. Whether `next` is taken with it:
    /// the second of two doubled quotes.
    fn take_quoted(&mut self, character: char, next: Option<char>) -> bool {
        match (character, next) {
            ('"', Some('"')) => {
                self.text.push('"');
                return true;
            }
            ('"', _) => self.quoted = false,
            _ => self.text.push(character),
        }
        false
    }

    /// Takes `character` outside quotes, with `next` after it, where `span` is its bytes in
    /// the file. Whether `next` is taken with it: the LF of a CRLF.
    fn take_plain(
        &mut self,
        (character, next): (char, Option<char>),
        delimiter: char,
        span: Range<usize>,
    ) -> bool {
        let (at, after) = (span.start, span.end);
        if character == '"' && self.text.is_empty() {
            self.quoted = true;
            self.started = true;
        } else if character == delimiter {
            self.end_field(at);
            self.from = after;
            self.started = true;
        } else if character == '\n' || character == '\r' {
            self.end_row(at);
            self.started = false;
            self.from = after;
            if character == '\r' && next == Some('\n') {
                self.from = after + 1;
                return true;
            }
        } else {
            self.text.push(character);
            self.started = true;
        }
        false
    }
}

/// The rows of delimited text with their places in it: a quoted field may hold the delimiter,
/// line breaks and doubled quotes; lines end in LF, CRLF or CR; a final line break adds no empty
/// row; a byte order mark belongs to no field.
pub fn rows(text: &str, delimiter: char) -> Vec<Row> {
    let start = if text.starts_with(BYTE_ORDER_MARK) {
        BYTE_ORDER_MARK.len_utf8()
    } else {
        0
    };
    let mut reader = Reader {
        from: start,
        ..Reader::default()
    };
    let mut characters = text[start..].char_indices().peekable();
    while let Some((offset, character)) = characters.next() {
        let at = start + offset;
        let after = at + character.len_utf8();
        let next = characters.peek().map(|&(_, next)| next);
        let skips_next = if reader.quoted {
            reader.take_quoted(character, next)
        } else {
            reader.take_plain((character, next), delimiter, at..after)
        };
        if skips_next {
            characters.next();
        }
    }
    if reader.started {
        reader.end_row(text.len());
    }
    reader.rows
}

/// What each field of delimited text says, by row.
pub fn parse_delimited(text: &str, delimiter: char) -> Vec<Vec<String>> {
    rows(text, delimiter)
        .into_iter()
        .map(|row| row.fields.into_iter().map(|field| field.text).collect())
        .collect()
}

/// `value` as a field's bytes. It is quoted when it has to be (it holds a quote, a line break
/// or anything a `.csv` could take for its delimiter) or when `quoted` asks for it.
fn written(value: &str, delimiter: char, quoted: bool) -> String {
    let needs_quotes = value.contains(|character: char| {
        matches!(character, '"' | '\r' | '\n')
            || character == delimiter
            || CSV_DELIMITERS.contains(&character)
    });
    if quoted || needs_quotes {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_owned()
    }
}

/// `rows` as the text of a `.csv`: a comma between two fields, a line end after each row.
pub fn csv<Field: AsRef<str>>(rows: &[Vec<Field>]) -> String {
    let mut text = String::new();
    for row in rows {
        let fields: Vec<String> = row
            .iter()
            .map(|field| written(field.as_ref(), ',', false))
            .collect();
        text.push_str(&fields.join(","));
        text.push('\n');
    }
    text
}

/// Whether `after`, the text of the file named `name`, reads as `before` did with the cell at
/// `row`, `column` saying `value`: the same rows, each as wide as it was (the changed one
/// reaching its cell), and every other field saying what it said.
fn changes_one_cell(
    before: &[Row],
    after: &str,
    name: &str,
    (row, column): (usize, usize),
    value: &str,
) -> bool {
    let read = rows(after, delimiter_of(name, after));
    read.len() == before.len()
        && before.iter().zip(&read).enumerate().all(|(index, pair)| {
            let (was, now) = pair;
            let width = if index == row {
                was.fields.len().max(column + 1)
            } else {
                was.fields.len()
            };
            now.fields.len() == width
                && now.fields.iter().enumerate().all(|(at, field)| {
                    if index == row && at == column {
                        field.text == value
                    } else {
                        was.fields.get(at).map_or("", |was| was.text.as_str()) == field.text
                    }
                })
        })
}

/// The replacement that makes the cell at `row`, `column` of the delimited file named `name`,
/// holding `text`, say `value`. A field keeps its quotes if it had them; a cell past the end of a
/// short row gets the delimiters that reach it. `None` when the cell already says `value`, when
/// it is outside the file's rows or past its widest row, or when the file would not read back
/// with only that cell changed.
pub fn set_field(name: &str, text: &str, row: usize, column: usize, value: &str) -> Option<Splice> {
    let delimiter = delimiter_of(name, text);
    let read = rows(text, delimiter);
    let widest = read.iter().map(|row| row.fields.len()).max()?;
    let held = read.get(row)?;
    if column >= widest {
        return None;
    }
    let splice = match held.fields.get(column) {
        Some(field) if field.text == value => return None,
        Some(field) => {
            let raw = &text[field.span.clone()];
            // A last line of one empty field, with no line break after it, is no row at all.
            let would_vanish = value.is_empty() && held.fields.len() == 1 && held.end == text.len();
            Splice {
                at: field.span.start,
                removed: raw.to_owned(),
                inserted: written(value, delimiter, raw.starts_with('"') || would_vanish),
            }
        }
        None if value.is_empty() => return None,
        None => {
            let missing = column + 1 - held.fields.len();
            Splice {
                at: held.end,
                removed: String::new(),
                inserted: format!(
                    "{}{}",
                    delimiter.to_string().repeat(missing),
                    written(value, delimiter, false)
                ),
            }
        }
    };
    let after = splice.applied(text)?;
    changes_one_cell(&read, &after, name, (row, column), value).then_some(splice)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `text` after the cell at `row`, `column` is set to `value`.
    fn set(name: &str, text: &str, row: usize, column: usize, value: &str) -> Option<String> {
        set_field(name, text, row, column, value).and_then(|splice| splice.applied(text))
    }

    #[test]
    fn a_field_knows_its_bytes_and_a_row_where_its_line_ends() {
        let text = "\u{feff}a,\"b,\"\"c\"\r\nd\n";
        let read = rows(text, ',');
        let spans: Vec<Vec<&str>> = read
            .iter()
            .map(|row| {
                row.fields
                    .iter()
                    .map(|field| &text[field.span.clone()])
                    .collect()
            })
            .collect();
        assert_eq!(spans, [vec!["a", "\"b,\"\"c\""], vec!["d"]]);
        assert_eq!(read[0].fields[1].text, "b,\"c");
        assert_eq!(&text[read[0].end..], "\r\nd\n");
        assert_eq!(&text[read[1].end..], "\n");
    }

    #[test]
    fn a_change_replaces_one_field_and_leaves_every_other_byte() {
        // Line endings, the byte order mark, spacing and other fields' quotes all stay.
        let text = "\u{feff}name, note\r\n\"alpha\",1\r\nbeta,\"2\"";
        assert_eq!(
            set("a.csv", text, 1, 1, "10").as_deref(),
            Some("\u{feff}name, note\r\n\"alpha\",10\r\nbeta,\"2\"")
        );
        // A field keeps its quotes, and gets them when its new text needs them.
        assert_eq!(
            set("a.csv", text, 1, 0, "gamma").as_deref(),
            Some("\u{feff}name, note\r\n\"gamma\",1\r\nbeta,\"2\"")
        );
        assert_eq!(
            set("a.csv", "a,b\nc,d\n", 1, 0, "say \"hi\", twice").as_deref(),
            Some("a,b\n\"say \"\"hi\"\", twice\",d\n")
        );
        assert_eq!(
            set("a.tsv", "a\tb\n", 0, 1, "x,y").as_deref(),
            Some("a\t\"x,y\"\n")
        );
        assert_eq!(set("a.csv", "a,b\n", 0, 0, "").as_deref(), Some(",b\n"));
    }

    #[test]
    fn a_cell_past_a_short_row_gets_the_delimiters_that_reach_it() {
        let text = "a;b;c\nd\ne;f;g\n";
        assert_eq!(
            set("a.csv", text, 1, 2, "x").as_deref(),
            Some("a;b;c\nd;;x\ne;f;g\n")
        );
        // Emptying a cell that is not there changes nothing.
        assert_eq!(set_field("a.csv", text, 1, 2, ""), None);
    }

    #[test]
    fn a_change_that_is_none_or_reaches_outside_the_table_is_refused() {
        let text = "a,b\nc,d\n";
        assert_eq!(set_field("a.csv", text, 0, 0, "a"), None);
        assert_eq!(set_field("a.csv", text, 2, 0, "x"), None);
        assert_eq!(set_field("a.csv", text, 0, 2, "x"), None);
        assert_eq!(set_field("a.csv", "", 0, 0, "x"), None);
    }

    #[test]
    fn a_change_never_moves_the_delimiter_or_loses_a_row() {
        // More commas than semicolons on the first line would make the file comma-separated.
        assert_eq!(
            set("a.csv", "a;b\n1;2\n", 0, 0, "x,y,z").as_deref(),
            Some("\"x,y,z\";b\n1;2\n")
        );
        // A last line emptied with no line break after it would not be read as a row.
        assert_eq!(set("a.csv", "a\nb", 1, 0, "").as_deref(), Some("a\n\"\""));
        // A short row ending inside an open quote cannot be reached past: refused.
        assert_eq!(set_field("a.csv", "a,b,c\n\"d", 1, 2, "x"), None);
    }

    /// Checks that `text`, which reads as `before`, reads with only the cell at `row`,
    /// `column` changed once that cell is set to `value`. A refused change is passed over.
    fn check_change(
        text: &str,
        before: &[Vec<String>],
        (row, column): (usize, usize),
        value: &str,
    ) {
        let Some(after) = set("a.csv", text, row, column, value) else {
            return;
        };
        let mut expected = before.to_vec();
        if expected[row].len() <= column {
            expected[row].resize(column + 1, String::new());
        }
        expected[row][column] = value.to_owned();
        assert_eq!(
            parse_delimited(&after, ','),
            expected,
            "{row} {column} {value:?}"
        );
    }

    #[test]
    fn every_cell_of_a_file_can_be_changed_alone() {
        let text = "h1,\"h,2\",h3\r\n1,,\"three\nlines\"\r\n\r\nlast";
        let before = parse_delimited(text, ',');
        for row in 0..before.len() {
            for column in 0..3 {
                for value in ["", "x", "a,b", "\"q\"", " spaced ", "two\nlines"] {
                    check_change(text, &before, (row, column), value);
                }
            }
        }
    }

    #[test]
    fn a_change_taken_back_puts_the_bytes_back_exactly() {
        let text = "a,b\nc,d\n";
        let mut history = crate::splice::History::default();
        let first = set_field("a.csv", text, 0, 0, "x,y").unwrap();
        let once = first.applied(text).unwrap();
        history.record(first, (0, 0));
        let second = set_field("a.csv", &once, 1, 1, "z").unwrap();
        let twice = second.applied(&once).unwrap();
        history.record(second, (1, 1));
        assert_eq!(twice, "\"x,y\",b\nc,z\n");
        let (back, _, cell) = history.undo(&twice).unwrap();
        assert_eq!((back.as_str(), cell), (once.as_str(), (1, 1)));
        let (back, _, cell) = history.undo(&once).unwrap();
        assert_eq!((back.as_str(), cell), (text, (0, 0)));
    }
}
