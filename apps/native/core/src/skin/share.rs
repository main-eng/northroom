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
use crate::package::ZipArchive;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{Error, Result};
use std::path::{Component, Path, PathBuf};

/// The ending of a theme's file.
pub const SENT_EXTENSION: &str = "nrtheme";
/// The version a file replaced, in the skins folder.
const PREVIOUS: &str = ".previous";
const LEDGER: &str = ".shares.json";
/// A file is made in a folder of its own, taken away once whoever it was handed to has had this
/// long to read it.
const HANDED_FOR: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);
/// A theme's id is a file name in places, so it is short and plain.
const MOST_ID: usize = 64;
const MOST_NAME: usize = 80;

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
    #[serde(flatten)]
    other: Map<String, Value>,
}

/// The theme as it last went out.
#[derive(Debug, Default, Serialize, Deserialize)]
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
    /// The version the person went back from, which the library does not bring again.
    #[serde(skip_serializing_if = "Option::is_none")]
    left: Option<u64>,
}

impl Ledger {
    /// The ledger of `skins`. One that cannot be read starts again: a theme sent then goes out
    /// under a new id.
    fn read(skins: &Path) -> Self {
        file_at_most(&skins.join(LEDGER), super::MOST_DESCRIBED)
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn write(&self, skins: &Path) -> Result<()> {
        let written = serde_json::to_vec_pretty(self).map_err(Error::other)?;
        std::fs::create_dir_all(skins)?;
        super::write_whole(&skins.join(LEDGER), &written)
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

    /// Fills it from the skin folder `from`: plain files alone, within the limits, and none of
    /// the system's hidden ones.
    pub fn take_folder(&mut self, from: &Path) -> Result<()> {
        let mut files = Vec::new();
        gather(from, Path::new(""), 0, &mut files)?;
        files.retain(|(inner, _)| !is_hidden(inner));
        let bytes = files.iter().map(|(_, length)| length).sum::<u64>();
        within_limits(files.len(), bytes)?;
        for (inner, _) in &files {
            let to = self.place_for(inner)?;
            std::fs::copy(from.join(inner), to)?;
        }
        self.read_described()
    }

    /// Fills it from a theme's file. Sizes a zip states are never trusted: each entry is given
    /// only what is left of the whole.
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
        let mut left = INSTALL_MOST_BYTES as usize;
        for name in names {
            let Some(inner) = name.strip_prefix(&top) else {
                continue;
            };
            let read = zip
                .read_entry(name, left)
                .map_err(damaged)?
                .unwrap_or_default();
            left -= read.len();
            let to = self.place_for(Path::new(inner))?;
            // Two entries of one name, or of names one disk holds as the same, are damage.
            use std::io::Write as _;
            std::fs::File::create_new(to)?.write_all(&read)?;
        }
        self.read_described()?;
        match self.described.is_empty() {
            true => Err(Error::other("the file holds no theme")),
            false => Ok(()),
        }
    }

    /// Where the file `inner` goes, its folder made. A name that leaves the theme is refused.
    fn place_for(&self, inner: &Path) -> Result<PathBuf> {
        let stays = inner
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
            && !inner.to_string_lossy().contains('\\')
            && inner.components().count() <= super::INSTALL_MOST_DEPTH + 1;
        if !stays || inner.as_os_str().is_empty() {
            return Err(Error::other("the theme names a file outside itself"));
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
    /// is, and every file.
    pub fn content(&self) -> Result<String> {
        let mut files = Vec::new();
        gather(&self.folder, Path::new(""), 0, &mut files)?;
        let mut names: Vec<String> = files
            .into_iter()
            .map(|(inner, _)| inner)
            .filter(|inner| inner != Path::new(FILE) && !is_hidden(inner))
            .map(|inner| inner.to_string_lossy().replace('\\', "/"))
            .collect();
        names.sort();
        let mut described = self.described.clone();
        described.remove("id");
        described.remove("version");
        let mut whole = Sha256::new();
        whole.update(serde_json::to_vec(&sorted(&described)).map_err(Error::other)?);
        for name in names {
            let mut file = Sha256::new();
            let mut from = std::fs::File::open(self.folder.join(&name))?;
            std::io::copy(&mut from, &mut Hashing(&mut file))?;
            whole.update(name.as_bytes());
            whole.update([0]);
            whole.update(file.finalize());
        }
        Ok(hex(&whole.finalize()))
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

fn is_hidden(inner: &Path) -> bool {
    inner.components().any(|part| {
        let name = part.as_os_str().to_string_lossy();
        name.starts_with('.') && !matches!(part, Component::ParentDir | Component::CurDir)
            || name == "__MACOSX"
    })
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

/// `name` as a file may be called on any system.
fn file_name(name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            c if c.is_control() => '-',
            c => c,
        })
        .take(MOST_NAME)
        .collect();
    let plain = plain.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if plain.is_empty() { "Theme" } else { plain }.to_owned()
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
        let staging = Staging(parcel.folder.clone());
        let changed = fill(&mut parcel)?;
        forget_places(&parcel.folder)?;
        let kept = self.name(&mut parcel, changed)?;
        parcel.write_described()?;
        let sent = parcel.compress(handed)?;
        drop(staging);
        if let Some(ledger) = kept {
            ledger.write(self.skins)?;
        }
        Ok(sent)
    }

    /// Gives the parcel its id and version. Someone else's theme sent on as it came keeps both.
    /// One made here keeps its id, and any other takes a new one the first time it is sent
    /// changed; its version rises when it is not what went out last.
    fn name(&self, parcel: &mut Parcel, changed: bool) -> Result<Option<Ledger>> {
        let mut ledger = Ledger::read(self.skins);
        let own = parcel.id().to_owned();
        let theirs = is_named_by_the_app(self.key) || ledger.received.contains_key(self.key);
        if theirs && !changed && !own.is_empty() {
            let version = parcel.version();
            parcel.is(&own, version);
            return Ok(None);
        }
        if theirs {
            let name = (self.renamed)(parcel.text("name"));
            parcel
                .described
                .insert("basedOn".to_owned(), own.clone().into());
            parcel.described.insert("name".to_owned(), name.into());
        }
        let content = parcel.content()?;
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
        ledger.sent.insert(self.key.to_owned(), sent);
        Ok(Some(ledger))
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

/// What a theme someone opened is known by.
enum Known {
    /// It is here already, as the skin of this id.
    Here(String),
    /// Its own id; or what it is made of, for one with no id or one that is not its to have, so
    /// the same file opened again is the same theme.
    By(String),
}

fn known(
    skins: &Path,
    parcel: &Parcel,
    content: &str,
    ledger: &Ledger,
    the_app_s: impl FnOnce(&str, &mut Parcel) -> Result<()>,
) -> Result<Known> {
    let id = parcel.id();
    let by_content = Known::By(content[..32].to_owned());
    if is_named_by_the_app(id) {
        let mut ours = Parcel::new(skins.join(format!(".{}.installing", new_id())))?;
        let _compared = Staging(ours.folder.clone());
        the_app_s(id, &mut ours)?;
        let same = ours.content()? == content;
        return Ok(if same {
            Known::Here(id.to_owned())
        } else {
            by_content
        });
    }
    // Only the library says what its own themes are.
    if id.is_empty() || library::entry(id).is_some_and(|entry| entry.content != content) {
        return Ok(by_content);
    }
    let mine = here(skins, id).filter(|_| !ledger.received.contains_key(id));
    let last = ledger
        .sent
        .get(id)
        .map_or(FIRST_VERSION, |sent| sent.version);
    Ok(match mine {
        // A theme made on this computer, come back: only its maker's own hand changes it.
        Some(mine) if parcel.version() <= last => Known::Here(mine.id),
        Some(_) => by_content,
        None => Known::By(id.to_owned()),
    })
}

/// Whether `content` at `version` is newer than the skin `had`, and another.
fn is_newer(had: &Skin, version: u64, content: &str) -> Result<bool> {
    let mut kept = Parcel {
        folder: had.folder.clone().unwrap_or_default(),
        described: Map::new(),
    };
    kept.read_described()?;
    Ok(version >= kept.version() && kept.content()? != content)
}

/// Takes in the theme at `path` and returns the id it is put on by: the folder it now has in
/// `skins`, or the one it is already here as. `the_app_s` puts together the theme of the app's
/// that has an id, as it would be sent, to tell it from a copy someone changed by hand.
pub fn receive(
    skins: &Path,
    path: &Path,
    the_app_s: impl FnOnce(&str, &mut Parcel) -> Result<()>,
) -> Result<String> {
    if !is_theme(path) {
        return Err(Error::other("not a theme"));
    }
    std::fs::create_dir_all(skins)?;
    let mut parcel = Parcel::new(skins.join(format!(".{}.installing", new_id())))?;
    let _staging = Staging(parcel.folder.clone());
    if path.is_dir() {
        parcel.take_folder(path)?;
    } else {
        parcel.take_file(path)?;
    }
    let stem = match parcel.text("name") {
        "" => path
            .file_stem()
            .map_or_else(String::new, |stem| stem.to_string_lossy().into_owned()),
        named => named.to_owned(),
    };
    let content = parcel.content()?;
    let mut ledger = Ledger::read(skins);
    let id = match known(skins, &parcel, &content, &ledger, the_app_s)? {
        Known::Here(id) => return Ok(id),
        Known::By(id) => id,
    };
    let version = parcel.version();
    let had = here(skins, &id);
    if let Some(had) = &had {
        if !is_newer(had, version, &content)? {
            return Ok(had.id.clone());
        }
    }
    parcel.is(&id, version);
    install(skins, &parcel, &stem, had, &mut ledger)
}

/// Takes in the theme `id` of the library's (`library`) from the file at `path`, which was
/// checked against its list, in the place of any other version of it. Returns the id it is put
/// on by. A theme made on this computer is never replaced, though the library has it too.
pub fn bring(skins: &Path, path: &Path, id: &str, version: u64) -> Result<String> {
    std::fs::create_dir_all(skins)?;
    let mut ledger = Ledger::read(skins);
    let had = here(skins, id);
    if let Some(had) = &had {
        if !ledger.received.contains_key(id) || had.version() == version {
            return Ok(had.id.clone());
        }
    }
    let mut parcel = Parcel::new(skins.join(format!(".{}.installing", new_id())))?;
    let _staging = Staging(parcel.folder.clone());
    parcel.take_file(path)?;
    parcel.is(id, version);
    let stem = parcel.text("name").to_owned();
    install(skins, &parcel, &stem, had, &mut ledger)
}

/// The themes from the library that are not the version its list has (`versions`, by id), but
/// for one the person went back from.
pub fn behind(skins: &Path, versions: impl Fn(&str) -> Option<u64>) -> Vec<String> {
    let ledger = Ledger::read(skins);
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
    !Ledger::read(skins).received.is_empty()
}

/// The skin of the person's that is the theme `id`.
pub fn here(skins: &Path, id: &str) -> Option<Skin> {
    let mut own = super::own(skins).into_iter();
    own.find(|skin| !id.is_empty() && skin.described.id == id)
}

/// Moves the theme in `parcel` to where it belongs in `skins`, in the place of `had`, which is
/// kept to go back to. Returns the id it is put on by.
fn install(
    skins: &Path,
    parcel: &Parcel,
    stem: &str,
    had: Option<Skin>,
    ledger: &mut Ledger,
) -> Result<String> {
    parcel.write_described()?;
    let (id, version) = (parcel.id().to_owned(), parcel.version());
    let stem = file_name(stem);
    let taken = names(skins);
    // The new version has a folder of a name none had: what was read of the last one's pictures
    // is kept by their paths.
    let wanted = match had {
        None => stem,
        Some(_) => format!("{stem} v{version}"),
    };
    let folder = free(&wanted, &taken);
    let was = ledger.received.entry(id).or_default();
    match had {
        Some(had) => replace(skins, &had.id, &parcel.folder, &folder, was)?,
        None => std::fs::rename(&parcel.folder, skins.join(&folder))?,
    }
    was.left = None;
    ledger.write(skins)?;
    Ok(folder)
}

/// Puts the folder `new` in `skins` as `folder`, and what was there as `had` where the version
/// before is kept, in the place of the one before that.
fn replace(skins: &Path, had: &str, new: &Path, folder: &str, was: &mut Received) -> Result<()> {
    let previous = skins.join(PREVIOUS);
    std::fs::create_dir_all(&previous)?;
    std::fs::rename(skins.join(had), previous.join(had))?;
    if let Err(error) = std::fs::rename(new, skins.join(folder)) {
        std::fs::rename(previous.join(had), skins.join(had))?;
        return Err(error);
    }
    let before = std::mem::replace(&mut was.previous, had.to_owned());
    if is_folder_name(&before) && before != had {
        let _ = std::fs::remove_dir_all(previous.join(before));
    }
    Ok(())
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
    let kept = kept_previous(skins, &Ledger::read(skins), skin)?;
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
    let mut ledger = Ledger::read(skins);
    let kept = kept_previous(skins, &ledger, skin)
        .ok_or_else(|| Error::other("no other version of the theme is here"))?;
    let previous = skins.join(PREVIOUS);
    // No name is ever in both places (`names`).
    std::fs::rename(skins.join(&skin.id), previous.join(&skin.id))?;
    if let Err(error) = std::fs::rename(previous.join(&kept.id), skins.join(&kept.id)) {
        std::fs::rename(previous.join(&skin.id), skins.join(&skin.id))?;
        return Err(error);
    }
    let was = ledger
        .received
        .entry(skin.described.id.clone())
        .or_default();
    was.previous.clone_from(&skin.id);
    was.left = (kept.version() < skin.version()).then(|| skin.version());
    ledger.write(skins)?;
    Ok(kept.id)
}

#[cfg(test)]
mod tests;
