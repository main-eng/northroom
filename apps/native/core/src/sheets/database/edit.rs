//! Changes one cell of a database table (ADR-0015). The change is an `UPDATE` of one column of
//! one row, found by its row id and run by the system's own SQLite, so the file is written by
//! the engine that owns its format: indexes follow, constraints hold, and another program's
//! lock is waited for. Nothing here writes the file's pages.
//!
//! A cell takes a change only when the change can be that cell's alone: a real table with a row
//! id and no triggers, and a column that is stored and not part of the primary key. A blob is
//! not text and takes none. What is typed keeps the kind of value the cell held: text stays
//! text, and a number is stored as one when it reads as one.

use super::{quoted, real_text, with_reading, Shape, VIEW_PATIENCE};
use crate::sheets::layout::Table;
use crate::sheets::spreadsheet::is_decimal;
use crate::sheets::sqlite::{Access, Connection, Failure, Value};
use std::path::Path;

/// A change made to one cell: its table and column as SQL names them, its row's id, and the
/// value before and after.
#[derive(Clone, Debug, PartialEq)]
pub struct Changed {
    table: String,
    column: String,
    key: &'static str,
    id: i64,
    pub before: Value,
    pub after: Value,
}

/// A cell found in its database, on a connection that can write it.
struct Found {
    connection: Connection,
    table: String,
    column: String,
    key: &'static str,
    id: i64,
    value: Value,
}

fn first(connection: &Connection, sql: &str, values: &[Value]) -> Result<Option<Value>, Failure> {
    let mut statement = connection.prepare(sql)?;
    statement.bind(values)?;
    Ok(statement.step()?.then(|| statement.value(0)))
}

/// Whether a change to `column` of the table named `name` is that column's alone: the table is
/// not virtual and has no triggers, and the column is stored and outside the primary key.
fn changes_alone(connection: &Connection, name: &str, column: &str) -> Result<bool, Failure> {
    let named = [Value::Text(name.to_owned())];
    let made = first(
        connection,
        "SELECT sql FROM sqlite_master WHERE type = 'table' AND name = ?",
        &named,
    )?;
    let Some(Value::Text(made)) = made else {
        return Ok(false);
    };
    let is_virtual = made
        .split_whitespace()
        .nth(1)
        .is_some_and(|word| word.eq_ignore_ascii_case("virtual"));
    let triggers = first(
        connection,
        "SELECT count(*) FROM sqlite_master WHERE type = 'trigger' AND tbl_name = ? COLLATE NOCASE",
        &named,
    )?;
    if is_virtual || triggers != Some(Value::Integer(0)) {
        return Ok(false);
    }
    // Each column: its position, name, type, whether it refuses NULL, its default, its place
    // in the primary key (0 for none), and whether it is hidden or generated (0 for neither).
    let mut columns = connection.prepare(&format!("PRAGMA table_xinfo({})", quoted(name)))?;
    while columns.step()? {
        if columns.value(1) == Value::Text(column.to_owned()) {
            return Ok(
                columns.value(5) == Value::Integer(0) && columns.value(6) == Value::Integer(0)
            );
        }
    }
    Ok(false)
}

/// The id of row `row` of the table `shape` queries, counted in row id order from the nearest
/// earlier row whose id is known (`anchor`: its index and id).
fn row_id(
    connection: &Connection,
    shape: &Shape,
    key: &str,
    anchor: Option<(usize, i64)>,
    row: usize,
) -> Result<Option<i64>, Failure> {
    let table = &shape.table;
    let integer = |number: usize| Value::Integer(i64::try_from(number).unwrap_or(i64::MAX));
    let found = match anchor {
        Some((at, id)) if at == row => return Ok(Some(id)),
        Some((at, id)) => first(
            connection,
            &format!("SELECT {key} FROM {table} WHERE {key} > ? ORDER BY {key} LIMIT 1 OFFSET ?"),
            &[Value::Integer(id), integer(row - at - 1)],
        )?,
        None => first(
            connection,
            &format!("SELECT {key} FROM {table} ORDER BY {key} LIMIT 1 OFFSET ?"),
            &[integer(row)],
        )?,
    };
    Ok(match found {
        Some(Value::Integer(id)) => Some(id),
        _ => None,
    })
}

/// The cell at `row`, `column` of table `sheet` of the database at `path`, when it takes a
/// change.
fn found(path: &Path, sheet: usize, row: usize, column: usize) -> Option<Found> {
    let (name, column, shape, anchor) = with_reading(path, |reading| {
        let Table::Database(workbook) = &reading.table else {
            return None;
        };
        let open = workbook.sheets.get(sheet)?;
        let anchor = reading
            .anchors
            .get(sheet)?
            .range(..=row)
            .next_back()
            .map(|(at, id)| (*at, *id));
        Some((
            open.name.clone(),
            open.column_names.get(column)?.clone(),
            reading.shapes.get(sheet)?.clone(),
            anchor,
        ))
    })?;
    let key = shape.key?;
    let read = || -> Result<Option<Found>, Failure> {
        let connection = Connection::open(path, Access::Writes, VIEW_PATIENCE)?;
        if !changes_alone(&connection, &name, &column)? {
            return Ok(None);
        }
        let Some(id) = row_id(&connection, &shape, key, anchor, row)? else {
            return Ok(None);
        };
        let table = shape.table.clone();
        let column = quoted(&column);
        let value = first(
            &connection,
            &format!("SELECT {column} FROM {table} WHERE {key} = ?"),
            &[Value::Integer(id)],
        )?;
        Ok(value.map(|value| Found {
            connection,
            table,
            column,
            key,
            id,
            value,
        }))
    };
    read().unwrap_or_else(|failure| {
        eprintln!("the database's cell was not read: {failure}");
        None
    })
}

/// A value as it is typed over: nothing for NULL, a number as the view shows it, text whole.
/// `None` for a blob, which is not text.
fn typed_over(value: &Value) -> Option<String> {
    Some(match value {
        Value::Null => String::new(),
        Value::Integer(number) => number.to_string(),
        Value::Real(number) => real_text(*number),
        Value::Text(text) => text.clone(),
        Value::Blob(_) => return None,
    })
}

/// The value `typed` stores in a cell that held `before`. Text stays text, emptied or not. Any
/// other cell takes NULL for nothing typed, a whole number or a real number when `typed` reads
/// as one (and not as a code with leading zeros), and text otherwise. `None` for a blob.
fn typed_value(before: &Value, typed: &str) -> Option<Value> {
    let digits = typed.trim_start_matches(['+', '-']);
    let padded = digits.len() > 1 && digits.starts_with('0') && !digits.starts_with("0.");
    let number = is_decimal(typed) && !padded;
    Some(match before {
        Value::Blob(_) => return None,
        Value::Text(_) => Value::Text(typed.to_owned()),
        _ if typed.is_empty() => Value::Null,
        _ => match (typed.parse::<i64>(), typed.parse::<f64>()) {
            (Ok(whole), _) if number => Value::Integer(whole),
            (_, Ok(real)) if number && real.is_finite() => Value::Real(real),
            _ => Value::Text(typed.to_owned()),
        },
    })
}

/// Stores `value` in the cell `found` is, and nothing else: one row changes or none does.
fn store(found: &Found, value: &Value) -> Result<bool, Failure> {
    let Found {
        connection,
        table,
        column,
        key,
        id,
        ..
    } = found;
    // A change a foreign key forbids is refused by the database, as its own programs would be.
    connection.run("PRAGMA foreign_keys = ON")?;
    connection.run("BEGIN IMMEDIATE")?;
    let mut update =
        connection.prepare(&format!("UPDATE {table} SET {column} = ? WHERE {key} = ?"))?;
    update.bind(&[value.clone(), Value::Integer(*id)])?;
    while update.step()? {}
    drop(update);
    if connection.changes() != 1 {
        connection.run("ROLLBACK")?;
        return Ok(false);
    }
    connection.run("COMMIT")?;
    Ok(true)
}

/// What the cell at `row`, `column` of table `sheet` of the database at `path` is typed over;
/// `None` when it takes no change.
pub fn cell_text(path: &Path, sheet: usize, row: usize, column: usize) -> Option<String> {
    typed_over(&found(path, sheet, row, column)?.value)
}

/// Makes the cell at `row`, `column` of table `sheet` of the database at `path` hold what
/// `typed` stores (`typed_value`). `None` when nothing changed: the cell takes no change, it
/// already held that, or the database refused it.
pub fn set_cell(
    path: &Path,
    sheet: usize,
    row: usize,
    column: usize,
    typed: &str,
) -> Option<Changed> {
    let found = found(path, sheet, row, column)?;
    let after = typed_value(&found.value, typed).filter(|after| *after != found.value)?;
    match store(&found, &after) {
        Ok(true) => {
            super::committed(path);
            Some(Changed {
                table: found.table.clone(),
                column: found.column.clone(),
                key: found.key,
                id: found.id,
                before: found.value.clone(),
                after,
            })
        }
        Ok(false) => None,
        Err(failure) => {
            eprintln!("the database's cell was not changed: {failure}");
            None
        }
    }
}

/// Puts `value` in the cell `change` changed: its `before` to take the change back, its `after`
/// to make it again. False when the row is gone or the database refused.
pub fn put(path: &Path, change: &Changed, value: &Value) -> bool {
    let stored = Connection::open(path, Access::Writes, VIEW_PATIENCE).and_then(|connection| {
        store(
            &Found {
                connection,
                table: change.table.clone(),
                column: change.column.clone(),
                key: change.key,
                id: change.id,
                value: Value::Null,
            },
            value,
        )
    });
    if matches!(stored, Ok(true)) {
        super::committed(path);
    }
    stored.unwrap_or_else(|failure| {
        eprintln!("the database's cell was not changed: {failure}");
        false
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::time::Duration;

    fn made(folder: &Path, statements: &[&str]) -> PathBuf {
        let file = folder.join("made.db");
        let connection =
            Connection::open(&file, Access::Creates, Duration::from_secs(30)).expect("open");
        for statement in statements {
            connection.run(statement).expect(statement);
        }
        file
    }

    /// Every value of the table `table`, in row id order.
    fn held(file: &Path, table: &str) -> Vec<Vec<Value>> {
        let connection =
            Connection::open(file, Access::Reads, Duration::from_secs(30)).expect("open");
        let mut rows = Vec::new();
        let mut statement = connection
            .prepare(&format!("SELECT * FROM {table} ORDER BY rowid"))
            .expect("prepare");
        while statement.step().expect("step") {
            rows.push(statement.row());
        }
        rows
    }

    fn text(text: &str) -> Value {
        Value::Text(text.into())
    }

    #[test]
    fn what_is_typed_keeps_the_kind_of_value_the_cell_held() {
        assert_eq!(typed_value(&text("a"), "12"), Some(text("12")));
        assert_eq!(typed_value(&text("a"), ""), Some(text("")));
        assert_eq!(
            typed_value(&Value::Integer(1), "12"),
            Some(Value::Integer(12))
        );
        assert_eq!(
            typed_value(&Value::Integer(1), "1.5"),
            Some(Value::Real(1.5))
        );
        assert_eq!(
            typed_value(&Value::Real(1.0), "-2"),
            Some(Value::Integer(-2))
        );
        assert_eq!(typed_value(&Value::Null, "007"), Some(text("007")));
        assert_eq!(typed_value(&Value::Null, "words"), Some(text("words")));
        assert_eq!(typed_value(&Value::Integer(1), ""), Some(Value::Null));
        assert_eq!(typed_value(&Value::Blob(vec![1]), "x"), None);
        assert_eq!(typed_over(&Value::Real(2.0)).as_deref(), Some("2.0"));
        assert_eq!(typed_over(&Value::Null).as_deref(), Some(""));
        assert_eq!(typed_over(&Value::Blob(vec![1])), None);
    }

    #[test]
    fn one_cell_changes_and_is_put_back_and_every_other_value_stays() {
        let folder = tempfile::tempdir().expect("folder");
        let file = made(
            folder.path(),
            &[
                "CREATE TABLE people (name TEXT, age INTEGER, note)",
                "CREATE INDEX by_age ON people (age)",
                "INSERT INTO people VALUES ('Ada', 36, NULL), ('Grace', 45, x'01'), ('Linus', 21, 'hi')",
                "DELETE FROM people WHERE name = 'Ada'",
            ],
        );
        let before = held(&file, "people");
        // Row 0 is Grace now: rows are counted, not numbered by id.
        assert_eq!(cell_text(&file, 0, 0, 1).as_deref(), Some("45"));
        let change = set_cell(&file, 0, 0, 1, "46").expect("changed");
        assert_eq!(
            (&change.before, &change.after),
            (&Value::Integer(45), &Value::Integer(46))
        );
        let mut expected = before.clone();
        expected[0][1] = Value::Integer(46);
        assert_eq!(held(&file, "people"), expected);
        // The index followed the change.
        let connection = Connection::open(&file, Access::Reads, Duration::from_secs(30)).unwrap();
        let by_index = first(
            &connection,
            "SELECT name FROM people INDEXED BY by_age WHERE age = 46",
            &[],
        );
        assert_eq!(by_index, Ok(Some(text("Grace"))));
        drop(connection);
        assert!(put(&file, &change, &change.before));
        assert_eq!(held(&file, "people"), before);
        // Typing what a cell holds changes nothing; a blob takes no change.
        assert_eq!(set_cell(&file, 0, 1, 0, "Linus"), None);
        assert_eq!(cell_text(&file, 0, 0, 2), None);
        assert_eq!(set_cell(&file, 0, 0, 2, "x"), None);
        assert_eq!(
            set_cell(&file, 0, 1, 2, "").map(|change| change.after),
            Some(text(""))
        );
    }

    #[test]
    fn a_cell_whose_change_would_not_be_its_alone_takes_none() {
        let folder = tempfile::tempdir().expect("folder");
        let file = made(
            folder.path(),
            &[
                "CREATE TABLE keyed (id INTEGER PRIMARY KEY, name TEXT NOT NULL, twice AS (id * 2) STORED)",
                "INSERT INTO keyed (id, name) VALUES (1, 'a')",
                "CREATE TABLE watched (name TEXT)",
                "INSERT INTO watched VALUES ('a')",
                "CREATE TRIGGER on_change AFTER UPDATE ON watched BEGIN DELETE FROM keyed; END",
                "CREATE TABLE plain (code TEXT PRIMARY KEY, name TEXT) WITHOUT ROWID",
                "INSERT INTO plain VALUES ('k', 'a')",
            ],
        );
        // A primary key, a generated column, a table with a trigger, a table with no row id.
        assert_eq!(cell_text(&file, 0, 0, 0), None);
        assert_eq!(cell_text(&file, 0, 0, 2), None);
        assert_eq!(cell_text(&file, 1, 0, 0), None);
        assert_eq!(cell_text(&file, 2, 0, 1), None);
        // What the database refuses changes nothing: text cannot become NULL here.
        assert_eq!(cell_text(&file, 0, 0, 1).as_deref(), Some("a"));
        assert!(set_cell(&file, 0, 0, 1, "b").is_some());
        assert_eq!(set_cell(&file, 0, 9, 1, "b"), None);
        assert_eq!(held(&file, "watched"), [vec![text("a")]]);
    }
}
