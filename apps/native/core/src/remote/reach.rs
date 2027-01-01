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
//! The other computer's drive is kept here as a folder of its own (`drive`), which the window
//! shows as it shows this computer's.
//!
//! A session there that is a conversation is drawn here as one (ADR-0032): its log is copied
//! here as it grows (`logs`), and what the person says, picks or stops goes there as the order
//! the bridge would be given here (`orders`).

mod drive;
mod look;
mod orders;
mod pages;
mod tabs;

use crate::columns::{read_tabs, DriveLook, SharedTab, TabsTold};
use crate::commands::files::{Finds, Found, Kind, Walk};
use crate::remote::alike::{Alike, Exchange, Wearer};
use crate::remote::devices::{key_hex, parse_key_hex, write_keys};
use crate::remote::host::{MISSING, OLDER};
use crate::remote::install::{self, Ssh};
use crate::remote::logs::Copies;
use crate::remote::pairing::Invite;
use crate::remote::protocol::{Ask, Match, Stamp, FOLDERS, LANES, LIVE, OUTPUT, SET};
use crate::remote::set::{At, Member, Set};
use crate::sessions::conversation::gap::Checks;
use crate::sessions::starts::Starts;
use crate::terminal::activity::Activity;
use crate::terminal::agent::Agent;
use crate::terminal::cells::GridSize;
use crate::terminal::launch::Elsewhere;
use crate::terminal::{Checked, Far, Logged, Palette, Terminal, ViewSize};
use crate::Relock;
use drive::{Drive, Event, Hands};
use look::Look;
use northroom_bridge::order::Order;
use northroom_link::{Address, Client, Heard, Lane, Networks, Relays, Secret, Sending};
use orders::{pieces, Due, Lost, Orders};
pub use pages::FarPage;
use pages::{Pages, Piece};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, Weak};
use std::time::{Duration, Instant, SystemTime};
use tabs::Tabs;

/// The file in the app's folder that keeps this computer's key as a device and the computers
/// it has paired with.
pub const FILE: &str = "computers.json";

/// How long one wait for the other computer's next message lasts, which is also how soon a
/// link notices it was forgotten.
const HEARD_EVERY: Duration = Duration::from_millis(200);
/// How long after a link fails or closes the next try is made: first, and at most. Each try
/// that fails doubles the wait, and one is made at once when the networks here change.
#[cfg(not(test))]
const RETRY_FIRST: Duration = Duration::from_millis(250);
#[cfg(test)]
const RETRY_FIRST: Duration = Duration::from_millis(5);
const RETRY_MOST: Duration = Duration::from_secs(30);
/// How long rules that forbid links are taken to stand when no change to them is heard.
const RULES_KEPT: Duration = Duration::from_secs(60 * 60);
/// The most of what an agent there opened that waits until it is known where the drive is.
const OPENED_EARLY_MOST: usize = 8;
/// A link's thread looks up every `HEARD_EVERY`. One that did not for this long was asleep, with
/// the computer.
const SLEPT_LEAST: Duration = Duration::from_secs(3);
/// How long a try that began before the networks here changed is still given to be answered. After
/// waking, the first is made before there is any network, and would say its next word only when
/// its own turn comes, seconds after there is one.
#[cfg(not(test))]
const ANSWERED_WITHIN: Duration = Duration::from_secs(2);
#[cfg(test)]
const ANSWERED_WITHIN: Duration = Duration::from_millis(200);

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
    /// The key it dials others with, once it said so: it is one of the person's set
    /// (`remote::set`), which it and this computer tell each other of.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
}

impl Computer {
    fn of(invite: &Invite) -> Self {
        Self {
            key: key_hex(&invite.key),
            name: invite.host.clone(),
            relay: invite.relay.clone(),
            direct: invite.direct.iter().map(ToString::to_string).collect(),
            ssh: None,
            device: None,
        }
    }

    /// The computer `member` of the person's set is, reached `at`.
    fn in_set(member: &Member, at: &At) -> Self {
        Self {
            key: at.key.clone(),
            name: member.name.clone(),
            relay: at.relay.clone(),
            direct: at.direct.clone(),
            ssh: None,
            device: Some(member.key.clone()),
        }
    }

    /// Goes by what is told of it in the set, and by where it says itself that it is
    /// (`by_itself`). Whether that is news.
    fn learns(&mut self, member: &Member, at: &At, by_itself: bool) -> bool {
        let before = self.clone();
        self.device = Some(member.key.clone());
        if by_itself {
            self.relay = at.relay.clone().or_else(|| self.relay.take());
            self.direct.clone_from(&at.direct);
        }
        *self != before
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
            device: None,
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
    /// Its name there, in letters, digits and dashes (`is_name`).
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
    /// What it asks the person; empty unless it needs them and said what for.
    #[serde(default)]
    pub question: String,
    /// The conversation it is, when that computer's bridge runs its agent; empty until it says
    /// which.
    #[serde(default)]
    pub bridge: Option<String>,
    /// The folders it works in there (`Terminal::works_in`), the one it started in last.
    #[serde(default)]
    pub works_in: Vec<String>,
}

/// Whether `id` can name a session here: it is part of its id among this computer's, which
/// lists of them join with commas.
fn is_name(id: &str) -> bool {
    let plain = |letter: char| letter.is_ascii_alphanumeric() || "-_.:".contains(letter);
    !id.is_empty() && id.chars().all(plain)
}

impl FarSession {
    /// The agent that runs in it.
    pub fn agent(&self) -> Option<Agent> {
        let mut agents = Agent::ALL.into_iter();
        agents.find(|agent| agent.label() == self.agent)
    }

    /// What it is doing, as its computer lists it.
    pub fn doing_what(&self) -> Activity {
        Activity::named(&self.activity).unwrap_or(Activity::Idle)
    }

    /// The agent and the conversation this session is, when it is one.
    fn conversation(&self) -> Option<(Agent, &str)> {
        let conversation = self.bridge.as_deref().filter(|id| !id.is_empty())?;
        Some((self.agent()?, conversation))
    }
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
        /// The person's own folder there.
        #[serde(default)]
        home: Option<String>,
    },
    Refused {
        #[serde(default)]
        why: String,
        /// When the person took this computer out, from one that says so.
        #[serde(default)]
        when: Option<u64>,
    },
    /// The person's devices, as that computer knows them.
    Set(Set),
    Sessions {
        sessions: Vec<FarSession>,
    },
    Started {
        session: String,
        #[serde(default)]
        token: Option<String>,
    },
    Gone {
        session: String,
    },
    Output {
        session: String,
        data: String,
    },
    Found {
        path: String,
        folder: bool,
        #[serde(flatten)]
        stamp: Stamp,
    },
    NotFound {
        path: String,
    },
    Checks {
        session: String,
        #[serde(flatten)]
        checks: Checks,
    },
    DriveLook {
        #[serde(flatten)]
        look: DriveLook,
    },
    Tabs {
        #[serde(deserialize_with = "read_tabs")]
        tabs: Vec<SharedTab>,
    },
    Matches {
        matches: Vec<Match>,
    },
    Alike(Alike),
    Starts {
        #[serde(flatten)]
        starts: Starts,
    },
    Opened {
        path: String,
        #[serde(flatten)]
        stamp: Stamp,
    },
    Listing {
        folder: String,
        at: String,
        data: String,
        /// The rest of `data` follows.
        #[serde(default)]
        more: bool,
    },
    NoListing {
        folder: String,
    },
    Listed {
        arranged: u64,
    },
    Bytes {
        file: String,
        #[serde(default)]
        picture: Option<usize>,
        from: u64,
        size: u64,
        #[serde(default)]
        changed: Option<u64>,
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
        size: u64,
        changed: u64,
    },
    Log {
        session: String,
        conversation: String,
        from: u64,
        data: String,
    },
    NoLog {
        session: String,
    },
    Live {
        file: String,
        live: String,
    },
    NoLive {
        file: String,
    },
    Fetched {
        live: String,
        request: u64,
        #[serde(default)]
        status: Option<u16>,
        from: u64,
        size: u64,
        data: String,
    },
    LiveChanged {
        live: String,
    },
    Receipt {
        token: String,
        ok: bool,
        #[serde(default)]
        value: Option<String>,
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
    /// Whether that computer shows its drive to others: one with an older Northroom does not.
    pub shows_drive: bool,
    /// The names of the files changed here that could not be written there.
    pub not_sent: Vec<String>,
}

/// What the app does with a computer's key, what a start asked of it goes by, and the session
/// that computer started for it.
pub type Started = Box<dyn Fn(&str, &str, &str) + Send + Sync>;
/// What the app does with a computer's key and the sessions that ended there.
pub type Over = Box<dyn Fn(&str, &[String]) + Send + Sync>;
/// What the app does with a computer's key and the file kept here that was opened there.
pub type Opened = Box<dyn Fn(&str, &Path) + Send + Sync>;

/// What the app does when a paired computer says something that is not a terminal's own.
pub struct Events {
    /// A computer's standing, name or sessions changed, or one was added or forgotten.
    pub changed: Box<dyn Fn() + Send + Sync>,
    /// The computer with this key started the session this computer asked it for.
    pub started: Started,
    /// These sessions of the computer with this key ended while it was connected.
    pub ended: Over,
    /// A program or an agent of the computer with this key opened the file kept here at the path.
    pub opened: Opened,
    /// The file or folder at the path was made here for another computer's drive, never got there
    /// and is in none any more: it goes to the trash here, where the person finds it.
    pub let_go: Box<dyn Fn(&Path) + Send + Sync>,
    /// Something the person asked of a computer was not done.
    pub failed: Box<dyn Fn(Failed) + Send + Sync>,
    /// How the app looks, which every computer of the person's shares.
    pub look: Box<dyn Wearer>,
    /// The person's devices, which they share too.
    pub family: Box<dyn Family>,
}

/// What this computer knows of the person's devices, as its links to others use it. No lock of
/// this module is held while one of these is called.
pub trait Family: Send + Sync {
    /// The set to tell the others. `None` while there is none.
    fn set(&self) -> Option<Set>;
    /// The person paired this computer with the one called `name`, by the code that one showed.
    fn joined(&self, name: &str);
    /// The code shown by the computer called `name` was not taken.
    fn not_joined(&self, name: &str);
    /// A computer of the set `said` who is in it.
    fn heard(&self, said: &Set);
    /// This computer was taken out of the set by the one that dials with `device`, which it is to
    /// forget (`Reach::forget`).
    fn taken_out(&self, device: &str);
}

/// Something the person asked of the computer called `computer` that was not done, for them to
/// know of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failed {
    /// A change to its drive, for the reason that computer gives in words.
    Change { why: String },
    /// This file can't be sent there. What was said with it was not taken from its box.
    File { computer: String, file: PathBuf },
    /// The message of `words` and `files` was not said there: they are the person's to get back.
    /// `refused` is the file it failed for, if it was one, and `session` the one it was for (its
    /// computer's key, and its name there) while that still runs.
    Message {
        computer: String,
        session: Option<(String, String)>,
        words: String,
        files: Vec<PathBuf>,
        refused: Option<PathBuf>,
    },
    /// The session asked for by `token` was not started.
    Start { computer: String, token: String },
}

/// A session asked for and not yet known to be started.
struct Starting {
    token: String,
    ask: Ask,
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
    /// The person's own folder there, once it said which.
    home: Mutex<Option<PathBuf>>,
    look: Mutex<Look>,
    tabs: Mutex<Tabs>,
    alike: Mutex<Exchange>,
    /// Who hears what is found in its drive, while something is searched, and what was found last.
    finds: Mutex<Option<Finds>>,
    matched: Mutex<Vec<Match>>,
    /// What a new session of its can start with, once it said so.
    starts: Mutex<Option<Starts>>,
    /// Who waits for how a session's work is checked, by the session.
    checking: Mutex<HashMap<String, Checked>>,
    drive: Drive,
    /// The pages of its drive shown here, and what they ask of its databases.
    pages: Mutex<Pages>,
    /// What an agent there opened before it said where its drive is, to open once it did.
    opened_early: Mutex<Vec<(String, Stamp)>>,
    /// The copies kept here of its conversations' logs, and the conversation each session's
    /// log is followed of on the link there is.
    copies: Copies,
    logs: Mutex<HashMap<String, String>>,
    /// What has come of each folder's listing that is sent in parts.
    listings: Mutex<HashMap<String, String>>,
    orders: Mutex<Orders>,
    /// Held while one file is sent: that computer takes the pieces of one at a time.
    uploading: Mutex<()>,
    starting: Mutex<Vec<Starting>>,
    /// What sessions there are to start with, picked here and not said there yet.
    picks: Mutex<Vec<Ask>>,
    events: Arc<Events>,
    /// The computer listed its sessions on the link there is.
    listed: AtomicBool,
    /// The person just paired this computer with it, so what it says of their devices holds here
    /// though it is not let in yet (`remote::set`).
    joins: AtomicBool,
    /// The set it was last told, on the link there is.
    set_told: Mutex<Option<Set>>,
}

impl Linked {
    /// The link of `inner` to `computer`. What is kept of that computer is in the app's folder.
    fn new(inner: &Inner, computer: Computer, code: Option<String>) -> Arc<Self> {
        let copies = Copies::of(inner.support(), &computer.key);
        copies.tidy();
        let events = Arc::clone(&inner.events);
        let lets_go = Arc::clone(&inner.events);
        let tells = Arc::clone(&inner.events);
        Arc::new_cyclic(|linked: &Weak<Self>| {
            let linked = linked.clone();
            let hands = Hands {
                ask: Box::new(move |ask| {
                    if let Some(linked) = linked.upgrade() {
                        linked.ask(ask);
                    }
                }),
                changed: Box::new(move || (events.changed)()),
                let_go: Box::new(move |left| (lets_go.let_go)(left)),
            };
            let kept = copies.keeps_in().to_owned();
            Self {
                drive: Drive::open(kept, inner.name.clone(), hands),
                copies,
                pages: Mutex::default(),
                logs: Mutex::default(),
                opened_early: Mutex::default(),
                listings: Mutex::default(),
                orders: Mutex::default(),
                uploading: Mutex::default(),
                starting: Mutex::default(),
                picks: Mutex::default(),
                events: tells,
                listed: AtomicBool::new(false),
                joins: AtomicBool::new(false),
                set_told: Mutex::default(),
                computer: Mutex::new(computer),
                code: Mutex::new(code),
                sending: Mutex::new(None),
                standing: Mutex::new(Standing::Connecting),
                sessions: Mutex::new(Vec::new()),
                shown: Mutex::new(HashMap::new()),
                forgotten: AtomicBool::new(false),
                why: Mutex::new(String::new()),
                can: Mutex::new(Vec::new()),
                home: Mutex::default(),
                look: Mutex::default(),
                tabs: Mutex::default(),
                alike: Mutex::default(),
                finds: Mutex::default(),
                matched: Mutex::default(),
                starts: Mutex::default(),
                checking: Mutex::default(),
            }
        })
    }

    fn is_connected(&self) -> bool {
        *self.standing.relock() == Standing::Connected
    }

    fn can(&self, message: &str) -> bool {
        self.can.relock().iter().any(|can| can == message)
    }

    /// Asks the other computer, if the link is open.
    fn ask(&self, ask: &Ask) {
        if let Some(sending) = self.sending.relock().as_ref() {
            say(sending, ask);
        }
    }

    /// Does `what` to the pages shown here, and says there what comes of it, in the order it does.
    fn say_of_pages<T>(&self, what: impl FnOnce(&mut Pages) -> (T, Vec<Ask>)) -> T {
        // Held while they are sent, so what two threads say keeps its order.
        let mut pages = self.pages.relock();
        let (out, asks) = what(&mut pages);
        for ask in asks {
            self.ask(&ask);
        }
        out
    }

    /// Follows the log of each conversation shown here that is not followed yet, from where
    /// its copy ends.
    fn follow_logs(&self) {
        if !self.can("log") {
            return;
        }
        let shown: Vec<String> = self.shown.relock().keys().cloned().collect();
        let sessions = self.sessions.relock();
        let mut logs = self.logs.relock();
        for session in sessions.iter().filter(|one| shown.contains(&one.id)) {
            let Some((_, conversation)) = session.conversation() else {
                continue;
            };
            if logs.get(&session.id).is_some_and(|of| of == conversation) {
                continue;
            }
            logs.insert(session.id.clone(), conversation.to_owned());
            self.ask(&Ask::Log {
                session: session.id.clone(),
                conversation: conversation.to_owned(),
                from: self.copies.held(conversation),
            });
        }
    }

    /// `data` is what the log of `conversation`, which `session` is, holds from byte `from`. One
    /// that does not go on from its copy is followed anew, from where the copy ends, when the
    /// sessions are next looked at.
    fn logged(&self, session: String, conversation: &str, from: u64, data: &str) {
        if self.logs.relock().get(&session).map(String::as_str) != Some(conversation) {
            return;
        }
        match self.copies.add(conversation, from, data) {
            Some(upto) => {
                self.ask(&Ask::LogTaken { session, upto });
                crate::sessions::conversation::log_grew();
            }
            None => drop(self.logs.relock().remove(&session)),
        }
    }

    /// Sends the orders that have not been, and those a link that went may have lost.
    fn say_orders(self: &Arc<Self>) {
        // Held while they are sent, so two threads that give orders keep theirs in order.
        let mut orders = self.orders.relock();
        let Some(sending) = self.sending.relock().clone() else {
            return;
        };
        for due in orders.next() {
            match due {
                Due::Ask(ask) => say(&sending, &ask),
                Due::File(file, token) => self.send_file(sending.clone(), file, token),
            }
        }
    }

    /// Reads `file` and sends it down `sending` under the name `token`, on a thread of its own:
    /// a large one takes long, and orders are given on the window's.
    fn send_file(self: &Arc<Self>, sending: Sending, file: PathBuf, token: String) {
        let linked = Arc::clone(self);
        let send = move || {
            let read = {
                let _one = linked.uploading.relock();
                let bytes = orders::read(&file);
                // All down the link it was read for: on the next it is sent from its beginning.
                for piece in bytes.iter().flat_map(|bytes| pieces(&file, bytes, &token)) {
                    say(&sending, &piece);
                }
                bytes.is_some()
            };
            if !read {
                linked.answered(&token, false, None);
            }
        };
        let started = std::thread::Builder::new()
            .name("northroom-file-there".to_owned())
            .spawn(send);
        if let Err(failed) = started {
            eprintln!("computers\ta file waits for the next link to be sent: {failed}");
        }
    }

    /// The order or file that goes by `token` was done there, or was not (`Orders::answered`),
    /// and what waited for it goes.
    fn answered(self: &Arc<Self>, token: &str, ok: bool, placed: Option<String>) {
        let lost = self.orders.relock().answered(token, ok, placed);
        if let Some(lost) = lost {
            (self.events.failed)(self.failed_with(lost));
        }
        self.say_orders();
    }

    fn failed_with(&self, lost: Lost) -> Failed {
        let Computer { key, name, .. } = self.computer.relock().clone();
        let Some(words) = lost.words else {
            return Failed::File {
                computer: name,
                file: lost.refused.unwrap_or_default(),
            };
        };
        let sessions = self.sessions.relock();
        let mut talks = sessions.iter().filter(|one| one.conversation().is_some());
        let runs = talks.any(|one| one.id == lost.session);
        Failed::Message {
            computer: name,
            session: runs.then_some((key, lost.session)),
            words,
            files: lost.files,
            refused: lost.refused,
        }
    }

    /// Whether each of `files` that is not that computer's own can be sent there. The person is
    /// told of the first that can't.
    fn can_take(&self, files: &[PathBuf]) -> bool {
        let goes = |file: &&PathBuf| self.drive.there(file).is_some() || orders::can_go(file);
        let Some(stays) = files.iter().find(|file| !goes(file)) else {
            return true;
        };
        (self.events.failed)(Failed::File {
            computer: self.computer.relock().name.clone(),
            file: stays.clone(),
        });
        false
    }

    /// Whether a session was asked for by `token`; it is asked for no more.
    fn took_start(&self, token: &str) -> bool {
        let mut starting = self.starting.relock();
        let before = starting.len();
        starting.retain(|one| one.token != token);
        starting.len() != before
    }

    /// Says what was picked here for new sessions there, once that computer can be told.
    fn say_picks(&self) {
        if !self.can(FOLDERS) {
            return;
        }
        for pick in std::mem::take(&mut *self.picks.relock()) {
            self.ask(&pick);
        }
    }

    /// `part` of the listing of `folder` came, with `more` to come: all of it, once it is here.
    fn whole_listing(&self, folder: &str, part: String, more: bool) -> Option<String> {
        let mut listings = self.listings.relock();
        let mut whole = listings.remove(folder).unwrap_or_default();
        whole.push_str(&part);
        if !more {
            return Some(whole);
        }
        listings.insert(folder.to_owned(), whole);
        None
    }

    /// The link went: nothing is followed on it any more, and what was on its way is said again
    /// on the next.
    fn link_went(&self) {
        *self.sending.relock() = None;
        self.can.relock().clear();
        self.logs.relock().clear();
        self.checking.relock().clear();
        self.listings.relock().clear();
        self.orders.relock().link_went();
        self.look.relock().link_went();
        self.tabs.relock().link_went();
        self.pages.relock().link_went();
        *self.alike.relock() = Exchange::default();
        *self.set_told.relock() = None;
        self.listed.store(false, Ordering::Relaxed);
        self.drive.tell(Event::Went);
    }

    /// Whether it and this computer tell each other of the person's devices: one paired before they
    /// did is not let in here, and says nothing until the person pairs it again.
    fn shares_set(&self) -> bool {
        self.can(SET)
            && (self.joins.load(Ordering::Relaxed) || self.computer.relock().device.is_some())
    }

    /// Tells the computer of the person's devices, `set`, unless it was told the same.
    fn say_set(&self, set: &Set) {
        let mut told = self.set_told.relock();
        if self.shares_set() && told.as_ref() != Some(set) {
            *told = Some(set.clone());
            self.ask(&Ask::Set(set.clone()));
        }
    }

    /// Whether `said` is the word of a computer whose word on the person's devices holds here. The
    /// one that says so names itself first, by the key it is dialled by.
    fn may_say(&self, said: &Set) -> bool {
        let Some(teller) = said.teller() else {
            return false;
        };
        let computer = self.computer.relock();
        let is_it = teller.at.as_ref().is_some_and(|at| at.key == computer.key);
        let known = computer.device.as_ref() == Some(&teller.key);
        is_it && (known || (computer.device.is_none() && self.joins.load(Ordering::Relaxed)))
    }

    /// The computer lists `sessions`. Returns those that ended there since it last did, on the
    /// link there is: one that is not listed after a new link may only not have started yet.
    fn lists(&self, mut sessions: Vec<FarSession>) -> Vec<String> {
        sessions.retain(|session| is_name(&session.id));
        let before = std::mem::replace(&mut *self.sessions.relock(), sessions.clone());
        if !self.listed.swap(true, Ordering::Relaxed) {
            return Vec::new();
        }
        let ids = before.into_iter().map(|session| session.id);
        ids.filter(|id| sessions.iter().all(|session| session.id != *id))
            .collect()
    }

    /// Its drive was searched, and `matches` found.
    fn matches(&self, matches: Vec<Match>) {
        let found = matches.iter().filter_map(|one| {
            let path = Path::new(&one.path);
            Found::at(path, path, one.kind)
        });
        let mut finds = self.finds.relock();
        if finds
            .take_if(|finds| !finds.found(found.collect()))
            .is_none()
        {
            *self.matched.relock() = matches;
        }
    }

    fn see(&self, session: &str) {
        if self.can(FOLDERS) {
            self.ask(&Ask::Seen {
                session: session.to_owned(),
            });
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
            shows_drive: self.can(FOLDERS),
            not_sent: self.drive.not_sent(),
        }
    }
}

fn say(sending: &Sending, ask: &Ask) {
    sending.send(ask.lane(), serde_json::to_vec(ask).unwrap_or_default());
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

    fn order(&self, order: &Order) -> bool {
        let Some(linked) = self.linked.upgrade() else {
            return false;
        };
        let conversation = {
            let sessions = linked.sessions.relock();
            let session = sessions.iter().find(|one| one.id == self.session);
            session
                .and_then(FarSession::conversation)
                .map(|(_, conversation)| conversation.to_owned())
        };
        let Some(conversation) = conversation.filter(|_| linked.can("order")) else {
            return false;
        };
        if let Order::Say { files, .. } = order {
            let files: Vec<PathBuf> = files.iter().map(PathBuf::from).collect();
            if !linked.can_take(&files) {
                return false;
            }
        }
        let there = |file: &Path| linked.drive.there(file);
        let mut orders = linked.orders.relock();
        orders.give(&self.session, &conversation, order, there);
        drop(orders);
        linked.say_orders();
        true
    }

    fn refer(&self, files: &[PathBuf]) {
        let Some(linked) = self.linked.upgrade().filter(|linked| linked.can("order")) else {
            return;
        };
        if !linked.can_take(files) {
            return;
        }
        let there = |file: &Path| linked.drive.there(file);
        linked.orders.relock().name(&self.session, files, there);
        linked.say_orders();
    }

    fn find(&self, path: &Path) -> Option<PathBuf> {
        self.linked.upgrade()?.drive.find(path.to_str()?)
    }

    fn read(&self, path: &Path) -> Option<PathBuf> {
        let linked = self.linked.upgrade()?;
        let here = linked.drive.find(path.to_str()?)?;
        (!linked.drive.is_coming(&here)).then_some(here)
    }

    fn look_in(&self, folder: &Path) {
        if let Some(linked) = self.linked.upgrade() {
            linked.drive.tell(Event::LookedIn(folder.to_owned()));
        }
    }

    fn changes(&self) -> u64 {
        drive::changes()
    }

    fn home(&self) -> Option<PathBuf> {
        self.linked.upgrade()?.home.relock().clone()
    }

    fn works_in(&self) -> Vec<PathBuf> {
        let Some(linked) = self.linked.upgrade() else {
            return Vec::new();
        };
        let sessions = linked.sessions.relock();
        let session = sessions.iter().find(|one| one.id == self.session);
        let folders = session.map(|session| session.works_in.iter().map(PathBuf::from));
        folders.map_or_else(Vec::new, Iterator::collect)
    }

    fn started_in(&self) -> Option<PathBuf> {
        let there = self.works_in().pop()?;
        self.linked.upgrade()?.drive.here(there.to_str()?)
    }

    fn checks(&self, then: Checked) {
        let Some(linked) = self.linked.upgrade().filter(|linked| linked.can(FOLDERS)) else {
            return;
        };
        linked.checking.relock().insert(self.session.clone(), then);
        linked.ask(&Ask::Checks {
            session: self.session.clone(),
        });
    }

    fn logged(&self) -> Option<Logged> {
        let linked = self.linked.upgrade()?;
        let sessions = linked.sessions.relock();
        let session = sessions.iter().find(|one| one.id == self.session)?;
        let (agent, conversation) = session.conversation()?;
        Some(Logged {
            agent,
            conversation: conversation.to_owned(),
            keeps_in: linked.copies.keeps_in().to_owned(),
        })
    }

    fn leave(&self) {
        let Some(linked) = self.linked.upgrade() else {
            return;
        };
        linked.shown.relock().remove(&self.session);
        linked.logs.relock().remove(&self.session);
        linked.ask(&Ask::Unfollow {
            session: self.session.clone(),
        });
    }
}

/// Cuts the waits for the next try short: rung when the networks here change, and when a computer
/// is forgotten or the app quits.
#[derive(Default)]
struct Bell {
    rung: Mutex<u64>,
    rings: Condvar,
}

impl Bell {
    fn ring(&self) {
        *self.rung.relock() += 1;
        self.rings.notify_all();
    }

    fn rung(&self) -> u64 {
        *self.rung.relock()
    }

    /// Waits `most`, or until it was rung more than `before` times.
    fn wait(&self, before: u64, most: Duration) {
        let rung = self.rung.relock();
        let waited = self
            .rings
            .wait_timeout_while(rung, most, |rung| *rung == before);
        drop(waited);
    }
}

/// A try to reach a computer: when it was made, and how often the bell had been rung.
struct Tried {
    at: Instant,
    rung: u64,
}

impl Tried {
    fn now(bell: &Bell) -> Self {
        Self {
            at: Instant::now(),
            rung: bell.rung(),
        }
    }

    /// Whether the networks changed since, and it was not answered in good time.
    fn is_in_vain(&self, bell: &Bell) -> bool {
        bell.rung() != self.rung && self.at.elapsed() >= ANSWERED_WITHIN
    }
}

/// Notices that this computer slept. A link does not outlast that by much, and can't be told from
/// one that is only quiet: its clock stood still meanwhile.
struct Awake {
    looked: SystemTime,
}

impl Awake {
    fn since(now: SystemTime) -> Self {
        Self { looked: now }
    }

    /// Whether it slept between the last look and `now`.
    fn slept(&mut self, now: SystemTime) -> bool {
        let before = std::mem::replace(&mut self.looked, now);
        let since = now.duration_since(before).unwrap_or_default();
        since >= SLEPT_LEAST
    }
}

struct Inner {
    path: PathBuf,
    secret: [u8; 32],
    /// This computer's name, as the other lists it.
    name: String,
    links: Mutex<Vec<Arc<Linked>>>,
    /// Held while they are saved: one that saves an older list must not end after a newer one.
    keeps: Mutex<()>,
    events: Arc<Events>,
    closed: AtomicBool,
    /// The rules forbid links (`rules_changed`): the ones that are open end.
    barred: AtomicBool,
    bell: Arc<Bell>,
    _networks: Networks,
    ssh: Ssh,
}

/// Whether `details` are of a file that only stands in for another computer's: it has that one's
/// size and date, and holds nothing yet.
pub fn stands_in(details: &std::fs::Metadata) -> bool {
    drive::is_stand_in(details)
}

/// Makes `path` stand in for a file of `size` bytes, for a test of what reads one.
#[cfg(test)]
pub fn make_stand_in(path: &Path, size: u64) {
    drive::stand_in(path, Stamp { size, changed: 1 }).expect("a stand-in is made");
}

/// How a file of another computer, by that one's name, stands while it is not here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Awaited {
    ComingFrom(String),
    /// That computer is out of reach: it comes once it is reached.
    Beyond(String),
    /// That computer could not read it.
    NotReadBy(String),
}

/// This computer's links to the computers it has paired with. Dropping it closes them.
pub struct Reach {
    inner: Arc<Inner>,
}

impl Drop for Reach {
    fn drop(&mut self) {
        self.inner.closed.store(true, Ordering::Relaxed);
        self.inner.bell.ring();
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
        let bell = Arc::<Bell>::default();
        let rings = Arc::clone(&bell);
        let inner = Arc::new(Inner {
            _networks: Networks::watch(move || rings.ring()),
            bell,
            path,
            secret,
            name,
            links: Mutex::new(Vec::new()),
            keeps: Mutex::new(()),
            events: Arc::new(events),
            closed: AtomicBool::new(false),
            barred: AtomicBool::new(false),
            ssh,
        });
        for computer in computers {
            inner.reach(Linked::new(&inner, computer, None));
        }
        Self { inner }
    }

    /// The rules of this computer changed (`crate::rules`): its links end, or are made again.
    pub fn rules_changed(&self) {
        let barred = !crate::rules::allow_links();
        self.inner.barred.store(barred, Ordering::Relaxed);
        self.inner.bell.ring();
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
        let code = Some(invite.code.clone());
        self.inner.reach(Linked::new(&self.inner, computer, code));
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
        self.inner.reach(Linked::new(&self.inner, computer, None));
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
        let linked = self.inner.linked(key);
        // First the link, so nothing it still brings is kept.
        self.inner.drop_link(key);
        if let Some(linked) = linked {
            linked.drive.forget();
            linked.copies.forget(drive::UNSENT);
        }
        self.inner.keep();
        (self.inner.events.changed)();
    }

    /// The public key this computer dials others with, as hex, by which they let it in. It is kept
    /// from now on.
    pub fn key(&self) -> String {
        if !self.inner.path.exists() {
            self.inner.keep();
        }
        key_hex(&Secret::from_bytes(&self.inner.secret).public())
    }

    /// The key that the computer which dials with `device` is dialled by.
    pub fn dialled_as(&self, device: &str) -> Option<String> {
        self.of_device(device).map(|computer| computer.key)
    }

    /// The key that the computer dialled by `key` dials with, when it is of the person's set.
    pub fn dials_with(&self, key: &str) -> Option<String> {
        let linked = self.inner.linked(key)?;
        let device = linked.computer.relock().device.clone();
        device
    }

    /// Where the computer that dials with `device` is reached.
    pub fn stands_at(&self, device: &str) -> Option<At> {
        self.of_device(device).map(|computer| At {
            key: computer.key,
            relay: computer.relay,
            direct: computer.direct,
        })
    }

    fn of_device(&self, device: &str) -> Option<Computer> {
        let links = self.inner.links.relock();
        let computers = links.iter().map(|linked| linked.computer.relock().clone());
        let mut computers = computers.filter(|one| one.device.as_deref() == Some(device));
        computers.next()
    }

    /// `member` of the person's set is a computer, reached `at`, as it says itself (`by_itself`)
    /// or another does: it is reached from now on. Whether that is news.
    pub fn learns(&self, member: &Member, at: &At, by_itself: bool) -> bool {
        let Some(linked) = self.inner.linked(&at.key) else {
            let computer = Computer::in_set(member, at);
            if computer.address().is_none() {
                return false;
            }
            self.inner.reach(Linked::new(&self.inner, computer, None));
            self.inner.keep();
            (self.inner.events.changed)();
            return true;
        };
        let news = linked.computer.relock().learns(member, at, by_itself);
        if news {
            self.inner.keep();
        }
        // It is up, so a try that waits its turn is made now.
        if by_itself && !linked.is_connected() {
            self.inner.bell.ring();
        }
        news
    }

    /// Tells every computer of the person's set who is in it, where that is news to it.
    pub fn say_set(&self) {
        let links = self.inner.links.relock().clone();
        let mut sharing = links.iter().filter(|linked| linked.shares_set()).peekable();
        if sharing.peek().is_none() {
            return;
        }
        if let Some(set) = self.inner.events.family.set() {
            sharing.for_each(|linked| linked.say_set(&set));
        }
    }

    pub fn computers(&self) -> Vec<Seen> {
        let links = self.inner.links.relock();
        links.iter().map(|linked| linked.seen()).collect()
    }

    /// Asks the computer with `key` to start a session, with `command` if it is given one, in the
    /// folder that is `here` or else at the top of its drive. Returns what the asking goes by:
    /// `Events::started` hears which session it was. `None` when that computer is not connected,
    /// or takes none.
    pub fn start(&self, key: &str, here: &Path, command: Option<&str>) -> Option<String> {
        let linked = self
            .inner
            .linked(key)
            .filter(|linked| linked.can(FOLDERS))?;
        let token = orders::token();
        let ask = Ask::Start {
            folder: linked.drive.there(here),
            command: command.map(str::to_owned),
            token: Some(token.clone()),
        };
        // Held while it is asked: the answer waits until it is known what was asked.
        let mut starting = linked.starting.relock();
        linked.ask(&ask);
        starting.push(Starting {
            token: token.clone(),
            ask,
        });
        Some(token)
    }

    /// What the computer with `key` says of `session`.
    pub fn session(&self, key: &str, session: &str) -> Option<FarSession> {
        let linked = self.inner.linked(key)?;
        let sessions = linked.sessions.relock();
        sessions.iter().find(|one| one.id == session).cloned()
    }

    /// The person has `session` of the computer with `key` before them.
    pub fn see(&self, key: &str, session: &str) {
        if let Some(linked) = self.inner.linked(key) {
            linked.see(session);
        }
    }

    /// The folder here that is the drive of the computer with `key`, and what it is called.
    pub fn drive(&self, key: &str) -> Option<(PathBuf, String)> {
        let linked = self.inner.linked(key)?;
        let folder = linked.drive.folder();
        let there = linked.drive.there(&folder);
        let named = there.as_deref().and_then(|there| there.rsplit('/').next());
        let name = named.filter(|name| !name.is_empty()).map(str::to_owned);
        let name = name.unwrap_or_else(|| linked.computer.relock().name.clone());
        Some((folder, name))
    }

    /// The link to the computer the file or folder `here` is kept of, if it is one's.
    fn kept_of(&self, here: &Path) -> Option<Arc<Linked>> {
        let links = self.inner.links.relock();
        links
            .iter()
            .find(|linked| here.starts_with(linked.drive.keeps_in()))
            .cloned()
    }

    /// The path on its own computer of what is `here`.
    pub fn there(&self, here: &Path) -> Option<String> {
        self.kept_of(here)?.drive.there(here)
    }

    /// Where the file at `there` on the computer with `key` is here. It may not be copied yet
    /// (`want`, `whole`).
    pub fn here(&self, key: &str, there: &str) -> Option<PathBuf> {
        self.inner.linked(key)?.drive.here(there)
    }

    /// The window of the computer with `key` has these folders and files in view, by their paths
    /// here.
    pub fn view(&self, key: &str, folders: Vec<PathBuf>, files: Vec<PathBuf>) {
        if let Some(linked) = self.inner.linked(key) {
            linked.drive.tell(Event::View(folders, files));
        }
    }

    /// How the drive of the computer with `key` looks, its files by their paths here. `None` before
    /// that computer said, and while it is asked for another look.
    pub fn look(&self, key: &str) -> Option<DriveLook> {
        let linked = self.inner.linked(key)?;
        let mut look = linked.look.relock();
        look.here(|there| linked.drive.find(there))
    }

    /// The drive of the computer with `key` was made to look so here: it is to look so there.
    pub fn set_look(&self, key: &str, to: &DriveLook) {
        let Some(linked) = self.inner.linked(key) else {
            return;
        };
        let there = |here: &Path| linked.drive.there(here);
        let mut look = linked.look.relock();
        if let Some(ask) = look.set(to, there, linked.can(FOLDERS)) {
            linked.ask(&ask);
        }
    }

    /// The tabs of the drive of the computer with `key`, its files by their paths here. `None`
    /// before that computer said, and while it is asked to change them. A file not known here yet is
    /// asked for, and a session that computer does not list yet is left out: `Events::changed` hears
    /// when there is more.
    pub fn tabs(&self, key: &str) -> Option<TabsTold> {
        let linked = self.inner.linked(key)?;
        let sessions: Vec<String> = {
            let sessions = linked.sessions.relock();
            sessions.iter().map(|one| one.id.clone()).collect()
        };
        let call = |session: &str| {
            let far = Elsewhere {
                computer: key.to_owned(),
                session: session.to_owned(),
            };
            sessions.iter().any(|one| one == session).then(|| far.id())
        };
        let mut tabs = linked.tabs.relock();
        tabs.here(|there| linked.drive.find(there), call)
    }

    /// The tabs of the drive of the computer with `key` were `was` there and here, and are `now`
    /// here: the same is done to them there.
    pub fn set_tabs(&self, key: &str, was: Vec<SharedTab>, now: Vec<SharedTab>) {
        let Some(linked) = self.inner.linked(key) else {
            return;
        };
        let mut tabs = linked.tabs.relock();
        if let Some(ask) = tabs.set(was, now, |here| linked.drive.there(here)) {
            linked.ask(&ask);
        }
    }

    /// Whether the file `here` of the computer with `key`, which the window has open
    /// (`Reach::view`), is there as well by now.
    pub fn is_there(&self, key: &str, here: &Path) -> bool {
        let linked = self.inner.linked(key);
        linked.is_some_and(|linked| linked.drive.is_there(here))
    }

    /// The person changed how the app looks: every computer there is a link to is told.
    pub fn look_changed(&self) {
        let links = self.inner.links.relock().clone();
        for linked in links {
            if linked.is_connected() && linked.can(FOLDERS) {
                self.inner.say_look(&linked);
            }
        }
    }

    /// What a new session of the computer with `key` can start with, as it last said.
    pub fn starts(&self, key: &str) -> Option<Starts> {
        self.inner.linked(key)?.starts.relock().clone()
    }

    /// The next conversation of `agent` on the computer with `key` starts with `option` set to
    /// `value`. It says so itself once it was asked, which is when it is next reached; until then
    /// it is taken to be.
    pub fn start_with(&self, key: &str, agent: &str, option: &str, value: &str) {
        let Some(linked) = self.inner.linked(key) else {
            return;
        };
        if let Some(starts) = linked.starts.relock().as_mut() {
            starts.pick(agent, option, value);
        }
        linked.picks.relock().push(Ask::StartsWith {
            agent: agent.to_owned(),
            option: option.to_owned(),
            value: value.to_owned(),
        });
        linked.say_picks();
    }

    /// Walks the drive of the computer with `key` there, for what is searched in it. `None` while
    /// that computer is out of reach or has yet to say where its drive is: what is here of it is
    /// searched then.
    pub fn search(&self, key: &str, hidden: bool) -> Option<Walk> {
        let linked = self
            .inner
            .linked(key)
            .filter(|linked| linked.can(FOLDERS) && linked.drive.is_placed())?;
        let asked = Arc::downgrade(&linked);
        let ask = move |words: Option<&str>| {
            let ask = match words.map(str::to_owned) {
                Some(words) => Ask::Search { words, hidden },
                None => Ask::SearchOver,
            };
            if let Some(linked) = asked.upgrade() {
                linked.ask(&ask);
            }
        };
        let (walk, finds) = Walk::there(Box::new(ask));
        *linked.finds.relock() = Some(finds);
        Some(walk)
    }

    /// Makes what a search found last at `here` known here, so it can be opened.
    pub fn place(&self, here: &Path) {
        let Some(linked) = self.kept_of(here).filter(|_| !here.exists()) else {
            return;
        };
        let relative = here.strip_prefix(linked.drive.folder()).ok();
        let matched = linked.matched.relock();
        let mut matched = matched.iter();
        let matched = matched.find(|one| Some(Path::new(&one.path)) == relative);
        if let Some((one, there)) = matched.zip(linked.drive.there(here)) {
            let stamp = (one.kind == Kind::File).then_some(one.stamp);
            linked.drive.place(there, stamp);
        }
    }

    /// Whether `here` is another computer's file or folder, here or not.
    pub fn is_elsewhere(&self, here: &Path) -> bool {
        self.kept_of(here).is_some()
    }

    /// Has what is at `from` copied to `to`, in one computer's drive, by that computer.
    pub fn copy(&self, from: &Path, to: &Path) -> std::io::Result<()> {
        let gone = || std::io::Error::other("its computer is not paired with");
        self.kept_of(from).ok_or_else(gone)?.drive.copy(from, to)
    }

    /// Has these files and folders, of one computer's drive, put in one archive by it.
    pub fn compress(&self, files: Vec<PathBuf>) {
        let linked = files.first().and_then(|file| self.kept_of(file));
        if let Some(linked) = linked {
            linked.drive.tell(Event::Compressed(files));
        }
    }

    /// Copies the file `here` from its own computer, if it is not yet. `Events::changed` hears
    /// when it is.
    pub fn want(&self, here: &Path) {
        if let Some(linked) = self.kept_of(here) {
            linked.drive.tell(Event::Wanted(here.to_owned(), None));
        }
    }

    /// How what is in the folder `here`, another computer's, stands while that one has not said what
    /// is in it: `Connecting` while it is asked. `None` once it has, and for a folder of this
    /// computer's own.
    pub fn unlisted(&self, here: &Path) -> Option<Standing> {
        let linked = self.kept_of(here)?;
        let standing = *linked.standing.relock();
        match standing {
            Standing::Connected if linked.drive.is_listed(here) => None,
            Standing::Connected => Some(Standing::Connecting),
            standing => Some(standing),
        }
    }

    /// Whether the file `here` is another computer's and is not copied yet. It is not asked for.
    pub fn stands_in(&self, here: &Path) -> bool {
        std::fs::metadata(here).is_ok_and(|details| drive::is_stand_in(&details))
            && self.kept_of(here).is_some()
    }

    /// How the file `here` stands, when it is another computer's and is not copied yet: it is
    /// asked for. `Events::changed` hears when it is here.
    pub fn awaited(&self, here: &Path) -> Option<Awaited> {
        let linked = self.kept_of(here)?;
        if !linked.drive.is_coming(here) {
            return None;
        }
        let computer = linked.computer.relock().name.clone();
        Some(match linked.is_connected() {
            _ if linked.drive.could_not_read(here) => Awaited::NotReadBy(computer),
            true => Awaited::ComingFrom(computer),
            false => Awaited::Beyond(computer),
        })
    }

    /// Waits until the file `here` is copied from its own computer, for `patience` at most.
    /// Whether it can be read. True for a file of this computer's own.
    pub fn whole(&self, here: &Path, patience: Duration) -> bool {
        // Found and let go before the wait: it may be long.
        let linked = self.kept_of(here);
        linked.is_none_or(|linked| linked.drive.whole(here, patience))
    }

    /// The page of the HTML file `here`, when it is of another computer's drive: what it asks of
    /// its databases goes there.
    pub fn page(&self, here: &Path) -> Option<FarPage> {
        FarPage::of(&self.kept_of(here)?, here)
    }

    /// What was at `from` here was moved to `to`, in one computer's drive: it is moved there too.
    pub fn moved(&self, from: &Path, to: &Path) {
        if let Some(linked) = self.kept_of(from) {
            linked
                .drive
                .tell(Event::Moved(from.to_owned(), to.to_owned()));
        }
    }

    /// Puts what is `here` in its own computer's trash. Returns where what was here of it waits:
    /// moved back from there (`moved`), it is put back there too.
    pub fn trash(&self, here: &Path) -> std::io::Result<Option<PathBuf>> {
        let gone = || std::io::Error::other("its computer is not paired with");
        self.kept_of(here).ok_or_else(gone)?.drive.trash(here)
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
        linked.follow_logs();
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
    /// The app's folder.
    fn support(&self) -> &Path {
        self.path.parent().unwrap_or(&self.path)
    }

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
            self.bell.ring();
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
        let _keeps = self.keeps.relock();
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
            .and_then(|bytes| write_keys(&self.path, &bytes));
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

    fn barred(&self) -> bool {
        self.barred.load(Ordering::Relaxed)
    }

    /// Whether a link that seems open is over all the same: the rules forbid it by now, or this
    /// computer slept.
    fn barred_or_slept(&self, awake: &mut Awake) -> bool {
        self.barred() || awake.slept(SystemTime::now())
    }

    /// Whether the rules forbid a link to `linked`'s computer now, which then stands out of reach
    /// and says so.
    fn forbidden(&self, linked: &Linked) -> bool {
        let Err(closed) = crate::rules::permit() else {
            return false;
        };
        let (title, _) = crate::rules::words(&closed, crate::ffi::interface_language());
        *linked.why.relock() = title.to_owned();
        self.stands(linked, Standing::OutOfReach);
        true
    }

    /// Reaches `linked`'s computer again and again until it is forgotten or refuses.
    fn serve(self: &Arc<Self>, linked: &Arc<Linked>) {
        let mut wait = RETRY_FIRST;
        // A copy of the host is made there once for each time the computer asks for one, so a
        // copy that does not help is not made over and over.
        let mut may_set_up = true;
        while !self.over(linked) {
            // Counted from before the try: the networks may change while it fails.
            let rung = self.bell.rung();
            if self.forbidden(linked) {
                // Rung once the rules change. Why it is out of reach is asked anew then.
                self.bell.wait(rung, RULES_KEPT);
                linked.why.relock().clear();
                continue;
            }
            self.stands(linked, Standing::Connecting);
            let (ended, welcomed, said) = self.connect(linked);
            linked.link_went();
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
            self.bell.wait(rung, wait);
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
        // Nothing is said of a try that was given up here, and the last reason still holds.
        if !welcomed && !wants_host && !said.is_empty() {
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

    fn stands(&self, linked: &Linked, standing: Standing) {
        let changed = std::mem::replace(&mut *linked.standing.relock(), standing) != standing;
        if changed {
            (self.events.changed)();
        }
    }

    /// Opens the link to `linked`'s `computer`: through SSH for a machine reached that way, else
    /// dialled by its key.
    fn dial(&self, linked: &Linked, computer: &Computer) -> Option<Client> {
        let permit = crate::rules::permit().ok()?;
        if let Some(target) = &computer.ssh {
            let command = self.ssh.command(&permit, target, &install::connect_line());
            return Client::through(permit, command).ok();
        }
        let secret = Secret::from_bytes(&self.secret);
        let tried = Tried::now(&self.bell);
        let in_vain = || self.over(linked) || self.barred() || tried.is_in_vain(&self.bell);
        let (relays, address) = (computer.relays(), computer.address()?);
        Client::connect_unless(permit, secret, relays, address, in_vain).ok()
    }

    /// Dials the computer and talks with it until the link ends. Also whether it welcomed this
    /// one, which makes the next try a prompt one, and what the program the link ran through
    /// said went wrong.
    fn connect(self: &Arc<Self>, linked: &Arc<Linked>) -> (Ended, bool, String) {
        let computer = linked.computer.relock().clone();
        if computer.ssh.is_none() && computer.address().is_none() {
            return (Ended::Over, false, String::new());
        }
        let Some(client) = self.dial(linked, &computer) else {
            return (Ended::Lost, false, String::new());
        };
        *linked.sending.relock() = Some(client.sending());
        if let Some(code) = linked.code.relock().clone() {
            linked.ask(&Ask::Pair {
                code,
                name: self.name.clone(),
            });
        }
        linked.ask(&Ask::Hello);
        self.talk(linked, &client)
    }

    /// Talks with `linked`'s computer over `client` until the link ends (`connect`).
    fn talk(self: &Arc<Self>, linked: &Arc<Linked>, client: &Client) -> (Ended, bool, String) {
        let mut welcomed = false;
        let mut awake = Awake::since(SystemTime::now());
        let tried = Tried::now(&self.bell);
        loop {
            let heard = client.hear(HEARD_EVERY);
            if self.barred_or_slept(&mut awake) {
                // Dialled again at once, not after a wait.
                self.bell.ring();
                return (Ended::Lost, welcomed, String::new());
            }
            match heard {
                Heard::Closed => return (Ended::Lost, welcomed, client.said()),
                Heard::Quiet if self.over(linked) => return (Ended::Over, welcomed, String::new()),
                Heard::Quiet if !welcomed && tried.is_in_vain(&self.bell) => {
                    return (Ended::Lost, welcomed, String::new());
                }
                // A log whose copy could not go on is followed anew.
                Heard::Quiet => linked.follow_logs(),
                Heard::Message(bytes) => {
                    if let Some(ended) = self.told(linked, &bytes) {
                        return (ended, welcomed, String::new());
                    }
                    welcomed = welcomed || Self::has_come_up(linked, client);
                }
            }
        }
    }

    /// Whether `linked`'s computer has let this one in, which gives each kind of message a lane
    /// of its own if it knows those.
    fn has_come_up(linked: &Linked, client: &Client) -> bool {
        let connected = linked.is_connected();
        if connected && linked.can(LANES) {
            let mut lanes = vec![Lane::Logs, Lane::Files];
            lanes.extend(linked.can(OUTPUT).then_some(Lane::Output));
            client.open_lanes(&lanes);
        }
        connected
    }

    /// Acts on one message from `linked`'s computer. Says so when it ends the link for good.
    fn told(self: &Arc<Self>, linked: &Arc<Linked>, bytes: &[u8]) -> Option<Ended> {
        match serde_json::from_slice(bytes).unwrap_or(Told::Other) {
            Told::Welcome { host, can, home } => {
                *linked.can.relock() = can;
                *linked.home.relock() = home.map(PathBuf::from);
                self.welcomed(linked, host);
            }
            Told::Refused { why, when } => return Some(self.refused(linked, &why, when)),
            Told::Set(said) => self.heard_set(linked, &said),
            Told::Sessions { sessions } => self.listed(linked, sessions),
            Told::Started {
                session,
                token: Some(token),
            } => self.started(linked, &token, &session),
            Told::Gone { session } => {
                if let Some(terminal) = linked.terminal(&session) {
                    terminal.far_ended();
                }
            }
            Told::Output { session, data } => Self::output(linked, &session, &data),
            Told::Log {
                session,
                conversation,
                from,
                data,
            } => linked.logged(session, &conversation, from, &data),
            Told::NoLog { session } => drop(linked.logs.relock().remove(&session)),
            Told::Checks { session, checks } => {
                // Let go before it is told: it may ask again.
                let checked = linked.checking.relock().remove(&session);
                if let Some(checked) = checked {
                    checked(checks.any());
                }
            }
            Told::DriveLook { look } => {
                let lost = linked.look.relock().told(look);
                if let Some(ask) = lost {
                    linked.ask(&ask);
                }
                (self.events.changed)();
            }
            Told::Tabs { tabs } => {
                linked.tabs.relock().told(tabs);
                (self.events.changed)();
            }
            Told::Alike(said) => self.alike(linked, said),
            Told::Starts { starts } => {
                *linked.starts.relock() = Some(starts);
                (self.events.changed)();
            }
            // It is among the tabs, which that computer said before it.
            Told::Opened { .. } if linked.tabs.relock().are_told() => {}
            Told::Opened { path, stamp } => self.opened(linked, path, stamp),
            Told::Matches { matches } => {
                linked.matches(matches);
                (self.events.changed)();
            }
            Told::Receipt { token, ok, value } => self.receipt(linked, token, ok, value),
            Told::Listing {
                folder,
                at,
                data,
                more,
            } => {
                if let Some(data) = linked.whole_listing(&folder, data, more) {
                    linked.drive.tell(Event::Listing { folder, at, data });
                    self.open_early(linked);
                }
            }
            other => self.told_of_page(linked, other),
        }
        None
    }

    /// Hands what the computer said of a page of its drive that is shown here to that page.
    fn told_of_page(&self, linked: &Linked, told: Told) {
        match told {
            Told::Live { file, live } => {
                linked.say_of_pages(|pages| ((), pages.runs_as(&file, live)));
            }
            Told::NoLive { file } => linked.pages.relock().does_not_run(&file),
            Told::Fetched {
                live,
                request,
                status,
                from,
                size,
                data,
            } => {
                let piece = Piece {
                    live: &live,
                    request,
                    status,
                    from,
                    size,
                    data: &data,
                };
                // Let go before it is told, as below.
                if linked.say_of_pages(|pages| pages.came(&piece)) {
                    (self.events.changed)();
                }
            }
            Told::LiveChanged { live } => {
                // Let go before it is told: the window looks at the page then.
                let shown = linked.pages.relock().changed(&live);
                if shown {
                    (self.events.changed)();
                }
            }
            other => Self::told_of_drive(linked, other),
        }
    }

    /// `linked`'s computer did what goes by `token`, or did not (`ok`). `value` is where a file is
    /// there now, or why a change was not made.
    fn receipt(&self, linked: &Arc<Linked>, token: String, ok: bool, value: Option<String>) {
        // Only a start that failed is answered so.
        if linked.took_start(&token) {
            let computer = linked.computer.relock().name.clone();
            return (self.events.failed)(Failed::Start { computer, token });
        }
        let is_look = linked.look.relock().answered(&token);
        if is_look || linked.tabs.relock().answered(&token) {
            (self.events.changed)();
        }
        linked.answered(&token, ok, value.clone().filter(|_| ok));
        linked.drive.tell(Event::Answered { token, made: ok });
        if let Some(why) = value.filter(|why| !ok && !why.is_empty()) {
            (self.events.failed)(Failed::Change { why });
        }
    }

    /// These are the sessions of `linked`'s computer now.
    fn listed(&self, linked: &Arc<Linked>, sessions: Vec<FarSession>) {
        let ended = linked.lists(sessions);
        linked.follow_logs();
        if !ended.is_empty() {
            let key = linked.computer.relock().key.clone();
            (self.events.ended)(&key, &ended);
        }
        (self.events.changed)();
    }

    /// What is at `path` on `linked`'s computer is to be shown, as an agent there asked: once it
    /// is known where that computer's drive is.
    fn opened(&self, linked: &Linked, path: String, stamp: Stamp) {
        linked.drive.place(path.clone(), Some(stamp));
        if !linked.drive.is_placed() {
            let mut early = linked.opened_early.relock();
            early.push((path, stamp));
            let over = early.len().saturating_sub(OPENED_EARLY_MOST);
            early.drain(..over);
            return;
        }
        if let Some(here) = linked.drive.here(&path) {
            let key = linked.computer.relock().key.clone();
            (self.events.opened)(&key, &here);
        }
    }

    /// Opens what waited until it was known where the drive of `linked`'s computer is.
    fn open_early(&self, linked: &Linked) {
        let early = std::mem::take(&mut *linked.opened_early.relock());
        for (path, stamp) in early {
            self.opened(linked, path, stamp);
        }
    }

    /// `linked`'s computer said how Northroom looks there, or part of its theme.
    fn alike(&self, linked: &Linked, said: Alike) {
        let wearer = &*self.events.look;
        // Let go before the look is put on, which tells every link of it.
        let heard = linked.alike.relock().hears(said, wearer);
        if let Some(say) = heard.say {
            linked.ask(&Ask::Alike(say));
        }
        if let Some((changed, appearance)) = heard.follow {
            wearer.follow(changed, appearance);
        }
    }

    /// Tells `linked`'s computer how the app looks here, once that was changed later than it knows.
    fn say_look(&self, linked: &Linked) {
        let look = linked.alike.relock().says(&*self.events.look);
        if let Some(look) = look {
            linked.ask(&Ask::Alike(look));
        }
    }

    /// The computer started `session` for what was asked by `token`, or says so again.
    fn started(&self, linked: &Linked, token: &str, session: &str) {
        if linked.took_start(token) && is_name(session) {
            let key = linked.computer.relock().key.clone();
            (self.events.started)(&key, token, session);
        }
    }

    /// Hands what the computer said of its drive to what keeps it here.
    fn told_of_drive(linked: &Linked, told: Told) {
        let event = match told {
            Told::NoListing { folder } => Event::NoListing { folder },
            Told::Listed { arranged } => Event::Listed { arranged },
            Told::Found {
                path,
                folder,
                stamp,
            } => Event::Found(path, (!folder).then_some(stamp)),
            Told::NotFound { path } => Event::NotFound(path),
            Told::Bytes {
                file,
                picture: None,
                from,
                size,
                changed: Some(changed),
                data,
            } => Event::Bytes {
                file,
                from,
                now: Stamp { size, changed },
                data,
            },
            Told::NoFile {
                file,
                picture: None,
            } => Event::NoFile { file },
            Told::Written {
                file,
                size,
                changed,
            } => Event::Written {
                file,
                now: Stamp { size, changed },
            },
            Told::Kept {
                file,
                size,
                changed,
            } => Event::Kept {
                file,
                now: Stamp { size, changed },
            },
            _ => return,
        };
        linked.drive.tell(event);
    }

    /// Gives what `session` wrote there, `data`, to the terminal here that shows it.
    fn output(linked: &Linked, session: &str, data: &str) {
        let heard = crate::remote::bytes::read(data).zip(linked.terminal(session));
        if let Some((bytes, terminal)) = heard {
            terminal.heard_far(&bytes);
        }
    }

    /// The computer that let this one in says it is `host`. It is kept under that name, and one that
    /// was paired just now joins the person's set, which it is told.
    fn knows(&self, linked: &Linked, host: &str) {
        let paired_now = linked.code.relock().take().is_some();
        // A machine reached through SSH keeps the name the person reaches it by.
        let renamed = {
            let mut computer = linked.computer.relock();
            computer.ssh.is_none() && std::mem::replace(&mut computer.name, host.to_owned()) != host
        };
        if paired_now {
            linked.joins.store(true, Ordering::Relaxed);
        }
        if paired_now || renamed {
            self.keep();
        }
        if paired_now {
            self.events.family.joined(host);
        }
        let shared = linked.shares_set().then(|| self.events.family.set());
        if let Some(set) = shared.flatten() {
            linked.say_set(&set);
        }
    }

    /// The computer let this one in: it is kept from now on, under the name it gives itself,
    /// and every terminal here that shows one of its sessions follows that session again.
    fn welcomed(&self, linked: &Arc<Linked>, host: String) {
        linked.why.relock().clear();
        self.knows(linked, &host);
        if linked.is_connected() {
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
        linked.say_orders();
        linked.say_picks();
        if linked.can(FOLDERS) {
            linked.drive.tell(Event::Came);
            *linked.alike.relock() = Exchange::default();
            self.say_look(linked);
            for starting in linked.starting.relock().iter() {
                linked.ask(&starting.ask);
            }
        }
        if linked.can(LIVE) {
            linked.say_of_pages(|pages| ((), pages.link_came()));
        }
        self.stands(linked, Standing::Connected);
    }

    /// The computer turned this one away for the reason `why`: the code was wrong or stale, or the
    /// person there forgot this computer, at `when`. It is no longer kept, unless it is of the
    /// person's set and has only not heard of this one yet, or not that it was paired again: it is
    /// asked again.
    fn refused(&self, linked: &Linked, why: &str, when: Option<u64>) -> Ended {
        let Computer {
            key, name, device, ..
        } = linked.computer.relock().clone();
        let has_not_heard =
            why == "not-paired" || (why == "taken-out" && self.is_paired_since(when));
        if device.is_some() && has_not_heard {
            return Ended::Lost;
        }
        if let Some(device) = device.filter(|_| why == "taken-out") {
            // While it is still known which computer that is: it is forgotten as one the person
            // forgets here is, with its drive, and the window first leaves that.
            self.events.family.taken_out(&device);
            return Ended::Over;
        }
        let by_code = linked.code.relock().is_some();
        self.drop_link(&key);
        self.keep();
        if by_code {
            self.events.family.not_joined(&name);
        }
        (self.events.changed)();
        Ended::Over
    }

    /// Whether this computer was itself paired after `when`.
    fn is_paired_since(&self, when: Option<u64>) -> bool {
        let set = self.events.family.set();
        let own = set.as_ref().and_then(Set::teller);
        own.zip(when).is_some_and(|(own, when)| own.joined > when)
    }

    /// `linked`'s computer `said` who the person's devices are.
    fn heard_set(&self, linked: &Linked, said: &Set) {
        if !linked.may_say(said) {
            return;
        }
        self.events.family.heard(said);
        if let Some(set) = self.events.family.set() {
            linked.say_set(&set);
        }
    }
}

#[cfg(test)]
mod tests;
