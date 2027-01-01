//! The rules by which another computer's drive is kept here, on the folder it is kept in and a
//! list of what to ask of that computer (`super`).

mod arranging;

use arranging::{Arranging, Trashed};

use crate::remote::devices::write_private;
use crate::remote::folders::{Listed, LISTED_MOST};
use crate::remote::logs::unpacked;
use crate::remote::protocol::{Ask, Stamp};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// The other computer's drive, in the folder kept of that computer; its files from outside its
/// drive, which a conversation names; and what is on its way.
const DRIVE: &str = "drive";
const OUTSIDE: &str = "files";
const COMING: &str = "coming";
/// What was put in the trash here since the app started, to be put back from.
const TRASHED: &str = "trashed";
/// What was made or changed here, never got there, and has no place in the drive any more, until
/// it is let go of (`State::left_over`).
pub const UNSENT: &str = "unsent";
/// What is known of them (`Ledger`).
const LEDGER: &str = "drive.json";
/// How much of a file is asked for at a time; what the other computer sends at most.
const PIECE_BYTES: usize = 1024 * 1024;
/// The largest file copied here.
const TAKEN_MOST_BYTES: u64 = 512 * 1024 * 1024;
/// The largest file written there; what it takes at most.
const SENT_MOST_BYTES: u64 = 64 * 1024 * 1024;
/// How much is on its way there at once, unless one file is more: it is held here meanwhile.
const GOING_MOST_BYTES: u64 = 32 * 1024 * 1024;
/// The longest file that is copied again whenever it changes there; a longer one is only while
/// it is open here, and else stands in again until it is next opened.
const FOLLOWED_MOST_BYTES: u64 = 1024 * 1024;
/// How long a file that was just copied is left before it is copied again: one that is written
/// all the while is not copied all the while.
const RESTS_FOR: Duration = Duration::from_millis(500);
/// How often a file that changes as it is read is begun again before it is taken as it comes.
const BEGUN_AGAIN_MOST: u32 = 2;
/// The most folders kept as they are there for a conversation that names files in them
/// (`State::look_in`), the ones used last.
const LOOKED_IN_MOST: usize = 8;
/// How long something that a folder's listing does not say yet is left here: a newer listing says it,
/// or that it has gone, well within it.
const LEARNED_FOR: Duration = Duration::from_secs(2);
/// How long what was looked for and is not there is taken not to be.
const NOT_THERE_FOR: Duration = Duration::from_secs(5);
/// The most a listing says once it is unpacked.
const LISTING_MOST_BYTES: u64 = 64 * 1024 * 1024;
/// The longest name a file may have, in bytes, on the systems this runs on.
const NAME_MOST_BYTES: usize = 255;

/// A file that was the same on both sides, by its stamp on each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Matched {
    here: Stamp,
    there: Stamp,
}

/// What is known of the other computer's drive from one run to the next, by paths there.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Ledger {
    /// The drive's own folder there.
    at: Option<String>,
    files: BTreeMap<String, Matched>,
    /// The folders that were there: one that is here and not among them was made here.
    folders: BTreeSet<String>,
    /// The files and folders made here that are not there yet.
    #[serde(default)]
    made: BTreeSet<String>,
    /// The changes made here that it is not known to have made, in order.
    #[serde(default)]
    arranging: Vec<Arranging>,
    /// What waits in the trash here and holds something that never got there, by its name in it.
    #[serde(default)]
    only_in_trash: BTreeSet<String>,
}

/// `there` without what a Windows computer resolves its paths with. It says where its drive is that
/// way, and what works there names a file as people do.
fn unresolved(there: &str) -> &str {
    there.strip_prefix("//?/").unwrap_or(there)
}

/// What stands at a path here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Here {
    Nothing,
    Folder,
    /// A stand-in for a file that is not copied yet.
    Away(Stamp),
    File(Stamp),
    /// A link, or something else the drive makes none of.
    Other,
}

impl Here {
    fn at(path: &Path) -> Self {
        let Ok(details) = std::fs::symlink_metadata(path) else {
            return Self::Nothing;
        };
        if details.is_dir() {
            return Self::Folder;
        }
        match Stamp::of_details(&details) {
            Some(stamp) if is_stand_in(&details) => Self::Away(stamp),
            Some(stamp) => Self::File(stamp),
            None => Self::Other,
        }
    }
}

/// Whether `details` are a stand-in's: a file its owner may not read.
#[cfg(unix)]
pub fn is_stand_in(details: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    details.is_file() && details.permissions().mode() & 0o400 == 0
}

/// Windows keeps no such files from their owner, and has a mark for a file that is elsewhere. One a
/// program wrote to keeps the mark, and is a file by what it holds: a stand-in there is empty.
#[cfg(windows)]
const OFFLINE: u32 = 0x1000;

#[cfg(windows)]
pub fn is_stand_in(details: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    details.is_file() && details.len() == 0 && details.file_attributes() & OFFLINE != 0
}

#[cfg(unix)]
fn allow(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

/// Makes the folder `path`, which only the person can enter: what is in it may be private on the
/// computer it is from.
fn make_private(path: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(path)?;
    #[cfg(unix)]
    allow(path, 0o700)?;
    Ok(())
}

fn written_at(stamp: Stamp) -> std::time::SystemTime {
    std::time::UNIX_EPOCH + std::time::Duration::from_millis(stamp.changed)
}

/// Makes `path` stand in for a file of `stamp`, or gives the one there that stamp. It takes no
/// room, and keeps being the same file once it is filled (`fill`), so what shows it stays on it.
#[cfg(unix)]
pub fn stand_in(path: &Path, stamp: Stamp) -> std::io::Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    if path.exists() {
        allow(path, 0o200)?;
    }
    // A new one can't be read from the moment it is there: whoever looked then would take it for
    // an empty file, or one of zeros.
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o000)
        .open(path)?;
    file.set_len(stamp.size)?;
    file.set_modified(written_at(stamp))?;
    allow(path, 0)
}

#[cfg(windows)]
pub fn stand_in(path: &Path, stamp: Stamp) -> std::io::Result<()> {
    use std::os::windows::fs::OpenOptionsExt;
    // Only a new file is given the mark: one emptied in its place would pass for an empty file.
    if path.symlink_metadata().is_ok() {
        std::fs::remove_file(path)?;
    }
    let file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .attributes(OFFLINE)
        .open(path)?;
    file.set_modified(written_at(stamp))
}

/// Gives the file at `to` what `part` holds, and `stamp`'s date. One that is there keeps being
/// the same file, and can be read only once it is whole. Returns the stamp it has by that, whatever
/// is written to it after.
fn fill(part: &Path, to: &Path, stamp: Stamp) -> std::io::Result<Stamp> {
    let filled = |file: &std::fs::File| {
        file.set_modified(written_at(stamp))?;
        let stamp = Stamp::of_details(&file.metadata()?);
        stamp.ok_or_else(|| std::io::Error::other("not a file"))
    };
    if !to.exists() || cfg!(windows) {
        let saved = filled(&std::fs::File::options().write(true).open(part)?)?;
        std::fs::rename(part, to)?;
        return Ok(saved);
    }
    #[cfg(unix)]
    allow(to, 0o200)?;
    let mut over = std::fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(to)?;
    std::io::copy(&mut std::fs::File::open(part)?, &mut over)?;
    let saved = filled(&over)?;
    #[cfg(unix)]
    allow(to, 0o600)?;
    std::fs::remove_file(part)?;
    Ok(saved)
}

/// Whether `name` is one name in a folder, and so safe as a name here.
fn plain(name: &str) -> bool {
    let is_one = !name.is_empty() && name != "." && name != "..";
    is_one && !name.contains(['/', '\\', '\0']) && (cfg!(not(windows)) || is_held_by_windows(name))
}

/// Whether Windows can have a file called `name`. It takes `notes 10:30.md` for a part of a file
/// called `notes 10`, and `aux.md` for a device.
fn is_held_by_windows(name: &str) -> bool {
    crate::skin::share::plain_name(name) == name
}

/// What follows `folder` in `path`, when `path` is it or in it.
fn below<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let rest = path.strip_prefix(folder)?;
    (rest.is_empty() || rest.starts_with('/')).then_some(rest)
}

fn within(path: &str, folder: &str) -> bool {
    below(path, folder).is_some()
}

fn name_of(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// The name for the file `here` that says it is the one from `computer`, no longer than one may
/// be with a number after it.
fn name_aside(here: &Path, computer: &str) -> String {
    let stem = here.file_stem().unwrap_or_default().to_string_lossy();
    let extension = here.extension().map(std::ffi::OsStr::to_string_lossy);
    let mut ending = format!(" ({})", computer.replace(['/', '\\', ':'], "-"));
    ending.extend(extension.map(|extension| format!(".{extension}")));
    let room = NAME_MOST_BYTES.saturating_sub(ending.len() + " 1000".len());
    let fits = (0..=stem.len().min(room)).rev();
    let end = fits.into_iter().find(|end| stem.is_char_boundary(*end));
    format!("{}{ending}", &stem[..end.unwrap_or(0)])
}

/// Whether two names lead to one file.
#[cfg(unix)]
fn is_same(one: &Path, other: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let file = |path: &Path| {
        let details = std::fs::symlink_metadata(path).ok()?;
        Some((details.dev(), details.ino()))
    };
    file(one).is_some_and(|one| file(other) == Some(one))
}

#[cfg(windows)]
fn is_same(one: &Path, other: &Path) -> bool {
    name_of(one).to_lowercase() == name_of(other).to_lowercase()
}

/// The name of the file or folder in `folder` that `name` leads to when it is another: on a Mac or
/// Windows, names that differ in their capitals only, or in how an accent is written, are one.
fn name_taken(folder: &Path, name: &str) -> Option<String> {
    let path = folder.join(name);
    path.symlink_metadata().ok()?;
    let mut names = names_in(folder);
    if names.contains(name) {
        return None;
    }
    names.retain(|other| is_same(&folder.join(other), &path));
    names.into_iter().next()
}

fn is_taken(here: &Path) -> bool {
    let folder = here.parent();
    folder.is_some_and(|folder| name_taken(folder, &name_of(here)).is_some())
}

fn joined(folder: &str, name: &str) -> String {
    format!("{}/{name}", folder.trim_end_matches('/'))
}

/// Where the other computer's paths are here, and the other way round.
#[derive(Clone, Debug)]
pub struct Places {
    pub keeps_in: PathBuf,
    /// The drive's own folder there, once that computer said it.
    pub at: Option<String>,
}

impl Places {
    /// The drive's own folder here.
    pub fn drive(&self) -> PathBuf {
        self.keeps_in.join(DRIVE)
    }

    /// Where the file or folder at `there`, a path from that computer's root, is here. `None`
    /// until that computer said where its drive is: what is in it can't be told from the rest.
    pub fn here(&self, there: &str) -> Option<PathBuf> {
        let at = self.at.as_deref()?.trim_end_matches('/');
        let inside = unresolved(there).strip_prefix(unresolved(at));
        let inside = inside.filter(|rest| rest.is_empty() || rest.starts_with('/'));
        let (folder, rest) = match inside {
            Some(rest) => (DRIVE, rest),
            None => (OUTSIDE, there.strip_prefix('/')?),
        };
        let mut names = rest.split('/').filter(|name| !name.is_empty());
        let start = self.keeps_in.join(folder);
        names.try_fold(start, |path, name| plain(name).then(|| path.join(name)))
    }

    /// Where what is `here` waits once it is in the trash.
    pub fn trashed(&self, here: &Path) -> std::io::Result<PathBuf> {
        let folder = self.keeps_in.join(TRASHED);
        std::fs::create_dir_all(&folder)?;
        Ok(vacant(&folder.join(here.file_name().unwrap_or_default())))
    }

    /// The path on the other computer of what is `here`; `None` for a path that is not kept of
    /// it, and for all of its drive until it said where that is.
    pub fn there(&self, here: &Path) -> Option<String> {
        let names = here.strip_prefix(&self.keeps_in).ok()?;
        let mut names = names.components().map(|name| name.as_os_str().to_str());
        let start = match names.next()?? {
            DRIVE => self.at.clone()?,
            OUTSIDE => String::new(),
            _ => return None,
        };
        let there = names.try_fold(start, |path, name| Some(joined(&path, name?)))?;
        (!there.is_empty()).then_some(there)
    }
}

/// A file on its way here.
struct Coming {
    /// Its stamp there when its first piece was read.
    there: Option<Stamp>,
    part: PathBuf,
    /// The byte the next piece starts at.
    next: u64,
    /// Asked for on the link there is.
    said: bool,
    /// Only its stamp was asked for so far.
    looks: bool,
    again: u32,
}

impl Coming {
    /// Adds `data`, the next piece of a file of `size` bytes. How many bytes it was.
    fn add(&mut self, size: u64, data: &str) -> std::io::Result<usize> {
        if size > TAKEN_MOST_BYTES {
            return Err(std::io::Error::other("it is too large to be copied"));
        }
        let bytes = crate::remote::bytes::read(data)
            .ok_or_else(|| std::io::Error::other("a piece of it is no bytes"))?;
        add(&self.part, self.next, &bytes)?;
        self.next += bytes.len() as u64;
        Ok(bytes.len())
    }
}

pub struct State {
    pub places: Places,
    /// This computer's name, for a file from here that stands beside the one from there.
    computer: String,
    ledger: Ledger,
    /// The ledger changed since it was saved.
    unsaved: bool,
    /// The link is open to a computer that takes `folders`.
    linked: bool,
    /// The folders the window shows, those a conversation names files in, and all of them: what
    /// is in them is kept here as it is there. By their paths there; the drive's own is the
    /// empty name.
    shown: Vec<String>,
    looked_in: Vec<String>,
    in_view: Vec<String>,
    /// The files and folders looked for by their names, until the other computer answers, and
    /// those that were not there, since when.
    looked_for: HashSet<String>,
    not_there: HashMap<String, Instant>,
    /// The files open here.
    open: HashSet<String>,
    /// When each file copied lately was.
    came_at: HashMap<String, Instant>,
    /// When what no listing says yet was learned to be there (`learn`), by its path there.
    learned: HashMap<String, Instant>,
    /// What each folder in view holds there, as last said on this link.
    listed: HashMap<String, Vec<Listed>>,
    coming: HashMap<String, Coming>,
    parts: u64,
    /// The files on their way there, by the stamp they were read with.
    going: HashMap<String, Stamp>,
    /// The files to go there once there is room (`GOING_MOST_BYTES`).
    to_go: BTreeSet<String>,
    /// The files that could not be written there, by the stamp they have here: they are not
    /// tried again until they change.
    not_sent: HashMap<String, Stamp>,
    /// The folders made here that could not be made there, on this link.
    not_made: BTreeSet<String>,
    /// The files to be copied here once what waits is made there (`arranging`).
    to_take: BTreeSet<String>,
    /// The files that could not be copied here, and those from outside the drive that were looked
    /// at, on this link.
    pub not_read: HashSet<String>,
    looked_at: HashSet<String>,
    trashed: HashMap<PathBuf, Trashed>,
    /// How many changes and writes were asked for on this link, and how many of them what was
    /// last said of the folders in view is of after (`Tell::Listed`): until that is all, what
    /// was said is of before, and nothing is made here as it says.
    asked: u64,
    listed_after: u64,
    /// What to ask, in order, and whether something here changed.
    pub asks: Vec<Ask>,
    pub changed: bool,
    /// A file arrived on one side or the other: its folder is to be looked at again, which
    /// passed it over while it was on its way.
    pub arrived: bool,
    /// What was made here, never got there and has no place here any more: it is to be put where
    /// the person finds it.
    pub left_over: Vec<PathBuf>,
}

impl State {
    pub fn open(keeps_in: PathBuf, computer: String) -> Self {
        if let Err(failed) = make_private(&keeps_in) {
            eprintln!("computers\tthe folder kept of a computer is not private: {failed}");
        }
        // As the drive open in the window names what is in it.
        let keeps_in = keeps_in.canonicalize().unwrap_or(keeps_in);
        let ledger = std::fs::read(keeps_in.join(LEDGER)).map_or_else(
            |_| Ledger::default(),
            |bytes| {
                serde_json::from_slice(&bytes).unwrap_or_else(|_| Ledger {
                    // What is in the trash can't be told from what is only there.
                    only_in_trash: names_in(&keeps_in.join(TRASHED)).into_iter().collect(),
                    ..Ledger::default()
                })
            },
        );
        let places = Places {
            keeps_in,
            at: ledger.at.clone(),
        };
        let made = std::fs::create_dir_all(places.drive());
        if let Err(failed) = made {
            eprintln!("computers\tthe folder for a computer's drive was not made: {failed}");
        }
        let mut state = Self {
            places,
            computer,
            ledger,
            unsaved: false,
            linked: false,
            shown: Vec::new(),
            looked_in: Vec::new(),
            in_view: vec![String::new()],
            looked_for: HashSet::new(),
            not_there: HashMap::new(),
            open: HashSet::new(),
            came_at: HashMap::new(),
            learned: HashMap::new(),
            listed: HashMap::new(),
            coming: HashMap::new(),
            parts: 0,
            going: HashMap::new(),
            to_go: BTreeSet::new(),
            not_sent: HashMap::new(),
            not_made: BTreeSet::new(),
            to_take: BTreeSet::new(),
            not_read: HashSet::new(),
            looked_at: HashSet::new(),
            trashed: HashMap::new(),
            asked: 0,
            listed_after: 0,
            asks: Vec::new(),
            changed: false,
            arrived: false,
            left_over: Vec::new(),
        };
        state.empty_trash();
        let _ = std::fs::remove_dir_all(state.places.keeps_in.join(COMING));
        // From before, too: it was not let go of yet.
        let unsent = state.places.keeps_in.join(UNSENT);
        let left = names_in(&unsent).into_iter();
        state.left_over = left.map(|name| unsent.join(name)).collect();
        state
    }

    /// Empties the trash here, but for what never got there, which is left over.
    fn empty_trash(&mut self) {
        let trashed = self.places.keeps_in.join(TRASHED);
        let mut left = Vec::new();
        for name in std::mem::take(&mut self.ledger.only_in_trash) {
            self.unsaved = true;
            if !self.leave_over(&trashed.join(&name), &name) {
                left.push(name);
            }
        }
        self.trashed.clear();
        if left.is_empty() {
            let _ = std::fs::remove_dir_all(trashed);
        }
        self.ledger.only_in_trash.extend(left);
    }

    /// What is `here` goes out of the way, under `name`, to be put where the person finds it.
    /// False when it is still here.
    fn leave_over(&mut self, here: &Path, name: &str) -> bool {
        let unsent = self.places.keeps_in.join(UNSENT);
        let kept = vacant(&unsent.join(name));
        let moved = std::fs::create_dir_all(&unsent).and_then(|()| std::fs::rename(here, &kept));
        if moved.is_ok() {
            self.left_over.push(kept);
        }
        self.did(moved, here);
        here.symlink_metadata().is_err()
    }

    /// Nothing is kept of the computer any more, but for what was made here and never got there,
    /// which is left over.
    pub fn forget(&mut self) {
        self.linked = false;
        if let Some(at) = self.places.at.clone() {
            self.clear_out(&at, &self.places.drive());
        }
        self.clear_out("", &self.places.keeps_in.join(OUTSIDE));
        self.empty_trash();
        self.unsaved = false;
    }

    /// Removes the folder `here`, which was `there`; what in it never got there is left over.
    fn clear_out(&mut self, there: &str, here: &Path) {
        self.remove_matched(there, here);
        if self.holds_unsent(there, here) {
            let name = there.rsplit('/').next().filter(|name| plain(name));
            self.leave_over(here, name.unwrap_or(DRIVE));
        }
        // What was not moved out of the way stays: nothing is known to be of no use.
        if !self.holds_unsent(there, here) {
            let _ = std::fs::remove_dir_all(here);
        }
    }

    /// Saves what is known, if that changed.
    pub fn keep(&mut self) {
        // Nothing is kept of a computer that was forgotten.
        if !std::mem::take(&mut self.unsaved) || !self.places.keeps_in.is_dir() {
            return;
        }
        let saved = serde_json::to_vec(&self.ledger)
            .map_err(std::io::Error::other)
            .and_then(|bytes| write_private(&self.places.keeps_in.join(LEDGER), &bytes));
        if let Err(failed) = saved {
            eprintln!("computers\twhat is here of a computer's drive was not kept: {failed}");
        }
    }

    // MARK: The link

    /// The link is open: what is in view, what was on its way and what was asked for is said
    /// again, and what was saved here meanwhile goes there.
    pub fn link_came(&mut self) {
        self.linked = true;
        self.changed = true;
        self.not_read.clear();
        self.not_made.clear();
        self.looked_at.clear();
        self.asks.push(Ask::Folders {
            folders: self.in_view.clone(),
        });
        self.say_arranging();
        self.say_coming();
        for path in self.ledger.made.clone() {
            self.goes_there(path);
        }
        self.to_go.extend(self.ledger.files.keys().cloned());
        self.send_waiting();
    }

    /// Sends the files that waited for room, as far as there is, and those of them that are as
    /// they are there no longer wait.
    fn send_waiting(&mut self) {
        while let Some(there) = self.to_go.pop_first() {
            let matched = self.ledger.files.get(&there).copied();
            match self.here(&there) {
                Some(Here::File(saved)) if matched.is_none_or(|one| one.here != saved) => {
                    self.send(&there, saved, matched.map(|one| one.there));
                    if self.to_go.contains(&there) {
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    /// The link went, with whatever was on its way.
    pub fn link_went(&mut self) {
        self.linked = false;
        (self.asked, self.listed_after) = (0, 0);
        self.looked_for.clear();
        self.not_there.clear();
        self.listed.clear();
        self.going.clear();
        self.to_go.clear();
        self.asks.clear();
        for coming in self.coming.values_mut() {
            coming.said = false;
        }
        for arranging in &mut self.ledger.arranging {
            arranging.said = false;
        }
    }

    fn here(&self, there: &str) -> Option<Here> {
        self.places.here(there).map(|path| Here::at(&path))
    }

    // MARK: Folders

    /// The folders in view are `folders`, and the files open here `files`, by their paths here.
    pub fn view(&mut self, folders: &[PathBuf], files: &[PathBuf]) {
        self.open = files
            .iter()
            .filter_map(|file| self.places.there(file))
            .collect();
        let drive = self.places.drive();
        self.shown = folders
            .iter()
            .filter(|folder| **folder != drive)
            .filter_map(|folder| self.places.there(folder))
            .collect();
        self.view_folders();
    }

    /// The files open here that are there too, by their paths there: copied from there or sent, or
    /// known of and not copied yet.
    pub fn open_there(&self) -> HashSet<String> {
        let is_there = |there: &&String| {
            self.ledger.files.contains_key(*there)
                || matches!(self.here(there), Some(Here::Away(_)))
        };
        self.open.iter().filter(is_there).cloned().collect()
    }

    /// What is in the folder `here` is to be as it is there from now on: a conversation names
    /// files in it.
    pub fn look_in(&mut self, here: &Path) {
        let Some(there) = self.places.there(here) else {
            return;
        };
        self.looked_in.retain(|folder| *folder != there);
        self.looked_in.push(there);
        let over = self.looked_in.len().saturating_sub(LOOKED_IN_MOST);
        self.looked_in.drain(..over);
        self.view_folders();
    }

    /// Has the other computer say what is in the folders in view, when they are others.
    fn view_folders(&mut self) {
        let at = self.places.at.as_deref();
        let folders = self.shown.iter().chain(&self.looked_in);
        let mut in_view: Vec<String> = folders
            .filter(|folder| Some(folder.as_str()) != at)
            .cloned()
            .collect();
        in_view.push(String::new());
        in_view.sort();
        in_view.dedup();
        if in_view == self.in_view {
            return;
        }
        self.listed.retain(|folder, _| in_view.contains(folder));
        self.in_view.clone_from(&in_view);
        if self.linked {
            self.asks.push(Ask::Folders { folders: in_view });
        }
    }

    /// The folders in view that are here, by their paths here.
    pub fn folders_here(&self) -> Vec<PathBuf> {
        let here = |folder: &String| match folder.is_empty() {
            true => Some(self.places.drive()),
            false => self.places.here(folder),
        };
        let folders = self.in_view.iter().filter_map(here);
        folders.filter(|folder| folder.is_dir()).collect()
    }

    /// `folder`, one in view, holds what `data` says; `at` is its path there.
    pub fn listing(&mut self, folder: String, at: &str, data: &str) {
        let holds = unpacked(data, LISTING_MOST_BYTES)
            .and_then(|bytes| serde_json::from_slice::<Vec<Listed>>(&bytes).ok());
        let Some(holds) = holds else {
            return;
        };
        if folder.is_empty() && self.places.at.as_deref() != Some(at) {
            self.settle(at);
        }
        if self.in_view.contains(&folder) {
            let first = self.listed.insert(folder.clone(), holds).is_none();
            // The folder may be as empty as it was, and is now known to be.
            self.changed |= first;
            self.compare(&folder);
        }
    }

    /// `folder`, one in view, is not there.
    pub fn no_listing(&mut self, folder: &str) {
        self.listed.remove(folder);
    }

    /// What was last said of the folders in view is of after `arranged` of what was asked for.
    pub fn all_listed(&mut self, arranged: u64) {
        self.listed_after = arranged;
        self.look_again();
    }

    /// The other computer's drive is the folder `at` there. When it was another before, what is
    /// here of that one goes, but for what was saved here and never got there.
    fn settle(&mut self, at: &str) {
        let drive = self.places.drive();
        if let Some(before) = self.places.at.take() {
            self.clear_out(&before, &drive);
            let _ = std::fs::create_dir_all(&drive);
        }
        self.ledger = Ledger {
            at: Some(at.to_owned()),
            only_in_trash: std::mem::take(&mut self.ledger.only_in_trash),
            ..Ledger::default()
        };
        self.places.at = Some(at.to_owned());
        self.unsaved = true;
        self.changed = true;
    }

    /// Something here may have changed: every folder in view is compared with what it holds
    /// there.
    pub fn look_again(&mut self) {
        if !self.linked {
            return self.note_made();
        }
        let folders: Vec<String> = self.listed.keys().cloned().collect();
        for folder in folders {
            self.compare(&folder);
        }
    }

    /// Where the folder in view named `folder` is, here and there.
    fn place_in_view(&self, folder: &str) -> Option<(PathBuf, String)> {
        let there = match folder {
            "" => self.places.at.clone()?,
            _ => folder.to_owned(),
        };
        Some((self.places.here(&there)?, there))
    }

    /// Makes the folder in view named `folder` here and there the same.
    fn compare(&mut self, folder: &str) {
        if !self.linked || !self.ledger.arranging.is_empty() || self.listed_after < self.asked {
            return;
        }
        let Some((here, there)) = self.place_in_view(folder) else {
            return;
        };
        if !self.make_way(&here) {
            return;
        }
        let holds = self.listed.get(folder).cloned().unwrap_or_default();
        let mut names: HashSet<String> = names_in(&here);
        for one in holds.iter().filter(|one| plain(&one.name)) {
            let was_here = names.remove(&one.name);
            let is_listed = |name: &str| holds.iter().any(|one| one.name == name);
            if !was_here && name_taken(&here, &one.name).is_some_and(|name| is_listed(&name)) {
                continue;
            }
            self.compare_one(&joined(&there, &one.name), &here.join(&one.name), one);
        }
        // Of a folder too full to be listed whole, nothing is known to be gone.
        if holds.len() >= LISTED_MOST {
            return self.send_unlisted(&there, &here, &names);
        }
        for name in names {
            self.only_here(&joined(&there, &name), &here.join(&name), &name);
        }
    }

    /// What is `here` is `listed` there.
    fn compare_one(&mut self, there: &str, here: &Path, listed: &Listed) {
        if self.is_busy(there) {
            return;
        }
        let now = Here::at(here);
        match (listed.folder, now) {
            (_, Here::Other) => {}
            (true, Here::Folder) => self.know_folder(there),
            (true, _) => {
                self.clear(there, here, now);
                let made = std::fs::create_dir_all(here);
                if made.is_ok() {
                    self.know_folder(there);
                }
                self.did(made, here);
            }
            (false, Here::File(saved)) => self.compare_file(there, here, saved, listed.stamp),
            (false, Here::Away(known)) if stands_for(known, listed.stamp) => {}
            (false, Here::Folder) => {
                self.clear(there, here, now);
                self.stands_in(there, here, listed.stamp);
            }
            (false, Here::Nothing | Here::Away(_)) => self.stands_in(there, here, listed.stamp),
        }
    }

    /// The file `here` has the stamp `saved`, and the one `there` is listed with `listed`.
    fn compare_file(&mut self, there: &str, here: &Path, saved: Stamp, listed: Stamp) {
        let matched = match self.ledger.files.get(there) {
            Some(matched) => *matched,
            // It was copied here and then forgotten to have been: the two have one date.
            None if saved == listed => {
                let matched = Matched {
                    here: saved,
                    there: listed,
                };
                self.matches(there, matched);
                return;
            }
            None => {
                if self.set_aside(there, here) {
                    self.stands_in(there, here, listed);
                }
                return;
            }
        };
        match (saved != matched.here, listed != matched.there) {
            (false, false) => {}
            (true, false) => self.send(there, saved, Some(matched.there)),
            (false, true) => self.follow(there, here, listed),
            (true, true) => {
                if self.set_aside(there, here) {
                    self.stands_in(there, here, listed);
                    self.take(there);
                }
            }
        }
    }

    /// The file at `there` is another by now than the one copied `here`.
    fn follow(&mut self, there: &str, here: &Path, listed: Stamp) {
        if listed.size > FOLLOWED_MOST_BYTES && !self.open.contains(there) {
            return self.stands_in(there, here, listed);
        }
        let came = self.came_at.get(there);
        if came.is_none_or(|came| came.elapsed() >= RESTS_FOR) {
            self.take(there);
        }
    }

    /// The folders in view that were listed, by their paths there.
    pub fn listed(&self) -> impl Iterator<Item = &str> {
        let drive = self.places.at.as_deref().unwrap_or_default();
        let path = move |folder| match folder {
            "" => drive,
            folder => folder,
        };
        self.listed.keys().map(String::as_str).map(path)
    }

    /// Whether anything is left to rest, or known before it was listed: that ends by itself.
    pub fn rests(&self) -> bool {
        !self.came_at.is_empty() || !self.learned.is_empty()
    }

    /// Whether a file was left to rest (`RESTS_FOR`) and may be looked at again.
    pub fn has_rested(&mut self) -> bool {
        let before = self.came_at.len() + self.learned.len();
        self.came_at.retain(|_, came| came.elapsed() < RESTS_FOR);
        self.learned
            .retain(|_, since| since.elapsed() < LEARNED_FOR);
        self.came_at.len() + self.learned.len() != before
    }

    /// There is something at `there`. The listing of a folder on the way to it may be from before
    /// there was, as when an agent makes a file and names it at once.
    fn learn(&mut self, there: &str) {
        let mut path = there;
        while let Some((folder, name)) = path.rsplit_once('/') {
            let top = self.places.at.as_deref() == Some(folder);
            let holds = self.listed.get(if top { "" } else { folder });
            if holds.is_some_and(|holds| holds.iter().all(|one| one.name != name)) {
                self.learned.insert(there.to_owned(), Instant::now());
                return;
            }
            if top {
                return;
            }
            path = folder;
        }
    }

    /// Whether what is at `there`, or something in it, is newer than the listings.
    fn is_learned(&self, there: &str) -> bool {
        let below = |path: &String| {
            path.strip_prefix(there)
                .is_some_and(|rest| rest.starts_with('/'))
        };
        self.learned.contains_key(there) || self.learned.keys().any(below)
    }

    /// `name` is `here`, and nothing is `there`: it was made here, or is gone there.
    fn only_here(&mut self, there: &str, here: &Path, name: &str) {
        if self.is_busy(there) || self.is_learned(there) {
            return;
        }
        match Here::at(here) {
            Here::Nothing | Here::Other => {}
            Here::Away(_) => self.remove_known(there, here),
            Here::Folder if self.ledger.folders.contains(there) => {
                self.remove_matched(there, here);
            }
            Here::Folder => self.make_folder(there.to_owned()),
            Here::File(saved) => {
                let gone = self
                    .ledger
                    .files
                    .get(there)
                    .is_some_and(|m| m.here == saved);
                if gone {
                    self.remove_known(there, here);
                } else if !is_passing(name) {
                    self.send(there, saved, None);
                }
            }
        }
    }

    /// The folder at `there` was made there for the one here: what was made in it goes there too.
    /// What is known already was moved or copied into it, which goes there by a change of its own.
    fn send_all_in(&mut self, there: &str) {
        let Some(here) = self.places.here(there) else {
            return;
        };
        for name in names_in(&here) {
            self.send_if_new(joined(there, &name), &here.join(&name), &name);
        }
    }

    /// `names` are in the folder `here` and not in its list, which is too long to say all that is
    /// `there`: what was made or changed here goes there.
    fn send_unlisted(&mut self, there: &str, here: &Path, names: &HashSet<String>) {
        for name in names {
            let there = joined(there, name);
            if self.ledger.files.contains_key(&there) {
                self.to_go.insert(there);
            } else {
                self.send_if_new(there, &here.join(name), name);
            }
        }
        self.send_waiting();
    }

    /// What is `here`, called `name`, goes `there` when it was never known to be there.
    fn send_if_new(&mut self, there: String, here: &Path, name: &str) {
        if self.is_only_here(here, &there, name) {
            self.goes_there(there);
        }
    }

    /// Removes the file `here`, which is `there` no more. One that can't be removed stays known, so
    /// that it is not taken for one made here and sent back.
    fn remove_known(&mut self, there: &str, here: &Path) {
        let removed = std::fs::remove_file(here);
        if removed.is_ok() {
            self.forget_file(there);
        }
        self.did(removed, here);
    }

    /// Whether what is at `there` is on its way one way or the other.
    fn is_busy(&self, there: &str) -> bool {
        self.going.contains_key(there) || self.coming.contains_key(there)
    }

    /// Takes away what is `here`, which is something else there now. A file saved here and not
    /// yet there stands beside it.
    fn clear(&mut self, there: &str, here: &Path, now: Here) {
        match now {
            Here::Folder => self.remove_matched(there, here),
            Here::File(saved) => {
                let matched = self.ledger.files.get(there);
                if matched.is_none_or(|matched| matched.here != saved) {
                    self.set_aside(there, here);
                } else {
                    self.remove_known(there, here);
                }
            }
            Here::Away(_) => self.remove_known(there, here),
            Here::Nothing | Here::Other => {}
        }
        // A folder that holds what never got there stays, beside what takes its name.
        if now == Here::Folder && here.exists() {
            self.set_aside(there, here);
        }
    }

    /// Removes the folder `here`, the one that was `there`, with all in it that is there as it is
    /// here, or was. What was saved here and never got there stays, in its folders.
    fn remove_matched(&mut self, there: &str, here: &Path) {
        for name in names_in(here) {
            let (there, here) = (joined(there, &name), here.join(&name));
            match Here::at(&here) {
                Here::Folder => self.remove_matched(&there, &here),
                Here::File(saved) => {
                    let same = |matched: &Matched| matched.here == saved;
                    if self.ledger.files.get(&there).is_some_and(same) {
                        self.remove_known(&there, &here);
                    } else {
                        self.forget_file(&there);
                    }
                }
                Here::Away(_) => self.remove_known(&there, &here),
                Here::Nothing | Here::Other => {}
            }
        }
        self.changed = true;
        // Only an empty folder goes. One left with what could not be removed is still known, and is
        // not made there again.
        if std::fs::remove_dir(here).is_ok() || self.holds_unsent(there, here) {
            self.unsaved |= self.ledger.folders.remove(there);
        }
    }

    /// Gives the file or folder `here` a name that says it is this computer's, beside the one
    /// that is `there`: nothing the person saved is written over. False when it could not be: it
    /// then keeps the name, and is one that did not get there.
    fn set_aside(&mut self, there: &str, here: &Path) -> bool {
        let aside = vacant(&here.with_file_name(name_aside(here, &self.computer)));
        let renamed = std::fs::rename(here, &aside);
        let is_aside = renamed.is_ok();
        if is_aside {
            self.forget_file(there);
            // It goes there, in view or not.
            if let Some(aside) = self.places.there(&aside) {
                self.ledger.made.insert(aside.clone());
                self.to_go.insert(aside);
            }
        } else if let Here::File(saved) = Here::at(here) {
            self.not_sent.insert(there.to_owned(), saved);
        }
        self.did(renamed, here);
        is_aside
    }

    /// Has a stand-in for the file at `there` be `here`: where nothing is, or what is there too.
    fn stands_in(&mut self, there: &str, here: &Path, stamp: Stamp) {
        let may = match Here::at(here) {
            Here::Nothing | Here::Away(_) => true,
            Here::File(_) => !self.holds_unsent(there, here),
            Here::Folder | Here::Other => false,
        };
        if !may {
            return;
        }
        self.did(stand_in(here, stamp), here);
        // One that could not be emptied is still the copy that is known.
        if !matches!(Here::at(here), Here::File(_)) {
            self.forget_file(there);
        }
        self.not_read.remove(there);
    }

    /// Makes the folder `here`, which is there, with those it is in. False when it can't be.
    fn make_way(&mut self, here: &Path) -> bool {
        let drive = self.places.drive();
        let inside = |folder: &&Path| **folder != drive && folder.starts_with(&drive);
        for folder in here.ancestors().take_while(inside) {
            if let Some(there) = self.places.there(folder) {
                self.know_folder(&there);
            }
        }
        std::fs::create_dir_all(here).is_ok()
    }

    fn know_folder(&mut self, there: &str) {
        self.unsaved |= self.ledger.folders.insert(there.to_owned());
        self.unsaved |= self.ledger.made.remove(there);
    }

    fn matches(&mut self, there: &str, matched: Matched) {
        self.ledger.files.insert(there.to_owned(), matched);
        self.ledger.made.remove(there);
        self.not_sent.remove(there);
        self.unsaved = true;
    }

    fn forget_file(&mut self, there: &str) {
        self.unsaved |= self.ledger.files.remove(there).is_some();
        self.unsaved |= self.ledger.made.remove(there);
        self.changed = true;
    }

    fn did(&mut self, done: std::io::Result<()>, here: &Path) {
        self.changed = true;
        if let Err(failed) = done {
            let name = here.display();
            eprintln!(
                "computers\t{name} could not be made as it is on the other computer: {failed}"
            );
        }
    }

    // MARK: Files named

    /// Asks whether there is anything at `there`, unless that is known.
    pub fn look_for(&mut self, there: String) {
        self.not_there
            .retain(|_, since| since.elapsed() < NOT_THERE_FOR);
        if !self.linked || self.not_there.contains_key(&there) {
            return;
        }
        if self.looked_for.insert(there.clone()) {
            self.asks.push(Ask::Find { path: there });
        }
    }

    /// There is a file with this `stamp` at `there`, which was looked for, or a folder when it
    /// has none. It is here from now on, the file as a stand-in; what was here already is put
    /// right once its folder is in view.
    pub fn found(&mut self, there: &str, stamp: Option<Stamp>) {
        self.looked_for.remove(there);
        let here = self.places.here(there);
        let Some(here) = here.filter(|here| Here::at(here) == Here::Nothing) else {
            return;
        };
        self.learn(there);
        match (stamp, here.parent()) {
            (None, _) => self.changed |= self.make_way(&here),
            (Some(stamp), Some(folder)) if self.make_way(folder) => {
                self.stands_in(there, &here, stamp);
            }
            _ => {}
        }
    }

    /// There is nothing at `there`, which was looked for.
    pub fn not_found(&mut self, there: String) {
        self.looked_for.remove(&there);
        self.not_there.insert(there, Instant::now());
    }

    // MARK: Files coming here

    /// Whether the file at `there` is here to be read.
    pub fn has(&self, there: &str) -> bool {
        self.ledger.files.contains_key(there) && matches!(self.here(there), Some(Here::File(_)))
    }

    pub fn could_not_read(&self, there: &str) -> bool {
        self.not_read.contains(there)
    }

    /// The file at `there` is to be read here. One that is from outside the drive is in no folder
    /// in view, so the first time on each link it is wanted, it is looked at there again.
    pub fn want(&mut self, there: &str) {
        let outside = || {
            let here = self.places.here(there);
            here.is_some_and(|here| !here.starts_with(self.places.drive()))
        };
        if !self.has(there) || (self.linked && outside() && self.looked_at.insert(there.to_owned()))
        {
            self.take(there);
        }
    }

    /// Copies the file at `there` here, unless it is on its way.
    pub fn take(&mut self, there: &str) {
        if self.is_busy(there) || self.not_read.contains(there) {
            return;
        }
        if self.is_arranged(there) {
            self.to_take.insert(there.to_owned());
            return;
        }
        // Another file has the one place here the two would have.
        if self.places.here(there).is_some_and(|here| is_taken(&here)) {
            self.not_read.insert(there.to_owned());
            self.changed = true;
            return;
        }
        self.parts += 1;
        let part = self
            .places
            .keeps_in
            .join(COMING)
            .join(self.parts.to_string());
        let coming = Coming {
            there: None,
            part,
            next: 0,
            said: false,
            looks: false,
            again: 0,
        };
        self.coming.insert(there.to_owned(), coming);
        self.say_coming();
    }

    fn say_coming(&mut self) {
        if !self.linked {
            return;
        }
        let files = &self.ledger.files;
        for (file, coming) in self.coming.iter_mut().filter(|(_, coming)| !coming.said) {
            coming.said = true;
            // From the start: it may have changed since. Of one that is here, first whether it
            // did.
            (coming.next, coming.there) = (0, None);
            coming.looks = files.contains_key(file) && coming.again == 0;
            let length = if coming.looks { 0 } else { PIECE_BYTES };
            self.asks.push(read(file, 0, length));
        }
    }

    /// The piece of the file at `there` that starts at byte `from`, `now` being the whole's
    /// stamp.
    pub fn bytes(&mut self, there: &str, from: u64, now: Stamp, data: &str) {
        let Some(coming) = self.coming.get_mut(there).filter(|one| one.next == from) else {
            return;
        };
        if std::mem::take(&mut coming.looks) {
            let same = |matched: &Matched| matched.there == now;
            if self.ledger.files.get(there).is_some_and(same) {
                self.coming.remove(there);
                self.arrived = true;
            } else {
                self.asks.push(read(there, 0, PIECE_BYTES));
            }
            return;
        }
        let written_since = coming.there.is_some_and(|began| began != now);
        if written_since && coming.again < BEGUN_AGAIN_MOST {
            coming.again += 1;
            coming.said = false;
            return self.say_coming();
        }
        // One that was written all the while is a mix of what it was: it is known as the one it was
        // at first, so it is copied again, and is never taken for the one there now.
        let began = *coming.there.get_or_insert(now);
        match coming.add(now.size, data) {
            Ok(length) if length > 0 && coming.next < now.size => {
                self.asks.push(read(there, coming.next, PIECE_BYTES));
            }
            Ok(_) => self.came(there, began),
            Err(failed) => {
                eprintln!("computers\t{there} was not copied: {failed}");
                self.no_file(there);
            }
        }
    }

    /// The file at `there` is whole in its part: it takes its place here, unless the person saved
    /// theirs meanwhile, which the next look finds.
    fn came(&mut self, there: &str, now: Stamp) {
        self.arrived = true;
        let Some(coming) = self.coming.remove(there) else {
            return;
        };
        let Some(here) = self.places.here(there) else {
            return;
        };
        let untouched = match Here::at(&here) {
            Here::Nothing | Here::Away(_) => true,
            Here::File(saved) => {
                let matched = self.ledger.files.get(there);
                matched.is_some_and(|matched| matched.here == saved)
            }
            Here::Folder | Here::Other => false,
        };
        let may = untouched && self.make_way(here.parent().unwrap_or(&here));
        let filled = may.then(|| fill(&coming.part, &here, now));
        let _ = std::fs::remove_file(&coming.part);
        match filled {
            Some(Ok(saved)) => {
                let matched = Matched {
                    here: saved,
                    there: now,
                };
                self.matches(there, matched);
                self.learn(there);
                self.came_at.insert(there.to_owned(), Instant::now());
            }
            Some(Err(failed)) => {
                eprintln!("computers\t{there} was copied and not put in its place: {failed}");
                self.not_read.insert(there.to_owned());
            }
            None => {}
        }
        self.changed = true;
    }

    /// The file at `there` could not be copied here, or not be written there.
    pub fn no_file(&mut self, there: &str) {
        self.arrived = true;
        let sent = self.going.remove(there);
        if let Some((now, sent)) = self.where_now(there).zip(sent) {
            if matches!(self.here(&now), Some(Here::File(_))) {
                self.not_sent.insert(now, sent);
            }
        }
        self.go_on();
        if let Some(coming) = self.coming.remove(there) {
            let _ = std::fs::remove_file(coming.part);
            self.not_read.insert(there.to_owned());
        }
        self.changed = true;
    }

    // MARK: Files going there

    /// Writes the file at `there` as it is here, with the stamp `saved`: over one that is still
    /// `was`, or as a new one.
    fn send(&mut self, there: &str, saved: Stamp, was: Option<Stamp>) {
        if was.is_none() {
            self.unsaved |= self.ledger.made.insert(there.to_owned());
        }
        if !self.linked || self.is_busy(there) || self.not_sent.get(there) == Some(&saved) {
            return;
        }
        if !self.ledger.arranging.is_empty() {
            self.to_go.insert(there.to_owned());
            return;
        }
        let going: u64 = self.going.values().map(|stamp| stamp.size).sum();
        if going > 0 && going + saved.size > GOING_MOST_BYTES {
            self.to_go.insert(there.to_owned());
            return;
        }
        let here = self.places.here(there);
        let bytes = here
            .filter(|_| saved.size <= SENT_MOST_BYTES)
            .and_then(|here| std::fs::read(here).ok());
        let Some(bytes) = bytes else {
            self.not_sent.insert(there.to_owned(), saved);
            self.changed = true;
            return;
        };
        let count = bytes.len().div_ceil(PIECE_BYTES).max(1);
        for at in 0..count {
            let from = at * PIECE_BYTES;
            let last = at + 1 == count;
            self.asks.push(Ask::Write {
                file: there.to_owned(),
                from: from as u64,
                data: crate::remote::bytes::written(
                    &bytes[from..bytes.len().min(from + PIECE_BYTES)],
                ),
                last,
                was: was.filter(|_| last),
                new: last && was.is_none(),
            });
        }
        self.asked += 1;
        self.going.insert(there.to_owned(), saved);
    }

    /// The file at `there` was written, and has the stamp `now` there.
    pub fn written(&mut self, there: &str, now: Stamp) {
        if let Some(here) = self.going.remove(there) {
            let matched = Matched { here, there: now };
            // It may have been moved here meanwhile.
            match self.where_now(there) {
                Some(there) => self.matches(&there, matched),
                None => self.matches_in_trash(there, matched),
            }
        }
        self.go_on();
    }

    /// A file is no longer on its way there: what waited for that is asked for, or sent.
    fn go_on(&mut self) {
        self.say_arranging();
        self.send_waiting();
    }

    /// The file at `there` was not written, since it is no longer as it was there, or a new one
    /// has its name: it has the stamp `now`.
    pub fn kept(&mut self, there: &str, now: Stamp) {
        if self.going.remove(there).is_none() {
            return;
        }
        let placed = self.where_now(there);
        let placed = placed.and_then(|there| Some((self.places.here(&there)?, there)));
        if let Some((here, there)) = placed {
            if self.set_aside(&there, &here) {
                self.stands_in(&there, &here, now);
                self.take(&there);
            }
        }
        self.go_on();
    }

    /// The names of the files that could not be written there, and the folders not made.
    pub fn names_not_sent(&self) -> Vec<String> {
        let names = self.not_sent.keys().chain(&self.not_made);
        let mut names: Vec<String> = names
            .map(|there| there.rsplit('/').next().unwrap_or_default().to_owned())
            .collect();
        names.sort();
        names
    }
}

/// Puts at `to`, where nothing may be, what stands for a copy of what is at `from`: a folder with
/// nothing in it, or a stand-in for a file.
pub fn place_stand_in(from: &Path, to: &Path) -> std::io::Result<()> {
    let details = std::fs::metadata(from)?;
    if details.is_dir() {
        return std::fs::create_dir(to);
    }
    if to.symlink_metadata().is_ok() {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    stand_in(to, Stamp::of_details(&details).unwrap_or_default())
}

/// Whether a stand-in with the stamp `known` stands for a file of the stamp `listed`. One on
/// Windows has no size, which would take the room there.
fn stands_for(known: Stamp, listed: Stamp) -> bool {
    known.changed == listed.changed && (cfg!(windows) || known.size == listed.size)
}

fn read(file: &str, from: u64, length: usize) -> Ask {
    Ask::Read {
        file: file.to_owned(),
        picture: None,
        from,
        length,
    }
}

/// Adds `bytes` to the file at `part`, which they begin when `from` is 0.
fn add(part: &Path, from: u64, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::create_dir_all(part.parent().unwrap_or(part))?;
    let mut options = std::fs::OpenOptions::new();
    // It may be the file itself in the end (`fill`).
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    if from == 0 {
        options.write(true).create(true).truncate(true);
    } else {
        options.append(true);
    }
    options.open(part)?.write_all(bytes)
}

fn names_in(folder: &Path) -> HashSet<String> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let names = entries.filter_map(|entry| entry.file_name().into_string().ok());
    names.filter(|name| name != ".DS_Store").collect()
}

/// How the names end of files a program holds something in for a moment, as many do while they
/// save, and which are none of the person's.
const PASSING: [&str; 9] = [
    crate::drive::replace::WRITING,
    ".nrwrite",
    ".part",
    ".tmp",
    ".swp",
    ".writing",
    "-journal",
    "-wal",
    "-shm",
];

fn is_passing(name: &str) -> bool {
    name.starts_with("~$") || PASSING.iter().any(|ending| name.ends_with(ending))
}

/// `path`, or that with the first number after its name that nothing has.
fn vacant(path: &Path) -> PathBuf {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let numbered = (2..).map(|number| match path.extension() {
        Some(extension) => {
            let extension = extension.to_string_lossy();
            path.with_file_name(format!("{stem} {number}.{extension}"))
        }
        None => path.with_file_name(format!("{stem} {number}")),
    });
    let mut tried = std::iter::once(path.to_owned()).chain(numbered);
    tried
        .find(|path| std::fs::symlink_metadata(path).is_err())
        .unwrap_or_else(|| path.to_owned())
}

#[cfg(test)]
mod tests;
