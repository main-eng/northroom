//! The copies of another computer's files kept in this drive, and which way each goes next. A
//! copy made by a press on a file's row stays in step with the file: saved here, it is written
//! there; written there, it is copied here again. Each copy remembers both files' stamps as
//! they were when the two last matched, so a change on either side shows.
//!
//! A file is known by the names of the folders it is in and its own name, not by its id there,
//! which lasts only as long as that computer's Northroom runs.

use crate::remote::devices::write_private;
use crate::remote::protocol::Stamp;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The file in the app's folder that keeps the copies.
const FILE: &str = "far-files.json";

/// One copy here of a file there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Mirror {
    /// The computer's key.
    pub computer: String,
    /// The names of the folders the file is in there, from the top of that drive.
    pub trail: Vec<String>,
    /// The file's name there, and here.
    pub name: String,
    /// Where the copy is.
    pub path: PathBuf,
    /// The copy's stamp, and the file's there, when they last held the same.
    pub here: Stamp,
    pub there: Stamp,
}

/// What a copy needs, from both files' stamps now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    Nothing,
    /// The copy was saved here: it is written there.
    Send,
    /// The file was written there: it is copied here again.
    Take,
    /// Both changed since they matched. Neither is touched until the person chooses.
    Both,
}

impl Mirror {
    pub(super) fn step(&self, here: Stamp, there: Stamp) -> Step {
        match (here != self.here, there != self.there) {
            (false, false) => Step::Nothing,
            (true, false) => Step::Send,
            (false, true) => Step::Take,
            (true, true) => Step::Both,
        }
    }
}

/// Every copy, kept in one file only the person can read.
pub(super) struct Mirrors {
    path: PathBuf,
    kept: Vec<Mirror>,
}

impl Mirrors {
    /// The copies kept in `folder`; none when the file is missing or unreadable.
    pub(super) fn open(folder: &Path) -> Self {
        let path = folder.join(FILE);
        let kept = std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self { path, kept }
    }

    /// The copies of the files of the computer with `key`.
    pub(super) fn of(&self, key: &str) -> Vec<Mirror> {
        let of_it = self.kept.iter().filter(|mirror| mirror.computer == key);
        of_it.cloned().collect()
    }

    /// Keeps `mirror` in place of what was kept for its path.
    pub(super) fn put(&mut self, mirror: Mirror) {
        self.kept.retain(|kept| kept.path != mirror.path);
        self.kept.push(mirror);
        self.save();
    }

    /// The copy at `path` matches the file there again, with these stamps.
    pub(super) fn matched(&mut self, path: &Path, here: Stamp, there: Stamp) {
        if let Some(kept) = self.kept.iter_mut().find(|kept| kept.path == path) {
            (kept.here, kept.there) = (here, there);
            self.save();
        }
    }

    /// Forgets the copy at `path`: it was deleted here, or its file there is gone. Neither
    /// file is touched.
    pub(super) fn forget(&mut self, path: &Path) {
        let before = self.kept.len();
        self.kept.retain(|kept| kept.path != path);
        if self.kept.len() != before {
            self.save();
        }
    }

    /// Forgets every copy of the computer with `key`, which the person forgot.
    pub(super) fn forget_computer(&mut self, key: &str) {
        let before = self.kept.len();
        self.kept.retain(|kept| kept.computer != key);
        if self.kept.len() != before {
            self.save();
        }
    }

    fn save(&self) {
        let saved = serde_json::to_vec_pretty(&self.kept)
            .map_err(std::io::Error::other)
            .and_then(|bytes| write_private(&self.path, &bytes));
        if let Err(failed) = saved {
            eprintln!("computers\tthe copies of far files were not saved: {failed}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stamp(size: u64, changed: u64) -> Stamp {
        Stamp { size, changed }
    }

    fn mirror(folder: &Path) -> Mirror {
        Mirror {
            computer: "ab12".to_owned(),
            trail: vec!["site".to_owned()],
            name: "index.html".to_owned(),
            path: folder.join("index.html"),
            here: stamp(10, 100),
            there: stamp(10, 90),
        }
    }

    #[test]
    fn a_copy_goes_the_way_of_the_side_that_changed_and_neither_way_when_both_did() {
        let mirror = mirror(Path::new("/drive/rohan/site"));
        let (here, there) = (mirror.here, mirror.there);
        assert_eq!(mirror.step(here, there), Step::Nothing);
        assert_eq!(mirror.step(stamp(12, 200), there), Step::Send);
        assert_eq!(mirror.step(here, stamp(10, 95)), Step::Take);
        assert_eq!(mirror.step(stamp(12, 200), stamp(11, 95)), Step::Both);
    }

    #[test]
    fn copies_are_kept_across_runs_until_they_are_forgotten() {
        let folder = tempfile::tempdir().unwrap();
        let mut mirrors = Mirrors::open(folder.path());
        assert!(mirrors.of("ab12").is_empty());
        let kept = mirror(folder.path());
        mirrors.put(kept.clone());
        mirrors.put(kept.clone());
        assert_eq!(
            Mirrors::open(folder.path()).of("ab12"),
            std::slice::from_ref(&kept)
        );
        assert!(mirrors.of("cd34").is_empty());

        mirrors.matched(&kept.path, stamp(12, 200), stamp(12, 190));
        let again = Mirrors::open(folder.path()).of("ab12");
        assert_eq!(
            (again[0].here, again[0].there),
            (stamp(12, 200), stamp(12, 190))
        );
        mirrors.forget(&kept.path);
        assert!(Mirrors::open(folder.path()).of("ab12").is_empty());
        mirrors.put(kept);
        mirrors.forget_computer("ab12");
        assert!(Mirrors::open(folder.path()).of("ab12").is_empty());
    }
}
