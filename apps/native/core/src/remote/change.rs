//! The changes a device asks for, made as the views here make them (ADR-0015): a cell of a
//! table, a run of a document or a slide, a field of a PDF's form, the text a file holds about
//! itself, and a picture's or a film's quarter turn. Each works on the file at a path and
//! gives the file to write, so a device changes a file by the same code the computer does and
//! reads none of the formats.

use crate::deck::{Kind, Origin};
use crate::pdf::forms::Value;
use crate::sheets::layout::Table;
use crate::sheets::{database, delimited, directory, workbook, workbook_edit, xls};
use serde::Serialize;
use std::path::Path;

/// Why a file did not take a change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Why {
    /// The file cannot hold that there, or already says it.
    Value,
    /// A formula that reads the cell cannot be worked out here.
    Formula,
    /// A formula works the cell out.
    FormulaCell,
    /// The file keeps text the length it had (an Office 97–2003 document).
    SameLength,
    /// The file has room only for a title as long as the one it had.
    NoRoom,
    /// The file is too large to write again for one change (`long`).
    TooLarge,
}

/// What a change leaves to write.
#[derive(Debug, PartialEq, Eq)]
pub enum Made {
    /// The file, whole.
    File(Vec<u8>),
    /// The file of this name inside the package folder, whole.
    Within(&'static str, Vec<u8>),
    /// Nothing: the change was written where the file lies.
    Written,
}

/// A change to one file.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Cell {
        at: CellAt,
        text: String,
    },
    Run {
        run: Origin,
        text: String,
    },
    Field {
        page: usize,
        field: usize,
        value: Value,
    },
    /// The text the file holds about itself (`held`), all of it.
    Held {
        text: String,
    },
    Turn {
        clockwise: bool,
    },
}

/// A cell of a table: its sheet, row and column, each from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellAt {
    pub sheet: usize,
    pub row: usize,
    pub column: usize,
}

/// How a table's cells are changed.
#[derive(Clone, Copy)]
enum Held {
    Delimited,
    Workbook,
    OpenSheet,
    Legacy,
    Archive,
    Directory,
    Database,
}

/// How the cells of the table at `path` are changed, as the table's view here chooses
/// (`sheets::ffi`); `None` for a table that takes no change.
fn held(path: &Path) -> Option<Held> {
    if database::is_database(path) {
        return Some(Held::Database);
    }
    let name = path.file_name()?.to_string_lossy();
    if workbook::is_workbook_name(&name) {
        let extension = workbook::extension_of(path).unwrap_or_default();
        return match extension.as_str() {
            "ods" => Some(Held::OpenSheet),
            "xls" => Some(Held::Legacy),
            "xlsx" | "xlsm" => std::fs::read(path)
                .is_ok_and(|bytes| workbook_edit::takes_changes(&bytes))
                .then_some(Held::Workbook),
            other if directory::is_directory_name(other) => Some(Held::Directory),
            other if crate::sheets::archive::is_archive_name(other) => Some(Held::Archive),
            _ => None,
        };
    }
    (crate::workspace::text_form(&name) == crate::workspace::TextForm::Table)
        .then_some(Held::Delimited)
}

/// Where the text of a cell of the OpenDocument spreadsheet `bytes` stands, when it can be
/// typed over.
fn open_sheet_place(bytes: &[u8], at: CellAt) -> Option<Origin> {
    let archive = crate::package::ZipArchive::open(bytes).ok()?;
    let place =
        crate::sheets::opendocument::text_cell_place(&archive, at.sheet, at.row, at.column)?;
    Some(Origin {
        part: "content.xml".into(),
        at: place,
    })
}

/// What the cell `at` of `table`, read from the file at `path`, shows; empty for an empty
/// cell, `None` when the table has no such cell.
fn shown(table: &Table, at: CellAt) -> Option<String> {
    let sheet = table.sheets().get(at.sheet)?;
    crate::sheets::layout::chosen(sheet, at.row, at.column, &mut crate::text::typeset::width)?;
    let cell = at
        .row
        .checked_sub(sheet.first_row)
        .and_then(|held| sheet.rows.get(held))
        .and_then(|cells| cells.get(at.column))
        .and_then(Option::as_ref);
    Some(cell.map_or_else(String::new, |cell| cell.text.clone()))
}

/// What the cell `at` of the table at `path` is typed over: what it says, or for a workbook's
/// number the number as the file holds it. `Err` says why the cell takes no change.
pub fn cell_text(path: &Path, table: &Table, at: CellAt) -> Result<String, Why> {
    if matches!(table, Table::Long(_)) {
        return Err(Why::TooLarge);
    }
    let held = held(path).ok_or(Why::Value)?;
    let shown = shown(table, at).ok_or(Why::Value)?;
    let CellAt { sheet, row, column } = at;
    let read = || std::fs::read(path).ok();
    let said = match held {
        Held::Database => database::edit::cell_text(path, sheet, row, column),
        Held::Delimited => (sheet == 0).then_some(shown),
        Held::Workbook => {
            let bytes = read().ok_or(Why::Value)?;
            let said = workbook_edit::cell_text(&bytes, sheet, row, column, &shown);
            return said.map_err(|refused| match refused {
                workbook_edit::Refused::Formula => Why::FormulaCell,
                workbook_edit::Refused::Value | workbook_edit::Refused::Long => Why::Value,
            });
        }
        Held::OpenSheet => read().and_then(|bytes| {
            let place = open_sheet_place(&bytes, at)?;
            crate::deck::edit::run_text(&bytes, &place)
        }),
        Held::Legacy => read().and_then(|bytes| xls::cell_number(&bytes, sheet, row, column)),
        // A file's name is its first cell; its size and date are what the archive holds.
        Held::Archive => (column == 0).then_some(shown),
        Held::Directory => directory_text(path).and_then(|(extension, text)| {
            directory::takes_change(&extension, &text, row, column).then_some(shown)
        }),
    };
    said.ok_or(Why::Value)
}

/// The extension and text of the contacts or events file at `path`.
fn directory_text(path: &Path) -> Option<(String, String)> {
    let extension = workbook::extension_of(path)?;
    let text = String::from_utf8(std::fs::read(path).ok()?).ok()?;
    Some((extension, text))
}

/// The table at `path` with its cell `at` saying `value`.
fn with_cell(path: &Path, table: &Table, at: CellAt, value: &str) -> Result<Made, Why> {
    let said = cell_text(path, table, at)?;
    let CellAt { sheet, row, column } = at;
    let held = held(path).ok_or(Why::Value)?;
    if matches!(held, Held::Database) {
        return database::edit::set_cell(path, sheet, row, column, value)
            .map(|_| Made::Written)
            .ok_or(Why::Value);
    }
    let bytes = std::fs::read(path).ok().ok_or(Why::Value)?;
    let text = || std::str::from_utf8(&bytes).ok();
    let file = match held {
        Held::Delimited => text().and_then(|text| {
            let name = path.file_name()?.to_string_lossy();
            let splice = delimited::set_field(&name, text, row, column, value)?;
            Some(splice.applied(text)?.into_bytes())
        }),
        Held::Workbook => {
            let change = workbook_edit::set_cell(&bytes, sheet, row, column, value);
            return change
                .map(|change| Made::File(change.file))
                .map_err(|refused| match refused {
                    workbook_edit::Refused::Value => Why::Value,
                    workbook_edit::Refused::Formula => Why::Formula,
                    workbook_edit::Refused::Long => Why::TooLarge,
                });
        }
        Held::OpenSheet => open_sheet_place(&bytes, at)
            .and_then(|place| crate::deck::edit::set_run_text(&bytes, &place, value))
            .map(|change| change.file),
        Held::Legacy => xls::set_number(&bytes, sheet, row, column, value)
            .and_then(|patch| patch.applied(&bytes)),
        Held::Archive => crate::package::with_entry_renamed(&bytes, &said, value).ok(),
        Held::Directory => text().and_then(|text| {
            let extension = workbook::extension_of(path)?;
            let splice = directory::set_cell(&extension, text, row, column, value)?;
            Some(splice.applied(text)?.into_bytes())
        }),
        Held::Database => None,
    };
    file.map(Made::File).ok_or(Why::Value)
}

/// The kind of pages the file at `path` is drawn as, when a run of its text can be changed.
fn kind_with_runs(path: &Path) -> Option<Kind> {
    let kind = Kind::of_name(&path.file_name()?.to_string_lossy())?;
    (kind.claims(path) && crate::deck::ffi::holds_runs(kind)).then_some(kind)
}

/// Whether a run of text on the pages of the file at `path` can be changed.
pub fn holds_runs(path: &Path) -> bool {
    kind_with_runs(path).is_some()
}

/// What the run at `run` of the file at `path` says, as it is typed over.
pub fn run_text(path: &Path, run: &Origin) -> Option<String> {
    let kind = kind_with_runs(path)?;
    let (_, file) = crate::deck::ffi::text_file(path.to_path_buf());
    crate::deck::ffi::run_said(kind, &std::fs::read(file).ok()?, run)
}

/// The file at `path` with its run at `run` saying `text`.
fn with_run(path: &Path, run: &Origin, text: &str) -> Result<Made, Why> {
    let kind = kind_with_runs(path).ok_or(Why::Value)?;
    let (within, file) = crate::deck::ffi::text_file(path.to_path_buf());
    let bytes = std::fs::read(file).ok().ok_or(Why::Value)?;
    let why = if crate::deck::ffi::writes_over(kind) {
        Why::SameLength
    } else {
        Why::Value
    };
    let changed = crate::deck::ffi::with_run_said(kind, &bytes, run, text).ok_or(why)?;
    Ok(match within {
        Some(name) => Made::Within(name, changed),
        None => Made::File(changed),
    })
}

/// A run as a device names it: where it stands in its part, then the part
/// (`120-134:word/document.xml`).
pub fn run_name(run: &Origin) -> String {
    format!("{}-{}:{}", run.at.start, run.at.end, run.part)
}

/// The run a device named (`run_name`).
pub fn run_named(name: &str) -> Option<Origin> {
    let (at, part) = name.split_once(':')?;
    let (start, end) = at.split_once('-')?;
    let (start, end) = (start.parse().ok()?, end.parse().ok()?);
    (start <= end).then(|| Origin {
        part: part.into(),
        at: start..end,
    })
}

/// A field of a PDF's form as a device shows it: which of its page's it is, where it shows on
/// the page laid out as wide as was asked, and what it holds.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Field {
    pub field: usize,
    /// Left, top, width and height.
    pub frame: [f64; 4],
    /// What a text field says.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Whether a check box is ticked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
    /// The size a text field sets its text at.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
}

/// The fields of page `page` of the PDF at `path` that can be filled in, placed for the page
/// drawn `zoom` times its size. Empty for any other file.
pub fn fields(path: &Path, page: usize, zoom: f64) -> Vec<Field> {
    let pdf = path
        .file_name()
        .and_then(|name| Kind::of_name(&name.to_string_lossy()))
        == Some(Kind::Pdf);
    if !pdf {
        return Vec::new();
    }
    let password = crate::pdf::passwords::of(path);
    let found = crate::deck::read_bytes(path)
        .ok()
        .and_then(|bytes| crate::pdf::forms::page_fields(bytes, password.as_deref(), page).ok())
        .unwrap_or_default();
    let scaled = |length: f64| (length * zoom * 100.0).round() / 100.0;
    found
        .into_iter()
        .enumerate()
        .map(|(field, held)| {
            let frame = held.frame;
            let (text, checked) = match held.value {
                Value::Text(text) => (Some(text), None),
                Value::Checked(checked) => (None, Some(checked)),
            };
            Field {
                field,
                frame: [frame.x, frame.y, frame.width, frame.height].map(scaled),
                text,
                checked,
                size: held.text_size.map(scaled),
            }
        })
        .collect()
}

/// The PDF at `path` with field `field` of page `page` holding `value`.
fn with_field(path: &Path, page: usize, field: usize, value: &Value) -> Result<Made, Why> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| crate::pdf::forms::with_field_set(&bytes, page, field, value))
        .map(Made::File)
        .ok_or(Why::Value)
}

/// Whether the file at `path` is shown by a view of its own rather than as its text: an HTML
/// page, a picture drawn from text (SVG), delimited text, a 3D model written as text, contacts
/// and events, and every file that is not text. View ▸ Show Source shows such a file another way
/// (`ffi::opened_as_text`); a file shown as its text has no other way to be shown.
pub fn has_own_view(path: &Path) -> bool {
    use crate::workspace::{read_file, text_form, FileRead, TextForm};
    let Some(name) = path.file_name().map(|name| name.to_string_lossy()) else {
        return false;
    };
    let plain = matches!(read_file(path), FileRead::Text(_) | FileRead::Long)
        && text_form(&name) != TextForm::Table
        && crate::deck::Kind::of_name(&name).is_none();
    !plain
}

/// Whether the file at `path` is text with a view of its own, which a device shows as its
/// source as the computer does by View ▸ Show Source: read with `read` and written whole with
/// `write`. What a file that is not text holds as text is `held_text`'s.
pub fn shows_source(path: &Path) -> bool {
    has_own_view(path) && crate::workspace::read_raw_text(path).is_some()
}

/// The text the file at `path` holds that is typed in though the file is not text (a sound's
/// tags, a font's names, a film's title, a model's notes, an Apple document's words:
/// `ffi::HoldsText`), and whether it is labelled lines, a fact of the file a line.
pub fn held_text(path: &Path) -> Option<(String, bool)> {
    let (holds, bytes) = crate::ffi::HoldsText::of(path)?;
    let text = holds
        .text(&bytes)
        .filter(|text| text.len() as u64 <= crate::workspace::TEXT_PREVIEW_MAX_BYTES)?;
    Some((text, holds.labelled()))
}

/// The file at `path` holding `text` in place of the text it held (`held_text`).
fn with_held_text(path: &Path, text: &str) -> Result<Made, Why> {
    let (holds, bytes) = crate::ffi::HoldsText::of(path).ok_or(Why::Value)?;
    let why = if matches!(holds, crate::ffi::HoldsText::FilmTitle) {
        Why::NoRoom
    } else {
        Why::Value
    };
    if holds.text(&bytes).as_deref() == Some(text) {
        return Err(Why::Value);
    }
    holds.with_text(&bytes, text).map(Made::File).ok_or(why)
}

/// The picture or film at `path` turned a quarter turn (`turn`).
fn turned(path: &Path, clockwise: bool) -> Result<Made, Why> {
    use crate::turn::Turns;
    let name = path.file_name().ok_or(Why::Value)?.to_string_lossy();
    let turns = Turns::of_name(&name).ok_or(Why::Value)?;
    if turns == Turns::Film {
        return crate::turn::turn_film(path, clockwise)
            .then_some(Made::Written)
            .ok_or(Why::Value);
    }
    std::fs::read(path)
        .ok()
        .and_then(|bytes| turns.picture_turned(&bytes, clockwise))
        .map(Made::File)
        .ok_or(Why::Value)
}

/// What `change` leaves to write of the file at `path`. `table` reads the file as a table,
/// and is asked only for a change to a cell.
pub fn made(
    path: &Path,
    change: &Change,
    table: impl FnOnce() -> Option<std::sync::Arc<Table>>,
) -> Result<Made, Why> {
    match change {
        Change::Cell { at, text } => {
            let table = table().ok_or(Why::Value)?;
            with_cell(path, &table, *at, text)
        }
        Change::Run { run, text } => with_run(path, run, text),
        Change::Field { page, field, value } => with_field(path, *page, *field, value),
        Change::Held { text } => with_held_text(path, text),
        Change::Turn { clockwise } => turned(path, *clockwise),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn table_at(path: &Path) -> Option<Arc<Table>> {
        let size = std::fs::metadata(path).ok()?.len();
        crate::remote::tables::read(path, size).map(Arc::new)
    }

    fn cell(sheet: usize, row: usize, column: usize) -> CellAt {
        CellAt { sheet, row, column }
    }

    #[test]
    fn a_cell_of_delimited_text_is_typed_over_and_the_rest_keeps_its_bytes() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Prices.csv");
        std::fs::write(&path, "Coffee,Price\r\n\"Morning, Tide\",46\r\n").unwrap();
        let table = table_at(&path).expect("a table");
        assert_eq!(cell_text(&path, &table, cell(0, 1, 1)).as_deref(), Ok("46"));
        assert_eq!(cell_text(&path, &table, cell(0, 9, 0)), Err(Why::Value));
        let change = Change::Cell {
            at: cell(0, 1, 1),
            text: "53".into(),
        };
        let made = made(&path, &change, || table_at(&path)).expect("changed");
        assert_eq!(
            made,
            Made::File(b"Coffee,Price\r\n\"Morning, Tide\",53\r\n".to_vec())
        );
        // What the cell says already is no change.
        let same = Change::Cell {
            at: cell(0, 1, 1),
            text: "46".into(),
        };
        assert_eq!(made_of(&path, &same), Err(Why::Value));
    }

    #[test]
    fn a_table_too_large_to_read_whole_takes_no_change() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Prices.csv");
        std::fs::write(&path, "Coffee,Price\n".repeat(100_000)).unwrap();
        let long = crate::remote::tables::read_long(&path, None).expect("a table");
        let table = long.table();
        assert_eq!(cell_text(&path, &table, cell(0, 1, 1)), Err(Why::TooLarge));
        let change = Change::Cell {
            at: cell(0, 1, 1),
            text: "53".into(),
        };
        let read = || Some(Arc::new(long.table()));
        assert_eq!(made(&path, &change, read), Err(Why::TooLarge));
    }

    fn made_of(path: &Path, change: &Change) -> Result<Made, Why> {
        made(path, change, || table_at(path))
    }

    #[test]
    fn a_file_that_takes_no_such_change_says_so() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("notes.txt");
        std::fs::write(&path, "plain").unwrap();
        let run = Change::Run {
            run: run_named("0-5:").unwrap(),
            text: "other".into(),
        };
        assert_eq!(made_of(&path, &run), Err(Why::Value));
        assert_eq!(
            made_of(&path, &Change::Turn { clockwise: true }),
            Err(Why::Value)
        );
        assert_eq!(
            made_of(&path, &Change::Held { text: "x".into() }),
            Err(Why::Value)
        );
        assert_eq!(held_text(&path), None);
        assert_eq!(fields(&path, 0, 1.0), []);
        assert!(!holds_runs(&path));
    }

    #[test]
    fn text_with_a_view_of_its_own_shows_its_source_and_text_shown_as_text_has_none() {
        let folder = tempfile::tempdir().unwrap();
        let file = |name: &str, bytes: &[u8]| {
            let path = folder.path().join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        for name in ["Page.html", "Logo.svg", "Prices.csv", "People.vcf"] {
            assert!(shows_source(&file(name, b"text")), "{name} has a source");
        }
        for (name, bytes) in [
            ("notes.txt", b"text".as_slice()),
            ("Plan.md", b"# Plan"),
            ("main.rs", b"fn main() {}"),
            ("photo.png", b"\x89PNG\0\0"),
        ] {
            assert!(!shows_source(&file(name, bytes)), "{name} has none");
        }
    }

    #[test]
    fn a_run_is_named_by_its_place_and_its_part() {
        let run = Origin {
            part: "word/document.xml".into(),
            at: 120..134,
        };
        assert_eq!(run_name(&run), "120-134:word/document.xml");
        assert_eq!(run_named(&run_name(&run)), Some(run));
        // A part's name may hold a colon; a place that runs backwards is no run.
        assert_eq!(run_named("1-2:a:b").map(|run| run.part), Some("a:b".into()));
        assert_eq!(run_named("9-2:part"), None);
        assert_eq!(run_named("part"), None);
        // A file that is its own one part has no name for it.
        assert_eq!(run_named("3-8:").map(|run| run.at), Some(3..8));
    }
}
