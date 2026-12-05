//! What a sound file says of itself — its title, artist, album and the like — read and
//! written as lines of text (ADR-0015). An MP3 holds them in an ID3v2 tag before the sound, a
//! FLAC file in a block of comments before it, an Ogg file (Vorbis or Opus) in the packet
//! after its first, a WAV file in a list of its own, and an MPEG-4
//! sound file (`.m4a`) in a list inside its index. Writing them changes that alone: the sound
//! keeps its bytes, and the file its length when there is room.
//!
//! Left out: an ID3 tag older than version 2.3, one that is unsynchronised or has an
//! extended header, a file that says one of these things twice, an MPEG-4 file with no list
//! yet or one cut into fragments, its track number, and an Ogg file that holds more than
//! one stream.

/// The names shown, in order, each with the frame that holds it. The year's frame differs by
/// the tag's version (`YEAR`).
const NAMES: [(&str, [u8; 4]); 8] = [
    ("Title", *b"TIT2"),
    ("Artist", *b"TPE1"),
    ("Album", *b"TALB"),
    ("Album Artist", *b"TPE2"),
    ("Composer", *b"TCOM"),
    ("Genre", *b"TCON"),
    ("Year", YEAR[0]),
    ("Track", *b"TRCK"),
];
/// The frame a year is held in, by version 2.3 and 2.4.
const YEAR: [[u8; 4]; 2] = [*b"TYER", *b"TDRC"];
const HEADER_BYTES: usize = 10;
/// The room left after the frames of a tag that is written anew, for later changes.
const PADDING_BYTES: usize = 1024;
/// The largest tag: four bytes of seven bits each.
const TAG_MAX_BYTES: usize = (1 << 28) - 1;

/// A number written seven bits to the byte, as a tag's sizes are.
fn synchsafe(bytes: &[u8]) -> Option<usize> {
    bytes.iter().try_fold(0usize, |sum, byte| {
        (*byte < 0x80).then_some(sum << 7 | usize::from(*byte))
    })
}

fn as_synchsafe(size: usize) -> [u8; 4] {
    [21, 14, 7, 0].map(|shift| (size >> shift & 0x7f) as u8)
}

/// One frame of a tag: its name, all its bytes, and where its content starts in them.
struct Frame<'a> {
    id: [u8; 4],
    bytes: &'a [u8],
}

/// A file's tag: its version (3 or 4), its frames, and where the sound starts.
struct Tag<'a> {
    version: u8,
    frames: Vec<Frame<'a>>,
    end: usize,
}

/// The name whose frame is `id`.
fn name_of(id: [u8; 4]) -> Option<usize> {
    NAMES
        .iter()
        .position(|(_, frame)| *frame == id || (*frame == YEAR[0] && id == YEAR[1]))
}

/// The tag `bytes` starts with. A file with none has no frames and its sound at its start.
/// `None` when it is not an MP3 or its tag is one of the kinds left out.
fn tag(bytes: &[u8]) -> Option<Tag<'_>> {
    if bytes.get(..3)? != b"ID3" {
        // Sound alone starts with a frame's eleven set bits.
        let sound = bytes[0] == 0xff && bytes.get(1)? & 0xe0 == 0xe0;
        return sound.then_some(Tag {
            version: 3,
            frames: Vec::new(),
            end: 0,
        });
    }
    let version = *bytes.get(3)?;
    let plain = matches!(version, 3 | 4) && *bytes.get(5)? == 0;
    let end = HEADER_BYTES + synchsafe(bytes.get(6..HEADER_BYTES)?)?;
    let held = bytes.get(..end).filter(|_| plain)?;
    let mut frames = Vec::new();
    let mut at = HEADER_BYTES;
    while at + HEADER_BYTES <= end && held[at] != 0 {
        let id: [u8; 4] = held[at..at + 4].try_into().ok()?;
        let size = &held[at + 4..at + 8];
        let size = match version {
            4 => synchsafe(size)?,
            _ => u32::from_be_bytes(size.try_into().ok()?) as usize,
        };
        let frame_end = at.checked_add(HEADER_BYTES)?.checked_add(size)?;
        frames.push(Frame {
            id,
            bytes: held.get(at..frame_end)?,
        });
        at = frame_end;
    }
    // Only padding may follow the frames.
    held[at..].iter().all(|byte| *byte == 0).then_some(Tag {
        version,
        frames,
        end,
    })
}

/// What a text frame says. `None` when it is packed or encrypted, or says several things.
fn frame_text(frame: &Frame<'_>) -> Option<String> {
    // The second flag byte says the frame is packed, encrypted or grouped.
    let content = frame
        .bytes
        .get(HEADER_BYTES..)
        .filter(|_| frame.bytes[9] == 0)?;
    let (encoding, text) = content.split_first()?;
    let wide = |text: &[u8], little: bool| {
        let units: Vec<u16> = text
            .as_chunks::<2>()
            .0
            .iter()
            .map(|two| {
                if little {
                    u16::from_le_bytes(*two)
                } else {
                    u16::from_be_bytes(*two)
                }
            })
            .collect();
        String::from_utf16(&units).ok()
    };
    let said = match encoding {
        0 => text.iter().map(|byte| char::from(*byte)).collect(),
        1 => match text.get(..2)? {
            [0xff, 0xfe] => wide(&text[2..], true)?,
            [0xfe, 0xff] => wide(&text[2..], false)?,
            _ => return None,
        },
        2 => wide(text, false)?,
        3 => String::from_utf8(text.to_vec()).ok()?,
        _ => return None,
    };
    let said = said.trim_end_matches('\0');
    (!said.contains(['\0', '\n', '\r'])).then(|| said.to_owned())
}

/// How a text frame writes its text: one byte to the letter, sixteen bits to the letter
/// after a mark of their order, sixteen bits high byte first, or UTF-8.
#[derive(Clone, Copy, PartialEq)]
enum Written {
    Latin,
    Marked { little: bool },
    Wide,
    Utf8,
}

impl Written {
    /// How a tag of `version` writes `text` when no frame says how.
    fn plainly(text: &str, version: u8) -> Self {
        if version == 4 {
            Self::Utf8
        } else if Self::Latin.holds(text) {
            Self::Latin
        } else {
            Self::Marked { little: true }
        }
    }

    /// How the text frame `frame` writes its text, and whether a NUL ends it.
    fn of(frame: &Frame<'_>) -> Option<(Self, bool)> {
        let (encoding, text) = frame.bytes.get(HEADER_BYTES..)?.split_first()?;
        let written = match (encoding, text.get(..2)) {
            (0, _) => Self::Latin,
            (1, Some([0xff, 0xfe])) => Self::Marked { little: true },
            (1, Some([0xfe, 0xff])) => Self::Marked { little: false },
            (2, _) => Self::Wide,
            (3, _) => Self::Utf8,
            _ => return None,
        };
        let ended = match written {
            Self::Latin | Self::Utf8 => text.ends_with(&[0]),
            Self::Marked { .. } | Self::Wide => text.len() % 2 == 0 && text.ends_with(&[0, 0]),
        };
        Some((written, ended))
    }

    fn holds(self, text: &str) -> bool {
        self != Self::Latin || text.chars().all(|letter| u32::from(letter) < 0x100)
    }

    /// A frame's content saying `text`.
    fn content(self, text: &str, ended: bool) -> Vec<u8> {
        let wide = |little: bool| {
            text.encode_utf16()
                .chain(ended.then_some(0))
                .flat_map(move |unit| {
                    if little {
                        unit.to_le_bytes()
                    } else {
                        unit.to_be_bytes()
                    }
                })
        };
        let mut content = Vec::new();
        match self {
            Self::Latin => {
                content.push(0);
                content.extend(text.chars().map(|letter| letter as u8));
            }
            Self::Marked { little } => {
                content.push(1);
                content.extend_from_slice(if little { &[0xff, 0xfe] } else { &[0xfe, 0xff] });
                content.extend(wide(little));
            }
            Self::Wide => {
                content.push(2);
                content.extend(wide(false));
            }
            Self::Utf8 => {
                content.push(3);
                content.extend_from_slice(text.as_bytes());
            }
        }
        if ended && matches!(self, Self::Latin | Self::Utf8) {
            content.push(0);
        }
        content
    }
}

/// A text frame `id` saying `text` in a tag of `version`, written as `like` writes its own
/// text when it can hold this one, so that a change taken back leaves the frame's bytes.
fn text_frame(id: [u8; 4], text: &str, version: u8, like: Option<&Frame<'_>>) -> Vec<u8> {
    let (written, ended) = like
        .and_then(Written::of)
        .filter(|(written, _)| written.holds(text))
        .unwrap_or((Written::plainly(text, version), false));
    let content = written.content(text, ended);
    let size = match version {
        4 => as_synchsafe(content.len()),
        _ => (content.len() as u32).to_be_bytes(),
    };
    let mut frame = id.to_vec();
    frame.extend_from_slice(&size);
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&content);
    frame
}

/// What each of `NAMES` says in `tag`, empty for one it does not hold.
fn values(tag: &Tag<'_>) -> Option<[String; NAMES.len()]> {
    let mut values: [String; NAMES.len()] = Default::default();
    for frame in &tag.frames {
        if let Some(name) = name_of(frame.id).filter(|name| values[*name].is_empty()) {
            values[name] = frame_text(frame)?;
        }
    }
    Some(values)
}

/// What the sound file `bytes` says of itself, a line to each of `NAMES`: `Title: Night Bus`.
pub fn said(bytes: &[u8]) -> Option<String> {
    let (values, holds) = if let Some(blocks) = Blocks::of(bytes) {
        (blocks.values()?, [true; NAMES.len()])
    } else if let Some(stream) = Stream::of(bytes) {
        (stream.comments()?.values()?, [true; NAMES.len()])
    } else if let Some(wave) = Wave::of(bytes) {
        (wave.values()?, WAVE_NAMES.map(|name| name.is_some()))
    } else if let Some(film) = Items::of_file(bytes) {
        (film.values()?, ITEMS.map(|item| item.is_some()))
    } else {
        (values(&tag(bytes)?)?, [true; NAMES.len()])
    };
    // A name the kind of file has no place for is left out.
    Some(
        (0..NAMES.len())
            .filter(|name| holds[*name])
            .map(|name| format!("{}: {}\n", NAMES[name].0, values[name]))
            .collect(),
    )
}

/// The values the lines of `text` give to `NAMES`. `None` for a line that names none of them
/// or names one twice. A name left out says nothing. A value is everything after the colon
/// and its space, so that what is typed, a space at its end too, reads back as typed.
fn values_said(text: &str) -> Option<[String; NAMES.len()]> {
    let mut values: [Option<String>; NAMES.len()] = Default::default();
    for line in text.lines().filter(|line| !line.is_empty()) {
        let (name, value) = line.split_once(':')?;
        let name = NAMES.iter().position(|(known, _)| *known == name)?;
        let value = match value.strip_prefix(' ') {
            Some(value) => value,
            None if value.is_empty() => value,
            None => return None,
        };
        if values[name].replace(value.to_owned()).is_some() {
            return None;
        }
    }
    Some(values.map(Option::unwrap_or_default))
}

/// The MP3 `bytes` saying of itself what the lines of `text` say (`said`). Frames that say
/// other things — a cover, lyrics — keep their bytes and their order, and so does the sound.
/// A tag with room is written over where it stands, so the file keeps its length.
pub fn with_said(bytes: &[u8], text: &str) -> Option<Vec<u8>> {
    if let Some(blocks) = Blocks::of(bytes) {
        return blocks.with_values(bytes, &values_said(text)?);
    }
    if let Some(stream) = Stream::of(bytes) {
        return stream.with_values(&values_said(text)?);
    }
    if let Some(wave) = Wave::of(bytes) {
        return wave.with_values(bytes, &values_said(text)?);
    }
    if let Some(film) = Items::of_file(bytes) {
        return film.with_values(&values_said(text)?);
    }
    let tag = tag(bytes)?;
    let now = values(&tag)?;
    let wanted = values_said(text)?;
    if wanted == now {
        return Some(bytes.to_vec());
    }
    let frames = frames_saying(&tag, &now, &wanted);
    tagged(bytes, &tag, &frames, &wanted)
}

/// The frame that says `text` for the name `name` in a tag of `version`: written as `like`
/// when there is one, and otherwise under the name's own id.
fn frame_saying(version: u8, name: usize, text: &str, like: Option<&Frame<'_>>) -> Vec<u8> {
    let id = match (like, NAMES[name].1) {
        (Some(frame), _) => frame.id,
        (None, id) if id == YEAR[0] => YEAR[usize::from(version == 4)],
        (None, id) => id,
    };
    text_frame(id, text, version, like)
}

/// The frames of `tag`, which says `now`, saying `wanted` instead, and which of `NAMES` they
/// say. A name's first frame says it, and the frames that say other things keep their bytes.
fn frames_kept(
    tag: &Tag<'_>,
    now: &[String; NAMES.len()],
    wanted: &[String; NAMES.len()],
) -> (Vec<u8>, [bool; NAMES.len()]) {
    let mut written = [false; NAMES.len()];
    let mut frames = Vec::new();
    for frame in &tag.frames {
        match name_of(frame.id) {
            None => frames.extend_from_slice(frame.bytes),
            Some(name) if !written[name] && !wanted[name].is_empty() => {
                written[name] = true;
                // A frame that says the same keeps its bytes, however it was written.
                if wanted[name] == now[name] {
                    frames.extend_from_slice(frame.bytes);
                } else {
                    let said = frame_saying(tag.version, name, &wanted[name], Some(frame));
                    frames.extend_from_slice(&said);
                }
            }
            Some(_) => {}
        }
    }
    (frames, written)
}

/// The frames of `tag`, which says `now`, saying `wanted` instead: those it holds, then a new
/// one for each name it did not say.
fn frames_saying(
    tag: &Tag<'_>,
    now: &[String; NAMES.len()],
    wanted: &[String; NAMES.len()],
) -> Vec<u8> {
    let (mut frames, written) = frames_kept(tag, now, wanted);
    for name in 0..NAMES.len() {
        if !written[name] && !wanted[name].is_empty() {
            frames.extend_from_slice(&frame_saying(tag.version, name, &wanted[name], None));
        }
    }
    frames
}

/// The MP3 `bytes` with `frames` as the frames of its `tag`, written over where the tag stands
/// when there is room. `None` when the tag would be too long, or does not read back as `wanted`.
fn tagged(
    bytes: &[u8],
    tag: &Tag<'_>,
    frames: &[u8],
    wanted: &[String; NAMES.len()],
) -> Option<Vec<u8>> {
    let room = tag.end.saturating_sub(HEADER_BYTES);
    let size = if tag.end > 0 && frames.len() <= room {
        room
    } else {
        frames.len() + PADDING_BYTES
    };
    if size > TAG_MAX_BYTES {
        return None;
    }
    let mut file = Vec::with_capacity(HEADER_BYTES + size + bytes.len() - tag.end);
    file.extend_from_slice(&[b'I', b'D', b'3', tag.version, 0, 0]);
    file.extend_from_slice(&as_synchsafe(size));
    file.extend_from_slice(frames);
    file.resize(HEADER_BYTES + size, 0);
    file.extend_from_slice(&bytes[tag.end..]);
    // It reads back as what was asked.
    (values(&self::tag(&file)?)? == *wanted).then_some(file)
}

// --- FLAC ----------------------------------------------------------------------------------

/// The comment that holds each of `NAMES`, in their order.
const COMMENTS: [&str; NAMES.len()] = [
    "TITLE",
    "ARTIST",
    "ALBUM",
    "ALBUMARTIST",
    "COMPOSER",
    "GENRE",
    "DATE",
    "TRACKNUMBER",
];
const FLAC: &[u8; 4] = b"fLaC";
/// The kinds of block before a FLAC file's sound that are read here.
const PADDING_BLOCK: u8 = 1;
const COMMENT_BLOCK: u8 = 4;
/// A block's header: its kind, and its length in three bytes.
const BLOCK_HEADER_BYTES: usize = 4;
const BLOCK_MAX_BYTES: usize = (1 << 24) - 1;

/// Where a block's content stands in its file.
#[derive(Clone)]
struct Block {
    kind: u8,
    content: std::ops::Range<usize>,
}

/// A FLAC file's comments: the block they stand in, the block of padding when there is one,
/// who wrote the file, and each comment as `NAME=value`.
struct Blocks<'a> {
    comments: Block,
    padding: Option<Block>,
    held: Comments<'a>,
}

/// Comments as FLAC and Ogg files hold them: who wrote the file, each comment as
/// `NAME=value`, and where they end in the bytes they were read from.
struct Comments<'a> {
    vendor: &'a [u8],
    said: Vec<&'a [u8]>,
    end: usize,
}

impl<'a> Comments<'a> {
    fn of(held: &'a [u8]) -> Option<Self> {
        let long =
            |at: usize| Some(u32::from_le_bytes(held.get(at..at + 4)?.try_into().ok()?) as usize);
        let vendor = held.get(4..4 + long(0)?)?;
        let mut at = 4 + vendor.len();
        let count = long(at)?;
        at += 4;
        let mut said = Vec::new();
        for _ in 0..count {
            let comment = held.get(at + 4..at + 4 + long(at)?)?;
            at += 4 + comment.len();
            said.push(comment);
        }
        Some(Self {
            vendor,
            said,
            end: at,
        })
    }

    /// Which of `NAMES` the comment `said` holds, and its value.
    fn named(said: &[u8]) -> Option<(usize, &str)> {
        let (name, value) = std::str::from_utf8(said).ok()?.split_once('=')?;
        let name = COMMENTS
            .iter()
            .position(|known| known.eq_ignore_ascii_case(name))?;
        Some((name, value))
    }

    /// What each of `NAMES` says, empty for one not held. `None` when one is said twice (two
    /// artists, each a comment) or over more than a line.
    fn values(&self) -> Option<[String; NAMES.len()]> {
        let mut values: [Option<String>; NAMES.len()] = Default::default();
        for (name, value) in self.said.iter().filter_map(|said| Self::named(said)) {
            let plain = !value.contains(['\n', '\r']) && !value.is_empty();
            if !plain || values[name].replace(value.to_owned()).is_some() {
                return None;
            }
        }
        Some(values.map(Option::unwrap_or_default))
    }

    /// The comments saying `wanted` in place of `now`, as bytes. Comments that say other
    /// things keep their bytes and their order.
    fn with(&self, now: &[String; NAMES.len()], wanted: &[String; NAMES.len()]) -> Option<Vec<u8>> {
        let mut said: Vec<Vec<u8>> = Vec::new();
        for comment in &self.said {
            match Self::named(comment) {
                None => said.push(comment.to_vec()),
                Some((name, _)) if wanted[name] == now[name] => said.push(comment.to_vec()),
                Some((name, _)) if !wanted[name].is_empty() => {
                    // The name stays as the file wrote it.
                    let kept = &comment[..comment.iter().position(|byte| *byte == b'=')?];
                    said.push([kept, b"=", wanted[name].as_bytes()].concat());
                }
                Some(_) => {}
            }
        }
        for name in 0..NAMES.len() {
            if now[name].is_empty() && !wanted[name].is_empty() {
                said.push(format!("{}={}", COMMENTS[name], wanted[name]).into_bytes());
            }
        }
        let mut held = (self.vendor.len() as u32).to_le_bytes().to_vec();
        held.extend_from_slice(self.vendor);
        held.extend_from_slice(&(said.len() as u32).to_le_bytes());
        for comment in &said {
            held.extend_from_slice(&(comment.len() as u32).to_le_bytes());
            held.extend_from_slice(comment);
        }
        Some(held)
    }
}

impl<'a> Blocks<'a> {
    /// The comments of the FLAC file `bytes`. `None` when it is not one or holds no block of
    /// comments, as every file an encoder writes does.
    fn of(bytes: &'a [u8]) -> Option<Self> {
        if bytes.get(..FLAC.len())? != FLAC {
            return None;
        }
        let mut blocks = Vec::new();
        let mut at = FLAC.len();
        loop {
            let header = bytes.get(at..at + BLOCK_HEADER_BYTES)?;
            let length = u32::from_be_bytes([0, header[1], header[2], header[3]]) as usize;
            let content = at + BLOCK_HEADER_BYTES..at + BLOCK_HEADER_BYTES + length;
            bytes.get(content.clone())?;
            at = content.end;
            blocks.push(Block {
                kind: header[0] & 0x7f,
                content,
            });
            if header[0] & 0x80 != 0 {
                break;
            }
        }
        let of_kind = |kind: u8| blocks.iter().find(|block| block.kind == kind).cloned();
        let comments = of_kind(COMMENT_BLOCK)?;
        let held = Comments::of(&bytes[comments.content.clone()])?;
        (held.end == comments.content.len()).then_some(Self {
            comments,
            padding: of_kind(PADDING_BLOCK),
            held,
        })
    }

    fn values(&self) -> Option<[String; NAMES.len()]> {
        self.held.values()
    }

    /// The file `bytes` saying `wanted`. Comments that say other things keep their bytes and
    /// their order. The padding takes up the difference when it can, so the file keeps its
    /// length; otherwise the file grows or shrinks by it.
    fn with_values(&self, bytes: &[u8], wanted: &[String; NAMES.len()]) -> Option<Vec<u8>> {
        let now = self.values()?;
        if *wanted == now {
            return Some(bytes.to_vec());
        }
        let held = self.held.with(&now, wanted)?;
        // The padding gives up what the comments gain, or takes what they lose.
        let padding = self.padding.as_ref().and_then(|padding| {
            let length = (padding.content.len() + self.comments.content.len())
                .checked_sub(held.len())
                .filter(|length| *length <= BLOCK_MAX_BYTES)?;
            Some((padding, length))
        });
        if held.len() > BLOCK_MAX_BYTES {
            return None;
        }
        let length_of = |length: usize| [(length >> 16) as u8, (length >> 8) as u8, length as u8];
        // The two blocks, in the order they stand in the file.
        let mut changes = vec![(&self.comments, held.as_slice(), held.len())];
        if let Some((block, length)) = padding {
            changes.push((block, &[][..], length));
        }
        changes.sort_by_key(|(block, _, _)| block.content.start);
        let mut file = Vec::with_capacity(bytes.len() + held.len());
        let mut copied = 0;
        for (block, content, length) in changes {
            file.extend_from_slice(&bytes[copied..block.content.start - 3]);
            file.extend_from_slice(&length_of(length));
            file.extend_from_slice(content);
            file.resize(file.len() + length - content.len(), 0);
            copied = block.content.end;
        }
        file.extend_from_slice(&bytes[copied..]);
        // It reads back as what was asked.
        let reads_back = Blocks::of(&file)?.values()? == *wanted;
        reads_back.then_some(file)
    }
}

// --- Ogg -----------------------------------------------------------------------------------

/// What stands in a page before its table of segments, and where in it.
const PAGE_HEADER_BYTES: usize = 27;
const PAGE_NUMBER_AT: usize = 18;
const PAGE_CHECK_AT: usize = 22;
/// The bit of a page's kind that says it starts in the middle of a packet.
const PAGE_CONTINUES: u8 = 0x01;
/// The most segments a page holds, and the length that says a packet goes on past its segment.
const PAGE_SEGMENTS: usize = 255;
const SEGMENT_FULL: usize = 255;
/// The position a page gives when no packet ends on it.
const NO_POSITION: [u8; 8] = [0xff; 8];

/// An Ogg page's check: a CRC-32 that starts at nothing, high bit first, over the page with
/// zeroes where the check stands.
fn page_check(page: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0u32; 256];
        let mut index = 0;
        while index < 256 {
            let mut check = (index as u32) << 24;
            let mut bit = 0;
            while bit < 8 {
                check = if check & 0x8000_0000 != 0 {
                    check << 1 ^ 0x04c1_1db7
                } else {
                    check << 1
                };
                bit += 1;
            }
            table[index] = check;
            index += 1;
        }
        table
    };
    page.iter().fold(0, |check, byte| {
        check << 8 ^ TABLE[usize::from((check >> 24) as u8 ^ byte)]
    })
}

/// `page` with its check written in.
fn checked(mut page: Vec<u8>) -> Vec<u8> {
    page[PAGE_CHECK_AT..PAGE_CHECK_AT + 4].fill(0);
    let check = page_check(&page);
    page[PAGE_CHECK_AT..PAGE_CHECK_AT + 4].copy_from_slice(&check.to_le_bytes());
    page
}

/// A page of an Ogg file: where it stands, its table of segment lengths, and its content.
struct Page {
    whole: std::ops::Range<usize>,
    lengths: std::ops::Range<usize>,
}

/// The pages of the Ogg file `bytes`. `None` when it is not one, or holds more than one
/// stream.
fn pages(bytes: &[u8]) -> Option<Vec<Page>> {
    let serial = bytes.get(14..18)?;
    let mut pages = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let header = bytes.get(at..at + PAGE_HEADER_BYTES)?;
        if &header[..5] != b"OggS\0" || &header[14..18] != serial {
            return None;
        }
        let lengths = at + PAGE_HEADER_BYTES..at + PAGE_HEADER_BYTES + usize::from(header[26]);
        let held: usize = bytes
            .get(lengths.clone())?
            .iter()
            .map(|length| usize::from(*length))
            .sum();
        bytes.get(lengths.end..lengths.end + held)?;
        pages.push(Page {
            whole: at..lengths.end + held,
            lengths: lengths.clone(),
        });
        at = lengths.end + held;
    }
    Some(pages)
}

/// An Ogg file of one Vorbis or Opus stream: its pages, the packets that follow its first up
/// to where the sound starts (the comments, and for Vorbis its codebooks), the mark the
/// comments' packet starts with, and the page the sound starts on.
struct Stream<'a> {
    bytes: &'a [u8],
    pages: Vec<Page>,
    packets: Vec<Vec<u8>>,
    mark: &'static [u8],
    sound: usize,
}

/// The mark the comments' packet starts with, and how many packets stand before the sound, in
/// a stream whose first packet is `first`. `None` when it is neither Vorbis nor Opus.
fn marked(first: &[u8]) -> Option<(&'static [u8], usize)> {
    if first.starts_with(b"\x01vorbis") {
        Some((b"\x03vorbis", 2))
    } else if first.starts_with(b"OpusHead") {
        Some((b"OpusTags", 1))
    } else {
        None
    }
}

/// Every segment of every one of `packets`: a packet ends with one that is not full.
fn segments(packets: &[Vec<u8>]) -> Vec<&[u8]> {
    let mut segments: Vec<&[u8]> = Vec::new();
    for packet in packets {
        segments.extend(packet.chunks(SEGMENT_FULL));
        if packet.len() % SEGMENT_FULL == 0 {
            segments.push(&[]);
        }
    }
    segments
}

/// The page numbered `number` after the page `first`, holding the segments `held`, with its
/// check. `continues` says it starts in the middle of a packet.
fn page_of(first: &[u8], number: usize, held: &[&[u8]], continues: bool) -> Vec<u8> {
    let ends_packet = held.iter().any(|segment| segment.len() < SEGMENT_FULL);
    let mut page = b"OggS\0".to_vec();
    page.push(if continues { PAGE_CONTINUES } else { 0 });
    page.extend_from_slice(if ends_packet { &[0; 8] } else { &NO_POSITION });
    page.extend_from_slice(&first[14..18]);
    page.extend_from_slice(&(number as u32 + 1).to_le_bytes());
    page.extend_from_slice(&[0; 4]);
    page.push(held.len() as u8);
    page.extend(held.iter().map(|segment| segment.len() as u8));
    page.extend(held.iter().flat_map(|segment| segment.iter()));
    checked(page)
}

impl<'a> Stream<'a> {
    fn of(bytes: &'a [u8]) -> Option<Self> {
        let pages = pages(bytes)?;
        let first = &bytes[pages.first()?.lengths.end..pages[0].whole.end];
        let (mark, headers) = marked(first)?;
        let mut packets = vec![Vec::new()];
        for (index, page) in pages.iter().enumerate().skip(1) {
            let mut at = page.lengths.end;
            for (place, length) in bytes[page.lengths.clone()].iter().enumerate() {
                let length = usize::from(*length);
                packets
                    .last_mut()?
                    .extend_from_slice(&bytes[at..at + length]);
                at += length;
                if length == SEGMENT_FULL {
                    continue;
                }
                if packets.len() < headers {
                    packets.push(Vec::new());
                    continue;
                }
                // The sound starts on a page of its own.
                let ends_page = place + 1 == page.lengths.len();
                return ends_page.then_some(Self {
                    bytes,
                    pages,
                    packets,
                    mark,
                    sound: index + 1,
                });
            }
        }
        None
    }

    /// The comments, in the packet that holds them after its mark.
    fn comments(&self) -> Option<Comments<'_>> {
        Comments::of(self.packets[0].strip_prefix(self.mark)?)
    }

    /// The file saying `wanted`: the pages between its first and its sound are laid out again
    /// around the new comments, and the pages of sound keep their bytes, or only take a new
    /// number and check when the pages before them are more or fewer.
    fn with_values(&self, wanted: &[String; NAMES.len()]) -> Option<Vec<u8>> {
        let comments = self.comments()?;
        let now = comments.values()?;
        if *wanted == now {
            return Some(self.bytes.to_vec());
        }
        // What follows the comments in their packet (a closing bit, or room) stays.
        let after = &self.packets[0][self.mark.len() + comments.end..];
        let mut packets = vec![[self.mark, &comments.with(&now, wanted)?, after].concat()];
        packets.extend_from_slice(&self.packets[1..]);
        let segments = segments(&packets);
        let first = &self.bytes[self.pages[0].whole.clone()];
        let mut file = first.to_vec();
        let mut continues = false;
        let laid = segments.chunks(PAGE_SEGMENTS);
        let count = laid.len();
        for (number, held) in laid.enumerate() {
            let page = page_of(first, number, held, continues);
            continues = held.last()?.len() == SEGMENT_FULL;
            file.extend_from_slice(&page);
        }
        for (index, page) in self.pages.iter().enumerate().skip(self.sound) {
            let mut page = self.bytes[page.whole.clone()].to_vec();
            if count + 1 != self.sound {
                let number = u32::try_from(index + count + 1 - self.sound).ok()?;
                page[PAGE_NUMBER_AT..PAGE_NUMBER_AT + 4].copy_from_slice(&number.to_le_bytes());
                page = checked(page);
            }
            file.extend_from_slice(&page);
        }
        let reads_back = Stream::of(&file)?.comments()?.values()? == *wanted;
        reads_back.then_some(file)
    }
}

// --- WAV -----------------------------------------------------------------------------------

/// The chunk of a WAV file's list that holds each of `NAMES`; none for a name it has no
/// place for.
const WAVE_NAMES: [Option<&[u8; 4]>; NAMES.len()] = [
    Some(b"INAM"),
    Some(b"IART"),
    Some(b"IPRD"),
    None,
    None,
    Some(b"IGNR"),
    Some(b"ICRD"),
    Some(b"IPRT"),
];
/// A chunk's name and its length, before its content.
const CHUNK_HEADER_BYTES: usize = 8;
/// Where a WAV file's chunks start, after `RIFF`, its length and `WAVE`.
const WAVE_CHUNKS_AT: usize = 12;

/// One chunk of a WAV file's list: its name, all its bytes, and what it says.
struct Said<'a> {
    id: [u8; 4],
    bytes: &'a [u8],
    text: &'a [u8],
}

/// A WAV file's list of what it says of itself: where the list stands, when it has one, and
/// its chunks.
struct Wave<'a> {
    list: Option<std::ops::Range<usize>>,
    said: Vec<Said<'a>>,
}

/// A chunk: its name, where its content stands, and where the next chunk starts.
type Chunk = ([u8; 4], std::ops::Range<usize>, usize);

/// The chunks of `bytes` from `at`: each one's name, where its content stands, and where the
/// next starts (a chunk of odd length is padded).
fn chunks(bytes: &[u8], mut at: usize) -> Option<Vec<Chunk>> {
    let mut found = Vec::new();
    while at < bytes.len() {
        let id: [u8; 4] = bytes.get(at..at + 4)?.try_into().ok()?;
        let size = u32::from_le_bytes(bytes.get(at + 4..at + 8)?.try_into().ok()?) as usize;
        let content = at + CHUNK_HEADER_BYTES..at + CHUNK_HEADER_BYTES + size;
        bytes.get(content.clone())?;
        at = (content.end + size % 2).min(bytes.len());
        found.push((id, content, at));
    }
    Some(found)
}

/// A chunk named `id` holding `content`, padded to an even length.
fn chunk(id: &[u8; 4], content: &[u8]) -> Vec<u8> {
    let mut chunk = id.to_vec();
    chunk.extend_from_slice(&(content.len() as u32).to_le_bytes());
    chunk.extend_from_slice(content);
    chunk.resize(chunk.len() + content.len() % 2, 0);
    chunk
}

impl<'a> Wave<'a> {
    fn of(bytes: &'a [u8]) -> Option<Self> {
        let wave = bytes.get(..4)? == b"RIFF" && bytes.get(8..WAVE_CHUNKS_AT)? == b"WAVE";
        let length = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
        if !wave || length + 8 != bytes.len() {
            return None;
        }
        let listed = chunks(bytes, WAVE_CHUNKS_AT)?
            .into_iter()
            .find(|(id, content, _)| id == b"LIST" && bytes[content.clone()].starts_with(b"INFO"));
        let Some((_, content, next)) = listed else {
            return Some(Self {
                list: None,
                said: Vec::new(),
            });
        };
        let held = &bytes[content.start + 4..content.end];
        let said = chunks(held, 0)?
            .into_iter()
            .scan(0, |start, (id, content, next)| {
                let said = Said {
                    id,
                    bytes: &held[*start..next],
                    text: &held[content],
                };
                *start = next;
                Some(said)
            })
            .collect();
        Some(Self {
            list: Some(content.start - CHUNK_HEADER_BYTES..next),
            said,
        })
    }

    /// Which of `NAMES` the chunk `id` holds. A track is also written as `ITRK`.
    fn named(id: [u8; 4]) -> Option<usize> {
        WAVE_NAMES
            .iter()
            .position(|name| *name == Some(&id))
            .or_else(|| (&id == b"ITRK").then_some(NAMES.len() - 1))
    }

    fn values(&self) -> Option<[String; NAMES.len()]> {
        let mut values: [Option<String>; NAMES.len()] = Default::default();
        for said in &self.said {
            let Some(name) = Self::named(said.id) else {
                continue;
            };
            let text = std::str::from_utf8(said.text).ok()?.trim_end_matches('\0');
            let plain = !text.contains(['\0', '\n', '\r']) && !text.is_empty();
            if !plain || values[name].replace(text.to_owned()).is_some() {
                return None;
            }
        }
        Some(values.map(Option::unwrap_or_default))
    }

    /// The file `bytes` saying `wanted`: its list written again where it stands, or put at
    /// the file's end when it has none. Every other chunk keeps its bytes.
    fn with_values(&self, bytes: &[u8], wanted: &[String; NAMES.len()]) -> Option<Vec<u8>> {
        let now = self.values()?;
        if *wanted == now {
            return Some(bytes.to_vec());
        }
        let held = self.list_saying(&now, wanted)?;
        let list = self.list.clone().unwrap_or(bytes.len()..bytes.len());
        let mut file = bytes[..list.start].to_vec();
        // A list that says nothing is left out.
        if held.len() > 4 {
            file.extend_from_slice(&chunk(b"LIST", &held));
        }
        file.extend_from_slice(&bytes[list.end..]);
        let length = u32::try_from(file.len() - 8).ok()?;
        file[4..8].copy_from_slice(&length.to_le_bytes());
        let reads_back = Wave::of(&file)?.values()? == *wanted;
        reads_back.then_some(file)
    }

    /// What the list, which says `now`, holds when it says `wanted`: each chunk of a changed
    /// name written again or left out, every other chunk as it was, then the names it did not
    /// say.
    fn list_saying(
        &self,
        now: &[String; NAMES.len()],
        wanted: &[String; NAMES.len()],
    ) -> Option<Vec<u8>> {
        // A value ends with a NUL, as the files that hold these do.
        let said_of = |id: &[u8; 4], text: &str| chunk(id, &[text.as_bytes(), &[0]].concat());
        let mut held = b"INFO".to_vec();
        for said in &self.said {
            match Self::named(said.id) {
                Some(name) if wanted[name] != now[name] => {
                    if !wanted[name].is_empty() {
                        held.extend_from_slice(&said_of(&said.id, &wanted[name]));
                    }
                }
                _ => held.extend_from_slice(said.bytes),
            }
        }
        for name in 0..NAMES.len() {
            if now[name].is_empty() && !wanted[name].is_empty() {
                held.extend_from_slice(&said_of(WAVE_NAMES[name]?, &wanted[name]));
            }
        }
        Some(held)
    }
}

// --- MPEG-4 --------------------------------------------------------------------------------

/// The item of an MPEG-4 file's list that holds each of `NAMES`; none for the track, which
/// is held as two numbers.
const ITEMS: [Option<&[u8; 4]>; NAMES.len()] = [
    Some(b"\xa9nam"),
    Some(b"\xa9ART"),
    Some(b"\xa9alb"),
    Some(b"aART"),
    Some(b"\xa9wrt"),
    Some(b"\xa9gen"),
    Some(b"\xa9day"),
    None,
];
/// A box's length and its kind, before its content.
const BOX_HEADER_BYTES: usize = 8;
/// What stands in an item's `data` box before its text: the kind of value, and a locale.
const TEXT_DATA: [u8; 8] = [0, 0, 0, 1, 0, 0, 0, 0];
/// How deep the boxes of the index are followed to find where the sound's chunks stand.
const INDEX_DEPTH: usize = 6;

/// A box of an MPEG-4 file: its kind and where it stands, header and all.
#[derive(Clone)]
pub(crate) struct Boxed {
    pub(crate) kind: [u8; 4],
    pub(crate) whole: std::ops::Range<usize>,
}

impl Boxed {
    pub(crate) fn content(&self) -> std::ops::Range<usize> {
        self.whole.start + BOX_HEADER_BYTES..self.whole.end
    }
}

/// The boxes of `bytes` within `within`. `None` when one runs past it; a box whose length
/// takes eight bytes ends the list unless it is the sound itself, which nothing here opens.
pub(crate) fn boxes(bytes: &[u8], within: std::ops::Range<usize>) -> Option<Vec<Boxed>> {
    let mut found = Vec::new();
    let mut at = within.start;
    while at + BOX_HEADER_BYTES <= within.end {
        let size = u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize;
        let kind: [u8; 4] = bytes.get(at + 4..at + 8)?.try_into().ok()?;
        let size = match size {
            0 => within.end - at,
            1 => usize::try_from(u64::from_be_bytes(
                bytes.get(at + 8..at + 16)?.try_into().ok()?,
            ))
            .ok()?,
            size => size,
        };
        let end = at
            .checked_add(size)
            .filter(|end| *end <= within.end && size >= BOX_HEADER_BYTES)?;
        found.push(Boxed {
            kind,
            whole: at..end,
        });
        at = end;
    }
    Some(found)
}

/// An MPEG-4 file's list of what it says of itself: the boxes it stands in, outermost first
/// and the list last, the room left free after it, and the file's top boxes.
struct Items {
    path: Vec<Boxed>,
    free: Option<Boxed>,
    top: Vec<Boxed>,
    items: Vec<Boxed>,
}

impl Items {
    fn of(bytes: &[u8]) -> Option<Self> {
        if bytes.get(4..8)? != b"ftyp" {
            return None;
        }
        let top = boxes(bytes, 0..bytes.len())?;
        // A file cut into fragments says where its sound is in each of them.
        if top.iter().any(|held| &held.kind == b"moof") {
            return None;
        }
        let find =
            |held: &[Boxed], kind: &[u8; 4]| held.iter().find(|held| &held.kind == kind).cloned();
        let index = find(&top, b"moov")?;
        let user = find(&boxes(bytes, index.content())?, b"udta")?;
        let meta = find(&boxes(bytes, user.content())?, b"meta")?;
        // Four bytes of version stand before the boxes of this one.
        let inside = boxes(bytes, meta.content().start + 4..meta.whole.end)?;
        let list = find(&inside, b"ilst")?;
        let free = inside
            .iter()
            .find(|held| &held.kind == b"free" && held.whole.start == list.whole.end)
            .cloned();
        let items = boxes(bytes, list.content())?;
        // Each length here is rewritten in four bytes.
        let path = vec![index, user, meta, list];
        let short = |held: &Boxed| bytes[held.whole.start..held.whole.start + 4] != [0, 0, 0, 1];
        (path.iter().all(short)).then_some(Self {
            path,
            free,
            top,
            items,
        })
    }

    /// What the item `held` says as text. `None` when it holds something else.
    fn text<'a>(bytes: &'a [u8], held: &Boxed) -> Option<&'a str> {
        let data = boxes(bytes, held.content())?.into_iter().next()?;
        let content = &bytes[data.content()];
        let text = &data.kind == b"data" && content.get(..4)? == &TEXT_DATA[..4];
        std::str::from_utf8(content.get(TEXT_DATA.len()..).filter(|_| text)?).ok()
    }

    fn named(kind: [u8; 4]) -> Option<usize> {
        ITEMS.iter().position(|item| *item == Some(&kind))
    }

    fn values_in(&self, bytes: &[u8]) -> Option<[String; NAMES.len()]> {
        let mut values: [Option<String>; NAMES.len()] = Default::default();
        for held in &self.items {
            let Some(name) = Self::named(held.kind) else {
                continue;
            };
            let text = Self::text(bytes, held)?;
            let plain = !text.contains(['\0', '\n', '\r']) && !text.is_empty();
            if !plain || values[name].replace(text.to_owned()).is_some() {
                return None;
            }
        }
        Some(values.map(Option::unwrap_or_default))
    }
}

/// An MPEG-4 file's list read together with the file it was read from.
struct ItemsOf<'a> {
    items: Items,
    bytes: &'a [u8],
}

impl Items {
    /// `Items::of`, keeping the file beside it.
    fn of_file(bytes: &[u8]) -> Option<ItemsOf<'_>> {
        Some(ItemsOf {
            items: Self::of(bytes)?,
            bytes,
        })
    }
}

impl ItemsOf<'_> {
    fn values(&self) -> Option<[String; NAMES.len()]> {
        self.items.values_in(self.bytes)
    }

    /// Where the places of the table `held`, an `stco` or a `co64`, stand, with how many bytes
    /// each takes. `None` when they run past the file.
    fn chunk_table(&self, held: &Boxed) -> Option<(std::ops::Range<usize>, usize)> {
        let wide = if &held.kind == b"co64" { 8 } else { 4 };
        // After the version, the number of places.
        let content = held.content();
        let count = u32::from_be_bytes(
            self.bytes
                .get(content.start + 4..content.start + 8)?
                .try_into()
                .ok()?,
        ) as usize;
        let places = content.start + 8..content.start + 8 + count.checked_mul(wide)?;
        self.bytes.get(places.clone())?;
        Some((places, wide))
    }

    /// Where the tables that say where the sound's chunks stand are, with how many bytes each
    /// place takes: every track's `stco` or `co64`.
    fn chunk_tables(&self) -> Option<Vec<(std::ops::Range<usize>, usize)>> {
        let mut tables = Vec::new();
        let mut open = vec![(self.items.path[0].content(), 0)];
        while let Some((within, depth)) = open.pop() {
            for held in boxes(self.bytes, within)? {
                match &held.kind {
                    b"trak" | b"mdia" | b"minf" | b"stbl" if depth < INDEX_DEPTH => {
                        open.push((held.content(), depth + 1));
                    }
                    b"stco" | b"co64" => tables.push(self.chunk_table(&held)?),
                    _ => {}
                }
            }
        }
        Some(tables)
    }

    /// The file saying `wanted`. The list is written again where it stands. The room left
    /// free after it takes the difference when it can, so nothing else moves; otherwise the
    /// boxes it stands in are given their new lengths, and where the sound follows the index
    /// its chunks are said to stand that much further on.
    fn with_values(&self, wanted: &[String; NAMES.len()]) -> Option<Vec<u8>> {
        let (bytes, items) = (self.bytes, &self.items);
        let now = self.values()?;
        if *wanted == now {
            return Some(bytes.to_vec());
        }
        let held = self.list_saying(&now, wanted)?;
        let list = items.path.last()?;
        let (was, is) = (list.content().len(), held.len());
        let mut file = bytes.to_vec();
        // The free room after the list, when it can still be a box once it has given or taken.
        let room = items.free.as_ref().and_then(|free| {
            let length = (free.whole.len() + was).checked_sub(is)?;
            (length >= BOX_HEADER_BYTES).then_some((free, length))
        });
        set_length(&mut file, list, is + BOX_HEADER_BYTES)?;
        match room {
            Some((free, length)) => {
                let mut freed = (length as u32).to_be_bytes().to_vec();
                freed.extend_from_slice(b"free");
                freed.resize(length, 0);
                file.splice(list.content().start..free.whole.end, [held, freed].concat());
            }
            None => {
                self.lengthen(&mut file, list, was, is)?;
                file.splice(list.content(), held);
            }
        }
        let reads_back = Items::of_file(&file)?.values()? == *wanted;
        reads_back.then_some(file)
    }

    /// What the list, which says `now`, holds when it says `wanted`: each item of a changed
    /// name written again or left out, every other item as it was, then the names it did not
    /// say.
    fn list_saying(
        &self,
        now: &[String; NAMES.len()],
        wanted: &[String; NAMES.len()],
    ) -> Option<Vec<u8>> {
        let mut held = Vec::new();
        for kept in &self.items.items {
            match Items::named(kept.kind) {
                Some(name) if wanted[name] != now[name] => {
                    if !wanted[name].is_empty() {
                        held.extend_from_slice(&text_item(&kept.kind, &wanted[name]));
                    }
                }
                _ => held.extend_from_slice(&self.bytes[kept.whole.clone()]),
            }
        }
        for name in 0..NAMES.len() {
            if now[name].is_empty() && !wanted[name].is_empty() {
                held.extend_from_slice(&text_item(ITEMS[name]?, &wanted[name]));
            }
        }
        Some(held)
    }

    /// Writes in `file` what follows from the content of `list` being `is` bytes long where
    /// it was `was`, with no free room to take the difference: the boxes it stands in are
    /// given their new lengths, and sound that follows the index is said to stand that much
    /// further on.
    fn lengthen(&self, file: &mut [u8], list: &Boxed, was: usize, is: usize) -> Option<()> {
        let (bytes, items) = (self.bytes, &self.items);
        for outer in &items.path[..items.path.len() - 1] {
            set_length(file, outer, outer.whole.len() + is - was)?;
        }
        // Sound that follows the index moves with it.
        let moves = items
            .top
            .iter()
            .any(|top| &top.kind == b"mdat" && top.whole.start > items.path[0].whole.start);
        for (places, wide) in self.chunk_tables()?.into_iter().filter(|_| moves) {
            for place in places.step_by(wide) {
                let stood = &bytes[place..place + wide];
                let stands = moved(stood, list.whole.end, was, is)?;
                file[place..place + wide].copy_from_slice(&stands.to_be_bytes()[8 - wide..]);
            }
        }
        Some(())
    }
}

/// An item of an MPEG-4 file's list of the kind `kind` that says `text`.
fn text_item(kind: &[u8; 4], text: &str) -> Vec<u8> {
    let data = [&TEXT_DATA[..], text.as_bytes()].concat();
    let length = |held: usize| ((held + BOX_HEADER_BYTES) as u32).to_be_bytes();
    let mut item = length(data.len() + BOX_HEADER_BYTES).to_vec();
    item.extend_from_slice(kind);
    item.extend_from_slice(&length(data.len()));
    item.extend_from_slice(b"data");
    item.extend_from_slice(&data);
    item
}

/// Writes in `file` that the box `held` is `length` bytes long. `None` when four bytes do not
/// hold it.
fn set_length(file: &mut [u8], held: &Boxed, length: usize) -> Option<()> {
    let length = u32::try_from(length).ok()?;
    file[held.whole.start..held.whole.start + 4].copy_from_slice(&length.to_be_bytes());
    Some(())
}

/// Where a chunk of sound stands once the list that ended at `end` is `is` bytes long where it
/// was `was`, read from the place `stood` that said where it stood. `None` when the place, of
/// four bytes, does not hold it.
fn moved(stood: &[u8], end: usize, was: usize, is: usize) -> Option<u64> {
    let wide = stood.len();
    let stood = stood
        .iter()
        .fold(0u64, |sum, byte| sum << 8 | u64::from(*byte));
    let stands = if stood as usize >= end {
        (stood + is as u64).checked_sub(was as u64)?
    } else {
        stood
    };
    if wide == 4 && stands > u64::from(u32::MAX) {
        return None;
    }
    Some(stands)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SOUND: [u8; 8] = [0xff, 0xfb, 0x90, 0x00, 1, 2, 3, 4];

    #[test]
    fn an_mp3_with_no_tag_is_given_one_before_its_sound() {
        assert_eq!(
            said(&SOUND).as_deref(),
            Some("Title: \nArtist: \nAlbum: \nAlbum Artist: \nComposer: \nGenre: \nYear: \nTrack: \n")
        );
        let named =
            with_said(&SOUND, "Title: Night Bus\nArtist: Zoë\nYear: 2024\n").expect("named");
        assert!(named.ends_with(&SOUND));
        let says = said(&named).expect("said");
        assert!(
            says.starts_with("Title: Night Bus\nArtist: Zoë\nAlbum: \n"),
            "{says}"
        );
        assert!(says.contains("Year: 2024\n"));
        // What it already says is not written again.
        assert_eq!(with_said(&named, &says), Some(named.clone()));
        // A change that fits is written where the tag stands.
        let again = with_said(&named, &says.replace("Night Bus", "夜のバス")).expect("renamed");
        assert_eq!(again.len(), named.len());
        assert!(said(&again).expect("said").starts_with("Title: 夜のバス\n"));
        // Taken back, it says what it said; the frame stays written as the wider text needed.
        let back = with_said(&again, &says).expect("taken back");
        assert_eq!((said(&back), back.len()), (Some(says), named.len()));
    }

    #[test]
    fn other_frames_keep_their_bytes_and_a_tag_left_out_is_refused() {
        let cover = {
            let mut frame = b"APIC".to_vec();
            frame.extend_from_slice(&[0, 0, 0, 5, 0, 0, 9, 8, 7, 6, 5]);
            frame
        };
        let title = text_frame(*b"TIT2", "Old", 3, None);
        let frames = [cover.clone(), title].concat();
        let mut file = b"ID3\x03\0\0".to_vec();
        file.extend_from_slice(&as_synchsafe(frames.len()));
        file.extend_from_slice(&frames);
        file.extend_from_slice(&SOUND);
        // No room: the tag grows, and the cover and the sound are as they were.
        let renamed = with_said(&file, "Title: A much longer title\n").expect("renamed");
        assert_eq!(
            &renamed[HEADER_BYTES..HEADER_BYTES + cover.len()],
            &cover[..]
        );
        assert!(renamed.ends_with(&SOUND));
        assert!(said(&renamed)
            .expect("said")
            .starts_with("Title: A much longer title\n"));
        // A change taken back leaves the bytes the change was made to.
        let again = with_said(&renamed, "Title: Another\n").expect("renamed");
        assert_eq!(
            with_said(&again, "Title: A much longer title\n"),
            Some(renamed.clone())
        );
        // A line that names nothing known, or a name twice, is refused.
        assert_eq!(with_said(&file, "Mood: blue\n"), None);
        assert_eq!(with_said(&file, "Title: a\nTitle: b\n"), None);
        // A space typed at a value's end is kept, so the next word lands after it.
        let spaced = with_said(&file, "Title: Old \n").expect("spaced");
        assert!(said(&spaced).expect("said").starts_with("Title: Old \n"));
        assert_eq!(with_said(&file, "Title:Old\n"), None);
        // An unsynchronised tag and an old one are left alone.
        let mut unsynchronised = file.clone();
        unsynchronised[5] = 0x80;
        assert_eq!(said(&unsynchronised), None);
        let mut old = file.clone();
        old[3] = 2;
        assert_eq!(said(&old), None);
        assert_eq!(said(b"RIFF and so on"), None);
    }

    /// A FLAC file of no sound: its mark, a stream block, comments, padding and four bytes.
    fn flac(comments: &[&str], padding: usize) -> Vec<u8> {
        let mut held = 3u32.to_le_bytes().to_vec();
        held.extend_from_slice(b"enc");
        held.extend_from_slice(&(comments.len() as u32).to_le_bytes());
        for comment in comments {
            held.extend_from_slice(&(comment.len() as u32).to_le_bytes());
            held.extend_from_slice(comment.as_bytes());
        }
        let mut file = FLAC.to_vec();
        file.extend_from_slice(&[0, 0, 0, 2, 9, 9]);
        file.extend_from_slice(&[COMMENT_BLOCK, 0, 0, held.len() as u8]);
        file.extend_from_slice(&held);
        file.extend_from_slice(&[0x80 | PADDING_BLOCK, 0, 0, padding as u8]);
        file.resize(file.len() + padding, 0);
        file.extend_from_slice(&[0xff, 0xf8, 1, 2]);
        file
    }

    #[test]
    fn a_flac_files_comments_change_into_its_padding_and_go_back_exactly() {
        let file = flac(
            &["Title=Old", "REPLAYGAIN_TRACK_GAIN=-6 dB", "artist=Someone"],
            40,
        );
        let says = said(&file).expect("said");
        assert!(
            says.starts_with("Title: Old\nArtist: Someone\nAlbum: \n"),
            "{says}"
        );
        let renamed = with_said(
            &file,
            &says
                .replace("Old", "A longer title")
                .replace("Album: ", "Album: Demos"),
        )
        .expect("renamed");
        // The padding took the difference, and the other comment and the sound stayed.
        assert_eq!(renamed.len(), file.len());
        assert!(renamed.ends_with(&[0xff, 0xf8, 1, 2]));
        let held = String::from_utf8_lossy(&renamed);
        assert!(
            held.contains("Title=A longer title") && held.contains("REPLAYGAIN_TRACK_GAIN=-6 dB")
        );
        assert!(held.contains("artist=Someone") && held.contains("ALBUM=Demos"));
        assert_eq!(with_said(&renamed, &says), Some(file.clone()));
        // With no room the file grows.
        let tight = flac(&["TITLE=Old"], 2);
        let grown = with_said(&tight, "Title: Much longer than two bytes\n").expect("grown");
        assert_eq!(grown.len(), tight.len() + 23);
        // Taken back it says what it said, and the padding keeps the room that was made.
        let back = with_said(&grown, "Title: Old\n").expect("taken back");
        assert_eq!((said(&back), back.len()), (said(&tight), grown.len()));
        // Two artists, each a comment, are not shown as one.
        assert_eq!(said(&flac(&["ARTIST=A", "ARTIST=B"], 0)), None);
    }

    #[test]
    fn a_wav_files_list_is_written_again_and_the_sound_stays() {
        let sound = chunk(b"data", &[1, 2, 3, 4]);
        let list = chunk(
            b"LIST",
            &[
                &b"INFO"[..],
                &chunk(b"INAM", b"Old\0"),
                &chunk(b"ISFT", b"enc\0"),
            ]
            .concat(),
        );
        let wav = |parts: &[&[u8]]| {
            let held = parts.concat();
            let mut file = b"RIFF".to_vec();
            file.extend_from_slice(&((held.len() + 4) as u32).to_le_bytes());
            file.extend_from_slice(b"WAVE");
            file.extend_from_slice(&held);
            file
        };
        let file = wav(&[&list, &sound]);
        let says = said(&file).expect("said");
        assert_eq!(
            says,
            "Title: Old\nArtist: \nAlbum: \nGenre: \nYear: \nTrack: \n"
        );
        let renamed = with_said(
            &file,
            &says
                .replace("Old", "Newer")
                .replace("Artist: ", "Artist: Zoë"),
        )
        .expect("renamed");
        assert!(renamed.ends_with(&sound));
        assert_eq!(
            u32::from_le_bytes(renamed[4..8].try_into().expect("four")) as usize,
            renamed.len() - 8
        );
        let held = String::from_utf8_lossy(&renamed);
        assert!(
            held.contains("ISFT")
                && said(&renamed)
                    .expect("said")
                    .starts_with("Title: Newer\nArtist: Zoë\n")
        );
        // A WAV file has no place for a composer.
        assert_eq!(with_said(&file, "Composer: Someone\n"), None);
        // One with no list is given it after its sound, and loses it again with its last word.
        let bare = wav(&[&sound]);
        let named = with_said(&bare, "Title: Tone\n").expect("named");
        assert!(named.starts_with(&bare[..4]) && named[12..].starts_with(&sound));
        assert_eq!(with_said(&named, "Title: \n"), Some(bare));
    }

    /// An MPEG-4 box.
    fn boxed(kind: &[u8; 4], content: &[u8]) -> Vec<u8> {
        let mut held = ((content.len() + 8) as u32).to_be_bytes().to_vec();
        held.extend_from_slice(kind);
        held.extend_from_slice(content);
        held
    }

    /// An MPEG-4 file whose index stands before its sound, which one table says starts where
    /// it does, with `free` bytes of room after its list.
    fn film(free: usize) -> Vec<u8> {
        let item = boxed(
            b"\xa9nam",
            &boxed(b"data", &[&TEXT_DATA[..], b"Old"].concat()),
        );
        let cover = boxed(b"covr", &boxed(b"data", &[0, 0, 0, 13, 0, 0, 0, 0, 9, 9]));
        let mut inside = vec![0, 0, 0, 0];
        inside.extend_from_slice(&boxed(b"ilst", &[item, cover].concat()));
        if free > 0 {
            inside.extend_from_slice(&boxed(b"free", &vec![0; free - 8]));
        }
        let user = boxed(b"udta", &boxed(b"meta", &inside));
        let table = |at: u32| {
            let places = [&[0, 0, 0, 0, 0, 0, 0, 1][..], &at.to_be_bytes()].concat();
            boxed(
                b"trak",
                &boxed(
                    b"mdia",
                    &boxed(b"minf", &boxed(b"stbl", &boxed(b"stco", &places))),
                ),
            )
        };
        let kind = boxed(b"ftyp", b"M4A ");
        let index_length = boxed(b"moov", &[table(0), user.clone()].concat()).len();
        let sound_at = (kind.len() + index_length + 8) as u32;
        [
            kind,
            boxed(b"moov", &[table(sound_at), user].concat()),
            boxed(b"mdat", &[5, 6, 7, 8]),
        ]
        .concat()
    }

    /// Where the film's one table says its sound starts.
    fn sound_at(file: &[u8]) -> usize {
        let at = file
            .windows(4)
            .position(|kind| kind == b"stco")
            .expect("a table")
            + 12;
        u32::from_be_bytes(file[at..at + 4].try_into().expect("four")) as usize
    }

    #[test]
    fn an_mpeg4_files_list_grows_and_its_sound_is_found_where_it_moved() {
        let file = film(0);
        assert_eq!(&file[sound_at(&file)..], [5, 6, 7, 8]);
        let says = said(&file).expect("said");
        assert!(
            says.starts_with("Title: Old\nArtist: \n") && !says.contains("Track"),
            "{says}"
        );
        let renamed = with_said(&file, "Title: A longer title\nArtist: Zoë\n").expect("renamed");
        assert_eq!(&renamed[sound_at(&renamed)..], [5, 6, 7, 8]);
        assert!(said(&renamed)
            .expect("said")
            .starts_with("Title: A longer title\nArtist: Zoë\n"));
        // The cover is as it was, and taking the change back leaves the file it was made to.
        assert!(renamed.windows(4).any(|kind| kind == b"covr"));
        assert_eq!(with_said(&renamed, &says), Some(file));
        // Room left free takes the difference, and nothing moves.
        let roomy = film(64);
        let renamed = with_said(&roomy, "Title: A longer title\n").expect("renamed");
        assert_eq!(
            (renamed.len(), sound_at(&renamed)),
            (roomy.len(), sound_at(&roomy))
        );
        assert_eq!(with_said(&renamed, "Title: Old\n"), Some(roomy));
    }

    /// An Ogg page of `kind` numbered `number`, holding `packets` whole.
    fn page(kind: u8, number: u32, packets: &[&[u8]]) -> Vec<u8> {
        let mut page = b"OggS\0".to_vec();
        page.push(kind);
        page.extend_from_slice(&[0; 8]);
        page.extend_from_slice(&[7, 7, 7, 7]);
        page.extend_from_slice(&number.to_le_bytes());
        page.extend_from_slice(&[0; 4]);
        page.push(packets.len() as u8);
        page.extend(packets.iter().map(|packet| packet.len() as u8));
        page.extend(packets.iter().flat_map(|packet| packet.iter()));
        checked(page)
    }

    #[test]
    fn an_ogg_files_comments_are_laid_out_again_and_its_sound_keeps_its_bytes() {
        let mut comments = b"OpusTags\x03\0\0\0enc\x01\0\0\0".to_vec();
        comments.extend_from_slice(b"\x09\0\0\0TITLE=Old");
        let sound = [page(0, 2, &[&[1, 2, 3]]), page(4, 3, &[&[4, 5]])].concat();
        let file = [
            page(2, 0, &[b"OpusHead and more"]),
            page(0, 1, &[&comments]),
            sound.clone(),
        ]
        .concat();
        let says = said(&file).expect("said");
        assert!(says.starts_with("Title: Old\nArtist: \n"), "{says}");
        // A short change leaves as many pages, and the sound's as they were.
        let renamed = with_said(&file, "Title: Newer\nArtist: Zoë\n").expect("renamed");
        assert!(renamed.ends_with(&sound));
        assert_eq!(with_said(&renamed, &says), Some(file.clone()));
        // A long one takes a second page: the sound's pages are numbered on, and checked.
        let long = "x".repeat(70_000);
        let grown = with_said(&file, &format!("Title: {long}\n")).expect("grown");
        let read = pages(&grown).expect("pages");
        assert_eq!(read.len(), 5);
        for (number, page) in read.iter().enumerate() {
            let page = &grown[page.whole.clone()];
            assert_eq!(
                page[PAGE_NUMBER_AT..PAGE_NUMBER_AT + 4],
                (number as u32).to_le_bytes()
            );
            assert_eq!(checked(page.to_vec()), page);
        }
        // The second page of comments says it goes on from the first.
        assert_eq!(grown[read[2].whole.start + 5], PAGE_CONTINUES);
        assert!(grown.ends_with(&[4, 5]));
        assert_eq!(with_said(&grown, &says), Some(file));
    }
}
