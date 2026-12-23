use super::lines::{Lines, COLUMNS};
use super::records::Records;
use super::*;
use std::io::Write as _;
use std::path::PathBuf;

/// Long enough for a loaded machine, and never waited out by a test that passes.
const PATIENT: Duration = Duration::from_secs(60);
const LINES: Lines = Lines {
    columns: COLUMNS,
    tab: 8,
};
const COMMAS: Records = Records { delimiter: b',' };

struct Folder(tempfile::TempDir);

impl Folder {
    fn new() -> Self {
        Self(tempfile::tempdir().expect("a folder"))
    }

    fn write(&self, name: &str, bytes: &[u8]) -> PathBuf {
        let path = self.0.path().join(name);
        std::fs::write(&path, bytes).expect("a file");
        path
    }
}

fn append(path: &Path, bytes: &[u8]) {
    let mut file = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    file.write_all(bytes).unwrap();
}

/// The rows `asked` as a view gets them once they are read.
fn shown<K: Kind>(long: &Long<K>, asked: Range<u64>) -> Arc<Rows<K::Row>> {
    let started = Instant::now();
    loop {
        let rows = long.rows(asked.clone());
        if rows.covers(&asked) {
            return rows;
        }
        assert!(started.elapsed() < PATIENT, "rows {asked:?} never came");
    }
}

fn numbered_lines(count: usize) -> String {
    (0..count).map(|line| format!("line {line}\n")).collect()
}

#[test]
fn any_row_of_a_file_of_many_strides_is_found() {
    let folder = Folder::new();
    let text = numbered_lines(300_000);
    let long = Long::open(&folder.write("run.log", text.as_bytes()), LINES).unwrap();
    // The line after the final break is a row of its own, as in a file read whole.
    assert_eq!(long.wait_whole(PATIENT).rows, 300_001);
    for row in [0, 1, 7_000, 150_123, 299_999] {
        let rows = shown(&long, row..row + 1);
        let line = rows.get(row).unwrap();
        assert_eq!(line.shown, format!("line {row}"));
        assert_eq!(
            text[line.start as usize..].lines().next(),
            Some(line.shown.as_str())
        );
        assert_eq!(long.row_at(line.start), Some(row));
        assert_eq!(long.row_at(line.end()), Some(row));
    }
    let last = shown(&long, 300_000..300_001);
    assert_eq!(last.get(300_000).unwrap().shown, "");
    // Only a window of rows is held.
    assert!(last.rows.len() < 2_000);
    // Rows past the end are none.
    assert!(long.rows_now(300_001..300_009).is_empty());
}

#[test]
fn a_file_of_one_enormous_line_is_rows_that_fit() {
    let folder = Folder::new();
    let line = "x".repeat(3 * 1024 * 1024);
    let long = Long::open(&folder.write("one.txt", line.as_bytes()), LINES).unwrap();
    let count = long.wait_whole(PATIENT);
    assert_eq!(count.rows, line.len().div_ceil(COLUMNS) as u64);
    assert_eq!(count.tally, COLUMNS);
    let last = long.rows_now(count.rows - 1..count.rows);
    assert_eq!(last[0].shown.len(), line.len() % COLUMNS);
}

#[test]
fn a_delimited_row_may_hold_line_breaks_and_the_file_no_last_one() {
    let folder = Folder::new();
    let text: String = (0..60_000)
        .map(|row| format!("{row},\"two\nlines, \"\"{row}\"\"\"\r\n"))
        .collect::<String>()
        + "end,\"x\ny\"";
    let long = Long::open(&folder.write("a.csv", text.as_bytes()), COMMAS).unwrap();
    let count = long.wait_whole(PATIENT);
    assert_eq!((count.rows, count.tally.len()), (60_001, 2));
    let rows = shown(&long, 59_998..60_001);
    let said = |row: u64, column: usize| rows.get(row).unwrap()[column].clone().unwrap().text;
    assert_eq!(said(59_999, 1), "two\nlines, \"59999\"");
    assert_eq!(
        (said(60_000, 0), said(60_000, 1)),
        ("end".into(), "x\ny".into())
    );
}

#[test]
fn a_quote_never_closed_makes_one_row_of_the_rest_and_costs_no_more_than_a_row() {
    let folder = Folder::new();
    let body = "a,b\n".repeat(900_000);
    let path = folder.write("open.csv", format!("one,two\nx,\"{body}").as_bytes());
    let long = Long::open(&path, COMMAS).unwrap();
    assert_eq!(long.wait_whole(PATIENT).rows, 2);
    let rows = long.rows_now(0..2);
    assert_eq!(rows.len(), 2);
    assert!(rows[1][1].as_ref().unwrap().text.starts_with("a,b\na,b"));

    // The row after one too long to read whole is still found.
    let path = folder.write("closed.csv", format!("x,\"{body}\"\nlast,1\n").as_bytes());
    let long = Long::open(&path, COMMAS).unwrap();
    assert_eq!(long.wait_whole(PATIENT).rows, 2);
    let rows = long.rows_now(0..2);
    assert_eq!(rows[1][0].as_ref().unwrap().text, "last");
}

#[test]
fn text_that_is_not_utf_8_and_a_byte_order_mark_read_right() {
    let folder = Folder::new();
    let long = Long::open(&folder.write("latin.csv", b"caf\xe9,\x80 5\n"), COMMAS).unwrap();
    long.wait_whole(PATIENT);
    let rows = long.rows_now(0..1);
    let said: Vec<_> = rows[0]
        .iter()
        .flatten()
        .map(|cell| cell.text.clone())
        .collect();
    assert_eq!(said, ["caf\u{e9}", "\u{20ac} 5"]);
    let long = Long::open(&folder.write("marked.txt", b"\xef\xbb\xbfone\ntwo"), LINES).unwrap();
    long.wait_whole(PATIENT);
    assert_eq!(long.rows_now(0..1)[0].shown, "one");
}

#[test]
fn a_file_that_only_grew_goes_on_from_where_it_was() {
    let folder = Folder::new();
    let path = folder.write("run.log", numbered_lines(200_000).as_bytes());
    let long = Long::open(&path, LINES).unwrap();
    long.wait_whole(PATIENT);
    append(&path, b"more\nand more");
    let followed = long.followed(&path).unwrap();
    assert!(followed.continues(&long));
    // What was known is known at once.
    assert!(followed.count().rows >= 200_000);
    assert_eq!(followed.wait_whole(PATIENT).rows, 200_002);
    let rows = shown(&followed, 199_999..200_002);
    let said: Vec<&str> = (199_999..200_002)
        .map(|row| rows.get(row).unwrap().shown.as_str())
        .collect();
    assert_eq!(said, ["line 199999", "more", "and more"]);
}

#[test]
fn a_last_row_that_goes_on_is_one_row() {
    let folder = Folder::new();
    let path = folder.write("a.csv", b"a,b\nc");
    let long = Long::open(&path, COMMAS).unwrap();
    assert_eq!(long.wait_whole(PATIENT).rows, 2);
    append(&path, b"d,e\nf,g\n");
    let followed = long.followed(&path).unwrap();
    assert_eq!(followed.wait_whole(PATIENT).rows, 3);
    let rows = followed.rows_now(1..2);
    assert_eq!(rows[0][0].as_ref().unwrap().text, "cd");
}

#[test]
fn a_file_written_anew_or_cut_short_is_read_from_its_start() {
    let folder = Folder::new();
    let path = folder.write("run.log", numbered_lines(100_000).as_bytes());
    let long = Long::open(&path, LINES).unwrap();
    long.wait_whole(PATIENT);
    std::fs::write(&path, "other\n".repeat(400_000)).unwrap();
    let anew = long.followed(&path).unwrap();
    assert!(!anew.continues(&long));
    assert_eq!(anew.wait_whole(PATIENT).rows, 400_001);

    // Cut short while it is open: what is gone reads as nothing, and nothing hangs.
    std::fs::write(&path, "short\n").unwrap();
    assert!(anew.rows_now(300_000..300_010).len() <= 10);
    let short = anew.followed(&path).unwrap();
    assert!(!short.continues(&anew));
    assert_eq!(short.wait_whole(PATIENT).rows, 2);
}

/// One written over in place has every byte where it was, but its rows may begin elsewhere.
#[test]
fn a_file_written_over_in_place_is_counted_again() {
    let folder = Folder::new();
    let mut text = b"a,b\n".repeat(300_000);
    let path = folder.write("a.csv", &text);
    let long = Long::open(&path, COMMAS).unwrap();
    assert_eq!(long.wait_whole(PATIENT).rows, 300_000);
    text[600_003] = b',';
    let mut file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.write_all(&text).unwrap();
    let followed = long.followed(&path).unwrap();
    assert!(followed.continues(&long));
    assert_eq!(followed.wait_whole(PATIENT).rows, 299_999);
}

/// How long the rows of a file are on the whole says nothing of the ones in view.
#[test]
fn few_long_rows_are_read_around_a_view_though_the_file_has_many_short_ones() {
    let folder = Folder::new();
    let wide = format!("{}\n", ",".repeat(200_000));
    let text = [wide.repeat(100), "a\n".repeat(2_000_000)].concat();
    let long = Long::open(&folder.write("a.csv", text.as_bytes()), COMMAS).unwrap();
    long.wait_whole(PATIENT);
    let rows = shown(&long, 40..45);
    assert!(rows.rows.len() < 30, "{} rows held", rows.rows.len());
    // They are not read again for a view that stays, and are for one that moves past them.
    assert!(!long.is_reading());
    assert!(Arc::ptr_eq(&rows, &long.rows(40..45)));
    assert!(shown(&long, 80..85).get(84).is_some());
}

#[test]
fn text_is_copied_as_the_file_has_it_up_to_a_limit() {
    let folder = Folder::new();
    let path = folder.write("a.txt", b"one\r\n\ttwo\r\n");
    let long = Long::open(&path, LINES).unwrap();
    assert_eq!(long.text(1..9).as_deref(), Some("ne\r\n\ttwo"));
    assert_eq!(long.text(0..COPIED_MOST + 1), None);
}

#[test]
fn a_file_let_go_ends_its_threads() {
    let folder = Folder::new();
    let long = Long::open(&folder.write("a.txt", b"one\n"), LINES).unwrap();
    let shared = Arc::downgrade(&long.shared);
    long.wait_whole(PATIENT);
    drop(long);
    let started = Instant::now();
    while shared.upgrade().is_some() {
        assert!(started.elapsed() < PATIENT, "a thread still holds the file");
        std::thread::yield_now();
    }
}
