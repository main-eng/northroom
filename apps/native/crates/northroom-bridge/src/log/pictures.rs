//! The pictures of a conversation, those the person sent and those its agent's tools gave it,
//! each a file in a folder beside the conversation's log. The log names the file (`KEPT`) in
//! place of what the picture is made of. The picture itself is kept, not where it came from: a
//! screenshot is put in a folder the system clears, and an agent writes the next one over the
//! last, so the file it came from is soon gone or another picture. The folder goes with the log.

use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// What a picture's block in the log names its file by: the file's whole path.
pub const KEPT: &str = "kept";
/// The kinds of picture that are kept, each with the ending its file has.
const KINDS: [(&str, &str); 4] = [
    ("image/png", "png"),
    ("image/jpeg", "jpg"),
    ("image/gif", "gif"),
    ("image/webp", "webp"),
];
/// How many letters of a picture's sum name its file: the same picture given again is one file.
const NAMED_BY: usize = 32;

/// The folder the pictures of the conversation whose log is at `log` are in.
pub(super) fn folder_of(log: &Path) -> PathBuf {
    log.with_extension("")
}

/// Has the picture that is `block` be a file beside `log`, which the block names in place of
/// what it is made of. A block that is no picture, or a picture that can't be kept, only loses
/// what it is made of, which is of no use to a reader of the log.
pub(super) fn keep(block: &mut Map<String, Value>, log: &Path) {
    let Some(data) = block.remove("data") else {
        return;
    };
    let kind = block.get("mimeType").and_then(Value::as_str).unwrap_or("");
    let ending = KINDS.iter().find(|(named, _)| *named == kind);
    let bytes = data.as_str().and_then(decoded);
    let (Some((_, ending)), Some(bytes)) = (ending, bytes) else {
        return;
    };
    if let Ok(file) = written(&bytes, ending, log) {
        block.insert(KEPT.to_owned(), file.to_string_lossy().into());
    }
}

/// The file beside `log` that holds the picture made of `bytes`, written if it is not there.
fn written(bytes: &[u8], ending: &str, log: &Path) -> io::Result<PathBuf> {
    // A session that ended took its log with it: a bridge still going keeps nothing after.
    if !log.is_file() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let folder = folder_of(log);
    let sum: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let file = folder.join(format!("{}.{ending}", &sum[..NAMED_BY]));
    if file.is_file() {
        return Ok(file);
    }
    // They are read by the person alone, as the log is.
    let (mut making, mut writing) = (DirBuilder::new(), OpenOptions::new());
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        making.mode(0o700);
        writing.mode(0o600);
    }
    making.recursive(true).create(&folder)?;
    // Under another name until it is whole, so a picture half written is never taken for one.
    let part = folder.join(format!("{sum}.part"));
    let mut whole = writing
        .write(true)
        .create(true)
        .truncate(true)
        .open(&part)?;
    whole.write_all(bytes)?;
    fs::rename(&part, &file)?;
    Ok(file)
}

/// The bytes `text` is the base64 of. `None` for text that is not base64.
fn decoded(text: &str) -> Option<Vec<u8>> {
    let letters = text.trim_end_matches('=').as_bytes();
    let mut bytes = Vec::with_capacity(letters.len() / 4 * 3 + 2);
    for group in letters.chunks(4) {
        let mut bits = 0_u32;
        for letter in group {
            bits = bits << 6 | u32::from(six(*letter)?);
        }
        // Four letters are three bytes, three are two and two are one; one alone is none.
        let whole = match group.len() {
            1 => return None,
            count => count - 1,
        };
        bits <<= 6 * (4 - group.len());
        bytes.extend_from_slice(&bits.to_be_bytes()[1..=whole]);
    }
    Some(bytes)
}

/// The six bits a `letter` of base64 stands for.
fn six(letter: u8) -> Option<u8> {
    match letter {
        b'A'..=b'Z' => Some(letter - b'A'),
        b'a'..=b'z' => Some(letter - b'a' + 26),
        b'0'..=b'9' => Some(letter - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_reads_as_the_bytes_it_was_written_from() {
        for (text, bytes) in [
            ("", &b""[..]),
            ("TQ==", b"M"),
            ("TWE=", b"Ma"),
            ("TWFu", b"Man"),
            ("TWFuTWE", b"ManMa"),
            ("+/+/", &[0xfb, 0xff, 0xbf]),
        ] {
            assert_eq!(decoded(text).as_deref(), Some(bytes), "{text}");
        }
        for wrong in ["T", "TWFuT", "TW-u", "TW Fu", "…"] {
            assert_eq!(decoded(wrong), None, "{wrong}");
        }
    }
}
