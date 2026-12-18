//! The drive's files and folders as the command palette finds them by name. Nothing about them
//! is kept (ADR-0002: no search index): each time the palette opens, the drive is walked afresh
//! on a thread of its own, by the rules of the ignore files inside it, and the palette ranks
//! what has arrived so far each time it is typed into.

use crate::glyph::Glyph;
use crate::Relock;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// At most this many files and folders are walked, so a drive of millions (a dataset no
/// ignore file names) costs a bounded time and memory.
pub const MOST_WALKED: usize = 200_000;

/// What the walk finds is handed over in batches this size, each followed by `arrived`.
const BATCH: usize = 4_096;

/// While the walk runs, what has arrived is ranked again once it is this many times what was
/// ranked last, and once more when the walk ends: a few rankings on a large drive, not one a
/// batch.
const RERANK_GROWTH: usize = 2;

/// The score of a file whose name does not hold what was typed but whose path from the drive
/// holds every word of it: below a name that holds it, above letters found in order.
const IN_PATH_SCORE: u32 = 300;

/// Git's own folder, never walked: what is in it is git's, not the person's.
const GIT_FOLDER: &str = ".git";

/// Whether files whose names start with a dot are found, as the tree shows them or not.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DotNames {
    Shown,
    Hidden,
}

impl DotNames {
    /// As the tree has them: shown when `hidden_shown`.
    pub fn as_tree(hidden_shown: bool) -> Self {
        if hidden_shown {
            Self::Shown
        } else {
            Self::Hidden
        }
    }

    fn shown(self) -> bool {
        match self {
            Self::Shown => true,
            Self::Hidden => false,
        }
    }
}

/// What a found entry is, as the tree lists it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A folder, or a link to one; not an `.app` or a document package.
    Folder,
    /// Anything else, an `.app` and a document package included.
    File,
}

/// A file or folder found in the drive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// Its path from the drive's folder, as written.
    relative: String,
    /// Where its name begins in `relative`.
    name_at: usize,
    pub kind: Kind,
    /// Its tree row's glyph when the person chose none (`list::file_glyph`).
    pub glyph: Glyph,
    /// How many folders down from the drive's it is.
    depth: usize,
    /// Its name and its path from the drive, lowercased: what is searched.
    name: String,
    path: String,
}

impl Found {
    /// What the walk found at `relative` from the drive's folder, a `kind` whose file is at
    /// `path`. None for the drive's own folder, and for a path that is not Unicode text, which
    /// could not be named again to open it.
    pub fn at(relative: &Path, path: &Path, kind: Kind) -> Option<Self> {
        let written = relative.to_str()?;
        let name = relative.file_name()?.to_str()?;
        let glyph = match kind {
            Kind::Folder => Glyph::Folder,
            Kind::File => crate::workspace::glyph_of_file(path),
        };
        Some(Self {
            relative: written.to_owned(),
            name_at: written.len() - name.len(),
            kind,
            glyph,
            depth: relative.components().count(),
            name: name.to_lowercase(),
            path: written.to_lowercase(),
        })
    }

    /// Its path from the drive's folder.
    pub fn relative(&self) -> &Path {
        Path::new(&self.relative)
    }

    /// Its name as written.
    pub fn name(&self) -> &str {
        &self.relative[self.name_at..]
    }

    /// The folders it is in from the drive's, as written; empty at the top.
    pub fn within(&self) -> &str {
        self.relative[..self.name_at].trim_end_matches(std::path::is_separator)
    }

    /// Its score for a lowercased, trimmed `needle`: its name's (`score_lowered`), or its
    /// title's when that is better (a page's name without `.md`, as its tree row shows it),
    /// when either holds the needle; else `IN_PATH_SCORE` when its path holds every word of
    /// it; else its name's letters in order. 0 when nothing matches.
    pub fn score(&self, needle: &str) -> u32 {
        let title = crate::workspace::format_title(&self.name);
        let named =
            super::score_lowered(&self.name, needle).max(super::score_lowered(title, needle));
        if named >= super::SUBSTRING_SCORE {
            return named;
        }
        if needle
            .split_whitespace()
            .all(|word| self.path.contains(word))
        {
            return IN_PATH_SCORE;
        }
        named
    }
}

/// A match and what orders it: best score, then in the shown space, then fewer folders down,
/// then by path.
type Ranked<'a> = (u32, bool, &'a Found);

fn ranked_first(left: &Ranked, right: &Ranked) -> std::cmp::Ordering {
    (right.0, right.1)
        .cmp(&(left.0, left.1))
        .then_with(|| left.2.depth.cmp(&right.2.depth))
        .then_with(|| left.2.relative.cmp(&right.2.relative))
}

/// What the walk thread and the palette share.
#[derive(Default)]
struct Shared {
    found: Mutex<Vec<Found>>,
    /// The walk ended: everything it will find has arrived.
    ended: AtomicBool,
    /// The palette closed: the walk stops at its next batch.
    stop: AtomicBool,
}

/// A walk of the drive, under way or ended. Dropping it stops the thread at its next batch.
pub struct Walk {
    shared: Arc<Shared>,
}

impl Walk {
    /// Starts walking `drive` on a thread of its own. `arrived` is called on that thread after
    /// each batch is handed over, and when the walk ends.
    pub fn start(drive: PathBuf, dot_names: DotNames, arrived: fn()) -> Self {
        let shared = Arc::new(Shared::default());
        let walking = Arc::clone(&shared);
        let started = std::thread::Builder::new()
            .name("palette files".to_owned())
            .spawn(move || {
                walk(&drive, dot_names, |batch| {
                    walking.found.relock().extend(batch);
                    arrived();
                    !walking.stop.load(Ordering::Relaxed)
                });
                walking.ended.store(true, Ordering::Release);
                arrived();
            });
        if let Err(error) = started {
            eprintln!("the palette's files were not walked: {error}");
        }
        Self { shared }
    }

    /// A walk that has ended, having found `found`.
    pub fn of(found: Vec<Found>) -> Self {
        let shared = Shared {
            found: Mutex::new(found),
            ended: AtomicBool::new(true),
            stop: AtomicBool::new(false),
        };
        Self {
            shared: Arc::new(shared),
        }
    }

    /// How many files and folders have arrived.
    pub fn count(&self) -> usize {
        self.shared.found.relock().len()
    }

    /// Whether what has arrived since `ranked` of them were ranked is worth ranking again: the
    /// walk has ended with more, or has `RERANK_GROWTH` times as many.
    pub fn grew_since(&self, ranked: usize) -> bool {
        let count = self.count();
        let ended = self.shared.ended.load(Ordering::Acquire);
        count != ranked && (ended || count >= ranked.max(1) * RERANK_GROWTH)
    }

    /// The `most` best matches for a lowercased, trimmed `needle` among what has arrived, with
    /// their scores, best first (`ranked_first`); none for an empty needle. `space` is the shown
    /// space's folder from the drive's. Only the `most` best are sorted.
    pub fn best(&self, needle: &str, space: Option<&Path>, most: usize) -> Vec<(u32, Found)> {
        if needle.is_empty() || most == 0 {
            return Vec::new();
        }
        let found = self.shared.found.relock();
        let mut scored: Vec<Ranked> = found
            .iter()
            .filter_map(|found| {
                let score = found.score(needle);
                let inside = space.is_some_and(|space| found.relative().starts_with(space));
                (score > 0).then_some((score, inside, found))
            })
            .collect();
        if scored.len() > most {
            scored.select_nth_unstable_by(most - 1, ranked_first);
            scored.truncate(most);
        }
        scored.sort_unstable_by(ranked_first);
        scored
            .into_iter()
            .map(|(score, _, found)| (score, found.clone()))
            .collect()
    }
}

impl Drop for Walk {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
    }
}

/// Walks `drive` to the end, or to `MOST_WALKED`, handing what it finds to `take` in batches.
/// Stops early when `take` returns false.
pub fn walk(drive: &Path, dot_names: DotNames, mut take: impl FnMut(Vec<Found>) -> bool) {
    let mut batch = Vec::with_capacity(BATCH);
    let mut walked = 0;
    for entry in walker(drive, dot_names).build().flatten() {
        let Some(found) = found_at(drive, &entry) else {
            continue;
        };
        batch.push(found);
        walked += 1;
        if walked == MOST_WALKED {
            break;
        }
        if batch.len() == BATCH && !take(std::mem::take(&mut batch)) {
            return;
        }
    }
    take(batch);
}

/// The drive's walk: what the .gitignore and .ignore files inside the drive and its git
/// repositories' exclude files leave, read even where a folder is no git repository (a
/// dataset's folder names its own data). Ignore files above the drive and git's global one are
/// not read: only what is in the drive decides what is found in it. Git's own folder is not
/// walked, the names the tree hides are hidden here too (`is_name_listed`), and what is inside
/// an `.app` or a document package is not walked, since the tree lists it as one file. The
/// walk's own hiding is off: on Windows it would also hide what the tree lists.
fn walker(drive: &Path, dot_names: DotNames) -> ignore::WalkBuilder {
    let mut builder = ignore::WalkBuilder::new(drive);
    builder
        .hidden(false)
        .parents(false)
        .git_global(false)
        .require_git(false)
        .filter_entry(move |entry| listed(entry, dot_names));
    builder
}

/// Whether the walk takes `entry` and, for a folder, goes into it.
fn listed(entry: &ignore::DirEntry, dot_names: DotNames) -> bool {
    let Some(parent) = entry.path().parent().filter(|_| entry.depth() > 0) else {
        return true;
    };
    let name = entry.file_name().to_string_lossy();
    name != GIT_FOLDER
        && crate::workspace::is_name_listed(parent, &name, dot_names.shown())
        && !crate::workspace::is_package_folder(parent)
}

/// What `entry` is found as (`Found::at`); nothing for the drive's own folder.
fn found_at(drive: &Path, entry: &ignore::DirEntry) -> Option<Found> {
    let path = entry.path();
    let relative = path.strip_prefix(drive).ok()?;
    let holds_files = entry
        .file_type()
        .is_some_and(|shape| shape.is_dir() || (shape.is_symlink() && path.is_dir()));
    let kind = if holds_files && !crate::workspace::is_package_folder(path) {
        Kind::Folder
    } else {
        Kind::File
    };
    Found::at(relative, path, kind)
}

/// A file found at `path` from a drive at `/drive`, or a folder when its name has no dot, for
/// tests of what is done with what the walk finds.
#[cfg(test)]
pub(crate) fn found_by_name(path: &str) -> Found {
    let kind = if path.contains('.') {
        Kind::File
    } else {
        Kind::Folder
    };
    Found::at(Path::new(path), &Path::new("/drive").join(path), kind).expect("a name")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walked(drive: &Path, dot_names: DotNames) -> Vec<(String, Kind)> {
        let mut found = Vec::new();
        walk(drive, dot_names, |batch| {
            found.extend(batch);
            true
        });
        let mut named: Vec<(String, Kind)> = found
            .into_iter()
            // Written with `/` on every system, as the tests name them.
            .map(|found| (found.relative.replace('\\', "/"), found.kind))
            .collect();
        named.sort_by(|left, right| left.0.cmp(&right.0));
        named
    }

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("folders");
        std::fs::write(path, text).expect("a file");
    }

    /// A drive that is no git repository: a .gitignore in it still leaves its data out, as in
    /// the owner's Trading Desk, whose 431,251 minute files its .gitignore names. One above the
    /// drive does not: a home folder's `*` would otherwise hide everything.
    #[test]
    fn the_walk_leaves_out_what_the_drives_ignore_files_name_even_outside_a_repository() {
        let home = tempfile::tempdir().expect("a home");
        write(&home.path().join(".gitignore"), "*\n");
        let root = home.path().join("drive");
        write(
            &root.join("Trading Desk/.gitignore"),
            "backtest/minute/\n*.db\n",
        );
        write(&root.join("Trading Desk/backtest/minute/1.json"), "{}");
        write(&root.join("Trading Desk/backtest/report.md"), "# Report");
        write(&root.join("Trading Desk/desk.db"), "");
        write(&root.join("Site/.ignore"), "dist\n");
        write(&root.join("Site/dist/index.html"), "");
        write(&root.join("Site/.git/HEAD"), "ref");
        write(&root.join("Site/.env"), "KEY=1");
        write(&root.join("Plan.md"), "# Plan");
        write(&root.join(".DS_Store"), "");
        assert_eq!(
            walked(&root, DotNames::Hidden),
            [
                ("Plan.md".to_owned(), Kind::File),
                ("Site".to_owned(), Kind::Folder),
                ("Trading Desk".to_owned(), Kind::Folder),
                ("Trading Desk/backtest".to_owned(), Kind::Folder),
                ("Trading Desk/backtest/report.md".to_owned(), Kind::File),
            ]
        );
        // With hidden files shown, dot-names are found as in the tree, but never git's folder.
        let shown = walked(&root, DotNames::Shown);
        assert!(shown.contains(&("Site/.env".to_owned(), Kind::File)));
        assert!(shown.iter().all(|(path, _)| !path.contains(".git/")
            && path != "Site/.git"
            && !path.ends_with(".DS_Store")));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn an_application_is_found_as_one_file_and_not_walked_into() {
        let drive = tempfile::tempdir().expect("a drive");
        write(
            &drive
                .path()
                .join("Builds/Northroom.app/Contents/Info.plist"),
            "",
        );
        assert_eq!(
            walked(drive.path(), DotNames::Hidden),
            [
                ("Builds".to_owned(), Kind::Folder),
                ("Builds/Northroom.app".to_owned(), Kind::File),
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_to_a_folder_is_found_as_a_folder_and_not_walked_into() {
        let drive = tempfile::tempdir().expect("a drive");
        write(&drive.path().join("Real/Plan.md"), "# Plan");
        std::os::unix::fs::symlink(drive.path().join("Real"), drive.path().join("Linked"))
            .expect("a link");
        assert_eq!(
            walked(drive.path(), DotNames::Hidden),
            [
                ("Linked".to_owned(), Kind::Folder),
                ("Real".to_owned(), Kind::Folder),
                ("Real/Plan.md".to_owned(), Kind::File),
            ]
        );
    }

    #[test]
    fn a_walk_stops_when_it_is_no_longer_wanted() {
        let drive = tempfile::tempdir().expect("a drive");
        for index in 0..(BATCH + 10) {
            write(&drive.path().join(format!("data/{index}.json")), "");
        }
        let mut batches = 0;
        walk(drive.path(), DotNames::Hidden, |_| {
            batches += 1;
            false
        });
        assert_eq!(batches, 1, "no batch after the first was refused");
    }

    fn found(paths: &[&str]) -> Walk {
        Walk::of(paths.iter().map(|path| found_by_name(path)).collect())
    }

    fn best(walk: &Walk, needle: &str, space: Option<&str>) -> Vec<String> {
        walk.best(needle, space.map(Path::new), 50)
            .into_iter()
            .map(|(_, found)| found.relative)
            .collect()
    }

    #[test]
    fn a_found_entry_knows_its_name_and_folder_as_written() {
        let found = found_by_name("Garage Clean Out Business/Website/Website Plan.md");
        assert_eq!(
            (found.name(), found.within(), found.depth, found.glyph),
            (
                "Website Plan.md",
                "Garage Clean Out Business/Website",
                3,
                Glyph::FileText
            )
        );
        let top = found_by_name("Ideas");
        assert_eq!(
            (top.name(), top.within(), top.glyph),
            ("Ideas", "", Glyph::Folder)
        );
        assert_eq!(
            Found::at(Path::new(""), Path::new("/drive"), Kind::Folder),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_name_that_is_not_unicode_text_is_not_found() {
        use std::os::unix::ffi::OsStrExt;
        let name = std::ffi::OsStr::from_bytes(b"plan \xff.md");
        assert_eq!(
            Found::at(Path::new(name), &Path::new("/drive").join(name), Kind::File),
            None
        );
    }

    #[test]
    fn a_name_that_holds_what_is_typed_ranks_above_a_path_that_does() {
        let walk = found(&[
            "Rust Short Film/Shots/shot-01.png",
            "Garage Clean Out Business/Website/Website Plan.md",
            "Garage Clean Out Business/Business Plan.md",
            "Ideas/Business-Plans.html",
            "Rust Short Film/Series Plan.md",
            "Personal/Career/Planner.csv",
            "Website Plans old",
        ]);
        assert_eq!(
            best(&walk, "plan", None),
            [
                "Personal/Career/Planner.csv",
                "Website Plans old",
                "Garage Clean Out Business/Business Plan.md",
                "Ideas/Business-Plans.html",
                "Rust Short Film/Series Plan.md",
                "Garage Clean Out Business/Website/Website Plan.md",
            ],
            "a prefix, then word starts by depth and path"
        );
        assert_eq!(
            best(&walk, "garage plan", None),
            [
                "Garage Clean Out Business/Business Plan.md",
                "Garage Clean Out Business/Website/Website Plan.md",
            ],
            "every word somewhere in the path"
        );
        assert_eq!(
            best(&walk, "rust", None),
            [
                "Rust Short Film/Series Plan.md",
                "Rust Short Film/Shots/shot-01.png"
            ],
            "a folder's name finds what is in it"
        );
        assert_eq!(
            best(&walk, "srpl", None),
            ["Rust Short Film/Series Plan.md"]
        );
        assert!(
            best(&walk, "", None).is_empty(),
            "nothing until something is typed"
        );
        assert!(best(&walk, "zzz", None).is_empty());
        let page = found_by_name("Rust Short Film/Series Plan.md");
        assert_eq!(
            page.score("series plan"),
            1000,
            "a page's title, as its row shows it"
        );
        assert_eq!(page.score("series plan.md"), 1000, "and its name");
    }

    #[test]
    fn on_a_tie_the_shown_space_comes_first_and_only_the_best_are_kept() {
        let walk = found(&["Ideas/Plan.md", "Website/Plan.md", "Plan.md"]);
        assert_eq!(
            best(&walk, "plan.md", Some("Website")),
            ["Website/Plan.md", "Plan.md", "Ideas/Plan.md"]
        );
        let two: Vec<String> = walk
            .best("plan.md", Some(Path::new("Website")), 2)
            .into_iter()
            .map(|(_, found)| found.relative)
            .collect();
        assert_eq!(
            two,
            ["Website/Plan.md", "Plan.md"],
            "the best two, in order"
        );
        assert!(walk.best("plan", None, 0).is_empty());
        assert_eq!(walk.count(), 3);
    }

    #[test]
    fn what_arrives_is_ranked_again_when_it_doubles_or_the_walk_ends() {
        let walk = found(&["a.md", "b.md", "c.md"]);
        assert!(walk.grew_since(0) && walk.grew_since(2), "ended with more");
        assert!(!walk.grew_since(3));
        let running = Walk::of(vec![found_by_name("a.md"), found_by_name("b.md")]);
        running.shared.ended.store(false, Ordering::Release);
        assert!(
            running.grew_since(0) && running.grew_since(1),
            "twice as many"
        );
        running.shared.found.relock().push(found_by_name("c.md"));
        assert!(!running.grew_since(2), "half as many again, while it runs");
    }
}
