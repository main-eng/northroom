//! Where a photograph was taken, blanked out of the file (`share`). A camera writes it in the
//! picture's Exif block, a small TIFF, and an editor may write it again as XMP text. The bytes
//! that say it are overwritten where they stand, so the picture and the rest of what is written
//! beside it (which way up it is, its colour space) stay as they were.

use flate2::Crc;
use std::path::Path;

/// The pictures that carry such a block.
const ENDINGS: [&str; 9] = [
    "jpg", "jpeg", "heic", "heif", "avif", "webp", "png", "tif", "tiff",
];
/// The tag in a TIFF's first directory that points at the directory of the place.
const PLACE_TAG: u32 = 0x8825;
const ENTRY_BYTES: usize = 12;
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

pub fn may_hold_one(path: &Path) -> bool {
    path.extension().is_some_and(|ending| {
        ENDINGS
            .iter()
            .any(|known| ending.eq_ignore_ascii_case(known))
    })
}

/// Blanks the place in the picture `bytes`. Whether there was one.
pub fn forget(bytes: &mut [u8]) -> bool {
    let mut found = false;
    for start in blocks(bytes) {
        found |= forget_in_block(&mut bytes[start..]);
    }
    found |= forget_in_words(bytes);
    if found && bytes.starts_with(PNG_SIGNATURE) {
        reseal(bytes);
    }
    found
}

/// Where a TIFF starts in the file: at its top, or after the name of an Exif block (`Exif` and
/// two zeros in a JPEG or a HEIC, `EXIF` and a length in a WebP, `eXIf` in a PNG).
fn blocks(bytes: &[u8]) -> Vec<usize> {
    let mut starts: Vec<usize> = Vec::new();
    if order(bytes).is_some() {
        starts.push(0);
    }
    for (name, before) in [(&b"Exif\0\0"[..], 6), (b"EXIF", 8), (b"eXIf", 4)] {
        starts.extend(all(bytes, name).map(|at| at + before));
    }
    starts.retain(|start| {
        bytes
            .get(*start..)
            .is_some_and(|rest| order(rest).is_some())
    });
    starts
}

/// Everywhere `words` stand in `bytes`.
fn all<'a>(bytes: &'a [u8], words: &'a [u8]) -> impl Iterator<Item = usize> + 'a {
    let found = bytes.windows(words.len()).enumerate();
    found.filter_map(move |(at, there)| (there == words).then_some(at))
}

/// Whether the TIFF at the start of `block` is little-endian; `None` when it is no TIFF.
fn order(block: &[u8]) -> Option<bool> {
    match block.get(..4)? {
        b"II*\0" => Some(true),
        b"MM\0*" => Some(false),
        _ => None,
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

/// Blanks the place's directory of the TIFF in `block`, and the values kept outside it.
fn forget_in_block(block: &mut [u8]) -> bool {
    let directory = |block: &[u8]| {
        let little = order(block)?;
        let first = number(block, little, 4, 4)?;
        let entries = number(block, little, first, 2)?;
        (0..entries)
            .map(|index| first + 2 + index * ENTRY_BYTES)
            .find(|at| number(block, little, *at, 2) == Some(PLACE_TAG as usize))
            .and_then(|at| Some((little, number(block, little, at + 8, 4)?)))
    };
    let Some((little, place)) = directory(block) else {
        return false;
    };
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
        let length = each * count;
        if length > 4 {
            let value = number(block, little, at + 8, 4).unwrap_or(0);
            blank(block, value, length, 0);
        }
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
/// `<exif:GPSLatitude>…</exif:GPSLatitude>`.
fn forget_in_words(bytes: &mut [u8]) -> bool {
    /// A name and a value of the place are far shorter than this.
    const MOST: usize = 256;
    let named: Vec<usize> = all(bytes, b"exif:GPS").collect();
    let mut found = false;
    for at in named {
        if at > 0 && bytes[at - 1] == b'/' {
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
        let Some(length) = rest
            .get(from..)
            .and_then(|value| value.iter().position(|byte| *byte == ends))
        else {
            continue;
        };
        found |= length > 0;
        blank(bytes, at + from, length, b' ');
    }
    found
}

/// Writes each PNG chunk's checksum again: a reader leaves out a chunk whose own is wrong, or
/// refuses the picture.
fn reseal(bytes: &mut [u8]) {
    let mut at = PNG_SIGNATURE.len();
    while let Some(length) = number(bytes, false, at, 4) {
        let (from, to) = (at + 4, at.saturating_add(8).saturating_add(length));
        let Some(chunk) = bytes.get(from..to) else {
            return;
        };
        let mut crc = Crc::new();
        crc.update(chunk);
        let sum = crc.sum().to_be_bytes();
        let Some(kept) = bytes.get_mut(to..to + 4) else {
            return;
        };
        kept.copy_from_slice(&sum);
        at = to + 4;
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
    fn a_png_s_checksums_hold_after_it() {
        let chunk = |name: &[u8], data: &[u8]| {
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
        };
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
