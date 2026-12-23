//! A table as it is read and not edited (`lay_out_shown`): one an agent said in a conversation.
//!
//! Each column is as wide as what it holds, as a browser sets a table. While its widest cells
//! fit on a line each, the table is only as wide as they are and is not stretched across. When
//! they do not fit, the columns with the most to wrap give up the most room, none going under
//! its longest word, and a column of sentences not under `TIGHT`. A table that does not fit
//! even so keeps columns that read easily (`EASY`) and scrolls across instead, as a code block
//! does: no word is ever broken to make a table fit.
//!
//! A column sits on the side the row under its header says (`Align`). One that says nothing
//! and holds only numbers sits on the right, its header with it, in digits of one width, so
//! the figures line up to be compared. A cell that takes more than one line starts each line
//! from the left.
//!
//! Only its rows are ruled: a line under each but the last, the one under the header darker.
//!
//! A table that is edited on a page keeps equal columns (`PageWriter::put_table`): a column
//! that changed its width under the caret with every letter would move what is being typed.

use super::{cell_runs, fill, frame, Linked, PageWriter, Shown, CELL_DOWN, CELL_LINE, CELL_ROOM};
use crate::board::card::{Font, Mark, Run, Words};
use crate::board::Frame;
use crate::page::inline;
use crate::page::Align;
use crate::theme::Token;
use std::ops::Range;

/// The room between one column's words and the next's, and how far the first and last columns'
/// words are in from the ends of the lines under the rows: as far as a paragraph's are in.
const GAP: f64 = 24.0;
const EDGE: f64 = 2.0;
/// The room kept at a table's right for the buttons that open it as a sheet and copy it, so
/// neither covers the last column's header (`sessions::conversation::layout::sheet_button`).
const BESIDE: f64 = 64.0;
/// The least a column of words that wrap is wide while the table still fits, and the least
/// once it scrolls across anyway.
const TIGHT: f64 = 96.0;
const EASY: f64 = 170.0;
/// Under a table that scrolls across, the room for the bar that shows how far.
const BAR: f64 = 10.0;
/// How dark the line under the header is, as a share of the words' colour. The lines under
/// the other rows are borders (`Token::Border`).
const HEADER_LINE: f64 = 0.28;

/// A table shown and not edited, as laid out.
#[derive(Clone, Debug, PartialEq)]
pub struct TablePlaced {
    pub block: usize,
    /// Its rows, the room at their right for the button that copies it, and under them the
    /// room for the bar when it scrolls across.
    pub ground: Frame,
    /// Where its cells show. Each cell's words are cut to the part of the cell inside this.
    pub shows: Frame,
    /// The marks that draw its cells' words, by their places in `Layout::marks`: a row after
    /// the one above it, each from its first column. Each mark's frame is its cell.
    pub words: Range<usize>,
    /// How far its columns reach past `shows`: it scrolls across that far.
    pub over: f64,
}

/// The part of `cell` inside `shows`, or a frame with no width at the edge of `shows` the cell
/// is past, when none of it is.
pub fn cut(cell: Frame, shows: Frame) -> Frame {
    let left = cell.x.clamp(shows.x, shows.x + shows.width);
    let right = (cell.x + cell.width).clamp(shows.x, shows.x + shows.width);
    frame(left, cell.y, right - left, cell.height)
}

/// The cells of `rows` as a sheet takes them when they are pasted: a row a line, a tab between
/// two cells. Each cell is its words as they read, without the marks that set them (`**`), and
/// with a tab or a line end in it read as a space, so it stays one cell.
pub fn cells_copied(rows: &[Vec<String>]) -> String {
    let cell = |source: &String| -> String {
        let words = inline::parse(source)
            .into_iter()
            .map(|segment| segment.text);
        words.collect::<String>().replace(['\t', '\n', '\r'], " ")
    };
    let row = |cells: &Vec<String>| cells.iter().map(cell).collect::<Vec<_>>().join("\t");
    rows.iter().map(row).collect::<Vec<_>>().join("\n")
}

/// A cell's words, the links among them, and how wide they are on one line.
struct Cell {
    runs: Vec<Run>,
    links: Vec<(usize, String)>,
    wide: f64,
}

/// Words on one line, however long.
fn one_line(runs: Vec<Run>) -> Words {
    Words {
        x: 0.0,
        top: 0.0,
        width: f64::INFINITY,
        wraps: false,
        line_height: CELL_LINE,
        line_font: Font::sans(14.0, Font::REGULAR),
        tab_spaces: 0,
        clip: None,
        runs,
    }
}

/// Whether `space` is room a line may end at: any but the spaces that hold two words together.
fn parts(space: char) -> bool {
    space.is_whitespace() && !matches!(space, '\u{a0}' | '\u{2007}' | '\u{202f}')
}

/// A cell that is empty or says there is nothing to say: it neither makes a column one of
/// numbers nor keeps it from being one.
fn says_nothing(cell: &str) -> bool {
    matches!(
        cell.to_lowercase().as_str(),
        "" | "-" | "–" | "—" | "n/a" | "na" | "none" | "?"
    )
}

/// Whether `cell` is a number as a table writes one: digits with their points, commas and
/// dividers, after a sign or a currency's mark, and before a short unit. `$1,499.00`, `-0.4%`,
/// `12 ms`, `26.04`, `2026-12-20` and `3/4` are; `macOS 27` and `3 files changed` are not.
fn is_number(cell: &str) -> bool {
    let rest = cell.trim_start_matches(|letter: char| "+-−±~≈<>≤≥$€£¥₹( ".contains(letter));
    let digits = rest
        .find(|letter: char| !(letter.is_ascii_digit() || ",.:/-".contains(letter)))
        .unwrap_or(rest.len());
    let (number, unit) = rest.split_at(digits);
    let unit = unit.trim();
    number.starts_with(|letter: char| letter.is_ascii_digit())
        && unit.chars().count() <= 4
        && unit
            .chars()
            .all(|letter| letter.is_alphabetic() || "%‰°µ/)×".contains(letter))
}

/// Whether column `column` of `rows` holds only numbers under its header: at least one, and
/// nothing else but cells that say nothing. The marks around a cell's words (`**1,585**`) are
/// not its words.
fn holds_numbers(rows: &[Vec<String>], column: usize) -> bool {
    let mut cells = rows
        .iter()
        .skip(1)
        .filter_map(|row| row.get(column))
        .map(|cell| cell.trim_matches(|letter: char| "*_`~ ".contains(letter)))
        .filter(|cell| !says_nothing(cell))
        .peekable();
    cells.peek().is_some() && cells.all(is_number)
}

/// The side column `column` sits on: the one its table says, else the right for numbers and
/// the left for words.
fn side(aligns: &[Align], column: usize, numbers: bool) -> Align {
    match aligns.get(column).copied().unwrap_or_default() {
        Align::None if numbers => Align::Right,
        Align::None => Align::Left,
        said => said,
    }
}

/// How wide each column is, in the `room` the columns share: `widest` when every cell fits on
/// one line; else at least `least(TIGHT)`, with the room that is left shared by how much each
/// column still has to wrap; else, when even that does not fit, `least(EASY)`, which reaches
/// past the room.
fn shared(widest: &[f64], least: impl Fn(f64) -> Vec<f64>, room: f64) -> Vec<f64> {
    if widest.iter().sum::<f64>() <= room {
        return widest.to_vec();
    }
    let tight = least(TIGHT);
    let spare = room - tight.iter().sum::<f64>();
    if spare < 0.0 {
        return least(EASY);
    }
    let wants: Vec<f64> = widest
        .iter()
        .zip(&tight)
        .map(|(most, least)| most - least)
        .collect();
    let all: f64 = wants.iter().sum();
    tight
        .iter()
        .zip(&wants)
        .map(|(least, want)| least + (spare * want / all).floor())
        .collect()
}

impl PageWriter<'_, '_, '_, '_> {
    /// Cell `source` of row `row` as it shows, in digits of one width in a column of numbers.
    fn shown_cell(&mut self, source: &str, row: usize, numbers: bool) -> Cell {
        let (mut runs, links) = cell_runs(&inline::parse(source), row);
        if numbers {
            for run in &mut runs {
                let (Run::Words { style, .. } | Run::Space { style, .. }) = run;
                style.font = style.font.tabular();
            }
        }
        let words = one_line(runs);
        let wide = (self.setter.measure)(&words).widest.ceil();
        Cell {
            runs: words.runs,
            links,
            wide,
        }
    }

    /// How wide the longest word of `cell` is: what it is as wide as with each word on a line
    /// of its own. Words with no room between them are one, whatever their faces.
    fn longest_word(&mut self, cell: &Cell) -> f64 {
        let apart = cell
            .runs
            .iter()
            .map(|run| match run {
                Run::Words { text, style } => Run::Words {
                    text: text
                        .chars()
                        .map(|letter| if parts(letter) { '\n' } else { letter })
                        .collect(),
                    style: *style,
                },
                space @ Run::Space { .. } => space.clone(),
            })
            .collect();
        (self.setter.measure)(&one_line(apart)).widest.ceil()
    }

    /// How wide each column of `cells` is, in the `room` they share (`shared`). A column is
    /// never narrower than its longest word, unless that word alone takes half the room; a
    /// column of numbers never narrower than its widest number, so only its header wraps.
    fn column_widths(&mut self, cells: &[Vec<Cell>], numbers: &[bool], room: f64) -> Vec<f64> {
        let widest_of = |rows: &[Vec<Cell>], column: usize| {
            let wide = rows.iter().map(|row| row[column].wide);
            wide.fold(0.0, f64::max)
        };
        let columns = 0..numbers.len();
        let widest: Vec<f64> = columns.clone().map(|at| widest_of(cells, at)).collect();
        if widest.iter().sum::<f64>() <= room {
            return widest;
        }
        let words: Vec<f64> = columns
            .clone()
            .map(|at| {
                let longest = cells.iter().map(|row| self.longest_word(&row[at]));
                longest.fold(0.0, f64::max)
            })
            .collect();
        let body: Vec<f64> = columns.map(|at| widest_of(&cells[1..], at)).collect();
        let least = |floor: f64| -> Vec<f64> {
            (0..numbers.len())
                .map(|at| {
                    let word = words[at].min((room / 2.0).max(floor));
                    let held = if numbers[at] { body[at] } else { floor };
                    word.max(held).min(widest[at])
                })
                .collect()
        };
        shared(&widest, least, room)
    }

    /// How many lines `cell` takes in a column `width` wide.
    fn shown_lines(&mut self, cell: &Cell, width: f64) -> usize {
        if cell.wide <= width {
            return 1;
        }
        let wrapped = Words {
            width,
            wraps: true,
            ..one_line(cell.runs.clone())
        };
        self.setter.lines(&wrapped).max(1)
    }

    /// Table block `index`, shown and not edited (the module's own words say how): `rows` in
    /// columns as wide as what they hold, each on the side `aligns` or its numbers give it.
    pub(super) fn put_shown_table(&mut self, index: usize, rows: &[Vec<String>], aligns: &[Align]) {
        let columns = rows.first().map_or(0, Vec::len);
        if columns == 0 {
            return;
        }
        let numbers: Vec<bool> = (0..columns).map(|at| holds_numbers(rows, at)).collect();
        let cells: Vec<Vec<Cell>> = rows
            .iter()
            .enumerate()
            .map(|(row, said)| {
                let source = |at: usize| said.get(at).map_or("", String::as_str);
                (0..columns)
                    .map(|at| self.shown_cell(source(at), row, numbers[at]))
                    .collect()
            })
            .collect();
        let room = (self.column - BESIDE).max(0.0);
        let between = GAP * (columns - 1) as f64 + EDGE * 2.0;
        let widths = self.column_widths(&cells, &numbers, room - between);
        let lines: Vec<Vec<usize>> = cells
            .iter()
            .map(|row| {
                let cells = row.iter().zip(&widths);
                cells
                    .map(|(cell, width)| self.shown_lines(cell, *width))
                    .collect()
            })
            .collect();
        let heights: Vec<f64> = lines
            .iter()
            .map(|row| row.iter().copied().max().unwrap_or(1) as f64 * CELL_LINE + CELL_ROOM)
            .collect();
        let wide = widths.iter().sum::<f64>() + between;
        // It sits 4 pt down, as a table on a page does.
        let top = self.y + 2.0;
        let shows = frame(self.side, top, wide.min(room), heights.iter().sum());
        self.rule_rows(shows, &heights);
        let sides: Vec<Align> = (0..columns)
            .map(|at| side(aligns, at, numbers[at]))
            .collect();
        let first = self.setter.marks.len();
        let mut y = top;
        for ((row, height), lines) in cells.into_iter().zip(&heights).zip(&lines) {
            let mut x = self.side + EDGE;
            for (at, cell) in row.into_iter().enumerate() {
                let within = frame(x, y, widths[at], *height);
                self.put_shown_cell(cell, (within, shows), (sides[at], lines[at]));
                x += widths[at] + GAP;
            }
            y += height;
        }
        let over = (wide - shows.width).max(0.0).ceil();
        let bar = if over > 0.0 { BAR } else { 0.0 };
        self.layout.tables.push(TablePlaced {
            block: index,
            ground: frame(self.side, top, shows.width + BESIDE, y - top + bar),
            shows,
            words: first..self.setter.marks.len(),
            over,
        });
        // The room under it a table on a page has under its last row's edge.
        self.y = y + bar + 1.0 + 4.0 - 2.0;
    }

    /// The words of `cell` in the frame `within` of a table that shows in `shows`: on `lines`
    /// lines, and on the side `side` of the column when they are one line.
    fn put_shown_cell(
        &mut self,
        cell: Cell,
        (within, shows): (Frame, Frame),
        (side, lines): (Align, usize),
    ) {
        let spare = match lines {
            1 => (within.width - cell.wide).max(0.0),
            _ => 0.0,
        };
        let across = match side {
            Align::Right => spare,
            Align::Center => (spare / 2.0).floor(),
            Align::Left | Align::None => 0.0,
        };
        let mark = self.setter.marks.len();
        let links = cell.links.into_iter();
        self.setter
            .links
            .extend(links.map(|(run, href)| Linked { mark, run, href }));
        let words = Words {
            x: within.x + across,
            top: within.y + CELL_DOWN,
            width: within.width - across,
            // A cell that fits on a line is never wrapped by a rounding of its width.
            wraps: lines > 1,
            clip: Some(cut(within, shows)),
            ..one_line(cell.runs)
        };
        self.setter
            .mark(Mark::PageWords(words), Shown::Always, within);
    }

    /// The line under each row of a table that shows in `shows`, its rows `heights` tall, but
    /// the last: the one under the header darker. They are as wide as the table shows, and
    /// stay where they are while its cells scroll across.
    fn rule_rows(&mut self, shows: Frame, heights: &[f64]) {
        let mut y = shows.y;
        for (row, height) in heights.iter().enumerate().take(heights.len() - 1) {
            y += height;
            let rule = frame(shows.x, y, shows.width, 1.0);
            let ink = match row {
                0 => fill(rule, 0.0, Token::Foreground, HEADER_LINE),
                _ => fill(rule, 0.0, Token::Border, 1.0),
            };
            self.setter.mark(ink, Shown::Always, rule);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::board::card::Measured;
    use crate::page::layout::{lay_out_shown, Layout, PlayerPlaced, Sheet};
    use crate::page::media::ImageShows;
    use crate::page::Page;
    use std::collections::BTreeSet;

    /// How wide each line of `line` is, every letter 7 pt wide: one line, or with a `width`
    /// as many as it takes when a line breaks at a space once it is full, never inside a word.
    fn lines_of(line: &str, width: Option<f64>) -> Vec<f64> {
        let mut lines = vec![0.0_f64];
        for word in line.split(' ') {
            let word = word.chars().count() as f64 * 7.0;
            let last = lines.len() - 1;
            match width {
                Some(width) if lines[last] > 0.0 && lines[last] + 7.0 + word > width => {
                    lines.push(word);
                }
                _ if lines[last] > 0.0 => lines[last] += 7.0 + word,
                _ => lines[last] = word,
            }
        }
        lines
    }

    /// Every letter 7 pt wide, whatever its face (`lines_of`).
    fn sevens(words: &Words) -> Measured {
        let text: String = words
            .runs
            .iter()
            .map(|run| match run {
                Run::Words { text, .. } => text.as_str(),
                Run::Space { .. } => "",
            })
            .collect();
        let width = words.wraps.then_some(words.width);
        let lines: Vec<f64> = text
            .split('\n')
            .filter(|line| !line.is_empty())
            .flat_map(|line| lines_of(line, width))
            .collect();
        Measured {
            lines: lines.len(),
            widest: lines.iter().copied().fold(0.0, f64::max),
        }
    }

    fn shown(text: &str, width: f64) -> Layout {
        let mut next = 0;
        let page = Page::shown(text, &mut || {
            next += 1;
            format!("b{next}")
        });
        let sheet = Sheet {
            title: &page.title,
            blocks: &page.blocks,
            segments: &page.segments,
            numbers: &page.numbers,
            read_only: false,
            language: "en",
            colours: None,
            diagrams: None,
            sources: &BTreeSet::new(),
            writing: None,
        };
        lay_out_shown(
            &sheet,
            width,
            &mut sevens,
            &mut |_, _| ImageShows::Missing(String::new()),
            &mut |_, top, side, _| PlayerPlaced {
                end: top,
                frame: frame(side, top, 0.0, 0.0),
                drawn: false,
            },
        )
    }

    /// The words of each cell of the only table of `laid`, with the cell's frame.
    fn cells(laid: &Layout) -> Vec<(&Words, Frame)> {
        laid.marks[laid.tables[0].words.clone()]
            .iter()
            .map(|(mark, _, within)| match mark {
                Mark::PageWords(words) => (words, *within),
                other => panic!("a cell is words, not {other:?}"),
            })
            .collect()
    }

    fn rules(laid: &Layout) -> Vec<Frame> {
        let fills = laid.marks.iter().filter_map(|(mark, _, frame)| match mark {
            Mark::Fill { .. } => Some(*frame),
            _ => None,
        });
        fills.collect()
    }

    #[test]
    fn a_table_that_fits_is_as_wide_as_its_words_and_is_not_stretched_across() {
        let laid = shown(
            "| # | Name |\n|---|---|\n| 1 | alpha |\n| 2 | be |\n",
            600.0,
        );
        let table = &laid.tables[0];
        let cells = cells(&laid);
        // "#" and "1" are a letter wide, "alpha" five: 7 and 35 pt, 24 pt apart, 2 pt in.
        // It sits 4 pt down, as a table on a page does.
        assert_eq!(cells[0].1, frame(2.0, 4.0, 7.0, 34.0));
        assert_eq!(cells[1].1, frame(2.0 + 7.0 + 24.0, 4.0, 35.0, 34.0));
        assert_eq!(
            table.shows,
            frame(0.0, 4.0, 2.0 + 7.0 + 24.0 + 35.0 + 2.0, 102.0)
        );
        assert_eq!(table.over, 0.0);
        // The button that copies it has its room at the table's right, and no bar is under it.
        assert_eq!(table.ground, frame(0.0, 4.0, 70.0 + BESIDE, 102.0));
        // A line under each row but the last, as wide as the table and no wider.
        assert_eq!(
            rules(&laid),
            [frame(0.0, 38.0, 70.0, 1.0), frame(0.0, 72.0, 70.0, 1.0)]
        );
        // No cell is a field: a table that is read has nothing to type in.
        assert!(laid.slots.is_empty());
        assert_eq!(laid.height, 4.0 + 102.0 + 3.0 + 2.0);
    }

    #[test]
    fn a_column_of_numbers_sits_on_the_right_with_its_header_in_digits_of_one_width() {
        let laid = shown(
            "| Plan | Price |\n|---|---|\n| Starter | $9.00 |\n| Team | **$1,499.00** |\n| Free | n/a |\n",
            600.0,
        );
        let cells = cells(&laid);
        // The column is as wide as "$1,499.00", nine letters; each cell ends at its right.
        let (left, wide) = (2.0 + 49.0 + 24.0, 63.0);
        for (cell, text) in [(1, "Price"), (3, "$9.00"), (5, "$1,499.00"), (7, "n/a")] {
            let (words, within) = cells[cell];
            let width = text.chars().count() as f64 * 7.0;
            assert_eq!((within.x, within.width), (left, wide), "{text}");
            assert_eq!(words.x, left + wide - width, "{text}");
            let Run::Words { style, .. } = &words.runs[0] else {
                panic!("words")
            };
            assert!(style.font.tabular, "{text}");
        }
        // The column of words stays on the left, in the digits its face has.
        let (words, within) = cells[2];
        assert_eq!(words.x, within.x);
        let Run::Words { style, .. } = &words.runs[0] else {
            panic!("words")
        };
        assert!(!style.font.tabular);
    }

    #[test]
    fn a_column_sits_on_the_side_its_table_says_whatever_it_holds() {
        let laid = shown(
            "| Left | Middle | Right |\n|:---|:---:|---:|\n| 1 | a | b |\n",
            600.0,
        );
        let cells = cells(&laid);
        // Numbers the table puts on the left stay there.
        assert_eq!(cells[3].0.x, cells[3].1.x);
        // "a" under "Middle": half of the five letters' room before it.
        assert_eq!(cells[4].0.x, cells[4].1.x + (42.0_f64 - 7.0) / 2.0 - 0.5);
        // "b" under "Right" ends where the column does.
        assert_eq!(cells[5].0.x, cells[5].1.x + 35.0 - 7.0);
    }

    #[test]
    fn what_counts_as_a_number() {
        for number in [
            "1",
            "1,585",
            "$9.00",
            "-0.4%",
            "+11.8%",
            "12 ms",
            "5 GB",
            "26.04",
            "2026-12-20",
            "3/4",
            "€1.200,50",
            "(12)",
            "≤ 3",
            "40°",
            "1.5x",
        ] {
            assert!(is_number(number), "{number}");
        }
        for words in [
            "macOS 27",
            "3 files changed",
            "pass",
            "v1.13.0",
            "#12",
            "",
            "ten",
        ] {
            assert!(!is_number(words), "{words}");
        }
        let rows = |cells: &[&str]| -> Vec<Vec<String>> {
            cells.iter().map(|cell| vec![(*cell).to_owned()]).collect()
        };
        assert!(holds_numbers(
            &rows(&["Rows", "**1,585**", "`236`", "-", ""]),
            0
        ));
        assert!(!holds_numbers(&rows(&["Rows", "12", "many"]), 0));
        // A header alone, or cells that all say nothing, make no column of numbers.
        assert!(!holds_numbers(&rows(&["2026"]), 0));
        assert!(!holds_numbers(&rows(&["Rows", "n/a", "—"]), 0));
    }

    #[test]
    fn columns_too_wide_together_give_room_by_how_much_each_has_to_wrap() {
        let long = "one two three four five six seven eight nine ten eleven twelve thirteen";
        let laid = shown(
            &format!("| # | File | What changed |\n|---|---|---|\n| 1 | `core/page/layout.rs` | {long} |\n"),
            400.0,
        );
        let table = &laid.tables[0];
        let cells = cells(&laid);
        // The numbers and the file's name, one word of 19 letters, keep their widths.
        assert_eq!(cells[3].1.width, 7.0);
        assert_eq!(cells[4].1.width, 19.0 * 7.0);
        // The sentence takes what is left of the 400 pt, less the button's room, and wraps.
        let left = 400.0 - BESIDE - (2.0 + 7.0 + 24.0 + 133.0 + 24.0) - 2.0;
        assert_eq!(cells[5].1.width, left);
        assert!(cells[5].0.wraps);
        assert_eq!(cells[5].0.width, left);
        assert_eq!((table.shows.width, table.over), (336.0, 0.0));
        // Its row is as tall as the sentence's lines.
        let lines = sevens(cells[5].0).lines;
        assert!(lines > 1);
        assert_eq!(cells[5].1.height, lines as f64 * 21.0 + 13.0);
        assert_eq!(cells[3].1.height, cells[5].1.height);
    }

    #[test]
    fn a_table_that_cannot_fit_scrolls_across_and_breaks_no_word() {
        let note = "Render differs by one pixel in the header row";
        let heads = "| System | Build | Unit | Lint | Render | Scroll | Memory | Signing | Notes |";
        let laid = shown(
            &format!(
                "{heads}\n|---|---|---|---|---|---|---|---|---|\n| Windows 11 | pass | pass | pass | fail | pass | pass | pass | {note} |\n"
            ),
            400.0,
        );
        let table = &laid.tables[0];
        let cells = cells(&laid);
        // Every column but the last is as wide as its widest cell: nothing in it wraps.
        for (cell, text) in [(9, "Windows 11"), (6, "Memory"), (7, "Signing")] {
            assert_eq!(cells[cell].1.width, text.chars().count() as f64 * 7.0);
            assert!(!cells[cell].0.wraps, "{text}");
        }
        // The notes keep a width that reads easily, since the table scrolls anyway.
        assert_eq!(cells[17].1.width, 170.0);
        let wide: f64 = cells[..9].iter().map(|cell| cell.1.width).sum::<f64>() + 8.0 * 24.0 + 4.0;
        assert_eq!(table.shows.width, 400.0 - BESIDE);
        assert_eq!(table.over, wide - 336.0);
        // The bar that shows how far it is scrolled has its room under the rows.
        assert_eq!(table.ground.height, table.shows.height + 10.0);
        assert_eq!(table.ground.width, 400.0);
        // A cell past what shows is cut to nothing; one across the edge, to the edge.
        let (last, within) = cells[8];
        assert!(within.x > 336.0);
        assert_eq!(last.clip, Some(frame(336.0, within.y, 0.0, within.height)));
        let across = cells
            .iter()
            .find(|(_, within)| within.x < 336.0 && within.x + within.width > 336.0)
            .expect("a cell across the edge");
        let clip = across.0.clip.expect("cut");
        assert_eq!((clip.x, clip.x + clip.width), (across.1.x, 336.0));
        // The lines under the rows are as wide as what shows, and stay there.
        assert_eq!(rules(&laid), [frame(0.0, 4.0 + 34.0, 336.0, 1.0)]);
    }

    #[test]
    fn a_word_longer_than_half_the_room_may_break_so_one_address_does_not_scroll_a_table() {
        let address = "https://example.com/a/very/long/address/that/goes/on/and/on/and/on";
        let laid = shown(
            &format!("| Where | Why |\n|---|---|\n| {address} | because it is there and so on |\n"),
            400.0,
        );
        assert_eq!(laid.tables[0].over, 0.0);
    }

    #[test]
    fn a_cell_of_a_table_that_is_read_keeps_its_links() {
        let laid = shown(
            "| A | B |\n|---|---|\n| x | see [more](https://x.example) |\n",
            600.0,
        );
        assert_eq!(laid.links.len(), 1);
        let link = &laid.links[0];
        assert_eq!(link.href, "https://x.example");
        assert_eq!(link.mark, laid.tables[0].words.start + 3);
        let (Mark::PageWords(words), ..) = &laid.marks[link.mark] else {
            panic!("words")
        };
        assert!(matches!(&words.runs[link.run], Run::Words { text, .. } if text == "more"));
    }

    #[test]
    fn a_table_is_copied_as_rows_of_cells_without_the_marks_that_set_them() {
        let rows = vec![
            vec!["Name".to_owned(), "Rows".to_owned()],
            vec![
                "**Total**".to_owned(),
                "`1,585` and [more](https://x.example)".to_owned(),
            ],
            vec![String::new(), "a\tb".to_owned()],
        ];
        assert_eq!(
            cells_copied(&rows),
            "Name\tRows\nTotal\t1,585 and more\n\ta b"
        );
    }

    #[test]
    fn a_part_of_a_cell_inside_what_shows_is_what_is_cut() {
        let shows = frame(10.0, 0.0, 100.0, 50.0);
        let cell = |x: f64| frame(x, 5.0, 30.0, 20.0);
        assert_eq!(cut(cell(20.0), shows), cell(20.0));
        assert_eq!(cut(cell(0.0), shows), frame(10.0, 5.0, 20.0, 20.0));
        assert_eq!(cut(cell(100.0), shows), frame(100.0, 5.0, 10.0, 20.0));
        assert_eq!(cut(cell(-50.0), shows), frame(10.0, 5.0, 0.0, 20.0));
        assert_eq!(cut(cell(200.0), shows), frame(110.0, 5.0, 0.0, 20.0));
    }
}
