//! A file's tables as a phone shows them. Every kind the app shows as a table (delimited text,
//! a workbook, a database, contacts, events, an archive's listing: `sheets`) is sheets of rows
//! of cells, so a device draws them all with one grid and reads none of the formats.

use crate::long::ffi::LongTable;
use crate::sheets::layout::Table;
use crate::sheets::spreadsheet::{Alignment, Cell, Sheet};
use serde::Serialize;
use std::path::Path;
use std::time::Duration;

/// The most rows a device's `rows` is answered with.
pub const ROWS_MOST: usize = 200;

/// The most bytes of rows one message holds, which leaves room in the link's for its other
/// fields, and the most a whole answer comes to, which a phone can hold.
const MESSAGE_ROWS_BYTES: usize = northroom_link::MOST_MESSAGE_BYTES / 4 * 3;
const ANSWER_ROWS_BYTES: usize = 4 * MESSAGE_ROWS_BYTES;

/// How long a device waits for the rows of a long file to be counted: a gigabyte takes a second
/// or two. A file not counted by then is shown as far as it is.
const COUNTING_MOST: Duration = Duration::from_secs(5);

fn is_false(flag: &bool) -> bool {
    !flag
}

/// One sheet without its rows: its name, its columns and how many rows it has.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Head {
    pub name: String,
    /// Each column's header: its letters, or a database table's column name.
    pub columns: Vec<String>,
    /// Each column's width in points, as the computer shows it.
    pub widths: Vec<f64>,
    pub rows: usize,
    /// Where the sheet's charts stand over its cells, in the order they are drawn
    /// (`remote::charts`); absent when it has none.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub charts: Vec<crate::remote::charts::Place>,
}

/// One cell as it is shown.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Shown {
    pub text: String,
    /// `center` or `end`; absent for a cell that sits at the start of its column.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub align: Option<&'static str>,
    #[serde(skip_serializing_if = "is_false")]
    pub bold: bool,
}

impl Shown {
    fn of(cell: &Cell) -> Self {
        Self {
            text: cell.text.clone(),
            align: match cell.alignment {
                Alignment::Start => None,
                Alignment::Center => Some("center"),
                Alignment::End => Some("end"),
            },
            bold: cell.bold,
        }
    }
}

/// A row's cells by column, `None` for an empty one, without the empty cells it ends in.
pub type Row = Vec<Option<Shown>>;

fn head_of(sheet: &Sheet) -> Head {
    Head {
        name: sheet.name.clone(),
        columns: sheet.column_names.clone(),
        widths: sheet.column_widths.clone(),
        rows: sheet.row_count,
        charts: crate::remote::charts::places(sheet),
    }
}

/// The sheets of `table`, or `None` for a file that could not be read.
pub fn heads(table: &Table) -> Option<Vec<Head>> {
    match table {
        Table::Sheets(workbook) | Table::Database(workbook) | Table::Long(workbook) => {
            Some(workbook.sheets.iter().map(head_of).collect())
        }
        Table::Unreadable(_) => None,
    }
}

/// `row` as a device is sent it.
pub fn row_of(row: &[Option<Cell>]) -> Row {
    let filled = row
        .iter()
        .rposition(Option::is_some)
        .map_or(0, |last| last + 1);
    row[..filled]
        .iter()
        .map(|cell| cell.as_ref().map(Shown::of))
        .collect()
}

/// `rows` in pieces of a message each, at least one. A row larger than a message is cut there, and
/// its last cell says so. So is each with more than its share, when all of them are more than an
/// answer holds.
pub fn pieces(rows: Vec<Row>) -> Vec<Vec<Row>> {
    let row_bytes = |row: &Row| row.iter().map(bytes_of).sum::<usize>() + ROW_ENDS_BYTES;
    let share = if rows.iter().map(row_bytes).sum::<usize>() <= ANSWER_ROWS_BYTES {
        MESSAGE_ROWS_BYTES
    } else {
        (ANSWER_ROWS_BYTES / rows.len().max(1)).min(MESSAGE_ROWS_BYTES)
    };
    let mut pieces = vec![Vec::new()];
    let mut filled = 0;
    for mut row in rows {
        let bytes = cut(&mut row, share);
        if filled + bytes > MESSAGE_ROWS_BYTES {
            pieces.push(Vec::new());
            filled = 0;
        }
        filled += bytes;
        if let Some(piece) = pieces.last_mut() {
            piece.push(row);
        }
    }
    pieces
}

/// Cuts `row` where it passes `most_bytes` of a message, and says how many it takes.
fn cut(row: &mut Row, most_bytes: usize) -> usize {
    let cut_short = Some(Shown {
        text: "…".to_owned(),
        align: None,
        bold: false,
    });
    let room = most_bytes.saturating_sub(bytes_of(&cut_short) + ROW_ENDS_BYTES);
    let mut bytes = 0;
    for column in 0..row.len() {
        let cell = bytes_of(&row[column]);
        if bytes + cell > room {
            row.truncate(column);
            row.push(cut_short);
            return most_bytes;
        }
        bytes += cell;
    }
    bytes + ROW_ENDS_BYTES
}

/// The brackets of a row and the comma after it.
const ROW_ENDS_BYTES: usize = 3;

/// What `cell` takes of a message, with the comma after it.
fn bytes_of(cell: &Option<Shown>) -> usize {
    serde_json::to_vec(cell).map_or(0, |cell| cell.len()) + 1
}

/// Up to `count` rows of `sheet` from row `from`, of the rows it holds.
pub fn rows_held(sheet: &Sheet, from: usize, count: usize) -> Vec<Row> {
    let start = from.saturating_sub(sheet.first_row).min(sheet.rows.len());
    let end = start.saturating_add(count).min(sheet.rows.len());
    sheet.rows[start..end]
        .iter()
        .map(|row| row_of(row))
        .collect()
}

/// The file at `path` as a table when its name or contents say it is shown as one, and it is
/// no larger than that kind is read; `None` for any other file.
pub fn read(path: &Path, size_bytes: u64) -> Option<Table> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    if crate::sheets::database::is_database(path) {
        return Some(crate::sheets::database::table(path));
    }
    if crate::sheets::workbook::is_workbook_name(&name) {
        return read_workbook(path, &name, size_bytes);
    }
    if !is_delimited(&name) || size_bytes > crate::workspace::TEXT_PREVIEW_MAX_BYTES {
        return None;
    }
    let text = std::fs::read_to_string(path).ok()?;
    Some(Table::Sheets(crate::sheets::spreadsheet::read(
        &name, &text,
    )))
}

fn is_delimited(name: &str) -> bool {
    crate::workspace::text_form(name) == crate::workspace::TextForm::Table
}

/// The delimited file at `path` when it is too large to read whole: the computer's own view of
/// it reads it the same way. `before` is what was held of it before it changed.
pub fn read_long(path: &Path, before: Option<LongTable>) -> Option<LongTable> {
    let name = path.file_name()?.to_string_lossy();
    if !is_delimited(&name) || !crate::workspace::is_long_text(path) {
        return None;
    }
    let table = before
        .map_or_else(|| LongTable::open(path), |table| table.followed(path))
        .inspect_err(|error| eprintln!("a phone's file was not read as a table: {error}"))
        .ok()?;
    table.long().wait_whole(COUNTING_MOST);
    Some(table)
}

/// A workbook, a contacts or events file, or an archive's listing. An archive lists from its
/// index, however large it is.
fn read_workbook(path: &Path, name: &str, size_bytes: u64) -> Option<Table> {
    let extension = Path::new(name)
        .extension()
        .map(|extension| extension.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    let archive = crate::sheets::archive::is_archive_name(&extension);
    if !archive && size_bytes > crate::sheets::workbook::FILE_MAX_BYTES {
        return None;
    }
    match crate::sheets::workbook::read(path) {
        Ok(workbook) => Some(Table::Sheets(workbook)),
        Err(failure) => {
            eprintln!("a phone's file was not read as a table: {}", failure.0);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(text: &str) -> Option<Cell> {
        Some(Cell {
            text: text.to_owned(),
            alignment: Alignment::Start,
            bold: false,
        })
    }

    #[test]
    fn a_row_past_its_share_of_an_answer_is_cut_and_says_so() {
        let cell = |text: &str| {
            Some(Shown {
                text: text.to_owned(),
                align: None,
                bold: false,
            })
        };
        // One long cell among short rows is no reason to cut anything.
        let long = vec![cell(&"x".repeat(200_000)), cell("after")];
        let mut rows = vec![vec![cell("1")]; 99];
        rows.push(long);
        assert_eq!(super::pieces(rows.clone()), [rows]);
        let wide: Row = vec![cell("1"); 1_000_000];
        let rows = vec![wide.clone(), vec![cell("1"); 3], wide];
        let pieces = pieces(rows);
        let sizes = pieces.iter().map(|piece| {
            let sent = serde_json::to_vec(piece).expect("sent").len();
            assert!(sent <= MESSAGE_ROWS_BYTES + ROW_ENDS_BYTES, "{sent}");
            sent
        });
        assert!(sizes.sum::<usize>() <= ANSWER_ROWS_BYTES);
        let rows: Vec<Row> = pieces.concat();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].last(), Some(&cell("…")));
        assert_eq!(rows[1].len(), 3);
        assert_eq!(super::pieces(Vec::new()), [Vec::<Row>::new()]);
    }

    #[test]
    fn delimited_text_is_one_sheet_read_a_window_of_rows_at_a_time() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Prices.csv");
        std::fs::write(&path, "Coffee,Price\nMorning Tide,46\nLighthouse,53\n").unwrap();
        let table = read(&path, 40).expect("a csv is a table");
        let heads = heads(&table).expect("it was read");
        assert_eq!(heads.len(), 1);
        assert_eq!(heads[0].rows, 3);
        let Table::Sheets(workbook) = &table else {
            panic!("delimited text is read whole");
        };
        let rows = rows_held(&workbook.sheets[0], 1, 1);
        assert_eq!(
            serde_json::to_string(&rows).unwrap(),
            r#"[[{"text":"Morning Tide"},{"text":"46","align":"end"}]]"#
        );
        assert_eq!(rows_held(&workbook.sheets[0], 9, 5), Vec::<Row>::new());
    }

    #[test]
    fn delimited_text_too_large_to_read_whole_is_a_table_read_as_it_is_asked_for() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Prices.csv");
        std::fs::write(&path, "Coffee,Price\nLighthouse,53\n").unwrap();
        assert!(
            read_long(&path, None).is_none(),
            "small enough to read whole"
        );
        let mut text = "Coffee,Price\n".to_owned();
        while text.len() as u64 <= crate::workspace::TEXT_PREVIEW_MAX_BYTES {
            text.push_str("\"Morning, Tide\",46\n");
        }
        text.push_str("Lighthouse,53\n");
        std::fs::write(&path, &text).unwrap();
        assert_eq!(read(&path, text.len() as u64), None);
        let table = read_long(&path, None).expect("a large csv is a table");
        let count = text.lines().count();
        let heads = heads(&table.table()).expect("it was read");
        assert_eq!((heads.len(), heads[0].rows), (1, count));
        let last = table.rows_now(count - 2..count + 5);
        assert_eq!(
            serde_json::to_string(&last.iter().map(|row| row_of(row)).collect::<Vec<_>>()).unwrap(),
            r#"[[{"text":"Morning, Tide"},{"text":"46","align":"end"}],[{"text":"Lighthouse"},{"text":"53","align":"end"}]]"#
        );
        // Written on, it is the same table with more rows.
        std::fs::write(&path, format!("{text}Harbour,51\n")).unwrap();
        let table = read_long(&path, Some(table)).expect("still a table");
        assert_eq!(table.rows_now(count..count + 9).len(), 1);
    }

    #[test]
    fn a_row_is_sent_without_the_empty_cells_it_ends_in() {
        let row = [cell("a"), None, cell("c"), None, None];
        assert_eq!(row_of(&row).len(), 3);
        assert_eq!(row_of(&[None, None]), Row::new());
    }

    #[test]
    fn a_file_that_is_no_table_is_none() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("notes.txt");
        std::fs::write(&path, "a,b").unwrap();
        assert_eq!(read(&path, 3), None);
    }
}
