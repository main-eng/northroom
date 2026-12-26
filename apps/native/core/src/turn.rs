//! Turns a picture or a film a quarter turn by changing what the file says about which way up
//! it is, never its pixels (ADR-0015): the orientation in a JPEG's, a PNG's, a WebP's or a
//! TIFF's metadata, the turn in a HEIC's index, and a film's display matrix. The picture or film is not decoded or packed again,
//! so nothing of it is lost. Where the file already said which way up it was, turning it back
//! leaves the same bytes; a JPEG, PNG or WebP that did not is given the few bytes that say it.
//!
//! A BMP says no such thing, but stores its pixels as they are: they are moved to their new
//! places, and none is changed (`bmp_turned`). A GIF says none either: its pictures are
//! unpacked, turned and packed again, which loses nothing (`gif_turned`).
//!
//! Left out: a HEIC whose index holds no turn, which would have to be rebuilt to hold one, a
//! TIFF that holds no orientation, and a film whose matrix is not one of the four quarter
//! turns.

use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

fn be16(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_be_bytes(
        bytes.get(at..at + 2)?.try_into().ok()?,
    )))
}

/// The orientation after a quarter turn clockwise, by orientation: plain pictures go through
/// 1, 6, 3, 8 and mirrored ones through 2, 7, 4, 5.
const CLOCKWISE: [u16; 9] = [0, 6, 7, 8, 5, 2, 3, 4, 1];
/// The orientation tag of a picture's first directory, a short.
const ORIENTATION_TAG: u16 = 0x0112;
const SHORT: u16 = 3;
/// The number a TIFF carries after its byte order, and the ones Olympus' and Panasonic's raw
/// photos carry in its place.
const TIFF_MAGICS: [u16; 4] = [42, 0x4f52, 0x5352, 0x55];
const EXIF: &[u8; 6] = b"Exif\0\0";
/// The whole of the metadata a picture with none is given: one directory holding its
/// orientation, which stands eight bytes from its end.
const EXIF_ALONE: [u8; 32] = [
    b'E', b'x', b'i', b'f', 0, 0, b'M', b'M', 0, 42, 0, 0, 0, 8, 0, 1, 0x01, 0x12, 0, 3, 0, 0, 0,
    1, 0, 1, 0, 0, 0, 0, 0, 0,
];

/// `orientation` turned a quarter turn, clockwise or not.
fn turned_orientation(orientation: u16, clockwise: bool) -> Option<u16> {
    let turns = if clockwise { 1 } else { 3 };
    (1..=8)
        .contains(&orientation)
        .then(|| (0..turns).fold(orientation, |now, _| CLOCKWISE[usize::from(now)]))
}

/// Where a JPEG's orientation stands and whether it is written low byte first; or where
/// metadata would go in a JPEG that has none.
enum Oriented {
    At(usize, bool),
    Nowhere(usize),
}

/// Where the orientation stands in the TIFF `tiff`, a file or a picture's metadata, and
/// whether it is written low byte first. The inner `None` is a TIFF that holds none.
fn tiff_orientation(tiff: &[u8]) -> Option<Option<(usize, bool)>> {
    let little = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let short = |at: usize| {
        let two: [u8; 2] = tiff.get(at..at + 2)?.try_into().ok()?;
        Some(if little {
            u16::from_le_bytes(two)
        } else {
            u16::from_be_bytes(two)
        })
    };
    let long = |at: usize| {
        let four: [u8; 4] = tiff.get(at..at + 4)?.try_into().ok()?;
        Some(if little {
            u32::from_le_bytes(four)
        } else {
            u32::from_be_bytes(four)
        } as usize)
    };
    if !TIFF_MAGICS.contains(&short(2)?) {
        return None;
    }
    let directory = long(4)?;
    let entries = usize::from(short(directory)?);
    Some((0..entries).find_map(|index| {
        let entry = directory.checked_add(2 + index * 12)?;
        (short(entry)? == ORIENTATION_TAG && short(entry + 2)? == SHORT && long(entry + 4)? == 1)
            .then_some((entry + 8, little))
    }))
}

/// Turns the orientation written at `at` of `bytes` a quarter turn.
fn turn_at(bytes: &mut [u8], at: usize, little: bool, clockwise: bool) -> Option<()> {
    let two: [u8; 2] = bytes.get(at..at + 2)?.try_into().ok()?;
    let now = if little {
        u16::from_le_bytes(two)
    } else {
        u16::from_be_bytes(two)
    };
    let next = turned_orientation(now, clockwise)?;
    let written = if little {
        next.to_le_bytes()
    } else {
        next.to_be_bytes()
    };
    bytes[at..at + 2].copy_from_slice(&written);
    Some(())
}

/// The metadata a picture with none is given (`EXIF_ALONE`), saying one quarter turn.
fn exif_alone(clockwise: bool) -> Option<Vec<u8>> {
    let mut exif = EXIF_ALONE.to_vec();
    let place = exif.len() - 8;
    exif[place..place + 2].copy_from_slice(&turned_orientation(1, clockwise)?.to_be_bytes());
    Some(exif)
}

fn jpeg_orientation(bytes: &[u8]) -> Option<Oriented> {
    if bytes.get(..2)? != [0xff, 0xd8] {
        return None;
    }
    jpeg_segments_orientation(bytes)
}

/// Where the segments of the JPEG `bytes`, which follow its first two bytes, say which way up
/// it is.
fn jpeg_segments_orientation(bytes: &[u8]) -> Option<Oriented> {
    let mut at = 2;
    // Metadata goes after the JFIF segment when the file starts with one.
    let mut insert_at = 2;
    loop {
        let marker = *bytes.get(at + 1).filter(|_| bytes.get(at) == Some(&0xff))?;
        // The picture's own data starts here: no metadata follows.
        if marker == 0xda || marker == 0xd9 {
            return Some(Oriented::Nowhere(insert_at));
        }
        let length = be16(bytes, at + 2)?;
        let data = bytes.get(at + 4..at + 2 + length)?;
        if marker == 0xe0 && at == 2 {
            insert_at = at + 2 + length;
        }
        if marker == 0xe1 && data.starts_with(EXIF) {
            let tiff_at = at + 4 + EXIF.len();
            // Metadata that says nothing of which way up is not written into here.
            let (place, little) = tiff_orientation(&data[EXIF.len()..])??;
            return Some(Oriented::At(tiff_at + place, little));
        }
        at += 2 + length;
    }
}

/// The JPEG `bytes` turned a quarter turn. Its orientation is written over where it stands; a
/// JPEG with no metadata is given the least that says it (`EXIF_ALONE`).
pub fn jpeg_turned(bytes: &[u8], clockwise: bool) -> Option<Vec<u8>> {
    let mut turned = bytes.to_vec();
    match jpeg_orientation(bytes)? {
        Oriented::At(at, little) => turn_at(&mut turned, at, little, clockwise)?,
        Oriented::Nowhere(at) => {
            let exif = exif_alone(clockwise)?;
            let mut segment = vec![0xff, 0xe1];
            segment.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
            segment.extend_from_slice(&exif);
            turned.splice(at..at, segment);
        }
    }
    Some(turned)
}

/// Where a Fuji raw photo says its preview starts and how long it is.
const RAF_PREVIEW_AT: usize = 84;

/// Where a camera's raw photo `bytes` says which way up it is, and whether that is written
/// low byte first: in its first directory when it is laid out as a TIFF (DNG, CR2, NEF, ARW,
/// ORF, RW2), in the TIFF a Canon CR3 holds in its `CMT1` box, and in the preview a Fuji RAF
/// carries.
fn raw_orientation(bytes: &[u8]) -> Option<(usize, bool)> {
    if bytes.starts_with(b"FUJIFILM") {
        let long =
            |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize);
        let start = long(RAF_PREVIEW_AT)?;
        let preview = bytes.get(start..start.checked_add(long(RAF_PREVIEW_AT + 4)?)?)?;
        return match jpeg_orientation(preview)? {
            Oriented::At(at, little) => Some((start + at, little)),
            Oriented::Nowhere(_) => None,
        };
    }
    if bytes.get(4..12) == Some(b"ftypcrx ") {
        // The box's name stands after its length, and the TIFF after its name.
        let at = bytes.windows(4).position(|name| name == b"CMT1")? + 4;
        let length = u32::from_be_bytes(bytes.get(at - 8..at - 4)?.try_into().ok()?) as usize;
        let (place, little) = tiff_orientation(bytes.get(at..(at - 8).checked_add(length)?)?)??;
        return Some((at + place, little));
    }
    tiff_orientation(bytes)?
}

/// Which way up the raw photo `bytes` says it is, one to eight.
pub(crate) fn raw_says(bytes: &[u8]) -> Option<u16> {
    let (at, little) = raw_orientation(bytes)?;
    let two: [u8; 2] = bytes.get(at..at + 2)?.try_into().ok()?;
    let says = if little {
        u16::from_le_bytes(two)
    } else {
        u16::from_be_bytes(two)
    };
    (1..=8).contains(&says).then_some(says)
}

/// The raw photo `bytes` turned a quarter turn: the two bytes that say which way up it is
/// are written over, and nothing of the photo itself.
pub fn raw_turned(bytes: &[u8], clockwise: bool) -> Option<Vec<u8>> {
    let (at, little) = raw_orientation(bytes)?;
    let mut turned = bytes.to_vec();
    turn_at(&mut turned, at, little, clockwise)?;
    Some(turned)
}

/// The JPEG `bytes` saying it is `orientation` way up, whatever it said: a raw photo's
/// preview is shown the way the photo itself says.
pub(crate) fn jpeg_oriented(bytes: &[u8], orientation: u16) -> Option<Vec<u8>> {
    let mut oriented = bytes.to_vec();
    match jpeg_orientation(bytes)? {
        Oriented::At(at, little) => {
            let written = if little {
                orientation.to_le_bytes()
            } else {
                orientation.to_be_bytes()
            };
            oriented[at..at + 2].copy_from_slice(&written);
        }
        Oriented::Nowhere(at) => {
            let mut exif = EXIF_ALONE.to_vec();
            let place = exif.len() - 8;
            exif[place..place + 2].copy_from_slice(&orientation.to_be_bytes());
            let mut segment = vec![0xff, 0xe1];
            segment.extend_from_slice(&((exif.len() + 2) as u16).to_be_bytes());
            segment.extend_from_slice(&exif);
            oriented.splice(at..at, segment);
        }
    }
    Some(oriented)
}

/// The TIFF picture `bytes` turned a quarter turn, when it says which way up it is.
pub fn tiff_turned(bytes: &[u8], clockwise: bool) -> Option<Vec<u8>> {
    let (at, little) = tiff_orientation(bytes)??;
    let mut turned = bytes.to_vec();
    turn_at(&mut turned, at, little, clockwise)?;
    Some(turned)
}

const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
/// A PNG's metadata chunk, which holds a TIFF as a JPEG's does.
const PNG_EXIF: &[u8; 4] = b"eXIf";

/// A PNG chunk of `kind` holding `data`, with its length and its check.
fn png_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut check = flate2::Crc::new();
    check.update(kind);
    check.update(data);
    let mut chunk = (data.len() as u32).to_be_bytes().to_vec();
    chunk.extend_from_slice(kind);
    chunk.extend_from_slice(data);
    chunk.extend_from_slice(&check.sum().to_be_bytes());
    chunk
}

/// The PNG `bytes` turned a quarter turn by its metadata chunk, which it is given after its
/// header when it has none. Its pixels are not packed again.
pub fn png_turned(bytes: &[u8], clockwise: bool) -> Option<Vec<u8>> {
    if bytes.get(..8)? != PNG_SIGNATURE {
        return None;
    }
    let mut at = 8;
    let mut after_header = None;
    while at < bytes.len() {
        let length = u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize;
        let kind: &[u8; 4] = bytes.get(at + 4..at + 8)?.try_into().ok()?;
        let end = at.checked_add(12)?.checked_add(length)?;
        let data = bytes.get(at + 8..end - 4)?;
        if kind == b"IHDR" {
            after_header = Some(end);
        }
        if kind == PNG_EXIF {
            let (place, little) = tiff_orientation(data)??;
            let mut held = data.to_vec();
            turn_at(&mut held, place, little, clockwise)?;
            let mut turned = bytes[..at].to_vec();
            turned.extend_from_slice(&png_chunk(PNG_EXIF, &held));
            turned.extend_from_slice(&bytes[end..]);
            return Some(turned);
        }
        at = end;
    }
    let at = after_header?;
    let mut turned = bytes[..at].to_vec();
    turned.extend_from_slice(&png_chunk(PNG_EXIF, &exif_alone(clockwise)?[EXIF.len()..]));
    turned.extend_from_slice(&bytes[at..]);
    Some(turned)
}

/// A WebP chunk's name and length, before its content.
const WEBP_CHUNK_HEADER_BYTES: usize = 8;
/// Where a WebP file's chunks start, after `RIFF`, its length and `WEBP`.
const WEBP_CHUNKS_AT: usize = 12;
/// The bit of an extended WebP's header that says it holds metadata, and the one that says
/// it has transparency.
const WEBP_HOLDS_EXIF: u8 = 0x08;
const WEBP_HAS_ALPHA: u8 = 0x10;

/// A WebP chunk named `kind` holding `data`, padded to an even length.
fn webp_chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut chunk = kind.to_vec();
    chunk.extend_from_slice(&(data.len() as u32).to_le_bytes());
    chunk.extend_from_slice(data);
    chunk.resize(chunk.len() + data.len() % 2, 0);
    chunk
}

/// The header an extended WebP starts with, for a plain one whose only chunk is `kind`
/// holding `data`: its size, and whether it has transparency, as its picture says them.
fn webp_extended_header(kind: &[u8; 4], data: &[u8]) -> Option<Vec<u8>> {
    let (width, height, alpha) = match kind {
        // A lossy picture: three bytes, a start code, then its width and height.
        b"VP8 " if data.get(3..6)? == [0x9d, 0x01, 0x2a] => {
            let side = |at: usize| {
                Some(u32::from(
                    u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?) & 0x3fff,
                ))
            };
            (side(6)?, side(8)?, false)
        }
        // A lossless one: a mark, then fourteen bits each of width and height less one.
        b"VP8L" if *data.first()? == 0x2f => {
            let bits = u32::from_le_bytes(data.get(1..5)?.try_into().ok()?);
            (
                (bits & 0x3fff) + 1,
                (bits >> 14 & 0x3fff) + 1,
                bits >> 28 & 1 == 1,
            )
        }
        _ => return None,
    };
    let mut header = vec![
        WEBP_HOLDS_EXIF | if alpha { WEBP_HAS_ALPHA } else { 0 },
        0,
        0,
        0,
    ];
    header.extend_from_slice(&width.checked_sub(1)?.to_le_bytes()[..3]);
    header.extend_from_slice(&height.checked_sub(1)?.to_le_bytes()[..3]);
    Some(webp_chunk(b"VP8X", &header))
}

/// The WebP `bytes` turned a quarter turn by its metadata chunk, which it is given after its
/// picture when it has none; a plain WebP becomes an extended one to hold it. The picture is
/// not packed again.
pub fn webp_turned(bytes: &[u8], clockwise: bool) -> Option<Vec<u8>> {
    let riff = bytes.get(..4)? == b"RIFF" && bytes.get(8..WEBP_CHUNKS_AT)? == b"WEBP";
    let length = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
    if !riff || length + 8 != bytes.len() {
        return None;
    }
    // Each chunk: its name, where its content stands, and where the next starts.
    let mut chunks = Vec::new();
    let mut at = WEBP_CHUNKS_AT;
    while at < bytes.len() {
        let kind: &[u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
        let size = u32::from_le_bytes(bytes.get(at + 4..at + 8)?.try_into().ok()?) as usize;
        let content = at + WEBP_CHUNK_HEADER_BYTES..at + WEBP_CHUNK_HEADER_BYTES + size;
        bytes.get(content.clone())?;
        at = (content.end + size % 2).min(bytes.len());
        chunks.push((kind, content, at));
    }
    let mut turned = bytes.to_vec();
    if let Some((_, content, _)) = chunks.iter().find(|(kind, _, _)| *kind == b"EXIF") {
        // Some writers put a JPEG's `Exif` mark before the TIFF.
        let data = &bytes[content.clone()];
        let marked = if data.starts_with(EXIF) {
            EXIF.len()
        } else {
            0
        };
        let (place, little) = tiff_orientation(&data[marked..])??;
        turn_at(
            &mut turned,
            content.start + marked + place,
            little,
            clockwise,
        )?;
        return Some(turned);
    }
    let (first, content, _) = chunks.first()?;
    if *first == b"VP8X" {
        *turned.get_mut(content.start)? |= WEBP_HOLDS_EXIF;
    } else {
        let header = webp_extended_header(first, &bytes[content.clone()])?;
        turned.splice(WEBP_CHUNKS_AT..WEBP_CHUNKS_AT, header);
    }
    // Metadata follows the picture, and stands before any XMP.
    let grown = turned.len() - bytes.len();
    let at = chunks
        .iter()
        .find(|(kind, _, _)| *kind == b"XMP ")
        .map_or(bytes.len(), |(_, content, _)| {
            content.start - WEBP_CHUNK_HEADER_BYTES
        })
        + grown;
    let exif = webp_chunk(b"EXIF", &exif_alone(clockwise)?[EXIF.len()..]);
    turned.splice(at..at, exif);
    let length = u32::try_from(turned.len() - 8).ok()?;
    turned[4..8].copy_from_slice(&length.to_le_bytes());
    Some(turned)
}

/// Where a BMP's header says where its pixels start, how wide and tall it is, how many bits
/// a pixel takes, how it is packed, how many bytes its pixels take, and its two densities.
const BMP_PIXELS_AT: usize = 10;
const BMP_WIDTH_AT: usize = 18;
const BMP_HEIGHT_AT: usize = 22;
const BMP_BITS_AT: usize = 28;
const BMP_PACKING_AT: usize = 30;
const BMP_PIXEL_BYTES_AT: usize = 34;
const BMP_DENSITY_AT: usize = 38;
/// Pixels stored as they are, and stored as they are under named masks.
const BMP_PLAIN: u32 = 0;
const BMP_MASKED: u32 = 3;

/// Where the pixel that comes to stand `across` and `down` stood, across and down, in a
/// picture `wide` by `tall` before its quarter turn.
fn turned_from(
    (across, down): (usize, usize),
    (wide, tall): (usize, usize),
    clockwise: bool,
) -> (usize, usize) {
    if clockwise {
        (down, tall - 1 - across)
    } else {
        (wide - 1 - down, across)
    }
}

/// The rows of a BMP's `pixels`, `wide` by `tall` and each of `pixel` bytes, turned a quarter
/// turn. Its rows run from the top when `from_top`, and each is padded to four bytes.
fn bmp_pixels_turned(
    pixels: &[u8],
    (wide, tall): (usize, usize),
    pixel: usize,
    from_top: bool,
    clockwise: bool,
) -> Vec<u8> {
    let row_bytes = |wide: usize| (wide * pixel).next_multiple_of(4);
    let row_of = |down: usize, tall: usize| if from_top { down } else { tall - 1 - down };
    let mut turned = vec![0u8; row_bytes(tall) * wide];
    for down in 0..wide {
        for across in 0..tall {
            // The pixel that comes to stand here.
            let (from_across, from_down) = turned_from((across, down), (wide, tall), clockwise);
            let from = row_of(from_down, tall) * row_bytes(wide) + from_across * pixel;
            let to = row_of(down, wide) * row_bytes(tall) + across * pixel;
            turned[to..to + pixel].copy_from_slice(&pixels[from..from + pixel]);
        }
    }
    turned
}

/// The BMP `bytes` turned a quarter turn. A BMP has no place to say which way up it is, but
/// its pixels are stored as they are, so they are put in their new places and none is
/// changed. Its palette and whatever else it holds keep their bytes. `None` for one that is
/// packed, or whose pixels do not take whole bytes.
pub fn bmp_turned(bytes: &[u8], clockwise: bool) -> Option<Vec<u8>> {
    let long = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let (wide, tall) = (long(BMP_WIDTH_AT)? as i32, long(BMP_HEIGHT_AT)? as i32);
    let bits = long(BMP_BITS_AT)? & 0xffff;
    let stored = match (long(BMP_PACKING_AT)?, bits) {
        (BMP_PLAIN, 8 | 24 | 32) | (BMP_MASKED, 32) => bytes.get(..2)? == b"BM" && wide > 0,
        _ => false,
    };
    // A height below nothing says the rows run from the top.
    let (from_top, pixel) = (tall < 0, (bits / 8) as usize);
    let (wide, tall) = (wide as usize, tall.unsigned_abs() as usize);
    let row_bytes = |wide: usize| (wide * pixel).next_multiple_of(4);
    let pixels_at = long(BMP_PIXELS_AT)? as usize;
    let length = row_bytes(wide)
        .checked_mul(tall)
        .filter(|_| stored && tall > 0)?;
    let pixels = bytes.get(pixels_at..pixels_at + length)?;
    let turned = bmp_pixels_turned(pixels, (wide, tall), pixel, from_top, clockwise);
    let mut file = bytes[..pixels_at].to_vec();
    let write = |file: &mut Vec<u8>, at: usize, value: u32| {
        file[at..at + 4].copy_from_slice(&value.to_le_bytes());
    };
    let (new_wide, new_tall) = (tall as i32, wide as i32);
    write(&mut file, BMP_WIDTH_AT, new_wide as u32);
    write(
        &mut file,
        BMP_HEIGHT_AT,
        if from_top { -new_tall } else { new_tall } as u32,
    );
    write(
        &mut file,
        BMP_PIXEL_BYTES_AT,
        u32::try_from(turned.len()).ok()?,
    );
    // Its density across and down change places with its sides.
    write(&mut file, BMP_DENSITY_AT, long(BMP_DENSITY_AT + 4)?);
    write(&mut file, BMP_DENSITY_AT + 4, long(BMP_DENSITY_AT)?);
    file.extend_from_slice(&turned);
    file.extend_from_slice(&bytes[pixels_at + length..]);
    let size = u32::try_from(file.len()).ok()?;
    write(&mut file, 2, size);
    Some(file)
}

// --- GIF -----------------------------------------------------------------------------------

/// The most codes a GIF's packing holds, and the widest a code grows.
const GIF_CODES: usize = 4096;
const GIF_CODE_BITS: u32 = 12;
/// The rows each of an interlaced picture's four passes starts at, and how far apart they are.
const GIF_PASSES: [(usize, usize); 4] = [(0, 8), (4, 8), (2, 4), (1, 2)];

/// The bytes of the blocks that start at `at`, each led by its length and the last empty,
/// and where what follows them starts.
fn gif_blocks(bytes: &[u8], mut at: usize) -> Option<(Vec<u8>, usize)> {
    let mut held = Vec::new();
    loop {
        let length = usize::from(*bytes.get(at)?);
        held.extend_from_slice(bytes.get(at + 1..at + 1 + length)?);
        at += 1 + length;
        if length == 0 {
            return Some((held, at));
        }
    }
}

/// The codes of a GIF's packed pixels, read from its bytes low bits first.
struct GifCodes<'a> {
    bytes: std::slice::Iter<'a, u8>,
    bits: u32,
    held: u32,
}

impl GifCodes<'_> {
    /// The next code, which is `wide` bits. `None` when the bytes run out.
    fn code(&mut self, wide: u32) -> Option<usize> {
        while self.held < wide {
            self.bits |= u32::from(*self.bytes.next()?) << self.held;
            self.held += 8;
        }
        let code = (self.bits & ((1 << wide) - 1)) as usize;
        self.bits >>= wide;
        self.held -= wide;
        Some(code)
    }
}

/// The pixels `code` says, by the codes made so far (`longer`): the plain ones stand below
/// `clear`, and the made ones past `end`.
fn gif_said(code: usize, longer: &[(usize, u8)], clear: usize, end: usize) -> Option<Vec<u8>> {
    let mut said = Vec::new();
    let mut code = code;
    while code > end {
        let (from, pixel) = *longer.get(code - end - 1)?;
        said.push(pixel);
        code = from;
    }
    said.push(u8::try_from(code).ok().filter(|_| code < clear)?);
    said.reverse();
    Some(said)
}

/// The pixels `code` says when it follows `last`. `None` for a code that is not yet made and
/// is not the next one.
fn gif_run(
    code: usize,
    last: Option<usize>,
    longer: &[(usize, u8)],
    clear: usize,
    end: usize,
) -> Option<Vec<u8>> {
    let known = end + 1 + longer.len();
    match last {
        // A code not yet made says the last run and its own first pixel again.
        Some(last) if code == known => {
            let mut run = gif_said(last, longer, clear, end)?;
            run.push(run[0]);
            Some(run)
        }
        _ if code < known => gif_said(code, longer, clear, end),
        _ => None,
    }
}

/// How wide a code is once `known` of them are made: a bit wider than `wide` when they fill
/// it, up to the widest a code grows.
fn gif_code_bits(known: usize, wide: u32) -> u32 {
    if known == 1 << wide && wide < GIF_CODE_BITS {
        wide + 1
    } else {
        wide
    }
}

/// The `count` pixels packed in `data`, whose codes start one bit wider than `least`.
fn gif_unpacked(data: &[u8], least: u32, count: usize) -> Option<Vec<u8>> {
    let (clear, end) = (1usize << least, (1usize << least) + 1);
    // Each code past the plain ones: the code it goes on from, and the pixel it adds.
    let mut longer: Vec<(usize, u8)> = Vec::new();
    let mut pixels = Vec::with_capacity(count);
    let mut wide = least + 1;
    let mut last: Option<usize> = None;
    let mut codes = GifCodes {
        bytes: data.iter(),
        bits: 0,
        held: 0,
    };
    while pixels.len() < count {
        let code = codes.code(wide)?;
        if code == clear {
            longer.clear();
            (wide, last) = (least + 1, None);
            continue;
        }
        if code == end {
            break;
        }
        let known = end + 1 + longer.len();
        let run = gif_run(code, last, &longer, clear, end)?;
        if let Some(last) = last.filter(|_| known < GIF_CODES) {
            longer.push((last, run[0]));
            wide = gif_code_bits(end + 1 + longer.len(), wide);
        }
        pixels.extend_from_slice(&run);
        last = Some(code);
    }
    (pixels.len() == count).then_some(pixels)
}

/// The bits of the codes a GIF's pixels are packed as, not yet a whole byte.
struct GifBits {
    bits: u32,
    held: u32,
}

impl GifBits {
    /// Writes `code`, `wide` bits of it, low bits first: each whole byte goes onto `packed`.
    fn write(&mut self, code: usize, wide: u32, packed: &mut Vec<u8>) {
        self.bits |= (code as u32) << self.held;
        self.held += wide;
        while self.held >= 8 {
            packed.push(self.bits as u8);
            self.bits >>= 8;
            self.held -= 8;
        }
    }
}

/// `packed` in blocks, each led by its length and the last empty.
fn gif_in_blocks(packed: &[u8]) -> Vec<u8> {
    let mut blocks = Vec::new();
    for block in packed.chunks(255) {
        blocks.push(block.len() as u8);
        blocks.extend_from_slice(block);
    }
    blocks.push(0);
    blocks
}

/// `pixels` packed as a GIF packs them, in blocks, with codes that start one bit wider than
/// `least`.
fn gif_packed(pixels: &[u8], least: u32) -> Vec<u8> {
    let (clear, end) = (1usize << least, (1usize << least) + 1);
    let mut packed = Vec::new();
    let mut wide = least + 1;
    let mut bits = GifBits { bits: 0, held: 0 };
    let mut write = |code: usize, wide: u32, packed: &mut Vec<u8>| bits.write(code, wide, packed);
    let mut longer = std::collections::HashMap::new();
    let mut next = end + 1;
    write(clear, wide, &mut packed);
    let mut run = usize::from(pixels[0]);
    for pixel in &pixels[1..] {
        if let Some(code) = longer.get(&(run, *pixel)) {
            run = *code;
            continue;
        }
        write(run, wide, &mut packed);
        if next < GIF_CODES {
            longer.insert((run, *pixel), next);
            next += 1;
            if next > 1 << wide && wide < GIF_CODE_BITS {
                wide += 1;
            }
        } else {
            write(clear, wide, &mut packed);
            longer.clear();
            (next, wide) = (end + 1, least + 1);
        }
        run = usize::from(*pixel);
    }
    write(run, wide, &mut packed);
    write(end, wide, &mut packed);
    // What is left of the last byte.
    write(0, 7, &mut packed);
    gif_in_blocks(&packed)
}

/// The two bytes at `at` of `bytes` as a number, low byte first.
fn le16(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(
        bytes.get(at..at + 2)?.try_into().ok()?,
    )))
}

/// How many bytes the table of colours takes that the byte `packed` tells of: none when it
/// says there is no table.
fn gif_colours(packed: u8) -> usize {
    if packed & 0x80 != 0 {
        3 << ((packed & 7) + 1)
    } else {
        0
    }
}

/// Where each row of a GIF picture `tall` rows high is stored, counting stored rows from
/// the top: an interlaced picture stores its rows in four passes.
fn gif_rows_stored_at(tall: usize, interlaced: bool) -> Vec<usize> {
    if interlaced {
        let order = GIF_PASSES
            .iter()
            .flat_map(|(from, step)| (*from..tall).step_by(*step));
        let mut at = vec![0; tall];
        for (stored, row) in order.enumerate() {
            at[row] = stored;
        }
        at
    } else {
        (0..tall).collect()
    }
}

/// The pixels of a GIF picture `wide` by `tall` turned a quarter turn, row after row, from
/// the `stored` ones, whose rows are found by `row_stored_at`.
fn gif_pixels_turned(
    stored: &[u8],
    row_stored_at: &[usize],
    (wide, tall): (usize, usize),
    clockwise: bool,
) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(stored.len());
    for down in 0..wide {
        for across in 0..tall {
            let (from_across, from_down) = turned_from((across, down), (wide, tall), clockwise);
            pixels.push(stored[row_stored_at[from_down] * wide + from_across]);
        }
    }
    pixels
}

/// Writes onto `turned` the picture that starts at `at` of the GIF `bytes`, turned a quarter
/// turn on a screen of the size `screen`, wide and tall. Where what follows the picture
/// starts.
fn gif_picture_turned(
    bytes: &[u8],
    at: usize,
    (screen_wide, screen_tall): (usize, usize),
    clockwise: bool,
    turned: &mut Vec<u8>,
) -> Option<usize> {
    let short = |at: usize| le16(bytes, at);
    let (left, top, wide, tall) = (
        short(at + 1)?,
        short(at + 3)?,
        short(at + 5)?,
        short(at + 7)?,
    );
    let packed = *bytes.get(at + 9)?;
    let table = at + 10..at + 10 + gif_colours(packed);
    let least = u32::from(*bytes.get(table.end)?);
    let (data, next) = gif_blocks(bytes, table.end + 1)?;
    if !(2..GIF_CODE_BITS).contains(&least) || wide == 0 || tall == 0 {
        return None;
    }
    let stored = gif_unpacked(&data, least, wide * tall)?;
    // An interlaced picture stores its rows in four passes.
    let row_stored_at = gif_rows_stored_at(tall, packed & 0x40 != 0);
    let pixels = gif_pixels_turned(&stored, &row_stored_at, (wide, tall), clockwise);
    let (new_left, new_top) = if clockwise {
        (screen_tall.checked_sub(top + tall)?, left)
    } else {
        (top, screen_wide.checked_sub(left + wide)?)
    };
    turned.push(0x2c);
    for side in [new_left, new_top, tall, wide] {
        turned.extend_from_slice(&(side as u16).to_le_bytes());
    }
    turned.push(packed & !0x40);
    turned.extend_from_slice(bytes.get(table)?);
    turned.push(least as u8);
    turned.extend_from_slice(&gif_packed(&pixels, least));
    Some(next)
}

/// The GIF `bytes` turned a quarter turn. A GIF has no place to say which way up it is, so
/// each of its pictures is unpacked, its pixels put in their new places, and packed again:
/// a GIF's packing loses nothing, so every pixel is the one it was. Its colours, its timing
/// and whatever else it holds keep their bytes.
pub fn gif_turned(bytes: &[u8], clockwise: bool) -> Option<Vec<u8>> {
    let short = |at: usize| le16(bytes, at);
    let colours = gif_colours;
    let known = matches!(bytes.get(..6)?, b"GIF87a" | b"GIF89a");
    // Pixels that are not square would have to say so the other way round.
    let (screen_wide, screen_tall) = (short(6)?, short(8)?);
    if !known || *bytes.get(12)? != 0 {
        return None;
    }
    let mut at = 13 + colours(*bytes.get(10)?);
    let mut turned = bytes.get(..at)?.to_vec();
    turned[6..8].copy_from_slice(&(screen_tall as u16).to_le_bytes());
    turned[8..10].copy_from_slice(&(screen_wide as u16).to_le_bytes());
    loop {
        match *bytes.get(at)? {
            0x3b => {
                turned.extend_from_slice(&bytes[at..]);
                return Some(turned);
            }
            // Words drawn on a grid of their own are not turned here.
            0x21 if *bytes.get(at + 1)? != 0x01 => {
                let (_, next) = gif_blocks(bytes, at + 2)?;
                turned.extend_from_slice(&bytes[at..next]);
                at = next;
            }
            0x2c => {
                let screen = (screen_wide, screen_tall);
                at = gif_picture_turned(bytes, at, screen, clockwise, &mut turned)?;
            }
            _ => return None,
        }
    }
}

// --- HEIC ----------------------------------------------------------------------------------

/// The picture an entry of a HEIC's list of properties is for, read at `at` of `held`, and
/// where what follows it starts: two bytes in the list's first version, four after.
fn heic_entry_id(held: &[u8], at: usize, version: u8) -> Option<(u32, usize)> {
    if version < 1 {
        let id = u32::from(u16::from_be_bytes(held.get(at..at + 2)?.try_into().ok()?));
        Some((id, at + 2))
    } else {
        let id = u32::from_be_bytes(held.get(at..at + 4)?.try_into().ok()?);
        Some((id, at + 4))
    }
}

/// The places `places` holds, each in `each` bytes.
fn heic_places(places: &[u8], each: usize) -> Vec<usize> {
    // The first bit says a reader must know the property.
    let places = places.chunks(each).map(|place| match place {
        [one] => usize::from(one & 0x7f),
        [high, low] => usize::from(high & 0x7f) << 8 | usize::from(*low),
        _ => 0,
    });
    places.collect()
}

/// The properties, by their place counting from one, that a HEIC's first picture is given in
/// the list `held` (the content of its `ipma` box).
fn heic_properties_of(held: &[u8], picture: u32) -> Option<Vec<usize>> {
    let (version, wide) = (*held.first()?, held.get(3)? & 1 == 1);
    let count = u32::from_be_bytes(held.get(4..8)?.try_into().ok()?);
    let mut at = 8;
    for _ in 0..count {
        let (id, after) = heic_entry_id(held, at, version)?;
        at = after;
        let given = usize::from(*held.get(at)?);
        at += 1;
        let each = if wide { 2 } else { 1 };
        let places = held.get(at..at + given * each)?;
        at += places.len();
        if id == picture {
            return Some(heic_places(places, each));
        }
    }
    None
}

/// The HEIC `bytes` turned a quarter turn by the turn its index holds for its pictures
/// (`irot`), which Apple's cameras and tools always write. `None` for one that holds none
/// for its first picture, or that mirrors it.
pub fn heic_turned(bytes: &[u8], clockwise: bool) -> Option<Vec<u8>> {
    use crate::tags::boxes;
    let top = boxes(bytes, 0..bytes.len())?;
    let find = |held: &[crate::tags::Boxed], kind: &[u8; 4]| {
        held.iter().find(|held| &held.kind == kind).cloned()
    };
    let meta = find(&top, b"meta").filter(|_| bytes.get(4..8) == Some(b"ftyp"))?;
    // Four bytes of version stand before the boxes of this one.
    let inside = boxes(bytes, meta.content().start + 4..meta.whole.end)?;
    let first = &bytes[find(&inside, b"pitm")?.content()];
    let picture = match first {
        [0, _, _, _, high, low] => u32::from(u16::from_be_bytes([*high, *low])),
        [_, _, _, _, id @ ..] => u32::from_be_bytes(<[u8; 4]>::try_from(id).ok()?),
        _ => return None,
    };
    let held = boxes(bytes, find(&inside, b"iprp")?.content())?;
    let properties = boxes(bytes, find(&held, b"ipco")?.content())?;
    let given = heic_properties_of(&bytes[find(&held, b"ipma")?.content()], picture)?;
    let kinds: Vec<&[u8; 4]> = given
        .iter()
        .filter_map(|place| Some(&properties.get(place.checked_sub(1)?)?.kind))
        .collect();
    if !kinds.contains(&b"irot") || kinds.contains(&b"imir") {
        return None;
    }
    // Every picture in the file that is turned (the small one shown in lists too) turns with
    // it. The turn is held as quarter turns against the clock.
    let mut turned = bytes.to_vec();
    for property in properties
        .iter()
        .filter(|property| &property.kind == b"irot")
    {
        let at = property.content().start;
        let now = *bytes.get(at)?;
        let next = (now & 3) + if clockwise { 3 } else { 1 };
        turned[at] = now & !3 | next & 3;
    }
    Some(turned)
}

// --- Film ----------------------------------------------------------------------------------

/// One in a film's matrix, whose numbers have sixteen bits after the point.
const ONE: i32 = 0x0001_0000;
/// The four quarter turns as a matrix's first four numbers, each a quarter turn clockwise of
/// the one before.
const QUARTER_TURNS: [[i32; 4]; 4] = [
    [ONE, 0, 0, ONE],
    [0, ONE, -ONE, 0],
    [-ONE, 0, 0, -ONE],
    [0, -ONE, ONE, 0],
];
/// How deep a film's boxes are followed.
const BOX_DEPTH: usize = 8;

/// A box of a film file: its kind, where its content starts and where it ends.
struct FilmBox {
    kind: [u8; 4],
    content: u64,
    end: u64,
}

/// The boxes of `file` between `from` and `to`.
fn boxes(file: &mut std::fs::File, from: u64, to: u64) -> Option<Vec<FilmBox>> {
    let mut found = Vec::new();
    let mut at = from;
    while at + 8 <= to {
        let mut header = [0u8; 16];
        file.seek(SeekFrom::Start(at)).ok()?;
        file.read_exact(&mut header[..8]).ok()?;
        let mut size = u64::from(u32::from_be_bytes(header[..4].try_into().ok()?));
        let mut content = at + 8;
        if size == 1 {
            file.read_exact(&mut header[8..]).ok()?;
            size = u64::from_be_bytes(header[8..].try_into().ok()?);
            content = at + 16;
        } else if size == 0 {
            size = to - at;
        }
        let end = at
            .checked_add(size)
            .filter(|end| *end <= to && *end >= content)?;
        found.push(FilmBox {
            kind: header[4..8].try_into().ok()?,
            content,
            end,
        });
        at = end;
    }
    Some(found)
}

/// Where the matrix stands in `file` that the track header `held` holds, when its track has
/// a picture. `None` when the header could not be read.
fn track_matrix(file: &mut std::fs::File, held: &FilmBox) -> Option<Option<u64>> {
    let mut version = [0u8; 1];
    file.seek(SeekFrom::Start(held.content)).ok()?;
    file.read_exact(&mut version).ok()?;
    // After the times, the track's number and its length, then ten bytes of layer, group
    // and volume.
    let matrix = held.content + if version[0] == 1 { 52 } else { 40 };
    let mut size = [0u8; 8];
    file.seek(SeekFrom::Start(matrix + 36)).ok()?;
    file.read_exact(&mut size).ok()?;
    // A track of sound has no width or height.
    Some((matrix + 44 <= held.end && size != [0u8; 8]).then_some(matrix))
}

/// Where the matrix of each track with a picture stands in `file`.
fn film_matrices(file: &mut std::fs::File) -> Option<Vec<u64>> {
    let length = file.metadata().ok()?.len();
    let top = boxes(file, 0, length)?;
    let movie = top.iter().find(|held| &held.kind == b"moov")?;
    let mut places = Vec::new();
    let mut open = vec![(movie.content, movie.end, 0usize)];
    while let Some((from, to, depth)) = open.pop() {
        for held in boxes(file, from, to)? {
            match &held.kind {
                b"trak" if depth < BOX_DEPTH => open.push((held.content, held.end, depth + 1)),
                b"tkhd" => places.extend(track_matrix(file, &held)?),
                _ => {}
            }
        }
    }
    (!places.is_empty()).then_some(places)
}

/// A film's matrix read as nine numbers.
fn matrix_of(bytes: &[u8; 36]) -> [i32; 9] {
    let mut numbers = [0i32; 9];
    for (number, four) in numbers.iter_mut().zip(bytes.as_chunks::<4>().0) {
        *number = i32::from_be_bytes(*four);
    }
    numbers
}

/// `matrix` a quarter turn on. `None` when it is not one of the four quarter turns: a film
/// that is mirrored or scaled is left as it is.
fn turned_matrix(matrix: [i32; 9], clockwise: bool) -> Option<[i32; 9]> {
    let now = QUARTER_TURNS
        .iter()
        .position(|turn| turn[..2] == matrix[..2] && turn[2..] == matrix[3..5])?;
    let next = QUARTER_TURNS[(now + if clockwise { 1 } else { 3 }) % 4];
    let mut turned = matrix;
    turned[..2].copy_from_slice(&next[..2]);
    turned[3..5].copy_from_slice(&next[2..]);
    // Players place the turned picture themselves; a shift written for another turn would
    // move it off its frame.
    (turned[6], turned[7]) = (0, 0);
    Some(turned)
}

/// Turns the film at `path` a quarter turn by writing its tracks' matrices over where they
/// stand: the file keeps its length and every other byte. False when it holds no track with a
/// picture, a matrix is not a quarter turn, or it could not be written.
pub fn turn_film(path: &Path, clockwise: bool) -> bool {
    let turn = || {
        let mut file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .ok()?;
        let mut written = Vec::new();
        for place in film_matrices(&mut file)? {
            let mut bytes = [0u8; 36];
            file.seek(SeekFrom::Start(place)).ok()?;
            file.read_exact(&mut bytes).ok()?;
            let turned = turned_matrix(matrix_of(&bytes), clockwise)?;
            written.push((place, turned));
        }
        // Every track turns or none does.
        for (place, turned) in written {
            let bytes: Vec<u8> = turned
                .iter()
                .flat_map(|number| number.to_be_bytes())
                .collect();
            file.seek(SeekFrom::Start(place)).ok()?;
            file.write_all(&bytes).ok()?;
        }
        crate::drive::replace::reach_disk(&file).ok()
    };
    turn().is_some()
}

/// How a file named `name` is turned, by its extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Turns {
    Jpeg,
    Tiff,
    Png,
    WebP,
    Bmp,
    Gif,
    Heic,
    /// A camera's raw photo (`raw_orientation`).
    Raw,
    /// A Photoshop document that is one flat picture (`deck::picture::photoshop_turned`).
    Photoshop,
    Film,
}

impl Turns {
    pub fn of_name(name: &str) -> Option<Self> {
        let extension = name.rsplit_once('.')?.1.to_ascii_lowercase();
        match extension.as_str() {
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "tif" | "tiff" => Some(Self::Tiff),
            "png" => Some(Self::Png),
            "webp" => Some(Self::WebP),
            "bmp" => Some(Self::Bmp),
            "gif" => Some(Self::Gif),
            "heic" | "heif" => Some(Self::Heic),
            "psd" => Some(Self::Photoshop),
            "dng" | "cr2" | "cr3" | "nef" | "arw" | "raf" | "orf" | "rw2" => Some(Self::Raw),
            "mp4" | "m4v" | "mov" | "qt" => Some(Self::Film),
            _ => None,
        }
    }

    /// The picture file `bytes` turned a quarter turn. `None` for a film, which is turned
    /// where it lies (`turn_film`), and for a picture that cannot say which way up it is.
    pub fn picture_turned(self, bytes: &[u8], clockwise: bool) -> Option<Vec<u8>> {
        match self {
            Self::Jpeg => jpeg_turned(bytes, clockwise),
            Self::Tiff => tiff_turned(bytes, clockwise),
            Self::Raw => raw_turned(bytes, clockwise),
            Self::Photoshop => crate::deck::picture::photoshop_turned(bytes, clockwise),
            Self::Png => png_turned(bytes, clockwise),
            Self::WebP => webp_turned(bytes, clockwise),
            Self::Bmp => bmp_turned(bytes, clockwise),
            Self::Gif => gif_turned(bytes, clockwise),
            Self::Heic => heic_turned(bytes, clockwise),
            Self::Film => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A JPEG of no picture: its start, the `segments` given, and the start of its scan.
    fn jpeg(segments: &[&[u8]]) -> Vec<u8> {
        let mut bytes = vec![0xff, 0xd8];
        for segment in segments {
            bytes.extend_from_slice(segment);
        }
        bytes.extend_from_slice(&[0xff, 0xda, 0, 2, 9, 9, 0xff, 0xd9]);
        bytes
    }

    #[test]
    fn a_jpeg_turns_by_its_orientation_alone_and_four_turns_are_none() {
        let jfif: &[u8] = &[0xff, 0xe0, 0, 4, b'J', b'F'];
        // Little-endian metadata with a make (a tag before) and orientation 1.
        let mut exif = vec![0xff, 0xe1, 0, 0];
        exif.extend_from_slice(b"Exif\0\0II\x2a\0\x08\0\0\0\x02\0");
        exif.extend_from_slice(&[0x0f, 0x01, 2, 0, 1, 0, 0, 0, b'X', 0, 0, 0]);
        exif.extend_from_slice(&[0x12, 0x01, 3, 0, 1, 0, 0, 0, 1, 0, 0, 0]);
        exif.extend_from_slice(&[0, 0, 0, 0]);
        let length = (exif.len() - 2) as u16;
        exif[2..4].copy_from_slice(&length.to_be_bytes());
        let file = jpeg(&[jfif, &exif]);
        let once = jpeg_turned(&file, true).expect("turned");
        assert_eq!(once.len(), file.len());
        let changed: Vec<usize> = (0..file.len())
            .filter(|at| file[*at] != once[*at])
            .collect();
        assert_eq!(changed.len(), 1);
        assert_eq!(once[changed[0]], 6);
        assert_eq!(jpeg_turned(&once, false).as_deref(), Some(&file[..]));
        let round = (0..4).fold(file.clone(), |now, _| {
            jpeg_turned(&now, true).expect("turned")
        });
        assert_eq!(round, file);

        // A JPEG with no metadata is given its orientation after the JFIF segment.
        let bare = jpeg(&[jfif]);
        let turned = jpeg_turned(&bare, false).expect("turned");
        assert_eq!(turned.len(), bare.len() + 36);
        assert_eq!(&turned[..8], &bare[..8]);
        assert_eq!(&turned[8 + 36..], &bare[8..]);
        assert!(matches!(
            jpeg_orientation(&turned),
            Some(Oriented::At(_, false))
        ));
        let back = jpeg_turned(&turned, true).expect("turned");
        let Some(Oriented::At(place, _)) = jpeg_orientation(&back) else {
            panic!("the orientation it was given");
        };
        assert_eq!(&back[place..place + 2], [0, 1]);
        assert_eq!(jpeg_turned(b"not a jpeg", true), None);
    }

    #[test]
    fn a_png_and_a_tiff_turn_by_their_metadata() {
        let mut png = PNG_SIGNATURE.to_vec();
        png.extend_from_slice(&png_chunk(
            b"IHDR",
            &[0, 0, 0, 2, 0, 0, 0, 1, 8, 2, 0, 0, 0],
        ));
        png.extend_from_slice(&png_chunk(b"IDAT", &[1, 2, 3, 4, 5]));
        png.extend_from_slice(&png_chunk(b"IEND", &[]));
        let once = png_turned(&png, true).expect("turned");
        // The chunk goes between the header and the pixels, which keep their bytes.
        assert_eq!(&once[..33], &png[..33]);
        assert_eq!(&once[once.len() - (png.len() - 33)..], &png[33..]);
        assert_eq!(&once[37..41], PNG_EXIF);
        let twice = png_turned(&once, true).expect("turned");
        assert_eq!(twice.len(), once.len());
        assert_eq!(png_turned(&twice, false), Some(once));
        assert_eq!(png_turned(b"\x89PNG but no more", true), None);

        let tiff = &EXIF_ALONE[EXIF.len()..];
        let turned = tiff_turned(tiff, true).expect("turned");
        assert_eq!(turned[turned.len() - 8..turned.len() - 6], [0, 6]);
        assert_eq!(tiff_turned(&turned, false).as_deref(), Some(tiff));
        // A TIFF that does not say which way up it is stays as it is.
        let mut silent = tiff.to_vec();
        silent[11] = 0x13;
        assert_eq!(tiff_turned(&silent, true), None);
    }

    #[test]
    fn a_plain_webp_becomes_an_extended_one_that_says_its_turn() {
        // A lossless picture 600 by 300 with no transparency, and no more of it than its size.
        let bits: u32 = 599 | 299 << 14;
        let mut picture = vec![0x2f];
        picture.extend_from_slice(&bits.to_le_bytes());
        let chunk = webp_chunk(b"VP8L", &picture);
        let mut webp = b"RIFF".to_vec();
        webp.extend_from_slice(&((4 + chunk.len()) as u32).to_le_bytes());
        webp.extend_from_slice(b"WEBP");
        webp.extend_from_slice(&chunk);
        let once = webp_turned(&webp, true).expect("turned");
        assert_eq!(&once[12..20], b"VP8X\x0a\0\0\0");
        assert_eq!(
            once[20..30],
            [WEBP_HOLDS_EXIF, 0, 0, 0, 0x57, 2, 0, 0x2b, 1, 0]
        );
        // The picture's chunk is as it was, and the file's length is said right.
        assert_eq!(&once[30..30 + chunk.len()], &chunk[..]);
        assert_eq!(
            u32::from_le_bytes(once[4..8].try_into().expect("four")) as usize,
            once.len() - 8
        );
        let twice = webp_turned(&once, true).expect("turned");
        assert_eq!(twice.len(), once.len());
        assert_eq!(webp_turned(&twice, false), Some(once));
        assert_eq!(webp_turned(b"RIFF\x04\0\0\0WAVE", true), None);
    }

    #[test]
    fn a_bmps_pixels_are_moved_and_four_turns_leave_the_file() {
        // Three pixels by two, three bytes each, rows from the bottom and padded to four.
        let mut bmp = b"BM".to_vec();
        bmp.extend_from_slice(&[0; 8]);
        bmp.extend_from_slice(&54u32.to_le_bytes());
        bmp.extend_from_slice(&40u32.to_le_bytes());
        bmp.extend_from_slice(&3i32.to_le_bytes());
        bmp.extend_from_slice(&2i32.to_le_bytes());
        bmp.extend_from_slice(&[1, 0, 24, 0, 0, 0, 0, 0]);
        bmp.extend_from_slice(&24u32.to_le_bytes());
        bmp.extend_from_slice(&[7, 0, 0, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        // The bottom row is 4 5 6, the top row 1 2 3.
        for row in [[4u8, 5, 6], [1, 2, 3]] {
            bmp.extend(row.iter().flat_map(|pixel| [*pixel; 3]));
            bmp.extend_from_slice(&[0; 3]);
        }
        let size = bmp.len() as u32;
        bmp[2..6].copy_from_slice(&size.to_le_bytes());
        let once = bmp_turned(&bmp, true).expect("turned");
        assert_eq!((once[18], once[22]), (2, 3));
        assert_eq!((once[38], once[42]), (9, 7));
        // Turned clockwise, the rows from the top read 4 1, 5 2, 6 3.
        let rows: Vec<[u8; 2]> = (0..3)
            .map(|row| [once[54 + row * 8], once[54 + row * 8 + 3]])
            .collect();
        assert_eq!(rows, [[6, 3], [5, 2], [4, 1]]);
        assert_eq!(bmp_turned(&once, false), Some(bmp.clone()));
        let round = (0..4).fold(bmp.clone(), |now, _| {
            bmp_turned(&now, true).expect("turned")
        });
        assert_eq!(round, bmp);
        // A packed one is left alone.
        let mut packed = bmp.clone();
        packed[30] = 1;
        assert_eq!(bmp_turned(&packed, true), None);
    }

    #[test]
    fn a_gifs_pixels_pack_and_unpack_and_turn_without_loss() {
        // Enough pixels, in no order, to fill the codes and clear them more than once.
        let mut seed = 7u32;
        let noise: Vec<u8> = (0..40_000)
            .map(|_| {
                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                (seed >> 16) as u8 & 0x0f
            })
            .collect();
        let (blocks, _) = gif_blocks(&gif_packed(&noise, 4), 0).expect("blocks");
        assert_eq!(gif_unpacked(&blocks, 4, noise.len()), Some(noise));
        let runs = vec![3u8; 9_000];
        let (blocks, _) = gif_blocks(&gif_packed(&runs, 2), 0).expect("blocks");
        assert_eq!(gif_unpacked(&blocks, 2, runs.len()), Some(runs));

        // Three pixels by two, 1 2 3 over 0 1 2, in a file with four colours.
        let mut gif = b"GIF89a\x03\0\x02\0\x81\0\0".to_vec();
        gif.extend_from_slice(&[0; 12]);
        gif.extend_from_slice(b"\x2c\0\0\0\0\x03\0\x02\0\0\x02");
        gif.extend_from_slice(&gif_packed(&[1, 2, 3, 0, 1, 2], 2));
        gif.push(0x3b);
        let once = gif_turned(&gif, true).expect("turned");
        assert_eq!(&once[6..10], [2, 0, 3, 0]);
        let (blocks, _) = gif_blocks(&once, 13 + 12 + 11).expect("blocks");
        assert_eq!(gif_unpacked(&blocks, 2, 6), Some(vec![0, 1, 1, 2, 2, 3]));
        assert_eq!(gif_turned(&once, false), Some(gif.clone()));
        let round = (0..4).fold(gif.clone(), |now, _| {
            gif_turned(&now, true).expect("turned")
        });
        assert_eq!(round, gif);
        assert_eq!(gif_turned(b"GIF89a and no more", true), None);
    }

    #[test]
    fn a_heic_turns_by_the_one_byte_its_index_holds() {
        let boxed = |kind: &[u8; 4], content: &[u8]| {
            let mut held = ((content.len() + 8) as u32).to_be_bytes().to_vec();
            held.extend_from_slice(kind);
            held.extend_from_slice(content);
            held
        };
        let heic = |given: &[u8]| {
            let properties = [boxed(b"ispe", &[0; 12]), boxed(b"irot", &[0])].concat();
            let list = [
                &[0, 0, 0, 0, 0, 0, 0, 1, 0, 1, given.len() as u8][..],
                given,
            ]
            .concat();
            let held = [boxed(b"ipco", &properties), boxed(b"ipma", &list)].concat();
            let inside = [
                &[0; 4][..],
                &boxed(b"pitm", &[0, 0, 0, 0, 0, 1]),
                &boxed(b"iprp", &held),
            ]
            .concat();
            [
                boxed(b"ftyp", b"heic"),
                boxed(b"meta", &inside),
                boxed(b"mdat", &[9, 9]),
            ]
            .concat()
        };
        let file = heic(&[1, 0x82]);
        let once = heic_turned(&file, true).expect("turned");
        let changed: Vec<usize> = (0..file.len())
            .filter(|at| file[*at] != once[*at])
            .collect();
        assert_eq!(changed.len(), 1);
        // A quarter turn with the clock is three against it.
        assert_eq!(once[changed[0]], 3);
        assert_eq!(heic_turned(&once, false), Some(file.clone()));
        // A picture that is given no turn is left alone.
        assert_eq!(heic_turned(&heic(&[1]), true), None);
        assert_eq!(heic_turned(b"\0\0\0\x0cftypheic", true), None);
    }

    #[test]
    fn a_raw_photo_turns_wherever_its_maker_says_which_way_up_it_is() {
        // Laid out as a TIFF, with Olympus' number in place of the usual one.
        let mut olympus = EXIF_ALONE[EXIF.len()..].to_vec();
        olympus[2..4].copy_from_slice(&0x4f52u16.to_be_bytes());
        let turned = raw_turned(&olympus, true).expect("turned");
        assert_eq!((raw_says(&olympus), raw_says(&turned)), (Some(1), Some(6)));
        assert_eq!(raw_turned(&turned, false), Some(olympus));

        // A Canon CR3: the TIFF stands in a box of its own.
        let tiff = &EXIF_ALONE[EXIF.len()..];
        let mut canon = b"\0\0\0\x18ftypcrx \0\0\0\x01crx isom".to_vec();
        canon.extend_from_slice(&((tiff.len() + 8) as u32).to_be_bytes());
        canon.extend_from_slice(b"CMT1");
        canon.extend_from_slice(tiff);
        canon.extend_from_slice(&[9; 6]);
        let turned = raw_turned(&canon, false).expect("turned");
        assert_eq!(raw_says(&turned), Some(8));
        assert_eq!(
            turned
                .iter()
                .zip(&canon)
                .filter(|(now, was)| now != was)
                .count(),
            1
        );

        // A Fuji RAF: its preview says it, at the place its header gives.
        let preview = jpeg_oriented(&jpeg(&[]), 3).expect("a preview");
        let mut fuji = b"FUJIFILMCCD-RAW ".to_vec();
        fuji.resize(RAF_PREVIEW_AT, 0);
        fuji.extend_from_slice(&100u32.to_be_bytes());
        fuji.extend_from_slice(&(preview.len() as u32).to_be_bytes());
        fuji.resize(100, 0);
        fuji.extend_from_slice(&preview);
        fuji.extend_from_slice(&[7; 9]);
        assert_eq!(raw_says(&fuji), Some(3));
        assert_eq!(raw_says(&raw_turned(&fuji, true).expect("turned")), Some(8));
        assert_eq!(raw_says(b"no photo at all"), None);
    }

    #[test]
    fn orientations_turn_in_their_two_rings() {
        assert_eq!(turned_orientation(1, true), Some(6));
        assert_eq!(turned_orientation(6, true), Some(3));
        assert_eq!(turned_orientation(1, false), Some(8));
        assert_eq!(turned_orientation(2, true), Some(7));
        assert_eq!(turned_orientation(9, true), None);
    }

    #[test]
    fn a_film_turns_by_its_matrix_and_keeps_every_other_byte() {
        let boxed = |kind: &[u8; 4], content: &[u8]| {
            let mut bytes = ((content.len() + 8) as u32).to_be_bytes().to_vec();
            bytes.extend_from_slice(kind);
            bytes.extend_from_slice(content);
            bytes
        };
        let header = |width: u32| {
            let mut content = vec![0u8; 40];
            for number in [ONE, 0, 0, 0, ONE, 0, 0, 0, 0x4000_0000] {
                content.extend_from_slice(&number.to_be_bytes());
            }
            content.extend_from_slice(&(width << 16).to_be_bytes());
            content.extend_from_slice(&(width << 16).to_be_bytes());
            boxed(b"tkhd", &content)
        };
        let tracks = [boxed(b"trak", &header(640)), boxed(b"trak", &header(0))].concat();
        let film = [
            boxed(b"ftyp", b"isom"),
            boxed(b"mdat", &[7; 50]),
            boxed(b"moov", &tracks),
        ]
        .concat();
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("clip.mp4");
        std::fs::write(&path, &film).expect("written");
        assert!(turn_film(&path, true));
        let once = std::fs::read(&path).expect("read");
        assert_eq!(once.len(), film.len());
        let changed = (0..film.len()).filter(|at| film[*at] != once[*at]).count();
        // The picture track's matrix, and not the sound track's.
        assert!((1..=16).contains(&changed), "{changed} bytes changed");
        assert!(turn_film(&path, false));
        assert_eq!(std::fs::read(&path).expect("read"), film);
        std::fs::write(&path, b"not a film at all").expect("written");
        assert!(!turn_film(&path, true));
    }
}
