//! Where a photograph was taken, blanked out of the file (`share`). A camera writes it in the
//! picture's Exif block, a small TIFF, and an editor may write it again as XMP text. The bytes
//! that say it are overwritten where they stand, so the picture and the rest of what is written
//! beside it (which way up it is, its colour space) stay as they were. Only a PNG's text that
//! holds a place packed away is blanked whole.

use crate::package::{inflate_within, Allowance};
use flate2::Crc;
use std::path::Path;

/// The pictures that carry such a block.
const ENDINGS: [&str; 11] = [
    "jpg", "jpeg", "heic", "heif", "avif", "webp", "png", "tif", "tiff", "gif", "jxl",
];
/// What a TIFF begins with, little-endian and big.
const LITTLE: &[u8] = b"II*\0";
const BIG: &[u8] = b"MM\0*";
/// The tag in a TIFF's directory that points at the directory of the place.
const PLACE_TAG: u32 = 0x8825;
const ENTRY_BYTES: usize = 12;
/// A TIFF has a directory for each picture in it: the photograph, and perhaps a small one.
const MOST_DIRECTORIES: usize = 16;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// The most a PNG's packed text is read of, all of it together.
const MOST_TEXT: usize = 16 * 1024 * 1024;
/// So much of a PNG's packed texts may be read for nothing (`Allowance::lost`).
const MOST_LOST: usize = 64 * 1024;

pub fn may_hold_one(path: &Path) -> bool {
    path.extension().is_some_and(|ending| {
        ENDINGS
            .iter()
            .any(|known| ending.eq_ignore_ascii_case(known))
    })
}

/// How many more bytes are looked at or blanked. What an honest picture says of itself is a small
/// part of it, and no two parts overlap; one can be made whose every entry names all of it again.
struct Work(usize);

impl Work {
    /// Takes `bytes` of it. Whether there were as many.
    fn spend(&mut self, bytes: usize) -> bool {
        let left = self.0.checked_sub(bytes);
        self.0 = left.unwrap_or(0);
        left.is_some()
    }
}

/// Blanks the place in the picture `bytes`. Whether there was one.
pub fn forget(bytes: &mut [u8]) -> bool {
    let in_chunks = bytes.starts_with(PNG_SIGNATURE);
    // First, since blanking a part of a packed text would leave it damaged.
    let mut found = in_chunks && forget_in_chunks(bytes);
    found |= forget_in_blocks(bytes);
    found |= forget_in_words(bytes);
    if found && in_chunks {
        reseal(bytes);
    }
    found
}

/// Blanks the place in every TIFF there is in `bytes`. What stands before one says that it is an
/// Exif block, but not in the same way in every kind of picture, and in some not at all: so each
/// is known by its own first bytes. Four bytes of a picture's own may be the same, but then no
/// directory follows with the place's tag in it.
fn forget_in_blocks(bytes: &mut [u8]) -> bool {
    let mut work = Work(bytes.len().saturating_mul(2).saturating_add(64 * 1024));
    let mut found = false;
    for start in 0..bytes.len() {
        if matches!(bytes[start], b'I' | b'M') && order(&bytes[start..]).is_some() {
            found |= forget_in_block(&mut bytes[start..], &mut work);
        }
    }
    found
}

/// Everywhere `words` stand in `bytes`.
fn all<'a>(bytes: &'a [u8], words: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    let found = bytes.windows(words.len()).enumerate();
    found.filter_map(move |(at, there)| (there == words).then_some(at))
}

/// Whether the TIFF at the start of `block` is little-endian; `None` when it is no TIFF.
fn order(block: &[u8]) -> Option<bool> {
    if block.starts_with(LITTLE) {
        Some(true)
    } else {
        block.starts_with(BIG).then_some(false)
    }
}

fn number(block: &[u8], little: bool, at: usize, bytes: usize) -> Option<usize> {
    let read = block.get(at..at.checked_add(bytes)?)?;
    let add = |sum: usize, byte: &u8| (sum << 8) | usize::from(*byte);
    Some(if little {
        read.iter().rev().fold(0, add)
    } else {
        read.iter().fold(0, add)
    })
}

/// Blanks the place's directory of each directory of the TIFF in `block`.
fn forget_in_block(block: &mut [u8], work: &mut Work) -> bool {
    let Some(little) = order(block) else {
        return false;
    };
    let mut found = false;
    let mut next = number(block, little, 4, 4);
    for _ in 0..MOST_DIRECTORIES {
        let Some(first) = next.filter(|first| *first > 0) else {
            break;
        };
        let Some(entries) = number(block, little, first, 2) else {
            break;
        };
        let place = (0..entries)
            .map(|index| first + 2 + index * ENTRY_BYTES)
            .take_while(|_| work.spend(ENTRY_BYTES))
            .find(|at| number(block, little, *at, 2) == Some(PLACE_TAG as usize))
            .and_then(|at| number(block, little, at + 8, 4));
        if let Some(place) = place {
            found |= forget_directory(block, little, place, work);
        }
        next = number(block, little, first + 2 + entries * ENTRY_BYTES, 4);
    }
    found
}

/// Blanks the directory at `place` in the TIFF `block`, and the values kept outside it.
fn forget_directory(block: &mut [u8], little: bool, place: usize, work: &mut Work) -> bool {
    let Some(entries) = number(block, little, place, 2).filter(|entries| *entries > 0) else {
        return false;
    };
    for index in 0..entries {
        let at = place + 2 + index * ENTRY_BYTES;
        let Some(kind) = number(block, little, at + 2, 2) else {
            break;
        };
        let each = match kind {
            3 | 8 => 2,
            4 | 9 | 11 => 4,
            5 | 10 | 12 => 8,
            _ => 1,
        };
        let count = number(block, little, at + 4, 4).unwrap_or(0);
        let value = number(block, little, at + 8, 4).unwrap_or(0);
        let length = (each * count).min(block.len().saturating_sub(value));
        let outside = if each * count > 4 { length } else { 0 };
        if !work.spend(outside + ENTRY_BYTES) {
            break;
        }
        blank(block, value, outside, 0);
        blank(block, at, ENTRY_BYTES, 0);
    }
    // A directory of none, which a reader passes over.
    blank(block, place, 2, 0);
    true
}

fn blank(bytes: &mut [u8], at: usize, length: usize, with: u8) {
    let end = at.saturating_add(length).min(bytes.len());
    if let Some(values) = bytes.get_mut(at..end) {
        values.fill(with);
    }
}

/// Blanks the values of XMP's `exif:GPS…`, written `exif:GPSLatitude="…"` or
/// `<exif:GPSLatitude>…</exif:GPSLatitude>`, and of the place itself under any other prefix.
fn forget_in_words(bytes: &mut [u8]) -> bool {
    /// A name and a value of the place are far shorter than this.
    const MOST: usize = 256;
    const NAMES: [&[u8]; 3] = [b"exif:GPS", b"GPSLatitude", b"GPSLongitude"];
    let named: Vec<usize> = NAMES.iter().flat_map(|name| all(bytes, name)).collect();
    let mut found = false;
    for at in named {
        let before = &bytes[at.saturating_sub(MOST)..at];
        let prefix = |byte: &u8| byte.is_ascii_alphanumeric() || matches!(byte, b':' | b'_' | b'-');
        if before.iter().rev().find(|byte| !prefix(byte)) == Some(&b'/') {
            continue;
        }
        let rest = &bytes[at..bytes.len().min(at + MOST)];
        let Some(name) = rest.iter().position(|byte| matches!(byte, b'=' | b'>')) else {
            continue;
        };
        let (from, ends) = match rest[name] {
            b'=' => (name + 2, rest.get(name + 1).copied().unwrap_or(b'"')),
            _ => (name + 1, b'<'),
        };
        let value = rest.get(from..).unwrap_or_default();
        let Some(length) = value.iter().position(|byte| *byte == ends) else {
            continue;
        };
        found |= value[..length].iter().any(|byte| *byte != b' ');
        blank(bytes, at + from, length, b' ');
    }
    found
}

/// The chunks of the PNG `bytes`: where each one's name starts, and its data after that.
fn chunks(bytes: &[u8]) -> Vec<(usize, std::ops::Range<usize>)> {
    let mut chunks = Vec::new();
    let mut at = PNG_SIGNATURE.len();
    while let Some(length) = number(bytes, false, at, 4) {
        let name = at + 4;
        let data = name + 4..(name + 4).saturating_add(length);
        // Its checksum follows.
        if data.end.saturating_add(4) > bytes.len() {
            break;
        }
        at = data.end + 4;
        chunks.push((name, data));
    }
    chunks
}

/// Blanks whole each text of a PNG that says a place where `forget_in_blocks` and
/// `forget_in_words` can't see it: packed, or as the hexadecimal digits of an Exif block, as
/// ImageMagick writes one. A packed text that can't be read, or is far too long for one, goes
/// too, since it can't be said to hold none.
fn forget_in_chunks(bytes: &mut [u8]) -> bool {
    let mut left = Allowance {
        made: MOST_TEXT,
        lost: MOST_LOST,
    };
    let mut found = false;
    for (name, data) in chunks(bytes) {
        let kind = &bytes[name..name + 4];
        let says = match text_of(kind, &bytes[data.clone()], &mut left) {
            None => false,
            Some(Err(_)) => true,
            Some(Ok(text)) => says_a_place(text),
        };
        if says {
            const NOTHING: &[u8] = b"Comment\0";
            found = true;
            bytes[name..name + 4].copy_from_slice(b"tEXt");
            let text = &mut bytes[data];
            let named = text.len().min(NOTHING.len());
            text.fill(b' ');
            text[..named].copy_from_slice(&NOTHING[NOTHING.len() - named..]);
        }
    }
    found
}

/// The text in a PNG's chunk, where only reading it here shows what it says: packed, or in digits.
fn text_of(
    kind: &[u8],
    data: &[u8],
    left: &mut Allowance,
) -> Option<crate::package::Result<Vec<u8>>> {
    const DIGITS: &[u8] = b"Raw profile type";
    let after_nul = |data: &'_ [u8]| data.iter().position(|byte| *byte == 0).map(|at| at + 1);
    let text = &data[after_nul(data)?..];
    let (packed, text) = match kind {
        b"tEXt" => (false, text),
        b"zTXt" => (true, text.get(1..)?),
        b"iTXt" => {
            // Whether it is packed and how, then its language and its keyword in that language.
            let (said, rest) = text.split_at_checked(2)?;
            let rest = &rest[after_nul(rest)?..];
            (said[0] == 1, &rest[after_nul(rest)?..])
        }
        _ => return None,
    };
    if !packed {
        return data.starts_with(DIGITS).then(|| Ok(text.to_vec()));
    }
    // A stream of zlib's: two bytes before the packed ones, and a checksum of four after.
    let stream = text
        .get(2..text.len().saturating_sub(4))
        .unwrap_or_default();
    Some(inflate_within(stream, left))
}

/// Whether `text` says a place, in words or as the digits of a block: a name and a length on lines
/// of their own, then the digits.
fn says_a_place(mut text: Vec<u8>) -> bool {
    let digits = text.splitn(4, |byte| *byte == b'\n').nth(3);
    let digits: Vec<u8> = digits
        .unwrap_or_default()
        .iter()
        .filter_map(|byte| char::from(*byte).to_digit(16))
        .map(|digit| digit as u8)
        .collect();
    let (pairs, _) = digits.as_chunks::<2>();
    let mut block: Vec<u8> = pairs.iter().map(|[high, low]| high << 4 | low).collect();
    forget_in_blocks(&mut block) || forget_in_words(&mut block) || forget_in_words(&mut text)
}

/// Writes each PNG chunk's checksum again: a reader leaves out a chunk whose own is wrong, or
/// refuses the picture.
fn reseal(bytes: &mut [u8]) {
    for (name, data) in chunks(bytes) {
        let mut crc = Crc::new();
        crc.update(&bytes[name..data.end]);
        bytes[data.end..data.end + 4].copy_from_slice(&crc.sum().to_be_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A TIFF with which way up the picture is, and a place: a latitude's letter in its entry and
    /// its degrees outside it.
    fn tiff(little: bool) -> Vec<u8> {
        let two = |n: u16| {
            if little {
                n.to_le_bytes()
            } else {
                n.to_be_bytes()
            }
        };
        let four = |n: u32| {
            if little {
                n.to_le_bytes()
            } else {
                n.to_be_bytes()
            }
        };
        let mut made = if little {
            b"II*\0".to_vec()
        } else {
            b"MM\0*".to_vec()
        };
        made.extend(four(8));
        made.extend(two(2));
        for (tag, kind, count, value) in [(0x0112, 3, 1, 6), (0x8825, 4, 1, 38)] {
            made.extend(two(tag));
            made.extend(two(kind));
            made.extend(four(count));
            made.extend(four(value));
        }
        made.extend(four(0));
        assert_eq!(made.len(), 38);
        made.extend(two(2));
        made.extend(two(1));
        made.extend(two(2));
        made.extend(four(2));
        made.extend(b"N\0\0\0");
        made.extend(two(2));
        made.extend(two(5));
        made.extend(four(3));
        made.extend(four(68));
        made.extend(four(0));
        assert_eq!(made.len(), 68);
        for degrees in [41, 1, 52, 1, 4141, 100] {
            made.extend(four(degrees));
        }
        made.extend(b"the picture");
        made
    }

    #[test]
    fn a_photograph_forgets_where_it_was_taken_and_keeps_all_else() {
        for little in [true, false] {
            for before in [
                &b"\xff\xd8\xff\xe1\0\0Exif\0\0"[..],
                b"RIFF....WEBPEXIF....",
                b"",
            ] {
                let block = tiff(little);
                let mut picture = [before, &block].concat();
                let was = picture.clone();
                assert!(forget(&mut picture));
                assert_eq!(picture.len(), was.len());
                let place = before.len() + 38;
                assert_eq!(picture[..place], was[..place], "which way up it is stays");
                assert!(picture[place..before.len() + 64]
                    .iter()
                    .all(|byte| *byte == 0));
                assert!(picture[before.len() + 68..before.len() + 92]
                    .iter()
                    .all(|byte| *byte == 0));
                assert!(picture.ends_with(b"the picture"));
                assert!(!forget(&mut picture), "once");
            }
        }
    }

    #[test]
    fn a_place_written_in_words_is_blanked_too() {
        let mut words = br#"<x exif:GPSLatitude="41,52.68N" a="1"/><exif:GPSLongitude>87,37W</exif:GPSLongitude>"#
            .to_vec();
        assert!(forget(&mut words));
        assert_eq!(
            String::from_utf8(words).expect("words"),
            r#"<x exif:GPSLatitude="         " a="1"/><exif:GPSLongitude>      </exif:GPSLongitude>"#
        );
    }

    #[test]
    fn a_place_is_found_whatever_stands_before_its_block() {
        // An Exif item of an AVIF whose header has no length and no name before the block.
        let mut picture = [&b"\0\0\0\x20ftypavif....\0\0\0\0"[..], &tiff(false)].concat();
        assert!(forget(&mut picture));
        assert!(picture.ends_with(b"the picture"));
        // And in the second directory of a TIFF, or under a prefix of an editor's own.
        let mut second = tiff(true);
        let first = second.len() as u32;
        second.extend([0, 0]);
        second.extend(8u32.to_le_bytes());
        second[4..8].copy_from_slice(&first.to_le_bytes());
        assert!(forget(&mut second));
        let mut words = br#"<a:GPSLatitude>41,52N</a:GPSLatitude> stays <b/>"#.to_vec();
        assert!(forget(&mut words) && !forget(&mut words));
        assert_eq!(
            words,
            br#"<a:GPSLatitude>      </a:GPSLatitude> stays <b/>"#
        );
    }

    #[test]
    fn a_block_made_to_be_blanked_for_ever_is_given_up() {
        // Every entry of a full directory names all of the file after it.
        let mut made = b"II*\0\x08\0\0\0\x01\0".to_vec();
        made.extend([0x25, 0x88, 4, 0, 1, 0, 0, 0, 26, 0, 0, 0, 0, 0, 0, 0]);
        made.extend([0xff, 0xff]);
        let after = 28 + 0xffff * ENTRY_BYTES as u32;
        for _ in 0..0xffff {
            made.extend([1, 0, 5, 0, 0, 0, 0, 1]);
            made.extend(after.to_le_bytes());
        }
        made.resize(2 * 1024 * 1024, 7);
        assert!(forget(&mut made));
        let entry = |index: usize| &made[28 + index * ENTRY_BYTES..][..ENTRY_BYTES];
        assert_eq!(entry(0), [0; ENTRY_BYTES]);
        assert_ne!(entry(9), [0; ENTRY_BYTES], "it was given up before");
        // And a file of nothing but blocks that all are the one full directory after them.
        let blocks = 100_000 * 8;
        let mut made = [LITTLE, &u32::to_le_bytes(blocks)].concat().repeat(100_000);
        made.extend([0xff; 2]);
        made.resize(made.len() + 0xffff * ENTRY_BYTES, 7);
        assert!(!forget(&mut made));
    }

    fn chunk(name: &[u8], data: &[u8]) -> Vec<u8> {
        let mut crc = Crc::new();
        crc.update(name);
        crc.update(data);
        [
            &(data.len() as u32).to_be_bytes()[..],
            name,
            data,
            &crc.sum().to_be_bytes()[..],
        ]
        .concat()
    }

    fn packed(text: &[u8]) -> Vec<u8> {
        use std::io::Write as _;
        let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), Default::default());
        packed.write_all(text).expect("packed");
        packed.finish().expect("packed")
    }

    #[test]
    fn a_place_packed_into_a_png_s_text_is_blanked_with_it() {
        let hex = |block: &[u8]| {
            let digits: String = block.iter().map(|byte| format!("{byte:02x}")).collect();
            let digits = digits
                .as_bytes()
                .chunks(72)
                .collect::<Vec<_>>()
                .join(&b'\n');
            let digits = String::from_utf8(digits).expect("digits");
            format!("\nexif\n{:8}\n{digits}\n", block.len()).into_bytes()
        };
        let named = |name: &[u8], text: &[u8]| [name, text].concat();
        let block = [&b"Exif\0\0"[..], &tiff(true)].concat();
        let raw = b"Raw profile type exif\0";
        let words = br#"<x exif:GPSLatitude="41,52.68N"/>"#;
        let adobe = b"XML:com.adobe.xmp\0";
        let holds = [
            chunk(b"zTXt", &[&raw[..], b"\0", &packed(&hex(&block))].concat()),
            chunk(b"tEXt", &named(raw, &hex(&block))),
            chunk(
                b"iTXt",
                &[&adobe[..], b"\x01\0\0\0", &packed(words)].concat(),
            ),
            chunk(b"zTXt", &named(raw, b"\0not packed at all")),
        ];
        let end = chunk(b"IEND", b"");
        for text in holds {
            let mut picture = [PNG_SIGNATURE, &text, &end].concat();
            let was = picture.len();
            assert!(forget(&mut picture));
            let nothing = [&b"Comment\0"[..], &vec![b' '; text.len() - 12 - 8]].concat();
            let expected = [PNG_SIGNATURE, &chunk(b"tEXt", &nothing), &end].concat();
            assert_eq!(picture, expected);
            assert_eq!(picture.len(), was);
            assert!(!forget(&mut picture), "once");
        }
        let mut quiet = tiff(true);
        forget(&mut quiet);
        for text in [
            chunk(b"zTXt", &[&raw[..], b"\0", &packed(&hex(&quiet))].concat()),
            chunk(b"zTXt", &[&b"Title\0\0"[..], &packed(b"A beach")].concat()),
            chunk(b"tEXt", b"Title\0A beach"),
        ] {
            let mut picture = [PNG_SIGNATURE, &text, &end].concat();
            let was = picture.clone();
            assert!(!forget(&mut picture));
            assert_eq!(picture, was, "one that says no place stays");
        }
    }

    #[test]
    fn packed_texts_share_one_limit_the_one_that_goes_over_it_too() {
        let long = [&b"a\0\0"[..], &packed(&vec![0; MOST_TEXT + 1])].concat();
        let mut left = Allowance {
            made: MOST_TEXT,
            lost: MOST_LOST,
        };
        let mut read = |data: &[u8]| text_of(b"zTXt", data, &mut left).expect("a packed text");
        assert!(read(&long).is_err());
        let short = [&b"a\0\0"[..], &packed(b"A beach")].concat();
        assert!(read(&short).is_err(), "nothing is left to read it with");
    }

    #[test]
    fn a_png_s_checksums_hold_after_it() {
        let mut block = tiff(false);
        let mut picture = [PNG_SIGNATURE, &chunk(b"eXIf", &block), &chunk(b"IEND", b"")].concat();
        assert!(forget(&mut picture));
        assert!(forget(&mut block));
        let whole = [PNG_SIGNATURE, &chunk(b"eXIf", &block), &chunk(b"IEND", b"")].concat();
        assert_eq!(picture, whole);
    }

    #[test]
    fn damage_and_pictures_with_no_place_are_left_alone() {
        let whole = tiff(true);
        for cut in 0..whole.len() {
            let mut damaged = whole[..cut].to_vec();
            forget(&mut damaged);
        }
        let mut far = whole.clone();
        far[30..34].copy_from_slice(&u32::MAX.to_le_bytes());
        forget(&mut far);
        let mut none = b"\xff\xd8\xff\xe0 a picture with no Exif".to_vec();
        let was = none.clone();
        assert!(!forget(&mut none));
        assert_eq!(none, was);
        assert!(may_hold_one(Path::new("a/B.JPG")) && !may_hold_one(Path::new("skin.json")));
    }
}
