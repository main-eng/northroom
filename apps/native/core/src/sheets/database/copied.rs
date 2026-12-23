//! Copying a block of a table's cells. The view holds only the rows it shows and only the start
//! of a long value, so the block is read from the file, every value whole.

use super::{quoted, real_text, with_shown, Reading, Shape, Version, PAGE_PATIENCE};
use crate::sheets::block::{Block, Lines, Refused};
use crate::sheets::layout::Table;
use crate::sheets::sqlite::{Access, Connection, Failure, Value};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// A block of a table's cells to be read.
pub struct Copied {
    path: PathBuf,
    /// The file as the view read it.
    version: Version,
    /// The table's name.
    table: String,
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
        with_shown(path, |reading| Self::shown(reading, sheet, block))
    }

    /// The cells of `reading`, whatever changed in its file since.
    fn shown(reading: &Reading, sheet: usize, block: Block) -> Option<Self> {
        let first = *block.rows().start();
        let Table::Database(workbook) = &reading.table else {
            return None;
        };
        let open = workbook.sheets.get(sheet)?;
        let known = reading.anchors.get(sheet)?.range(..first).next_back();
        Some(Self {
            path: reading.path.clone(),
            table: open.name.clone(),
            version: reading.version.clone(),
            shape: reading.shapes.get(sheet)?.clone(),
            columns: open.column_names.get(block.columns())?.to_vec(),
            anchor: known.map(|(at, id)| (*at, *id)),
            first,
            count: block.rows().count(),
        })
    }

    /// What the cells say, a row to a line (`Lines`). It reads the file on the calling thread.
    pub fn read(&self) -> Result<String, Refused> {
        self.lines().unwrap_or_else(|failure| {
            eprintln!("the database's cells were not copied: {failure}");
            Err(Refused::Unread)
        })
    }

    fn lines(&self) -> Result<Result<String, Refused>, Failure> {
        let connection = Connection::open(&self.path, Access::Reads, PAGE_PATIENCE)?;
        // All of it is asked of the file as it is now, whatever is written meanwhile. That begins
        // with the first row read: neither BEGIN nor asking for a table's columns holds the file.
        connection.run("BEGIN")?;
        connection.run("SELECT 1 FROM sqlite_schema LIMIT 1")?;
        // SQLite takes the quoted name of a column that is no longer there for the words
        // themselves, and would answer with it row after row.
        if Shape::of(&connection, &self.table)?.0 != self.shape {
            eprintln!("the database's cells were not copied: its columns changed");
            return Ok(Err(Refused::Unread));
        }
        let names: Vec<String> = self.columns.iter().map(|name| quoted(name)).collect();
        let (names, table) = (names.join(", "), &self.shape.table);
        let integer = |number: usize| Value::Integer(i64::try_from(number).unwrap_or(i64::MAX));
        // A row known by its number may have another since the file changed: they are counted
        // from the first again.
        let anchor = self
            .anchor
            .filter(|_| Version::of(&self.path) == self.version);
        // In the order the view reads them (`Shape::rows`).
        let (from, skipped) = match (self.shape.key, anchor) {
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
                return Ok(Err(Refused::TooLong));
            }
        }
        Ok(Ok(lines.text()))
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

    /// A database that something else writes to is not read again on the window's thread for a
    /// copy, and a row's number of before leads to no other row's cells.
    #[test]
    fn a_block_is_copied_from_a_file_that_changed_since_it_was_shown() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("made.db");
        let connection = Connection::open(&path, Access::Creates, PAGE_PATIENCE).expect("open");
        for sql in [
            "CREATE TABLE t (n INTEGER)",
            "WITH RECURSIVE c(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM c WHERE i < 1000) \
             INSERT INTO t SELECT i FROM c",
        ] {
            connection.run(sql).expect(sql);
        }
        // Not the reading the app keeps, which another test may take the place of.
        let mut reading = Reading::of(&path);
        assert_eq!(reading.rows(0, 500..520).len(), 20);
        connection
            .run("DELETE FROM t WHERE n <= 10")
            .expect("deleted");
        let block = Block::between((900, 0), (901, 0));
        let copied = Copied::shown(&reading, 0, block).expect("cells");
        assert!(copied.anchor.is_some());
        assert_eq!(copied.read().as_deref(), Ok("911\n912"));
        connection
            .run("ALTER TABLE t RENAME COLUMN n TO m")
            .expect("renamed");
        drop(connection);
        let gone = copied.read();
        assert_eq!(gone, Err(Refused::Unread), "the column it was asked of");
    }

    #[test]
    fn a_block_too_long_is_told_from_one_whose_columns_changed() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("made.db");
        let connection = Connection::open(&path, Access::Creates, PAGE_PATIENCE).expect("open");
        for sql in [
            "CREATE TABLE t (n INTEGER, big TEXT)",
            "INSERT INTO t VALUES (1, hex(zeroblob(40000000))), (2, 'x')",
        ] {
            connection.run(sql).expect(sql);
        }
        let reading = Reading::of(&path);
        let read = |column| {
            let block = Block::between((0, column), (1, column));
            Copied::shown(&reading, 0, block).expect("cells").read()
        };
        assert_eq!(read(1).err(), Some(Refused::TooLong));
        connection
            .run("ALTER TABLE t RENAME COLUMN n TO m")
            .expect("renamed");
        assert_eq!(read(0).err(), Some(Refused::Unread));
    }

    /// SQLite answers the quoted name of a column that is gone with the name itself.
    #[test]
    fn a_column_renamed_while_a_block_is_copied_is_never_copied_as_its_name() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("made.db");
        let connection = Connection::open(&path, Access::Creates, PAGE_PATIENCE).expect("open");
        for sql in [
            "CREATE TABLE t (n INTEGER)",
            "INSERT INTO t VALUES (1), (2)",
        ] {
            connection.run(sql).expect(sql);
        }
        let reading = Reading::of(&path);
        let copied = Copied::shown(&reading, 0, Block::between((0, 0), (1, 0))).expect("cells");
        let copying = std::sync::atomic::AtomicBool::new(true);
        let ordered = std::sync::atomic::Ordering::Relaxed;
        drop(connection);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                let connection =
                    Connection::open(&path, Access::Creates, PAGE_PATIENCE).expect("open");
                while copying.load(ordered) {
                    for sql in [
                        "ALTER TABLE t RENAME COLUMN n TO m",
                        "ALTER TABLE t RENAME COLUMN m TO n",
                    ] {
                        // One refused while the copy reads is run the next time round.
                        let _ = connection.run(sql);
                        std::thread::sleep(std::time::Duration::from_micros(300));
                    }
                }
            });
            let said: Vec<String> = (0..600).filter_map(|_| copied.read().ok()).collect();
            copying.store(false, ordered);
            let wrong = said.iter().find(|text| *text != "1\n2");
            assert_eq!(wrong, None, "of {} copies", said.len());
            assert!(!said.is_empty(), "none was copied");
        });
    }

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
            Copied::of(&path, sheet, Block::between(one, other))
                .and_then(|copied| copied.read().ok())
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

    #[test]
    fn a_copied_column_is_in_the_order_shown_when_the_key_has_its_own_collation() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("made.db");
        let connection = Connection::open(&path, Access::Creates, PAGE_PATIENCE).expect("open");
        for sql in [
            "CREATE TABLE t(k TEXT COLLATE NOCASE, v INT, note TEXT, \
         PRIMARY KEY(k COLLATE BINARY)) WITHOUT ROWID",
            "INSERT INTO t VALUES ('A', 2, 'a'), ('a', 1, 'b')",
            "CREATE INDEX t_order ON t(k, v)",
            "CREATE INDEX t_other ON t(k, note)",
        ] {
            connection.run(sql).expect(sql);
        }
        drop(connection);
        let shown: Vec<String> = super::super::rows(&path, 0, 0..2)
            .into_iter()
            .map(|row| row[2].as_ref().expect("a note").text.clone())
            .collect();
        let copied = Copied::of(&path, 0, Block::between((0, 2), (1, 2)))
            .and_then(|copied| copied.read().ok());
        assert_eq!(copied, Some(shown.join("\n")));
    }
}
