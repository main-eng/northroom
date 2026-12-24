//! A conversation shown on another computer (ADR-0032). What the app draws of a conversation it
//! reads from one file, the log the app's bridge keeps of it, which only grows
//! (`northroom_bridge::log`). So the other computer keeps a copy of that file and is sent what is
//! added to it: `Follows` is the end that has the log, `Copies` the one that keeps the copy. A
//! link that comes back goes on from the byte the copy ends with.

use crate::Relock;
use flate2::read::{DeflateDecoder, DeflateEncoder};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant, SystemTime};

/// The most of a log one message carries, before it is packed.
const PIECE_BYTES: usize = 256 * 1024;
/// How far past what the other end says it has a log is sent, so one with a slow link is not
/// sent a whole long conversation at once.
const AHEAD_BYTES: u64 = 1024 * 1024;
/// How often a log is looked at for more: while one grew in the last `LIVELY_FOR`, and
/// otherwise. On a timer, since the bridge that writes it tells nobody that it did. Nothing is
/// looked at while no computer shows a conversation.
const LOOKS_EVERY: Duration = Duration::from_millis(25);
const RESTS_FOR: Duration = Duration::from_millis(100);
const LIVELY_FOR: Duration = Duration::from_secs(2);

/// Takes a piece of a followed log: the byte it starts at, how long the log is now, and the
/// bytes.
pub type LogSink = Box<dyn Fn(u64, u64, &[u8]) + Send>;

struct Follow {
    follower: u64,
    session: String,
    path: PathBuf,
    /// The byte the next piece starts at, and the one it may go up to.
    at: u64,
    upto: u64,
    sink: LogSink,
}

impl Follow {
    /// Sends the next piece, if the log has more that may go. How long the piece was.
    fn send(&mut self) -> Option<usize> {
        // A conversation just begun has no log yet: it is looked for again.
        let size = std::fs::metadata(&self.path).ok()?.len();
        if size < self.at {
            self.at = 0;
        }
        let most = size.min(self.upto).saturating_sub(self.at);
        let mut bytes = vec![0; most.min(PIECE_BYTES as u64) as usize];
        if bytes.is_empty() {
            return None;
        }
        let mut file = File::open(&self.path).ok()?;
        file.seek(SeekFrom::Start(self.at)).ok()?;
        file.read_exact(&mut bytes).ok()?;
        (self.sink)(self.at, size, &bytes);
        self.at += bytes.len() as u64;
        Some(bytes.len())
    }
}

#[derive(Default)]
struct Followed {
    follows: Vec<Follow>,
    /// Whether the thread that sends them on runs.
    sent_on: bool,
}

/// The logs other computers follow. One thread sends them on, while there are any.
#[derive(Default)]
pub struct Follows(Arc<(Mutex<Followed>, Condvar)>);

impl Follows {
    /// Sends `follower` the log at `path`, `session`'s, from byte `from`, and what is added to
    /// it, until it leaves or follows another for that session.
    pub fn follow(&self, path: PathBuf, session: &str, follower: u64, from: u64, sink: LogSink) {
        self.leave(session, follower);
        let mut followed = self.0 .0.relock();
        followed.follows.push(Follow {
            follower,
            session: session.to_owned(),
            path,
            at: from,
            upto: from + AHEAD_BYTES,
            sink,
        });
        if !followed.sent_on {
            let shared = Arc::clone(&self.0);
            let started = std::thread::Builder::new()
                .name("northroom-log-follows".to_owned())
                .spawn(move || send_on(&shared));
            followed.sent_on = started.is_ok();
        }
        self.0 .1.notify_all();
    }

    /// `follower` has `session`'s log up to byte `upto`.
    pub fn taken(&self, session: &str, follower: u64, upto: u64) {
        let mut followed = self.0 .0.relock();
        let mut theirs = followed.follows.iter_mut();
        let of = theirs.find(|one| one.follower == follower && one.session == session);
        if let Some(follow) = of {
            follow.upto = follow.upto.max(upto + AHEAD_BYTES);
            self.0 .1.notify_all();
        }
    }

    pub fn leave(&self, session: &str, follower: u64) {
        let mut followed = self.0 .0.relock();
        followed
            .follows
            .retain(|one| one.follower != follower || one.session != session);
        self.0 .1.notify_all();
    }
}

/// Sends followed logs on as they grow, until nobody follows any.
fn send_on((followed, changed): &(Mutex<Followed>, Condvar)) {
    let mut held = followed.relock();
    let mut grew = Instant::now();
    while !held.follows.is_empty() {
        let sent = held.follows.iter_mut().filter_map(Follow::send).max();
        if sent.is_some() {
            grew = Instant::now();
        }
        let rest = match sent {
            Some(PIECE_BYTES) => Duration::ZERO,
            _ if grew.elapsed() < LIVELY_FOR => LOOKS_EVERY,
            _ => RESTS_FOR,
        };
        held = changed
            .wait_timeout(held, rest)
            .map_or_else(|held| held.into_inner().0, |(held, _)| held);
    }
    held.sent_on = false;
}

/// `bytes` as a message carries them: packed, since a log is much the same words over and over,
/// and as text.
pub fn packed(bytes: &[u8]) -> String {
    let mut packed = Vec::new();
    // Reading from memory does not fail.
    let _ = DeflateEncoder::new(bytes, flate2::Compression::fast()).read_to_end(&mut packed);
    crate::remote::bytes::written(&packed)
}

/// The bytes `packed` made `data` of. `None` for anything else, or for more than `most`.
pub(super) fn unpacked(data: &str, most: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    let packed = crate::remote::bytes::read(data)?;
    DeflateDecoder::new(&packed[..])
        .take(most + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= most).then_some(bytes)
}

/// The folder in the app's own that holds the copies, each other computer's in one of its own.
const COPIES: &str = "elsewhere";
/// How long a copy nothing was added to is kept.
const KEPT_FOR: Duration = Duration::from_secs(60 * 60 * 24 * 60);

/// The copies kept here of one other computer's logs, laid out as the bridge there keeps them,
/// so what reads a conversation of this computer's reads these too. Only the person can open
/// them.
pub struct Copies {
    keeps_in: PathBuf,
    /// That computer was forgotten, though its link may still be ending: nothing is added.
    forgotten: AtomicBool,
}

impl Copies {
    /// Those of the computer named `key`, in the app's folder `support`.
    pub fn of(support: &Path, key: &str) -> Self {
        Self {
            keeps_in: support.join(COPIES).join(key),
            forgotten: AtomicBool::new(false),
        }
    }

    /// The folder they are in, as the bridge's own is given (`northroom_bridge::log::file`).
    pub fn keeps_in(&self) -> &Path {
        &self.keeps_in
    }

    fn file(&self, conversation: &str) -> Option<PathBuf> {
        crate::terminal::resume::is_conversation_id(conversation)
            .then(|| northroom_bridge::log::file(&self.keeps_in, conversation))
    }

    /// How much of `conversation`'s log is here.
    pub fn held(&self, conversation: &str) -> u64 {
        let file = self.file(conversation);
        file.and_then(|file| std::fs::metadata(file).ok())
            .map_or(0, |file| file.len())
    }

    /// Adds `data`, what the log holds from byte `from`, to the copy; how much is here then.
    /// One that starts at the log's beginning begins the copy again. `None` when it does not go
    /// on from where the copy ends, or could not be written.
    pub fn add(&self, conversation: &str, from: u64, data: &str) -> Option<u64> {
        if self.forgotten.load(Ordering::Relaxed) {
            return None;
        }
        let path = self.file(conversation)?;
        let bytes = unpacked(data, PIECE_BYTES as u64)?;
        if from != 0 && from != self.held(conversation) {
            return None;
        }
        let added = opened(&path, from == 0).and_then(|mut file| file.write_all(&bytes));
        if let Err(failed) = added {
            eprintln!("computers\ta conversation's copy was not written: {failed}");
            return None;
        }
        Some(from + bytes.len() as u64)
    }

    /// Lets go of the copies nothing was added to for long: the log is still where it was made.
    pub fn tidy(&self) {
        let old = SystemTime::now() - KEPT_FOR;
        let folder = northroom_bridge::log::folder(&self.keeps_in);
        for copy in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let added = copy.metadata().and_then(|copy| copy.modified());
            if added.is_ok_and(|added| added < old) {
                let _ = std::fs::remove_file(copy.path());
            }
        }
    }

    /// Lets go of them all: that computer was forgotten. What else is in their folder goes too,
    /// but for a folder that still holds something. The computer's drive empties its own of all
    /// that is not the person's alone (`Drive::forget`), so what is there is what they made here
    /// and that was not let go of. It waits in the folder named `left`, or it could not be moved
    /// there, and then the files beside it, which say what is known of it, stay as well.
    pub fn forget(&self, left: &str) {
        self.forgotten.store(true, Ordering::Relaxed);
        let _ = std::fs::remove_dir_all(northroom_bridge::log::folder(&self.keeps_in));
        let kept = || std::fs::read_dir(&self.keeps_in).into_iter().flatten();
        let paths = || kept().flatten().map(|kept| kept.path());
        let mut stays = false;
        for folder in paths().filter(|path| path.is_dir()) {
            stays |= std::fs::remove_dir(&folder).is_err() && !folder.ends_with(left);
        }
        if stays {
            let at = self.keeps_in.display();
            eprintln!("computers\tfiles of a computer that was forgotten are left in {at}");
            return;
        }
        for file in paths() {
            let _ = std::fs::remove_file(file);
        }
        // Only when nothing is in it.
        let _ = std::fs::remove_dir(&self.keeps_in);
    }
}

/// The file at `path`, which only the person can open, open to be added to at its end or, when it
/// `begins`, from nothing.
pub(super) fn opened(path: &Path, begins: bool) -> std::io::Result<File> {
    if let Some(folder) = path.parent() {
        let mut made = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut made, 0o700);
        made.recursive(true).create(folder)?;
    }
    let mut options = OpenOptions::new();
    options.create(true).write(true);
    options.append(!begins).truncate(begins);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A log followed into a copy, as over a link: what the copy holds after each piece is
    /// said back.
    struct Joined {
        follows: Arc<Follows>,
        copies: Arc<Copies>,
        folder: tempfile::TempDir,
    }

    impl Joined {
        fn new() -> Self {
            let folder = tempfile::tempdir().unwrap();
            let copies = Arc::new(Copies::of(folder.path(), "desk"));
            Self {
                follows: Arc::default(),
                copies,
                folder,
            }
        }

        fn log(&self) -> PathBuf {
            self.folder.path().join("log.jsonl")
        }

        fn write(&self, bytes: &[u8]) {
            let mut options = OpenOptions::new();
            let mut file = options.create(true).append(true).open(self.log()).unwrap();
            file.write_all(bytes).unwrap();
        }

        /// Follows on from what the copy holds, as `link`.
        fn join(&self, link: u64) {
            let (follows, copies) = (Arc::downgrade(&self.follows), Arc::clone(&self.copies));
            let (told, tell) = std::sync::mpsc::channel::<(u64, String)>();
            let sink: LogSink = Box::new(move |from, _, bytes| {
                let _ = told.send((from, packed(bytes)));
            });
            self.follows
                .follow(self.log(), "s1", link, self.copies.held("c1"), sink);
            std::thread::spawn(move || {
                for (from, data) in tell {
                    let held = copies.add("c1", from, &data).expect("it goes on");
                    let Some(follows) = follows.upgrade() else {
                        return;
                    };
                    follows.taken("s1", link, held);
                }
            });
        }

        fn copied(&self) -> bool {
            let until = Instant::now() + Duration::from_secs(10);
            let copy = northroom_bridge::log::file(self.copies.keeps_in(), "c1");
            while Instant::now() < until {
                if std::fs::read(&copy).ok() == std::fs::read(self.log()).ok() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            false
        }
    }

    fn lines(count: usize) -> Vec<u8> {
        (0..count)
            .flat_map(|n| {
                format!("{{\"got\":{{\"n\":{n},\"text\":\"word {}\"}}}}\n", n * 7).into_bytes()
            })
            .collect()
    }

    #[test]
    fn a_copy_grows_with_its_log_and_goes_on_from_where_it_ended() {
        let joined = Joined::new();
        // It is followed before its bridge has written anything.
        joined.join(1);
        joined.write(&lines(3));
        assert!(joined.copied());
        joined.write(b"{\"got\":\"half a li");
        assert!(joined.copied());

        // The link goes, the conversation goes on, and another link takes it up: more than may
        // go at once, and more than one message holds.
        joined.follows.leave("s1", 1);
        joined.write(&lines(60_000));
        assert!(std::fs::metadata(joined.log()).unwrap().len() > AHEAD_BYTES * 2);
        joined.join(2);
        assert!(joined.copied());

        // A log begun again is copied again from its beginning.
        std::fs::write(joined.log(), lines(2)).unwrap();
        assert!(joined.copied());
    }

    #[test]
    fn a_log_is_sent_no_further_than_the_other_end_can_take() {
        let joined = Joined::new();
        joined.write(&vec![b'x'; AHEAD_BYTES as usize * 3]);
        let sent = Arc::new(Mutex::new(0));
        let counted = Arc::clone(&sent);
        let sink: LogSink = Box::new(move |_, _, bytes| *counted.relock() += bytes.len() as u64);
        joined.follows.follow(joined.log(), "s1", 1, 0, sink);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(*sent.relock(), AHEAD_BYTES);
        joined.follows.taken("s1", 1, 1000);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(*sent.relock(), AHEAD_BYTES + 1000);
    }

    #[test]
    fn a_copy_takes_only_what_goes_on_from_its_end_under_a_conversation_s_own_name() {
        let folder = tempfile::tempdir().unwrap();
        let copies = Copies::of(folder.path(), "desk");
        assert_eq!(copies.add("c1", 0, &packed(b"one\n")), Some(4));
        assert_eq!(copies.add("c1", 9, &packed(b"later\n")), None);
        assert_eq!(copies.add("c1", 4, "not packed"), None);
        assert_eq!(copies.add("c1", 4, &packed(b"two\n")), Some(8));
        assert_eq!(copies.add("../../c2", 0, &packed(b"out\n")), None);
        let too_long = packed(&vec![0; PIECE_BYTES + 1]);
        assert_eq!(copies.add("c1", 8, &too_long), None);
        assert_eq!(copies.held("c1"), 8);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&copies.file("c1").unwrap()), 0o600);
            assert_eq!(mode(copies.keeps_in()), 0o700);
        }
        copies.forget("unsent");
        assert_eq!(copies.held("c1"), 0);
        assert!(!copies.keeps_in().exists());
    }

    #[test]
    fn what_the_drive_could_not_let_go_of_outlives_the_copies() {
        let folder = tempfile::tempdir().unwrap();
        let copies = Copies::of(folder.path(), "desk");
        assert_eq!(copies.add("c1", 0, &packed(b"one\n")), Some(4));
        let kept = |name: &str| copies.keeps_in().join(name);
        std::fs::create_dir_all(kept("drive")).unwrap();
        std::fs::create_dir_all(kept("unsent")).unwrap();
        std::fs::write(kept("drive/Mine.md"), "mine").unwrap();
        std::fs::write(kept("drive.json"), "{}").unwrap();
        copies.forget("unsent");
        assert_eq!(copies.held("c1"), 0);
        assert_eq!(std::fs::read(kept("drive/Mine.md")).unwrap(), b"mine");
        assert!(kept("drive.json").exists() && !kept("unsent").exists());

        // Moved out of the way, it alone is left.
        std::fs::rename(kept("drive"), kept("unsent")).unwrap();
        copies.forget("unsent");
        assert!(kept("unsent/Mine.md").exists() && !kept("drive.json").exists());
    }
}
