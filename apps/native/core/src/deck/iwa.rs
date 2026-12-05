//! The text of a Keynote, Pages or Numbers document, read and written as lines (ADR-0015). Apple does
//! not document the form its documents are stored in; what is here is what its files show.
//!
//! A document is a zip of `.iwa` files. Each is packed (Snappy, in pieces led by their
//! length) and unpacks to objects one after another: a header that names the object and
//! gives the kind and length of each message it holds, then the messages. A run of text is a
//! message of one kind (`STORAGE`) holding the text whole, and beside it tables that say
//! where in the text each paragraph, style and attachment starts, counted in UTF-16 units.
//! What the cells of a table say is kept apart, in lists (`LIST`) the cells point into, as
//! a Numbers sheet's are.
//!
//! Each paragraph is shown as a line. Typing in a line writes the text again and moves every
//! place after the change by as much as the text grew; the document's other objects keep
//! their bytes. The picture of the document that Apple's application saved in it is not made
//! again, so the page drawn from it shows the change only once that application saves.
//!
//! Left out: a new or a removed paragraph, a change that crosses the start of a style or an
//! attachment, a cell that holds a number, a date or styled text, emptying a cell, text
//! that is empty, a presentation's templates, and the order of slides: they are shown
//! in the order their files stand in the zip.

use crate::package::{with_entry_replaced, ZipArchive, PART_MAX_BYTES};

/// The kind of message that holds a run of text.
const STORAGE: u64 = 2001;
/// The kind of message that lists what a table's cells hold, and how a list of their words
/// says so. Cells that say the same share one entry.
const LIST: u64 = 6005;
const LIST_OF_WORDS: u64 = 1;
const LIST_KIND: u64 = 1;
const LIST_ENTRY: u64 = 3;
const ENTRY_WORDS: u64 = 3;
/// The fields of a run of text that are not tables of places: its style sheet and its text.
const STORAGE_STYLES: u64 = 2;
const STORAGE_TEXT: u64 = 3;
/// A header's fields: each message it holds, and in that the message's kind and length.
const HEADER_MESSAGE: u64 = 2;
const MESSAGE_KIND: u64 = 1;
const MESSAGE_LENGTH: u64 = 3;
/// Where the text is kept, and the files there that hold a presentation's templates.
const FOLDER: &str = "Index/";
const TEMPLATES: [&str; 2] = ["Index/TemplateSlide", "Index/MasterSlide"];
const PACKED: &str = ".iwa";
/// The most a packed piece holds once unpacked.
const PIECE_BYTES: usize = 64 * 1024;
/// Stands in the text where a picture or a note is attached.
const ATTACHMENT: char = '\u{fffc}';

/// A number written seven bits to the byte, low bits first, at `at`: its value and its end.
fn number(bytes: &[u8], mut at: usize) -> Option<(u64, usize)> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *bytes.get(at)?;
        at += 1;
        value |= u64::from(byte & 0x7f) << shift;
        if byte < 0x80 {
            return Some((value, at));
        }
    }
    None
}

fn write_number(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// What a field of a message holds.
#[derive(Clone, Copy, PartialEq)]
enum Held<'a> {
    Number(u64),
    Bytes(&'a [u8]),
    /// Four or eight bytes, kept as they are.
    Fixed(&'a [u8]),
}

/// The fields of the message `bytes`, in order, each with its number.
fn fields(bytes: &[u8]) -> Option<Vec<(u64, Held<'_>)>> {
    let mut fields = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let (key, next) = number(bytes, at)?;
        let (held, next) = match key & 7 {
            0 => {
                let (value, next) = number(bytes, next)?;
                (Held::Number(value), next)
            }
            2 => {
                let (length, start) = number(bytes, next)?;
                let end = start.checked_add(usize::try_from(length).ok()?)?;
                (Held::Bytes(bytes.get(start..end)?), end)
            }
            wire @ (1 | 5) => {
                let end = next + if wire == 1 { 8 } else { 4 };
                (Held::Fixed(bytes.get(next..end)?), end)
            }
            _ => return None,
        };
        fields.push((key, held));
        at = next;
    }
    Some(
        fields
            .into_iter()
            .map(|(key, held)| (key >> 3, held))
            .collect(),
    )
}

/// A field as it is written in a message.
fn write_field(out: &mut Vec<u8>, field: u64, held: Held<'_>) {
    match held {
        Held::Number(value) => {
            write_number(out, field << 3);
            write_number(out, value);
        }
        Held::Bytes(bytes) => {
            write_number(out, field << 3 | 2);
            write_number(out, bytes.len() as u64);
            out.extend_from_slice(bytes);
        }
        Held::Fixed(bytes) => {
            write_number(out, field << 3 | if bytes.len() == 8 { 1 } else { 5 });
            out.extend_from_slice(bytes);
        }
    }
}

/// A packed piece unpacked: literal bytes, and runs copied from what has been unpacked.
fn unpacked_piece(piece: &[u8], out: &mut Vec<u8>) -> Option<()> {
    let (length, mut at) = number(piece, 0)?;
    let start = out.len();
    let end = start.checked_add(usize::try_from(length).ok()?)?;
    if end > PART_MAX_BYTES {
        return None;
    }
    while at < piece.len() {
        let tag = piece[at];
        at += 1;
        if tag & 3 == 0 {
            at = unpacked_literal(piece, tag, at, out)?;
        } else {
            at = unpacked_copy(piece, tag, at, start..end, out)?;
        }
    }
    (out.len() == end).then_some(())
}

/// The number the `count` bytes of `piece` at `at` hold, low byte first.
fn little(piece: &[u8], at: usize, count: usize) -> Option<usize> {
    let bytes = piece.get(at..at + count)?;
    Some(
        bytes
            .iter()
            .rev()
            .fold(0usize, |value, byte| value << 8 | usize::from(*byte)),
    )
}

/// The literal bytes that follow `tag`, which ends at `at`, added to `out`: where they end.
fn unpacked_literal(piece: &[u8], tag: u8, mut at: usize, out: &mut Vec<u8>) -> Option<usize> {
    let mut count = usize::from(tag >> 2);
    if count >= 60 {
        let wide = count - 59;
        count = little(piece, at, wide)?;
        at += wide;
    }
    out.extend_from_slice(piece.get(at..at + count + 1)?);
    Some(at + count + 1)
}

/// The run that `tag`, which ends at `at`, copies from what `out` holds of the piece that
/// unpacks to `whole` of it: where the tag's own bytes end.
fn unpacked_copy(
    piece: &[u8],
    tag: u8,
    at: usize,
    whole: std::ops::Range<usize>,
    out: &mut Vec<u8>,
) -> Option<usize> {
    let (count, back, wide) = match tag & 3 {
        1 => (
            usize::from(tag >> 2 & 7) + 4,
            usize::from(tag >> 5) << 8 | little(piece, at, 1)?,
            1,
        ),
        2 => (usize::from(tag >> 2) + 1, little(piece, at, 2)?, 2),
        _ => (usize::from(tag >> 2) + 1, little(piece, at, 4)?, 4),
    };
    if back == 0 || back > out.len() - whole.start || out.len() + count > whole.end {
        return None;
    }
    for _ in 0..count {
        out.push(out[out.len() - back]);
    }
    Some(at + wide)
}

/// A packed file unpacked: its pieces, each led by a nothing and its length in three bytes.
fn unpacked(packed: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < packed.len() {
        let lead = packed.get(at..at + 4)?;
        let length = usize::from(lead[1]) | usize::from(lead[2]) << 8 | usize::from(lead[3]) << 16;
        if lead[0] != 0 {
            return None;
        }
        unpacked_piece(packed.get(at + 4..at + 4 + length)?, &mut out)?;
        at += 4 + length;
    }
    Some(out)
}

/// `bytes` as a packed file: pieces of literal bytes, which is all a reader needs.
fn packed(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for piece in bytes.chunks(PIECE_BYTES) {
        let mut block = Vec::with_capacity(piece.len() + 8);
        write_number(&mut block, piece.len() as u64);
        // A literal's length less one, in three bytes after its tag.
        block.push(62 << 2);
        block.extend_from_slice(&(piece.len() as u32 - 1).to_le_bytes()[..3]);
        block.extend_from_slice(piece);
        out.push(0);
        out.extend_from_slice(&(block.len() as u32).to_le_bytes()[..3]);
        out.extend_from_slice(&block);
    }
    out
}

/// An unpacked file with each run of text and each list passed, with its kind, through
/// `message_of`, which gives the message anew or `None` to leave it. `None` when the file does not read.
fn with_messages(
    file: &[u8],
    mut message_of: impl FnMut(u64, &[u8]) -> Option<Option<Vec<u8>>>,
) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(file.len());
    let mut at = 0;
    while at < file.len() {
        let (length, start) = number(file, at)?;
        let header = file.get(start..start.checked_add(usize::try_from(length).ok()?)?)?;
        at = start + header.len();
        let mut header_now = Vec::new();
        let mut messages = Vec::new();
        for (field, held) in fields(header)? {
            let info = match held {
                Held::Bytes(info) if field == HEADER_MESSAGE => info,
                _ => {
                    write_field(&mut header_now, field, held);
                    continue;
                }
            };
            let (info_now, message) = message_now(file, &mut at, info, &mut message_of)?;
            write_field(&mut header_now, HEADER_MESSAGE, Held::Bytes(&info_now));
            messages.push(message);
        }
        write_number(&mut out, header_now.len() as u64);
        out.extend_from_slice(&header_now);
        out.extend(messages.concat());
    }
    Some(out)
}

/// The number that field `wanted` of a message's fields holds.
fn number_held(fields: &[(u64, Held<'_>)], wanted: u64) -> Option<u64> {
    fields.iter().find_map(|(field, held)| match held {
        Held::Number(value) if *field == wanted => Some(*value),
        _ => None,
    })
}

/// The message of `file` at `at` that a header says `info` of, passed through `message_of`
/// (`with_messages`): what the header says of it now, and the message. `at` moves past it.
fn message_now(
    file: &[u8],
    at: &mut usize,
    info: &[u8],
    message_of: &mut impl FnMut(u64, &[u8]) -> Option<Option<Vec<u8>>>,
) -> Option<(Vec<u8>, Vec<u8>)> {
    let info_fields = fields(info)?;
    let length = usize::try_from(number_held(&info_fields, MESSAGE_LENGTH)?).ok()?;
    let message = file.get(*at..at.checked_add(length)?)?;
    *at += length;
    let now = match number_held(&info_fields, MESSAGE_KIND)? {
        kind @ (STORAGE | LIST) => message_of(kind, message)?,
        _ => None,
    };
    let mut info_now = Vec::new();
    for (field, held) in info_fields {
        let held = match (&now, field) {
            (Some(now), MESSAGE_LENGTH) => Held::Number(now.len() as u64),
            _ => held,
        };
        write_field(&mut info_now, field, held);
    }
    Some((info_now, now.unwrap_or_else(|| message.to_vec())))
}

/// Whether `character` parts one line of a run of text from the next: the end of a
/// paragraph, a line or a page, or where something is attached.
fn parts(character: char) -> bool {
    character.is_control() || matches!(character, ATTACHMENT | '\u{2028}' | '\u{2029}')
}

/// The text of a run's message, when it holds one text that has something to read.
fn storage_text(message: &[u8]) -> Option<&str> {
    let mut texts = fields(message)?
        .into_iter()
        .filter_map(|(field, held)| match held {
            Held::Bytes(text) if field == STORAGE_TEXT => Some(text),
            _ => None,
        });
    let text = std::str::from_utf8(texts.next()?).ok()?;
    let shown = texts.next().is_none() && text.chars().any(|character| !parts(character));
    shown.then_some(text)
}

/// A run's message holding `now` for its text, the places its tables hold moved to suit.
/// `None` when the change crosses a place a table holds, or a table is not read.
fn storage_with_text(message: &[u8], was: &str, now: &str) -> Option<Vec<u8>> {
    let (was_units, now_units): (Vec<u16>, Vec<u16>) =
        (was.encode_utf16().collect(), now.encode_utf16().collect());
    let same = |pairs: &mut dyn Iterator<Item = (&u16, &u16)>| {
        pairs.take_while(|(was, now)| was == now).count()
    };
    let before = same(&mut was_units.iter().zip(&now_units));
    let room = was_units.len().min(now_units.len()) - before;
    let after = same(&mut was_units.iter().rev().zip(now_units.iter().rev())).min(room);
    // What changed stood from `before` up to `changed_end`.
    let (before, changed_end) = (before as u64, (was_units.len() - after) as u64);
    let grown = now_units.len() as i64 - was_units.len() as i64;
    let mut out = Vec::with_capacity(message.len() + now.len());
    for (field, held) in fields(message)? {
        let table = match held {
            Held::Bytes(_) if field == STORAGE_TEXT => {
                write_field(&mut out, field, Held::Bytes(now.as_bytes()));
                continue;
            }
            Held::Bytes(table) if field != STORAGE_STYLES => table,
            _ => {
                write_field(&mut out, field, held);
                continue;
            }
        };
        // A table: entries, each led by the place in the text it starts at.
        let mut table_now = Vec::new();
        for (entry_field, entry) in fields(table)? {
            let Held::Bytes(entry) = entry else {
                return None;
            };
            let entry_now = entry_moved(entry, before..changed_end, grown)?;
            write_field(&mut table_now, entry_field, Held::Bytes(&entry_now));
        }
        write_field(&mut out, field, Held::Bytes(&table_now));
    }
    Some(out)
}

/// An entry of a table of places, its place moved by `grown` when it stands after the
/// `changed` part of the text. `None` when its place is inside that part, or it leads with
/// no place.
fn entry_moved(entry: &[u8], changed: std::ops::Range<u64>, grown: i64) -> Option<Vec<u8>> {
    let (before, changed_end) = (changed.start, changed.end);
    let entry_fields = fields(entry)?;
    let Some((1, Held::Number(place))) = entry_fields.first().copied() else {
        return None;
    };
    if place > before && place < changed_end {
        return None;
    }
    let moved = place >= changed_end && place != before;
    let place = if moved {
        place.checked_add_signed(grown)?
    } else {
        place
    };
    let mut entry_now = Vec::new();
    write_field(&mut entry_now, 1, Held::Number(place));
    for (field, held) in &entry_fields[1..] {
        write_field(&mut entry_now, *field, *held);
    }
    Some(entry_now)
}

/// What an entry of a list says, when it is words on one line.
fn entry_words(entry: &[u8]) -> Option<&str> {
    let words = fields(entry)?
        .into_iter()
        .find_map(|(field, held)| match held {
            Held::Bytes(words) if field == ENTRY_WORDS => Some(words),
            _ => None,
        })?;
    let words = std::str::from_utf8(words).ok()?;
    (!words.is_empty() && !words.contains(parts)).then_some(words)
}

/// The entries of a list's message, when it lists the words of cells.
fn list_entries(message: &[u8]) -> Option<Vec<(u64, Held<'_>)>> {
    let entries = fields(message)?;
    let of_words = entries.contains(&(LIST_KIND, Held::Number(LIST_OF_WORDS)));
    of_words.then_some(entries)
}

/// The lines the message of `kind` shows: a run of text its paragraphs, a list its words.
fn lines_of(kind: u64, message: &[u8]) -> Vec<&str> {
    if kind == STORAGE {
        return storage_text(message)
            .into_iter()
            .flat_map(|text| text.split(parts))
            .collect();
    }
    list_entries(message)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|(field, held)| match held {
            Held::Bytes(entry) if field == LIST_ENTRY => entry_words(entry),
            _ => None,
        })
        .collect()
}

/// The message of `kind` showing the next of `lines` for its own (`lines_of`), or `None`
/// inside when they say what it says already.
fn with_lines<'a>(
    kind: u64,
    message: &[u8],
    lines: &mut impl Iterator<Item = &'a str>,
) -> Option<Option<Vec<u8>>> {
    let mut line = || lines.next().filter(|line| !line.contains(parts));
    if kind == STORAGE {
        return storage_with_lines(message, &mut line);
    }
    list_with_lines(message, &mut line)
}

/// A run's message with each of its lines the next that `line` gives (`with_lines`).
fn storage_with_lines<'a>(
    message: &[u8],
    line: &mut impl FnMut() -> Option<&'a str>,
) -> Option<Option<Vec<u8>>> {
    let Some(was) = storage_text(message) else {
        return Some(None);
    };
    // The run's text with each line as it is now, parted as it was.
    let mut now = String::with_capacity(was.len());
    let mut rest = was;
    loop {
        now.push_str(line()?);
        let Some(parted) = rest.find(parts) else {
            break;
        };
        let part = rest[parted..].chars().next()?;
        now.push(part);
        rest = &rest[parted + part.len_utf8()..];
    }
    Some(if now == was {
        None
    } else {
        Some(storage_with_text(message, was, &now)?)
    })
}

/// A list's message with the words of each entry the next line that `line` gives
/// (`with_lines`).
fn list_with_lines<'a>(
    message: &[u8],
    line: &mut impl FnMut() -> Option<&'a str>,
) -> Option<Option<Vec<u8>>> {
    let Some(entries) = list_entries(message) else {
        return Some(None);
    };
    let mut out = Vec::with_capacity(message.len());
    for (field, held) in entries {
        let entry = match held {
            Held::Bytes(entry) if field == LIST_ENTRY && entry_words(entry).is_some() => entry,
            _ => {
                write_field(&mut out, field, held);
                continue;
            }
        };
        // A cell is not emptied here: its entry would be left listed with nothing to say.
        let now = line().filter(|line| !line.is_empty())?;
        let mut entry_now = Vec::new();
        for (field, held) in fields(entry)? {
            let held = match held {
                Held::Bytes(_) if field == ENTRY_WORDS => Held::Bytes(now.as_bytes()),
                held => held,
            };
            write_field(&mut entry_now, field, held);
        }
        write_field(&mut out, field, Held::Bytes(&entry_now));
    }
    Some((out != message).then_some(out))
}

/// The files of the document `archive` that hold its text, in the order they stand in it.
fn text_files<'a>(archive: &'a ZipArchive) -> Vec<&'a str> {
    archive
        .entry_names()
        .filter(|name| {
            name.starts_with(FOLDER)
                && name.ends_with(PACKED)
                && !TEMPLATES
                    .iter()
                    .any(|templates| name.starts_with(templates))
        })
        .collect()
}

/// The document's text, a line to each paragraph of each run of text and to each thing its
/// tables' cells say.
pub fn said(bytes: &[u8]) -> Option<String> {
    let archive = ZipArchive::open(bytes).ok()?;
    let mut said = String::new();
    for name in text_files(&archive) {
        let file = unpacked(&archive.read_entry(name, PART_MAX_BYTES).ok()??)?;
        with_messages(&file, |kind, message| {
            for line in lines_of(kind, message) {
                said.push_str(line);
                said.push('\n');
            }
            Some(None)
        })?;
    }
    (!said.is_empty()).then_some(said)
}

/// The document `bytes` saying what the lines of `text` say (`said`): as many lines as it
/// had, each run of text and each list written again where its lines changed.
pub fn with_said(bytes: &[u8], text: &str) -> Option<Vec<u8>> {
    let archive = ZipArchive::open(bytes).ok()?;
    let mut lines = text.strip_suffix('\n')?.split('\n');
    let mut document = bytes.to_vec();
    for name in text_files(&archive) {
        let file = unpacked(&archive.read_entry(name, PART_MAX_BYTES).ok()??)?;
        let mut changed = false;
        let file_now = with_messages(&file, |kind, message| {
            let now = with_lines(kind, message, &mut lines)?;
            changed |= now.is_some();
            Some(now)
        })?;
        if changed {
            document = with_entry_replaced(&document, name, &packed(&file_now)).ok()?;
        }
    }
    let whole = lines.next().is_none() && said(&document)? == text;
    whole.then_some(document)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(fields: &[(u64, Held<'_>)]) -> Vec<u8> {
        let mut out = Vec::new();
        for (field, held) in fields {
            write_field(&mut out, *field, *held);
        }
        out
    }

    /// A table whose entries start at `places`, the second field of each a nothing.
    fn table(places: &[u64]) -> Vec<u8> {
        let entries: Vec<Vec<u8>> = places
            .iter()
            .map(|place| message(&[(1, Held::Number(*place)), (2, Held::Number(0))]))
            .collect();
        message(
            &entries
                .iter()
                .map(|entry| (1, Held::Bytes(&entry[..])))
                .collect::<Vec<_>>(),
        )
    }

    /// A file of one object holding a note of another kind and a run of text.
    fn file(text: &str, places: &[u64]) -> Vec<u8> {
        let table = table(places);
        let storage = message(&[
            (STORAGE_STYLES, Held::Bytes(&[8, 5])),
            (STORAGE_TEXT, Held::Bytes(text.as_bytes())),
            (5, Held::Bytes(&table)),
        ]);
        let note = [7u8; 5];
        let info = |kind: u64, length: usize| {
            message(&[
                (MESSAGE_KIND, Held::Number(kind)),
                (MESSAGE_LENGTH, Held::Number(length as u64)),
            ])
        };
        let (first, second) = (info(7, note.len()), info(STORAGE, storage.len()));
        let header = message(&[
            (1, Held::Number(90)),
            (HEADER_MESSAGE, Held::Bytes(&first)),
            (HEADER_MESSAGE, Held::Bytes(&second)),
        ]);
        let mut file = Vec::new();
        write_number(&mut file, header.len() as u64);
        file.extend_from_slice(&header);
        file.extend_from_slice(&note);
        file.extend_from_slice(&storage);
        file
    }

    #[test]
    fn what_a_tables_cells_say_is_typed_over_in_their_list() {
        let entry = |key: u64, words: &str| {
            message(&[
                (1, Held::Number(key)),
                (2, Held::Number(2)),
                (ENTRY_WORDS, Held::Bytes(words.as_bytes())),
            ])
        };
        let list = |words: [&str; 2]| {
            let (first, second) = (entry(1, words[0]), entry(2, words[1]));
            message(&[
                (LIST_KIND, Held::Number(LIST_OF_WORDS)),
                (2, Held::Number(3)),
                (LIST_ENTRY, Held::Bytes(&first)),
                (LIST_ENTRY, Held::Bytes(&second)),
            ])
        };
        let was = list(["Region", "Asha"]);
        assert_eq!(lines_of(LIST, &was), ["Region", "Asha"]);
        let now = with_lines(LIST, &was, &mut ["Region", "Asha Rao"].into_iter()).expect("read");
        assert_eq!(now, Some(list(["Region", "Asha Rao"])));
        assert_eq!(
            with_lines(LIST, &was, &mut ["Region", "Asha"].into_iter()),
            Some(None)
        );
        assert_eq!(
            with_lines(LIST, &was, &mut ["Region", ""].into_iter()),
            None
        );
        // A list of another kind (styles, formats) shows nothing and is left.
        let other = message(&[
            (LIST_KIND, Held::Number(4)),
            (LIST_ENTRY, Held::Bytes(&entry(1, "x"))),
        ]);
        assert!(lines_of(LIST, &other).is_empty());
        assert_eq!(with_lines(LIST, &other, &mut [].into_iter()), Some(None));
    }

    #[test]
    fn packed_pieces_unpack_with_their_copied_runs() {
        // "abcabcabcd": a literal of three, a copy of six from three back, a literal of one.
        let piece = [10, 2 << 2, b'a', b'b', b'c', (6 - 4) << 2 | 1, 3, 0, b'd'];
        let mut out = Vec::new();
        unpacked_piece(&piece, &mut out).expect("unpacked");
        assert_eq!(out, b"abcabcabcd");
        let long: Vec<u8> = (0..150_000u32).map(|at| at as u8).collect();
        assert_eq!(unpacked(&packed(&long)), Some(long));
        assert_eq!(unpacked(&[0, 3, 0, 0, 9, 0, b'a']), None);
    }

    #[test]
    fn a_documents_text_is_typed_in_and_the_places_after_it_move() {
        let text = "Hire two\nOpen \u{fffc} Leeds";
        let zip = |file: &[u8]| {
            crate::package::tests::zip_of(
                &[
                    ("Index/Slide.iwa", &packed(file)[..]),
                    ("Index/TemplateSlide-1.iwa", &packed(file)[..]),
                ],
                false,
            )
        };
        let document = zip(&file(text, &[0, 9, 15]));
        assert_eq!(
            said(&document).as_deref(),
            Some("Hire two\nOpen \n Leeds\n")
        );
        let typed = with_said(&document, "Hire two people\nOpen \n Leeds\n").expect("typed");
        assert_eq!(
            said(&typed).as_deref(),
            Some("Hire two people\nOpen \n Leeds\n")
        );
        // The second paragraph and the attachment start seven further on; the rest is as it was.
        let archive = ZipArchive::open(&typed).expect("a zip");
        let now = unpacked(
            &archive
                .read_entry("Index/Slide.iwa", PART_MAX_BYTES)
                .expect("read")
                .expect("held"),
        );
        assert_eq!(
            now,
            Some(file("Hire two people\nOpen \u{fffc} Leeds", &[0, 16, 22]))
        );
        // Typing at a paragraph's start leaves its place; one more or fewer line is refused.
        let led = with_said(&document, "Hire two\nNow open \n Leeds\n").expect("typed");
        let archive = ZipArchive::open(&led).expect("a zip");
        let now = unpacked(
            &archive
                .read_entry("Index/Slide.iwa", PART_MAX_BYTES)
                .expect("read")
                .expect("held"),
        );
        assert_eq!(
            now,
            Some(file("Hire two\nNow open \u{fffc} Leeds", &[0, 9, 19]))
        );
        assert_eq!(with_said(&document, "Hire two\nOpen \n"), None);
        assert_eq!(
            with_said(&document, "Hire two\nOpen \n Leeds\nmore\n"),
            None
        );
        // A change over the start of a style is refused.
        let styled = zip(&file("Hire two", &[0, 6]));
        assert_eq!(with_said(&styled, "Hire you\n"), None);
        assert!(with_said(&styled, "Hire twos\n").is_some());
    }
}
