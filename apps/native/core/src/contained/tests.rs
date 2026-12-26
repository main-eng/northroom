//! Files no program wrote: those that once ended the app or never finished, and the fixtures
//! with some of their bytes changed. Each must be read or refused, soon, by a reader that does
//! not panic.

use super::{contained, STOPPED};
use crate::deck::Kind;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

/// How long one file may take, on a busy machine and in a debug build.
const SOON: Duration = Duration::from_secs(60);

#[test]
fn a_reader_that_panics_makes_nothing_and_ends_nothing() {
    assert_eq!(contained(|| 7), Some(7));
    let none: Vec<u8> = Vec::new();
    assert_eq!(contained(|| none[0]), None);
    assert_eq!(STOPPED.get(), 1);
}

/// Reads the file at `path` as the views that show its kind do.
fn read(path: &Path) {
    let name = path.file_name().expect("a name").to_string_lossy();
    let kind = Kind::of_name(&name);
    if let Some(kind) = kind {
        let deck = crate::deck::read(path, kind, &mut crate::text::typeset::width);
        if let (Kind::Pdf, Ok(deck)) = (kind, deck) {
            let bytes = || std::fs::read(path).expect("the file");
            for page in 0..deck.slides.len().min(3) {
                let _ = crate::pdf::page_text(bytes(), None, page);
                let _ = crate::pdf::page_links(bytes(), None, page);
                let _ = crate::pdf::render_layer(bytes(), None, page, 0);
                let _ = crate::pdf::extract_picture(bytes(), None, page, 0);
            }
        }
        return;
    }
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    if crate::mesh::is_mesh_extension(&extension) {
        let _ = contained(|| crate::mesh::read(path));
    } else {
        let _ = crate::sheets::workbook::read(path);
    }
}

/// Reads each of `files`, writing it as its name in a folder first, and says which stopped its
/// reader or was not read soon. A full stack ends the test itself, with the file left behind.
/// A font may stop its reader: `read-fonts`, to its newest version (0.47), panics on a glyph
/// that says it has no points, and `contained` is what keeps that to the font.
fn unread(files: impl Iterator<Item = (String, Vec<u8>)>) -> Vec<String> {
    let folder = tempfile::tempdir().expect("a folder").keep();
    let mut wrong = Vec::new();
    for (name, bytes) in files {
        let path = folder.join(&name);
        std::fs::write(&path, bytes).expect("written");
        let (done, waits) = mpsc::channel();
        let reads = path.clone();
        // As much stack as a thread the app starts has, the least a reader is given. A debug
        // build's calls take more of it.
        let stack = if cfg!(debug_assertions) { 8 } else { 2 };
        std::thread::Builder::new()
            .stack_size(stack << 20)
            .spawn(move || {
                read(&reads);
                let _ = done.send(STOPPED.get());
            })
            .expect("a thread");
        let is_font = Kind::of_name(&name) == Some(Kind::Font);
        match waits.recv_timeout(SOON) {
            Ok(stopped) if stopped == 0 || is_font => std::fs::remove_file(&path).expect("removed"),
            Ok(_) => wrong.push(format!("{} stopped its reader", path.display())),
            Err(_) => wrong.push(format!("{} was not read soon", path.display())),
        }
    }
    if wrong.is_empty() {
        std::fs::remove_dir_all(folder).expect("removed");
    }
    wrong
}

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures")
}

/// The files under `folder`, by their paths, in the order of those.
fn files_in(folder: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut entries: Vec<PathBuf> = std::fs::read_dir(folder)
        .expect("a folder")
        .map(|entry| entry.expect("an entry").path())
        .collect();
    entries.sort();
    for path in entries {
        if path.is_dir() {
            files.extend(files_in(&path));
        } else {
            files.push(path);
        }
    }
    files
}

/// Numbers that look random and are the same at every run (splitmix64).
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, most: usize) -> usize {
        (self.next() % most.max(1) as u64) as usize
    }
}

/// Numbers written in text that readers trip on.
const ODD_NUMBERS: [&str; 8] = [
    "-1",
    "0",
    "1",
    "65535",
    "4294967295",
    "99999999999999999999",
    "1e39",
    "-0.00001",
];
/// The same in bytes, whichever way round.
const ODD_BYTES: [[u8; 4]; 6] = [
    [0; 4],
    [0xff; 4],
    [0xff, 0xff, 0xff, 0x7f],
    [0x7f, 0xff, 0xff, 0xff],
    [0, 0, 0, 0x80],
    [1, 0, 0, 0],
];

/// Changes `bytes` in one to four places.
fn change(bytes: &mut Vec<u8>, dice: &mut Dice) {
    for _ in 0..=dice.below(4) {
        if bytes.len() < 8 {
            return;
        }
        let at = dice.below(bytes.len() - 4);
        match dice.below(6) {
            0 => bytes[at] = dice.next() as u8,
            1 => bytes[at..at + 4].copy_from_slice(&ODD_BYTES[dice.below(ODD_BYTES.len())]),
            2 => bytes[at..at + 2].copy_from_slice(&ODD_BYTES[dice.below(ODD_BYTES.len())][..2]),
            3 if dice.below(4) == 0 => bytes.truncate(at),
            // A stretch said twice, as an object or a record in itself is.
            4 => {
                let from = dice.below(bytes.len());
                let length = dice.below(200).min(bytes.len() - from);
                let again = bytes[from..from + length].to_vec();
                bytes.splice(at..at, again);
            }
            // The next number in the text.
            _ => {
                let Some(start) = bytes[at..].iter().position(u8::is_ascii_digit) else {
                    continue;
                };
                let start = at + start;
                let is_part = |byte: &u8| !byte.is_ascii_digit() && *byte != b'.';
                let length = bytes[start..].iter().position(is_part);
                let end = length.map_or(bytes.len(), |length| start + length);
                let odd = ODD_NUMBERS[dice.below(ODD_NUMBERS.len())];
                bytes.splice(start..end, odd.bytes());
            }
        }
    }
}

/// `file` changed: one of its parts when it is a zip, whose checksums would refuse the rest.
fn damaged(file: &[u8], dice: &mut Dice) -> Vec<u8> {
    let parts: Vec<String> = crate::package::list(file)
        .unwrap_or_default()
        .into_iter()
        .map(|entry| entry.name)
        .filter(|name| !name.ends_with('/'))
        .collect();
    if !parts.is_empty() && dice.below(8) > 0 {
        let part = &parts[dice.below(parts.len())];
        let read = crate::package::ZipArchive::open(file)
            .and_then(|archive| archive.read_entry(part, 1 << 24));
        if let Ok(Some(mut bytes)) = read {
            change(&mut bytes, dice);
            if let Ok(made) = crate::package::with_entry_replaced(file, part, &bytes) {
                return made;
            }
        }
    }
    let mut bytes = file.to_vec();
    change(&mut bytes, dice);
    bytes
}

/// The files that ended the app or never finished before 2026-12-26, by what each has.
fn known() -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = files_in(&fixtures().join("damaged"))
        .into_iter()
        .map(|path| {
            let name = path.file_name().expect("a name").to_string_lossy();
            (
                name.into_owned(),
                std::fs::read(&path).expect("the fixture"),
            )
        })
        .collect();
    // A calculator of 400,000 blocks in one another: `roll.pdf` with its program made longer.
    let roll = std::fs::read(fixtures().join("damaged/roll.pdf")).expect("the fixture");
    let program = b"{1 10 9 roll}";
    let at = (0..roll.len())
        .find(|&at| roll[at..].starts_with(program))
        .expect("the program");
    let mut braces = roll[..at].to_vec();
    braces.extend(std::iter::repeat_n(b'{', 400_000));
    braces.extend_from_slice(&roll[at + program.len()..]);
    files.push(("braces.pdf".to_owned(), braces));
    // As deep as a part may go: tables in tables, and groups in groups.
    let deep = |file: &str, part: &str, after: &str, (open, close): (&str, &str), most: usize| {
        let file = std::fs::read(fixtures().join(file)).expect("the fixture");
        let read = crate::package::ZipArchive::open(&file)
            .and_then(|archive| archive.read_entry(part, 1 << 24))
            .expect("read")
            .expect("the part");
        let text = String::from_utf8(read).expect("text");
        let (before, rest) = text.split_at(text.rfind(after).expect("a place") + after.len());
        let made = format!("{before}{}{}{rest}", open.repeat(most), close.repeat(most));
        crate::package::with_entry_replaced(&file, part, made.as_bytes()).expect("made")
    };
    let tables = deep(
        "flow/Wholesale letter.docx",
        "word/document.xml",
        "</w:p>",
        ("<w:tbl><w:tr><w:tc><w:p/>", "</w:tc></w:tr></w:tbl>"),
        83,
    );
    files.push(("tables.docx".to_owned(), tables));
    let groups = deep(
        "deck/python-pptx.pptx",
        "ppt/slides/slide1.xml",
        "</p:sp>",
        ("<p:grpSp>", "</p:grpSp>"),
        250,
    );
    files.push(("groups.pptx".to_owned(), groups));
    files
}

#[test]
fn files_that_once_ended_the_app_are_read_or_refused() {
    assert_eq!(unread(known().into_iter()), Vec::<String>::new());
    // One whose reader panics is refused as any damaged file is.
    let glyph = fixtures().join("damaged/glyph.ttf");
    let refused = crate::deck::read(&glyph, Kind::Font, &mut crate::text::typeset::width);
    assert!(refused.is_err());
    assert_eq!(STOPPED.get(), 1);
}

/// `NORTHROOM_DAMAGE_ROUNDS` sets how many times each fixture is changed, for a longer look
/// after a reader is changed, and `NORTHROOM_DAMAGE_SEED` where the numbers start.
#[test]
fn a_file_changed_anywhere_is_read_or_refused() {
    let setting = |name: &str| std::env::var(name).ok()?.parse::<u64>().ok();
    let rounds = setting("NORTHROOM_DAMAGE_ROUNDS").unwrap_or(4);
    let mut dice = Dice(setting("NORTHROOM_DAMAGE_SEED").unwrap_or(1));
    let files: Vec<PathBuf> = files_in(&fixtures())
        .into_iter()
        .filter(|path| {
            let extension = path.extension().unwrap_or_default().to_string_lossy();
            !matches!(&*extension, "json" | "py" | "cff" | "jp2" | "jpg" | "png")
        })
        .collect();
    let changed = (0..rounds).flat_map(|round| {
        files
            .iter()
            .map(move |path| (round, path))
            .collect::<Vec<_>>()
    });
    let made = changed.map(|(round, path)| {
        let name = path.file_name().expect("a name").to_string_lossy();
        let file = std::fs::read(path).expect("the fixture");
        (format!("{round} {name}"), damaged(&file, &mut dice))
    });
    assert_eq!(unread(made), Vec::<String>::new());
}
