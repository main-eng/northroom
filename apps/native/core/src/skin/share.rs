//! A theme sent from one person to another (ADR-0027): one file, `<name>.nrtheme`, a zip of what
//! a skin's folder holds. It is a plain file and not a folder shown as one, so a chat, a browser
//! or a disk of any system carries it whole.
//!
//! A theme is known by its `id`, and `version` rises each time its maker sends it out changed. So
//! a file opened again only puts the theme on, a newer one takes the place of the one before,
//! which is kept to go back to, and what the person changed of the theme (`settings::appearance::
//! changes`) stays theirs. Someone else's theme sent on with changes is a theme of its own.
//!
//! What was sent and received is kept in `skins/.shares.json`, never inside a theme, so it is
//! not sent along with one.

use super::{file_at_most, gather, is_named_by_the_app, library, new_id, place, Skin};
use super::{EXTENSION, FILE, FIRST_VERSION, INSTALL_MOST_BYTES, INSTALL_MOST_FILES};
use crate::archive::Compress;
use crate::package::{Allowance, ZipArchive};
use crate::Relock;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Error, ErrorKind, Result};
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

pub mod carried;

/// The ending of a theme's file.
pub const SENT_EXTENSION: &str = "nrtheme";
/// The version a file replaced, in the skins folder.
const PREVIOUS: &str = ".previous";
const LEDGER: &str = ".shares.json";
/// The largest ledger read: many times what thousands of themes take. The window waits for it.
const MOST_LEDGER: u64 = 16 * 1024 * 1024;
/// A ledger that could not be made out, set aside.
const DAMAGED: &str = ".shares.json.damaged";
/// A file is made in a folder of its own, taken away once whoever it was handed to has had this
/// long to read it.
const HANDED_FOR: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);
/// A theme's id is a file name in places, so it is short and plain.
const MOST_ID: usize = 64;
const MOST_NAME: usize = 80;
/// A name is at most 255 bytes on most systems, its ending, version and number among them.
const MOST_NAME_BYTES: usize = 200;
/// What a file or a folder may be called at most on any system, in bytes.
const MOST_HELD_BYTES: usize = 255;
/// What follows a name's last dot is its ending when it is no longer than this with the dot.
const MOST_ENDING_BYTES: usize = 32;
/// So much of a theme's file may be read for nothing (`Allowance::lost`). An honest one as large
/// as they may be loses about 40 KB, to files too small or too dense to be made any smaller.
const MOST_LOST: usize = 128 * 1024;

/// One hand at a time changes what is kept of the themes sent and received, and moves the folders
/// it names. Taken with the settings' own lock held or with none, never the other way round.
static TURN: Mutex<()> = Mutex::new(());

/// What the person sent and received.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Ledger {
    /// By the name its changes are kept under (`Skin::key`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    sent: BTreeMap<String, Sent>,
    /// The ids of the themes that came from someone else, with the folder in `PREVIOUS` that
    /// holds the version before.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    received: BTreeMap<String, Received>,
    /// The person's own that came from another of their computers changed (`carried`), by the
    /// name their changes are kept under, each with the one it took the place of.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    carried: BTreeMap<String, Received>,
    #[serde(flatten)]
    other: Map<String, Value>,
    /// Held from when it was read to be changed until it is let go of.
    #[serde(skip)]
    turn: Option<MutexGuard<'static, ()>>,
    /// Why the one on the disk could not be read, when that may pass: it is not written over.
    #[serde(skip)]
    unread: Option<String>,
}

/// The theme as it last went out.
#[derive(Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Sent {
    id: String,
    version: u64,
    content: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Received {
    #[serde(skip_serializing_if = "String::is_empty")]
    previous: String,
    /// Folders in `PREVIOUS` nothing goes back to any more, for as long as one is there: it may
    /// not go at first, as while a file of it is open on Windows.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    leaving: BTreeSet<String>,
    /// The version the person went back from, which the library does not bring again.
    #[serde(skip_serializing_if = "Option::is_none")]
    left: Option<u64>,
    /// What the version in each folder was made of as it came (`Parcel::content`): one with
    /// other files now was changed by hand.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    came: BTreeMap<String, String>,
}

impl Ledger {
    /// The ledger of `skins`, to be changed: no one else reads it to change it until this one is
    /// gone. A damaged one is set aside and starts again: a theme sent then goes out under a new
    /// id, and one received has no way back.
    fn read(skins: &Path) -> Self {
        let turn = TURN.relock();
        let ledger = Self::load(skins).or_else(|why| match why.kind() {
            ErrorKind::InvalidData => {
                eprintln!("what was sent and received of themes is damaged: {why}");
                std::fs::rename(skins.join(LEDGER), skins.join(DAMAGED)).map(|()| Self::default())
            }
            _ => Err(why),
        });
        let ledger = ledger.unwrap_or_else(|why| Self {
            unread: Some(why.to_string()),
            ..Self::default()
        });
        Self {
            turn: Some(turn),
            ..ledger
        }
    }

    /// The ledger of `skins` as it is now, not to be changed: an empty one when it can't be read.
    fn look(skins: &Path) -> Self {
        Self::load(skins).unwrap_or_default()
    }

    /// Reads it: an empty one when there is none yet, and `InvalidData` for a damaged one.
    fn load(skins: &Path) -> Result<Self> {
        let ledger = skins.join(LEDGER);
        match std::fs::metadata(&ledger) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            found => found?,
        };
        let bytes = file_at_most(&ledger, MOST_LEDGER)
            .ok_or_else(|| Error::other("it may not be read, or is no file of a size it has"))?;
        serde_json::from_slice(&bytes).map_err(|why| Error::new(ErrorKind::InvalidData, why))
    }

    fn write(&self, skins: &Path) -> Result<()> {
        if let Some(why) = &self.unread {
            return Err(Error::other(format!("{LEDGER} could not be read: {why}")));
        }
        let written = serde_json::to_vec_pretty(self).map_err(Error::other)?;
        std::fs::create_dir_all(skins)?;
        super::write_whole(&skins.join(LEDGER), &written)?;
        self.sweep(skins);
        Ok(())
    }

    /// Takes away the versions it says are `leaving`. One it says nothing of stays: it may be
    /// what a ledger that was lost went back to.
    fn sweep(&self, skins: &Path) {
        let kept = serde_json::to_value(self).unwrap_or_default();
        let (mut leaving, mut back) = (BTreeSet::new(), BTreeSet::new());
        folders_named(&kept, "leaving", &mut leaving);
        folders_named(&kept, "previous", &mut back);
        for name in leaving
            .difference(&back)
            .filter(|name| is_folder_name(name))
        {
            match std::fs::remove_dir_all(skins.join(PREVIOUS).join(name)) {
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    eprintln!("the theme {name} of before was left: {error}");
                }
                _ => {}
            }
        }
    }

    /// What the theme `had` was made of when it came, if someone else sent it.
    fn came(&self, had: &Skin) -> Option<&String> {
        self.received.get(&had.described.id)?.came.get(&had.id)
    }
}

/// Adds to `found` the folders that anything in `kept`, a ledger, has as its `what`: a part a
/// later version added too.
fn folders_named<'a>(kept: &'a Value, what: &str, found: &mut BTreeSet<&'a str>) {
    for (key, value) in kept.as_object().into_iter().flatten() {
        if key == what {
            let several = value.as_array().into_iter().flatten();
            found.extend(several.chain([value]).filter_map(Value::as_str));
        }
        folders_named(value, what, found);
    }
}

/// What a theme is made of, while it is put together to be sent or was just unpacked.
pub struct Parcel {
    folder: PathBuf,
    /// Its `skin.json`, keys this version does not know among them.
    pub described: Map<String, Value>,
}

impl Parcel {
    /// An empty one in `folder`, which must not exist.
    fn new(folder: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(folder.parent().unwrap_or(&folder))?;
        std::fs::create_dir(&folder)?;
        Ok(Self {
            folder,
            described: Map::new(),
        })
    }

    /// The skin `had` where it is, to tell what it is made of.
    fn of(had: &Skin) -> Result<Self> {
        let mut kept = Self {
            folder: had.folder.clone().unwrap_or_default(),
            described: Map::new(),
        };
        kept.read_described()?;
        Ok(kept)
    }

    /// Fills it from the skin folder `from`: plain files alone, within the limits, and none of
    /// the system's hidden ones.
    pub fn take_folder(&mut self, from: &Path) -> Result<()> {
        let mut files = Vec::new();
        gather(from, Path::new(""), 0, &mut files)?;
        files.retain(|(inner, _)| !is_hidden(inner));
        let bytes = files.iter().map(|(_, length)| length).sum::<u64>();
        within_limits(files.len(), bytes)?;
        let inner: Vec<PathBuf> = files.into_iter().map(|(inner, _)| inner).collect();
        let held = held_as(&inner);
        for (inner, held) in inner.iter().zip(&held) {
            let to = self.place_for(held)?;
            std::fs::copy(from.join(inner), to)?;
        }
        self.read_described()?;
        point_at(&mut self.described, &inner, &held);
        Ok(())
    }

    /// Fills it from a theme's file. Sizes a zip states are never trusted: each entry is given
    /// only what is left of the whole, to give and to read.
    fn take_file(&mut self, file: &Path) -> Result<()> {
        let bytes = file_at_most(file, INSTALL_MOST_BYTES).ok_or_else(too_large)?;
        let zip = ZipArchive::open(&bytes).map_err(damaged)?;
        let names: Vec<&str> = zip
            .entry_names()
            .filter(|name| !name.ends_with('/') && !is_hidden(Path::new(name)))
            .collect();
        within_limits(names.len(), 0)?;
        // A folder zipped by hand is one folder down.
        let top = match names.contains(&FILE) {
            true => String::new(),
            false => names
                .iter()
                .find_map(|name| name.strip_suffix(FILE))
                .filter(|top| top.matches('/').count() == 1)
                .unwrap_or_default()
                .to_owned(),
        };
        let (names, inner): (Vec<&str>, Vec<PathBuf>) = names
            .into_iter()
            .filter_map(|name| Some((name, PathBuf::from(name.strip_prefix(&top)?))))
            .unzip();
        // A folder's mark on Windows, and so a way out of the theme there.
        if names.iter().any(|name| name.contains('\\')) {
            return Err(outside());
        }
        let mut left = Allowance {
            made: INSTALL_MOST_BYTES as usize,
            lost: MOST_LOST,
        };
        let held = held_as(&inner);
        for (name, held) in names.into_iter().zip(&held) {
            let read = zip
                .read_entry_within(name, &mut left)
                .map_err(damaged)?
                .unwrap_or_default();
            let to = self.place_for(held)?;
            // Two entries of one name, or of names one disk holds as the same, are damage.
            use std::io::Write as _;
            std::fs::File::create_new(to)?.write_all(&read)?;
        }
        self.read_described()?;
        point_at(&mut self.described, &inner, &held);
        match self.described.is_empty() {
            true => Err(Error::other("the file holds no theme")),
            false => Ok(()),
        }
    }

    /// Where the file `inner` goes, its folder made. A name that leaves the theme is refused.
    fn place_for(&self, inner: &Path) -> Result<PathBuf> {
        // On Windows the mark between folders is `\` too, and never in a part.
        let plain = |part: Component| match part {
            Component::Normal(name) => !name.to_string_lossy().contains('\\'),
            _ => false,
        };
        let stays = inner.components().all(plain)
            && inner.components().count() <= super::INSTALL_MOST_DEPTH + 1;
        if !stays || inner.as_os_str().is_empty() {
            return Err(outside());
        }
        let to = self.folder.join(inner);
        std::fs::create_dir_all(to.parent().unwrap_or(&self.folder))?;
        Ok(to)
    }

    fn read_described(&mut self) -> Result<()> {
        let file = self.folder.join(FILE);
        if !file.exists() {
            return Ok(());
        }
        let bytes = file_at_most(&file, super::MOST_DESCRIBED).ok_or_else(too_large)?;
        self.described = serde_json::from_slice(&bytes)?;
        Ok(())
    }

    fn write_described(&self) -> Result<()> {
        let written = serde_json::to_vec_pretty(&self.described).map_err(Error::other)?;
        super::write_whole(&self.folder.join(FILE), &written)
    }

    /// Writes its file into `directory`.
    fn compress(&self, directory: PathBuf) -> Result<PathBuf> {
        let mut sources: Vec<PathBuf> = std::fs::read_dir(&self.folder)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<Result<_>>()?;
        sources.sort();
        Compress {
            sources,
            directory,
            name: format!("{}.{SENT_EXTENSION}", file_name(self.text("name"))),
        }
        .run()
    }

    fn text(&self, key: &str) -> &str {
        self.described
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
    }

    fn id(&self) -> &str {
        let id = self.text("id");
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.');
        let usable = id.len() <= MOST_ID && !id.starts_with('.') && id.chars().all(plain);
        if usable {
            id
        } else {
            ""
        }
    }

    pub fn version(&self) -> u64 {
        self.described
            .get("version")
            .and_then(Value::as_u64)
            .unwrap_or(FIRST_VERSION)
    }

    fn is(&mut self, id: &str, version: u64) {
        self.described.insert("id".to_owned(), id.into());
        self.described.insert("version".to_owned(), version.into());
    }

    /// Tells one state of a theme from another: its description but for who and which version it
    /// is, and every file. A file counts by the name it is held as (`held_as`), so a theme is the
    /// same on a computer that can't have the name it was given.
    pub fn content(&self) -> Result<String> {
        let files = files(&self.folder)?.into_iter();
        let inner: Vec<PathBuf> = files.map(|(inner, _)| inner).collect();
        let held = held_as(&inner);
        let mut names: Vec<(String, &PathBuf)> = held
            .iter()
            .map(|held| slashed(held))
            .zip(&inner)
            .filter(|(_, inner)| *inner != Path::new(FILE))
            .collect();
        names.sort();
        let mut described = self.described.clone();
        point_at(&mut described, &inner, &held);
        described.remove("id");
        described.remove("version");
        let mut whole = Sha256::new();
        whole.update(serde_json::to_vec(&sorted(&described)).map_err(Error::other)?);
        for (name, inner) in names {
            let mut file = Sha256::new();
            let mut from = std::fs::File::open(self.folder.join(inner))?;
            std::io::copy(&mut from, &mut Hashing(&mut file))?;
            whole.update(name.as_bytes());
            whole.update([0]);
            whole.update(file.finalize());
        }
        Ok(hex(&whole.finalize()))
    }
}

/// The files of the theme in `folder` in their order, each with its length, but for the system's
/// hidden ones.
fn files(folder: &Path) -> Result<Vec<(PathBuf, u64)>> {
    let mut files = Vec::new();
    gather(folder, Path::new(""), 0, &mut files)?;
    files.retain(|(inner, _)| !is_hidden(inner));
    files.sort();
    Ok(files)
}

/// `inner` as a theme names a file of its, on any system.
fn slashed(inner: &Path) -> String {
    inner.to_string_lossy().replace('\\', "/")
}

/// Names each file of `inner` in a theme's description, `described`, as it is `held`.
fn point_at(described: &mut Map<String, Value>, inner: &[PathBuf], held: &[PathBuf]) {
    let moved: Vec<(&PathBuf, String)> = inner
        .iter()
        .zip(held)
        .filter(|(inner, held)| inner != held)
        .map(|(inner, held)| (inner, slashed(held)))
        .collect();
    for (key, value) in described {
        if !moved.is_empty() && !matches!(key.as_str(), "id" | "name" | "keywords") {
            point(value, &moved);
        }
    }
}

fn point(value: &mut Value, moved: &[(&PathBuf, String)]) {
    match value {
        Value::String(named) => {
            let found = moved.iter().find(|(was, _)| Path::new(named) == *was);
            if let Some((_, now)) = found {
                now.clone_into(named);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| point(item, moved)),
        Value::Object(kept) => kept.values_mut().for_each(|value| point(value, moved)),
        _ => {}
    }
}

struct Hashing<'a>(&'a mut Sha256);

impl std::io::Write for Hashing<'_> {
    fn write(&mut self, bytes: &[u8]) -> Result<usize> {
        self.0.update(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// `described` with its keys in order at every depth, however they were written.
fn sorted(described: &Map<String, Value>) -> Value {
    let inner = |value: &Value| match value {
        Value::Object(object) => sorted(object),
        Value::Array(items) => items
            .iter()
            .map(|item| item.as_object().map_or_else(|| item.clone(), sorted))
            .collect(),
        plain => plain.clone(),
    };
    let ordered: BTreeMap<&String, Value> = described
        .iter()
        .map(|(key, value)| (key, inner(value)))
        .collect();
    ordered
        .into_iter()
        .map(|(key, value)| (key.clone(), value))
        .collect()
}

/// What a system keeps beside a person's files without showing it: a name that begins with a dot,
/// and the ones Windows and a Mac write for a folder's own icon and small pictures.
fn is_hidden(inner: &Path) -> bool {
    const KNOWN: [&str; 5] = [
        "__MACOSX",
        "desktop.ini",
        "Thumbs.db",
        "ehthumbs.db",
        "Icon\r",
    ];
    inner.components().any(|part| {
        let name = part.as_os_str().to_string_lossy();
        name.starts_with('.') && !matches!(part, Component::ParentDir | Component::CurDir)
            || KNOWN.iter().any(|known| name.eq_ignore_ascii_case(known))
    })
}

fn outside() -> Error {
    Error::other("the theme names a file outside itself")
}

fn damaged(why: crate::package::PackageError) -> Error {
    Error::other(why.to_string())
}

fn too_large() -> Error {
    Error::other("the theme is larger than a theme may be")
}

fn within_limits(files: usize, bytes: u64) -> Result<()> {
    if files > INSTALL_MOST_FILES || bytes > INSTALL_MOST_BYTES {
        return Err(too_large());
    }
    Ok(())
}

/// `name` as a theme's file or folder may be called on any system.
fn file_name(name: &str) -> String {
    let mut bytes = 0;
    let short: String = name
        .chars()
        .take(MOST_NAME)
        .take_while(|c| {
            bytes += c.len_utf8();
            bytes <= MOST_NAME_BYTES
        })
        .collect();
    let plain = plain_name(short.trim_matches(ends_no_name));
    if plain.is_empty() {
        "Theme".to_owned()
    } else {
        plain
    }
}

/// Whether Windows leaves `c` out at the end of a name.
fn ends_no_name(c: char) -> bool {
    c == '.' || c.is_whitespace()
}

/// `name` with nothing in it that Windows, the strictest of them, has another use for. Empty when
/// that leaves nothing.
pub(crate) fn plain_name(name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .collect();
    let plain = plain.trim_end_matches(ends_no_name);
    let (stem, rest) = plain.split_at(plain.find('.').unwrap_or(plain.len()));
    if is_a_device(stem.trim_end()) {
        format!("{stem}-{rest}")
    } else {
        plain.to_owned()
    }
}

/// Whether Windows has a device of this name, whatever ending follows it.
fn is_a_device(stem: &str) -> bool {
    let stem = stem.to_ascii_uppercase();
    let numbered = |port: &str| {
        let number = stem.strip_prefix(port).unwrap_or_default();
        number.chars().count() == 1 && number.contains(|c| matches!(c, '1'..='9' | '¹' | '²' | '³'))
    };
    ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str())
        || numbered("COM")
        || numbered("LPT")
}

/// What each of `files`, by its path in a theme, is held as here: by its own name, unless a system
/// it may be sent to has another use for that.
fn held_as(files: &[PathBuf]) -> Vec<PathBuf> {
    let low = |path: &Path| path.to_string_lossy().to_lowercase();
    let mut taken: BTreeSet<String> = files.iter().map(|inner| low(inner)).collect();
    let held = |inner: &PathBuf| match plain_path(inner) {
        plain if plain == *inner => plain,
        plain => (1..)
            .map(|count| numbered(&plain, count))
            .find(|name| taken.insert(low(name)))
            .expect("a free name"),
    };
    files.iter().map(held).collect()
}

/// `inner` with every folder's name and its own as `plain_name` has them, none too long.
fn plain_path(inner: &Path) -> PathBuf {
    let plain = |part: Component| match part {
        Component::Normal(name) => match with_more(&plain_name(&name.to_string_lossy()), "") {
            name if name.is_empty() => "-".into(),
            name => name.into(),
        },
        other => other.as_os_str().to_owned(),
    };
    inner.components().map(plain).collect()
}

/// `path` as the file of that name that is the `count`th.
fn numbered(path: &Path, count: usize) -> PathBuf {
    if count == 1 {
        return path.to_owned();
    }
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    path.with_file_name(with_more(&name, &format!(" {count}")))
}

/// `name` with `more` before its ending, cut short before that where the whole would be longer
/// than some system holds.
fn with_more(name: &str, more: &str) -> String {
    let dot = name.rfind('.');
    let ending = dot.filter(|dot| name.len() - dot <= MOST_ENDING_BYTES);
    let (own, ending) = name.split_at(ending.unwrap_or(name.len()));
    let room = MOST_HELD_BYTES.saturating_sub(more.len() + ending.len());
    let own = &own[..own.floor_char_boundary(room)];
    let whole = format!("{own}{more}{ending}");
    whole.trim_end_matches(ends_no_name).to_owned()
}

/// A folder that is gone when this is, unless it was moved to where it belongs.
struct Staging(PathBuf);

impl Drop for Staging {
    fn drop(&mut self) {
        if self.0.exists() {
            if let Err(error) = std::fs::remove_dir_all(&self.0) {
                eprintln!("a theme's working folder was left: {error}");
            }
        }
    }
}

// --- Sending ---------------------------------------------------------------------------------

/// Who a theme about to be sent is.
pub struct Sending<'a> {
    pub skins: &'a Path,
    /// The name its changes are kept under (`Skin::key`).
    pub key: &'a str,
    /// Its name when it is someone else's theme with the person's changes.
    pub renamed: &'a dyn Fn(&str) -> String,
}

impl Sending<'_> {
    /// Makes the theme's file in `outbox`. `fill` puts the theme together and says whether the
    /// person changed anything of it.
    pub fn file(
        &self,
        outbox: &Path,
        fill: impl FnOnce(&mut Parcel) -> Result<bool>,
    ) -> Result<PathBuf> {
        clear(outbox);
        let handed = outbox.join(new_id());
        let mut parcel = Parcel::new(handed.join("theme"))?;
        let _staging = Staging(parcel.folder.clone());
        let changed = fill(&mut parcel)? || self.was_edited(&parcel)?;
        forget_places(&parcel.folder)?;
        self.name(&mut parcel, changed)?;
        parcel.write_described()?;
        parcel.compress(handed)
    }

    /// Whether the theme in `parcel` is someone else's whose files are not those that came:
    /// changed by hand, it is no longer theirs.
    fn was_edited(&self, parcel: &Parcel) -> Result<bool> {
        let ledger = Ledger::look(self.skins);
        let had = here(self.skins, self.key);
        Ok(match had.as_ref().and_then(|had| ledger.came(had)) {
            Some(came) => parcel.content()? != *came,
            None => false,
        })
    }

    /// Gives the parcel its id and version. Someone else's theme sent on as it came keeps both.
    /// One made here keeps its id, and any other takes a new one the first time it is sent
    /// changed; its version rises when it is not what went out last. That is kept before the file
    /// is made, so of two made at once each has its own; one that then fails leaves a number
    /// unused.
    fn name(&self, parcel: &mut Parcel, changed: bool) -> Result<()> {
        let own = parcel.id().to_owned();
        let theirs = is_named_by_the_app(self.key)
            || Ledger::look(self.skins).received.contains_key(self.key);
        if theirs && !changed && !own.is_empty() {
            let version = parcel.version();
            parcel.is(&own, version);
            return Ok(());
        }
        if theirs {
            let name = (self.renamed)(parcel.text("name"));
            parcel
                .described
                .insert("basedOn".to_owned(), own.clone().into());
            parcel.described.insert("name".to_owned(), name.into());
        }
        let content = parcel.content()?;
        let mut ledger = Ledger::read(self.skins);
        let last = ledger.sent.get(self.key);
        let id = match last {
            _ if !theirs && !own.is_empty() && !is_named_by_the_app(&own) => own,
            Some(last) if !last.id.is_empty() => last.id.clone(),
            _ => new_id(),
        };
        let version = match last {
            Some(last) if last.content == content => last.version,
            Some(last) if theirs => last.version + 1,
            Some(last) => parcel.version().max(last.version + 1),
            None if theirs => FIRST_VERSION,
            None => parcel.version(),
        };
        parcel.is(&id, version);
        let sent = Sent {
            id,
            version,
            content,
        };
        if last == Some(&sent) {
            return Ok(());
        }
        ledger.sent.insert(self.key.to_owned(), sent);
        ledger.write(self.skins)
    }
}

/// The theme in `folder` as the library has it (`library`): the bytes of its file, what it is
/// made of (`Parcel::content`), and its `skin.json`.
pub struct Packed {
    pub file: Vec<u8>,
    pub content: String,
    pub described: Map<String, Value>,
}

/// Packs the theme in `folder`, which must have an id, for the library.
pub fn pack(folder: &Path) -> Result<Packed> {
    let staging = Staging(std::env::temp_dir().join(format!("nr-theme-{}", new_id())));
    let mut parcel = Parcel::new(staging.0.join("theme"))?;
    parcel.take_folder(folder)?;
    forget_places(&parcel.folder)?;
    let (id, version) = (parcel.id().to_owned(), parcel.version());
    if id.is_empty() {
        return Err(Error::other("the theme has no id"));
    }
    parcel.is(&id, version);
    parcel.write_described()?;
    let sent = parcel.compress(staging.0.clone())?;
    Ok(Packed {
        file: std::fs::read(sent)?,
        content: parcel.content()?,
        described: parcel.described,
    })
}

/// Takes away what was handed out long enough ago.
fn clear(outbox: &Path) {
    let Ok(entries) = std::fs::read_dir(outbox) else {
        return;
    };
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|found| found.modified())
            .is_ok_and(|made| made.elapsed().is_ok_and(|age| age > HANDED_FOR));
        if old && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Blanks where the photographs in `folder` were taken (`place`): a theme made of a picture from
/// a phone would otherwise tell whoever it is sent to.
fn forget_places(folder: &Path) -> Result<()> {
    let mut files = Vec::new();
    gather(folder, Path::new(""), 0, &mut files)?;
    for (inner, _) in files.iter().filter(|(inner, _)| place::may_hold_one(inner)) {
        let at = folder.join(inner);
        let mut bytes = std::fs::read(&at)?;
        if place::forget(&mut bytes) {
            std::fs::write(&at, bytes)?;
        }
    }
    Ok(())
}

// --- Receiving -------------------------------------------------------------------------------

/// Whether `path` is a theme someone sent: its file, or a skin's folder.
pub fn is_theme(path: &Path) -> bool {
    match path.extension() {
        Some(ending) if ending == EXTENSION => path.is_dir(),
        Some(ending) => ending.eq_ignore_ascii_case(SENT_EXTENSION) && path.is_file(),
        None => false,
    }
}

/// A theme from outside once it is unpacked beside the skins and looked through, which takes as
/// long as it is large. Nothing of the skins is changed before `install`.
pub enum Arrived {
    /// It is here already, as the skin of this id.
    Here(String),
    New(Box<Unpacked>),
}

pub struct Unpacked {
    skins: PathBuf,
    parcel: Parcel,
    _staging: Staging,
    /// What its folder is called.
    stem: String,
    content: String,
    /// It is the library's own, checked against its list (`library`).
    listed: bool,
}

/// Unpacks the theme at `path`, a theme's file or a skin's folder. `the_app_s` puts together the
/// theme of the app's that has an id, as it would be sent, to tell it from a copy someone changed
/// by hand.
pub fn unpack(
    skins: &Path,
    path: &Path,
    the_app_s: impl FnOnce(&str, &mut Parcel) -> Result<()>,
) -> Result<Arrived> {
    if !is_theme(path) {
        return Err(Error::other("not a theme"));
    }
    // What a link to a folder leads to was not sent by whoever sent the link.
    if path.is_dir() && std::fs::symlink_metadata(path)?.is_symlink() {
        return Err(Error::other("the theme is a link to another folder"));
    }
    let mut new = Unpacked::begin(skins)?;
    if path.is_dir() {
        new.parcel.take_folder(path)?;
    } else {
        new.parcel.take_file(path)?;
    }
    new.stem = match new.parcel.text("name") {
        "" => path
            .file_stem()
            .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned()),
        named => named.to_owned(),
    };
    new.content = new.parcel.content()?;
    let id = new.parcel.id();
    if is_named_by_the_app(id) {
        let mut ours = Unpacked::begin(skins)?;
        the_app_s(id, &mut ours.parcel)?;
        if ours.parcel.content()? == new.content {
            return Ok(Arrived::Here(id.to_owned()));
        }
    }
    Ok(Arrived::New(Box::new(new)))
}

/// Unpacks the theme `id` of the library's at `version` from the file at `path`, which was checked
/// against its list.
pub fn unpack_listed(skins: &Path, path: &Path, id: &str, version: u64) -> Result<Arrived> {
    let mut new = Unpacked::begin(skins)?;
    new.parcel.take_file(path)?;
    new.stem = new.parcel.text("name").to_owned();
    new.content = new.parcel.content()?;
    new.parcel.is(id, version);
    new.listed = true;
    Ok(Arrived::New(Box::new(new)))
}

impl Arrived {
    /// Puts the theme among the skins, unless it is there, and returns the id it is put on by. It
    /// moves folders and reads none of their pictures, so it is quick.
    pub fn install(self) -> Result<String> {
        match self {
            Self::Here(id) => Ok(id),
            Self::New(new) if new.listed => new.install_listed(),
            Self::New(new) => new.install(),
        }
    }
}

impl Unpacked {
    fn begin(skins: &Path) -> Result<Self> {
        std::fs::create_dir_all(skins)?;
        let parcel = Parcel::new(skins.join(format!(".{}.installing", new_id())))?;
        Ok(Self {
            skins: skins.to_owned(),
            _staging: Staging(parcel.folder.clone()),
            parcel,
            stem: String::new(),
            content: String::new(),
            listed: false,
        })
    }

    /// What it is known by: its own id; or what it is made of, for one with no id or one that is
    /// not its to have, so the same file opened again is the same theme.
    fn known_by(&self, ledger: &Ledger) -> Known {
        let id = self.parcel.id();
        let by_content = self.content[..32].to_owned();
        // Only the app, and the library, say what their own themes are.
        let not_its_own = is_named_by_the_app(id)
            || library::entry(id).is_some_and(|entry| entry.content != self.content);
        if id.is_empty() || not_its_own {
            return Known::By(by_content);
        }
        let mine = here(&self.skins, id).filter(|_| !ledger.received.contains_key(id));
        let last = ledger
            .sent
            .get(id)
            .map_or(FIRST_VERSION, |sent| sent.version);
        match mine {
            // A theme made on this computer, come back: only its maker's own hand changes it.
            Some(mine) if self.parcel.version() <= last => Known::Here(mine.id),
            Some(_) => Known::By(by_content),
            None => Known::By(id.to_owned()),
        }
    }

    fn install(mut self) -> Result<String> {
        let mut ledger = Ledger::read(&self.skins);
        let id = match self.known_by(&ledger) {
            Known::Here(id) => return Ok(id),
            Known::By(id) => id,
        };
        let version = self.parcel.version();
        let had = here(&self.skins, &id);
        if let Some(had) = &had {
            if version < had.version() {
                return Ok(had.id.clone());
            }
            if is_made_of(had, &self.content, &ledger)? {
                // The same under a later number, so that one between the two is older than it.
                if version > had.version() {
                    let mut kept = Parcel::of(had)?;
                    kept.is(&id, version);
                    kept.write_described()?;
                }
                return Ok(had.id.clone());
            }
        }
        self.parcel.is(&id, version);
        self.take_place(had, &mut ledger)
    }

    /// Takes the place of any other version of it. A theme made on this computer is never
    /// replaced, though the library has it too.
    fn install_listed(self) -> Result<String> {
        let mut ledger = Ledger::read(&self.skins);
        let id = self.parcel.id();
        let had = here(&self.skins, id);
        if let Some(had) = &had {
            if !ledger.received.contains_key(id) || had.version() == self.parcel.version() {
                return Ok(had.id.clone());
            }
        }
        self.take_place(had, &mut ledger)
    }

    /// Moves the theme to where it belongs in the skins, in the place of `had`, which is kept to
    /// go back to. A theme that can't be is not there at all, and `had` is as it was. Returns the
    /// id it is put on by.
    fn take_place(&self, had: Option<Skin>, ledger: &mut Ledger) -> Result<String> {
        let (skins, parcel) = (&self.skins, &self.parcel);
        parcel.write_described()?;
        let stem = file_name(&self.stem);
        // The new version has a folder of a name none had: what was read of the last one's
        // pictures is kept by their paths.
        let wanted = match had {
            None => stem,
            Some(_) => format!("{stem} v{}", parcel.version()),
        };
        let folder = free(&wanted, &names(skins));
        let was = ledger.received.entry(parcel.id().to_owned()).or_default();
        match &had {
            Some(had) => replace(skins, &had.id, &parcel.folder, &folder, was)?,
            None => std::fs::rename(&parcel.folder, skins.join(&folder))?,
        }
        was.left = None;
        was.came.insert(folder.clone(), self.content.clone());
        let previous = was.previous.clone();
        was.came
            .retain(|name, _| *name == folder || *name == previous);
        if let Err(error) = ledger.write(skins) {
            if let Some(had) = &had {
                move_back(&skins.join(PREVIOUS).join(&had.id), &skins.join(&had.id));
            }
            move_back(&skins.join(&folder), &parcel.folder);
            return Err(error);
        }
        Ok(folder)
    }
}

/// What a theme someone opened is known by.
enum Known {
    /// It is here already, as the skin of this id.
    Here(String),
    By(String),
}

/// Whether the skin `had` is the one that is made of `content`, as it came or as it is.
fn is_made_of(had: &Skin, content: &str, ledger: &Ledger) -> Result<bool> {
    match ledger.came(had) {
        Some(came) => Ok(came == content),
        None => Ok(Parcel::of(had)?.content()? == content),
    }
}

/// Puts a folder back where it was, since what was to follow its move failed.
fn move_back(from: &Path, to: &Path) {
    if let Err(error) = std::fs::rename(from, to) {
        eprintln!("a theme's folder was left as {}: {error}", from.display());
    }
}

/// The themes from the library that are not the version its list has (`versions`, by id), but
/// for one the person went back from.
pub fn behind(skins: &Path, versions: impl Fn(&str) -> Option<u64>) -> Vec<String> {
    let ledger = Ledger::look(skins);
    if ledger.received.is_empty() {
        return Vec::new();
    }
    super::own(skins)
        .into_iter()
        .filter(|skin| {
            let id = &skin.described.id;
            let Some(received) = ledger.received.get(id) else {
                return false;
            };
            versions(id).is_some_and(|now| now != skin.version() && Some(now) != received.left)
        })
        .map(|skin| skin.described.id)
        .collect()
}

/// Whether any theme in `skins` came from someone else.
pub fn has_received(skins: &Path) -> bool {
    !Ledger::look(skins).received.is_empty()
}

/// The skin of the person's that is the theme `id`.
pub fn here(skins: &Path, id: &str) -> Option<Skin> {
    let mut own = super::own(skins).into_iter();
    own.find(|skin| !id.is_empty() && skin.described.id == id)
}

/// Puts the folder `new` in `skins` as `folder`, and what was there as `had` where the version
/// before is kept, in the place of the one that `was` kept there. The new one is there before the last is gone, so a computer that stops between
/// the two has both.
fn replace(skins: &Path, had: &str, new: &Path, folder: &str, was: &mut Received) -> Result<()> {
    let previous = skins.join(PREVIOUS);
    std::fs::create_dir_all(&previous)?;
    std::fs::rename(new, skins.join(folder))?;
    if let Err(error) = std::fs::rename(skins.join(had), previous.join(had)) {
        move_back(&skins.join(folder), new);
        return Err(error);
    }
    let before = std::mem::replace(&mut was.previous, had.to_owned());
    was.leaving.insert(before);
    was.leaving
        .retain(|name| !name.is_empty() && name != had && previous.join(name).exists());
    Ok(())
}

/// The folder of the theme that was in `folder` until a newer version took its place, for settings
/// that were not kept then.
pub fn now(skins: &Path, folder: &str) -> Option<String> {
    let before = is_folder_name(folder).then(|| super::read(&skins.join(PREVIOUS).join(folder)));
    here(skins, &before??.described.id).map(|skin| skin.id)
}

/// Every name a skin's folder has in `skins`, or had before a newer version took its place, in
/// lower case as most disks compare them.
fn names(skins: &Path) -> BTreeSet<String> {
    [skins.to_path_buf(), skins.join(PREVIOUS)]
        .iter()
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flat_map(|entries| entries.flatten())
        .map(|entry| entry.file_name().to_string_lossy().to_lowercase())
        .collect()
}

fn free(stem: &str, taken: &BTreeSet<String>) -> String {
    (1..)
        .map(|count| match count {
            1 => format!("{stem}.{EXTENSION}"),
            _ => format!("{stem} {count}.{EXTENSION}"),
        })
        .find(|name| !taken.contains(&name.to_lowercase()))
        .expect("a free name")
}

fn is_folder_name(name: &str) -> bool {
    Path::new(name)
        .file_name()
        .is_some_and(|only| only == name && !name.starts_with('.'))
}

// --- Going back ------------------------------------------------------------------------------

/// The version of `skin` there was before the one in use, if a newer file replaced it.
pub fn previous(skins: &Path, skin: &Skin) -> Option<u64> {
    let kept = kept_previous(skins, &Ledger::look(skins), skin)?;
    Some(kept.version())
}

fn kept_previous(skins: &Path, ledger: &Ledger, skin: &Skin) -> Option<Skin> {
    let name = &ledger.received.get(&skin.described.id)?.previous;
    is_folder_name(name)
        .then(|| super::read(&skins.join(PREVIOUS).join(name)))
        .flatten()
}

/// Puts the version of `skin` before the one in use in its place, and that one where the other
/// was, so it can be gone back to as well. Returns the id to put on.
pub fn swap(skins: &Path, skin: &Skin) -> Result<String> {
    swap_in(skins, skin, Ledger::read(skins))
}

fn swap_in(skins: &Path, skin: &Skin, mut ledger: Ledger) -> Result<String> {
    let kept = kept_previous(skins, &ledger, skin)
        .ok_or_else(|| Error::other("no other version of the theme is here"))?;
    let previous = skins.join(PREVIOUS);
    let back = [
        (previous.join(&kept.id), skins.join(&kept.id)),
        (skins.join(&skin.id), previous.join(&skin.id)),
    ];
    // No name is ever in both places (`names`).
    std::fs::rename(&back[0].0, &back[0].1)?;
    if let Err(error) = std::fs::rename(&back[1].0, &back[1].1) {
        move_back(&back[0].1, &back[0].0);
        return Err(error);
    }
    let was = ledger
        .received
        .entry(skin.described.id.clone())
        .or_default();
    was.previous.clone_from(&skin.id);
    was.left = (kept.version() < skin.version()).then(|| skin.version());
    if let Err(error) = ledger.write(skins) {
        for (from, to) in back.iter().rev() {
            move_back(to, from);
        }
        return Err(error);
    }
    Ok(kept.id)
}

#[cfg(test)]
mod tests;
