//! Another computer's drive, kept here as a folder (ADR-0032), so the tree, the tabs and every
//! view show it with the code they show this computer's with. Only what is looked at is here:
//! the folders in view hold what the other computer lists, and a file is a stand-in until it is
//! opened (`State::take`): it has the file's size and date, and can't be read, so that nothing
//! takes it for an empty file.
//!
//! The other computer's files are the true ones. What was saved, made or put here is found by
//! comparing what is here with what was the same on both sides when last looked at, and goes
//! there; what was moved or deleted here is asked for by name and never guessed from what is
//! missing. A file that changed on both sides is both: theirs keeps its name, and the one from
//! here stands beside it.
//!
//! `State` holds the rules. `Drive` runs it on a thread of its own, which everything that
//! happens is handed to: what the other computer says, a change to the folder here, and a file
//! that is wanted.

mod state;

use crate::drive::watch::FolderWatch;
use crate::remote::folders::UNWATCHED_EVERY;
use crate::remote::protocol::{Ask, Stamp};
use crate::Relock;
#[cfg(test)]
pub(super) use state::stand_in;
pub(super) use state::{is_stand_in, UNSENT};
use state::{Places, State};
use std::collections::HashSet;
use std::path::{Path, PathBuf, MAIN_SEPARATOR};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How soon after a change here the folders are compared, so files saved together are compared
/// once; and how long the thread waits at most, to save what is known and look at what was left
/// to rest.
const SETTLES_IN: Duration = Duration::from_millis(30);
const RESTS_FOR: Duration = Duration::from_millis(500);

/// How many times anything of a drive kept here changed, since the app started.
static CHANGES: AtomicU64 = AtomicU64::new(0);

pub(super) fn changes() -> u64 {
    CHANGES.load(Ordering::Relaxed)
}

/// What happened to the drive, there or here. Files there are named by their paths there, and
/// those here by their paths here.
pub(super) enum Event {
    /// The link opened to a computer that shows its drive, or went.
    Came,
    Went,
    Listing {
        folder: String,
        at: String,
        data: String,
    },
    NoListing {
        folder: String,
    },
    Listed {
        arranged: u64,
    },
    Bytes {
        file: String,
        from: u64,
        now: Stamp,
        data: String,
    },
    NoFile {
        file: String,
    },
    Written {
        file: String,
        now: Stamp,
    },
    Kept {
        file: String,
        now: Stamp,
    },
    Answered {
        token: String,
        made: bool,
    },
    /// A path there that was looked for leads to a file with this stamp, or to a folder with
    /// none; or to nothing.
    Found(String, Option<Stamp>),
    NotFound(String),
    /// Something at a path there was named here: whether there is anything is to be known.
    LookedFor(String),
    /// A folder here has files named in it: it is to be as it is there.
    LookedIn(PathBuf),
    /// These folders, and these files, are in view here.
    View(Vec<PathBuf>, Vec<PathBuf>),
    /// A file is to be read here: whether it can be is answered once it is known.
    Wanted(PathBuf, Option<Sender<bool>>),
    /// What was at one path was moved to another, or put in the trash, where it is at the other.
    Moved(PathBuf, PathBuf),
    Trashed(PathBuf, PathBuf),
    /// What is at one path is to be copied to the other, where something stands for it.
    Copied(PathBuf, PathBuf),
    /// These files and folders are to go in one archive.
    Compressed(Vec<PathBuf>),
    /// All that happened before this was seen to.
    Reached(Sender<()>),
    /// Something in a folder in view changed here.
    Changed,
    /// That computer was forgotten: only what never got there is left, and is let go of before
    /// this is answered.
    Forgotten(Sender<()>),
    /// The drive is kept no more.
    End,
}

/// What the drive does when it has something to ask, and when something here changed.
pub(super) struct Hands {
    pub ask: Box<dyn Fn(&Ask) + Send>,
    pub changed: Box<dyn Fn() + Send>,
    /// Puts a file or folder made here, that never got there and has no place here any more, where
    /// the person finds it. One that stays is tried again when the app next starts.
    pub let_go: Box<dyn Fn(&Path) + Send>,
}

/// One other computer's drive. The thread that keeps it ends when this is dropped.
pub(super) struct Drive {
    events: Sender<Event>,
    places: Arc<Mutex<Places>>,
    known: Arc<Mutex<Known>>,
}

/// What the views show of the link. What did not cross: the names of the files that could not be
/// written there, and the paths there of those that could not be read. And the folders in view
/// that it said what is in, since the link came, and which of the files open here are there.
#[derive(Clone, Default)]
struct Known {
    not_sent: Vec<String>,
    not_read: HashSet<String>,
    listed: HashSet<String>,
    open_there: HashSet<String>,
}

/// Starts to watch folders, and tells the drive of what changes in them.
type StartWatch = fn(Sender<Event>) -> notify::Result<FolderWatch>;

fn start_watch(told: Sender<Event>) -> notify::Result<FolderWatch> {
    FolderWatch::start(move || {
        let _ = told.send(Event::Changed);
    })
}

impl Drive {
    /// The drive of the computer that `keeps_in` is the folder of; `computer` is this one's name.
    pub(super) fn open(keeps_in: PathBuf, computer: String, hands: Hands) -> Self {
        Self::open_watched(keeps_in, computer, hands, start_watch)
    }

    fn open_watched(
        keeps_in: PathBuf,
        computer: String,
        hands: Hands,
        start_watch: StartWatch,
    ) -> Self {
        let state = State::open(keeps_in, computer);
        let places = Arc::new(Mutex::new(state.places.clone()));
        let known = Arc::default();
        let (events, heard) = channel();
        let told = events.clone();
        let keeper = Keeper {
            state,
            places: Arc::clone(&places),
            known: Arc::clone(&known),
            hands,
            waiting: Vec::new(),
            reached: Vec::new(),
            watch: None,
            all_watched: true,
            ended: false,
        };
        let started = std::thread::Builder::new()
            .name("northroom-far-drive".to_owned())
            .spawn(move || keeper.run(&heard, start_watch(told)));
        if let Err(failed) = started {
            eprintln!("computers\ta computer's drive is not kept: {failed}");
        }
        Self {
            events,
            places,
            known,
        }
    }

    pub(super) fn tell(&self, event: Event) {
        // The thread runs as long as this does.
        let _ = self.events.send(event);
    }

    /// The folder all that is kept of the computer is in.
    pub(super) fn keeps_in(&self) -> PathBuf {
        self.places.relock().keeps_in.clone()
    }

    /// The folder here that is its drive.
    pub(super) fn folder(&self) -> PathBuf {
        self.places.relock().drive()
    }

    /// Where the file at `there`, a path there, is here. It may not be copied yet.
    pub(super) fn here(&self, there: &str) -> Option<PathBuf> {
        self.places.relock().here(there)
    }

    /// Whether that computer said which folder there is its drive, as it does with the first
    /// listing. Until then nothing there has a place here.
    pub(super) fn is_placed(&self) -> bool {
        self.places.relock().at.is_some()
    }

    pub(super) fn there(&self, here: &Path) -> Option<String> {
        self.places.relock().there(here)
    }

    /// Where what is at `there` is here, once it is known that there is something: that computer
    /// is asked. A file may not be copied yet.
    pub(super) fn find(&self, there: &str) -> Option<PathBuf> {
        // It may have been put together here, where Windows writes another letter between names.
        let there = &there.replace(MAIN_SEPARATOR, "/");
        let here = self.here(there)?;
        if here.exists() {
            return Some(here);
        }
        self.tell(Event::LookedFor(there.to_owned()));
        None
    }

    /// Waits until the file `here` can be read, for `patience` at most. Whether it can.
    pub(super) fn whole(&self, here: &Path, patience: Duration) -> bool {
        let (answer, answered) = channel();
        self.tell(Event::Wanted(here.to_owned(), Some(answer)));
        answered.recv_timeout(patience).unwrap_or(false)
    }

    /// Puts what is `here` in the trash of its computer. What was here of it waits where this
    /// says, to be put back from.
    pub(super) fn trash(&self, here: &Path) -> std::io::Result<Option<PathBuf>> {
        let landed = self.places.relock().trashed(here)?;
        std::fs::rename(here, &landed)?;
        self.tell(Event::Trashed(here.to_owned(), landed.clone()));
        Ok(Some(landed))
    }

    /// Has what is at `from` copied to `to` by its computer, where something stands for it until
    /// then.
    pub(super) fn copy(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        state::place_stand_in(from, to)?;
        self.tell(Event::Copied(from.to_owned(), to.to_owned()));
        Ok(())
    }

    /// Makes the file at `there` with this `stamp`, or the folder with none, known here, before
    /// this returns.
    pub(super) fn place(&self, there: String, stamp: Option<Stamp>) {
        const PATIENCE: Duration = Duration::from_secs(1);
        let (answer, answered) = channel();
        self.tell(Event::Found(there, stamp));
        self.tell(Event::Reached(answer));
        let _ = answered.recv_timeout(PATIENCE);
    }

    /// That computer was forgotten: what was made here and never got there is let go of, and the
    /// rest goes.
    pub(super) fn forget(&self) {
        const PATIENCE: Duration = Duration::from_secs(5);
        let (answer, answered) = channel();
        self.tell(Event::Forgotten(answer));
        let _ = answered.recv_timeout(PATIENCE);
    }

    /// The names of the files that could not be written there.
    pub(super) fn not_sent(&self) -> Vec<String> {
        self.known.relock().not_sent.clone()
    }

    /// Whether the file `here` is not here to be read yet; it is asked for.
    pub(super) fn is_coming(&self, here: &Path) -> bool {
        let coming = std::fs::metadata(here).map_or(true, |details| is_stand_in(&details));
        if coming {
            self.tell(Event::Wanted(here.to_owned(), None));
        }
        coming
    }

    /// Whether the other computer could not read the file that is `here`.
    pub(super) fn could_not_read(&self, here: &Path) -> bool {
        let there = self.there(here);
        there.is_some_and(|there| self.known.relock().not_read.contains(&there))
    }

    /// Whether the file `here`, one open here, is on the other computer too: one made here a moment
    /// ago is still on its way.
    pub(super) fn is_there(&self, here: &Path) -> bool {
        let there = self.there(here);
        there.is_some_and(|there| self.known.relock().open_there.contains(&there))
    }

    /// Whether what is in the folder `here` is what that computer says is in it now.
    pub(super) fn is_listed(&self, here: &Path) -> bool {
        let there = self.there(here);
        there.is_some_and(|there| self.known.relock().listed.contains(&there))
    }
}

impl Drop for Drive {
    fn drop(&mut self) {
        self.tell(Event::End);
    }
}

struct Keeper {
    state: State,
    places: Arc<Mutex<Places>>,
    known: Arc<Mutex<Known>>,
    hands: Hands,
    /// Who waits for which file, by its path there.
    waiting: Vec<(String, Sender<bool>)>,
    /// Who waits for all before to be seen to.
    reached: Vec<Sender<()>>,
    watch: Option<FolderWatch>,
    /// Whether the system says what changes in every folder in view.
    all_watched: bool,
    ended: bool,
}

impl Keeper {
    fn run(mut self, heard: &Receiver<Event>, watch: notify::Result<FolderWatch>) {
        self.watch = watch
            .inspect_err(|failed| {
                eprintln!("computers\ta drive's folders are not watched: {failed}")
            })
            .ok();
        // Something may be left over from before.
        self.after();
        while let Some(changed) = self.hear(heard) {
            if changed || std::mem::take(&mut self.state.arrived) {
                self.state.look_again();
            }
            self.after();
        }
        self.state.keep();
    }

    /// Waits for what happens next, and acts on it and on all that came with it. Whether the
    /// folders are to be compared for it; nothing once this has ended.
    fn hear(&mut self, heard: &Receiver<Event>) -> Option<bool> {
        let event = match self.looks_in() {
            Some(rest) => heard.recv_timeout(rest),
            None => heard.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };
        let mut changed = match event {
            Err(RecvTimeoutError::Disconnected) => return None,
            Ok(event) => self.on(event),
            Err(RecvTimeoutError::Timeout) => self.state.has_rested() || !self.all_watched,
        };
        if changed {
            std::thread::sleep(SETTLES_IN);
        }
        for event in heard.try_iter() {
            changed |= !self.ended && self.on(event);
        }
        (!self.ended).then_some(changed)
    }

    /// How long to wait at most for what happens next: there is something to look at by then only
    /// while a file rests, or while the system would not watch a folder. What is saved in that one
    /// would else never go there.
    fn looks_in(&self) -> Option<Duration> {
        if self.state.rests() {
            return Some(RESTS_FOR);
        }
        (!self.all_watched).then_some(UNWATCHED_EVERY)
    }

    /// Whether the folders are to be compared for it.
    fn on(&mut self, event: Event) -> bool {
        let state = &mut self.state;
        match event {
            Event::Came => state.link_came(),
            Event::Went => state.link_went(),
            Event::Listing { folder, at, data } => state.listing(folder, &at, &data),
            Event::NoListing { folder } => state.no_listing(&folder),
            Event::Listed { arranged } => state.all_listed(arranged),
            Event::Bytes {
                file,
                from,
                now,
                data,
            } => state.bytes(&file, from, now, &data),
            Event::NoFile { file } => state.no_file(&file),
            Event::Written { file, now } => state.written(&file, now),
            Event::Kept { file, now } => state.kept(&file, now),
            Event::Answered { token, made } => drop(state.answered(&token, made)),
            Event::Found(there, stamp) => state.found(&there, stamp),
            Event::NotFound(there) => state.not_found(there),
            Event::Changed => return true,
            here => self.on_here(here),
        }
        false
    }

    /// What the person, or a view, did here.
    fn on_here(&mut self, event: Event) {
        let state = &mut self.state;
        match event {
            Event::View(folders, files) => state.view(&folders, &files),
            Event::LookedFor(there) => state.look_for(there),
            Event::LookedIn(folder) => state.look_in(&folder),
            Event::Wanted(file, answer) => {
                if let Some(there) = state.places.there(&file) {
                    state.want(&there);
                    self.waiting.extend(answer.map(|answer| (there, answer)));
                }
            }
            Event::Moved(from, to) => state.moved_here(&from, &to),
            Event::Trashed(from, landed) => state.trashed_here(&from, landed),
            Event::Copied(from, to) => state.copied_here(&from, &to),
            Event::Compressed(files) => state.compress(&files),
            Event::Reached(answer) => self.reached.push(answer),
            Event::Forgotten(answer) => {
                state.forget();
                self.after();
                self.ended = true;
                let _ = answer.send(());
            }
            Event::End => self.ended = true,
            _ => {}
        }
    }

    /// Asks what is to be asked, answers who waits, and says what changed.
    fn after(&mut self) {
        for ask in std::mem::take(&mut self.state.asks) {
            (self.hands.ask)(&ask);
        }
        let state = &self.state;
        self.waiting.retain(|(there, answer)| {
            let known = state.has(there) || state.could_not_read(there);
            if known {
                let _ = answer.send(state.has(there));
            }
            !known
        });
        *self.places.relock() = self.state.places.clone();
        let known = Known {
            not_sent: self.state.names_not_sent(),
            not_read: self.state.not_read.clone(),
            listed: self.state.listed().map(str::to_owned).collect(),
            open_there: self.state.open_there(),
        };
        let before = std::mem::replace(&mut *self.known.relock(), known.clone());
        // A tab is shared once its file is there (`columns::shared`).
        self.state.changed |= !known.open_there.is_subset(&before.open_there);
        // Only now does the drive say where things are by what was seen to.
        for answer in self.reached.drain(..) {
            // Who asked may have stopped waiting.
            let _ = answer.send(());
        }
        let folders = self.state.folders_here();
        let watch = self.watch.as_mut();
        let all_watched = watch.is_some_and(|watch| watch.watch(&folders).is_empty());
        if self.all_watched && !all_watched {
            let every = UNWATCHED_EVERY.as_secs();
            eprintln!("computers\ta folder is not watched: it is looked at every {every} s");
        }
        self.all_watched = all_watched;
        for left in std::mem::take(&mut self.state.left_over) {
            (self.hands.let_go)(&left);
        }
        self.state.keep();
        if std::mem::take(&mut self.state.changed) {
            CHANGES.fetch_add(1, Ordering::Relaxed);
            (self.hands.changed)();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// A drive in a folder of its own, and what it let go of.
    fn drive() -> (tempfile::TempDir, Drive, Arc<Mutex<Vec<PathBuf>>>) {
        let folder = tempfile::tempdir().unwrap();
        let let_go: Arc<Mutex<Vec<PathBuf>>> = Arc::default();
        let gone = Arc::clone(&let_go);
        let hands = Hands {
            ask: Box::new(|_| {}),
            changed: Box::new(|| {}),
            let_go: Box::new(move |left| gone.relock().push(left.to_owned())),
        };
        let drive = Drive::open(folder.path().join("kept"), "Laptop".to_owned(), hands);
        (folder, drive, let_go)
    }

    /// Whether the thread of the drive whose `places` these are ends, which has them too.
    fn is_over(places: &Arc<Mutex<Places>>) -> bool {
        let started = Instant::now();
        while Arc::strong_count(places) > 1 {
            if started.elapsed() > Duration::from_secs(60) {
                return false;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        true
    }

    #[test]
    fn a_drive_that_ends_as_something_changes_ends() {
        let (_folder, drive, _) = drive();
        let places = Arc::clone(&drive.places);
        // Its thread waits a moment for more after a change, and hears the end among that.
        drive.tell(Event::Changed);
        drive.tell(Event::Went);
        drop(drive);
        assert!(is_over(&places));
    }

    #[test]
    fn a_path_put_together_here_is_asked_for_as_that_computer_writes_it() {
        let (asks, asked) = channel();
        let hands = Hands {
            ask: Box::new(move |ask| drop(asks.send(ask.clone()))),
            changed: Box::new(|| {}),
            let_go: Box::new(|_| {}),
        };
        let folder = tempfile::tempdir().unwrap();
        let drive = Drive::open(folder.path().join("kept"), "Laptop".to_owned(), hands);
        drive.tell(Event::Came);
        drive.tell(Event::Listing {
            folder: String::new(),
            at: "/Users/ada/Work".to_owned(),
            data: crate::remote::logs::packed(b"[]"),
        });
        let (answer, answered) = channel();
        drive.tell(Event::Reached(answer));
        answered.recv_timeout(Duration::from_secs(5)).unwrap();
        let named = Path::new("/Users/ada/Work").join("shots").join("After.png");
        assert_eq!(drive.find(named.to_str().unwrap()), None);
        let patience = Duration::from_secs(20);
        let found = std::iter::from_fn(|| asked.recv_timeout(patience).ok()).find_map(|ask| {
            let Ask::Find { path } = ask else {
                return None;
            };
            Some(path)
        });
        assert_eq!(found.as_deref(), Some("/Users/ada/Work/shots/After.png"));
    }

    #[test]
    fn what_is_saved_in_a_folder_the_system_will_not_watch_goes_there() {
        let folder = tempfile::tempdir().unwrap();
        let (asks, asked) = channel();
        let hands = Hands {
            ask: Box::new(move |ask| drop(asks.send(ask.clone()))),
            changed: Box::new(|| {}),
            let_go: Box::new(|_| {}),
        };
        let refused: StartWatch = |_| Err(notify::Error::generic("no more watches"));
        let kept = folder.path().join("kept");
        let drive = Drive::open_watched(kept, "Laptop".to_owned(), hands, refused);
        drive.tell(Event::Came);
        drive.tell(Event::Listing {
            folder: String::new(),
            at: "/Users/ada/Work".to_owned(),
            data: crate::remote::logs::packed(b"[]"),
        });
        let (answer, answered) = channel();
        drive.tell(Event::Reached(answer));
        answered.recv_timeout(Duration::from_secs(5)).unwrap();
        std::fs::write(drive.folder().join("Mine.md"), "mine").unwrap();
        let is_written =
            |ask: Ask| matches!(ask, Ask::Write { file, .. } if file.ends_with("/Mine.md"));
        let patience = Duration::from_secs(20);
        assert!(std::iter::from_fn(|| asked.recv_timeout(patience).ok()).any(is_written));
    }

    #[test]
    fn a_drive_that_is_forgotten_lets_go_of_what_is_only_here_and_ends() {
        let (_folder, drive, let_go) = drive();
        drive.tell(Event::Listing {
            folder: String::new(),
            at: "/Users/ada/Work".to_owned(),
            data: crate::remote::logs::packed(b"[]"),
        });
        let (answer, answered) = channel();
        drive.tell(Event::Reached(answer));
        answered.recv_timeout(Duration::from_secs(5)).unwrap();
        std::fs::write(drive.folder().join("Mine.md"), "mine").unwrap();
        drive.forget();
        // The system can be longer over a folder's watch than that waits.
        assert!(is_over(&drive.places));
        let gone = let_go.relock().clone();
        assert_eq!(gone.len(), 1);
        assert!(gone[0].ends_with("unsent/Work") && gone[0].join("Mine.md").is_file());
    }
}
