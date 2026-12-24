//! What was made, moved, copied or deleted here, and is asked for there by name (`State`). Each
//! change waits in the ledger, in order, until that computer answers it, so neither a lost link
//! nor a quit loses one. Files' contents and these changes go by lanes of their own, and one could
//! overtake the other: so nothing is written there while a change waits, and no change is asked
//! for while a file is on its way there.
//!
//! What never was there, or not that anyone here knows, is not asked for: another file may have
//! its name there by now.

use super::{below, is_passing, joined, name_of, names_in, within, Here, Matched, State};
use crate::remote::protocol::{Arrange, Ask, Stamp};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// A change made here and asked for there, until it is known to be made.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Arranging {
    pub(super) token: String,
    pub(super) change: Arrange,
    /// It was asked for on the link there is.
    #[serde(skip)]
    pub(super) said: bool,
}

/// What was known of what waits in the trash here, by the paths it had there.
pub(super) struct Trashed {
    path: String,
    files: BTreeMap<String, Matched>,
    folders: BTreeSet<String>,
    /// It was there too, and goes to the trash there.
    asked: bool,
}

/// The paths `change` is of.
fn paths_of(change: &Arrange) -> Vec<&str> {
    match change {
        Arrange::MakeFolder { path } | Arrange::Trash { path, .. } => vec![path],
        Arrange::Move { path, to } | Arrange::Copy { path, to } | Arrange::Restore { path, to } => {
            vec![path, to]
        }
        Arrange::Compress { paths } => paths.iter().map(String::as_str).collect(),
    }
}

/// Whether `change` is of what is at `path`, of something in it, or of a folder it is in.
fn concerns(change: &Arrange, path: &str) -> bool {
    let paths = paths_of(change);
    let mut paths = paths.iter();
    paths.any(|one| within(one, path) || within(path, one))
}

/// Whether something is at `path` once `change` is made.
fn puts(change: &Arrange, path: &str) -> bool {
    match change {
        Arrange::MakeFolder { path: made } => made == path,
        Arrange::Move { to, .. } | Arrange::Copy { to, .. } | Arrange::Restore { to, .. } => {
            within(path, to)
        }
        Arrange::Trash { .. } | Arrange::Compress { .. } => false,
    }
}

/// Copies what is at `from` to `to`, over what stands for it there.
fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    if !from.is_dir() {
        if to.symlink_metadata().is_ok() {
            std::fs::remove_file(to)?;
        }
        return std::fs::copy(from, to).map(drop);
    }
    std::fs::create_dir_all(to)?;
    for name in names_in(from) {
        copy_all(&from.join(&name), &to.join(&name))?;
    }
    Ok(())
}

impl State {
    // MARK: What was done here

    /// What was at `from` here was moved to `to`, perhaps out of the trash.
    pub fn moved_here(&mut self, from: &Path, to: &Path) {
        let Some(at) = self.places.there(to) else {
            return;
        };
        if let Some(trashed) = self.trashed.remove(from) {
            self.unsaved |= self.ledger.only_in_trash.remove(&name_of(from));
            return self.put_back(trashed, at);
        }
        let Some(path) = self.places.there(from) else {
            return;
        };
        if let Some(waits) = self.only_to_be_made(&path) {
            self.ledger.arranging.remove(waits);
        } else if self.is_there(&path, to) {
            return self.arrange(Arrange::Move { path, to: at });
        }
        // Nobody there knows it: it is new, by the name it has now.
        self.moved(&path, &at);
        self.goes_there(at);
    }

    /// What was at `from` here is in the trash, at `landed`.
    pub fn trashed_here(&mut self, from: &Path, landed: PathBuf) {
        let Some(path) = self.places.there(from) else {
            return;
        };
        let to_be_made = self.only_to_be_made(&path);
        if let Some(waits) = to_be_made {
            self.ledger.arranging.remove(waits);
        }
        let asked = to_be_made.is_none() && self.is_there(&path, &landed);
        if self.holds_unsent(&path, &landed) {
            self.ledger.only_in_trash.insert(name_of(&landed));
        }
        // Asked for much later, only of the file it was then.
        let was = if self.linked {
            None
        } else {
            self.stamp_there(&path, &landed)
        };
        let (files, folders) = self.forget_below(&path);
        let trashed = Trashed {
            path: path.clone(),
            files,
            folders,
            asked,
        };
        self.trashed.insert(landed, trashed);
        if asked {
            self.arrange(Arrange::Trash { path, was });
        }
    }

    /// What was `trashed` is at `to` again.
    fn put_back(&mut self, trashed: Trashed, to: String) {
        let path = trashed.path;
        let known = |known: String| below(&known, &path).map(|rest| format!("{to}{rest}"));
        let files = trashed.files.into_iter();
        let files = files.filter_map(|(file, matched)| Some((known(file)?, matched)));
        self.ledger.files.extend(files);
        let folders = trashed.folders.into_iter().filter_map(known);
        self.ledger.folders.extend(folders);
        self.unsaved = true;
        if trashed.asked {
            self.arrange(Arrange::Restore { path, to });
        } else {
            self.goes_there(to);
        }
    }

    /// What is at `from` here is to be at `to` too, where something stands for it.
    pub fn copied_here(&mut self, from: &Path, to: &Path) {
        let Some((path, there)) = self.places.there(from).zip(self.places.there(to)) else {
            return;
        };
        let unsent = matches!(Here::at(from), Here::File(_)) && self.holds_unsent(&path, from);
        if unsent || !self.is_there(&path, from) {
            // That computer has not what is to be copied.
            let copied = copy_all(from, to);
            self.did(copied, to);
            return self.goes_there(there);
        }
        if Here::at(to) == Here::Folder {
            // It is not one to be made there.
            self.know_folder(&there);
        }
        self.arrange(Arrange::Copy {
            path: path.clone(),
            to: there.clone(),
        });
        self.copy_unsent((&path, from), (&there, to));
    }

    /// The other computer copies the folder that is `from`, by its path there and here, `to` another,
    /// as it has it. What is in it here and not there yet is copied here, and goes there after.
    fn copy_unsent(&mut self, from: (&str, &Path), to: (&str, &Path)) {
        for name in names_in(from.1) {
            let (path, here) = (joined(from.0, &name), from.1.join(&name));
            let (to_path, to_here) = (joined(to.0, &name), to.1.join(&name));
            match Here::at(&here) {
                Here::Folder => {
                    if !self.is_there(&path, &here) {
                        self.did(std::fs::create_dir_all(&to_here), &to_here);
                        self.goes_there(to_path.clone());
                    }
                    self.copy_unsent((&path, &here), (&to_path, &to_here));
                }
                Here::File(_) if !is_passing(&name) && self.holds_unsent(&path, &here) => {
                    self.copy_unsent_file((&path, &here), (to_path, &to_here));
                }
                Here::File(_) | Here::Nothing | Here::Away(_) | Here::Other => {}
            }
        }
    }

    fn copy_unsent_file(&mut self, from: (&str, &Path), to: (String, &Path)) {
        let (path, here) = to;
        self.make_way(here.parent().unwrap_or(here));
        let copied = copy_all(from.1, here);
        let is_copied = copied.is_ok();
        self.did(copied, here);
        if !is_copied {
            return;
        }
        let Some(known) = self.ledger.files.get(from.0) else {
            return self.goes_there(path);
        };
        // It is a change of what that computer copies, which has the date of the one it is of. Were
        // it another file, both would stay (`kept`).
        let changed = Matched {
            here: Stamp::default(),
            there: known.there,
        };
        self.ledger.files.insert(path.clone(), changed);
        self.to_go.insert(path);
        self.unsaved = true;
    }

    /// These files and folders here are to go in one archive, which is made there.
    pub fn compress(&mut self, files: &[PathBuf]) {
        let paths = files.iter().filter_map(|file| self.places.there(file));
        let paths = paths.collect();
        self.arrange(Arrange::Compress { paths });
    }

    /// Notes what was made here in the folders in view while there is no link, so it goes there
    /// once there is one, in view or not.
    pub(super) fn note_made(&mut self) {
        for folder in self.in_view.clone() {
            let Some((here, there)) = self.place_in_view(&folder) else {
                continue;
            };
            for name in names_in(&here) {
                let path = joined(&there, &name);
                let made = self.is_only_here(&here.join(&name), &path, &name);
                self.unsaved |= made && self.ledger.made.insert(path);
            }
        }
    }

    /// Whether the file or folder at `here`, called `name`, was never known at `path` there.
    pub(super) fn is_only_here(&self, here: &Path, path: &str, name: &str) -> bool {
        match Here::at(here) {
            Here::File(_) => !is_passing(name) && !self.ledger.files.contains_key(path),
            Here::Folder => !self.ledger.folders.contains(path),
            Here::Nothing | Here::Away(_) | Here::Other => false,
        }
    }

    /// What is at `path` here was made here, and goes there.
    pub(super) fn goes_there(&mut self, path: String) {
        match self.here(&path) {
            Some(Here::Folder) => self.make_folder(path),
            Some(Here::File(_)) => {
                self.unsaved |= self.ledger.made.insert(path.clone());
                self.to_go.insert(path);
                self.send_waiting();
            }
            _ => self.unsaved |= self.ledger.made.remove(&path),
        }
    }

    // MARK: What is known

    /// Whether something is at `path` there, as far as is known here, or is once what waits is
    /// made. What was there by that name here is at `now`.
    fn is_there(&self, path: &str, now: &Path) -> bool {
        let mut waiting = self.ledger.arranging.iter();
        matches!(Here::at(now), Here::Away(_))
            || self.ledger.files.contains_key(path)
            || self.ledger.folders.contains(path)
            || self.going.contains_key(path)
            || waiting.any(|one| puts(&one.change, path))
    }

    /// The stamp the file at `path` has there, when it is one; it is at `now` here.
    fn stamp_there(&self, path: &str, now: &Path) -> Option<Stamp> {
        match Here::at(now) {
            // One on Windows has no size.
            Here::Away(stamp) => cfg!(not(windows)).then_some(stamp),
            _ => self.ledger.files.get(path).map(|matched| matched.there),
        }
    }

    /// Whether what was at `path` there, and is at `now` here, holds something that never got
    /// there.
    pub(super) fn holds_unsent(&self, path: &str, now: &Path) -> bool {
        match Here::at(now) {
            Here::File(saved) => {
                let matched = self.ledger.files.get(path);
                matched.is_none_or(|matched| matched.here != saved)
            }
            Here::Folder => names_in(now)
                .iter()
                .any(|name| self.holds_unsent(&joined(path, name), &now.join(name))),
            Here::Nothing | Here::Away(_) | Here::Other => false,
        }
    }

    /// Which change that waits only makes the folder at `path`, not yet asked for on this link
    /// and with no other change after it that is of it.
    fn only_to_be_made(&self, path: &str) -> Option<usize> {
        let waiting = self.ledger.arranging.iter().enumerate();
        let mut concerned = waiting.filter(|(_, one)| concerns(&one.change, path));
        let (at, first) = concerned.next()?;
        let makes = matches!(&first.change, Arrange::MakeFolder { path: made } if made == path);
        (makes && !first.said && concerned.next().is_none()).then_some(at)
    }

    /// Where what was at `path` is once all that waits is made; `None` for the trash.
    pub(super) fn where_now(&self, path: &str) -> Option<String> {
        let mut now = path.to_owned();
        for waiting in &self.ledger.arranging {
            match &waiting.change {
                Arrange::Move { path, to } => {
                    if let Some(rest) = below(&now, path) {
                        now = format!("{to}{rest}");
                    }
                }
                Arrange::Trash { path, .. } if within(&now, path) => return None,
                _ => {}
            }
        }
        Some(now)
    }

    /// The file that was at `path`, and is in the trash here, was `matched` with the one there.
    pub(super) fn matches_in_trash(&mut self, path: &str, matched: Matched) {
        let mut trashed = self.trashed.values_mut();
        if let Some(trashed) = trashed.find(|trashed| within(path, &trashed.path)) {
            trashed.files.insert(path.to_owned(), matched);
        }
    }

    /// What is known of the file or folder at `path` is known of `to`, where it was moved.
    fn moved(&mut self, path: &str, to: &str) {
        let renamed = |known: String| match below(&known, path) {
            Some(rest) => format!("{to}{rest}"),
            None => known,
        };
        let files = std::mem::take(&mut self.ledger.files).into_iter();
        self.ledger.files = files
            .map(|(known, matched)| (renamed(known), matched))
            .collect();
        self.stop_coming(path);
        for known in [
            &mut self.ledger.folders,
            &mut self.ledger.made,
            &mut self.to_go,
            &mut self.to_take,
        ] {
            *known = std::mem::take(known).into_iter().map(renamed).collect();
        }
        self.not_sent.retain(|known, _| !within(known, path));
        self.not_made.retain(|known| !within(known, path));
        self.unsaved = true;
    }

    /// The files at `path` and in it are not copied on by that name: they are taken anew once
    /// that computer has them where they are to be (`take`).
    fn stop_coming(&mut self, path: &str) {
        let coming = self.coming.keys().filter(|there| within(there, path));
        for there in coming.cloned().collect::<Vec<_>>() {
            if let Some(coming) = self.coming.remove(&there) {
                let _ = std::fs::remove_file(coming.part);
            }
            self.to_take.insert(there);
        }
    }

    /// Nothing is known any more of what was at `path`, and in it. Returns what was.
    fn forget_below(&mut self, path: &str) -> (BTreeMap<String, Matched>, BTreeSet<String>) {
        self.stop_coming(path);
        let files = std::mem::take(&mut self.ledger.files).into_iter();
        let (gone, files) = files.partition(|(known, _)| within(known, path));
        self.ledger.files = files;
        let folders = std::mem::take(&mut self.ledger.folders).into_iter();
        let (gone_folders, folders) = folders.partition(|known| within(known, path));
        self.ledger.folders = folders;
        self.ledger.made.retain(|known| !within(known, path));
        self.to_go.retain(|known| !within(known, path));
        self.to_take.retain(|known| !within(known, path));
        self.not_sent.retain(|known, _| !within(known, path));
        self.not_made.retain(|known| !within(known, path));
        self.unsaved = true;
        (gone, gone_folders)
    }

    // MARK: Asking for it

    /// Makes the folder at `path`, which was made here, there too.
    pub(super) fn make_folder(&mut self, path: String) {
        if self.not_made.contains(&path) {
            return;
        }
        self.unsaved |= self.ledger.made.insert(path.clone());
        self.arrange(Arrange::MakeFolder { path });
    }

    /// Asks for the folders that `to` is in and that are not known to be there: one made here
    /// may not be yet.
    fn make_way_there(&mut self, to: &str) {
        let Some(mut folder) = self.places.at.clone() else {
            return;
        };
        let Some((way, _)) = below(to, &folder).and_then(|rest| rest.rsplit_once('/')) else {
            return;
        };
        for name in way.split('/').filter(|name| !name.is_empty()) {
            folder = joined(&folder, name);
            let mut waiting = self.ledger.arranging.iter();
            let is_there = self.ledger.folders.contains(&folder)
                || waiting.any(|one| puts(&one.change, &folder));
            if !is_there {
                self.make_folder(folder.clone());
            }
        }
    }

    /// Whether `change` is the last that waits of what it is of.
    fn is_asked(&self, change: &Arrange) -> bool {
        let paths = paths_of(change);
        let mut waiting = self.ledger.arranging.iter().rev();
        let last = waiting.find(|one| paths.iter().any(|path| concerns(&one.change, path)));
        last.is_some_and(|last| last.change == *change)
    }

    /// Asks for `change` there, made here already. Until it is made there, or refused, the
    /// folders in view are left as they are here.
    pub(super) fn arrange(&mut self, change: Arrange) {
        if self.is_asked(&change) {
            return;
        }
        match &change {
            Arrange::Move { path, to } => {
                self.make_way_there(to);
                self.moved(path, to);
            }
            Arrange::Copy { to, .. } | Arrange::Restore { to, .. } => self.make_way_there(to),
            Arrange::MakeFolder { .. } | Arrange::Trash { .. } | Arrange::Compress { .. } => {}
        }
        self.ledger.arranging.push(Arranging {
            token: crate::remote::reach::orders::token(),
            change,
            said: false,
        });
        self.unsaved = true;
        self.say_arranging();
    }

    /// Asks for what waits, unless a file is still on its way there.
    pub(super) fn say_arranging(&mut self) {
        if !self.linked || !self.going.is_empty() {
            return;
        }
        let waiting = self.ledger.arranging.iter_mut();
        for arranging in waiting.filter(|one| !one.said) {
            arranging.said = true;
            self.asked += 1;
            self.asks.push(Ask::Arrange {
                token: arranging.token.clone(),
                change: arranging.change.clone(),
            });
        }
    }

    /// The other computer answered the change that goes by `token`. False when none does. Made
    /// or not, what that computer says next of what is in view puts right what was not.
    pub fn answered(&mut self, token: &str, made: bool) -> bool {
        let mut waiting = self.ledger.arranging.iter();
        let Some(at) = waiting.position(|one| one.token == token) else {
            return false;
        };
        let Arranging { change, .. } = self.ledger.arranging.remove(at);
        self.unsaved = true;
        match change {
            Arrange::MakeFolder { path } => self.folder_answered(&path, made),
            // Not made: known of again when it is listed where it was.
            Arrange::Move { path, to } if !made => self.moved(&to, &path),
            // It is not in the trash there: what is here of it is all there is.
            Arrange::Restore { to, .. } if !made => {
                self.forget_below(&to);
                self.goes_there(to);
            }
            _ => {}
        }
        if self.ledger.arranging.is_empty() {
            self.send_waiting();
            for there in std::mem::take(&mut self.to_take) {
                self.take(&there);
            }
        }
        true
    }

    /// The folder at `path` was made there for the one here, or could not be.
    fn folder_answered(&mut self, path: &str, made: bool) {
        let Some(path) = self.where_now(path) else {
            return;
        };
        if made {
            self.know_folder(&path);
            self.send_all_in(&path);
        } else {
            // Not asked for again and again.
            self.not_made.insert(path);
            self.changed = true;
        }
    }

    /// Whether the file at `there` waits for its name there to be what it is here.
    pub(super) fn is_arranged(&self, there: &str) -> bool {
        let mut waiting = self.ledger.arranging.iter();
        waiting.any(|one| concerns(&one.change, there))
    }
}
