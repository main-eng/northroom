//! Copying a block of a table's cells. The view holds only the rows it shows and only the start
//! of a long value, so the block is read from the file, every value whole.

use super::{quoted, real_text, with_reading, Shape, PAGE_PATIENCE};
use crate::sheets::block::{Block, Lines};
use crate::sheets::layout::Table;
use crate::sheets::sqlite::{Access, Connection, Failure, Value};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// A block of a table's cells to be read.
pub struct Copied {
    path: PathBuf,
    shape: Shape,
    /// The names of its columns.
    columns: Vec<String>,
    /// The nearest row before it whose row id is known.
    anchor: Option<(usize, i64)>,
    first: usize,
    count: usize,
}

impl Copied {
    /// The cells `block` of table `sheet` of the database at `path`; `None` when there are no
    /// such cells.
    pub fn of(path: &Path, sheet: usize, block: Block) -> Option<Self> {
        let first = *block.rows().start();
        with_reading(path, |reading| {
            let Table::Database(workbook) = &reading.table else {
                return None;
            };
            let columns = &workbook.sheets.get(sheet)?.column_names;
            let known = reading.anchors.get(sheet)?.range(..first).next_back();
            Some(Self {
                path: path.to_path_buf(),
                shape: reading.shapes.get(sheet)?.clone(),
                columns: columns.get(block.columns())?.to_vec(),
                anchor: known.map(|(at, id)| (*at, *id)),
                first,
                count: block.rows().count(),
            })
        })
    }

    /// What the cells say, a row to a line (`Lines`); `None` when that is more than a copy
    /// holds, or the file cannot be read. It reads the file on the calling thread.
    pub fn read(&self) -> Option<String> {
        self.lines().unwrap_or_else(|failure| {
            eprintln!("the database's cells were not copied: {failure}");
            None
        })
    }

    fn lines(&self) -> Result<Option<String>, Failure> {
        let connection = Connection::open(&self.path, Access::Reads, PAGE_PATIENCE)?;
        let names: Vec<String> = self.columns.iter().map(|name| quoted(name)).collect();
        let (names, table) = (names.join(", "), &self.shape.table);
        let integer = |number: usize| Value::Integer(i64::try_from(number).unwrap_or(i64::MAX));
        // In the order the view reads them (`Shape::rows`).
        let (from, skipped) = match (self.shape.key, self.anchor) {
            (None, _) => (self.shape.order.clone(), self.first),
            (Some(key), None) => (format!("ORDER BY {key}"), self.first),
            (Some(key), Some((at, id))) => (
                format!("WHERE {key} > {id} ORDER BY {key}"),
                self.first - at - 1,
            ),
        };
        let mut statement = connection.prepare(&format!(
            "SELECT {names} FROM {table} {from} LIMIT ? OFFSET ?"
        ))?;
        statement.bind(&[integer(self.count), integer(skipped)])?;
        let mut lines = Lines::default();
        while statement.step()? {
            if lines.add(statement.row().iter().map(said)).is_none() {
                return Ok(None);
            }
        }
        Ok(Some(lines.text()))
    }
}

/// All a value says, as the view writes it (`super::cell`).
fn said(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::Integer(number) => number.to_string(),
        Value::Real(number) => real_text(*number),
        Value::Text(text) => text.clone(),
        Value::Blob(bytes) if bytes.is_empty() => String::new(),
        Value::Blob(bytes) => {
            let mut hex = String::with_capacity(bytes.len() * 2);
            for byte in bytes {
                let _ = write!(hex, "{byte:02x}");
            }
            format!("x'{hex}'")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_block_is_read_whole_from_wherever_the_view_stands() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("made.db");
        let connection = Connection::open(&path, Access::Creates, PAGE_PATIENCE).expect("open");
        let long = "x".repeat(900);
        for sql in [
            "CREATE TABLE t (n INTEGER, words TEXT, \"a b\" BLOB)",
            "WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM c WHERE i < 1000) \
             INSERT INTO t SELECT i, 'row ' || i, NULL FROM c",
            "DELETE FROM t WHERE n = 2",
            &format!("UPDATE t SET words = '{long}', \"a b\" = x'00ff' WHERE n = 900"),
            "CREATE TABLE keyless (name TEXT PRIMARY KEY, n) WITHOUT ROWID",
            "INSERT INTO keyless VALUES ('a', 1.0), ('b', NULL)",
            "CREATE TABLE indexed (name TEXT PRIMARY KEY, n) WITHOUT ROWID",
            "INSERT INTO indexed VALUES ('a', 3), ('b', 2), ('c', 1)",
            "CREATE INDEX by_n ON indexed (n)",
        ] {
            connection.run(sql).expect(sql);
        }
        drop(connection);
        let copied = |sheet, one, other| {
            Copied::of(&path, sheet, Block::between(one, other)).and_then(|copied| copied.read())
        };
        let start = copied(0, (0, 0), (1, 1));
        assert_eq!(start.as_deref(), Some("1\trow 1\n3\trow 3"));
        // Rows seen on the way leave a known row id to start from.
        assert_eq!(super::super::rows(&path, 0, 700..720).len(), 20);
        let deep = copied(0, (899, 2), (898, 0));
        let expected = format!("900\t{long}\tx'00ff'\n901\trow 901\t");
        assert_eq!(deep, Some(expected));
        assert_eq!(copied(1, (0, 0), (1, 1)).as_deref(), Some("a\t1.0\nb\t"));
        assert_eq!(copied(0, (0, 0), (0, 3)), None);
        // One column of a table with an index on it is copied in the order the view shows.
        let shown = super::super::rows(&path, 2, 0..3);
        assert_eq!(shown.len(), 3);
        assert_eq!(copied(2, (0, 1), (2, 1)).as_deref(), Some("3\n2\n1"));
    }
}
