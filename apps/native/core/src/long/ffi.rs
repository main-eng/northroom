//! The boundary for the open file when it is text too large to read whole. A delimited file is a
//! table like any other to its view (`ffi::opened_table`, `Table::Long`); any other text has a
//! view of its own, which reads the rows it shows from a `Long`.

use super::lines::{self, Lines};
use super::records::{Cells, Records};
use super::{Long, Rows};
use crate::ffi::with_opened_long;
use crate::sheets::delimited::delimiter_of;
use crate::sheets::layout::Table;
use crate::sheets::spreadsheet::{column_width, sheet, Workbook};
use crate::strings::key;
use crate::workspace::TextForm;
use std::io::{self, Read as _};
use std::ops::{Range, RangeInclusive};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How much of a delimited file's start is looked at for its delimiter, which its first line
/// says: as much as is read of any one row.
const DELIMITER_BYTES: u64 = super::ROW_MOST;

/// What the window holds of the open long file.
pub enum Opened {
    Table(LongTable),
    Text(LongText),
}

/// A delimited file read a piece at a time as one sheet.
#[derive(Clone)]
pub struct LongTable {
    name: String,
    long: Arc<Long<Records>>,
}

/// Text read a piece at a time.
pub struct LongText {
    path: PathBuf,
    /// Its rows as they are shown; none before a view has asked.
    shown: Option<Arc<Long<Lines>>>,
    /// Its rows for a view of another width, being counted. They are shown once the count has
    /// passed what the view shows, so a window being resized never waits.
    next: Option<Arc<Long<Lines>>>,
}

impl Opened {
    /// The text file at `path`, shown as `form`. `before` is what was held of it before it
    /// changed.
    pub(crate) fn read(path: &Path, form: TextForm, before: Option<Self>) -> io::Result<Self> {
        match form {
            TextForm::Table => {
                let table = match before {
                    Some(Self::Table(table)) => table.followed(path)?,
                    Some(Self::Text(_)) | None => LongTable::open(path)?,
                };
                Ok(Self::Table(table))
            }
            TextForm::Source | TextForm::Prose => {
                let shown = match before {
                    Some(Self::Text(LongText {
                        shown: Some(shown), ..
                    })) => Some(Arc::new(shown.followed(path)?)),
                    Some(Self::Text(_) | Self::Table(_)) | None => None,
                };
                Ok(Self::Text(LongText {
                    path: path.to_path_buf(),
                    shown,
                    next: None,
                }))
            }
        }
    }
}

impl LongTable {
    /// Opens the delimited file at `path`.
    pub fn open(path: &Path) -> io::Result<Self> {
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut start = Vec::new();
        std::fs::File::open(path)?
            .take(DELIMITER_BYTES)
            .read_to_end(&mut start)?;
        // Each delimiter a file can have is one byte long.
        let delimiter = delimiter_of(&name, &super::words::text(&start)) as u8;
        Ok(Self {
            name,
            long: Arc::new(Long::open(path, Records { delimiter })?),
        })
    }

    /// The file at `path` opened again after it changed (`Long::followed`).
    pub fn followed(self, path: &Path) -> io::Result<Self> {
        let long = self.long.followed(path)?;
        if !long.continues(&self.long) {
            // Another file under the same name may have another delimiter.
            return Self::open(path);
        }
        Ok(Self {
            name: self.name,
            long: Arc::new(long),
        })
    }

    /// The table as counted so far: one sheet with no rows held.
    pub fn table(&self) -> Table {
        let count = self.long.count();
        let widths: Vec<f64> = count.tally.into_iter().map(column_width).collect();
        let mut held = sheet(&self.name, Vec::new(), widths.len(), widths);
        held.row_count = usize::try_from(count.rows).unwrap_or(usize::MAX);
        Table::Long(Workbook { sheets: vec![held] })
    }

    /// The cells of `rows` for a view that draws now: a row not read yet has none.
    pub fn rows(&self, rows: Range<usize>) -> Vec<Cells> {
        let read = self.long.rows(rows.start as u64..rows.end as u64);
        rows.map(|row| read.get(row as u64).cloned().unwrap_or_default())
            .collect()
    }

    /// The cells of `rows`, read on the calling thread, fewer where the file ends.
    pub fn rows_now(&self, rows: Range<usize>) -> Vec<Cells> {
        self.long.rows_now(rows.start as u64..rows.end as u64)
    }

    /// All the field at `row`, `column` says, empty for a field the row lacks; `None` when
    /// there is no such row, and when the row is one too long to read whole, whose field may go
    /// on past what is read. It reads the file on the calling thread.
    pub fn field(&self, row: usize, column: usize) -> Option<String> {
        let field = |records: &Records, held: &[u8]| {
            let mut fields = records.fields(held);
            // The last field read of a row that goes on, and those after it, are not all there.
            let whole = held.len() as u64 <= super::ROW_MOST || column + 1 < fields.len();
            whole.then(|| {
                if column < fields.len() {
                    fields.swap_remove(column)
                } else {
                    String::new()
                }
            })
        };
        self.long.row_by(row as u64, field).flatten()
    }

    /// All that the fields at `columns` of `row` say, as `field` reads one.
    pub fn fields(&self, row: usize, columns: RangeInclusive<usize>) -> Option<Vec<String>> {
        let said = |records: &Records, held: &[u8]| {
            let mut fields = records.fields(held);
            let whole = held.len() as u64 <= super::ROW_MOST || columns.end() + 1 < fields.len();
            whole.then(|| {
                fields.resize(fields.len().max(columns.end() + 1), String::new());
                fields.drain(columns).collect()
            })
        };
        self.long.row_by(row as u64, said).flatten()
    }

    pub fn long(&self) -> &Long<Records> {
        &self.long
    }
}

impl LongText {
    /// The text's rows for a view `columns` columns wide whose first row starts at byte `top`.
    fn rows_for(&mut self, columns: usize, top: u64) -> io::Result<Arc<Long<Lines>>> {
        let wanted = Lines {
            columns,
            tab: crate::window::SOURCE_TAB_SPACES as usize,
        };
        let Some(shown) = &self.shown else {
            let long = Arc::new(Long::open(&self.path, wanted)?);
            self.shown = Some(Arc::clone(&long));
            return Ok(long);
        };
        if shown.kind() == wanted {
            self.next = None;
            return Ok(Arc::clone(shown));
        }
        match self.next.take().filter(|next| next.kind() == wanted) {
            Some(next) if next.row_at(top).is_some() => self.shown = Some(Arc::clone(&next)),
            Some(next) => self.next = Some(next),
            None => self.next = Some(Arc::new(shown.by(&self.path, wanted)?)),
        }
        Ok(self.shown.clone().expect("it was shown above"))
    }
}

/// How the open file is shown when it is text too large to read whole; `None` for any other.
pub fn opened_form() -> Option<TextForm> {
    with_opened_long(|form, _| form)
}

/// The open delimited file as a table, when it is too large to read whole.
pub(crate) fn opened_table() -> Option<Table> {
    opened_long_table().map(|table| table.table())
}

/// The open delimited file, when it is too large to read whole.
pub fn opened_long_table() -> Option<LongTable> {
    with_opened_long(|_, opened| match opened {
        Opened::Table(table) => Some(table.clone()),
        Opened::Text(_) => None,
    })
    .flatten()
}

/// The rows of the open text too large to read whole, for a view `columns` columns wide whose
/// first row starts at byte `top` of the file. Writing wraps to the view's width, once its rows
/// are counted at that width; a line of anything else is broken only where it is very long.
/// `None` when no such file is open.
pub fn opened_long_text(columns: usize, top: u64) -> Option<Arc<Long<Lines>>> {
    with_opened_long(|form, opened| {
        let Opened::Text(text) = opened else {
            return None;
        };
        let columns = match form {
            TextForm::Prose => columns,
            TextForm::Source | TextForm::Table => lines::COLUMNS,
        };
        text.rows_for(columns, top)
            .inspect_err(|error| eprintln!("a long file was not read: {error}"))
            .ok()
    })
    .flatten()
}

/// What a view says when the person types in a file too large to change here.
pub fn read_only_note() -> &'static str {
    crate::strings::text(crate::ffi::interface_language(), key::LONG_READ_ONLY)
}

/// What a view says when what the person would copy is more than a copy holds
/// (`COPIED_MOST`), or a cell is one of a row too long to read whole.
pub fn copy_refused_note() -> &'static str {
    crate::strings::text(crate::ffi::interface_language(), key::LONG_COPY_REFUSED)
}

/// Rows of a long text file as read.
pub type TextRows = Rows<super::lines::Line>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_first_line_of_any_length_says_the_delimiter() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("a.csv");
        let text = format!("{};Value\n{}", "x".repeat(70_000), "a;b\n".repeat(300_000));
        std::fs::write(&path, text).expect("a file");
        let table = LongTable::open(&path).expect("open");
        assert_eq!(table.rows_now(1..2)[0].len(), 2);
    }

    /// What is copied is all of a cell, or nothing.
    #[test]
    fn a_field_of_a_row_too_long_to_read_whole_is_not_given_in_part() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("a.csv");
        let text = format!("A,B,C\n1,{},tail\n1,2\n", "x".repeat(2 << 20));
        std::fs::write(&path, text).expect("a file");
        let table = LongTable::open(&path).expect("open");
        table.long().wait_whole(std::time::Duration::from_secs(10));
        assert_eq!(table.field(1, 0).as_deref(), Some("1"));
        assert_eq!(table.field(1, 1), None);
        assert_eq!(table.field(1, 2), None);
        assert_eq!(table.field(2, 1).as_deref(), Some("2"));
        assert_eq!(table.field(2, 2).as_deref(), Some(""));
    }

    /// A row of just as many bytes as are read of one is all there.
    #[test]
    fn a_field_of_a_row_as_long_as_is_read_whole_is_given() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("a.csv");
        let most = super::super::ROW_MOST as usize;
        let row = format!("{},Z\n", "x".repeat(most - 3));
        assert_eq!(row.len(), most);
        std::fs::write(&path, format!("A,B\n{row}1,2\n")).expect("a file");
        let table = LongTable::open(&path).expect("open");
        table.long().wait_whole(std::time::Duration::from_secs(10));
        assert_eq!(table.field(1, 1).as_deref(), Some("Z"));
    }
}
