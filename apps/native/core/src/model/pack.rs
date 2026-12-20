//! A glTF model and every file it names gathered into one binary glTF (`.glb`) in memory, so
//! the renderer reads one kind of file (`gltf`). A text model (`.gltf`) names its buffers and
//! pictures as files beside it, or carries them in `data:` addresses; a `.glb` may name some too.
//!
//! A model is a file from anyone, so what it names is read only from the model's own folder or
//! one inside it: an absolute path, a `..`, a link that leads out, another scheme (`http:`,
//! `file:`) and anything that is not a plain file are refused, and nothing is read past
//! `PACKED_MAX_BYTES` in all.

use std::io::Read;
use std::path::{Path, PathBuf};

/// The most bytes a model and the files it names may hold together.
pub const PACKED_MAX_BYTES: u64 = 1 << 30;
/// Each buffer starts on this many bytes in the packed chunk, enough for any accessor.
const BUFFER_ALIGN: usize = 16;

/// Why a model's files were not gathered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The file could not be read, with why.
    Unreadable(String),
    /// Not glTF: its JSON or chunks did not read.
    NotGltf,
    /// It names a file outside its folder.
    Outside(String),
    /// It names something by another scheme, such as `http:`.
    Elsewhere(String),
    /// It names something that is not a plain file, or is not there.
    Missing(String),
    /// A buffer has no data.
    Empty(usize),
    /// It holds more than `PACKED_MAX_BYTES`.
    TooLarge,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreadable(why) => write!(formatter, "the file could not be read: {why}"),
            Self::NotGltf => formatter.write_str("not a glTF model"),
            Self::Outside(uri) => write!(formatter, "it names {uri}, outside its folder"),
            Self::Elsewhere(uri) => {
                write!(formatter, "it names {uri}, which is not a file beside it")
            }
            Self::Missing(uri) => write!(formatter, "it names {uri}, which is not a file there"),
            Self::Empty(buffer) => write!(formatter, "its buffer {buffer} has no data"),
            Self::TooLarge => formatter.write_str("it is larger than a model is read"),
        }
    }
}

/// The plain file at `path`, if it holds at most `limit` bytes. Anything else (a folder, a
/// pipe, a device) is refused before it is opened.
pub fn plain_file(path: &Path, limit: u64) -> Result<u64, Refused> {
    let metadata =
        std::fs::metadata(path).map_err(|error| Refused::Unreadable(error.to_string()))?;
    if !metadata.is_file() {
        return Err(Refused::Missing(path.to_string_lossy().into_owned()));
    }
    if metadata.len() > limit {
        return Err(Refused::TooLarge);
    }
    Ok(metadata.len())
}

/// The bytes of the plain file at `path`, at most `limit` of them.
fn read_limited(path: &Path, limit: u64) -> Result<Vec<u8>, Refused> {
    plain_file(path, limit)?;
    let file = std::fs::File::open(path).map_err(|error| Refused::Unreadable(error.to_string()))?;
    let mut bytes = Vec::new();
    file.take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| Refused::Unreadable(error.to_string()))?;
    if bytes.len() as u64 > limit {
        return Err(Refused::TooLarge);
    }
    Ok(bytes)
}

/// The model at `path` (`.gltf` or `.glb`) as one `.glb` holding every file it names. A
/// `.glb` that names none is returned as it is.
pub fn glb(path: &Path) -> Result<Vec<u8>, Refused> {
    let bytes = read_limited(path, PACKED_MAX_BYTES)?;
    let folder = path.parent().unwrap_or(Path::new("."));
    let (json, binary) = split(&bytes)?;
    let mut document: serde_json::Value =
        serde_json::from_slice(json).map_err(|_| Refused::NotGltf)?;
    if !names_files(&document) && bytes.starts_with(b"glTF") {
        return Ok(bytes);
    }
    let budget = PACKED_MAX_BYTES - bytes.len() as u64;
    let gathered = Gathering::new(folder, budget).gather(&mut document, binary)?;
    write(&document, &gathered)
}

/// The JSON of `bytes` and its binary chunk: a `.glb`'s two chunks, or a `.gltf`'s text alone.
fn split(bytes: &[u8]) -> Result<(&[u8], Option<&[u8]>), Refused> {
    if !bytes.starts_with(b"glTF") {
        return Ok((bytes, None));
    }
    let word = |at: usize| -> Option<usize> {
        Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
    };
    let json_end = word(12)
        .and_then(|length| length.checked_add(20))
        .filter(|end| *end <= bytes.len() && bytes.get(16..20) == Some(b"JSON"))
        .ok_or(Refused::NotGltf)?;
    let binary = match (word(json_end), bytes.get(json_end + 4..json_end + 8)) {
        (Some(length), Some(b"BIN\0")) => bytes.get(json_end + 8..json_end + 8 + length),
        _ => None,
    };
    Ok((&bytes[20..json_end], binary))
}

/// Whether the document names anything by an address (`uri`): a file, or `data:`.
fn names_files(document: &serde_json::Value) -> bool {
    ["buffers", "images"].iter().any(|list| {
        document[*list]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item.get("uri").is_some()))
    })
}

/// The files beside the model at `path` it names, found where they are; empty when it names
/// none or cannot be read. A still is drawn again when one of them changes. Only the first
/// `COMPANIONS_LOOKED_AT_BYTES` are read, since this is asked as views are drawn: a larger
/// `.gltf` carries its data in itself, and a `.glb`'s JSON comes first.
pub fn companions(path: &Path) -> Vec<PathBuf> {
    let Some(json) = leading_json(path) else {
        return Vec::new();
    };
    let Ok(document) = serde_json::from_slice::<serde_json::Value>(&json) else {
        return Vec::new();
    };
    let folder = path.parent().unwrap_or(Path::new("."));
    ["buffers", "images"]
        .iter()
        .filter_map(|list| document[*list].as_array())
        .flatten()
        .filter_map(|item| item.get("uri")?.as_str())
        .filter(|uri| !uri.starts_with("data:"))
        .filter_map(|uri| file_named(folder, uri).ok())
        .collect()
}

/// The most of a model read to find the files it names.
const COMPANIONS_LOOKED_AT_BYTES: u64 = 4 << 20;

/// The JSON at the start of the model at `path`: all of a `.gltf`, or a `.glb`'s first chunk,
/// when it is no longer than `COMPANIONS_LOOKED_AT_BYTES`.
fn leading_json(path: &Path) -> Option<Vec<u8>> {
    plain_file(path, PACKED_MAX_BYTES).ok()?;
    let mut file = std::fs::File::open(path).ok()?;
    let mut head = [0u8; 20];
    let read = file.read(&mut head).ok()?;
    if read == 20 && head.starts_with(b"glTF") && &head[16..20] == b"JSON" {
        let length = u64::from(u32::from_le_bytes(head[12..16].try_into().ok()?));
        if length > COMPANIONS_LOOKED_AT_BYTES {
            return None;
        }
        let mut json = Vec::new();
        file.take(length).read_to_end(&mut json).ok()?;
        return Some(json);
    }
    let mut text = head[..read].to_vec();
    file.take(COMPANIONS_LOOKED_AT_BYTES + 1)
        .read_to_end(&mut text)
        .ok()?;
    (text.len() as u64 <= COMPANIONS_LOOKED_AT_BYTES).then_some(text)
}

/// Whether `uri` starts with a scheme (`http:`, `file:`, `C:`), as RFC 3986 writes one.
fn has_scheme(uri: &str) -> bool {
    let Some((scheme, _)) = uri.split_once(':') else {
        return false;
    };
    let mut letters = scheme.chars();
    letters
        .next()
        .is_some_and(|first| first.is_ascii_alphabetic())
        && letters.all(|letter| letter.is_ascii_alphanumeric() || "+-.".contains(letter))
}

/// `text` with each `%XX` turned back into its byte; `None` when that is not UTF-8.
fn percent_decoded(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = bytes
            .get(at + 1..at + 3)
            .and_then(|pair| std::str::from_utf8(pair).ok())
            .and_then(|pair| u8::from_str_radix(pair, 16).ok());
        match (bytes[at], hex) {
            (b'%', Some(byte)) => {
                out.push(byte);
                at += 3;
            }
            (byte, _) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8(out).ok()
}

/// The plain file `uri` names in `folder` or a folder inside it.
fn file_named(folder: &Path, uri: &str) -> Result<PathBuf, Refused> {
    let refuse = |make: fn(String) -> Refused| Err(make(uri.to_owned()));
    if has_scheme(uri) {
        return refuse(Refused::Elsewhere);
    }
    let Some(decoded) = percent_decoded(uri.split(['?', '#']).next().unwrap_or(uri)) else {
        return refuse(Refused::Missing);
    };
    if decoded.starts_with(['/', '\\']) {
        return refuse(Refused::Outside);
    }
    let mut path = folder.to_path_buf();
    for part in decoded.split('/') {
        match part {
            "" | "." => {}
            ".." => return refuse(Refused::Outside),
            // A Windows separator or drive could lead out of the folder there.
            named if named.contains(['\\', ':']) => return refuse(Refused::Outside),
            named => path.push(named),
        }
    }
    let (Ok(found), Ok(home)) = (path.canonicalize(), folder.canonicalize()) else {
        return refuse(Refused::Missing);
    };
    // A link inside the folder that leads out of it.
    if !found.starts_with(&home) {
        return refuse(Refused::Outside);
    }
    if !std::fs::metadata(&found).is_ok_and(|metadata| metadata.is_file()) {
        return refuse(Refused::Missing);
    }
    Ok(found)
}

/// The bytes a `data:` address carries; `None` when it is not one this reads.
fn data_bytes(uri: &str) -> Option<Vec<u8>> {
    let (head, data) = uri.strip_prefix("data:")?.split_once(',')?;
    if head.ends_with(";base64") {
        crate::remote::bytes::read(data)
    } else {
        percent_decoded(data).map(String::into_bytes)
    }
}

/// The media type of a picture, by its first bytes, else by its name.
fn picture_type(bytes: &[u8], uri: &str) -> &'static str {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => "image/webp",
        [0xab, b'K', b'T', b'X', b' ', b'2', b'0', ..] => "image/ktx2",
        [_, _, _, _, b'f', b't', b'y', b'p', b'a', b'v', b'i', b'f', ..] => "image/avif",
        _ => match uri
            .rsplit('.')
            .next()
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("jpg" | "jpeg") => "image/jpeg",
            Some("webp") => "image/webp",
            Some("ktx2") => "image/ktx2",
            Some("avif") => "image/avif",
            _ => "image/png",
        },
    }
}

/// Reads what a model names, within its folder and a budget of bytes.
struct Gathering<'a> {
    folder: &'a Path,
    budget: u64,
    chunk: Vec<u8>,
}

impl<'a> Gathering<'a> {
    fn new(folder: &'a Path, budget: u64) -> Self {
        Self {
            folder,
            budget,
            chunk: Vec::new(),
        }
    }

    /// The bytes `uri` names.
    fn fetch(&mut self, uri: &str) -> Result<Vec<u8>, Refused> {
        let bytes = match data_bytes(uri) {
            Some(bytes) => bytes,
            None if uri.starts_with("data:") => return Err(Refused::Missing(uri.to_owned())),
            None => read_limited(&file_named(self.folder, uri)?, self.budget)?,
        };
        self.budget = self
            .budget
            .checked_sub(bytes.len() as u64)
            .ok_or(Refused::TooLarge)?;
        Ok(bytes)
    }

    /// Appends `bytes` to the chunk on a `BUFFER_ALIGN` boundary; returns where they start.
    fn append(&mut self, bytes: &[u8]) -> usize {
        let start = self.chunk.len().next_multiple_of(BUFFER_ALIGN);
        self.chunk.resize(start, 0);
        self.chunk.extend_from_slice(bytes);
        start
    }

    /// Gathers every buffer and picture `document` names into one chunk, and points the
    /// document at it. `binary` is a `.glb`'s own chunk, its first buffer.
    fn gather(
        mut self,
        document: &mut serde_json::Value,
        binary: Option<&[u8]>,
    ) -> Result<Vec<u8>, Refused> {
        let buffers = document["buffers"].as_array().cloned().unwrap_or_default();
        let mut starts = Vec::with_capacity(buffers.len());
        for (index, buffer) in buffers.iter().enumerate() {
            let length = buffer["byteLength"].as_u64().unwrap_or(0) as usize;
            let bytes = match (buffer["uri"].as_str(), index, binary) {
                (Some(uri), _, _) => self.fetch(uri)?,
                (None, 0, Some(binary)) => binary.to_vec(),
                (None, _, _) => return Err(Refused::Empty(index)),
            };
            let held = bytes.get(..length).ok_or(Refused::Empty(index))?;
            starts.push(self.append(held));
        }
        repoint_views(document, &starts);
        self.gather_pictures(document)?;
        document["buffers"] = serde_json::json!([{ "byteLength": self.chunk.len() }]);
        Ok(self.chunk)
    }

    /// Puts each picture named by an address into the chunk, behind a new buffer view.
    fn gather_pictures(&mut self, document: &mut serde_json::Value) -> Result<(), Refused> {
        let count = document["images"].as_array().map_or(0, Vec::len);
        for index in 0..count {
            let Some(uri) = document["images"][index]["uri"].as_str().map(str::to_owned) else {
                continue;
            };
            let bytes = self.fetch(&uri)?;
            let start = self.append(&bytes);
            let views = document["bufferViews"].as_array_mut().map(|views| {
                views.push(serde_json::json!({
                    "buffer": 0, "byteOffset": start, "byteLength": bytes.len(),
                }));
                views.len() - 1
            });
            let view = match views {
                Some(view) => view,
                None => {
                    document["bufferViews"] = serde_json::json!([{
                        "buffer": 0, "byteOffset": start, "byteLength": bytes.len(),
                    }]);
                    0
                }
            };
            let image = &mut document["images"][index];
            if let Some(image) = image.as_object_mut() {
                image.remove("uri");
                image.insert("bufferView".to_owned(), view.into());
                image.insert("mimeType".to_owned(), picture_type(&bytes, &uri).into());
            }
        }
        Ok(())
    }
}

/// Points every buffer view (and a meshopt extension's own buffer) at the one chunk, at
/// `starts[buffer]` further in.
fn repoint_views(document: &mut serde_json::Value, starts: &[usize]) {
    let Some(views) = document["bufferViews"].as_array_mut() else {
        return;
    };
    let repoint = |holder: &mut serde_json::Value| {
        let buffer = holder["buffer"].as_u64().unwrap_or(0) as usize;
        let start = starts.get(buffer).copied().unwrap_or(0) as u64;
        let offset = holder["byteOffset"].as_u64().unwrap_or(0);
        holder["buffer"] = 0.into();
        holder["byteOffset"] = (offset + start).into();
    };
    for view in views {
        repoint(view);
        for extension in ["EXT_meshopt_compression", "KHR_meshopt_compression"] {
            if view["extensions"][extension].is_object() {
                repoint(&mut view["extensions"][extension]);
            }
        }
    }
}

/// `document` and `chunk` as a `.glb`, each chunk padded as the format asks.
fn write(document: &serde_json::Value, chunk: &[u8]) -> Result<Vec<u8>, Refused> {
    let mut json = document.to_string().into_bytes();
    json.resize(json.len().next_multiple_of(4), b' ');
    let padded = chunk.len().next_multiple_of(4);
    let total = u32::try_from(12 + 8 + json.len() + 8 + padded).map_err(|_| Refused::TooLarge)?;
    let mut glb = Vec::with_capacity(total as usize);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&total.to_le_bytes());
    glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json);
    glb.extend_from_slice(&(padded as u32).to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    glb.extend_from_slice(chunk);
    glb.resize(total as usize, 0);
    Ok(glb)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A triangle's positions, as a buffer's bytes.
    fn positions() -> Vec<u8> {
        [0.0f32, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0]
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    }

    /// A `.gltf` naming its buffer as `buffer` and one picture as `picture`.
    fn model(buffer: &str, picture: &str) -> String {
        json!({
            "asset": {"version": "2.0"},
            "scenes": [{"nodes": [0]}],
            "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "buffers": [{"uri": buffer, "byteLength": 36}],
            "bufferViews": [{"buffer": 0, "byteLength": 36}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
            "images": [{"uri": picture}],
            "textures": [{"source": 0}],
        })
        .to_string()
    }

    fn read_back(glb: &[u8]) -> crate::model::gltf::Scene {
        crate::model::gltf::read(glb, |bytes| {
            Some(crate::model::gltf::Picture {
                width: 1,
                height: 1,
                rgba: bytes.iter().copied().cycle().take(4).collect(),
            })
        })
        .expect("the packed model reads")
    }

    #[test]
    fn a_text_model_is_packed_with_its_buffer_and_picture_from_beside_it() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("maps")).unwrap();
        std::fs::write(folder.path().join("Lamp body.bin"), positions()).unwrap();
        std::fs::write(folder.path().join("maps/base.png"), b"\x89PNG....").unwrap();
        let path = folder.path().join("Lamp.gltf");
        std::fs::write(&path, model("Lamp%20body.bin", "./maps/base.png")).unwrap();

        let glb = glb(&path).expect("packed");
        let scene = read_back(&glb);
        assert_eq!(scene.parts[0].corners[1].position, [1.0, 0.0, 0.0]);
        assert_eq!(
            scene.pictures[0]
                .as_ref()
                .map(|picture| picture.rgba.clone()),
            Some(b"\x89PNG".to_vec())
        );
        let (json, _) = split(&glb).unwrap();
        let document: serde_json::Value = serde_json::from_slice(json).unwrap();
        assert_eq!(document["images"][0]["mimeType"], "image/png");
        assert!(document["images"][0].get("uri").is_none());

        let mut named = companions(&path);
        named.sort();
        let home = folder.path().canonicalize().unwrap();
        assert_eq!(
            named,
            [home.join("Lamp body.bin"), home.join("maps/base.png")]
        );
    }

    #[test]
    fn data_addresses_are_read_where_they_stand() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("Inline.gltf");
        let buffer = format!(
            "data:application/octet-stream;base64,{}",
            crate::remote::bytes::written(&positions())
        );
        std::fs::write(&path, model(&buffer, "data:image/png;base64,iVBORw==")).unwrap();
        let scene = read_back(&glb(&path).expect("packed"));
        assert_eq!(scene.parts[0].corners[2].position, [0.0, 1.0, 0.0]);
        assert!(companions(&path).is_empty());
    }

    #[test]
    fn a_file_outside_the_models_folder_is_never_read() {
        let outer = tempfile::tempdir().unwrap();
        std::fs::write(outer.path().join("secret.bin"), positions()).unwrap();
        let folder = outer.path().join("model");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("ok.bin"), positions()).unwrap();
        let path = folder.join("Model.gltf");
        let absolute = outer
            .path()
            .join("secret.bin")
            .to_string_lossy()
            .into_owned();
        type Refusal = fn(String) -> Refused;
        let cases: [(&str, Refusal); 6] = [
            ("../secret.bin", Refused::Outside),
            ("sub/../../secret.bin", Refused::Outside),
            (&absolute, Refused::Outside),
            ("file:///etc/passwd", Refused::Elsewhere),
            ("https://example.com/model.bin", Refused::Elsewhere),
            ("missing.bin", Refused::Missing),
        ];
        for (uri, refused) in cases {
            std::fs::write(&path, model(uri, "data:image/png;base64,iVBORw==")).unwrap();
            assert_eq!(glb(&path).err(), Some(refused(uri.to_owned())), "{uri}");
        }
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outer.path().join("secret.bin"), folder.join("link.bin"))
                .unwrap();
            std::fs::write(&path, model("link.bin", "data:image/png;base64,iVBORw==")).unwrap();
            assert_eq!(
                glb(&path).err(),
                Some(Refused::Outside("link.bin".to_owned()))
            );
            std::fs::create_dir(folder.join("maps.png")).unwrap();
            std::fs::write(&path, model("ok.bin", "maps.png")).unwrap();
            assert_eq!(
                glb(&path).err(),
                Some(Refused::Missing("maps.png".to_owned()))
            );
        }
        assert!(companions(&path)
            .iter()
            .all(|file| file.starts_with(folder.canonicalize().unwrap())));
    }

    #[test]
    fn a_binary_model_naming_nothing_is_read_as_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let mut document = json!({
            "scenes": [{"nodes": [0]}], "nodes": [{"mesh": 0}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0}}]}],
            "buffers": [{"byteLength": 36}],
            "bufferViews": [{"buffer": 0, "byteLength": 36}],
            "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"}],
        });
        let plain = write(&document, &positions()).unwrap();
        let path = folder.path().join("Plain.glb");
        std::fs::write(&path, &plain).unwrap();
        assert_eq!(glb(&path).unwrap(), plain);

        // One that names a picture beside it has it gathered after its own chunk.
        std::fs::write(folder.path().join("base.jpg"), b"\xff\xd8\xff\xe0").unwrap();
        document["images"] = json!([{"uri": "base.jpg"}]);
        std::fs::write(&path, write(&document, &positions()).unwrap()).unwrap();
        let scene = read_back(&glb(&path).unwrap());
        assert_eq!(scene.parts[0].corners[1].position, [1.0, 0.0, 0.0]);
        assert!(scene.pictures[0].is_some());
    }

    #[test]
    fn a_name_with_a_scheme_or_escapes_is_read_as_the_format_writes_it() {
        assert!(has_scheme("http://x") && has_scheme("C:/x") && has_scheme("data:,x"));
        assert!(!has_scheme("maps/base.png") && !has_scheme("1:x"));
        assert_eq!(percent_decoded("a%20b%2Fc%zz").as_deref(), Some("a b/c%zz"));
        assert_eq!(picture_type(b"RIFF\0\0\0\0WEBPVP8", "x.png"), "image/webp");
        assert_eq!(picture_type(b"????", "base.JPG"), "image/jpeg");
    }
}
