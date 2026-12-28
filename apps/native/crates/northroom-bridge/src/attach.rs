//! What the person said as the blocks the protocol gives an agent: their words, and each file
//! they attached, a picture as the picture itself when the agent takes pictures, anything
//! else as a link to the file, which the agent reads with its own tools.

use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::Path;

/// The largest picture given as itself. A larger one is given as a link.
const PICTURE_MOST_BYTES: u64 = 5 * 1024 * 1024;
/// The kinds of picture agents take, by a file's ending.
const PICTURES: [(&str, &str); 5] = [
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("jpeg", "image/jpeg"),
    ("gif", "image/gif"),
    ("webp", "image/webp"),
];

/// The blocks for `text` said with `files` attached, for an agent that takes `pictures` or
/// does not.
pub fn blocks(text: &str, files: &[String], pictures: bool) -> Vec<Value> {
    let mut blocks = Vec::new();
    if !text.trim().is_empty() {
        blocks.push(json!({ "type": "text", "text": text }));
    }
    for file in files {
        let picture = pictures.then(|| picture(Path::new(file))).flatten();
        blocks.push(picture.unwrap_or_else(|| link(file)));
    }
    blocks
}

/// Has the links to pictures among `blocks` be the pictures themselves.
pub fn with_pictures(blocks: &mut Value) {
    for block in blocks.as_array_mut().into_iter().flatten() {
        let address = (block["type"] == "resource_link").then(|| block["uri"].as_str());
        let path = address.flatten().and_then(path_at);
        if let Some(picture) = path.and_then(|path| picture(Path::new(&path))) {
            *block = picture;
        }
    }
}

/// The path the `file://` `address` was made of (`address`).
pub fn path_at(address: &str) -> Option<String> {
    let mut left = address.strip_prefix("file://")?.bytes();
    let mut path = Vec::new();
    while let Some(byte) = left.next() {
        path.push(match byte {
            b'%' => {
                let mut digit = || char::from(left.next()?).to_digit(16);
                u8::try_from(digit()? * 16 + digit()?).ok()?
            }
            _ => byte,
        });
    }
    let path = String::from_utf8(path).ok()?;
    Some(if cfg!(windows) {
        on_windows(&path)
    } else {
        path
    })
}

/// The path on Windows that an address says as `path`: `/C:/a` is `C:\a`, and one that begins
/// with another computer's name is that computer's.
fn on_windows(path: &str) -> String {
    let turned = path.replace('/', r"\");
    match turned.as_bytes() {
        [b'\\', drive, b':', ..] if drive.is_ascii_alphabetic() => turned[1..].to_owned(),
        [b'\\', ..] | [] => turned,
        _ => format!(r"\\{turned}"),
    }
}

/// How an address says the path `path` of Windows (`on_windows`).
fn from_windows(path: &str) -> String {
    let plain = crate::plainly(path);
    let turned = plain.as_deref().unwrap_or(path).replace('\\', "/");
    match turned.strip_prefix("//") {
        Some(share) => share.to_owned(),
        None => format!("/{}", turned.trim_start_matches('/')),
    }
}

/// The picture at `path` as a block. `None` when it is no picture agents take, is too large,
/// or can't be read.
fn picture(path: &Path) -> Option<Value> {
    let ending = path.extension()?.to_str()?.to_ascii_lowercase();
    let (_, kind) = PICTURES.iter().find(|(named, _)| *named == ending)?;
    // Only a plain file: a pipe or a device may have no end, or never answer.
    let about = fs::metadata(path).ok()?;
    if !about.is_file() || about.len() > PICTURE_MOST_BYTES {
        return None;
    }
    let mut read = Vec::new();
    let opened = fs::File::open(path).ok()?;
    opened
        .take(PICTURE_MOST_BYTES)
        .read_to_end(&mut read)
        .ok()?;
    let data = base64(&read);
    Some(json!({ "type": "image", "mimeType": kind, "data": data, "uri": address(path) }))
}

fn link(file: &str) -> Value {
    let path = Path::new(file);
    let name = path.file_name().and_then(|name| name.to_str());
    json!({ "type": "resource_link", "uri": address(path), "name": name.unwrap_or(file) })
}

/// The `file://` address of `path`: each byte that is not plainly part of a path written as
/// `%` and its two hexadecimal digits.
fn address(path: &Path) -> String {
    let path = path.to_string_lossy();
    let said = if cfg!(windows) {
        from_windows(&path)
    } else {
        path.into_owned()
    };
    // A drive's colon is part of its name.
    let plain: &[u8] = if cfg!(windows) { b"/-_.~:" } else { b"/-_.~" };
    let mut address = String::from("file://");
    for byte in said.bytes() {
        if byte.is_ascii_alphanumeric() || plain.contains(&byte) {
            address.push(byte as char);
        } else {
            address.push_str(&format!("%{byte:02X}"));
        }
    }
    address
}

/// `bytes` in base64, padded.
fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for group in bytes.chunks(3) {
        let held = [
            group[0],
            *group.get(1).unwrap_or(&0),
            *group.get(2).unwrap_or(&0),
        ];
        let bits = u32::from(held[0]) << 16 | u32::from(held[1]) << 8 | u32::from(held[2]);
        for place in 0..4 {
            if place <= group.len() {
                let six = (bits >> (18 - 6 * place)) & 63;
                text.push(LETTERS[six as usize] as char);
            } else {
                text.push('=');
            }
        }
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_is_the_standard_one() {
        let pairs = [
            ("", ""),
            ("f", "Zg=="),
            ("fo", "Zm8="),
            ("foo", "Zm9v"),
            ("foob", "Zm9vYg=="),
            ("fooba", "Zm9vYmE="),
            ("foobar", "Zm9vYmFy"),
        ];
        for (plain, coded) in pairs {
            assert_eq!(base64(plain.as_bytes()), coded);
        }
        assert_eq!(base64(&[0xfb, 0xff, 0xfe]), "+//+");
    }

    #[test]
    fn a_picture_goes_as_itself_and_another_file_as_a_link() {
        let folder = tempfile::tempdir().expect("folder");
        let picture = folder.path().join("a shot.PNG");
        fs::write(&picture, b"foo").expect("picture");
        let notes = folder.path().join("notes.md");
        fs::write(&notes, b"hello").expect("notes");
        let files = [
            picture.to_string_lossy().into_owned(),
            notes.to_string_lossy().into_owned(),
        ];

        let given = blocks("Look at these", &files, true);
        assert_eq!(given[0], json!({ "type": "text", "text": "Look at these" }));
        assert_eq!(given[1]["type"], "image");
        assert_eq!(given[1]["mimeType"], "image/png");
        assert_eq!(given[1]["data"], "Zm9v");
        assert!(given[1]["uri"]
            .as_str()
            .expect("uri")
            .ends_with("/a%20shot.PNG"));
        assert_eq!(given[2]["type"], "resource_link");
        assert_eq!(given[2]["name"], "notes.md");

        // A link to a picture becomes the picture, once the agent says it takes them.
        let mut linked = Value::from(blocks("Look at these", &files, false));
        with_pictures(&mut linked);
        assert_eq!(linked, Value::from(given));

        // An agent that takes no pictures is given the picture as a link, and so is one given
        // a picture that is not there to read.
        let given = blocks("", &files[..1], false);
        assert_eq!(given.len(), 1);
        assert_eq!(given[0]["type"], "resource_link");
        assert_eq!(given[0]["name"], "a shot.PNG");
        let gone = [folder
            .path()
            .join("gone.png")
            .to_string_lossy()
            .into_owned()];
        assert_eq!(blocks("", &gone, true)[0]["type"], "resource_link");
    }

    #[test]
    fn a_windows_path_is_said_as_an_address_and_back() {
        for (path, said) in [
            (r"C:\a b\c.png", "/C:/a b/c.png"),
            (r"\\server\share\c.png", "server/share/c.png"),
        ] {
            assert_eq!(from_windows(path), said);
            assert_eq!(on_windows(said), path);
        }
        assert_eq!(on_windows("//server/share"), r"\\server\share");
        assert_eq!(
            from_windows(r"\\?\C:\a b\c.png"),
            "/C:/a b/c.png",
            "a drive's own path"
        );
    }
}
