//! Live HTML pages from the drive. A page reloads when its file, or a file from its folder that
//! it read, changes on disk. Those folders are watched alongside the drive (`watch`), so any
//! change redraws the window, and the page compares file times with the ones from its last
//! load. A database a page queried (`page::host`) is different: its folder is watched too, but
//! the page is told of the change instead of reloading, and so is its write-ahead log, for a
//! program that keeps it open. The pages listed here are this
//! computer's window's only: a device's live page (`remote::live`) keeps its own `Reads` and
//! looks at its files and databases a few times a second, so it adds no folder to the window's
//! watch.

use crate::sheets::database::beside;
use crate::Relock;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

/// One open page of this computer's window. The same file can be open twice while one view
/// hands over to another (beside the column and filling the tab), so each page has its own id.
struct Page {
    id: u64,
    reads: Reads,
}

/// A page's file and the files from its folder it read, with their modified times at the last
/// look: what says the page should load again. A phone's live page (`remote::live`) keeps one
/// too.
pub struct Reads {
    file: PathBuf,
    /// Its file's version at the last look.
    version: Version,
    /// The files it read, by path, each with its version at the last look: each file once, found
    /// by its path when the page reads it again, as a page that reads as it runs does.
    read: BTreeMap<PathBuf, Version>,
}

/// A file's modified time and size, `None` while it is not there. Each file is looked at
/// apart: a newer page must not hide the removal or replacement of an older stylesheet, image
/// or script.
type Version = Option<(SystemTime, u64)>;

fn version_of(path: &Path) -> Version {
    let stat = std::fs::metadata(path).ok()?;
    Some((stat.modified().ok()?, stat.len()))
}

/// Whether the file at `path` is no longer at version `known`, which becomes its version now.
fn moved_on(path: &Path, known: &mut Version) -> bool {
    let now = version_of(path);
    std::mem::replace(known, now) != now
}

impl Reads {
    /// A page of `file` that has read nothing yet.
    pub fn new(file: &Path) -> Self {
        Self {
            file: file.to_owned(),
            version: version_of(file),
            read: BTreeMap::new(),
        }
    }

    /// Watches the files of `served` (paths in its folder) not watched yet, from their times
    /// now: a page that reads as it runs is followed without a load to mark.
    pub fn track(&mut self, served: &[String]) {
        let folder = self.folder().to_owned();
        for name in served {
            self.follow(folder.join(name));
        }
    }

    /// Watches `file` from its time now, unless it is watched already.
    fn follow(&mut self, file: PathBuf) {
        self.read
            .entry(file)
            .or_insert_with_key(|path| version_of(path));
    }

    /// Whether its file or a file it read changed since the last look. Each change is reported
    /// once; the new times become the baseline for the next look.
    pub fn changed(&mut self) -> bool {
        let mut changed = moved_on(&self.file, &mut self.version);
        // Update every baseline even when several files changed together.
        for (path, version) in &mut self.read {
            changed |= moved_on(path, version);
        }
        changed
    }

    fn folder(&self) -> &Path {
        self.file.parent().unwrap_or(Path::new(""))
    }

    /// The folders of its file and of the files it read, duplicates included.
    fn folders(&self) -> impl Iterator<Item = &Path> {
        std::iter::once(&self.file)
            .chain(self.read.keys())
            .filter_map(|path| path.parent())
    }
}

/// The most databases watched at once. Each may hold a file handle, of which a program has few, and
/// a page can name any number.
const MOST_ASKED: usize = 32;

/// The open pages, the next page id, and the databases they queried.
#[derive(Default)]
pub struct Pages(Vec<Page>, u64, Vec<PathBuf>);

impl Pages {
    /// Records a newly opened page of `file`, which has read nothing yet. Returns its id.
    pub fn open(&mut self, file: &Path) -> u64 {
        self.1 += 1;
        self.0.push(Page {
            id: self.1,
            reads: Reads::new(file),
        });
        self.1
    }

    /// The open pages of `page` are about to read `file`, as they load or at any time after.
    /// Whether nothing in its folder was watched before, so what is watched is to be synced.
    pub fn read(&mut self, page: &Path, file: &Path) -> bool {
        let is_new = !self.watched().any(|folder| Some(folder) == file.parent());
        let mut is_read = false;
        for open in self.0.iter_mut().filter(|open| open.reads.file == page) {
            open.reads.follow(file.to_owned());
            is_read = true;
        }
        is_read && is_new
    }

    /// Whether a file page `id` read changed since it read it. Each change is reported once; the
    /// new times become the baseline for the next check.
    pub fn changed(&mut self, id: u64) -> bool {
        self.0
            .iter_mut()
            .find(|page| page.id == id)
            .is_some_and(|page| page.reads.changed())
    }

    /// Forgets page `id`. Closing the last page also drops the databases.
    pub fn close(&mut self, id: u64) {
        self.0.retain(|page| page.id != id);
        if self.0.is_empty() {
            self.2.clear();
        }
    }

    /// Records that a page queried the database `file`, so its folder and its write-ahead log are
    /// watched while any page is open. Whether no page had queried it before, so what is watched
    /// is to be synced.
    pub fn asked(&mut self, file: &Path) -> bool {
        let known = self.2.iter().position(|known| known == file);
        // The one asked longest ago is first, and makes room.
        let gone = known.or((self.2.len() == MOST_ASKED).then_some(0));
        if let Some(gone) = gone {
            self.2.remove(gone);
        }
        self.2.push(file.to_owned());
        known.is_none()
    }

    /// The write-ahead log of each database the open pages queried, there or not. A program that
    /// keeps a database open writes to this alone (`FolderWatch::watch_held`).
    pub fn logs(&self) -> Vec<PathBuf> {
        self.2.iter().map(|file| beside(file, "-wal")).collect()
    }

    /// The folders of the open pages, the files they read and the databases they queried,
    /// without duplicates.
    pub fn folders(&self) -> Vec<PathBuf> {
        let mut folders: Vec<PathBuf> = Vec::new();
        for folder in self.watched() {
            if !folders.iter().any(|known| known == folder) {
                folders.push(folder.to_owned());
            }
        }
        folders
    }

    /// As `folders`, duplicates included.
    fn watched(&self) -> impl Iterator<Item = &Path> {
        let read = self.0.iter().flat_map(|page| page.reads.folders());
        read.chain(self.2.iter().filter_map(|file| file.parent()))
    }
}

static PAGES: Mutex<Pages> = Mutex::new(Pages(Vec::new(), 0, Vec::new()));

pub fn with<T>(action: impl FnOnce(&mut Pages) -> T) -> T {
    action(&mut PAGES.relock())
}

/// The folders the open pages read from, plus their databases' folders.
pub fn folders() -> Vec<PathBuf> {
    with(|pages| pages.folders())
}

/// The write-ahead logs of the databases the open pages queried.
pub fn logs() -> Vec<PathBuf> {
    with(|pages| pages.logs())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn touch(file: &Path, at: u64) {
        std::fs::File::options()
            .write(true)
            .open(file)
            .and_then(|handle| {
                handle.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(at))
            })
            .expect("set the time");
    }

    #[test]
    fn a_page_that_reads_as_it_runs_is_watched_from_each_file_s_first_read() {
        let folder = tempfile::tempdir().expect("folder");
        let page = folder.path().join("index.html");
        let style = folder.path().join("a.css");
        let art = folder.path().join("art/b.png");
        std::fs::create_dir_all(art.parent().unwrap()).unwrap();
        for file in [&page, &style, &art] {
            std::fs::write(file, "x").unwrap();
            touch(file, 1_000);
        }
        let mut reads = Reads::new(&page);
        reads.track(&["a.css".to_owned()]);
        assert!(!reads.changed());
        touch(&style, 2_000);
        // Read again with a new file: the first keeps the time it was last looked at with.
        reads.track(&["a.css".to_owned(), "art/b.png".to_owned()]);
        assert!(reads.changed());
        assert!(!reads.changed(), "told once");
        touch(&art, 2_000);
        assert!(reads.changed());
    }

    #[test]
    fn however_many_databases_a_page_names_the_latest_few_are_watched() {
        let mut pages = Pages::default();
        assert!(pages.asked(Path::new("/drive/mine.db")));
        for at in 0..1_000 {
            assert!(pages.asked(Path::new(&format!("/drive/{at}.db"))));
            assert!(!pages.asked(Path::new("/drive/mine.db")), "still in use");
        }
        let logs = pages.logs();
        assert_eq!(logs.len(), MOST_ASKED);
        assert!(logs.contains(&PathBuf::from("/drive/mine.db-wal")));
        assert!(logs.contains(&PathBuf::from("/drive/999.db-wal")));
    }

    #[test]
    fn a_page_loads_again_when_it_or_a_file_it_read_changes_once_for_each_change() {
        let folder = tempfile::tempdir().expect("folder");
        let page = folder.path().join("index.html");
        let art = folder.path().join("assets/art.png");
        std::fs::create_dir_all(art.parent().unwrap()).unwrap();
        std::fs::write(&page, "<p>hi</p>").unwrap();
        std::fs::write(&art, "png").unwrap();
        touch(&page, 1_000);
        touch(&art, 1_000);
        let mut pages = Pages::default();
        let id = pages.open(&page);
        assert!(pages.read(&page, &art), "its folder is to be watched");
        assert!(!pages.read(&page, &art), "it is");
        assert!(!pages.changed(id));
        touch(&art, 2_000);
        assert!(pages.changed(id));
        assert!(!pages.changed(id), "told once");
        touch(&page, 3_000);
        assert!(pages.changed(id));
        assert_eq!(
            pages.folders(),
            [folder.path().to_owned(), folder.path().join("assets")]
        );
        // The same file opens again as the first view hands over; closing the first keeps it watched.
        let again = pages.open(&page);
        pages.close(id);
        assert!(!pages.changed(id));
        touch(&page, 4_000);
        assert!(pages.changed(again));
        pages.close(again);
        assert!(pages.folders().is_empty());
    }

    #[test]
    fn a_newer_page_does_not_hide_changes_to_older_assets() {
        let folder = tempfile::tempdir().expect("folder");
        let page = folder.path().join("index.html");
        let style = folder.path().join("style.css");
        std::fs::write(&page, "<p>hi</p>").expect("page");
        std::fs::write(&style, "p {}").expect("style");
        touch(&page, 3_000);
        touch(&style, 1_000);
        let mut pages = Pages::default();
        let id = pages.open(&page);
        assert!(!pages.read(&page, &style), "its folder is the page's own");
        touch(&style, 2_000);
        assert!(pages.changed(id));
        std::fs::remove_file(&style).expect("remove");
        assert!(pages.changed(id));
        assert!(!pages.changed(id));
        std::fs::write(&style, "p { color: red }").expect("restore");
        touch(&style, 2_000);
        touch(&page, 4_000);
        assert!(pages.changed(id));
        assert!(!pages.changed(id), "one reload for both files");
        std::fs::write(&style, "p {}").expect("shorter");
        touch(&style, 2_000);
        assert!(pages.changed(id), "size changed at the same timestamp");
    }

    #[test]
    fn the_folder_of_a_database_a_page_asked_is_watched_until_the_last_page_closes() {
        let folder = tempfile::tempdir().expect("folder");
        let page = folder.path().join("index.html");
        std::fs::write(&page, "<p>hi</p>").unwrap();
        let mut pages = Pages::default();
        let id = pages.open(&page);
        assert!(pages.asked(&folder.path().join("data/app.sqlite")));
        assert!(pages.asked(&folder.path().join("data/other.sqlite")));
        assert!(pages.asked(&folder.path().join("app.sqlite")));
        assert!(!pages.asked(&folder.path().join("app.sqlite")), "told once");
        assert_eq!(
            pages.folders(),
            [folder.path().to_owned(), folder.path().join("data")]
        );
        assert_eq!(
            pages.logs(),
            [
                "data/app.sqlite-wal",
                "data/other.sqlite-wal",
                "app.sqlite-wal"
            ]
            .map(|log| folder.path().join(log))
        );
        pages.close(id);
        assert!(pages.folders().is_empty());
        assert!(pages.logs().is_empty());
    }

    #[test]
    fn a_file_it_did_not_read_is_none_of_its_business() {
        let folder = tempfile::tempdir().expect("folder");
        let page = folder.path().join("index.html");
        let other = folder.path().join("notes.txt");
        std::fs::write(&page, "<p>hi</p>").unwrap();
        std::fs::write(&other, "x").unwrap();
        touch(&page, 1_000);
        let mut pages = Pages::default();
        let id = pages.open(&page);
        touch(&other, 5_000);
        assert!(!pages.changed(id));
        // What another page reads is that page's.
        let its = pages.open(&folder.path().join("other.html"));
        assert!(!pages.read(&folder.path().join("other.html"), &other));
        touch(&other, 6_000);
        assert!(!pages.changed(id));
        assert!(pages.changed(its));
    }
}
