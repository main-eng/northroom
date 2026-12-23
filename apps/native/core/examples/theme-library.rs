//! Makes the files of the theme library (`skin::library`, ADR-0027) for its static site:
//!
//!   cargo run --release --example theme-library -- <out> <serial> [<folder of .nrskin>…]
//!
//! Without a folder it takes the themes the app ships. `<out>/files` holds each theme and its two
//! small pictures, named by their SHA-256. `<out>/list.json` is the list, still to be signed: the
//! site serves it as `list`, the base64 of its minisign signature on the first line and the list
//! after it. It writes files and sends nothing. Mac only, for `sips`, which makes the pictures.

use northroom_core::skin::library::{Entry, List, Side};
use northroom_core::skin::{share, shipped};
use northroom_core::strings::text;
use sha2::{Digest, Sha256};
use std::error::Error;
use std::path::{Path, PathBuf};

/// The small picture of a tile, twice as wide as a tile shows.
const PREVIEW_WIDTH: &str = "480";

fn main() -> Result<(), Box<dyn Error>> {
    let mut given = std::env::args().skip(1);
    let usage = "usage: theme-library <out> <serial> [<folder of .nrskin>…]";
    let out = PathBuf::from(given.next().ok_or(usage)?);
    let serial = given.next().ok_or(usage)?.parse()?;
    let folders: Vec<PathBuf> = given.map(PathBuf::from).collect();
    let files = out.join("files");
    std::fs::create_dir_all(&files)?;

    let written = tempfile::tempdir()?;
    let mut themes = Vec::new();
    if folders.is_empty() {
        for id in shipped::ids() {
            let skin = shipped::skin(written.path(), id).ok_or("a theme was not written out")?;
            let collection = shipped::collection(id).map_or("", |key| text("en", key));
            themes.push((
                skin.folder.ok_or("a theme has no folder")?,
                collection.to_owned(),
            ));
        }
    }
    for folder in folders {
        for entry in std::fs::read_dir(folder)? {
            let path = entry?.path();
            if path.extension().is_some_and(|ending| ending == "nrskin") {
                themes.push((path, String::new()));
            }
        }
    }

    let mut list = List {
        serial,
        themes: Vec::new(),
    };
    for (folder, collection) in themes {
        let entry = entry_of(&folder, &collection, &files)?;
        println!("{} {} {} bytes", entry.id, entry.version, entry.bytes);
        list.themes.push(entry);
    }
    std::fs::write(out.join("list.json"), serde_json::to_vec(&list)?)?;
    Ok(())
}

/// Writes the files of the theme in `folder` and returns what the list says of it. A theme names
/// the collection it is in (`"collection"` in its `skin.json`) when `collection` is empty.
fn entry_of(folder: &Path, collection: &str, files: &Path) -> Result<Entry, Box<dyn Error>> {
    let packed = share::pack(folder)?;
    let said = |of: &serde_json::Value, key: &str| of[key].as_str().unwrap_or("").to_owned();
    let whole = serde_json::Value::Object(packed.described);
    let side = |mode: &str| -> Result<Side, Box<dyn Error>> {
        let of = &whole[mode];
        let picture = [said(of, "picture"), said(&whole, "picture")]
            .into_iter()
            .find(|picture| !picture.is_empty())
            .ok_or("the theme has no picture")?;
        Ok(Side {
            background: said(of, "background"),
            foreground: said(of, "foreground"),
            accent: said(of, "accent"),
            preview: keep(files, &smaller(&folder.join(picture))?)?,
        })
    };
    Ok(Entry {
        id: said(&whole, "id"),
        version: whole["version"].as_u64().unwrap_or(1),
        needs: 1,
        name: said(&whole, "name"),
        collection: match collection {
            "" => said(&whole, "collection"),
            named => named.to_owned(),
        },
        keywords: said(&whole, "keywords"),
        light: side("light")?,
        dark: side("dark")?,
        file: keep(files, &packed.file)?,
        bytes: packed.file.len() as u64,
        content: packed.content,
    })
}

/// Writes `bytes` under the name they have in the library.
fn keep(files: &Path, bytes: &[u8]) -> std::io::Result<String> {
    let name: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    std::fs::write(files.join(&name), bytes)?;
    Ok(name)
}

fn smaller(picture: &Path) -> Result<Vec<u8>, Box<dyn Error>> {
    let made = tempfile::Builder::new().suffix(".jpg").tempfile()?;
    let done = std::process::Command::new("/usr/bin/sips")
        .args(["-s", "format", "jpeg", "-s", "formatOptions", "70"])
        .args(["--resampleWidth", PREVIEW_WIDTH])
        .arg(picture)
        .arg("--out")
        .arg(made.path())
        .output()?;
    if !done.status.success() {
        return Err(String::from_utf8_lossy(&done.stderr).into_owned().into());
    }
    Ok(std::fs::read(made.path())?)
}
