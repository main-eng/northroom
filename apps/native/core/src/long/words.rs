//! Bytes of a long file as characters. UTF-8 is read as it is. A byte that is not UTF-8 is the
//! Windows-1252 character it stands for (the Latin letters, curly quotes and euro sign older
//! programs and Excel write), so a file in that encoding reads right, and one bad byte in a
//! UTF-8 file costs its own place and nothing after it. A long file is only read, so nothing is
//! written back from this.

/// What Windows-1252 has at 0x80 to 0x9F, where Latin-1 has control codes. The five bytes it
/// leaves out are the replacement character.
const WINDOWS_1252: [char; 32] = [
    '\u{20ac}', '\u{fffd}', '\u{201a}', '\u{0192}', '\u{201e}', '\u{2026}', '\u{2020}', '\u{2021}',
    '\u{02c6}', '\u{2030}', '\u{0160}', '\u{2039}', '\u{0152}', '\u{fffd}', '\u{017d}', '\u{fffd}',
    '\u{fffd}', '\u{2018}', '\u{2019}', '\u{201c}', '\u{201d}', '\u{2022}', '\u{2013}', '\u{2014}',
    '\u{02dc}', '\u{2122}', '\u{0161}', '\u{203a}', '\u{0153}', '\u{fffd}', '\u{017e}', '\u{0178}',
];

/// The most bytes a UTF-8 character takes.
const CHARACTER_MOST: usize = 4;

/// The first character of some bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum First {
    /// The character, and how many bytes it takes.
    Whole(char, usize),
    /// The bytes end inside a character.
    Broken,
}

/// The character a byte that is not UTF-8 stands for.
fn windows_1252(byte: u8) -> char {
    match byte {
        0x80..=0x9f => WINDOWS_1252[usize::from(byte - 0x80)],
        _ => char::from(byte),
    }
}

/// The first character of `bytes`, which hold at least one.
pub fn first(bytes: &[u8]) -> First {
    let lead = bytes[0];
    let length = match lead {
        0x00 => return First::Whole('\u{fffd}', 1),
        0x01..=0x7f => return First::Whole(char::from(lead), 1),
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => CHARACTER_MOST,
        _ => return First::Whole(windows_1252(lead), 1),
    };
    let held = &bytes[..length.min(bytes.len())];
    match std::str::from_utf8(held) {
        Ok(text) => text
            .chars()
            .next()
            .map_or(First::Broken, |character| First::Whole(character, length)),
        Err(error) if error.error_len().is_none() => First::Broken,
        Err(_) => First::Whole(windows_1252(lead), 1),
    }
}

/// Each character of `bytes` with the byte it starts at. Bytes that end inside a character end
/// in what each of those bytes stands for alone.
pub fn characters(bytes: &[u8]) -> impl Iterator<Item = (usize, char)> + '_ {
    let mut at = 0;
    std::iter::from_fn(move || {
        let rest = bytes.get(at..).filter(|rest| !rest.is_empty())?;
        let start = at;
        let character = match first(rest) {
            First::Whole(character, length) => {
                at += length;
                character
            }
            First::Broken => {
                at += 1;
                windows_1252(rest[0])
            }
        };
        Some((start, character))
    })
}

/// What `bytes` say.
pub fn text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => text.to_owned(),
        _ => characters(bytes).map(|(_, character)| character).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utf_8_reads_as_it_is_and_other_bytes_as_windows_1252() {
        assert_eq!(
            text("na\u{ef}ve \u{2014} \u{65e5}\u{1f600}".as_bytes()),
            "na\u{ef}ve \u{2014} \u{65e5}\u{1f600}"
        );
        // "café – 5 €" as an older program writes it.
        assert_eq!(
            text(b"caf\xe9 \x96 5 \x80"),
            "caf\u{e9} \u{2013} 5 \u{20ac}"
        );
        // One bad byte costs its own place and nothing after it.
        assert_eq!(text(b"\xc3\xa9\xff\xc3\xa9"), "\u{e9}\u{ff}\u{e9}");
        assert_eq!(text(b"a\0b"), "a\u{fffd}b");
        assert_eq!(text(b""), "");
    }

    #[test]
    fn every_character_knows_the_byte_it_starts_at() {
        let read: Vec<_> = characters(b"a\xc3\xa9\xe9z").collect();
        assert_eq!(read, [(0, 'a'), (1, '\u{e9}'), (3, '\u{e9}'), (4, 'z')]);
    }

    #[test]
    fn bytes_cut_inside_a_character_say_so() {
        let smile = "\u{1f600}".as_bytes();
        for cut in 1..4 {
            assert_eq!(first(&smile[..cut]), First::Broken, "{cut} bytes");
        }
        assert_eq!(first(smile), First::Whole('\u{1f600}', 4));
    }
}
