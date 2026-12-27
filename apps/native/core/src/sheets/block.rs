//! A block of a table's cells, chosen by dragging from one corner to the other, and what
//! copying it says: a row to a line with tabs between the cells, which spreadsheets paste as
//! cells and everything else as text.

use super::database::Copied as FromDatabase;
use crate::long::ffi::LongTable;
use crate::long::COPIED_MOST;
use std::ops::RangeInclusive;

/// The cells between two corners, both of them included.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Block {
    /// Its first row and column.
    first: (usize, usize),
    /// Its last row and column.
    last: (usize, usize),
}

impl Block {
    /// The cells between `one` and `other`, each a row and a column, whichever comes first.
    pub fn between(one: (usize, usize), other: (usize, usize)) -> Self {
        Self {
            first: (one.0.min(other.0), one.1.min(other.1)),
            last: (one.0.max(other.0), one.1.max(other.1)),
        }
    }

    pub fn rows(&self) -> RangeInclusive<usize> {
        self.first.0..=self.last.0
    }

    pub fn columns(&self) -> RangeInclusive<usize> {
        self.first.1..=self.last.1
    }

    /// Whether `cell`, a row and a column, is one of its cells.
    pub fn has(&self, cell: (usize, usize)) -> bool {
        self.rows().contains(&cell.0) && self.columns().contains(&cell.1)
    }
}

/// The rows of a copied block as they are added.
#[derive(Default)]
pub struct Lines {
    text: String,
    begun: bool,
}

impl Lines {
    /// Adds a row of cells; `None` once the lines are more than a copy holds (`COPIED_MOST`).
    pub fn add<Said: AsRef<str>>(&mut self, cells: impl Iterator<Item = Said>) -> Option<()> {
        if std::mem::replace(&mut self.begun, true) {
            self.text.push('\n');
        }
        for (index, cell) in cells.enumerate() {
            if index > 0 {
                self.text.push('\t');
            }
            push_cell(&mut self.text, cell.as_ref());
        }
        (self.text.len() as u64 <= COPIED_MOST).then_some(())
    }

    pub fn text(self) -> String {
        self.text
    }
}

/// Adds `cell` as spreadsheets read it back: in quotes when it holds what ends a cell or a row,
/// or begins as a quoted one does.
fn push_cell(line: &mut String, cell: &str) {
    if cell.starts_with('"') || cell.contains(['\t', '\n', '\r']) {
        line.push('"');
        line.push_str(&cell.replace('"', "\"\""));
        line.push('"');
    } else {
        line.push_str(cell);
    }
}

/// Why a block was not copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// It is more than a copy holds, or has a cell of a row too long to read whole.
    TooLong,
    /// Its file has other columns than were shown, or can't be read.
    Unread,
}

/// A block being copied.
pub enum Copied {
    Said(String),
    /// Cells the grid holds only what it shows of, which are read from their file.
    Long(LongTable, Block),
    Database(FromDatabase),
}

impl Copied {
    /// What it says. It may read the file on the calling thread, which is not to be the
    /// window's.
    pub fn read(self) -> Result<String, Refused> {
        match self {
            Self::Said(text) => Ok(text),
            Self::Long(table, block) => long_text(&table, block).ok_or(Refused::TooLong),
            Self::Database(rows) => rows.read(),
        }
    }
}

/// The cells `block` of a table too large to read whole.
fn long_text(table: &LongTable, block: Block) -> Option<String> {
    let mut lines = Lines::default();
    for row in block.rows() {
        let fields = table.fields(row, block.columns())?;
        lines.add(fields.iter())?;
    }
    Some(lines.text())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_the_same_from_either_corner() {
        let block = Block::between((4, 1), (2, 3));
        assert_eq!(block, Block::between((2, 3), (4, 1)));
        assert_eq!(block, Block::between((2, 1), (4, 3)));
        assert_eq!((block.rows(), block.columns()), (2..=4, 1..=3));
        assert!(block.has((2, 1)) && block.has((4, 3)));
        assert!(!block.has((1, 1)) && !block.has((4, 4)));
    }

    #[test]
    fn copied_cells_paste_back_as_the_same_cells() {
        let mut lines = Lines::default();
        lines.add(["a", "", "5\" pipe"].iter()).expect("room");
        lines
            .add(["two\nlines", "a\ttab", "\"said\""].iter())
            .expect("room");
        assert_eq!(
            lines.text(),
            "a\t\t5\" pipe\n\"two\nlines\"\t\"a\ttab\"\t\"\"\"said\"\"\""
        );
    }

    #[test]
    fn a_long_files_cells_are_copied_whole_and_a_short_row_fills_out() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("a.csv");
        let long = "x".repeat(5000);
        std::fs::write(&path, format!("a,b,c\n1,{long},3\n4\n")).expect("written");
        let table = LongTable::open(&path).expect("opened");
        table.long().wait_whole(std::time::Duration::from_secs(5));
        let copied = Copied::Long(table.clone(), Block::between((2, 1), (0, 0))).read();
        assert_eq!(copied, Ok(format!("a\tb\n1\t{long}\n4\t")));
        let past = Copied::Long(table, Block::between((0, 0), (9, 0))).read();
        assert_eq!(past, Err(Refused::TooLong));
    }
}
