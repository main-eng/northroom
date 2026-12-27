//! Reads the zip packages and XML documents office files are made of: Excel, PowerPoint, Word
//! and OpenDocument files alike. A package is read from memory; an entry is inflated by
//! miniz_oxide (RFC 1951) only when it is read, rejecting what a browser's decoder rejects.
//! XML is parsed into a tree of elements with namespace prefixes dropped from their names and
//! kept on their attributes; a document type declaration is refused, so no entity a file
//! declares is ever expanded. Office Open XML parts find each other through relationship
//! files (`read_relationships`).
//!
//! White space is trimmed as JavaScript trims it, because `tests/files/workbook_parity.rs` pins what
//! a browser reader made of the same files.

use crate::archive::{CENTRAL_HEADER_SIGNATURE, END_SIGNATURE, LOCAL_HEADER_SIGNATURE};
use miniz_oxide::inflate::core::inflate_flags::{
    TINFL_FLAG_HAS_MORE_INPUT, TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF,
};
use miniz_oxide::inflate::core::{decompress, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;
use std::collections::HashMap;

/// A package or document cannot be read: not a zip, damaged, or missing a part. Views only say
/// the file could not be read; the message is for logs and tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackageError(pub String);

impl std::fmt::Display for PackageError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

pub type Result<T> = std::result::Result<T, PackageError>;

fn fail<T>(message: impl Into<String>) -> Result<T> {
    Err(PackageError(message.into()))
}

/// Maximum inflated size of one part; a larger part is refused, not truncated.
pub const PART_MAX_BYTES: usize = 64 * 1024 * 1024;

// --- Inflate (RFC 1951) ------------------------------------------------------------------

fn too_large<T>() -> Result<T> {
    fail("The zip entry is larger than this reader opens.")
}

/// What reading a package from a stranger may still take. A stream can be made that goes on for
/// long and gives next to nothing, and an index that names one such stream many times, so what
/// is read for nothing is counted as well as what comes out.
#[derive(Clone, Copy, Debug)]
pub struct Allowance {
    /// The bytes that may still come out.
    pub made: usize,
    /// How many more bytes may still be read than come out.
    pub lost: usize,
}

impl Allowance {
    /// Takes what was `read` and what it `made`, or all there is left when that is less.
    fn spend(&mut self, read: usize, made: usize) {
        self.made = self.made.saturating_sub(made);
        self.lost = self.lost.saturating_sub(read.saturating_sub(made));
    }
}

/// Inflates a raw deflate stream, failing when it is damaged, exceeds `max_bytes`, or has data
/// after its last block. The output is not a wrapping window, so a match reaching before the
/// first byte is damage, as in a browser.
pub fn inflate(data: &[u8], max_bytes: usize) -> Result<Vec<u8>> {
    let mut allowed = Allowance {
        made: max_bytes,
        lost: usize::MAX,
    };
    inflate_within(data, &mut allowed)
}

/// `inflate`, given up as soon as it takes more than is `allowed`. What it read and made is taken
/// from that, by a stream that fails too.
pub(crate) fn inflate_within(data: &[u8], allowed: &mut Allowance) -> Result<Vec<u8>> {
    let (mut read, mut written) = (0, 0);
    let made = inflate_counted(data, *allowed, &mut read, &mut written);
    allowed.spend(read, written);
    made
}

/// `inflate_within`, saying what it has `read` and `written` so far.
fn inflate_counted(
    data: &[u8],
    allowed: Allowance,
    read: &mut usize,
    written: &mut usize,
) -> Result<Vec<u8>> {
    /// So much is read before what came of it is looked at.
    const STEP: usize = 64 * 1024;
    // One byte past the limit is enough to detect an oversized part.
    let room = allowed.made.saturating_add(1);
    let mut out = vec![0; data.len().saturating_mul(4).clamp(1, room)];
    let mut decompressor = Box::<DecompressorOxide>::default();
    loop {
        let upto = data.len().min(read.saturating_add(STEP));
        let more = if upto < data.len() {
            TINFL_FLAG_HAS_MORE_INPUT
        } else {
            0
        };
        let (status, consumed, made) = decompress(
            &mut decompressor,
            &data[*read..upto],
            &mut out,
            *written,
            TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF | more,
        );
        *read += consumed;
        *written += made;
        if *written > allowed.made || read.saturating_sub(*written) > allowed.lost {
            return too_large();
        }
        match status {
            TINFLStatus::Done => break,
            TINFLStatus::NeedsMoreInput if more != 0 => {}
            TINFLStatus::HasMoreOutput => {
                let grown = out.len().saturating_mul(2).min(room);
                out.resize(grown, 0);
            }
            _ => return fail("The zip entry is damaged."),
        }
    }
    // The rest of the last byte is padding; any further byte is junk.
    if *read != data.len() {
        return fail("The zip entry is damaged: junk after its data.");
    }
    out.truncate(*written);
    Ok(out)
}

// --- Zip -----------------------------------------------------------------------------------

const END_RECORD_BYTES: usize = 22;
const END_RECORD_MAX_COMMENT_BYTES: usize = 0xffff;
const CENTRAL_HEADER_BYTES: usize = 46;
const LOCAL_HEADER_BYTES: usize = 30;

#[derive(Clone, Copy)]
struct ZipEntry {
    method: u16,
    compressed_size: usize,
    local_header_offset: usize,
}

/// An in-memory zip with its index parsed; entries are inflated on read.
pub struct ZipArchive<'a> {
    bytes: &'a [u8],
    /// Entries by name in first-seen order; a later entry with the same name replaces it.
    entries: Vec<(String, ZipEntry)>,
    /// Where each name is among them.
    places: HashMap<String, usize>,
}

fn u16_at(bytes: &[u8], at: usize) -> usize {
    u16::from_le_bytes([bytes[at], bytes[at + 1]]) as usize
}

fn u32_at(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) as usize
}

/// Decodes like `new TextDecoder().decode`: UTF-8, invalid sequences as U+FFFD, leading BOM
/// dropped.
pub(crate) fn decode_utf8(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    text.strip_prefix('\u{feff}').unwrap_or(&text).to_owned()
}

/// An archive entry as listed: its path, its size unpacked, and when it last changed (year,
/// month, day, hour, minute) as the zip's DOS clock says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub size: usize,
    pub modified: Option<(u16, u8, u8, u8, u8)>,
}

/// A DOS date and time (`date`, `time`) as year, month, day, hour and minute.
fn dos_time(date: usize, time: usize) -> Option<(u16, u8, u8, u8, u8)> {
    let (month, day) = ((date >> 5) & 0x0f, date & 0x1f);
    (month >= 1 && day >= 1).then(|| {
        (
            1980 + (date >> 9) as u16,
            month as u8,
            day as u8,
            (time >> 11) as u8,
            ((time >> 5) & 0x3f) as u8,
        )
    })
}

impl<'a> ZipArchive<'a> {
    /// The end-of-archive record's entry count and central directory offset.
    fn directory(bytes: &[u8]) -> Result<(usize, usize)> {
        let earliest = bytes
            .len()
            .saturating_sub(END_RECORD_BYTES + END_RECORD_MAX_COMMENT_BYTES);
        let end = (bytes.len() >= END_RECORD_BYTES)
            .then(|| {
                (earliest..=bytes.len() - END_RECORD_BYTES)
                    .rev()
                    .find(|&at| u32_at(bytes, at) == END_SIGNATURE as usize)
            })
            .flatten();
        let Some(end) = end else {
            return fail("Not a zip archive: it has no end-of-archive record.");
        };
        let (count, directory) = (u16_at(bytes, end + 10), u32_at(bytes, end + 16));
        if count == 0xffff || directory == 0xffff_ffff {
            return fail("Zip64 archives are not read.");
        }
        Ok((count, directory))
    }
}

/// Lists a zip's entries from its central directory, encrypted ones too.
pub fn list(bytes: &[u8]) -> Result<Vec<Listed>> {
    let (count, mut at) = ZipArchive::directory(bytes)?;
    let mut listed = Vec::with_capacity(count.min(65_535));
    for _ in 0..count {
        if at + CENTRAL_HEADER_BYTES > bytes.len()
            || u32_at(bytes, at) != CENTRAL_HEADER_SIGNATURE as usize
        {
            break;
        }
        let name_length = u16_at(bytes, at + 28);
        let name_start = at + CENTRAL_HEADER_BYTES;
        let name = decode_utf8(
            &bytes[name_start.min(bytes.len())..(name_start + name_length).min(bytes.len())],
        );
        listed.push(Listed {
            name,
            size: u32_at(bytes, at + 24),
            modified: dos_time(u16_at(bytes, at + 14), u16_at(bytes, at + 12)),
        });
        at += CENTRAL_HEADER_BYTES + name_length + u16_at(bytes, at + 30) + u16_at(bytes, at + 32);
    }
    Ok(listed)
}

/// Lists the zip at `path`, reading only its end and its central directory, so an archive of
/// any size lists at once.
pub fn list_file(path: &std::path::Path) -> Result<Vec<Listed>> {
    use std::io::{Read, Seek, SeekFrom};
    let failed =
        |error: std::io::Error| PackageError(format!("The archive could not be read ({error})."));
    let mut file = std::fs::File::open(path).map_err(failed)?;
    let length = file.metadata().map_err(failed)?.len();
    let tail_length = length.min((END_RECORD_BYTES + END_RECORD_MAX_COMMENT_BYTES) as u64);
    file.seek(SeekFrom::Start(length - tail_length))
        .map_err(failed)?;
    let mut tail = vec![0; tail_length as usize];
    file.read_exact(&mut tail).map_err(failed)?;
    let (_, _) = ZipArchive::directory(&tail)?;
    let end = (0..=tail.len() - END_RECORD_BYTES)
        .rev()
        .find(|&at| u32_at(&tail, at) == END_SIGNATURE as usize)
        .unwrap_or(0);
    let (size, offset) = (u32_at(&tail, end + 12), u32_at(&tail, end + 16));
    if offset as u64 + size as u64 > length {
        return fail("The zip index runs past the end of the file.");
    }
    file.seek(SeekFrom::Start(offset as u64)).map_err(failed)?;
    // The directory followed by the end record pointing at it, as a small zip of its own.
    let mut index = vec![0; size];
    file.read_exact(&mut index).map_err(failed)?;
    let mut record = tail[end..end + END_RECORD_BYTES].to_vec();
    record[16..20].copy_from_slice(&0u32.to_le_bytes());
    index.extend(record);
    list(&index)
}

impl<'a> ZipArchive<'a> {
    /// Reads the archive's index.
    pub fn open(bytes: &'a [u8]) -> Result<Self> {
        let (entry_count, directory) = Self::directory(bytes)?;
        let mut entries: Vec<(String, ZipEntry)> = Vec::new();
        let mut places = HashMap::new();
        let mut at = directory;
        for index in 0..entry_count {
            if at + CENTRAL_HEADER_BYTES > bytes.len()
                || u32_at(bytes, at) != CENTRAL_HEADER_SIGNATURE as usize
            {
                return fail(format!("The zip index is damaged at entry {index}."));
            }
            let name_length = u16_at(bytes, at + 28);
            let name_start = at + CENTRAL_HEADER_BYTES;
            let name = decode_utf8(
                &bytes[name_start.min(bytes.len())..(name_start + name_length).min(bytes.len())],
            );
            if u16_at(bytes, at + 8) & 1 != 0 {
                return fail(format!("The zip entry \"{name}\" is encrypted."));
            }
            let entry = ZipEntry {
                method: u16_at(bytes, at + 10) as u16,
                compressed_size: u32_at(bytes, at + 20),
                local_header_offset: u32_at(bytes, at + 42),
            };
            let place = *places.entry(name.clone()).or_insert(entries.len());
            match entries.get_mut(place) {
                Some((_, known)) => *known = entry,
                None => entries.push((name, entry)),
            }
            at += CENTRAL_HEADER_BYTES
                + name_length
                + u16_at(bytes, at + 30)
                + u16_at(bytes, at + 32);
        }
        Ok(ZipArchive {
            bytes,
            entries,
            places,
        })
    }

    pub fn entry_names(&self) -> impl Iterator<Item = &str> {
        self.entries.iter().map(|(name, _)| name.as_str())
    }

    /// An entry's stored bytes and compression method; `None` when there is no such entry.
    pub fn raw_entry(&self, name: &str) -> Result<Option<(u16, &'a [u8])>> {
        let Some(&(_, entry)) = self.places.get(name).map(|place| &self.entries[*place]) else {
            return Ok(None);
        };
        let bytes = self.bytes;
        let header = entry.local_header_offset;
        if header + LOCAL_HEADER_BYTES > bytes.len()
            || u32_at(bytes, header) != LOCAL_HEADER_SIGNATURE as usize
        {
            return fail(format!(
                "The zip entry \"{name}\" does not start where the index says."
            ));
        }
        let start =
            header + LOCAL_HEADER_BYTES + u16_at(bytes, header + 26) + u16_at(bytes, header + 28);
        if start + entry.compressed_size > bytes.len() {
            return fail(format!(
                "The zip entry \"{name}\" runs past the end of the file."
            ));
        }
        Ok(Some((
            entry.method,
            &bytes[start..start + entry.compressed_size],
        )))
    }

    /// An entry's inflated bytes; `None` when there is no such entry. An entry past
    /// `max_bytes` is refused, since declared sizes are never trusted.
    pub fn read_entry(&self, name: &str, max_bytes: usize) -> Result<Option<Vec<u8>>> {
        let mut allowed = Allowance {
            made: max_bytes,
            lost: usize::MAX,
        };
        self.read_entry_within(name, &mut allowed)
    }

    /// `read_entry`, taking what it read and gave from what is `allowed`.
    pub fn read_entry_within(
        &self,
        name: &str,
        allowed: &mut Allowance,
    ) -> Result<Option<Vec<u8>>> {
        let Some((method, data)) = self.raw_entry(name)? else {
            return Ok(None);
        };
        Self::unpacked(name, method, data, allowed).map(Some)
    }

    fn unpacked(name: &str, method: u16, data: &[u8], allowed: &mut Allowance) -> Result<Vec<u8>> {
        match method {
            8 => inflate_within(data, allowed).map_err(|failure| {
                PackageError(
                    failure
                        .0
                        .replace("The zip entry", &format!("The zip entry \"{name}\"")),
                )
            }),
            0 if data.len() > allowed.made => fail(format!(
                "The zip entry \"{name}\" is larger than this reader opens."
            )),
            0 => {
                allowed.spend(data.len(), data.len());
                Ok(data.to_vec())
            }
            other => fail(format!(
                "The zip entry \"{name}\" uses compression method {other}, which is not read."
            )),
        }
    }
}

// --- Replacing one entry ---------------------------------------------------------------------

/// Where the end-of-archive record starts.
fn end_record(bytes: &[u8]) -> Result<usize> {
    let earliest = bytes
        .len()
        .saturating_sub(END_RECORD_BYTES + END_RECORD_MAX_COMMENT_BYTES);
    (bytes.len() >= END_RECORD_BYTES)
        .then(|| {
            (earliest..=bytes.len() - END_RECORD_BYTES)
                .rev()
                .find(|&at| u32_at(bytes, at) == END_SIGNATURE as usize)
        })
        .flatten()
        .ok_or_else(|| PackageError("Not a zip archive: it has no end-of-archive record.".into()))
}

/// A record of a zip's index: where it starts, how long it is, its name and its entry's offset.
type IndexRecord<'a> = (usize, usize, &'a [u8], usize);

/// The `count` records of the index that starts at `directory` and stops before `end`, and
/// where the last of them ends.
fn index_records(
    bytes: &[u8],
    end: usize,
    count: usize,
    directory: usize,
) -> Result<(Vec<IndexRecord<'_>>, usize)> {
    let mut records = Vec::with_capacity(count);
    let mut at = directory;
    for index in 0..count {
        if at + CENTRAL_HEADER_BYTES > end || u32_at(bytes, at) != CENTRAL_HEADER_SIGNATURE as usize
        {
            return fail(format!("The zip index is damaged at entry {index}."));
        }
        let name_length = u16_at(bytes, at + 28);
        let length =
            CENTRAL_HEADER_BYTES + name_length + u16_at(bytes, at + 30) + u16_at(bytes, at + 32);
        if at + length > end {
            return fail(format!("The zip index is damaged at entry {index}."));
        }
        let entry = &bytes[at + CENTRAL_HEADER_BYTES..at + CENTRAL_HEADER_BYTES + name_length];
        records.push((at, length, entry, u32_at(bytes, at + 42)));
        at += length;
    }
    Ok((records, at))
}

/// The one record of `records` named `name`. Refused when there is none, or more than one.
fn record_named<'a>(records: &[IndexRecord<'a>], name: &str) -> Result<IndexRecord<'a>> {
    let mut named = records
        .iter()
        .filter(|(_, _, entry, _)| *entry == name.as_bytes());
    let (Some(&record), None) = (named.next(), named.next()) else {
        return fail(format!(
            "The zip does not hold exactly one entry \"{name}\"."
        ));
    };
    Ok(record)
}

/// `offset` once everything from it on has moved by `moved` bytes.
fn shifted(offset: usize, moved: i64) -> Result<u32> {
    u32::try_from(offset as i64 + moved).map_err(|_| PackageError("The zip is too large.".into()))
}

/// `data` deflated, with its check.
fn deflated(data: &[u8]) -> Result<(Vec<u8>, u32)> {
    use std::io::Write;
    let mut encoder =
        flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
    let written =
        |error: std::io::Error| PackageError(format!("The entry was not packed ({error})."));
    encoder.write_all(data).map_err(written)?;
    let packed = encoder.finish().map_err(written)?;
    let mut crc = flate2::Crc::new();
    crc.update(data);
    Ok((packed, crc.sum()))
}

/// The zip `bytes` with the entry `name` holding `data` instead, deflated. Every other entry's
/// bytes stay as they were, header and data alike; only where they sit is written again (the
/// index's offsets). Refused when the entry is missing, encrypted or listed twice, and for an
/// archive whose entries the index does not place.
pub fn with_entry_replaced(bytes: &[u8], name: &str, data: &[u8]) -> Result<Vec<u8>> {
    let end = end_record(bytes)?;
    let (count, directory) = ZipArchive::directory(bytes)?;
    let (records, at) = index_records(bytes, end, count, directory)?;
    let (record, _, entry_name, offset) = record_named(&records, name)?;
    if u16_at(bytes, record + 8) & 1 != 0 {
        return fail(format!("The zip entry \"{name}\" is encrypted."));
    }
    // The entry runs to the next entry's header, or to the index: that takes in whatever
    // follows its data (a data descriptor).
    let region_end = records
        .iter()
        .map(|(_, _, _, other)| *other)
        .filter(|other| *other > offset)
        .min()
        .unwrap_or(directory);
    if offset + LOCAL_HEADER_BYTES > region_end
        || region_end > directory
        || u32_at(bytes, offset) != LOCAL_HEADER_SIGNATURE as usize
    {
        return fail(format!(
            "The zip entry \"{name}\" does not start where the index says."
        ));
    }
    let (packed, crc) = deflated(data)?;
    let (Ok(packed_size), Ok(size)) = (u32::try_from(packed.len()), u32::try_from(data.len()))
    else {
        return too_large();
    };
    // Sizes are in the header, so no data descriptor follows (flag bit 3).
    let flags = (u16_at(bytes, offset + 6) as u16) & !0x0008;
    let method = 8u16;
    let mut out = Vec::with_capacity(bytes.len() + packed.len());
    out.extend_from_slice(&bytes[..offset + 6]);
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&method.to_le_bytes());
    out.extend_from_slice(&bytes[offset + 10..offset + 14]);
    out.extend_from_slice(&crc.to_le_bytes());
    out.extend_from_slice(&packed_size.to_le_bytes());
    out.extend_from_slice(&size.to_le_bytes());
    out.extend_from_slice(&(entry_name.len() as u16).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(entry_name);
    out.extend_from_slice(&packed);
    let moved = out.len() as i64 - region_end as i64;
    out.extend_from_slice(&bytes[region_end..directory]);
    for (at, length, _, other) in &records {
        let start = out.len();
        out.extend_from_slice(&bytes[*at..at + length]);
        if *at == record {
            out[start + 8..start + 10].copy_from_slice(&flags.to_le_bytes());
            out[start + 10..start + 12].copy_from_slice(&method.to_le_bytes());
            out[start + 16..start + 20].copy_from_slice(&crc.to_le_bytes());
            out[start + 20..start + 24].copy_from_slice(&packed_size.to_le_bytes());
            out[start + 24..start + 28].copy_from_slice(&size.to_le_bytes());
        }
        if *other > offset {
            out[start + 42..start + 46].copy_from_slice(&shifted(*other, moved)?.to_le_bytes());
        }
    }
    // Whatever sits between the index and the end record, then the record pointing at the
    // index where it now is.
    let tail = out.len();
    out.extend_from_slice(&bytes[at..]);
    let record_at = tail + (end - at);
    out[record_at + 16..record_at + 20].copy_from_slice(&shifted(directory, moved)?.to_le_bytes());
    Ok(out)
}

/// The extra field that holds an entry's name again, in UTF-8, with a check of the name it
/// stands for.
const UNICODE_PATH_FIELD: usize = 0x7075;
/// The flag that says an entry's name is UTF-8.
const UTF8_NAMES: usize = 0x0800;

/// Whether the extra fields `extra` of an entry hold its name again.
fn names_again(extra: &[u8]) -> bool {
    let mut at = 0;
    while at + 4 <= extra.len() {
        if u16_at(extra, at) == UNICODE_PATH_FIELD {
            return true;
        }
        at += 4 + u16_at(extra, at + 2);
    }
    false
}

/// Whether `name` can name a file in an archive: a path of plain names, with no folder left
/// by `..`, that every reader reads the same.
fn is_entry_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= usize::from(u16::MAX)
        && !name.contains(['\\', ':'])
        && !name.chars().any(char::is_control)
        && name
            .split('/')
            .all(|part| !part.is_empty() && part != "." && part != "..")
}

/// Whether the archive of `records` is signed: it holds a signature file among its entries.
fn is_signed(records: &[IndexRecord<'_>]) -> bool {
    records.iter().any(|(_, _, entry, _)| {
        let entry = String::from_utf8_lossy(entry).to_ascii_uppercase();
        entry.starts_with("META-INF/")
            && [".SF", ".RSA", ".DSA", ".EC"]
                .iter()
                .any(|ending| entry.ends_with(ending))
    })
}

/// Adds to `out` the index `records` of the zip `bytes`, with the record `named` holding the
/// name `renamed` instead, and every entry that stands after its entry placed where it now is.
fn extend_with_index_renamed(
    out: &mut Vec<u8>,
    bytes: &[u8],
    records: &[IndexRecord<'_>],
    named: IndexRecord<'_>,
    renamed: &str,
) -> Result<()> {
    let (record, length, name, offset) = named;
    let central_extra_at = record + CENTRAL_HEADER_BYTES + name.len();
    let moved = renamed.len() as i64 - name.len() as i64;
    for (at, other_length, _, other) in records {
        let start = out.len();
        if *at == record {
            out.extend_from_slice(&bytes[*at..at + 28]);
            out.extend_from_slice(&(renamed.len() as u16).to_le_bytes());
            out.extend_from_slice(&bytes[at + 30..at + CENTRAL_HEADER_BYTES]);
            out.extend_from_slice(renamed.as_bytes());
            out.extend_from_slice(&bytes[central_extra_at..at + length]);
        } else {
            out.extend_from_slice(&bytes[*at..at + other_length]);
        }
        if *other > offset {
            out[start + 42..start + 46].copy_from_slice(&shifted(*other, moved)?.to_le_bytes());
        }
    }
    Ok(())
}

/// The zip `bytes` with the entry `name` named `renamed` instead. Every entry's data and every
/// other entry's header stay as they were; only where they sit is written again (the index's
/// offsets and length). Refused when the entry is missing or listed twice, when `renamed` is
/// taken or is not a name every reader reads the same (`is_entry_name`; a name past ASCII
/// only in an archive that says its names are UTF-8), when the entry holds its name a second
/// time (`UNICODE_PATH_FIELD`), and for a signed archive, whose signatures name its files.
pub fn with_entry_renamed(bytes: &[u8], name: &str, renamed: &str) -> Result<Vec<u8>> {
    let end = end_record(bytes)?;
    let (count, directory) = ZipArchive::directory(bytes)?;
    let (records, at) = index_records(bytes, end, count, directory)?;
    let (record, length, _, offset) = record_named(&records, name)?;
    let signed = is_signed(&records);
    let taken = records
        .iter()
        .any(|(_, _, entry, _)| *entry == renamed.as_bytes());
    let old = name.len();
    let local_end = offset + LOCAL_HEADER_BYTES + old;
    if local_end > directory
        || u32_at(bytes, offset) != LOCAL_HEADER_SIGNATURE as usize
        || u16_at(bytes, offset + 26) != old
        || &bytes[offset + LOCAL_HEADER_BYTES..local_end] != name.as_bytes()
    {
        return fail(format!(
            "The zip entry \"{name}\" does not start where the index says."
        ));
    }
    let local_extra = bytes
        .get(local_end..local_end + u16_at(bytes, offset + 28))
        .unwrap_or(&[]);
    let central_extra_at = record + CENTRAL_HEADER_BYTES + old;
    let central_extra = &bytes[central_extra_at..central_extra_at + u16_at(bytes, record + 30)];
    let utf8 = u16_at(bytes, record + 8) & u16_at(bytes, offset + 6) & UTF8_NAMES != 0;
    let readable = is_entry_name(renamed)
        && !renamed.ends_with('/')
        && (renamed.is_ascii() || utf8)
        && !names_again(local_extra)
        && !names_again(central_extra);
    if signed || taken || !readable {
        return fail(format!("The zip entry cannot be named \"{renamed}\"."));
    }
    let length_bytes = (renamed.len() as u16).to_le_bytes();
    let moved = renamed.len() as i64 - old as i64;
    let mut out = Vec::with_capacity(bytes.len() + renamed.len() * 2);
    out.extend_from_slice(&bytes[..offset + 26]);
    out.extend_from_slice(&length_bytes);
    out.extend_from_slice(&bytes[offset + 28..offset + LOCAL_HEADER_BYTES]);
    out.extend_from_slice(renamed.as_bytes());
    out.extend_from_slice(&bytes[local_end..directory]);
    let named = (record, length, name.as_bytes(), offset);
    extend_with_index_renamed(&mut out, bytes, &records, named, renamed)?;
    // Whatever sits between the index and the end record, then the record, which says how
    // long the index now is and where.
    let tail = out.len();
    out.extend_from_slice(&bytes[at..]);
    let record_at = tail + (end - at);
    let index_length = shifted(u32_at(bytes, end + 12), moved)?;
    out[record_at + 12..record_at + 16].copy_from_slice(&index_length.to_le_bytes());
    out[record_at + 16..record_at + 20].copy_from_slice(&shifted(directory, moved)?.to_le_bytes());
    Ok(out)
}

// --- White space -----------------------------------------------------------------------------

/// JavaScript's white space and line terminators, as `trim` and `\s` match them.
pub(crate) fn is_js_space(character: char) -> bool {
    matches!(
        character,
        '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

pub(crate) fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

// --- XML -------------------------------------------------------------------------------------

/// An XML element: its name without namespace prefix, its attributes with prefixes (`r:id`),
/// its child elements and its direct text.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct XmlElement {
    pub name: String,
    attributes: Vec<(String, String)>,
    pub children: Vec<XmlElement>,
    pub text: String,
    /// For each child, how much of `text` came before it, in bytes: where the child sits among
    /// the text (`pieces`).
    text_before: Vec<usize>,
    /// The bytes of the source between its tags. Empty for an element closed in its own tag.
    pub(crate) inside: std::ops::Range<usize>,
    /// Each stretch of character data the source holds directly in the element, for a change
    /// to its text to be made in place (`deck::edit`).
    stretches: Vec<Stretch>,
}

/// A stretch of character data: where its text starts in its element's `text` and how long
/// it is there, and its bytes of the source, which may spell some characters as entities.
#[derive(Clone, Debug, PartialEq)]
struct Stretch {
    start: usize,
    length: usize,
    source: std::ops::Range<usize>,
}

impl XmlElement {
    /// Whether `other` is this tree with one thing changed: the stretch of character data at
    /// bytes `at` of this tree's source says `text`.
    pub(crate) fn differs_only_in_text(
        &self,
        other: &Self,
        at: &std::ops::Range<usize>,
        text: &str,
    ) -> bool {
        let same_content = match self.stretches.iter().find(|stretch| stretch.source == *at) {
            None => other.text == self.text && other.text_before == self.text_before,
            Some(stretch) => {
                let end = stretch.start + stretch.length;
                let said = [&self.text[..stretch.start], text, &self.text[end..]].concat();
                // Children after the stretch have that much more or less text before them.
                let moved = self.text_before.iter().map(|before| {
                    if *before >= end {
                        before - stretch.length + text.len()
                    } else {
                        *before
                    }
                });
                other.text == said && other.text_before.iter().copied().eq(moved)
            }
        };
        same_content
            && self.name == other.name
            && self.attributes == other.attributes
            && self.children.len() == other.children.len()
            && self
                .children
                .iter()
                .zip(&other.children)
                .all(|(one, another)| one.differs_only_in_text(another, at, text))
    }

    /// The bytes of the source that are this element's text, when it holds one stretch of
    /// character data and nothing else.
    pub(crate) fn only_text(&self) -> Option<std::ops::Range<usize>> {
        match (self.children.is_empty(), self.stretches.as_slice()) {
            (true, [stretch]) => Some(stretch.source.clone()),
            _ => None,
        }
    }

    /// Whether a stretch of character data at bytes `at` of the source is in this tree.
    pub(crate) fn holds_text_at(&self, at: &std::ops::Range<usize>) -> bool {
        self.stretches.iter().any(|stretch| stretch.source == *at)
            || self.children.iter().any(|child| child.holds_text_at(at))
    }

    /// The element's text and children in document order (`pieces`), each stretch of text
    /// with its bytes of the source when it stands there as one stretch.
    pub(crate) fn placed_pieces(&self) -> Vec<(Piece<'_>, Option<std::ops::Range<usize>>)> {
        let base = self.text.as_ptr() as usize;
        self.pieces()
            .into_iter()
            .map(|piece| {
                let Piece::Text(text) = piece else {
                    return (piece, None);
                };
                // A piece is a slice of this element's text.
                let start = text.as_ptr() as usize - base;
                let source = self
                    .stretches
                    .iter()
                    .find(|stretch| stretch.start == start && stretch.length == text.len())
                    .map(|stretch| stretch.source.clone());
                (piece, source)
            })
            .collect()
    }
}

/// One piece of an element's content, in document order.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Piece<'a> {
    Text(&'a str),
    Child(&'a XmlElement),
}

impl XmlElement {
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, value)| value.as_str())
    }

    pub(crate) fn child(&self, name: &str) -> Option<&XmlElement> {
        self.children.iter().find(|child| child.name == name)
    }

    pub(crate) fn children_named<'a>(
        &'a self,
        name: &'a str,
    ) -> impl Iterator<Item = &'a XmlElement> {
        self.children.iter().filter(move |child| child.name == name)
    }

    /// The element's text and children in document order, for content that mixes the two (an
    /// OpenDocument paragraph). Empty stretches of text are left out.
    pub(crate) fn pieces(&self) -> Vec<Piece<'_>> {
        let mut pieces = Vec::with_capacity(self.children.len() * 2 + 1);
        let mut from = 0;
        for (child, &before) in self.children.iter().zip(&self.text_before) {
            if before > from {
                pieces.push(Piece::Text(&self.text[from..before]));
            }
            pieces.push(Piece::Child(child));
            from = before;
        }
        if from < self.text.len() {
            pieces.push(Piece::Text(&self.text[from..]));
        }
        pieces
    }
}

/// The kind of character reference or entity, by what follows `&`.
#[derive(Clone, Copy)]
enum Reference {
    /// `&#x…;`
    Hexadecimal,
    /// `&#…;`
    Decimal,
    /// `&name;`
    Named,
}

impl Reference {
    /// The reference kind at `body_start` (just past `&`), and where its digits or name
    /// start.
    fn at(bytes: &[u8], body_start: usize) -> (Self, usize) {
        if bytes[body_start..].starts_with(b"#x") {
            (Reference::Hexadecimal, body_start + 2)
        } else if bytes.get(body_start) == Some(&b'#') {
            (Reference::Decimal, body_start + 1)
        } else {
            (Reference::Named, body_start)
        }
    }

    fn allows(self, byte: u8) -> bool {
        match self {
            Reference::Hexadecimal => byte.is_ascii_hexdigit(),
            Reference::Decimal => byte.is_ascii_digit(),
            Reference::Named => byte.is_ascii_alphabetic(),
        }
    }

    /// The code point of a numeric reference, `u64::MAX` on overflow; `None` for a named
    /// entity.
    fn code_point(self, digits: &str) -> Option<u64> {
        match self {
            Reference::Hexadecimal => {
                let significant = digits.trim_start_matches('0');
                let overflow = if significant.is_empty() { 0 } else { u64::MAX };
                Some(u64::from_str_radix(significant, 16).unwrap_or(overflow))
            }
            Reference::Decimal => Some(digits.parse::<u64>().unwrap_or(u64::MAX)),
            Reference::Named => None,
        }
    }
}

/// The text of one of XML's five predefined entities.
fn named_entity(name: &str) -> Option<&'static str> {
    match name {
        "lt" => Some("<"),
        "gt" => Some(">"),
        "amp" => Some("&"),
        "quot" => Some("\""),
        "apos" => Some("'"),
        _ => None,
    }
}

/// Decodes the five predefined entities and numeric references; unknown entities stay as
/// written. A reference past U+10FFFF aborts the read, as `String.fromCodePoint` throws.
pub(crate) fn decode_entities(text: &str) -> Result<String> {
    if !text.contains('&') {
        return Ok(text.to_owned());
    }
    let mut units: Vec<u16> = Vec::with_capacity(text.len());
    let mut at = 0;
    while at < text.len() {
        let next = text[at..]
            .find('&')
            .map_or(text.len(), |offset| at + offset);
        units.extend(text[at..next].encode_utf16());
        if next == text.len() {
            break;
        }
        at = decode_reference(text, next, &mut units)?;
    }
    Ok(String::from_utf16_lossy(&units))
}

/// Decodes the reference at `ampersand` (`&(#x[0-9a-fA-F]+|#[0-9]+|[a-zA-Z]+);`) onto `units`,
/// or a bare `&` when there is none. Returns where scanning resumes.
fn decode_reference(text: &str, ampersand: usize, units: &mut Vec<u16>) -> Result<usize> {
    let bytes = text.as_bytes();
    let (reference, digits_start) = Reference::at(bytes, ampersand + 1);
    let digits_end = (digits_start..bytes.len())
        .find(|&index| !reference.allows(bytes[index]))
        .unwrap_or(bytes.len());
    if digits_end == digits_start || bytes.get(digits_end) != Some(&b';') {
        units.extend("&".encode_utf16());
        return Ok(ampersand + 1);
    }
    let digits = &text[digits_start..digits_end];
    match reference.code_point(digits) {
        Some(code) if code > 0x10ffff => return fail(format!("Invalid code point {digits}")),
        Some(code) if (0xd800..0xe000).contains(&code) => units.push(code as u16),
        Some(code) => {
            let character = char::from_u32(code as u32).expect("a scalar value");
            units.extend_from_slice(character.encode_utf16(&mut [0u16; 2]));
        }
        None => {
            let written = named_entity(digits).unwrap_or(&text[ampersand..=digits_end]);
            units.extend(written.encode_utf16());
        }
    }
    Ok(digits_end + 1)
}

fn remove_prefix(name: &str) -> &str {
    name.split_once(':').map_or(name, |(_, rest)| rest)
}

/// Sets `name`'s value, replacing an earlier one in place.
fn set_by_name<V>(entries: &mut Vec<(String, V)>, name: String, value: V) {
    match entries.iter_mut().find(|(known, _)| *known == name) {
        Some(known) => known.1 = value,
        None => entries.push((name, value)),
    }
}

/// An attribute at the start of a tag's text: name, raw quoted value, and byte length through
/// the closing quote.
struct RawAttribute<'a> {
    name: &'a str,
    value: &'a str,
    length: usize,
}

/// How long the attribute name at the start of `text` is.
fn name_length(text: &str) -> usize {
    text.find(|character| is_js_space(character) || character == '=' || character == '/')
        .unwrap_or(text.len())
}

/// `([^\s=/]+)\s*=\s*(?:"([^"]*)"|'([^']*)')` matched at the start of `text`.
fn match_attribute(text: &str) -> Option<RawAttribute<'_>> {
    let name_length = name_length(text);
    if name_length == 0 {
        return None;
    }
    let after_name = text[name_length..].trim_start_matches(is_js_space);
    let after_equals = after_name.strip_prefix('=')?;
    let value_start = after_equals.trim_start_matches(is_js_space);
    let quote = value_start
        .chars()
        .next()
        .filter(|&quote| quote == '"' || quote == '\'')?;
    let close = value_start[1..].find(quote)?;
    Some(RawAttribute {
        name: &text[..name_length],
        value: &value_start[1..1 + close],
        length: text.len() - value_start.len() + 1 + close + 1,
    })
}

/// Every match of `([^\s=/]+)\s*=\s*(?:"([^"]*)"|'([^']*)')` in order; a repeated name replaces
/// the earlier value. A name with no value is passed over whole: what follows it is the same
/// from any of its letters.
fn read_attributes(source: &str) -> Result<Vec<(String, String)>> {
    let mut attributes: Vec<(String, String)> = Vec::new();
    let mut at = 0;
    while at < source.len() {
        let rest = &source[at..];
        let Some(attribute) = match_attribute(rest) else {
            at += name_length(rest).max(rest.chars().next().map_or(1, char::len_utf8));
            continue;
        };
        if attributes.len() >= ATTRIBUTES_MAX {
            return fail("An element has too many attributes.");
        }
        let value = decode_entities(attribute.value)?;
        set_by_name(&mut attributes, attribute.name.to_owned(), value);
        at += attribute.length;
    }
    Ok(attributes)
}

/// The next `terminator` from `from`, or an error for an unclosed `what`.
fn find_closing(source: &str, terminator: &str, from: usize, what: &str) -> Result<usize> {
    source[from..]
        .find(terminator)
        .map(|found| from + found)
        .ok_or_else(|| PackageError(format!("Unclosed {what} at offset {from}.")))
}

/// The `>` ending the tag at `tag_start`, skipping any inside quoted attribute values.
fn find_tag_end(bytes: &[u8], tag_start: usize) -> Result<usize> {
    let mut quote = None;
    for (index, &byte) in bytes.iter().enumerate().skip(tag_start) {
        match quote {
            Some(open_quote) if byte == open_quote => quote = None,
            Some(_) => {}
            None if byte == b'"' || byte == b'\'' => quote = Some(byte),
            None if byte == b'>' => return Ok(index),
            None => {}
        }
    }
    fail(format!("Unclosed tag at offset {tag_start}."))
}

/// The elements within one another, past which a part is refused: every reader goes down them
/// in calls of its own. It is what libxml2, which most programs read XML with, takes.
const NESTED_MAX: usize = 256;
/// The attributes of one element, past which a part is refused.
const ATTRIBUTES_MAX: usize = 1_000;

/// Parser state: the open elements, innermost last, and the root once closed.
struct XmlParser<'a> {
    source: &'a str,
    open: Vec<XmlElement>,
    root: Option<XmlElement>,
}

impl XmlParser<'_> {
    /// Appends a finished element to its parent, or makes it the root.
    fn place(&mut self, element: XmlElement) {
        match self.open.last_mut() {
            Some(holder) => {
                holder.text_before.push(holder.text.len());
                holder.children.push(element);
            }
            None => self.root = Some(element),
        }
    }

    /// Decodes text between tags into the open element; text outside any element is dropped.
    fn add_text(&mut self, text: &str, at: usize) -> Result<()> {
        if let Some(parent) = self.open.last_mut() {
            let decoded = decode_entities(text)?;
            parent.stretches.push(Stretch {
                start: parent.text.len(),
                length: decoded.len(),
                source: at..at + text.len(),
            });
            parent.text.push_str(&decoded);
        }
        Ok(())
    }

    /// Reads the markup at `tag_start` and returns where the following text starts.
    fn read_markup(&mut self, tag_start: usize) -> Result<usize> {
        let source = self.source;
        let rest = &source[tag_start..];
        if rest.starts_with("<!--") {
            return Ok(find_closing(source, "-->", tag_start, "comment")? + 3);
        }
        if rest.starts_with("<![CDATA[") {
            let end = find_closing(source, "]]>", tag_start, "CDATA section")?;
            if let Some(parent) = self.open.last_mut() {
                parent.text.push_str(&source[tag_start + 9..end]);
            }
            return Ok(end + 3);
        }
        if rest.starts_with("<?") {
            return Ok(find_closing(source, "?>", tag_start, "processing instruction")? + 2);
        }
        if rest.starts_with("<!") {
            return fail(format!(
                "A document type declaration at offset {tag_start} is not read."
            ));
        }
        let tag_end = find_tag_end(source.as_bytes(), tag_start)?;
        if source.as_bytes().get(tag_start + 1) == Some(&b'/') {
            self.close_element(tag_start, tag_end)?;
        } else {
            self.open_element(tag_start, tag_end)?;
        }
        Ok(tag_end + 1)
    }

    /// `</name>`: closes the innermost open element, which must have that name.
    fn close_element(&mut self, tag_start: usize, tag_end: usize) -> Result<()> {
        let name = remove_prefix(js_trim(&self.source[(tag_start + 2).min(tag_end)..tag_end]));
        let closed = self.open.pop();
        let Some(mut closed) = closed.filter(|closed| closed.name == name) else {
            return fail(format!("Unexpected </{name}> at offset {tag_start}."));
        };
        closed.inside.end = tag_start;
        self.place(closed);
        Ok(())
    }

    /// `<name …>` opens an element; `<name …/>` is one already closed.
    fn open_element(&mut self, tag_start: usize, tag_end: usize) -> Result<()> {
        let bytes = self.source.as_bytes();
        let self_closing = bytes[tag_end - 1] == b'/' && tag_end - 1 > tag_start;
        let body_end = if self_closing { tag_end - 1 } else { tag_end };
        let body = &self.source[tag_start + 1..body_end];
        let name_end = body.find(is_js_space);
        let element = XmlElement {
            name: remove_prefix(name_end.map_or(body, |end| &body[..end])).to_owned(),
            attributes: match name_end {
                Some(end) => read_attributes(&body[end..])?,
                None => Vec::new(),
            },
            children: Vec::new(),
            text: String::new(),
            text_before: Vec::new(),
            inside: tag_end + 1..tag_end + 1,
            stretches: Vec::new(),
        };
        if self_closing {
            self.place(element);
        } else if self.open.len() >= NESTED_MAX {
            return fail(format!(
                "Elements are nested too deep at offset {tag_start}."
            ));
        } else {
            self.open.push(element);
        }
        Ok(())
    }
}

/// Parses a whole XML document and returns its root element. A DOCTYPE is refused, so no
/// entity a file declares is ever expanded.
pub fn parse_xml(source: &str) -> Result<XmlElement> {
    let mut parser = XmlParser {
        source,
        open: Vec::new(),
        root: None,
    };
    let mut offset = 0;
    while offset < source.len() {
        let Some(tag_start) = source[offset..].find('<').map(|found| offset + found) else {
            if let Some(parent) = parser.open.last() {
                return fail(format!("Unclosed element <{}>.", parent.name));
            }
            break;
        };
        if tag_start > offset {
            parser.add_text(&source[offset..tag_start], offset)?;
        }
        offset = parser.read_markup(tag_start)?;
    }
    parser
        .root
        .ok_or_else(|| PackageError("The document has no root element.".into()))
}

// --- Parts and relationships ---------------------------------------------------------------

pub(crate) fn read_part(archive: &ZipArchive, path: &str) -> Result<Option<XmlElement>> {
    match archive.read_entry(path, PART_MAX_BYTES)? {
        Some(bytes) => parse_xml(&decode_utf8(&bytes)).map(Some),
        None => Ok(None),
    }
}

pub(crate) fn require_part(archive: &ZipArchive, path: &str) -> Result<XmlElement> {
    read_part(archive, path)?
        .ok_or_else(|| PackageError(format!("The package has no \"{path}\" part.")))
}

fn directory_of(path: &str) -> &str {
    path.rfind('/').map_or("", |slash| &path[..slash])
}

/// A relationship target as a path from the package root, with `.` and `..` resolved.
fn resolve_part_path(base: &str, target: &str) -> String {
    let joined = if target.starts_with('/') {
        target.to_owned()
    } else {
        format!("{base}/{target}")
    };
    let mut segments: Vec<&str> = Vec::new();
    for segment in joined.split('/') {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            _ => segments.push(segment),
        }
    }
    segments.join("/")
}

/// The relationships part path for `part` in `directory` (the package's own when `part` is
/// empty).
fn relationships_path(part: &str, directory: &str) -> String {
    if part.is_empty() {
        "_rels/.rels".to_owned()
    } else if directory.is_empty() {
        format!("_rels/{part}.rels")
    } else {
        format!("{directory}/_rels/{}.rels", &part[directory.len() + 1..])
    }
}

/// A `<Relationship>`'s id, type and target path; `None` when any is missing or the target is
/// outside the package.
fn read_relationship(
    relationship: &XmlElement,
    directory: &str,
) -> Option<(String, String, String)> {
    let (Some(id), Some(kind), Some(target)) = (
        relationship.attribute("Id"),
        relationship.attribute("Type"),
        relationship.attribute("Target"),
    ) else {
        return None;
    };
    if relationship.attribute("TargetMode") == Some("External") {
        return None;
    }
    Some((
        id.to_owned(),
        kind.to_owned(),
        resolve_part_path(directory, target),
    ))
}

/// The relationships of `part` (the package's own when empty) as id, type and target path, in
/// first-seen order.
pub(crate) fn read_relationships(
    archive: &ZipArchive,
    part: &str,
) -> Result<Vec<(String, String, String)>> {
    let directory = directory_of(part);
    let mut relationships: Vec<(String, String, String)> = Vec::new();
    let Some(root) = read_part(archive, &relationships_path(part, directory))? else {
        return Ok(relationships);
    };
    for relationship in root.children_named("Relationship") {
        let Some(entry) = read_relationship(relationship, directory) else {
            continue;
        };
        match relationships
            .iter_mut()
            .find(|(known, _, _)| *known == entry.0)
        {
            Some(known) => *known = entry,
            None => relationships.push(entry),
        }
    }
    Ok(relationships)
}

pub(crate) fn find_relationship<'a>(
    relationships: &'a [(String, String, String)],
    suffix: &str,
) -> Option<&'a str> {
    relationships
        .iter()
        .find(|(_, kind, _)| kind.ends_with(suffix))
        .map(|(_, _, path)| path.as_str())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The decoder rejects a truncated stream, trailing junk, the reserved block type, a stored
    /// block whose length and complement disagree, a distance before the start, and an
    /// oversized part.
    #[test]
    fn refuses_what_the_browser_refuses() {
        // "abc" as one fixed block, and as one stored block.
        let fixed = [0x4b, 0x4c, 0x4a, 0x06, 0x00];
        assert_eq!(inflate(&fixed, 100).unwrap(), b"abc");
        assert!(inflate(&fixed[..3], 100).is_err());
        assert!(inflate(&[&fixed[..], &[0]].concat(), 100).is_err());
        assert!(inflate(&fixed, 2).is_err());
        let stored = [0x01, 0x03, 0x00, 0xfc, 0xff, b'a', b'b', b'c'];
        assert_eq!(inflate(&stored, 3).unwrap(), b"abc");
        assert!(inflate(&[0x01, 0x03, 0x00, 0xfc, 0xfe, b'a', b'b', b'c'], 100).is_err());
        assert!(inflate(&stored[..7], 100).is_err());
        assert!(inflate(&[0x07], 100).is_err());
        // A fixed block opening with a length-3 match at distance 1, before any output.
        assert!(inflate(&[0x03, 0x02, 0x00], 100).is_err());
        assert!(inflate(&[], 100).is_err());
    }

    /// A zip of stored entries, each with a data descriptor after its data when `described`.
    pub(crate) fn zip_of(entries: &[(&str, &[u8])], described: bool) -> Vec<u8> {
        let (mut out, mut index) = (Vec::new(), Vec::new());
        for (name, data) in entries {
            let offset = out.len() as u32;
            let mut crc = flate2::Crc::new();
            crc.update(data);
            let size = data.len() as u32;
            let flags: u16 = if described { 8 } else { 0 };
            let sizes = |crc: u32, size: u32| {
                [crc.to_le_bytes(), size.to_le_bytes(), size.to_le_bytes()].concat()
            };
            out.extend(LOCAL_HEADER_SIGNATURE.to_le_bytes());
            out.extend([20, 0]);
            out.extend(flags.to_le_bytes());
            out.extend([0; 6]);
            out.extend(if described {
                sizes(0, 0)
            } else {
                sizes(crc.sum(), size)
            });
            out.extend((name.len() as u16).to_le_bytes());
            out.extend([0, 0]);
            out.extend(name.as_bytes());
            out.extend(*data);
            if described {
                out.extend(sizes(crc.sum(), size));
            }
            index.extend(CENTRAL_HEADER_SIGNATURE.to_le_bytes());
            index.extend([20, 0, 20, 0]);
            index.extend(flags.to_le_bytes());
            index.extend([0; 6]);
            index.extend(sizes(crc.sum(), size));
            index.extend((name.len() as u16).to_le_bytes());
            index.extend([0; 12]);
            index.extend(offset.to_le_bytes());
            index.extend(name.as_bytes());
        }
        let directory = out.len() as u32;
        let count = entries.len() as u16;
        out.extend(&index);
        out.extend(END_SIGNATURE.to_le_bytes());
        out.extend([0; 4]);
        out.extend(count.to_le_bytes());
        out.extend(count.to_le_bytes());
        out.extend((index.len() as u32).to_le_bytes());
        out.extend(directory.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    /// Replaces the entry `name` of `zip`, which holds `entries`: every other entry is as it
    /// was, and replacing it back gives a zip that reads as the first did.
    fn replaces_and_goes_back(zip: &[u8], entries: &[(&str, &[u8])], name: &str) {
        let changed = with_entry_replaced(zip, name, b"something much longer than before").unwrap();
        let (before, after) = (
            ZipArchive::open(zip).unwrap(),
            ZipArchive::open(&changed).unwrap(),
        );
        assert!(before.entry_names().eq(after.entry_names()));
        for &(other, data) in entries {
            let read = after.read_entry(other, 1000).unwrap().unwrap();
            if other == name {
                assert_eq!(read, b"something much longer than before");
            } else {
                assert_eq!(read, data);
                assert_eq!(
                    before.raw_entry(other).unwrap(),
                    after.raw_entry(other).unwrap()
                );
            }
        }
        // Replacing it back gives a zip that reads as the first did.
        let back = with_entry_replaced(
            &changed,
            name,
            entries.iter().find(|(known, _)| *known == name).unwrap().1,
        )
        .unwrap();
        let back = ZipArchive::open(&back).unwrap();
        for &(other, data) in entries {
            assert_eq!(back.read_entry(other, 1000).unwrap().unwrap(), data);
        }
    }

    #[test]
    fn replacing_an_entry_leaves_every_other_entry_as_it_was() {
        let entries: [(&str, &[u8]); 3] = [
            ("a.xml", b"first"),
            ("b.xml", b"second"),
            ("c.xml", b"third"),
        ];
        for described in [false, true] {
            let zip = zip_of(&entries, described);
            for (name, _) in entries {
                replaces_and_goes_back(&zip, &entries, name);
            }
        }
        let zip = zip_of(&entries, false);
        assert!(with_entry_replaced(&zip, "missing.xml", b"x").is_err());
        let twice = zip_of(&[("a.xml", b"one"), ("a.xml", b"two")], false);
        assert!(with_entry_replaced(&twice, "a.xml", b"x").is_err());
        assert!(with_entry_renamed(&twice, "a.xml", "b.xml").is_err());
    }

    /// Renames the entry `name` of `zip`, which holds `entries`: every entry keeps its data,
    /// and renaming it back gives the bytes of the first.
    fn renames_and_goes_back(zip: &[u8], entries: &[(&str, &[u8])], name: &str, renamed: &str) {
        let changed = with_entry_renamed(zip, name, renamed).expect("renamed");
        let archive = ZipArchive::open(&changed).expect("a zip");
        for &(other, data) in entries {
            let now = if other == name { renamed } else { other };
            assert_eq!(archive.read_entry(now, 64).unwrap().as_deref(), Some(data));
        }
        assert_eq!(archive.read_entry(name, 64).unwrap(), None);
        assert_eq!(with_entry_renamed(&changed, renamed, name).unwrap(), zip);
    }

    #[test]
    fn renaming_an_entry_keeps_every_entrys_data_and_goes_back_exactly() {
        let entries: [(&str, &[u8]); 3] = [
            ("first.txt", b"one"),
            ("notes/second.txt", b"two two"),
            ("third.txt", b"three"),
        ];
        for described in [false, true] {
            let zip = zip_of(&entries, described);
            for (name, renamed) in [
                ("first.txt", "a-much-longer-name.txt"),
                ("notes/second.txt", "s.txt"),
                ("third.txt", "notes/third.txt"),
            ] {
                renames_and_goes_back(&zip, &entries, name, renamed);
            }
            // A name that is taken, leaves the archive, is a folder, or is not ASCII in an
            // archive that does not say its names are UTF-8.
            for refused in [
                "third.txt",
                "../out.txt",
                "/root.txt",
                "folder/",
                "",
                "a\\b",
                "né.txt",
            ] {
                assert!(
                    with_entry_renamed(&zip, "first.txt", refused).is_err(),
                    "{refused}"
                );
            }
        }
        let signed = zip_of(&[("a.txt", b"a"), ("META-INF/CERT.SF", b"s")], false);
        assert!(with_entry_renamed(&signed, "a.txt", "b.txt").is_err());
        assert!(with_entry_replaced(b"not a zip", "a.xml", b"x").is_err());
    }

    #[test]
    fn parses_xml_with_entities_and_cdata_and_refuses_a_doctype() {
        let root = parse_xml("<?xml?><a:root x:y='1' z=\"&lt;&#65;&#x42;&zz;\"><b>t&amp;<!-- c --><![CDATA[<d>]]></b><e/></a:root>").unwrap();
        assert_eq!(root.name, "root");
        assert_eq!(root.attribute("x:y"), Some("1"));
        assert_eq!(root.attribute("z"), Some("<AB&zz;"));
        assert_eq!(root.children[0].text, "t&<d>");
        assert_eq!(root.children[1].name, "e");
        assert!(parse_xml("<a><b></a>").is_err());
        assert!(parse_xml("<a>").is_err());
        assert!(parse_xml("<!DOCTYPE a><a/>").is_err());
        assert!(parse_xml("just text").is_err());
    }
}
