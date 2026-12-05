//! The title a Matroska or WebM film carries, read and written as a line of text (ADR-0015).
//! It is written over where it stands, in the room it has: a shorter one is padded with
//! nothing, as the format allows, so no other part of the film moves and its index of
//! places stays true.
//!
//! Left out: a film with no title, and a title longer than the room the film gave it. Either
//! would move every part after it, and the places the film's index holds with them.

/// The parts walked to reach the title, by the number each is marked with.
const SEGMENT: u32 = 0x1853_8067;
const INFO: u32 = 0x1549_a966;
const TITLE: u32 = 0x7ba9;
/// The first part that holds film itself: nothing sought stands after it.
const CLUSTER: u32 = 0x1f43_b675;
/// A check of the part it stands first in: four bytes, low byte first, over all that follows
/// it there.
const CHECK: u8 = 0xbf;
const CHECK_BYTES: usize = 6;
/// The most bytes a number takes.
const NUMBER_MAX_BYTES: usize = 8;
const LINE: &str = "Title: ";

/// A number of the kind the format marks its parts and their lengths with, at `at`: its
/// value, with its leading mark kept when `marked`, and how many bytes it takes.
fn number(bytes: &[u8], at: usize, marked: bool) -> Option<(u64, usize)> {
    let first = *bytes.get(at)?;
    let length = first.leading_zeros() as usize + 1;
    if length > NUMBER_MAX_BYTES {
        return None;
    }
    let rest = bytes.get(at + 1..at + length)?;
    let first = if marked {
        first
    } else {
        (u16::from(first) & (0xff >> length)) as u8
    };
    let value = rest.iter().fold(u64::from(first), |value, byte| {
        value << 8 | u64::from(*byte)
    });
    Some((value, length))
}

/// Where the part marked `wanted` holds its content, among the parts that stand one after
/// another in `within`. A part whose length is not given runs to the end.
fn part(
    bytes: &[u8],
    within: std::ops::Range<usize>,
    wanted: u32,
) -> Option<std::ops::Range<usize>> {
    let mut at = within.start;
    while at < within.end {
        let (mark, mark_bytes) = number(bytes, at, true)?;
        let (length, length_bytes) = number(bytes, at + mark_bytes, false)?;
        let start = at + mark_bytes + length_bytes;
        let unknown = length == (1 << (7 * length_bytes)) - 1;
        let end = if unknown {
            within.end
        } else {
            start.checked_add(usize::try_from(length).ok()?)?
        };
        if mark == u64::from(wanted) {
            return (end <= within.end).then_some(start..end);
        }
        if mark == u64::from(CLUSTER) {
            return None;
        }
        at = end;
    }
    None
}

/// Whether the part at `within` starts with a check of itself.
fn checked(bytes: &[u8], within: &std::ops::Range<usize>) -> bool {
    bytes.get(within.start..within.start + 2) == Some(&[CHECK, 0x84])
}

/// Where the film `bytes` holds its title, and the part it stands in, whose check a new
/// title changes. A film that checks the whole of itself is left alone.
fn title(bytes: &[u8]) -> Option<(std::ops::Range<usize>, std::ops::Range<usize>)> {
    let segment = part(bytes, 0..bytes.len(), SEGMENT)?;
    if checked(bytes, &segment) {
        return None;
    }
    let info = part(bytes, segment, INFO)?;
    Some((part(bytes, info.clone(), TITLE)?, info))
}

/// The film's title as a line: `Title: A walk`.
pub fn said(bytes: &[u8]) -> Option<String> {
    let held = &bytes[title(bytes)?.0];
    let end = held
        .iter()
        .position(|byte| *byte == 0)
        .unwrap_or(held.len());
    let said = std::str::from_utf8(&held[..end]).ok()?;
    (!said.contains(char::is_control)).then(|| format!("{LINE}{said}\n"))
}

/// The film `bytes` titled as the line `text` says, when the title fits where the old one
/// stood. Every other byte of the film is as it was.
pub fn with_said(bytes: &[u8], text: &str) -> Option<Vec<u8>> {
    let (room, info) = title(bytes)?;
    let wanted = text.strip_prefix(LINE)?.strip_suffix('\n')?;
    if wanted.is_empty() || wanted.len() > room.len() || wanted.contains(char::is_control) {
        return None;
    }
    let mut titled = bytes.to_vec();
    titled[room.clone()].fill(0);
    titled[room.start..room.start + wanted.len()].copy_from_slice(wanted.as_bytes());
    if checked(bytes, &info) {
        let mut check = flate2::Crc::new();
        check.update(&titled[info.start + CHECK_BYTES..info.end]);
        titled[info.start + 2..info.start + CHECK_BYTES]
            .copy_from_slice(&check.sum().to_le_bytes());
    }
    Some(titled)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_films_title_is_written_over_in_its_room_and_nothing_else_moves() {
        // A header, then a segment of unknown length holding a void, its info and a cluster.
        let mut film = vec![0x1a, 0x45, 0xdf, 0xa3, 0x81, 0];
        // The segment's length is written in eight bytes, and its info checks itself.
        film.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 1, 0, 0, 0, 0, 0, 0, 33]);
        film.extend_from_slice(&[0xec, 0x82, 0, 0]);
        film.extend_from_slice(&[0x15, 0x49, 0xa9, 0x66, 0x92, 0xbf, 0x84, 0, 0, 0, 0]);
        film.extend_from_slice(&[0x7b, 0xa9, 0x86]);
        film.extend_from_slice(b"A walk");
        film.extend_from_slice(&[0x44, 0x89, 0x80, 0x1f, 0x43, 0xb6, 0x75, 0x81, 7]);
        let check_of = |film: &[u8]| {
            let mut check = flate2::Crc::new();
            check.update(&film[33..45]);
            check.sum().to_le_bytes()
        };
        let sum = check_of(&film);
        film[29..33].copy_from_slice(&sum);
        assert_eq!(said(&film).as_deref(), Some("Title: A walk\n"));
        let titled = with_said(&film, "Title: Run\n").expect("titled");
        assert_eq!(said(&titled).as_deref(), Some("Title: Run\n"));
        assert_eq!(titled.len(), film.len());
        assert_eq!(titled[29..33], check_of(&titled));
        assert_eq!(with_said(&titled, "Title: A walk\n"), Some(film.clone()));
        assert_eq!(with_said(&film, "Title: A longer walk\n"), None);
        assert_eq!(with_said(&film, "A walk\n"), None);
        // A film with no title has no room for one.
        let mut bare = film[..22].to_vec();
        bare[17] = 5;
        bare.extend_from_slice(&[0x15, 0x49, 0xa9, 0x66, 0x80]);
        assert_eq!(said(&bare), None);
    }
}
