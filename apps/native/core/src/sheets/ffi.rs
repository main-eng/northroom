//! The boundary for choosing and changing the open table's cells. A cell can be changed when
//! its file can be written back with every other byte as it was (ADR-0015): a cell of delimited
//! text (`delimited`), whose one sheet is sheet 0, and a cell of an Excel workbook that holds no
//! formulas (`workbook_edit`), and a cell of an OpenDocument spreadsheet that holds text
//! (`opendocument::text_cell_place`), and a field of a contact or an event that is one line of
//! its file (`directory::set_cell`), and a number of an Excel 97–2003 workbook, written over
//! in place (`xls::set_number`), and the name of a file in a zip archive
//! (`package::with_entry_renamed`). A database's cell is changed by the system's SQLite, which owns
//! that format (`database::edit`). Each change is written to the file at once and can be taken
//! back while the file is still as the last change left it.

use super::block::{self, Block};
use super::database::{self, edit::Changed};
use super::delimited::set_field;
use super::layout::{self, Chosen, Toward};
use super::spreadsheet::Sheet;
use super::workbook_edit;
pub use super::workbook_edit::Refused;
use crate::compound::Patches;
use crate::geometry::Rect;
use crate::long::ffi::LongTable;
use crate::splice::History;
use crate::Relock;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

/// The open table whose cells can be chosen, and all but a long file's and a `Seen` workbook's
/// changed.
enum Held {
    Delimited,
    /// Delimited text too large to read whole: its cells are chosen and copied, and take no
    /// change.
    Long(LongTable),
    Workbook(PathBuf),
    /// An Excel workbook with a formula that is not worked out here (`workbook_takes_changes`):
    /// its cells are chosen and copied, and take no change.
    Seen,
    /// An OpenDocument spreadsheet, whose text cells are typed over.
    OpenSheet(PathBuf),
    /// An Excel 97–2003 workbook, whose numbers are written over in place.
    Legacy(PathBuf),
    /// A zip archive, whose files are renamed.
    Archive(PathBuf),
    /// Contacts or events, whose one-line fields are typed over.
    Directory(PathBuf),
    Database(PathBuf),
}

/// A version of a file: its size and when it changed.
type Version = (u64, Option<SystemTime>);

fn version_of(path: &Path) -> Version {
    let stat = std::fs::metadata(path).ok();
    (
        stat.as_ref().map_or(0, std::fs::Metadata::len),
        stat.and_then(|stat| stat.modified().ok()),
    )
}

/// Whether the workbook at `path` takes changes (`workbook_edit::takes_changes`), found once per
/// version of the file: the view asks at every frame.
fn workbook_takes_changes(path: &Path) -> bool {
    static FOUND: Mutex<Option<(PathBuf, Version, bool)>> = Mutex::new(None);
    let excel = matches!(
        super::workbook::extension_of(path).as_deref(),
        Some("xlsx" | "xlsm")
    );
    if !excel {
        return false;
    }
    let version = version_of(path);
    let mut found = FOUND.relock();
    if let Some((known, at, takes)) = found.as_ref() {
        if known == path && *at == version {
            return *takes;
        }
    }
    let takes = std::fs::read(path).is_ok_and(|bytes| workbook_edit::takes_changes(&bytes));
    *found = Some((path.to_path_buf(), version, takes));
    takes
}

/// The open table when its cells can be chosen, as `ffi::opened_table` chooses what is open:
/// a database first, then a workbook, then delimited text.
fn held() -> Option<Held> {
    if let Some(path) = crate::ffi::opened_database_path() {
        return Some(Held::Database(path));
    }
    if let Some(path) = crate::ffi::opened_workbook_path() {
        return held_workbook(path);
    }
    if let Some(table) = crate::long::ffi::opened_long_table() {
        return Some(Held::Long(table));
    }
    (crate::ffi::opened_text_form() == Some(crate::workspace::TextForm::Table))
        .then_some(Held::Delimited)
}

/// The workbook at `path` when its cells can be chosen, by the kind its name says it is.
fn held_workbook(path: PathBuf) -> Option<Held> {
    let extension = super::workbook::extension_of(&path).unwrap_or_default();
    if extension == "ods" {
        return Some(Held::OpenSheet(path));
    }
    if super::directory::is_directory_name(&extension) {
        return Some(Held::Directory(path));
    }
    if extension == "xls" {
        return Some(Held::Legacy(path));
    }
    if super::archive::is_archive_name(&extension) {
        return Some(Held::Archive(path));
    }
    Some(if workbook_takes_changes(&path) {
        Held::Workbook(path)
    } else {
        Held::Seen
    })
}

/// The delimited file whose cells were last changed here: its id, what it said after the last
/// change, and the changes, each with its cell's row and column.
struct Edited {
    id: String,
    text: String,
    history: History<(usize, usize)>,
}

static EDITED: Mutex<Option<Edited>> = Mutex::new(None);

/// Changes the open delimited file: `change` gets its name, its text and the changes made to it
/// so far, and gives the new text. The new text is written to the file. The changes are
/// forgotten when another file is open, when the file no longer says what the last change left
/// (something else wrote it), and when the write fails.
fn change_delimited<T>(
    change: impl FnOnce(&str, &str, &mut History<(usize, usize)>) -> Option<(String, T)>,
) -> Option<T> {
    let (id, name, text) = crate::ffi::opened_delimited()?;
    let mut edited = EDITED.relock();
    if !edited
        .as_ref()
        .is_some_and(|edited| edited.id == id && edited.text == text)
    {
        *edited = Some(Edited {
            id: id.clone(),
            text: text.clone(),
            history: History::default(),
        });
    }
    let state = edited.as_mut()?;
    let (after, result) = change(&name, &text, &mut state.history)?;
    if crate::ffi::write_text_file(&id, &after) {
        state.text = after;
        Some(result)
    } else {
        *edited = None;
        None
    }
}

/// Where a change to a workbook was made: the worksheet part, and the cell.
#[derive(Clone)]
struct InWorkbook {
    part: String,
    sheet: usize,
    row: usize,
    column: usize,
    /// Whether the change was made together with the one before it, and is taken back and
    /// made again with it: a formula's result on another sheet, worked out for a typed cell.
    joined: bool,
}

/// A file whose cells were last changed here: its id, the file's version after the last
/// change, and the changes kept to take back.
struct EditedFile<Kept> {
    id: String,
    version: Version,
    kept: Kept,
}

/// The changes to the open workbook, each a replacement in a part's XML or in the file's text.
static EDITED_WORKBOOK: Mutex<Option<EditedFile<History<InWorkbook>>>> = Mutex::new(None);
/// The changes to the open Excel 97–2003 workbook, each bytes written in place, with the
/// sheet, row and column of its cell.
static EDITED_LEGACY: Mutex<Option<EditedFile<LegacyPatches>>> = Mutex::new(None);
/// An Excel 97–2003 workbook's changes, each with the sheet, row and column of its cell.
type LegacyPatches = Patches<(usize, usize, usize)>;

/// Changes the open file at `path`: `change` gets its bytes and the changes made to it so far
/// (`edited`), and gives the new file, which is written. The changes are forgotten when
/// another file is open, when the file is not as the last change left it, and when the write
/// fails.
fn change_file<Kept: Default, T>(
    edited: &Mutex<Option<EditedFile<Kept>>>,
    path: &Path,
    change: impl FnOnce(&[u8], &mut Kept) -> Option<(Vec<u8>, T)>,
) -> Option<T> {
    let id = crate::ffi::opened_file_id()?;
    let bytes = std::fs::read(path).ok()?;
    let version = version_of(path);
    let mut edited = edited.relock();
    if !edited
        .as_ref()
        .is_some_and(|edited| edited.id == id && edited.version == version)
    {
        *edited = Some(EditedFile {
            id: id.clone(),
            version,
            kept: Kept::default(),
        });
    }
    let state = edited.as_mut()?;
    let (file, result) = change(&bytes, &mut state.kept)?;
    if crate::ffi::write_file(&id, &file) {
        state.version = version_of(path);
        Some(result)
    } else {
        *edited = None;
        None
    }
}

fn change_workbook<T>(
    path: &Path,
    change: impl FnOnce(&[u8], &mut History<InWorkbook>) -> Option<(Vec<u8>, T)>,
) -> Option<T> {
    change_file(&EDITED_WORKBOOK, path, change)
}

/// The files of the open archive that were renamed, each its name before and after and its
/// row, and the renames taken back.
#[derive(Default)]
struct Renames {
    done: Vec<(String, String, usize)>,
    undone: Vec<(String, String, usize)>,
}

static EDITED_ARCHIVE: Mutex<Option<EditedFile<Renames>>> = Mutex::new(None);

/// Takes back the last rename in the archive at `path` (`again` false) or makes the one last
/// taken back again: the sheet, row and column of the name.
fn step_archive(path: &Path, again: bool) -> Option<(usize, usize, usize)> {
    change_file(&EDITED_ARCHIVE, path, |bytes, renames: &mut Renames| {
        let (from, to) = if again {
            (&mut renames.undone, &mut renames.done)
        } else {
            (&mut renames.done, &mut renames.undone)
        };
        let (before, after, row) = from.last()?.clone();
        let (now, then) = if again {
            (&before, &after)
        } else {
            (&after, &before)
        };
        let file = crate::package::with_entry_renamed(bytes, now, then).ok()?;
        to.extend(from.pop());
        Some((file, (0, row, 0)))
    })
}

/// Takes back the last change to the Excel 97–2003 workbook at `path` (`again` false) or makes
/// the one last taken back again: the sheet, row and column of its cell.
fn step_legacy(path: &Path, again: bool) -> Option<(usize, usize, usize)> {
    change_file(&EDITED_LEGACY, path, |bytes, patches| {
        if again {
            patches.redo(bytes)
        } else {
            patches.undo(bytes)
        }
    })
}

/// Takes back the workbook's last change (`again` false) or makes the one last taken back
/// again: the sheet, row and column of its cell.
fn step_workbook(path: &Path, again: bool) -> Option<(usize, usize, usize)> {
    change_workbook(path, |bytes, history| {
        let stepped = workbook_stepped(bytes, history, again);
        if stepped.is_none() {
            // A step that failed part-way leaves changes that no longer match the file.
            *history = History::default();
        }
        stepped
    })
}

/// The workbook `file` with one change, to one of its parts, taken back or made again, and
/// where that change was made.
fn part_stepped(
    file: &[u8],
    history: &mut History<InWorkbook>,
    again: bool,
) -> Option<(Vec<u8>, InWorkbook)> {
    let part = if again {
        history.last_undone()
    } else {
        history.last_done()
    }?
    .part
    .clone();
    // A file that is one text and no package is its own part, with no name.
    let whole = part.is_empty();
    let xml = if whole {
        String::from_utf8(file.to_vec()).ok()
    } else {
        workbook_edit::part_xml(file, &part)
    }?;
    let (stepped, splice, at) = if again {
        history.redo(&xml)
    } else {
        history.undo(&xml)
    }?;
    let file = if whole {
        stepped.into_bytes()
    } else {
        workbook_edit::with_part_spliced(file, &part, &splice)?
    };
    Some((file, at))
}

/// The workbook `bytes` with the last change taken back or made again, every change joined to
/// it included, and the cell that was typed in.
fn workbook_stepped(
    bytes: &[u8],
    history: &mut History<InWorkbook>,
    again: bool,
) -> Option<(Vec<u8>, (usize, usize, usize))> {
    let mut file = bytes.to_vec();
    let mut typed = None;
    loop {
        let (stepped, at) = part_stepped(&file, history, again)?;
        file = stepped;
        // The typed cell's change was made first: it is the last taken back, and the first
        // made again.
        let more = if again {
            typed.get_or_insert((at.sheet, at.row, at.column));
            history.last_undone().is_some_and(|next| next.joined)
        } else {
            typed = Some((at.sheet, at.row, at.column));
            at.joined
        };
        if !more {
            return Some((file, typed?));
        }
    }
}

/// The database whose cells were last changed here: its id, the file's version after the last
/// change, the changes made (each with its table and cell), and the ones taken back.
struct EditedDatabase {
    id: String,
    version: database::Version,
    done: Vec<(Changed, (usize, usize, usize))>,
    undone: Vec<(Changed, (usize, usize, usize))>,
}

static EDITED_DATABASE: Mutex<Option<EditedDatabase>> = Mutex::new(None);

/// Runs `change` on the changes made to the open database at `path`. They are forgotten when
/// another file is open or the file is not as the last change left it (something else wrote
/// it).
fn change_database<T>(
    path: &Path,
    change: impl FnOnce(&mut EditedDatabase) -> Option<T>,
) -> Option<T> {
    let id = crate::ffi::opened_file_id()?;
    let version = database::Version::of(path);
    let mut edited = EDITED_DATABASE.relock();
    if !edited
        .as_ref()
        .is_some_and(|edited| edited.id == id && edited.version == version)
    {
        *edited = Some(EditedDatabase {
            id,
            version,
            done: Vec::new(),
            undone: Vec::new(),
        });
    }
    let state = edited.as_mut()?;
    let result = change(state);
    state.version = database::Version::of(path);
    result
}

/// Takes back the database's last change (`again` false) or makes the one last taken back
/// again: the table, row and column of its cell.
fn step_database(path: &Path, again: bool) -> Option<(usize, usize, usize)> {
    change_database(path, |state| database_stepped(state, path, again))
}

/// Takes back the last of `state`'s changes to the database at `path` (`again` false) or makes
/// the one last taken back again: the table, row and column of its cell.
fn database_stepped(
    state: &mut EditedDatabase,
    path: &Path,
    again: bool,
) -> Option<(usize, usize, usize)> {
    let (change, cell) = if again {
        state.undone.pop()
    } else {
        state.done.pop()
    }?;
    let value = if again { &change.after } else { &change.before };
    if !database::edit::put(path, &change, value) {
        return None;
    }
    if again {
        state.done.push((change, cell));
    } else {
        state.undone.push((change, cell));
    }
    Some(cell)
}

/// Where the text of a cell of the OpenDocument spreadsheet `bytes` stands, when it can be
/// typed over (`opendocument::text_cell_place`).
fn open_sheet_place(
    bytes: &[u8],
    sheet: usize,
    row: usize,
    column: usize,
) -> Option<crate::deck::Origin> {
    let archive = crate::package::ZipArchive::open(bytes).ok()?;
    let at = super::opendocument::text_cell_place(&archive, sheet, row, column)?;
    Some(crate::deck::Origin {
        part: "content.xml".into(),
        at,
    })
}

/// `action` on sheet `sheet` of the open table, when its cells can be chosen.
fn with_sheet<T>(sheet: usize, action: impl FnOnce(&Sheet) -> Option<T>) -> Option<T> {
    match held()? {
        Held::Delimited | Held::Long(_) if sheet != 0 => return None,
        Held::Delimited
        | Held::Long(_)
        | Held::Workbook(_)
        | Held::Seen
        | Held::OpenSheet(_)
        | Held::Directory(_)
        | Held::Legacy(_)
        | Held::Archive(_)
        | Held::Database(_) => {}
    }
    crate::ffi::with_opened_table(|table| table.sheets().get(sheet).and_then(action)).flatten()
}

/// What the table says under a cell that did not take what was typed, in the interface
/// language.
pub fn table_refused_note(refused: Refused) -> &'static str {
    use crate::strings::key;
    crate::strings::text(
        crate::ffi::interface_language(),
        match refused {
            Refused::Value => key::TABLE_REFUSED,
            Refused::Formula => key::TABLE_FORMULA_REFUSED,
            Refused::Long => key::LONG_READ_ONLY,
        },
    )
}

/// What the cell at `row`, `column` of sheet `sheet` is typed over (`table_cell_text`), or what
/// the table says under one that cannot be, for a reason worth saying: a formula works it out,
/// one in its workbook cannot be read, or the file is too large to change here.
pub fn table_typed_over(
    sheet: usize,
    row: usize,
    column: usize,
) -> Result<String, Option<&'static str>> {
    match held() {
        Some(Held::Workbook(path)) => {
            let shown = shown_text(sheet, row, column).ok_or(None)?;
            let bytes = std::fs::read(path).map_err(|_| None)?;
            workbook_edit::cell_text(&bytes, sheet, row, column, &shown).map_err(|refused| {
                (refused == Refused::Formula).then(|| {
                    crate::strings::text(
                        crate::ffi::interface_language(),
                        crate::strings::key::TABLE_FORMULA_CELL,
                    )
                })
            })
        }
        // Of the whole file, so it is not read again for the one cell.
        Some(Held::Seen) => Err(Some(table_refused_note(Refused::Formula))),
        Some(Held::Long(_)) => Err(Some(table_refused_note(Refused::Long))),
        Some(
            Held::Delimited
            | Held::OpenSheet(_)
            | Held::Legacy(_)
            | Held::Archive(_)
            | Held::Directory(_)
            | Held::Database(_),
        )
        | None => table_cell_text(sheet, row, column).ok_or(None),
    }
}

/// What copying a cell takes.
pub enum Copied {
    Said(String),
    /// All a long file's field says, of which the grid holds only what it shows: it is read from
    /// the file, off the window's thread (`LongTable::field`).
    Read(LongTable),
}

/// What copying the cell at `row`, `column` of sheet `sheet` takes. Of a table held whole it is
/// what the cell is typed over (`table_cell_text`).
pub fn table_copied(sheet: usize, row: usize, column: usize) -> Option<Copied> {
    match held()? {
        Held::Long(table) => {
            table_chosen(sheet, row, column)?;
            Some(Copied::Read(table.clone()))
        }
        Held::Seen => shown_text(sheet, row, column).map(Copied::Said),
        Held::Delimited
        | Held::Workbook(_)
        | Held::OpenSheet(_)
        | Held::Legacy(_)
        | Held::Archive(_)
        | Held::Directory(_)
        | Held::Database(_) => table_cell_text(sheet, row, column).map(Copied::Said),
    }
}

/// What the view says when a block was not copied.
pub fn table_copy_note(refused: block::Refused) -> &'static str {
    match refused {
        block::Refused::TooLong => crate::long::ffi::copy_refused_note(),
        block::Refused::Unread => crate::strings::text(
            crate::ffi::interface_language(),
            crate::strings::key::TABLE_COPY_UNREAD,
        ),
    }
}

/// What copying the cells `block` of sheet `sheet` takes: each says what it shows.
pub fn table_block_copied(sheet: usize, block: Block) -> Option<block::Copied> {
    match held()? {
        Held::Long(table) => Some(block::Copied::Long(table, block)),
        Held::Database(path) => {
            database::Copied::of(&path, sheet, block).map(block::Copied::Database)
        }
        Held::Delimited
        | Held::Workbook(_)
        | Held::Seen
        | Held::OpenSheet(_)
        | Held::Legacy(_)
        | Held::Archive(_)
        | Held::Directory(_) => {
            let lines = with_sheet(sheet, |shown| {
                let mut lines = block::Lines::default();
                for row in block.rows() {
                    let held = row.checked_sub(shown.first_row);
                    let cells = held.and_then(|held| shown.rows.get(held));
                    let said = |column: usize| match cells.and_then(|cells| cells.get(column)) {
                        Some(Some(cell)) => cell.text.as_str(),
                        Some(None) | None => "",
                    };
                    lines.add(block.columns().map(said))?;
                }
                Some(lines.text())
            })?;
            Some(block::Copied::Said(lines))
        }
    }
}

/// The cell of sheet `sheet` nearest (`x`, `y`) in the grid's view, scrolled `across` and
/// `down`, for a drag over its cells (`layout::cell_near`).
pub fn table_cell_near(
    sheet: usize,
    x: f64,
    y: f64,
    across: f64,
    down: f64,
) -> Option<(usize, usize)> {
    with_sheet(sheet, |shown| {
        let visible = Rect::new(across, down, 0.0, 0.0);
        layout::cell_near(shown, visible, x, y, &mut crate::text::typeset::width)
    })
}

/// Where the cells `block` of sheet `sheet` stand in the grid's view, whose part of the grid is
/// `visible` (`layout::block_frame`).
pub fn table_block_frame(sheet: usize, block: Block, visible: Rect) -> Option<Rect> {
    with_sheet(sheet, |shown| {
        layout::block_frame(shown, block, visible, &mut crate::text::typeset::width)
    })
}

/// What the table says when a block of cells is asked to change.
pub fn table_one_cell_note() -> &'static str {
    crate::strings::text(
        crate::ffi::interface_language(),
        crate::strings::key::TABLE_ONE_CELL,
    )
}

/// The cell of sheet `sheet` at (`x`, `y`) in the grid's view, scrolled `across` and `down`:
/// its row and column. `None` over the headings and past the last row or column.
pub fn table_cell_at(
    sheet: usize,
    x: f64,
    y: f64,
    across: f64,
    down: f64,
) -> Option<(usize, usize)> {
    with_sheet(sheet, |shown| {
        // Only the corner of the visible part places a cell.
        let visible = Rect::new(across, down, 0.0, 0.0);
        layout::cell_at(shown, visible, x, y, &mut crate::text::typeset::width)
    })
}

/// Where the chosen cell at `row`, `column` of sheet `sheet` is in the whole grid
/// (`layout::Chosen`); `None` when there is no such cell to choose.
pub fn table_chosen(sheet: usize, row: usize, column: usize) -> Option<Chosen> {
    with_sheet(sheet, |shown| {
        layout::chosen(shown, row, column, &mut crate::text::typeset::width)
    })
}

/// The cell one step `toward` from `row`, `column` in sheet `sheet`, stopping at its edges.
pub fn table_stepped(sheet: usize, row: usize, column: usize, toward: Toward) -> (usize, usize) {
    with_sheet(sheet, |shown| {
        Some(layout::stepped(shown, row, column, toward))
    })
    .unwrap_or((row, column))
}

/// What the cell at `row`, `column` of sheet `sheet` shows, of a table held whole; `None` when
/// there is no such cell.
fn shown_text(sheet: usize, row: usize, column: usize) -> Option<String> {
    with_sheet(sheet, |shown| {
        layout::chosen(shown, row, column, &mut crate::text::typeset::width)?;
        let cell = row
            .checked_sub(shown.first_row)
            .and_then(|held| shown.rows.get(held))
            .and_then(|cells| cells.get(column))
            .and_then(Option::as_ref);
        Some(cell.map_or_else(String::new, |cell| cell.text.clone()))
    })
}

/// What the cell at `row`, `column` of sheet `sheet` is typed over: what it says, empty for an
/// empty cell, or for a workbook's number the number as the file holds it. `None` when there is
/// no such cell to change.
pub fn table_cell_text(sheet: usize, row: usize, column: usize) -> Option<String> {
    if let Some(Held::Database(path)) = held() {
        // A database's rows are read as they are shown, so the cell is read from the file.
        table_chosen(sheet, row, column)?;
        return database::edit::cell_text(&path, sheet, row, column);
    }
    let shown = shown_text(sheet, row, column)?;
    match held()? {
        Held::Delimited => Some(shown),
        Held::Workbook(path) => {
            let bytes = std::fs::read(path).ok()?;
            workbook_edit::cell_text(&bytes, sheet, row, column, &shown).ok()
        }
        Held::OpenSheet(path) => {
            let bytes = std::fs::read(path).ok()?;
            let place = open_sheet_place(&bytes, sheet, row, column)?;
            crate::deck::edit::run_text(&bytes, &place)
        }
        Held::Legacy(path) => {
            super::xls::cell_number(&std::fs::read(path).ok()?, sheet, row, column)
        }
        // A file's name is its first cell; its size and date are what the archive holds.
        Held::Archive(_) => (column == 0).then_some(shown),
        Held::Directory(path) => {
            let (extension, text) = directory_text(&path)?;
            super::directory::takes_change(&extension, &text, row, column).then_some(shown)
        }
        Held::Database(_) | Held::Long(_) | Held::Seen => None,
    }
}

/// The extension and text of the contacts or events file at `path`.
fn directory_text(path: &Path) -> Option<(String, String)> {
    let extension = super::workbook::extension_of(path)?;
    let text = String::from_utf8(std::fs::read(path).ok()?).ok()?;
    Some((extension, text))
}

/// Makes the cell at `row`, `column` of sheet `sheet` say `value` and writes the file. False
/// when nothing changed: the cell already said it, there is no such cell to change, or the
/// file was not written.
pub fn table_set_cell(sheet: usize, row: usize, column: usize, value: &str) -> Result<(), Refused> {
    if let Some(Held::Database(path)) = held() {
        return change_database(&path, |state| {
            let change = database::edit::set_cell(&path, sheet, row, column, value)?;
            state.done.push((change, (sheet, row, column)));
            state.undone.clear();
            Some(())
        })
        .ok_or(Refused::Value);
    }
    match held() {
        Some(Held::Long(_)) => return Err(Refused::Long),
        Some(Held::Seen) => return Err(Refused::Formula),
        Some(
            Held::Delimited
            | Held::Workbook(_)
            | Held::OpenSheet(_)
            | Held::Legacy(_)
            | Held::Archive(_)
            | Held::Directory(_)
            | Held::Database(_),
        )
        | None => {}
    }
    let there = match held() {
        // Whether the cell takes a change, `set_cell` asks of the file itself.
        Some(Held::Workbook(_)) => shown_text(sheet, row, column).is_some(),
        _ => table_cell_text(sheet, row, column).is_some(),
    };
    if !there {
        return Err(Refused::Value);
    }
    let mut why = Refused::Value;
    match held() {
        Some(Held::Delimited) => change_delimited(|name, text, history| {
            let splice = set_field(name, text, row, column, value)?;
            let after = splice.applied(text)?;
            history.record(splice, (row, column));
            Some((after, ()))
        }),
        Some(Held::Workbook(path)) => change_workbook(&path, |bytes, history| {
            let change = workbook_edit::set_cell(bytes, sheet, row, column, value)
                .map_err(|refused| why = refused)
                .ok()?;
            for (index, (part, splice)) in change.parts.into_iter().enumerate() {
                let at = InWorkbook {
                    part,
                    sheet,
                    row,
                    column,
                    joined: index > 0,
                };
                history.record(splice, at);
            }
            Some((change.file, ()))
        }),
        Some(Held::OpenSheet(path)) => change_workbook(&path, |bytes, history| {
            let place = open_sheet_place(bytes, sheet, row, column)?;
            let change = crate::deck::edit::set_run_text(bytes, &place, value)?;
            let at = InWorkbook {
                part: place.part.to_string(),
                sheet,
                row,
                column,
                joined: false,
            };
            history.record(change.splice, at);
            Some((change.file, ()))
        }),
        Some(Held::Legacy(path)) => change_file(&EDITED_LEGACY, &path, |bytes, patches| {
            let patch = super::xls::set_number(bytes, sheet, row, column, value)?;
            let file = patch.applied(bytes)?;
            patches.record(patch, (sheet, row, column));
            Some((file, ()))
        }),
        Some(Held::Archive(path)) => {
            let named = table_cell_text(sheet, row, column);
            change_file(&EDITED_ARCHIVE, &path, |bytes, renames: &mut Renames| {
                let name = named?;
                let file = crate::package::with_entry_renamed(bytes, &name, value).ok()?;
                renames.done.push((name, value.to_owned(), row));
                renames.undone.clear();
                Some((file, ()))
            })
        }
        Some(Held::Directory(path)) => change_workbook(&path, |bytes, history| {
            let extension = super::workbook::extension_of(&path)?;
            let text = std::str::from_utf8(bytes).ok()?;
            let splice = super::directory::set_cell(&extension, text, row, column, value)?;
            let after = splice.applied(text)?;
            let at = InWorkbook {
                part: String::new(),
                sheet,
                row,
                column,
                joined: false,
            };
            history.record(splice, at);
            Some((after.into_bytes(), ()))
        }),
        Some(Held::Database(_) | Held::Long(_) | Held::Seen) | None => None,
    }
    .ok_or(why)
}

/// Takes back the last change to the open table and writes the file: the sheet, row and column
/// of the cell it changed, or `None` when there is nothing to take back.
pub fn table_undo() -> Option<(usize, usize, usize)> {
    match held()? {
        Held::Delimited => change_delimited(|_, text, history| {
            let (before, _, (row, column)) = history.undo(text)?;
            Some((before, (0, row, column)))
        }),
        Held::Workbook(path) | Held::OpenSheet(path) | Held::Directory(path) => {
            step_workbook(&path, false)
        }
        Held::Legacy(path) => step_legacy(&path, false),
        Held::Archive(path) => step_archive(&path, false),
        Held::Database(path) => step_database(&path, false),
        Held::Long(_) | Held::Seen => None,
    }
}

/// Makes the change last taken back again and writes the file: the sheet, row and column of
/// its cell.
pub fn table_redo() -> Option<(usize, usize, usize)> {
    match held()? {
        Held::Delimited => change_delimited(|_, text, history| {
            let (after, _, (row, column)) = history.redo(text)?;
            Some((after, (0, row, column)))
        }),
        Held::Workbook(path) | Held::OpenSheet(path) | Held::Directory(path) => {
            step_workbook(&path, true)
        }
        Held::Legacy(path) => step_legacy(&path, true),
        Held::Archive(path) => step_archive(&path, true),
        Held::Database(path) => step_database(&path, true),
        Held::Long(_) | Held::Seen => None,
    }
}
