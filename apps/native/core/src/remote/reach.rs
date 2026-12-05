//! This computer as a device of another: it pairs with the link the other computer shows, stays
//! connected to it, lists the sessions running there and shows them in terminals here
//! (`terminal::Far`). What is typed here goes there, and the session's output comes back as the
//! bytes its own terminal reads, so the terminal here scrolls, selects and resizes as any other.
//!
//! The other computer is the host of `remote::service`; this side speaks the same messages
//! (`docs/phone-link.md`) a phone does. It has a key of its own, apart from the one this
//! computer is known by as a host, kept with the computers it has paired with in one file only
//! the person can read.
//!
//! A computer is reached one of two ways: dialled by its key, after pairing with the link it
//! showed, or through SSH (`install`), for a machine the person signs in to, which needs no
//! window open there and no pairing (ADR-0019). The messages are the same either way.
//!
//! The other computer's drive is listed under its name (`files`): a folder there is where a
//! session can start, and a file is copied here to be opened. The copy stays in step with the
//! file (`mirror`): saved here it is written there, and written there it is copied again.

mod files;
mod mirror;

pub use files::{FarItem, FarRow};

use crate::remote::devices::{key_hex, parse_key_hex, write_private};
use crate::remote::host::{MISSING, OLDER};
use crate::remote::install::{self, Ssh};
use crate::remote::pairing::Invite;
use crate::remote::protocol::{Ask, Stamp};
use crate::terminal::cells::GridSize;
use crate::terminal::{Far, Palette, Terminal, ViewSize};
use crate::Relock;
use mirror::{Mirror, Mirrors, Step};
use northroom_link::{Address, Client, Heard, Relays, Secret, Sending};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// The file in the app's folder that keeps this computer's key as a device and the computers
/// it has paired with.
pub const FILE: &str = "computers.json";

/// How long one wait for the other computer's next message lasts, which is also how soon a
/// link notices it was forgotten.
const HEARD_EVERY: Duration = Duration::from_millis(200);
/// How long after a link fails or closes the next try is made: first, and at most. Each try
/// that fails doubles the wait.
/// How often the open folders of a connected computer are listed again, and its files'
/// copies here brought in step.
#[cfg(not(test))]
const LIST_EVERY: Duration = Duration::from_secs(3);
#[cfg(test)]
const LIST_EVERY: Duration = Duration::from_millis(150);
/// How much of a file is asked for at a time; what the other computer sends at most.
const PIECE_BYTES: usize = 1024 * 1024;
/// The largest file copied here by a press on its row.
const FETCH_MOST_BYTES: u64 = 512 * 1024 * 1024;
/// The largest copy written back to the other computer; what it takes at most.
const SEND_MOST_BYTES: u64 = 64 * 1024 * 1024;
/// How long a copy is left alone after it was written there, while the listing that still
/// shows the file as it was is on its way.
#[cfg(not(test))]
const SETTLES_IN: Duration = Duration::from_secs(7);
#[cfg(test)]
const SETTLES_IN: Duration = Duration::from_millis(500);
const RETRY_FIRST: Duration = Duration::from_secs(2);
const RETRY_MOST: Duration = Duration::from_secs(30);

/// A computer this one has paired with, and where to reach it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Computer {
    /// Its public key, as hex.
    pub key: String,
    pub name: String,
    #[serde(default)]
    pub relay: Option<String>,
    /// Its addresses on its own networks.
    #[serde(default)]
    pub direct: Vec<String>,
    /// What `ssh` is given to reach it, for a machine reached through SSH and not by its key.
    /// Its `key` then only names it here: it is made from this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ssh: Option<String>,
}

impl Computer {
    fn of(invite: &Invite) -> Self {
        Self {
            key: key_hex(&invite.key),
            name: invite.host.clone(),
            relay: invite.relay.clone(),
            direct: invite.direct.iter().map(ToString::to_string).collect(),
            ssh: None,
        }
    }

    /// The machine `ssh` reaches at `target`. What names it here is made from the target, in
    /// a key's form, so every list and tab that names a computer by its key names this one too.
    fn through_ssh(target: &str) -> Self {
        use sha2::{Digest, Sha256};
        let named: [u8; 32] = Sha256::digest(format!("ssh:{target}").as_bytes()).into();
        Self {
            key: key_hex(&named),
            name: install::name_of(target),
            relay: None,
            direct: Vec::new(),
            ssh: Some(target.to_owned()),
        }
    }

    fn address(&self) -> Option<Address> {
        Some(Address {
            key: parse_key_hex(&self.key)?,
            relay: self.relay.clone(),
            direct: self
                .direct
                .iter()
                .filter_map(|direct| direct.parse().ok())
                .collect(),
        })
    }

    /// This side reaches the other through the relay it listens at, and uses none of its own.
    fn relays(&self) -> Relays {
        self.relay.clone().map_or(Relays::None, Relays::At)
    }
}

#[derive(Serialize, Deserialize)]
struct Kept {
    secret: String,
    computers: Vec<Computer>,
}

/// A session running on another computer, as that computer lists it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct FarSession {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub folder: String,
    #[serde(default)]
    pub doing: String,
    #[serde(default)]
    pub agent: String,
    #[serde(default)]
    pub activity: String,
}

/// What the other computer tells this one, of the messages this side acts on. The rest are for
/// devices that show files and screens themselves.
#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
enum Told {
    Welcome {
        host: String,
        /// The newer messages the computer takes; none from one that does not say.
        #[serde(default)]
        can: Vec<String>,
    },
    Refused {},
    Sessions {
        sessions: Vec<FarSession>,
    },
    Started {
        session: String,
    },
    Gone {
        session: String,
    },
    Output {
        session: String,
        data: String,
    },
    Folder {
        #[serde(default)]
        folder: Option<String>,
        name: String,
        items: Vec<FarItem>,
    },
    NoFolder {
        #[serde(default)]
        folder: Option<String>,
    },
    Bytes {
        file: String,
        #[serde(default)]
        picture: Option<usize>,
        from: u64,
        size: u64,
        data: String,
    },
    NoFile {
        file: String,
        #[serde(default)]
        picture: Option<usize>,
    },
    Written {
        file: String,
        size: u64,
        changed: u64,
    },
    Kept {
        file: String,
    },
    #[serde(other)]
    Other,
}

/// How things stand with a paired computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    /// Being dialled, or greeted.
    Connecting,
    Connected,
    /// The last try failed; another follows.
    OutOfReach,
    /// Northroom's host is being copied there.
    SettingUp,
}

/// A paired computer as the app lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub key: String,
    pub name: String,
    pub standing: Standing,
    pub sessions: Vec<FarSession>,
    /// Why the last try failed, in the words of whatever failed, for a computer out of reach
    /// through SSH. Empty otherwise.
    pub why: String,
    /// Whether a session there can be ended from here.
    pub ends: bool,
    /// Its drive's rows: the drive, and under it what its open folders hold.
    pub files: Vec<FarRow>,
    /// Whether a session can be started in a folder there, not only at the top of its drive.
    pub starts_in: bool,
    /// The name of the file that could not be copied here, until the next is asked for.
    pub not_copied: String,
    /// The name of the copy that could not be written there, until one is.
    pub not_sent: String,
    /// The names of the copies that changed here and there since they matched. Neither side
    /// is touched until the person takes that computer's by choosing the file.
    pub both_changed: Vec<String>,
}

/// What the app does with a computer's key and the session that computer started.
pub type Started = Box<dyn Fn(&str, &str) + Send + Sync>;

/// What the app does with the copy of a file it asked for, now that it is here.
pub type Fetched = Box<dyn Fn(&Path) + Send + Sync>;

/// What the app does when a paired computer says something that is not a terminal's own.
pub struct Events {
    /// A computer's standing, name or sessions changed, or one was added or forgotten.
    pub changed: Box<dyn Fn() + Send + Sync>,
    /// The computer with this key started the session this computer asked it for.
    pub started: Started,
    /// A file asked for with `fetch` was copied here.
    pub fetched: Fetched,
}

/// A file being copied here, piece by piece.
struct Fetch {
    name: String,
    /// The names of the folders it is in there.
    trail: Vec<String>,
    /// Its stamp there when the copy began.
    there: Stamp,
    /// Where the pieces are written until the last one.
    part: PathBuf,
    to: PathBuf,
    out: std::fs::File,
    /// The byte the next piece starts at.
    next: u64,
    /// Whether the copy opens once it is here: the person chose the file. One that does not
    /// replaces the copy only while the copy is still as it was when this began (`was`): a
    /// copy the person saved meanwhile is theirs to keep.
    opens: bool,
    was: Option<Stamp>,
}

/// A copy being written to the other computer: where it is, and its stamp as it was read.
struct Sent {
    path: PathBuf,
    here: Stamp,
}

/// Gives the copy at `to` what `part` holds. A copy that is there keeps being the same file,
/// written over, so a tab that shows it stays on it; the first copy takes `part`'s place.
fn placed(part: &Path, to: &Path) -> std::io::Result<()> {
    if !to.is_file() {
        return std::fs::rename(part, to);
    }
    let mut from = std::fs::File::open(part)?;
    let mut over = std::fs::OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(to)?;
    std::io::copy(&mut from, &mut over)?;
    std::fs::remove_file(part)
}

/// A file to copy here: its id there, its name and the names of the folders it is in, its
/// stamp there, where the copy goes, and whether it opens once it is here.
struct Copy {
    file: String,
    name: String,
    trail: Vec<String>,
    there: Stamp,
    to: PathBuf,
    opens: bool,
}

/// A session of another computer shown in a terminal here.
struct Shown {
    terminal: Terminal,
    side: Arc<FarSide>,
}

/// One paired computer and the link to it.
struct Linked {
    computer: Mutex<Computer>,
    /// The pairing code, until the computer has taken it.
    code: Mutex<Option<String>>,
    /// Set while the link is open.
    sending: Mutex<Option<Sending>>,
    standing: Mutex<Standing>,
    sessions: Mutex<Vec<FarSession>>,
    shown: Mutex<HashMap<String, Shown>>,
    forgotten: AtomicBool,
    /// Why the last try failed.
    why: Mutex<String>,
    /// The newer messages the computer said it takes, while it is connected.
    can: Mutex<Vec<String>>,
    files: Mutex<files::Files>,
    /// The files being copied here, by their id there.
    fetching: Mutex<HashMap<String, Fetch>>,
    /// The name of the last file that could not be copied.
    not_copied: Mutex<String>,
    /// The copies being written there, by the file's id there.
    writing: Mutex<HashMap<String, Sent>>,
    not_sent: Mutex<String>,
    both_changed: Mutex<Vec<String>>,
    /// When each copy was last written there (`SETTLES_IN`).
    settled: Mutex<HashMap<PathBuf, Instant>>,
}

impl Linked {
    fn new(computer: Computer, code: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            computer: Mutex::new(computer),
            code: Mutex::new(code),
            sending: Mutex::new(None),
            standing: Mutex::new(Standing::Connecting),
            sessions: Mutex::new(Vec::new()),
            shown: Mutex::new(HashMap::new()),
            forgotten: AtomicBool::new(false),
            why: Mutex::new(String::new()),
            can: Mutex::new(Vec::new()),
            files: Mutex::default(),
            fetching: Mutex::default(),
            not_copied: Mutex::default(),
            writing: Mutex::default(),
            not_sent: Mutex::default(),
            both_changed: Mutex::default(),
            settled: Mutex::default(),
        })
    }

    fn can(&self, message: &str) -> bool {
        self.can.relock().iter().any(|can| can == message)
    }

    /// Asks the other computer, if the link is open.
    fn ask(&self, ask: &Ask) {
        if let Some(sending) = self.sending.relock().as_ref() {
            sending.send(serde_json::to_vec(ask).unwrap_or_default());
        }
    }

    fn follow(&self, session: &str, grid: GridSize) {
        self.ask(&Ask::Follow {
            session: session.to_owned(),
            columns: grid.columns,
            lines: grid.lines,
        });
    }

    /// The terminal here that shows `session`.
    fn terminal(&self, session: &str) -> Option<Terminal> {
        self.shown
            .relock()
            .get(session)
            .map(|shown| shown.terminal.same())
    }

    fn seen(&self) -> Seen {
        let computer = self.computer.relock().clone();
        Seen {
            key: computer.key,
            name: computer.name,
            standing: *self.standing.relock(),
            sessions: self.sessions.relock().clone(),
            why: self.why.relock().clone(),
            ends: self.can("end"),
            files: self.files.relock().rows(),
            starts_in: self.can("start-in"),
            not_copied: self.not_copied.relock().clone(),
            not_sent: self.not_sent.relock().clone(),
            both_changed: self.both_changed.relock().clone(),
        }
    }

    /// Asks for what every open folder holds now.
    fn list(&self) {
        for folder in self.files.relock().wanted() {
            self.ask(&Ask::List { folder });
        }
    }

    /// Asks for the piece of `file` that starts at byte `from`.
    fn read(&self, file: &str, from: u64) {
        self.ask(&Ask::Read {
            file: file.to_owned(),
            picture: None,
            from,
            length: PIECE_BYTES,
        });
    }
}

/// A terminal's hold on the session it shows: what it sends there.
struct FarSide {
    linked: Weak<Linked>,
    session: String,
    /// The grid the terminal here last asked for.
    grid: Mutex<GridSize>,
    /// Set once the session is followed, after which a new grid is sent as it changes.
    followed: AtomicBool,
}

impl Far for FarSide {
    fn input(&self, bytes: Vec<u8>) {
        if let Some(linked) = self.linked.upgrade() {
            linked.ask(&Ask::Input {
                session: self.session.clone(),
                data: crate::remote::bytes::written(&bytes),
            });
        }
    }

    fn fit(&self, grid: GridSize) {
        *self.grid.relock() = grid;
        let Some(linked) = self.linked.upgrade() else {
            return;
        };
        if self.followed.load(Ordering::Relaxed) {
            linked.ask(&Ask::Fit {
                session: self.session.clone(),
                columns: grid.columns,
                lines: grid.lines,
            });
        }
    }

    fn leave(&self) {
        let Some(linked) = self.linked.upgrade() else {
            return;
        };
        linked.shown.relock().remove(&self.session);
        linked.ask(&Ask::Unfollow {
            session: self.session.clone(),
        });
    }
}

struct Inner {
    path: PathBuf,
    secret: [u8; 32],
    /// This computer's name, as the other lists it.
    name: String,
    links: Mutex<Vec<Arc<Linked>>>,
    events: Events,
    closed: AtomicBool,
    ssh: Ssh,
    /// The copies of other computers' files kept in this drive.
    mirrors: Mutex<Mirrors>,
}

/// This computer's links to the computers it has paired with. Dropping it closes them.
pub struct Reach {
    inner: Arc<Inner>,
}

impl Drop for Reach {
    fn drop(&mut self) {
        self.inner.closed.store(true, Ordering::Relaxed);
    }
}

fn read(path: &Path) -> Option<([u8; 32], Vec<Computer>)> {
    let kept: Kept = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some((parse_key_hex(&kept.secret)?, kept.computers))
}

impl Reach {
    /// Opens the links kept in `folder` and starts reaching each computer. `name` is what
    /// those computers list this one as.
    pub fn open(folder: &Path, name: String, events: Events) -> Self {
        Self::open_with(folder, name, events, Ssh::of_environment())
    }

    /// As `open`, running SSH as `ssh` says.
    pub fn open_with(folder: &Path, name: String, events: Events, ssh: Ssh) -> Self {
        let path = folder.join(FILE);
        let (secret, computers) =
            read(&path).unwrap_or_else(|| (Secret::generate().to_bytes(), Vec::new()));
        let inner = Arc::new(Inner {
            path,
            secret,
            name,
            links: Mutex::new(Vec::new()),
            events,
            closed: AtomicBool::new(false),
            ssh,
            mirrors: Mutex::new(Mirrors::open(folder)),
        });
        for computer in computers {
            inner.reach(Linked::new(computer, None));
        }
        Self { inner }
    }

    /// Whether `folder` keeps any computer, without opening the links.
    pub fn keeps_any(folder: &Path) -> bool {
        read(&folder.join(FILE)).is_some_and(|(_, computers)| !computers.is_empty())
    }

    /// Pairs with the computer that showed the pairing `link`, replacing what was kept of it.
    /// False when the text is no pairing link. Whether the computer took it shows in
    /// `computers`: it is listed once it has, and not if it refused.
    pub fn pair(&self, link: &str) -> bool {
        let Some(invite) = Invite::parse(link.trim()) else {
            return false;
        };
        let computer = Computer::of(&invite);
        self.inner.drop_link(&computer.key);
        self.inner
            .reach(Linked::new(computer, Some(invite.code.clone())));
        (self.inner.events.changed)();
        true
    }

    /// Adds the machine `ssh` reaches at what was `typed`, replacing what was kept of it, and
    /// starts reaching it. It is kept from now on, reached or not, until it is forgotten: a
    /// machine is often off when it is added. False when what was typed is no SSH target.
    pub fn add_machine(&self, typed: &str) -> bool {
        let Some(target) = install::target_of(typed) else {
            return false;
        };
        let computer = Computer::through_ssh(&target);
        self.inner.drop_link(&computer.key);
        self.inner.reach(Linked::new(computer, None));
        self.inner.keep();
        (self.inner.events.changed)();
        true
    }

    /// Ends `session` on the computer with `key`, when that computer takes the message.
    pub fn end(&self, key: &str, session: &str) {
        if let Some(linked) = self.inner.linked(key).filter(|linked| linked.can("end")) {
            linked.ask(&Ask::End {
                session: session.to_owned(),
            });
        }
    }

    /// Forgets the computer with `key`: its link closes and it is no longer kept. The terminals
    /// here that showed its sessions say they ended.
    pub fn forget(&self, key: &str) {
        self.inner.mirrors.relock().forget_computer(key);
        self.inner.drop_link(key);
        self.inner.keep();
        (self.inner.events.changed)();
    }

    pub fn computers(&self) -> Vec<Seen> {
        let links = self.inner.links.relock();
        links.iter().map(|linked| linked.seen()).collect()
    }

    /// Asks the computer with `key` to start a session, in `folder` there when it takes one
    /// and else at the top of its drive. `Events::started` hears which.
    pub fn start(&self, key: &str, folder: Option<&str>) {
        if let Some(linked) = self.inner.linked(key) {
            let folder = folder
                .filter(|folder| !folder.is_empty() && linked.can("start-in"))
                .map(str::to_owned);
            linked.ask(&Ask::Start { folder });
        }
    }

    /// Opens `folder` of the computer with `key` in its rows, or closes it when it is open.
    /// The drive itself is the empty id. An opened folder's files follow once that computer
    /// lists them.
    pub fn toggle_folder(&self, key: &str, folder: &str) {
        let Some(linked) = self.inner.linked(key) else {
            return;
        };
        if linked.files.relock().toggle(folder) {
            linked.ask(&Ask::List {
                folder: Some(folder.to_owned()).filter(|folder| !folder.is_empty()),
            });
        }
        (self.inner.events.changed)();
    }

    /// Copies `file` of the computer with `key` into `folder` here, under the folders it is
    /// in there, replacing an earlier copy. `Events::fetched` hears when it is there; one that
    /// could not be copied is named in `Seen::not_copied`. From then on the copy and the file
    /// are kept the same (`mirror`). False when the file is not one that computer listed.
    pub fn fetch(&self, key: &str, file: &str, folder: &Path) -> bool {
        let Some(linked) = self.inner.linked(key) else {
            return false;
        };
        let wanted = {
            let files = linked.files.relock();
            let item = files.item(file).filter(|item| !item.is_folder());
            let trail = files
                .trail_of(file)
                .filter(|trail| trail.iter().all(|name| files::plain(name)));
            item.zip(trail)
        };
        let Some((item, trail)) = wanted else {
            return false;
        };
        let Some(name) = item.file_name() else {
            return false;
        };
        linked.not_copied.relock().clear();
        let to = trail
            .iter()
            .fold(folder.to_path_buf(), |to, name| to.join(name));
        let copy = Copy {
            file: file.to_owned(),
            trail,
            there: item.stamp().unwrap_or_default(),
            to: to.join(&name),
            name,
            opens: true,
        };
        self.inner.copy(&linked, copy);
        true
    }

    /// A terminal here in `view` that shows `session` of the computer with `key`. It shows
    /// nothing until that computer is reached, and catches up whenever it is reached again.
    pub fn show(
        &self,
        key: &str,
        session: &str,
        view: ViewSize,
        palette: Palette,
    ) -> Option<Terminal> {
        let linked = self.inner.linked(key)?;
        let side = Arc::new(FarSide {
            linked: Arc::downgrade(&linked),
            session: session.to_owned(),
            grid: Mutex::new(GridSize {
                columns: 0,
                lines: 0,
            }),
            followed: AtomicBool::new(false),
        });
        let far: Arc<dyn Far> = side.clone();
        let terminal = Terminal::of_far(view, far, palette);
        let grid = *side.grid.relock();
        linked.shown.relock().insert(
            session.to_owned(),
            Shown {
                terminal: terminal.same(),
                side: Arc::clone(&side),
            },
        );
        side.followed.store(true, Ordering::Relaxed);
        linked.follow(session, grid);
        Some(terminal)
    }
}

/// How a conversation with a computer ended.
#[derive(PartialEq, Eq)]
enum Ended {
    /// The link closed or was never opened; try again.
    Lost,
    /// The computer refused this one, or the person forgot it.
    Over,
}

impl Inner {
    fn linked(&self, key: &str) -> Option<Arc<Linked>> {
        let links = self.links.relock();
        links
            .iter()
            .find(|linked| linked.computer.relock().key == key)
            .cloned()
    }

    /// Stops and unlists the link to the computer with `key`. Its terminals here end.
    fn drop_link(&self, key: &str) {
        let dropped: Vec<Arc<Linked>> = {
            let mut links = self.links.relock();
            let (dropped, kept) = links
                .drain(..)
                .partition(|linked| linked.computer.relock().key == key);
            *links = kept;
            dropped
        };
        for linked in dropped {
            linked.forgotten.store(true, Ordering::Relaxed);
            *linked.sending.relock() = None;
            let shown: Vec<Terminal> = linked
                .shown
                .relock()
                .values()
                .map(|shown| shown.terminal.same())
                .collect();
            for terminal in shown {
                terminal.far_ended();
            }
        }
    }

    /// Saves the key and every computer that has taken this one's pairing.
    fn keep(&self) {
        let computers = self
            .links
            .relock()
            .iter()
            .filter(|linked| linked.code.relock().is_none())
            .map(|linked| linked.computer.relock().clone())
            .collect();
        let kept = Kept {
            secret: key_hex(&self.secret),
            computers,
        };
        let saved = serde_json::to_vec_pretty(&kept)
            .map_err(std::io::Error::other)
            .and_then(|bytes| write_private(&self.path, &bytes));
        if let Err(failed) = saved {
            eprintln!("computers\tthe paired computers were not saved: {failed}");
        }
    }

    /// Lists `linked` and reaches its computer on a thread of its own until it is forgotten.
    fn reach(self: &Arc<Self>, linked: Arc<Linked>) {
        self.links.relock().push(Arc::clone(&linked));
        let inner = Arc::clone(self);
        let spawned = std::thread::Builder::new()
            .name("northroom-computer-link".to_owned())
            .spawn(move || inner.serve(&linked));
        if let Err(failed) = spawned {
            eprintln!("computers\ta link's thread did not start: {failed}");
        }
    }

    fn over(&self, linked: &Linked) -> bool {
        self.closed.load(Ordering::Relaxed) || linked.forgotten.load(Ordering::Relaxed)
    }

    /// Reaches `linked`'s computer again and again until it is forgotten or refuses.
    fn serve(self: &Arc<Self>, linked: &Arc<Linked>) {
        let mut wait = RETRY_FIRST;
        // A copy of the host is made there once for each time the computer asks for one, so a
        // copy that does not help is not made over and over.
        let mut may_set_up = true;
        while !self.over(linked) {
            self.stands(linked, Standing::Connecting);
            let (ended, welcomed, said) = self.connect(linked);
            *linked.sending.relock() = None;
            linked.can.relock().clear();
            self.fetches_failed(linked);
            if ended == Ended::Over {
                break;
            }
            may_set_up |= welcomed;
            if self.lost(linked, welcomed, &said, &mut may_set_up) {
                continue;
            }
            wait = if welcomed {
                RETRY_FIRST
            } else {
                (wait * 2).min(RETRY_MOST)
            };
            self.rest(linked, wait);
        }
    }

    /// The link to `linked`'s computer was lost, having `said` why. True when a copy of the
    /// host was made there (`may_set_up`), so the next try is at once; else the computer stands
    /// out of reach, with why kept for the person.
    fn lost(&self, linked: &Linked, welcomed: bool, said: &str, may_set_up: &mut bool) -> bool {
        let wants_host = said.contains(MISSING) || said.contains(OLDER);
        if wants_host && std::mem::take(may_set_up) && self.set_up(linked) {
            return true;
        }
        if !welcomed && !wants_host {
            *linked.why.relock() = install::reason(said);
        }
        self.stands(linked, Standing::OutOfReach);
        false
    }

    /// Copies this computer's host to `linked`'s machine, which has none or an older one.
    /// False when it could not be, with why kept for the person.
    fn set_up(&self, linked: &Linked) -> bool {
        let Some(target) = linked.computer.relock().ssh.clone() else {
            return false;
        };
        self.stands(linked, Standing::SettingUp);
        match install::install(&self.ssh, &target, None) {
            Ok(()) => true,
            Err(why) => {
                eprintln!("computers\tNorthroom was not copied to {target}: {why}");
                *linked.why.relock() = why;
                false
            }
        }
    }

    /// Waits `most` before the next try, or less once the link is over.
    fn rest(&self, linked: &Linked, most: Duration) {
        let started = std::time::Instant::now();
        while started.elapsed() < most && !self.over(linked) {
            std::thread::sleep(HEARD_EVERY);
        }
    }

    fn stands(&self, linked: &Linked, standing: Standing) {
        let changed = std::mem::replace(&mut *linked.standing.relock(), standing) != standing;
        if changed {
            (self.events.changed)();
        }
    }

    /// Opens the link to `computer`: through SSH for a machine reached that way, else dialled
    /// by its key.
    fn dial(&self, computer: &Computer) -> Option<Client> {
        if let Some(target) = &computer.ssh {
            let command = self.ssh.command(target, &install::connect_line());
            return Client::through(command).ok();
        }
        let secret = Secret::from_bytes(&self.secret);
        Client::connect(secret, computer.relays(), computer.address()?).ok()
    }

    /// Dials the computer and talks with it until the link ends. Also whether it welcomed this
    /// one, which makes the next try a prompt one, and what the program the link ran through
    /// said went wrong.
    fn connect(self: &Arc<Self>, linked: &Arc<Linked>) -> (Ended, bool, String) {
        let computer = linked.computer.relock().clone();
        if computer.ssh.is_none() && computer.address().is_none() {
            return (Ended::Over, false, String::new());
        }
        let Some(client) = self.dial(&computer) else {
            return (Ended::Lost, false, String::new());
        };
        *linked.sending.relock() = client.sending();
        if let Some(code) = linked.code.relock().clone() {
            linked.ask(&Ask::Pair {
                code,
                name: self.name.clone(),
            });
        }
        linked.ask(&Ask::Hello);
        self.talk(linked, &client)
    }

    /// Talks with `linked`'s computer over `client` until the link ends (`connect`), listing
    /// its sessions and files every so often once it has welcomed this one.
    fn talk(self: &Arc<Self>, linked: &Arc<Linked>, client: &Client) -> (Ended, bool, String) {
        let mut welcomed = false;
        let mut listed: Option<Instant> = None;
        loop {
            if welcomed && listed.is_none_or(|listed| listed.elapsed() >= LIST_EVERY) {
                linked.list();
                self.sync(linked);
                listed = Some(Instant::now());
            }
            match client.hear(HEARD_EVERY) {
                Heard::Closed => return (Ended::Lost, welcomed, client.said()),
                Heard::Quiet if self.over(linked) => return (Ended::Over, welcomed, String::new()),
                Heard::Quiet => {}
                Heard::Message(bytes) => match self.told(linked, &bytes) {
                    Some(Ended::Over) => return (Ended::Over, welcomed, String::new()),
                    Some(Ended::Lost) | None => welcomed |= self.is_connected(linked),
                },
            }
        }
    }

    fn is_connected(&self, linked: &Linked) -> bool {
        *linked.standing.relock() == Standing::Connected
    }

    /// Acts on one message from `linked`'s computer. Says so when it ends the link for good.
    fn told(self: &Arc<Self>, linked: &Arc<Linked>, bytes: &[u8]) -> Option<Ended> {
        match serde_json::from_slice(bytes).unwrap_or(Told::Other) {
            Told::Welcome { host, can } => {
                *linked.can.relock() = can;
                self.welcomed(linked, host);
            }
            Told::Refused {} => {
                self.refused(linked);
                return Some(Ended::Over);
            }
            Told::Sessions { sessions } => {
                *linked.sessions.relock() = sessions;
                (self.events.changed)();
            }
            Told::Started { session } => {
                let key = linked.computer.relock().key.clone();
                (self.events.started)(&key, &session);
            }
            Told::Gone { session } => {
                if let Some(terminal) = linked.terminal(&session) {
                    terminal.far_ended();
                }
            }
            Told::Output { session, data } => Self::output(linked, &session, &data),
            Told::Folder {
                folder,
                name,
                items,
            } => {
                if linked.files.relock().took(folder, name, items) {
                    (self.events.changed)();
                }
            }
            Told::NoFolder { folder } => {
                if linked.files.relock().gone(folder) {
                    (self.events.changed)();
                }
            }
            Told::Bytes {
                file,
                picture: None,
                from,
                size,
                data,
            } => self.piece(linked, &file, from, size, &data),
            Told::NoFile {
                file,
                picture: None,
            } => self.no_file(linked, &file),
            Told::Written {
                file,
                size,
                changed,
            } => self.written(linked, &file, Stamp { size, changed }),
            // Written there since it was listed: the next listing shows both changed.
            Told::Kept { file } => {
                linked.writing.relock().remove(&file);
            }
            Told::Bytes { .. } | Told::NoFile { .. } | Told::Other => {}
        }
        None
    }

    /// Gives what `session` wrote there, `data`, to the terminal here that shows it.
    fn output(linked: &Linked, session: &str, data: &str) {
        let heard = crate::remote::bytes::read(data).zip(linked.terminal(session));
        if let Some((bytes, terminal)) = heard {
            terminal.heard_far(&bytes);
        }
    }

    /// The computer could not read `file`, or could not write it: its copy here ends, and a
    /// copy that was being sent is named as not sent.
    fn no_file(&self, linked: &Linked, file: &str) {
        // What it could not read, or could not write.
        self.fetched(linked, file, false);
        if let Some(sent) = linked.writing.relock().remove(file) {
            // Left as changed here, so it is not sent again until it changes again.
            let name = sent.path.file_name().unwrap_or_default().to_string_lossy();
            self.not_sent(linked, &name);
            linked.settled.relock().insert(sent.path, Instant::now());
        }
    }

    /// Writes the piece of `file` that starts at `from`, of a file `size` bytes long, and asks
    /// for the next, or ends the copy after the last.
    fn piece(&self, linked: &Linked, file: &str, from: u64, size: u64, data: &str) {
        let wrote = {
            let mut fetching = linked.fetching.relock();
            let Some(fetch) = fetching.get_mut(file).filter(|fetch| fetch.next == from) else {
                return;
            };
            let bytes = crate::remote::bytes::read(data).filter(|_| size <= FETCH_MOST_BYTES);
            bytes.and_then(|bytes| {
                std::io::Write::write_all(&mut fetch.out, &bytes).ok()?;
                fetch.next += bytes.len() as u64;
                // The next piece's start, until the file's end or a piece with nothing in it.
                Some(Some(fetch.next).filter(|next| !bytes.is_empty() && *next < size))
            })
        };
        match wrote {
            Some(Some(next)) => linked.read(file, next),
            Some(None) => self.fetched(linked, file, true),
            None => self.fetched(linked, file, false),
        }
    }

    /// Ends the copy of `file`: the whole file takes its name here and is kept as that file's
    /// copy from now on, or what was written is removed.
    fn fetched(&self, linked: &Linked, file: &str, whole: bool) {
        let Some(fetch) = linked.fetching.relock().remove(file) else {
            return;
        };
        let Fetch {
            name,
            trail,
            there,
            part,
            to,
            out,
            opens,
            was,
            ..
        } = fetch;
        drop(out);
        if whole && !opens && Stamp::of(&to) != was {
            // Saved here while it was on its way: both changed, as the next look finds.
            let _ = std::fs::remove_file(&part);
            return;
        }
        let here = Some(()).filter(|()| whole && placed(&part, &to).is_ok());
        let Some(here) = here.and_then(|()| Stamp::of(&to)) else {
            let _ = std::fs::remove_file(&part);
            *linked.not_copied.relock() = name;
            (self.events.changed)();
            return;
        };
        linked.both_changed.relock().retain(|both| *both != name);
        let mirror = Mirror {
            computer: linked.computer.relock().key.clone(),
            trail,
            name,
            path: to.clone(),
            here,
            there,
        };
        self.mirrors.relock().put(mirror);
        if opens {
            (self.events.fetched)(&to);
        } else {
            (self.events.changed)();
        }
    }

    /// Starts copying a file here (`Copy`), unless it is being copied already.
    fn copy(&self, linked: &Linked, copy: Copy) {
        let Copy {
            file,
            name,
            trail,
            there,
            to,
            opens,
        } = copy;
        let mut fetching = linked.fetching.relock();
        if fetching.contains_key(&file) {
            return;
        }
        let folder = to.parent().unwrap_or(Path::new(""));
        // Hidden, so the drive does not list it while it fills.
        let part = folder.join(format!(".{name}.part"));
        let made = std::fs::create_dir_all(folder).and_then(|()| std::fs::File::create(&part));
        let out = match made {
            Ok(out) => out,
            Err(failed) => {
                eprintln!("computers\t{name} was not copied here: {failed}");
                drop(fetching);
                *linked.not_copied.relock() = name;
                (self.events.changed)();
                return;
            }
        };
        let fetch = Fetch {
            was: Stamp::of(&to),
            name,
            trail,
            there,
            part,
            to,
            out,
            next: 0,
            opens,
        };
        fetching.insert(file.clone(), fetch);
        drop(fetching);
        linked.read(&file, 0);
    }

    /// The link ended: no copy under way can finish, either way, and what was listed is no
    /// longer known to be so.
    fn fetches_failed(&self, linked: &Linked) {
        let files: Vec<String> = linked.fetching.relock().keys().cloned().collect();
        for file in files {
            self.fetched(linked, &file, false);
        }
        linked.writing.relock().clear();
        linked.files.relock().forget_listed();
    }

    /// Brings each copy of `linked`'s files and its file back to the same (`mirror`): a copy
    /// saved here is written there, a file written there is copied here again, and one that
    /// changed on both sides is named and left. A copy deleted here, or whose file is gone
    /// there, is forgotten. Only with a computer that takes `write`: with any other a copy is
    /// only a copy.
    fn sync(&self, linked: &Linked) {
        if !linked.can("write") {
            return;
        }
        let key = linked.computer.relock().key.clone();
        let mirrors = self.mirrors.relock().of(&key);
        let mut lists: Vec<Option<String>> = Vec::new();
        let mut both = Vec::new();
        for mirror in mirrors {
            self.sync_one(linked, mirror, &mut lists, &mut both);
        }
        let changed = std::mem::replace(&mut *linked.both_changed.relock(), both.clone()) != both;
        if changed {
            (self.events.changed)();
        }
        // The folders the copies' files are in, which the rows may not have open.
        let listed = linked.files.relock().wanted();
        lists.sort();
        lists.dedup();
        for folder in lists.into_iter().filter(|folder| !listed.contains(folder)) {
            linked.ask(&Ask::List { folder });
        }
    }

    /// Brings the copy `mirror` and its file back to the same (`sync`). The folders to list
    /// to find its file are added to `lists`, and its name to `both` when both changed.
    fn sync_one(
        &self,
        linked: &Linked,
        mirror: Mirror,
        lists: &mut Vec<Option<String>>,
        both: &mut Vec<String>,
    ) {
        let Some(here) = Stamp::of(&mirror.path) else {
            self.mirrors.relock().forget(&mirror.path);
            return;
        };
        let found = linked.files.relock().find(&mirror.trail, &mirror.name);
        lists.extend(found.lists);
        if found.gone {
            self.mirrors.relock().forget(&mirror.path);
            return;
        }
        // A computer that does not say when a file was written keeps no copy in step.
        let Some(item) = found.item else {
            return;
        };
        let Some(there) = item.stamp() else {
            return;
        };
        if Self::is_held(linked, &mirror.path, &item.id) {
            return;
        }
        match mirror.step(here, there) {
            Step::Nothing => {}
            Step::Send => self.send(linked, &mirror, &item.id, (here, there)),
            Step::Take => {
                let copy = Copy {
                    file: item.id,
                    name: mirror.name,
                    trail: mirror.trail,
                    there,
                    to: mirror.path,
                    opens: false,
                };
                self.copy(linked, copy);
            }
            Step::Both => both.push(mirror.name),
        }
    }

    /// Whether the copy at `path` of the file `file` is left alone for now: it was written
    /// there a moment ago, or it is on its way one way or the other.
    fn is_held(linked: &Linked, path: &Path, file: &str) -> bool {
        let settling = linked
            .settled
            .relock()
            .get(path)
            .is_some_and(|written| written.elapsed() < SETTLES_IN);
        let busy = linked.fetching.relock().contains_key(file)
            || linked.writing.relock().contains_key(file);
        settling || busy
    }

    /// Writes the copy `mirror` to the file `file` there, piece by piece, as long as the file
    /// is still as it was listed (`stamps`: the copy's, and the file's). `written` answers the
    /// last piece, or `kept` when someone there wrote it meanwhile.
    fn send(&self, linked: &Linked, mirror: &Mirror, file: &str, stamps: (Stamp, Stamp)) {
        let (here, there) = stamps;
        let read = Some(())
            .filter(|()| here.size <= SEND_MOST_BYTES)
            .and_then(|()| std::fs::read(&mirror.path).ok());
        let Some(bytes) = read else {
            self.not_sent(linked, &mirror.name);
            return;
        };
        let sent = Sent {
            path: mirror.path.clone(),
            here,
        };
        linked.writing.relock().insert(file.to_owned(), sent);
        let pieces: Vec<&[u8]> = if bytes.is_empty() {
            vec![&[]]
        } else {
            bytes.chunks(PIECE_BYTES).collect()
        };
        let last = pieces.len() - 1;
        for (index, piece) in pieces.into_iter().enumerate() {
            linked.ask(&Ask::Write {
                file: file.to_owned(),
                from: (index * PIECE_BYTES) as u64,
                data: crate::remote::bytes::written(piece),
                last: index == last,
                // Taken only while the file is still what this copy was made from.
                was: (index == last).then_some(there),
            });
        }
    }

    /// The other computer took the copy written to `file`: the two match, as they are now.
    fn written(&self, linked: &Linked, file: &str, there: Stamp) {
        let Some(sent) = linked.writing.relock().remove(file) else {
            return;
        };
        self.mirrors.relock().matched(&sent.path, sent.here, there);
        linked.settled.relock().insert(sent.path, Instant::now());
        if !std::mem::take(&mut *linked.not_sent.relock()).is_empty() {
            (self.events.changed)();
        }
    }

    /// The copy called `name` was not written there. It is tried again when it next changes.
    fn not_sent(&self, linked: &Linked, name: &str) {
        let said = std::mem::replace(&mut *linked.not_sent.relock(), name.to_owned());
        if said != name {
            (self.events.changed)();
        }
    }

    /// The computer let this one in: it is kept from now on, under the name it gives itself,
    /// and every terminal here that shows one of its sessions follows that session again.
    fn welcomed(&self, linked: &Linked, host: String) {
        linked.why.relock().clear();
        let paired_now = linked.code.relock().take().is_some();
        // A machine reached through SSH keeps the name the person reaches it by.
        let renamed = {
            let mut computer = linked.computer.relock();
            computer.ssh.is_none() && std::mem::replace(&mut computer.name, host.clone()) != host
        };
        if paired_now || renamed {
            self.keep();
        }
        if *linked.standing.relock() == Standing::Connected {
            return;
        }
        let following: Vec<(String, GridSize)> = linked
            .shown
            .relock()
            .iter()
            .map(|(session, shown)| (session.clone(), *shown.side.grid.relock()))
            .collect();
        for (session, grid) in following {
            linked.follow(&session, grid);
        }
        self.stands(linked, Standing::Connected);
    }

    /// The computer turned this one away: the code was wrong or stale, or the person there
    /// forgot this computer. It is no longer kept.
    fn refused(&self, linked: &Linked) {
        let key = linked.computer.relock().key.clone();
        self.drop_link(&key);
        self.keep();
        (self.events.changed)();
    }
}

#[cfg(test)]
mod tests;
