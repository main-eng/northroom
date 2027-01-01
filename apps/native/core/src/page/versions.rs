//! The earlier versions of each widget's page, so that one an agent changed for the worse can go
//! back (ADR-0038): from the notice of what went wrong in it (`page::faults`), or by an agent that
//! is asked to (`sessions::tools`).
//!
//! The page is kept as it loads on Home (`shown`), so it counts for every change whoever made it,
//! and a page that is no widget is never kept. What is kept is the HTML file alone: its data is the
//! person's, and going back leaves it as it is.
//!
//! Each page has a folder in the app's own, by the sum of its path, with that path in `of` and a
//! file for each version, named by when it was written, in milliseconds since 1970. One the person
//! went back from is named `…-left`: an agent can still bring it back, and going back again passes
//! over it. The version in place is the one that says what the page says now.

use crate::columns::Columns;
use crate::list::local;
use crate::remote::devices::write_private;
use crate::Relock;
use sha2::{Digest, Sha256};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Once};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The most versions of a page that are kept. Past it the one goes that leaves the smallest gap for
/// its age, so the last hour has many and last month still has one.
const MOST: usize = 20;
/// The longest page that is kept, in bytes. A longer one holds its data, such as pictures.
const MOST_BYTES: u64 = 1 << 20;
/// Changes that follow one another sooner than this are one: an agent writes a page, looks at it
/// and writes it again.
const TOGETHER: Duration = Duration::from_secs(60);
/// How long the versions of a page that is no longer there are kept.
const GONE: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// The file that says whose versions a folder has.
const OF: &str = "of";
/// The file that is there from when the page was first found gone.
const GONE_SINCE: &str = "gone";
const PAGE: &str = ".html";
const LEFT: &str = "-left";

/// What an agent is told, and so English.
const NONE_KEPT: &str =
    "Northroom has no earlier version of that page. It keeps those of widgets, \
    from when each was first shown on Home.";
const NOTHING_BEFORE: &str =
    "This is the earliest version of that page Northroom has. It has those \
    written at: ";
const SAME: &str = "That is the version in place now. Northroom has those written at: ";
const NO_TIME: &str = "Say when as 2026-12-31 08:00, in the person's own time.";

/// One at a time: two windows of a page load it together.
static LOCK: Mutex<()> = Mutex::new(());

fn store() -> PathBuf {
    crate::paths::get().support.join("widgets")
}

/// A page of this computer's loads in the window. It is kept as it is, apart from the thread that
/// loads it, when it is a widget and was not seen so before.
pub(crate) fn shown(page: &Path) {
    let page = page.to_owned();
    std::thread::spawn(move || {
        let pinned = |columns: &mut Columns| columns.widgets().iter().any(|pin| pin.path == page);
        if crate::places::with_own(pinned) != Some(true) {
            return;
        }
        let _one = LOCK.relock();
        static TIDY: Once = Once::new();
        TIDY.call_once(|| tidy(&store(), GONE));
        if let Err(why) = Versions::of(&store(), &page).see() {
            eprintln!("widget\tits page was not kept: {why}");
        }
    });
}

/// Whether the widget at `page` can go back (`go_back`).
pub fn has_earlier(page: &Path) -> bool {
    let _one = LOCK.relock();
    Versions::of(&store(), page).has_earlier()
}

/// What going back came to.
#[derive(Debug, PartialEq, Eq)]
pub struct Back {
    /// When the version now in place was written, in the person's own time.
    pub now: String,
    /// The same of every version there is, the oldest first.
    pub kept: Vec<String>,
}

/// Puts the widget at `page` of this computer's drive back as it was before it last changed, or as
/// it was `at` a time. What it says now is kept too. The page loads again by itself, as after any
/// change.
pub(crate) fn go_back(
    columns: &mut Columns,
    page: &Path,
    at: Option<&str>,
) -> Result<Back, String> {
    let _one = LOCK.relock();
    Versions::of(&store(), page).go_back(at, |bytes| {
        let workspace = columns.workspace();
        let id = workspace.id_at(page).map_err(|why| why.to_string())?;
        let written = workspace.write_bytes(&id, bytes);
        written.map_err(|why| why.to_string())
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Version {
    /// When it was written, in milliseconds since 1970.
    at: u64,
    left: bool,
}

impl Version {
    fn read(name: &str) -> Option<Self> {
        let name = name.strip_suffix(PAGE)?;
        let (at, left) = match name.strip_suffix(LEFT) {
            Some(at) => (at, true),
            None => (name, false),
        };
        let at = at.parse().ok()?;
        Some(Self { at, left })
    }

    fn name(self) -> String {
        let left = if self.left { LEFT } else { "" };
        format!("{}{left}{PAGE}", self.at)
    }

    /// When it was written as the person's clock said it: "2026-12-31 08:00:12".
    fn clock(self) -> String {
        let seconds = i64::try_from(self.at / 1000).unwrap_or_default();
        local(seconds).map_or_else(String::new, |at| {
            let (year, month, day) = (at.year, at.month + 1, at.day);
            let (hour, minute, second) = (at.hour, at.minute, at.second);
            format!("{year:04}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}")
        })
    }
}

fn clocks(all: &[Version]) -> Vec<String> {
    all.iter().map(|version| version.clock()).collect()
}

/// The version before the one at `now` among `all` that the person did not go back from.
fn earlier(all: &[Version], now: usize) -> Option<usize> {
    all[..now].iter().rposition(|version| !version.left)
}

/// What the page at `path` says, where it is one to keep.
fn says(path: &Path) -> io::Result<Vec<u8>> {
    let about = std::fs::metadata(path)?;
    let refused = |why: &str| Err(io::Error::other(why.to_owned()));
    if !about.is_file() {
        return refused("it is not a file");
    }
    if about.len() > MOST_BYTES {
        return refused("it is longer than 1 MB");
    }
    let says = std::fs::read(path)?;
    match says.is_empty() {
        // It is being written.
        true => refused("it is empty"),
        false => Ok(says),
    }
}

fn millis(at: SystemTime) -> u64 {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// When the file at `path`, which came after one of `last`, was written, in milliseconds since 1970.
/// A file put in another's place, as by a copy or out of a backup, keeps a time of its own, which
/// may be from before that one or still to come: it is from now.
fn written(path: &Path, last: Option<u64>) -> u64 {
    let now = millis(SystemTime::now());
    let at = std::fs::metadata(path).and_then(|about| about.modified());
    let at = at.map_or(now, millis);
    let is_told = at <= now && last.is_none_or(|last| at > last);
    let at = if is_told { at } else { now };
    at.max(last.map_or(0, |last| last.saturating_add(1)))
}

/// Whether the file at `path` was there for a moment only.
fn is_new(path: &Path) -> bool {
    let at = std::fs::metadata(path).and_then(|about| about.modified());
    at.is_ok_and(|at| at.elapsed().is_ok_and(|since| since < TOGETHER))
}

/// The versions of one page.
struct Versions<'a> {
    page: &'a Path,
    folder: PathBuf,
}

impl<'a> Versions<'a> {
    fn of(store: &Path, page: &'a Path) -> Self {
        let sum = Sha256::digest(page.as_os_str().as_encoded_bytes());
        let name: String = sum[..16].iter().map(|byte| format!("{byte:02x}")).collect();
        let folder = store.join(name);
        Self { page, folder }
    }

    /// The versions there are, the oldest first.
    fn all(&self) -> Vec<Version> {
        let held = std::fs::read_dir(&self.folder).into_iter().flatten();
        let names = held.flatten().map(|entry| entry.file_name());
        let mut all: Vec<Version> = names
            .filter_map(|name| Version::read(name.to_str()?))
            .collect();
        all.sort_by_key(|version| version.at);
        all
    }

    fn file(&self, version: Version) -> PathBuf {
        self.folder.join(version.name())
    }

    /// Which of `all` says what the page `says`.
    fn find(&self, all: &[Version], says: &[u8]) -> Option<usize> {
        all.iter().rposition(|&version| {
            let file = self.file(version);
            let long = std::fs::metadata(&file).map(|about| about.len());
            long.is_ok_and(|long| long == says.len() as u64)
                && std::fs::read(&file).is_ok_and(|kept| kept == says)
        })
    }

    /// Whether there is one to go back to. What can't be kept is not written over, so a page too long
    /// to keep has none.
    fn has_earlier(&self) -> bool {
        let Ok(says) = says(self.page) else {
            return false;
        };
        let all = self.all();
        let now = self.find(&all, &says).unwrap_or(all.len());
        earlier(&all, now).is_some()
    }

    /// Keeps what the page says now, and returns the version that is.
    fn see(&self) -> io::Result<usize> {
        let says = says(self.page)?;
        // Its page is there, so what may be kept of when it went is of another time.
        let _ = std::fs::remove_file(self.folder.join(GONE_SINCE));
        let mut all = self.all();
        if let Some(now) = self.find(&all, &says) {
            self.settle(&all, now)?;
            return Ok(now);
        }
        let at = written(self.page, all.last().map(|last| last.at));
        let version = Version { at, left: false };
        if all.is_empty() {
            let of = self.page.to_string_lossy();
            write_private(&self.folder.join(OF), of.as_bytes())?;
        }
        write_private(&self.file(version), &says)?;
        all.push(version);
        self.thin(&mut all)?;
        Ok(all.len() - 1)
    }

    /// The version at `now` of `all` is in place: those after it are what the person went back from.
    fn settle(&self, all: &[Version], now: usize) -> io::Result<()> {
        for (at, &version) in all.iter().enumerate().skip(now) {
            let left = at > now;
            if version.left != left {
                let named = self.file(Version { left, ..version });
                std::fs::rename(self.file(version), named)?;
            }
        }
        Ok(())
    }

    /// Takes out what the newest of `all` takes the place of: the one before it, when that was there
    /// for a moment only, and one more where there are too many. That both were written in one moment
    /// does not say so: a file made beside the widget may take its place weeks later.
    fn thin(&self, all: &mut Vec<Version>) -> io::Result<()> {
        let together = u64::try_from(TOGETHER.as_millis()).unwrap_or(u64::MAX);
        if let [.., _, before, newest] = all[..] {
            let is_one_change = newest.at - before.at < together && is_new(&self.file(before));
            if !before.left && is_one_change {
                all.remove(all.len() - 2);
                std::fs::remove_file(self.file(before))?;
            }
        }
        while all.len() > MOST {
            let newest = all[all.len() - 1].at;
            // The oldest and the newest stay. A gap counts for less the longer ago it is.
            let gap = |&at: &usize| {
                let gap = (all[at + 1].at - all[at - 1].at) as f64;
                gap / (newest - all[at].at).max(1) as f64
            };
            let least = (1..all.len() - 1).min_by(|one, other| gap(one).total_cmp(&gap(other)));
            let Some(least) = least else { break };
            std::fs::remove_file(self.file(all.remove(least)))?;
        }
        Ok(())
    }

    /// As the module's own, the page written by `write`.
    fn go_back(
        &self,
        at: Option<&str>,
        write: impl FnOnce(&[u8]) -> Result<(), String>,
    ) -> Result<Back, String> {
        if self.all().is_empty() {
            return Err(NONE_KEPT.to_owned());
        }
        let unkept = |why: io::Error| format!("The page as it is now could not be kept: {why}");
        let now = self.see().map_err(unkept)?;
        let all = self.all();
        let has = |why: &str| format!("{why}{}", clocks(&all).join(", "));
        let to = match at {
            None => earlier(&all, now),
            Some(at) => {
                let at = clock(at).ok_or(NO_TIME)?;
                // A day or a minute is taken to its end.
                let by = |version: &Version| version.clock().get(..at.len()) <= Some(&*at);
                all.iter().rposition(by)
            }
        };
        let to = to.ok_or_else(|| has(NOTHING_BEFORE))?;
        if to == now {
            return Err(has(SAME));
        }
        let bytes = std::fs::read(self.file(all[to])).map_err(|why| why.to_string())?;
        write(&bytes)?;
        if let Err(why) = self.settle(&all, to) {
            // The page is back, and what it says tells which version it is.
            eprintln!("widget\tits versions were not put in order: {why}");
        }
        Ok(Back {
            now: all[to].clock(),
            kept: clocks(&all),
        })
    }
}

/// A time as an agent writes it, as `Version::clock` does, whole or cut short: `None` for any
/// other.
fn clock(said: &str) -> Option<String> {
    const LIKE: &str = "0000-00-00 00:00:00";
    let said = said.trim().replacen('T', " ", 1);
    let like = |(one, like): (char, char)| match like {
        '0' => one.is_ascii_digit(),
        _ => one == like,
    };
    let whole = ["0000-00-00", "0000-00-00 00:00", LIKE];
    let long = whole.iter().any(|whole| whole.len() == said.len());
    (long && said.chars().zip(LIKE.chars()).all(like)).then_some(said)
}

/// Removes the versions in `store` of each page that is gone, `gone` after it was first found so: a
/// disk that is not there now comes back.
fn tidy(store: &Path, gone: Duration) {
    for folder in std::fs::read_dir(store).into_iter().flatten().flatten() {
        let folder = folder.path();
        let Ok(page) = std::fs::read_to_string(folder.join(OF)) else {
            continue;
        };
        let since = folder.join(GONE_SINCE);
        if Path::new(&page).exists() {
            let _ = std::fs::remove_file(&since);
            continue;
        }
        let found = std::fs::metadata(&since).and_then(|about| about.modified());
        match found.map(|at| at.elapsed().unwrap_or_default()) {
            Ok(past) if past >= gone => drop(std::fs::remove_dir_all(&folder)),
            Ok(_) => {}
            Err(_) => drop(write_private(&since, b"")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const MINUTE: u64 = 60_000;
    /// Some day long gone: a page can't be from a time to come.
    const DAY: u64 = 1_767_225_600_000;

    struct Kept {
        _root: tempfile::TempDir,
        store: PathBuf,
        page: PathBuf,
    }

    impl Kept {
        fn new() -> Self {
            let root = tempfile::tempdir().expect("folder");
            let page = root.path().join("Habits.html");
            let store = root.path().join("widgets");
            Self {
                store,
                page,
                _root: root,
            }
        }

        fn versions(&self) -> Versions<'_> {
            Versions::of(&self.store, &self.page)
        }

        /// The page says `says`, written at `at`, and is shown.
        fn shows(&self, says: &str, at: u64) {
            fs::write(&self.page, says).expect("written");
            let file = fs::File::options().write(true).open(&self.page);
            let at = UNIX_EPOCH + Duration::from_millis(at);
            file.and_then(|file| file.set_modified(at)).expect("dated");
            self.versions().see().expect("kept");
        }

        fn back(&self, at: Option<&str>) -> Result<String, String> {
            let write = |bytes: &[u8]| fs::write(&self.page, bytes).map_err(|why| why.to_string());
            self.versions().go_back(at, write)?;
            Ok(fs::read_to_string(&self.page).expect("read"))
        }

        /// What each version says, the oldest first.
        fn kept(&self) -> Vec<String> {
            let versions = self.versions();
            let all = versions.all().into_iter();
            all.map(|version| fs::read_to_string(versions.file(version)).expect("read"))
                .collect()
        }
    }

    #[test]
    fn a_widget_goes_back_a_change_at_a_time_and_to_none_it_was_taken_back_from() {
        let it = Kept::new();
        assert_eq!(it.back(None), Err(NONE_KEPT.to_owned()));
        for (n, says) in ["a", "b", "c"].into_iter().enumerate() {
            it.shows(says, DAY + n as u64 * 10 * MINUTE);
        }
        assert_eq!(it.back(None).as_deref(), Ok("b"));
        // It loads again, as it does in the app, and is no new version.
        it.versions().see().expect("seen");
        assert_eq!(it.kept(), ["a", "b", "c"]);
        // A change after that is one of `b`: `c` is not what it goes back to.
        it.shows("d", DAY + 60 * MINUTE);
        assert_eq!(it.back(None).as_deref(), Ok("b"));
        assert_eq!(it.back(None).as_deref(), Ok("a"));
        let none = it.back(None).expect_err("the first");
        assert!(none.starts_with(NOTHING_BEFORE), "{none}");
        assert_eq!(it.kept(), ["a", "b", "c", "d"]);
        // Put back by hand, one that was left is in place again.
        it.shows("d", DAY + 90 * MINUTE);
        assert_eq!(it.back(None).as_deref(), Ok("a"));
    }

    #[test]
    fn a_widget_goes_back_to_how_it_was_at_a_time() {
        let it = Kept::new();
        for (n, says) in ["a", "b", "c"].into_iter().enumerate() {
            it.shows(says, DAY + n as u64 * 10 * MINUTE);
        }
        let when: Vec<String> = clocks(&it.versions().all());
        assert_eq!(it.back(Some(&when[0])).as_deref(), Ok("a"));
        // What it was taken back from is still there for the asking.
        assert_eq!(it.back(Some(&when[2])).as_deref(), Ok("c"));
        assert_eq!(it.back(Some(&when[1][..16])).as_deref(), Ok("b"));
        // A minute and a day are taken to their ends.
        assert_eq!(it.back(Some(&when[2][..10])).as_deref(), Ok("c"));
        let same = it.back(Some(&when[2].replace(' ', "T")));
        assert!(same.expect_err("as it is").starts_with(SAME));
        let before = it.back(Some("2020-01-01"));
        assert!(before.expect_err("none").starts_with(NOTHING_BEFORE));
        for odd in ["this morning", "", "2026-12-31T08:00Z", "08:00"] {
            assert_eq!(it.back(Some(odd)), Err(NO_TIME.to_owned()), "{odd}");
        }
    }

    #[test]
    fn what_is_in_place_is_kept_before_it_is_taken_back() {
        let it = Kept::new();
        it.shows("a", DAY);
        // Home was not in sight, so nobody saw it change.
        fs::write(&it.page, "b").expect("written");
        assert_eq!(it.back(None).as_deref(), Ok("a"));
        assert_eq!(it.kept(), ["a", "b"]);
        // One that can't be kept is not written over, and no way back is offered.
        it.shows("c", DAY + 60 * MINUTE);
        assert!(it.versions().has_earlier());
        fs::write(&it.page, vec![b'x'; 2 << 20]).expect("written");
        assert!(!it.versions().has_earlier());
        assert!(it.back(None).is_err());
        assert_eq!(fs::metadata(&it.page).expect("there").len(), 2 << 20);
    }

    #[test]
    fn a_page_written_again_and_again_in_one_go_is_one_change() {
        let it = Kept::new();
        it.shows("a", DAY);
        for (n, says) in ["b", "c", "d"].into_iter().enumerate() {
            it.shows(says, DAY + 30 * MINUTE + n as u64 * MINUTE / 2);
        }
        assert_eq!(it.kept(), ["a", "d"]);
        // The first there is stays, however soon the next comes.
        let it = Kept::new();
        it.shows("a", DAY);
        it.shows("b", DAY + 1);
        assert_eq!(it.kept(), ["a", "b"]);
    }

    /// A copy, a backup and a file moved into place each keep the time they were written at.
    #[test]
    fn a_file_put_in_a_widget_s_place_with_a_time_of_its_own_loses_nothing() {
        // From before what it takes the place of, and from the same minute, both of it weeks ago.
        for before_or_after in [DAY - 60 * MINUTE, DAY + 30 * MINUTE + MINUTE / 2] {
            let it = Kept::new();
            it.shows("a", DAY);
            it.shows("b", DAY + 30 * MINUTE);
            let versions = it.versions();
            let b = versions.file(versions.all()[1]);
            let file = fs::File::options().write(true).open(b).expect("b");
            let weeks_ago = UNIX_EPOCH + Duration::from_millis(DAY);
            file.set_modified(weeks_ago).expect("dated");
            drop(file);
            it.shows("c", before_or_after);
            assert_eq!(it.kept(), ["a", "b", "c"]);
            assert_eq!(it.back(None).as_deref(), Ok("b"));
        }
    }

    #[test]
    fn a_page_a_job_writes_every_hour_keeps_its_last_hours_and_its_first() {
        let it = Kept::new();
        let hours = 24 * 30;
        for n in 0..hours {
            it.shows(&n.to_string(), DAY + n * 60 * MINUTE);
        }
        let kept = it.kept();
        let kept: Vec<u64> = kept.iter().map(|says| says.parse().expect("n")).collect();
        assert_eq!(kept.len(), MOST);
        assert_eq!((kept[0], kept[MOST - 1]), (0, hours - 1));
        assert_eq!(kept[MOST - 2], hours - 2, "{kept:?}");
        // There is one from each of the last days and weeks.
        for (ago, near) in [(24, 24), (24 * 7, 24 * 5), (24 * 14, 24 * 10)] {
            let then = hours - 1 - ago;
            assert!(
                kept.iter().any(|n| n.abs_diff(then) <= near / 2),
                "{ago}: {kept:?}"
            );
        }
    }

    #[test]
    fn a_page_s_versions_go_a_while_after_it_does() {
        let it = Kept::new();
        it.shows("a", DAY);
        let folder = it.versions().folder;
        tidy(&it.store, Duration::ZERO);
        assert!(folder.exists(), "its page is there");
        // Found gone for the first time, however old its versions are: from now on it counts.
        for _ in 0..2 {
            fs::remove_file(&it.page).expect("removed");
            tidy(&it.store, Duration::ZERO);
            assert!(folder.exists());
            // The disk it is on comes back.
            fs::write(&it.page, "a").expect("there again");
            tidy(&it.store, Duration::ZERO);
        }
        fs::remove_file(&it.page).expect("removed");
        for _ in 0..2 {
            tidy(&it.store, GONE);
        }
        assert!(folder.exists());
        // It is made again, and shown, and goes again.
        it.shows("b", DAY + 60 * MINUTE);
        fs::remove_file(&it.page).expect("removed");
        tidy(&it.store, Duration::ZERO);
        assert!(folder.exists(), "that counts anew");
        tidy(&it.store, Duration::ZERO);
        assert!(!folder.exists());
    }
}
