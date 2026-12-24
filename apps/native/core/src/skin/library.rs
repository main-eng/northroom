//! Northroom's themes online (ADR-0027): a signed list, and files named by what they hold, on a
//! static site. The picker shows what the list has; a theme is downloaded when the person picks
//! it, and one they have is brought up to date when the list has another version of it, with
//! their changes to it kept (`settings::appearance::changes`).
//!
//! The list is asked for as Settings ▸ Appearance opens, and as the window comes forward while a
//! theme from the library is on this computer: at most once a day either way. A request says
//! nothing of the person or the computer. Nothing is asked for at all while the library has no
//! key, which it has none of until it opens.
//!
//! What a list says is checked against `KEY` and what a file holds against the list, so whoever
//! serves them can hold a theme back but not change one.

use crate::theme::Mode;
use crate::transport::{Reply, Request};
use crate::update::signature;
#[cfg(not(test))]
use crate::Relock;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(not(test))]
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Where the library is: on `northroom.com`, since an installed app can't be told another
/// (ADR-0006).
#[cfg(not(test))]
const ADDRESS: &str = "https://themes.northroom.com";
/// The minisign key its list is signed with, its own and not the app's.
#[cfg(not(test))]
const KEY: &str = "";
/// The file that holds the list: the first line its signature, the rest JSON (`List`).
const LIST: &str = "list";
/// The file beside it that says when the list last came, in seconds since 1970, so an app started
/// many times a day still asks once.
const CAME: &str = "came";
/// Files are never changed, so they can be kept for good wherever they pass.
const FILES: &str = "files";
/// The parts of a theme this version draws. A theme that needs more is not shown.
const DRAWS: u32 = 1;
const ASKED_EACH: Duration = Duration::from_secs(24 * 60 * 60);
/// After one that failed, as with no network.
const ASKED_AGAIN: Duration = Duration::from_secs(5 * 60);
/// So many previews are fetched at once, and the newest asked for wait first: the rest were
/// scrolled past.
const PREVIEWS_AT_ONCE: usize = 6;
const PREVIEWS_WAIT: usize = 60;
const MOST_PREVIEW: u64 = 1024 * 1024;

/// What the library has.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct List {
    /// Rises with each list, so an old one can't be served in the place of a newer.
    pub serial: u64,
    pub themes: Vec<Entry>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub version: u64,
    /// What it takes to draw it (`DRAWS`).
    pub needs: u32,
    pub name: String,
    pub collection: String,
    pub keywords: String,
    pub light: Side,
    pub dark: Side,
    /// Its `.nrtheme` file: the SHA-256 it is named by, and its length.
    pub file: String,
    pub bytes: u64,
    /// What the theme is made of (`share::Parcel::content`), to tell it in another's hands.
    pub content: String,
}

/// One mode of a theme, for its tile.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Side {
    pub background: String,
    pub foreground: String,
    pub accent: String,
    /// The small picture of it, by its SHA-256.
    pub preview: String,
}

impl Entry {
    pub fn side(&self, mode: Mode) -> &Side {
        match mode {
            Mode::Light => &self.light,
            Mode::Dark => &self.dark,
        }
    }

    fn is_sound(&self) -> bool {
        let sides = [&self.light, &self.dark];
        self.needs <= DRAWS
            && !self.id.is_empty()
            && !self.name.trim().is_empty()
            && !super::is_named_by_the_app(&self.id)
            && (1..=super::INSTALL_MOST_BYTES).contains(&self.bytes)
            && is_digest(&self.file)
            && sides.iter().all(|side| is_digest(&side.preview))
    }
}

fn is_digest(name: &str) -> bool {
    name.len() == 64
        && name
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// `text`, as the site has it: a line of signature, then the list it signs.
fn read(text: &str, key: &str) -> Result<List, String> {
    let (signed, list) = text.split_once('\n').ok_or("the list is cut short")?;
    signature::check_text(list.as_bytes(), signed, key).map_err(|why| format!("{why:?}"))?;
    let mut list: List = serde_json::from_str(list).map_err(|error| error.to_string())?;
    list.themes.retain(Entry::is_sound);
    Ok(list)
}

/// Where a library is, and where this computer keeps what it read of it.
#[derive(Clone, Debug)]
pub struct Home {
    pub address: String,
    pub key: String,
    pub kept: PathBuf,
}

impl Home {
    /// The app's own library, once it has opened, or a check's (`launch::Launch::library`).
    #[cfg(not(test))]
    fn of_the_app() -> Option<Self> {
        let launch = crate::launch::get();
        let (address, key) = match &launch.library {
            Some((address, key)) => (address.as_str(), key.as_str()),
            None if launch.unattended || KEY.is_empty() => return None,
            None => (ADDRESS, KEY),
        };
        Some(Self {
            address: address.to_owned(),
            key: key.to_owned(),
            kept: crate::paths::get().caches.join("Theme library"),
        })
    }

    fn file(&self, digest: &str) -> PathBuf {
        self.kept.join(digest)
    }

    fn get(&self, path: &str, into: Option<PathBuf>) -> Request {
        crate::transport::get(format!("{}/{path}", self.address), Vec::new(), into)
    }
}

/// What a request asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    List,
    Theme { id: String, partial: PathBuf },
    Preview { digest: String, partial: PathBuf },
}

/// What an answer leaves to do, for whoever holds no lock.
#[derive(Debug, PartialEq, Eq)]
enum News {
    Nothing,
    /// The list came, the same as before or another.
    Listed,
    /// A preview came.
    Shown,
    /// The theme `id` is in the file at the path.
    Theme(String, u64, PathBuf),
    Failed(String, String),
}

#[derive(Debug, Default)]
pub struct Library {
    home: Option<Home>,
    list: Arc<List>,
    /// When the list was last asked for, and whether it came.
    asked: Option<(SystemTime, bool)>,
    outgoing: VecDeque<Step>,
    /// The themes being fetched, by id.
    getting: HashSet<String>,
    /// The previews to fetch, the last asked for last, and those being fetched.
    wanted: Vec<String>,
    fetching: HashSet<String>,
    /// Those on this computer, and those that would not come this time.
    here: HashSet<String>,
    missing: HashSet<String>,
}

impl Library {
    /// The library at `home` as this computer last read it.
    pub fn open(home: Home) -> Self {
        let list = std::fs::read_to_string(home.kept.join(LIST))
            .ok()
            .and_then(|text| read(&text, &home.key).ok());
        // When it came says nothing of a list that is not here.
        let came = list.as_ref().and_then(|_| {
            let kept = std::fs::read_to_string(home.kept.join(CAME)).ok()?;
            UNIX_EPOCH.checked_add(Duration::from_secs(kept.trim().parse().ok()?))
        });
        let here = std::fs::read_dir(&home.kept)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| is_digest(name))
            .collect();
        Self {
            home: Some(home),
            list: Arc::new(list.unwrap_or_default()),
            asked: came.map(|at| (at, true)),
            here,
            ..Self::default()
        }
    }

    /// Asks for the list, unless it was asked for lately. Whether there is something to send.
    fn look(&mut self, now: SystemTime) -> bool {
        // A clock set back since says nothing of how long ago it was.
        let lately = self.asked.is_some_and(|(at, came)| {
            let wait = if came { ASKED_EACH } else { ASKED_AGAIN };
            now.duration_since(at).is_ok_and(|ago| ago < wait)
        });
        if self.home.is_none() || lately {
            return false;
        }
        self.asked = Some((now, true));
        self.outgoing.push_back(Step::List);
        true
    }

    fn entry(&self, id: &str) -> Option<&Entry> {
        self.list.themes.iter().find(|entry| entry.id == id)
    }

    /// Fetches the theme `id`. Whether it has one.
    fn get(&mut self, id: &str) -> bool {
        let Some(home) = self.home.clone().filter(|_| self.entry(id).is_some()) else {
            return false;
        };
        if self.getting.insert(id.to_owned()) {
            let partial = home.kept.join(format!("{}.part", super::new_id()));
            self.outgoing.push_back(Step::Theme {
                id: id.to_owned(),
                partial,
            });
        }
        true
    }

    /// The preview `digest`, or nothing until it has come. Whether it was asked for just now.
    fn preview(&mut self, digest: &str) -> (Option<PathBuf>, bool) {
        let Some(home) = &self.home else {
            return (None, false);
        };
        if self.here.contains(digest) {
            return (Some(home.file(digest)), false);
        }
        let asked = self.fetching.contains(digest)
            || self.missing.contains(digest)
            || self.wanted.iter().any(|each| each == digest);
        if asked || !is_digest(digest) {
            return (None, false);
        }
        if self.wanted.len() == PREVIEWS_WAIT {
            self.wanted.remove(0);
        }
        self.wanted.push(digest.to_owned());
        (None, true)
    }

    fn next_request(&mut self) -> Option<(Step, Request)> {
        let home = self.home.as_ref()?;
        let step = match self.outgoing.pop_front() {
            Some(step) => step,
            None if self.fetching.len() < PREVIEWS_AT_ONCE => {
                let digest = self.wanted.pop()?;
                self.fetching.insert(digest.clone());
                let partial = home.kept.join(format!("{}.part", super::new_id()));
                Step::Preview { digest, partial }
            }
            None => return None,
        };
        let request = match &step {
            Step::List => home.get(LIST, None),
            Step::Theme { id, partial } => {
                let (file, bytes) = self
                    .entry(id)
                    .map_or(("", 0), |entry| (entry.file.as_str(), entry.bytes));
                home.get(&format!("{FILES}/{file}"), Some(partial.clone()))
                    .at_most(bytes)
            }
            Step::Preview { digest, partial } => home
                .get(&format!("{FILES}/{digest}"), Some(partial.clone()))
                .at_most(MOST_PREVIEW),
        };
        if let Err(error) = std::fs::create_dir_all(&home.kept) {
            eprintln!("the theme library has no place to keep: {error}");
        }
        Some((step, request))
    }

    fn answered(&mut self, step: Step, reply: &Reply) -> News {
        match step {
            Step::List => self.list_came(reply),
            Step::Theme { id, partial } => {
                self.getting.remove(&id);
                let Some(entry) = self.entry(&id) else {
                    return News::Nothing;
                };
                match came(reply, &partial, &entry.file, entry.bytes) {
                    Ok(()) => News::Theme(id, entry.version, partial),
                    Err(why) => News::Failed(id, why),
                }
            }
            Step::Preview { digest, partial } => {
                self.fetching.remove(&digest);
                let home = self.home.as_ref().expect("it was asked of one");
                let kept = came(reply, &partial, &digest, MOST_PREVIEW).and_then(|()| {
                    std::fs::rename(&partial, home.file(&digest)).map_err(|e| e.to_string())
                });
                if let Err(why) = kept {
                    let _ = std::fs::remove_file(&partial);
                    eprintln!("a theme's preview did not come: {why}");
                    self.missing.insert(digest);
                    return News::Nothing;
                }
                self.here.insert(digest);
                News::Shown
            }
        }
    }

    fn list_came(&mut self, reply: &Reply) -> News {
        let home = self.home.as_ref().expect("it was asked of one");
        let read = match reply.status {
            200 if reply.failure.is_empty() => read(&reply.body, &home.key),
            status => Err(format!("{status} {}", reply.failure)),
        };
        let list = match read {
            Ok(list) if list.serial >= self.list.serial => list,
            Ok(list) => {
                eprintln!("the theme library has an older list, {}", list.serial);
                return News::Nothing;
            }
            Err(why) => {
                eprintln!("the theme library's list was not taken: {why}");
                if let Some((_, came)) = &mut self.asked {
                    *came = false;
                }
                return News::Nothing;
            }
        };
        self.missing.clear();
        if list == *self.list {
            self.keep_when_it_came();
            return News::Listed;
        }
        match super::write_whole(&home.kept.join(LIST), reply.body.as_bytes()) {
            Ok(()) => self.keep_when_it_came(),
            Err(error) => eprintln!("the theme library's list was not kept: {error}"),
        }
        self.list = Arc::new(list);
        self.forget_previews();
        News::Listed
    }

    /// Keeps when the list that just came was asked for, for the next start.
    fn keep_when_it_came(&self) {
        let (Some(home), Some((at, _))) = (&self.home, self.asked) else {
            return;
        };
        let seconds = at.duration_since(UNIX_EPOCH).map_or(0, |at| at.as_secs());
        let kept = super::write_whole(&home.kept.join(CAME), seconds.to_string().as_bytes());
        if let Err(error) = kept {
            eprintln!("when the theme library's list came was not kept: {error}");
        }
    }

    /// Lets go of the previews the list no longer names.
    fn forget_previews(&mut self) {
        let Some(home) = &self.home else { return };
        let named: HashSet<&str> = self
            .list
            .themes
            .iter()
            .flat_map(|entry| [&entry.light, &entry.dark])
            .map(|side| side.preview.as_str())
            .collect();
        self.here.retain(|digest| {
            let stays = named.contains(digest.as_str());
            if !stays {
                let _ = std::fs::remove_file(home.file(digest));
            }
            stays
        });
    }
}

/// Whether the file at `partial` came whole and is the one named `digest`, of `most` bytes at
/// most. One that is not is taken away.
fn came(reply: &Reply, partial: &Path, digest: &str, most: u64) -> Result<(), String> {
    let checked = || {
        if !reply.failure.is_empty() || reply.status != 200 {
            return Err(match reply.failure.as_str() {
                "" => format!("the library answered {}", reply.status),
                failure => failure.to_owned(),
            });
        }
        let bytes = super::file_at_most(partial, most).ok_or("the file is not the one listed")?;
        let is: String = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        (is == digest)
            .then_some(())
            .ok_or_else(|| "the file is not the one listed".to_owned())
    };
    checked().inspect_err(|_| {
        let _ = std::fs::remove_file(partial);
    })
}

// --- The app's one library -------------------------------------------------------------------

/// The settings ask it of themes with their own lock held, so nothing `action` does may touch
/// them.
#[cfg(not(test))]
fn with<T>(action: impl FnOnce(&mut Library) -> T) -> T {
    static LIBRARY: Mutex<Option<Library>> = Mutex::new(None);
    action(
        LIBRARY
            .relock()
            .get_or_insert_with(|| Home::of_the_app().map_or_else(Library::default, Library::open)),
    )
}

/// Each test has a library of its own.
#[cfg(test)]
fn with<T>(action: impl FnOnce(&mut Library) -> T) -> T {
    thread_local! {
        static LIBRARY: std::cell::RefCell<Library> = std::cell::RefCell::default();
    }
    LIBRARY.with_borrow_mut(action)
}

/// The list as it was last read.
pub fn list() -> Arc<List> {
    with(|library| library.list.clone())
}

pub fn entry(id: &str) -> Option<Entry> {
    with(|library| library.entry(id).cloned())
}

/// Whether there is a library to ask at all.
pub fn is_open() -> bool {
    with(|library| library.home.is_some())
}

/// Settings ▸ Appearance opened, or the window came forward while a theme of the library's is
/// here: the list is asked for unless it was lately.
pub fn look() {
    if with(|library| library.look(SystemTime::now())) {
        crate::transport::wake();
    }
}

/// Fetches the theme `id`, which `ffi::theme_came` takes in. Whether the library has it.
pub(crate) fn get(id: &str) -> bool {
    let has = with(|library| library.get(id));
    if has {
        crate::transport::wake();
    }
    has
}

/// The small picture `digest` of a tile in sight; it is fetched if it is not here yet.
pub fn preview(digest: &str) -> Option<PathBuf> {
    let (path, asked) = with(|library| library.preview(digest));
    if asked {
        crate::transport::wake();
    }
    path
}

pub(crate) fn next_request() -> Option<(Step, Request)> {
    with(Library::next_request)
}

pub(crate) fn answered(step: Step, reply: &Reply) {
    match with(|library| library.answered(step, reply)) {
        News::Nothing => {}
        News::Listed => {
            crate::ffi::bring_themes_up_to_date();
            crate::notify_changed();
        }
        News::Shown => crate::notify_changed(),
        News::Theme(id, version, file) => {
            crate::ffi::theme_came(&id, version, &file);
            let _ = std::fs::remove_file(&file);
            crate::notify_changed();
        }
        News::Failed(id, why) => {
            crate::ffi::theme_did_not_come(&id, why);
            crate::notify_changed();
        }
    }
}

#[cfg(test)]
pub(crate) mod tests;
