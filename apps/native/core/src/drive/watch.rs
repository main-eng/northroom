//! Watches the folders the tree lists, so changes from anything (Finder, an agent in a
//! terminal, another app) show up without a refresh.

use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::mpsc;
#[cfg(target_os = "macos")]
use std::sync::Arc;
use std::time::Duration;

/// The least time between two tellings of a watch. What comes meanwhile is told as one change, so
/// a program that writes a thousand times a second redraws the window 20 times at most, and its
/// last write is still told.
const REST: Duration = Duration::from_millis(50);

pub struct FolderWatch {
    watcher: RecommendedWatcher,
    watched: BTreeSet<PathBuf>,
    #[cfg(target_os = "macos")]
    changed: Arc<dyn Fn() + Send + Sync>,
    /// The files watched one by one, once there is one (`watch_held`).
    #[cfg(target_os = "macos")]
    held: Option<held::HeldFiles>,
}

impl FolderWatch {
    /// Calls `changed` on a thread of its own whenever a watched folder's contents change: at
    /// once, then again only after a `REST`, however many changes came meanwhile. The last of
    /// them is always told.
    /// Opens and reads are ignored: Linux reports every open of a watched folder, and the
    /// columns' own relisting after a change would loop.
    pub fn start(changed: impl Fn() + Send + 'static) -> notify::Result<Self> {
        Self::resting(changed, || REST)
    }

    /// As `start`, resting as long as `rest` says each time.
    pub fn resting(
        changed: impl Fn() + Send + 'static,
        rest: impl Fn() -> Duration + Send + 'static,
    ) -> notify::Result<Self> {
        // Room for one: a change while one waits to be told is told with it.
        let (tell, told) = mpsc::sync_channel::<()>(1);
        std::thread::Builder::new()
            .name("folder-news".to_owned())
            .spawn(move || {
                while told.recv().is_ok() {
                    changed();
                    std::thread::sleep(rest());
                }
            })
            .map_err(notify::Error::io)?;
        let changed = move || {
            let _ = tell.try_send(());
        };
        #[cfg(target_os = "macos")]
        let changed = Arc::new(changed);
        #[cfg(target_os = "macos")]
        let told: Arc<dyn Fn() + Send + Sync> = changed.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            if event.is_ok_and(|event| !matches!(event.kind, notify::EventKind::Access(_))) {
                changed();
            }
        })?;
        Ok(Self {
            watcher,
            watched: BTreeSet::new(),
            #[cfg(target_os = "macos")]
            changed: told,
            #[cfg(target_os = "macos")]
            held: None,
        })
    }

    /// Watches exactly `files` for writes by a program that keeps them open, as one does a
    /// database's write-ahead log. FSEvents reports a write only once the writer closes the
    /// file, so on a Mac a folder's watch hears nothing of such a program until it ends. Other
    /// systems report each write to the folder's watch, and this does nothing there.
    ///
    /// A file that is not there is left out. Its folder's watch tells when it is made, and the
    /// next call then takes it in.
    ///
    /// Never name a database itself here, only its log: closing any handle on a file drops the
    /// locks this process holds on it, and SQLite locks the database (sqlite.org/howtocorrupt).
    pub fn watch_held(&mut self, files: &[PathBuf]) {
        #[cfg(target_os = "macos")]
        {
            if self.held.is_none() && !files.is_empty() {
                match held::HeldFiles::start(Arc::clone(&self.changed)) {
                    Ok(held) => self.held = Some(held),
                    Err(error) => eprintln!("open databases are not being watched: {error}"),
                }
            }
            // What was written before a file was watched has been told by nobody.
            if self.held.as_mut().is_some_and(|held| held.watch(files)) {
                (self.changed)();
            }
        }
        #[cfg(not(target_os = "macos"))]
        let _ = files;
    }

    /// Watches exactly `folders`, non-recursively. Returns those it could not: one the system has
    /// no watch left for, or one that is not there, as where a page asks for a file in a folder
    /// nobody made.
    pub fn watch(&mut self, folders: &[PathBuf]) -> BTreeSet<PathBuf> {
        let wanted: BTreeSet<_> = folders.iter().cloned().collect();
        for gone in self.watched.difference(&wanted) {
            let _ = self.watcher.unwatch(gone);
        }
        // A folder can disappear between listing and watching. Retry it on the next
        // update instead of treating a failed registration as an active watch.
        let (watched, unwatched) = wanted.into_iter().partition(|path| {
            self.watched.contains(path)
                || self
                    .watcher
                    .watch(path, RecursiveMode::NonRecursive)
                    .is_ok()
        });
        self.watched = watched;
        unwatched
    }
}

/// Single files watched through kqueue, which tells of each write as it is made.
#[cfg(target_os = "macos")]
mod held {
    use super::REST;
    use std::collections::BTreeMap;
    use std::fs::File;
    use std::io;
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    use std::path::{Path, PathBuf};
    use std::sync::Arc;

    /// The event that ends the thread, apart from the files' by its filter.
    const END: usize = 0;

    pub struct HeldFiles {
        queue: Arc<OwnedFd>,
        /// The watched files, each by the handle that watches it. Closing one ends its watch.
        open: BTreeMap<PathBuf, File>,
    }

    fn event(ident: usize, filter: i16, flags: u16, fflags: u32) -> libc::kevent {
        libc::kevent {
            ident,
            filter,
            flags,
            fflags,
            data: 0,
            udata: std::ptr::null_mut(),
        }
    }

    fn submit(queue: RawFd, change: &libc::kevent) -> io::Result<()> {
        // SAFETY: `change` is one event, no events are asked for, and `queue` is open.
        let done =
            unsafe { libc::kevent(queue, change, 1, std::ptr::null_mut(), 0, std::ptr::null()) };
        if done < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Waits for the next event and returns its filter, or `None` when the queue fails.
    fn next(queue: RawFd) -> Option<i16> {
        let mut heard = event(0, 0, 0, 0);
        loop {
            // SAFETY: `heard` has room for the one event asked for, and `queue` is open.
            let count = unsafe {
                libc::kevent(queue, std::ptr::null(), 0, &mut heard, 1, std::ptr::null())
            };
            if count > 0 {
                return Some(heard.filter);
            }
            if io::Error::last_os_error().kind() != io::ErrorKind::Interrupted {
                return None;
            }
        }
    }

    impl HeldFiles {
        pub fn start(changed: Arc<dyn Fn() + Send + Sync>) -> io::Result<Self> {
            // SAFETY: `kqueue` takes nothing; the handle it returns is owned here alone.
            let queue = unsafe {
                let queue = libc::kqueue();
                if queue < 0 {
                    return Err(io::Error::last_os_error());
                }
                Arc::new(OwnedFd::from_raw_fd(queue))
            };
            submit(
                queue.as_raw_fd(),
                &event(END, libc::EVFILT_USER, libc::EV_ADD | libc::EV_CLEAR, 0),
            )?;
            let heard = Arc::clone(&queue);
            std::thread::Builder::new()
                .name("held-files".to_owned())
                .spawn(move || {
                    while next(heard.as_raw_fd()) == Some(libc::EVFILT_VNODE) {
                        changed();
                        std::thread::sleep(REST);
                    }
                })?;
            Ok(Self {
                queue,
                open: BTreeMap::new(),
            })
        }

        /// Watches exactly the `files` that are there. Whether one is watched that was not.
        pub fn watch(&mut self, files: &[PathBuf]) -> bool {
            // A file made anew under the same name is another file.
            self.open
                .retain(|path, file| files.contains(path) && is_still(path, file));
            let mut joined = false;
            for path in files {
                if self.open.contains_key(path) {
                    continue;
                }
                if let Ok(file) = self.join(path) {
                    self.open.insert(path.clone(), file);
                    joined = true;
                }
            }
            joined
        }

        fn join(&self, path: &Path) -> io::Result<File> {
            // Opened for its events alone, a file does not keep its disk from being ejected. A
            // pipe in its place would hold a plain open for ever.
            let file = File::options()
                .read(true)
                .custom_flags(libc::O_EVTONLY | libc::O_NONBLOCK)
                .open(path)?;
            if !file.metadata()?.is_file() {
                return Err(io::ErrorKind::InvalidInput.into());
            }
            submit(
                self.queue.as_raw_fd(),
                &event(
                    file.as_raw_fd() as usize,
                    libc::EVFILT_VNODE,
                    libc::EV_ADD | libc::EV_CLEAR,
                    libc::NOTE_WRITE | libc::NOTE_EXTEND,
                ),
            )?;
            Ok(file)
        }
    }

    /// Whether the file at `path` is the one `file` has open.
    fn is_still(path: &Path, file: &File) -> bool {
        let (Ok(now), Ok(then)) = (std::fs::metadata(path), file.metadata()) else {
            return false;
        };
        (now.dev(), now.ino()) == (then.dev(), then.ino())
    }

    impl Drop for HeldFiles {
        fn drop(&mut self) {
            let end = event(END, libc::EVFILT_USER, 0, libc::NOTE_TRIGGER);
            let _ = submit(self.queue.as_raw_fd(), &end);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::FolderWatch;
    use crate::sheets::sqlite::{Access, Connection};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    #[test]
    fn listing_and_reading_a_watched_folder_is_no_change_and_a_new_file_is() {
        let folder = tempfile::tempdir().expect("temp dir");
        let root = folder.path().canonicalize().expect("real path");
        std::fs::write(root.join("picture.png"), "pixels").expect("write");
        let told = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&told);
        let mut watch = FolderWatch::start(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        })
        .expect("watch");
        watch.watch(std::slice::from_ref(&root));
        // FSEvents may still report the write from just before the watch began, so only later
        // events count.
        std::thread::sleep(Duration::from_secs(1));
        told.store(0, Ordering::SeqCst);
        // Mimic the columns after a change: list the folder and read its files.
        for _ in 0..3 {
            assert_eq!(std::fs::read_dir(&root).expect("list").count(), 1);
            assert_eq!(
                std::fs::read(root.join("picture.png")).expect("read"),
                b"pixels"
            );
        }
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(
            told.load(Ordering::SeqCst),
            0,
            "a listing or a read was told as a change"
        );
        std::fs::write(root.join("new.txt"), "new").expect("write");
        let deadline = Instant::now() + Duration::from_secs(20);
        while told.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        assert!(
            told.load(Ordering::SeqCst) > 0,
            "a file made in the folder was not told"
        );
    }

    #[test]
    fn a_folder_that_is_not_there_is_said_to_be_unwatched_until_it_is_made() {
        let folder = tempfile::tempdir().expect("temp dir");
        let root = folder.path().canonicalize().expect("real path");
        let mut watch = FolderWatch::start(|| {}).expect("watch");
        let missing = root.join("data");
        let both = [root, missing.clone()];
        assert_eq!(watch.watch(&both), [missing.clone()].into());
        std::fs::create_dir(missing).expect("make");
        assert!(watch.watch(&both).is_empty());
    }

    #[test]
    fn a_folder_written_into_all_the_time_is_told_with_rests_and_its_last_change_is_told() {
        let folder = tempfile::tempdir().expect("temp dir");
        let root = folder.path().canonicalize().expect("real path");
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let (listed, noted) = (root.clone(), Arc::clone(&seen));
        let rest = Duration::from_millis(200);
        let mut watch = FolderWatch::resting(
            move || {
                let count = std::fs::read_dir(&listed).map_or(0, Iterator::count);
                noted.lock().expect("seen").push(count);
            },
            move || rest,
        )
        .expect("watch");
        watch.watch(std::slice::from_ref(&root));
        let began = Instant::now();
        let files = 400;
        for at in 0..files {
            std::fs::write(root.join(format!("{at}.o")), "x").expect("write");
            std::thread::sleep(Duration::from_millis(2));
        }
        let last = || seen.lock().expect("seen").last().copied();
        let deadline = Instant::now() + Duration::from_secs(20);
        while last() != Some(files) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(25));
        }
        assert_eq!(last(), Some(files), "the last file was not told of");
        let told = seen.lock().expect("seen").len() as u128;
        let most = began.elapsed().as_millis() / rest.as_millis() + 2;
        assert!(told <= most, "told {told} times, at most {most} with rests");
    }

    #[test]
    fn each_write_to_a_database_another_program_keeps_open_is_told() {
        let folder = tempfile::tempdir().expect("temp dir");
        let root = folder.path().canonicalize().expect("real path");
        let database = root.join("live.db");
        let log = root.join("live.db-wal");
        let told = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&told);
        let mut watch = FolderWatch::start(move || {
            counted.fetch_add(1, Ordering::SeqCst);
        })
        .expect("watch");
        watch.watch(std::slice::from_ref(&root));
        watch.watch_held(std::slice::from_ref(&log));
        let open = || {
            let writer = Connection::open(&database, Access::Creates, Duration::from_secs(5));
            let writer = writer.expect("open");
            for sql in [
                "PRAGMA journal_mode = WAL",
                "CREATE TABLE IF NOT EXISTS prices (price REAL)",
                "INSERT INTO prices VALUES (0)",
            ] {
                assert!(writer.run(sql).is_ok(), "{sql}");
            }
            writer
        };
        // The second time round the log was deleted with its writer and made anew.
        for _ in 0..2 {
            let writer = open();
            // The window calls this again when the folder's watch tells it of the new log.
            watch.watch_held(std::slice::from_ref(&log));
            // Only what the open writer writes counts, not the files it made.
            std::thread::sleep(Duration::from_secs(1));
            for price in 1..=5 {
                told.store(0, Ordering::SeqCst);
                let sql = format!("INSERT INTO prices VALUES ({price})");
                assert!(writer.run(&sql).is_ok(), "{sql}");
                let deadline = Instant::now() + Duration::from_secs(5);
                while told.load(Ordering::SeqCst) == 0 && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(5));
                }
                assert!(
                    told.load(Ordering::SeqCst) > 0,
                    "write {price} was not told"
                );
                // The next write is not to be taken for a late telling of this one.
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }

    /// A folder unpacked from anywhere can hold a pipe under a log's name.
    #[test]
    #[cfg(target_os = "macos")]
    fn a_pipe_in_the_place_of_a_log_holds_nothing_up() {
        use std::os::unix::ffi::OsStrExt;
        let folder = tempfile::tempdir().expect("temp dir");
        let log = folder.path().join("prices.db-wal");
        let named = std::ffi::CString::new(log.as_os_str().as_bytes()).expect("a path");
        // SAFETY: a NUL-terminated path.
        assert_eq!(unsafe { libc::mkfifo(named.as_ptr(), 0o600) }, 0);
        let (done, waits) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut watch = FolderWatch::start(|| {}).expect("watch");
            watch.watch_held(&[log]);
            let _ = done.send(());
        });
        assert!(waits.recv_timeout(Duration::from_secs(20)).is_ok());
    }
}
