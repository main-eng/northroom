//! A source file's text as its view types in it (ADR-0015). The view shows each line with its
//! tabs set out as spaces and without its line break; the file keeps the tabs and whichever line
//! breaks it has. This maps between the two, and says what Return and Tab put in a file so that
//! they match what the file already uses. Every change is a `Splice` of the file's bytes.

pub mod ffi;
pub mod fields;

use std::ops::Range;

/// Each line of `text` without its line break. A line ends at a line feed, and a carriage
/// return before it belongs to the break. Text ending in a line break has an empty last line.
pub fn line_spans(text: &str) -> Vec<Range<usize>> {
    let mut spans = Vec::new();
    let mut start = 0;
    for (at, _) in text.match_indices('\n') {
        let end = if text[start..at].ends_with('\r') {
            at - 1
        } else {
            at
        };
        spans.push(start..end);
        start = at + 1;
    }
    spans.push(start..text.len());
    spans
}

/// Each row of `text` when a line longer than `columns` columns is wrapped: a row ends after
/// the last space that fits, or where the columns run out in a word longer than a row. A tab
/// counts as `tab` columns. The rows of a line follow one another with no byte between them.
pub fn row_spans(text: &str, columns: usize, tab: usize) -> Vec<Range<usize>> {
    let columns = columns.max(1);
    let mut rows = Vec::new();
    for line in line_spans(text) {
        wrap_line(text, line, (columns, tab), &mut rows);
    }
    rows
}

/// Adds to `rows` each row of the line `line` of `text` when it is wrapped at `columns`
/// columns, a tab counting as `tab` (`row_spans`).
fn wrap_line(
    text: &str,
    line: Range<usize>,
    (columns, tab): (usize, usize),
    rows: &mut Vec<Range<usize>>,
) {
    let mut start = line.start;
    let mut used = 0;
    // Where the row could end: after its last space.
    let mut after_space = None;
    for (at, character) in text[line.clone()].char_indices() {
        let at = line.start + at;
        let wide = if character == '\t' { tab.max(1) } else { 1 };
        if used + wide > columns && at > start {
            let end = after_space.filter(|end| *end > start).unwrap_or(at);
            rows.push(start..end);
            used = text[end..at].chars().count();
            start = end;
            after_space = None;
        }
        used += wide;
        if character == ' ' {
            after_space = Some(at + 1);
        }
    }
    rows.push(start..line.end);
}

/// The line of `spans` that holds byte `at` of their text; a byte inside a line break belongs
/// to the line the break ends.
pub fn line_of(spans: &[Range<usize>], at: usize) -> usize {
    spans
        .partition_point(|span| span.start <= at)
        .saturating_sub(1)
}

/// The line break `text` uses: its first one, or a line feed when it has none.
pub fn line_break(text: &str) -> &'static str {
    match text.find('\n') {
        Some(at) if text[..at].ends_with('\r') => "\r\n",
        _ => "\n",
    }
}

/// Expands tabs in `part` to spaces, with stops every `tab` columns. `part` starts `column`
/// characters into its line.
pub fn expand_tabs(part: &str, column: usize, tab: usize) -> String {
    let mut set = String::with_capacity(part.len());
    for character in part.chars() {
        if character == '\t' {
            let column = column + set.chars().count();
            set.extend(std::iter::repeat_n(' ', tab - column % tab));
        } else {
            set.push(character);
        }
    }
    set
}

/// Where each character of `line` starts, in the line and in the line as shown with tab stops
/// every `tab` columns, and last where the line ends in both.
fn stops(line: &str, tab: usize) -> Vec<(usize, usize)> {
    let mut stops = Vec::with_capacity(line.len() + 1);
    let (mut shown, mut column) = (0, 0);
    for (at, character) in line.char_indices() {
        stops.push((at, shown));
        let wide = if character == '\t' {
            tab - column % tab
        } else {
            1
        };
        shown += if character == '\t' {
            wide
        } else {
            character.len_utf8()
        };
        column += wide;
    }
    stops.push((line.len(), shown));
    stops
}

/// The byte of `line` as shown (`expand_tabs`) where its byte `at` is.
pub fn shown_at(line: &str, at: usize, tab: usize) -> usize {
    let stops = stops(line, tab);
    let found = stops.partition_point(|(start, _)| *start < at);
    stops[found.min(stops.len() - 1)].1
}

/// The byte of `line` nearest byte `shown` of the line as shown. A place inside a tab's spaces
/// is the nearer end of the tab.
pub fn file_at(line: &str, shown: usize, tab: usize) -> usize {
    stops(line, tab)
        .into_iter()
        .min_by_key(|(_, start)| start.abs_diff(shown))
        .map_or(0, |(at, _)| at)
}

/// The spaces and tabs that start the line holding byte `at` of `text`, up to `at`: what a new
/// line under it starts with.
pub fn indent_at(text: &str, at: usize) -> &str {
    let start = text[..at].rfind('\n').map_or(0, |found| found + 1);
    let line = &text[start..at];
    let end = line
        .find(|character| character != ' ' && character != '\t')
        .unwrap_or(line.len());
    &line[..end]
}

/// What the Tab key puts at byte `at` of `text`: a tab if any line of the file starts with one,
/// else the spaces that reach the next of the stops every `tab` columns.
pub fn tab_at(text: &str, at: usize, tab: usize) -> String {
    if text.starts_with('\t') || text.contains("\n\t") {
        return "\t".to_owned();
    }
    let start = text[..at].rfind('\n').map_or(0, |found| found + 1);
    let column = expand_tabs(&text[start..at], 0, tab).chars().count();
    " ".repeat(tab - column % tab)
}

/// `pasted` with every line break as `text`'s own (`line_break`).
pub fn with_line_breaks_of(text: &str, pasted: &str) -> String {
    pasted.replace("\r\n", "\n").replace('\n', line_break(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_lines_wrap_after_a_space_and_long_words_where_the_columns_end() {
        let rows = |text: &str, columns| -> Vec<String> {
            row_spans(text, columns, 4)
                .into_iter()
                .map(|row| text[row].to_owned())
                .collect()
        };
        assert_eq!(rows("one two three", 8), ["one two ", "three"]);
        assert_eq!(rows("abcdefghij", 4), ["abcd", "efgh", "ij"]);
        assert_eq!(rows("ab\r\n\ncd ef", 5), ["ab", "", "cd ef"]);
        assert_eq!(rows("a\tb c", 5), ["a\t", "b c"]);
        assert_eq!(rows("", 5), [""]);
        // Every byte but the line breaks is in one row, in order.
        let text = "the quick brown fox\njumps over";
        let joined: String = rows(text, 7).concat();
        assert_eq!(joined, text.replace('\n', ""));
    }

    #[test]
    fn lines_leave_out_their_breaks_whichever_kind_they_are() {
        let text = "one\r\ntwo\n\nlast";
        let spans = line_spans(text);
        let lines: Vec<&str> = spans.iter().map(|span| &text[span.clone()]).collect();
        assert_eq!(lines, ["one", "two", "", "last"]);
        assert_eq!(line_spans("a\n"), [0..1, 2..2]);
        assert_eq!(line_spans(""), vec![0..0]);
        // A byte inside a line break belongs to the line it ends.
        let lines: Vec<usize> = [0, 3, 4, 5, 8, 9, 10, 14]
            .iter()
            .map(|at| line_of(&spans, *at))
            .collect();
        assert_eq!(lines, [0, 0, 0, 1, 1, 2, 3, 3]);
        assert_eq!((line_break(text), line_break("a\nb\r\n")), ("\r\n", "\n"));
        assert_eq!(line_break("no break"), "\n");
    }

    #[test]
    fn a_place_maps_between_the_file_and_the_line_as_shown() {
        // "\tié\tx" shown with stops every 4: four spaces, "ié", two spaces, "x".
        let line = "\ti\u{e9}\tx";
        assert_eq!(expand_tabs(line, 0, 4), "    i\u{e9}  x");
        let pairs = [(0, 0), (1, 4), (2, 5), (4, 7), (5, 9), (6, 10)];
        for (at, shown) in pairs {
            assert_eq!(shown_at(line, at, 4), shown, "file {at}");
            assert_eq!(file_at(line, shown, 4), at, "shown {shown}");
        }
        // Inside a tab's spaces, the nearer end of the tab.
        assert_eq!((file_at(line, 1, 4), file_at(line, 3, 4)), (0, 1));
        assert_eq!(file_at(line, 99, 4), 6);
        assert_eq!((shown_at("", 0, 4), file_at("", 3, 4)), (0, 0));
    }

    #[test]
    fn return_and_tab_match_what_the_file_uses() {
        let text = "fn a() {\n    let b = 1;\n\tc\n";
        assert_eq!(indent_at(text, 20), "    ");
        // Only the indentation before the caret counts.
        assert_eq!(indent_at(text, 11), "  ");
        assert_eq!(indent_at(text, 3), "");
        assert_eq!(indent_at(text, 26), "\t");
        assert_eq!(tab_at(text, 3, 4), "\t");
        assert_eq!(tab_at("ab\ncde", 5, 4), "  ");
        assert_eq!(tab_at("ab\ncde", 3, 4), "    ");
        assert_eq!(with_line_breaks_of("a\r\nb", "x\ny\r\nz"), "x\r\ny\r\nz");
        assert_eq!(with_line_breaks_of("a\nb", "x\r\ny"), "x\ny");
    }
}
