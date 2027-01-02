//! What this computer answers a device: who may stay, and what each message does to the
//! sessions. It works on a `Desk` (the running terminals) and returns what to send, so the rules
//! are checked without a network or a terminal.

use crate::columns::{DriveLook, SharedTab};
use crate::commands::files::{DotNames, Walk};
use crate::deck::Origin;
use crate::remote::alike::{Alike, Exchange, Wearer};
use crate::remote::blocks::{PageFiles, Sent, Unread};
use crate::remote::change::{run_named, CellAt, Change, Field, Why};
use crate::remote::charts::Drawn as ChartDrawn;
use crate::remote::colours::{self, Budget, Colours, Grounds};
use crate::remote::devices::{key_hex, parse_key_hex, Devices, Key, Notify};
use crate::remote::diagrams::{self, Paper};
use crate::remote::done::Done;
use crate::remote::folders::{Found, ViewSink};
use crate::remote::live::{Fetch, Live};
use crate::remote::logs::{packed, LogSink};
use crate::remote::notice::{Notice, Taker, Told};
use crate::remote::pages::{normalize_width, Drawn, Pages};
use crate::remote::pairing::Offer;
use crate::remote::protocol::{
    parse_ask, parse_key, Arrange, Ask, Given, Listing, Match, Piece, Pressed, Refusal, SentPart,
    Session, Stamp, Tell, Wrote,
};
use crate::remote::reach::Reach;
use crate::remote::run::path_from_root;
use crate::remote::screen::Screen;
use crate::remote::set::{At, Member, Set};
use crate::remote::tables::{self, Head, Row, ROWS_MOST};
use crate::sessions::conversation::gap::Checks;
use crate::sessions::history::{Part, Voice, Which};
use crate::sessions::starts::Starts;
use crate::sessions::{self, Running};
use crate::terminal::cells::GridSize;
use crate::terminal::Extent;
use northroom_bridge::order::Order;
use northroom_link::Waiting;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf, MAIN_SEPARATOR};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The smallest and largest grid a device may fit a terminal to.
const GRID_LEAST: GridSize = GridSize {
    columns: 20,
    lines: 5,
};
const GRID_MOST: GridSize = GridSize {
    columns: 300,
    lines: 200,
};
/// The most bytes one `read` message is answered with: as base64 it stays well inside the
/// link's longest message.
const READ_MOST_BYTES: usize = 1024 * 1024;
/// The most lines one `scroll` message moves, either way.
const SCROLL_MOST_LINES: i32 = 500;

/// The running terminals, as a device may see and use them.
pub trait Desk {
    /// Every open terminal's session, a shell waiting at its prompt included.
    fn sessions(&self) -> Vec<Running>;
    /// This computer's links to others. `None` where devices are no set (`remote::set`).
    fn reach(&self) -> Option<Arc<Reach>> {
        None
    }
    /// The device called `name` was paired with this computer, by the code it shows.
    fn paired(&self, _name: &str) {}
    /// The person's devices changed here: the computers this one reaches are to hear of it. The
    /// service is held meanwhile, so whoever asks it for the set does so from another thread.
    fn set_changed(&self) {}
    /// The person took the computer dialled by `key` out on another of their devices: it is
    /// reached no more. The service is held meanwhile, as above.
    fn let_go_of(&self, _key: &str) {}
    /// The device `link` has `folders` in view, and no others, from now on: what each holds goes
    /// to `sink`, now and as it changes (`remote::folders`). False when no drive is open.
    fn show_folders(&self, _link: u64, _folders: Vec<String>, _sink: ViewSink) -> bool {
        false
    }
    /// The device `link` asked for an `arrange`, or for a whole file to be written, and it was
    /// done or refused.
    fn arranged(&self, _link: u64) {}
    fn leave_folders(&self, _link: u64) {}
    /// The drive's folder; `None` when none is open.
    fn drive(&self) -> Option<PathBuf> {
        None
    }
    /// Makes `change` to the drive; why not, in words, when it was not made.
    fn arrange(&self, _change: &Arrange) -> Result<(), String> {
        Err(String::new())
    }
    /// The drive's folder, and a walk of it for what is searched; `None` when none is open.
    fn walk(&self, _dot_names: DotNames) -> Option<(PathBuf, Walk)> {
        None
    }
    /// How the drive looks; `None` when none is open.
    fn drive_look(&self) -> Option<DriveLook> {
        None
    }
    /// How this computer's Northroom looks, when it is one a person uses.
    fn wearer(&self) -> Option<&dyn Wearer> {
        None
    }
    /// Makes the drive look so. False when none is open.
    fn set_drive_look(&self, _look: DriveLook) -> bool {
        false
    }
    /// The drive's tabs; `None` when none is open.
    fn tabs(&self) -> Option<Vec<SharedTab>> {
        None
    }
    /// Does to the drive's tabs what made the row `was` the row `now`. False when none is open.
    fn take_tabs(&self, _was: Vec<SharedTab>, _now: Vec<SharedTab>) -> bool {
        false
    }
    /// What a new session can start with; `None` when none can be started.
    fn starts(&self) -> Option<Arc<Starts>> {
        None
    }
    /// The next conversation of `agent` starts with `option` set to `value`.
    fn start_with(&self, _agent: &str, _option: &str, _value: &str) {}
    /// The files programs and agents opened since there had been `count`, and how many there are.
    fn opened_since(&self, _count: usize) -> (Vec<PathBuf>, usize) {
        (Vec::new(), 0)
    }
    fn resolve(&self, _session: Option<&str>, _path: &str) -> Option<String> {
        None
    }
    fn compose(&self, _program: &str, _folder: Option<&str>) -> Option<String> {
        None
    }
    fn import(&self, _name: &str, _bytes: &[u8]) -> Option<String> {
        None
    }
    fn message(&self, _session: &str, _bridge: &str, _text: String, _files: &[String]) -> bool {
        false
    }
    /// Keeps a file a device sent beside the conversations, and says its path.
    fn bring(&self, _name: &str, _bytes: &[u8]) -> Option<String> {
        None
    }
    /// Orders the bridge that runs `session` by `line`, when it is still `conversation`. False
    /// when it is not, or the line is no order.
    fn order(&self, _session: &str, _conversation: &str, _line: &str) -> bool {
        false
    }
    /// Hands `sink` the log of `conversation` from byte `from`, then what is added to it, until
    /// `follower` leaves it. False when `session` is not that conversation.
    fn log(&self, _of: (&str, &str), _from: u64, _follower: u64, _sink: LogSink) -> bool {
        false
    }
    /// `follower` has `session`'s log up to byte `upto`.
    fn log_taken(&self, _session: &str, _follower: u64, _upto: u64) {}
    fn leave_log(&self, _session: &str, _follower: u64) {}

    fn describe(&self, _session: &mut Session) {}
    /// The skin's look for a device's light and dark looks (`Tell::Look`); `None` sends none.
    fn look(&self) -> Option<Arc<super::protocol::Looks>> {
        None
    }
    /// Up to `length` bytes from byte `from` of what the look calls `name` (`remote::dress`).
    fn art(&self, _name: &str, _from: u64, _length: usize) -> Option<Piece> {
        None
    }
    fn decide(&self, _session: &str, _token: &str, _allow: bool) -> bool {
        false
    }
    /// Answers what `session`'s agent asks with `given`, when it asks what the offer named
    /// `token` showed (`review::Asked`). False when it was not taken.
    fn answer(&self, _session: &str, _token: &str, _given: &Given) -> bool {
        false
    }

    /// Makes a terminal in `folder`, or at the top of the drive, and starts its session,
    /// returning its id; `None` when it can't be made.
    fn start(&self, folder: Option<&str>, command: Option<&str>) -> Option<String>;
    /// A device shows `session` to its person.
    fn seen(&self, _session: &str) {}
    /// What `session`'s terminal shows; `None` when it is not running.
    fn screen(&self, session: &str) -> Option<Screen>;
    /// Holds `session`'s terminal at `grid` while a device watches it, or with `None` gives it
    /// back the size of its view here.
    fn fit(&self, session: &str, grid: Option<GridSize>);
    fn paste(&self, session: &str, text: &str);
    /// Types `text` into `session` as keys, not as a paste.
    fn keys(&self, session: &str, text: &str);
    /// What is in `folder`, or at the top of the drive for `None`; `None` when it is not there.
    fn folder(&self, folder: Option<&str>) -> Option<Listing>;
    /// Up to `length` bytes from byte `from` of `file`, or of the picture numbered `picture` on
    /// its pages; `None` when it can't be read.
    fn read(&self, file: &str, picture: Option<usize>, from: u64, length: usize) -> Option<Piece>;
    /// Whether what is at `path` is a folder, and its stamp; `None` when there is nothing.
    fn find(&self, _path: &str) -> Option<(bool, Stamp)> {
        None
    }
    /// How the work in the folder `session` started in is checked.
    fn checks(&self, _session: &str) -> Option<Checks> {
        None
    }
    /// The person's own folder.
    fn home(&self) -> Option<String> {
        None
    }
    /// The sheets `file` is shown as; `None` when it is not shown as a table or can't be read.
    fn table(&self, file: &str) -> Option<Vec<Head>>;
    /// Up to `count` rows of sheet `sheet` of `file` from row `from`; `None` as for `table`.
    fn rows(&self, file: &str, sheet: usize, from: usize, count: usize) -> Option<Vec<Row>>;
    /// `file`'s pages; `None` when it is not shown as pages or can't be read as them.
    fn pages(&self, file: &str) -> Option<Pages>;
    /// What page `page` of `file` draws laid out `width` points wide; `None` as for `pages`.
    fn marks(&self, file: &str, page: usize, width: f64) -> Option<Vec<Drawn>>;
    fn press(&self, session: &str, pressed: Pressed);
    /// Hands `sink` what brings a fresh terminal to `session`'s state now, to this `extent`, then
    /// each piece of its output as it is written, until `follower` unfollows. False when it is
    /// not running.
    fn follow(&self, session: &str, follower: u64, extent: Extent, sink: Sink) -> bool;
    /// Whether a full-screen program is on `session`'s screen: its state is that screen alone.
    fn is_full_screen(&self, session: &str) -> bool;
    fn unfollow(&self, session: &str, follower: u64);
    /// Sends `session` bytes as if typed at its terminal.
    fn input(&self, session: &str, bytes: &[u8]);
    /// Moves `session`'s terminal by `lines` as the wheel does, towards older output when
    /// positive.
    fn scroll(&self, session: &str, lines: i32);
    /// Ends `session`, as the person does at this computer.
    fn end(&self, session: &str);
    /// Takes a piece of `file` that starts at byte `from`. After the last one (`ends`) the
    /// file is all the pieces, unless it is no longer as `ends` says it was. `None` when the
    /// piece can't be taken, which leaves the file as it was.
    fn write(
        &self,
        link: u64,
        file: &str,
        from: u64,
        bytes: &[u8],
        ends: Option<Ends>,
    ) -> Option<Wrote>;
    /// `link` ended: what it wrote and did not end goes.
    fn leave_writes(&self, _link: u64) {}
    /// The fields of a PDF's form on page `page` of `file`, placed for the page laid out
    /// `width` points wide; empty for a page with none.
    fn fields(&self, _file: &str, _page: usize, _width: f64) -> Vec<Field> {
        Vec::new()
    }
    /// What the cell `at` of the table `file` is typed over, or why it takes no change.
    fn cell(&self, _file: &str, _at: CellAt) -> Result<String, Why> {
        Err(Why::Value)
    }
    /// What the run `run` of `file` says as it is typed over; `None` when it takes no change.
    fn run(&self, _file: &str, _run: &Origin) -> Option<String> {
        None
    }
    /// The text `file` holds though it is not text, and whether it is labelled lines.
    fn held(&self, _file: &str) -> Option<(String, bool)> {
        None
    }
    /// Makes `change` to `file` and writes it, or says why the file did not take it.
    fn change(&self, _file: &str, _change: &Change) -> Result<(), Why> {
        Err(Why::Value)
    }
    /// The parts `window` asks for of what was said in `session`; `None` when it has no
    /// history that can be read.
    fn history(&self, _session: &str, _window: Which) -> Option<Said> {
        None
    }
    /// Where the HTML file `file` of the drive is, to run as a live page; `None` when it is no
    /// HTML file of the drive.
    fn live(&self, _file: &str) -> Option<PathBuf> {
        None
    }
    /// Where the page (Markdown) `file` of the drive is, when a device may type in it.
    fn page_path(&self, _file: &str) -> Option<PathBuf> {
        None
    }
    /// Writes `text` as the whole of the page `file`. False when it could not.
    fn write_page(&self, _file: &str, _text: &str) -> bool {
        false
    }
    /// How `file` is now, when it is text with a view of its own that a device may show as its
    /// source (`remote::change::shows_source`); `None` for any other file.
    fn source(&self, _file: &str) -> Option<Stamp> {
        None
    }
    /// The source file `file` in its colours on `grounds`, and how many UTF-16 units it was
    /// when read (`remote::colours::of_path`); `None` for a file the computer colours no text
    /// of.
    fn colours(&self, _file: &str, _grounds: &Grounds) -> Option<(u64, Colours)> {
        None
    }
    /// What `chart` of a sheet of `file` draws, laid out `size` points, its data on `grounds`
    /// (`remote::charts::marks`); `None` when there is no such chart.
    fn chart(&self, _file: &str, _chart: ChartAt, _grounds: &Grounds) -> Option<Vec<ChartDrawn>> {
        None
    }
    /// Where the still of `file` stands, when it is a 3D model; `None` for any other file.
    fn model(&self, _file: &str) -> Option<ModelStill> {
        None
    }
    /// Up to `length` bytes from byte `from` of the 3D model `file` made ready for a device to
    /// draw (`model::sent`); `None` when it is no model or cannot be drawn.
    fn scene(&self, _file: &str, _from: u64, _length: usize) -> Option<Piece> {
        None
    }
}

/// Where a 3D model's still stands, for a device (`model_still::Still`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ModelStill {
    /// Drawn: its PNG.
    Png(Vec<u8>),
    /// Being drawn: ask again.
    Drawing,
    /// It cannot be drawn.
    Undrawn,
}

/// A chart of a table a device asks for: its sheet, its place among the sheet's charts, and the
/// size it is laid out at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChartAt {
    pub sheet: usize,
    pub chart: usize,
    pub size: (f64, f64),
}

/// The pages of a desk, as a device types in them (`remote::blocks`).
struct DeskPages<'a>(&'a dyn Desk);

impl PageFiles for DeskPages<'_> {
    fn page_path(&self, file: &str) -> Option<PathBuf> {
        self.0.page_path(file)
    }

    fn write_page(&self, file: &str, text: &str) -> bool {
        self.0.write_page(file, text)
    }
}

/// What a device is told of the page `file` it asked for, after batch `batch` when it sent one.
fn blocks_told(file: String, read: Result<Sent, Unread>, batch: Option<u64>) -> Tell {
    match read {
        Ok(sent) => Tell::Blocks {
            file,
            revision: sent.revision,
            title: sent.title,
            titled: sent.titled,
            blocks: sent.blocks,
            batch,
            landing: sent.landing,
            undo: sent.undo,
            redo: sent.redo,
        },
        Err(Unread::NoPage) => Tell::NoBlocks { file },
        Err(error) => {
            eprintln!("a device's page {file} was not opened: {error}");
            Tell::NoBlocks { file }
        }
    }
}

/// Parts of what was said in a session (`sessions::history`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// The conversation they are of, as its agent names it.
    pub conversation: String,
    /// The number of the first part.
    pub from: usize,
    /// How many parts the history holds now.
    pub total: usize,
    pub parts: Vec<Part>,
    /// The first part of the history that may have more words yet.
    pub grows_from: usize,
    /// The voice its agent has now.
    pub voice: Voice,
}

/// How many of the parts before the last one a device has are told again as it comes back: of those,
/// one may have been growing still as the link broke (`Said::grows_from`).
const TOLD_AGAIN: usize = 8;

/// The conversation a device has on screen (`Ask::Hear`), and how far it was told of it.
struct Hearing {
    session: String,
    from: Option<usize>,
    count: usize,
    grounds: Option<Grounds>,
    /// Where what it was told last ends; inside, `None` when there was nothing to read.
    told: Option<Option<Reached>>,
}

/// How far a device was told of a conversation: its name, and the parts told that may grow, from
/// the number of the first of them on.
#[derive(PartialEq)]
struct Reached {
    conversation: String,
    from: usize,
    grow: Vec<Part>,
    voice: Voice,
}

impl Hearing {
    /// What the device was not told yet, once there is any.
    fn news(&mut self, desk: &dyn Desk) -> Option<Tell> {
        let window = |from, count| Which {
            before: None,
            from,
            count,
        };
        let told = self.told.as_ref().and_then(Option::as_ref);
        let again = self.from.map(|last| last.saturating_sub(TOLD_AGAIN));
        let from = told.map_or(again, |told| Some(told.from));
        // The first of them are parts it was told of, which alone may hold no news.
        let known = told.map_or(again.map_or(0, |_| TOLD_AGAIN), |told| told.grow.len());
        let count = self.count.max(known + 1);
        let mut said = desk.history(&self.session, window(from, count));
        // Another conversation, or one cut short, is told from its own end.
        let goes_on = said.as_ref().is_none_or(|said| {
            from.is_none_or(|from| from == said.from)
                && match told {
                    Some(told) => told.conversation == said.conversation,
                    None => self.from.is_none_or(|last| last < said.total),
                }
        });
        if !goes_on {
            said = desk.history(&self.session, window(None, self.count));
        }
        // What is still being said is told from where it begins, whatever follows it.
        let grows = said.as_ref().filter(|said| said.grows_from < said.from);
        if let Some(from) = grows.map(|said| said.grows_from) {
            said = desk.history(&self.session, window(Some(from), count));
        }
        let reached = said.as_ref().map(|said| {
            let last = said.parts.len().saturating_sub(1);
            let grow = said.grows_from.saturating_sub(said.from).min(last);
            Reached {
                conversation: said.conversation.clone(),
                from: said.from + grow,
                grow: said.parts[grow..].to_vec(),
                voice: said.voice.clone(),
            }
        });
        if self.told.as_ref() == Some(&reached) {
            return None;
        }
        // What connects a call is said once, not with every word that comes after it.
        // Told first, it is said even when there is none: what the device knew is from before.
        let knew = self.told.replace(reached).flatten().map(|told| told.voice);
        let grounds = self.grounds.as_ref();
        Some(said_told(
            self.session.clone(),
            said,
            grounds,
            knew.as_ref(),
        ))
    }
}

/// The last piece of a write: what the file was when the device last saw it, if it says, and
/// whether the file is one that is not to be there yet.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ends {
    pub was: Option<Stamp>,
    pub new: bool,
}

/// Something to send or do on a link.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Tell(u64, Tell),
    /// A live page's request: its answer is sent once it is answered, apart from the link's
    /// thread and its lock (`live::Fetch`).
    Fetch(u64, Fetch),
    Close(u64),
}

/// Takes a followed session's output, a piece at a time.
pub type Sink = Box<dyn Fn(&[u8]) + Send>;

/// Sends a device something outside the answer to what it asked: a followed session's output,
/// which comes when the session writes it.
pub type Carry = Arc<dyn Fn(u64, Tell) + Send + Sync>;

/// What a device is told that has not gone yet.
pub type Waits = Arc<dyn Fn(u64) -> Waiting + Send + Sync>;

/// Takes back the followed sessions' output that has not gone to a device yet.
pub type Skip = Arc<dyn Fn(u64) + Send + Sync>;

/// A program that writes faster than the link carries is shown as it is now, not as it was a
/// while ago. What waits of its output is taken back once it is late and more than the second of
/// these was written; where it can't be, on a link with no lane for it, output is held back once
/// the first waits beyond the state the device was given. Then, with less than the second left to
/// go, the device is given the screen as it is.
const BACKLOG_MOST_BYTES: usize = 1024 * 1024;
const BACKLOG_LEFT_BYTES: usize = 64 * 1024;

/// A session is given as its screen first, which is soon there on any link. Its scrollback is a
/// hundred times as much, and what is typed shows only after it: it follows once the link has kept
/// up, with nothing typed, for this long. That doubles each time one has to be taken back, up to
/// this many times: a program that never rests would have it sent, and stand still behind it, every
/// second.
const KEPT_UP_FOR: Duration = Duration::from_secs(1);
const MOST_DOUBLED: u32 = 3;

/// The most bytes of a session's output one `output` message carries: what has begun to go can't
/// be taken back.
const OUTPUT_MOST_BYTES: usize = 8 * 1024;

/// How a followed session's output goes to one device, since the state it was given last.
#[derive(Default)]
struct Flow {
    /// It is held back until the session is given as it is.
    behind: AtomicBool,
    /// Some of it may wait to go.
    waits: AtomicBool,
    /// How many bytes the session wrote since none waited.
    written: AtomicUsize,
}

/// The largest file a device may send into the drive, and with what is said.
const UPLOAD_MOST_BYTES: usize = 20 * 1024 * 1024;
pub(super) const BESIDE_MOST_BYTES: usize = 64 * 1024 * 1024;

/// How much of a folder's listing one message carries, well inside the link's longest: a longer
/// one ends the link, and the next would ask for the same listing.
const LISTING_PART_BYTES: usize = 1024 * 1024;

/// `path` as a device is told it: with `/` between its names whatever this computer writes there,
/// since a device builds on it. `run::path_from_root` reads it back.
pub(super) fn told_path(path: &Path) -> Option<String> {
    Some(path.to_str()?.replace(MAIN_SEPARATOR, "/"))
}

/// `look` as a device names its widgets' files, by the paths those have here. `None` when one is no
/// path: nothing is changed then, since a widget left out would be one taken off.
fn look_from_root(mut look: DriveLook) -> Option<DriveLook> {
    for widget in &mut look.widgets.pages {
        widget.path = path_from_root(widget.path.to_str()?)?;
    }
    Some(look)
}

/// A file in transit belongs to a single paired link. It enters the drive
/// as one new, numbered file only after the last contiguous chunk arrives.
#[derive(Default)]
struct Upload {
    name: String,
    bytes: Vec<u8>,
    /// It is kept beside the conversations and not in the drive.
    beside: bool,
}

impl Upload {
    /// One that begins; `None` when a file can't be called `name` where it goes. Beside the
    /// conversations it is in a folder of its own, where a hidden one hides nothing.
    fn begun(name: String, beside: bool) -> Option<Self> {
        let hidden = !beside && name.starts_with('.');
        (valid_filename(&name) && !hidden).then(|| Self {
            name,
            beside,
            ..Self::default()
        })
    }

    fn append(
        &mut self,
        (name, beside): (String, bool),
        from: usize,
        data: &str,
        last: bool,
        desk: &dyn Desk,
    ) -> Option<String> {
        if from == 0 {
            *self = Self::default();
            *self = Self::begun(name.clone(), beside)?;
        }
        if self.name.is_empty() || name != self.name || self.bytes.len() != from {
            return None;
        }
        let chunk = crate::remote::bytes::read(data)?;
        let most = match self.beside {
            true => BESIDE_MOST_BYTES,
            false => UPLOAD_MOST_BYTES,
        };
        if chunk.len() > 1024 * 1024 || from + chunk.len() > most {
            return None;
        }
        self.bytes.extend(chunk);
        if !last {
            return Some(String::new());
        }
        let done = std::mem::take(self);
        match done.beside {
            true => desk.bring(&done.name, &done.bytes),
            false => desk.import(&done.name, &done.bytes),
        }
    }
}

fn valid_filename(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 240
        && ![".", ".."].contains(&name)
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
}

/// What `folder`, which is `at`, holds, packed as `data`, in as many messages as it takes.
fn listing_parts<'a>(
    folder: &'a str,
    at: &'a str,
    data: &'a str,
) -> impl Iterator<Item = Tell> + 'a {
    // Its letters are a byte each (`remote::bytes`).
    let count = data.len().div_ceil(LISTING_PART_BYTES).max(1);
    (0..count).map(move |part| {
        let from = part * LISTING_PART_BYTES;
        let to = data.len().min(from + LISTING_PART_BYTES);
        Tell::Listing {
            folder: folder.to_owned(),
            at: at.to_owned(),
            data: data[from..to].to_owned(),
            more: part + 1 < count,
        }
    })
}

fn receipt(link: u64, token: String, value: Option<String>) -> Out {
    Out::Tell(
        link,
        Tell::Receipt {
            token,
            ok: value.is_some(),
            value,
        },
    )
}

/// The drive as it is walked for what a device searches.
struct Searching {
    drive: PathBuf,
    walk: Walk,
    words: String,
    /// How many files had been found when it was last answered.
    ranked: usize,
}

impl Searching {
    fn answer(&mut self) -> Tell {
        self.ranked = self.walk.count();
        let needle = self.words.trim().to_lowercase();
        let best = self.walk.best(&needle, crate::commands::MOST_FILES);
        let matches = best.into_iter().filter_map(|(_, found)| {
            Some(Match {
                path: told_path(found.relative())?,
                kind: found.kind,
                stamp: Stamp::of(&self.drive.join(found.relative())).unwrap_or_default(),
            })
        });
        Tell::Matches {
            words: self.words.clone(),
            matches: matches.collect(),
        }
    }
}

/// One connected device.
struct Linked {
    peer: Key,
    paired: bool,
    /// It was paired by this computer's code on this link, and has not said yet who the person's
    /// devices are.
    just_paired: bool,
    /// The session it watches.
    watching: Option<String>,
    /// The sessions it follows as another computer's terminals.
    following: BTreeSet<String>,
    /// Of each, how its output goes.
    flows: HashMap<String, Arc<Flow>>,
    /// Those that were given as their screen alone, and are to have their scrollback.
    screens: BTreeSet<String>,
    /// Since when none of their output was seen to wait, and nothing was typed into them.
    kept_up: Option<Instant>,
    /// Something was typed into them, and output has waited since.
    typed_behind: bool,
    /// A scrollback is on its way to it, and how many in a row were taken back.
    scrollback_goes: bool,
    taken_back: u32,
    /// The sessions whose conversation's log it follows.
    logs: BTreeSet<String>,
    /// What it was last told, so only changes are sent.
    sessions_told: Option<Vec<Session>>,
    /// The skin's look the device was last told (`Tell::Look`).
    look_told: Option<Arc<super::protocol::Looks>>,
    /// It shows the drive, which it was last told looks so: this folder, of which it has these in
    /// view.
    sees_drive: bool,
    drive: Option<PathBuf>,
    folders: Vec<String>,
    drive_look_told: Option<DriveLook>,
    tabs_told: Option<Vec<SharedTab>>,
    /// How its Northroom and this one look, for a computer.
    alike: Exchange,
    /// It says who the person's devices are, and is told (`remote::set`): the set it last was.
    keeps_set: bool,
    set_told: Option<Set>,
    starts_told: Option<Arc<Starts>>,
    /// How many files had been opened there when it was last told of them.
    opened_told: usize,
    search: Option<Searching>,
    upload: Upload,
    screen_told: Option<Screen>,
    /// When it last typed into a session.
    typed: Option<Instant>,
    /// The conversation it has on screen.
    hears: Option<Hearing>,
    /// The HTML files it runs as live pages.
    live: Live,
}

/// How long after a key a program is given to show what it did (`Service::awaits_echo`).
const ECHO_WITHIN: Duration = Duration::from_millis(200);

impl Linked {
    fn awaits_echo(&self, now: Instant) -> bool {
        let typed = self.typed.filter(|_| self.watching.is_some());
        typed.is_some_and(|typed| now.duration_since(typed) < ECHO_WITHIN)
    }

    /// Looks at what `waits` of the output this device is given, and has `skip` take it back when
    /// it is late and there is much of it, which a program wrote, so it would be old when it
    /// shows, or which goes before what the person types now. Whoever wrote any of it is then
    /// behind.
    fn skip_late(&mut self, waits: impl Fn() -> Waiting, skip: impl Fn(), now: Instant) {
        // Looked at before what waits: output that comes meanwhile says so again.
        let waited = |flow: &&Arc<Flow>| flow.waits.swap(false, Ordering::SeqCst);
        let waited: Vec<_> = self.flows.values().filter(waited).cloned().collect();
        let waiting = waits();
        if waiting.output == 0 {
            self.has_all(&waited, now);
            return;
        }
        self.kept_up = None;
        for flow in waited {
            flow.waits.store(true, Ordering::SeqCst);
        }
        let wrote = |flow: &Arc<Flow>| flow.written.load(Ordering::SeqCst) > BACKLOG_LEFT_BYTES;
        let much = self.typed_behind && waiting.output > BACKLOG_LEFT_BYTES;
        if !waiting.late || !(much || self.flows.values().any(wrote)) {
            return;
        }
        skip();
        self.typed_behind = false;
        let again = u32::from(std::mem::take(&mut self.scrollback_goes));
        self.taken_back = MOST_DOUBLED.min(self.taken_back + again);
        // Asked only now: what a session wrote since the look was taken back too.
        let waits = |flow: &&Arc<Flow>| flow.waits.load(Ordering::SeqCst);
        for flow in self.flows.values().filter(waits) {
            flow.behind.store(true, Ordering::SeqCst);
        }
    }

    /// Nothing of its output waits any more, by a look at `now`: `waited` are those that had some.
    fn has_all(&mut self, waited: &[Arc<Flow>], now: Instant) {
        self.kept_up.get_or_insert(now);
        self.typed_behind = false;
        if std::mem::take(&mut self.scrollback_goes) {
            self.taken_back = 0;
        }
        for flow in waited {
            flow.written.store(0, Ordering::SeqCst);
        }
    }

    /// The sessions this device is to be given as they are now, each to what extent: the screen
    /// of those that are behind, and all of those that were given so, once the link keeps up.
    fn to_be_given(&self, now: Instant) -> Vec<(String, Extent)> {
        let behind = |flow: &Flow| flow.behind.load(Ordering::SeqCst);
        let flows = self.flows.iter().filter(|(_, flow)| behind(flow));
        let screens = flows.map(|(session, _)| (session.clone(), Extent::Screen));
        let kept_up = self
            .kept_up
            .is_some_and(|since| now.duration_since(since) >= KEPT_UP_FOR * (1 << self.taken_back));
        let whole = self.screens.iter().filter(|_| kept_up);
        screens
            .chain(whole.map(|session| (session.clone(), Extent::Whole)))
            .collect()
    }
}

/// This computer's side of every link.
pub struct Service {
    /// This computer's name, as devices show it.
    host: String,
    has_bridge: bool,
    devices: Devices,
    offer: Option<Offer>,
    /// Where devices dial it, once it is listened for them.
    at: Option<At>,
    links: HashMap<u64, Linked>,
    carry: Carry,
    waits: Waits,
    skip: Skip,
    /// What each session was doing when notices were last looked for (`notices`); `None`
    /// until the first look, which tells of nothing.
    told: Told,
    /// The pages each device types in, by its key, so a link that comes back finds them.
    pages: crate::remote::blocks::Pages,
    /// The orders done, and the sessions started, by their tokens.
    done: Done,
}

/// `running` as devices are told it, in the order the sessions list shows.
fn listed(running: &[Running]) -> Vec<Session> {
    sessions::grouped(running)
        .into_iter()
        .flat_map(|(_, group)| group)
        .map(Session::of)
        .collect()
}

/// A device's grid, held to sizes a terminal can be.
fn normalize_grid(columns: usize, lines: usize) -> GridSize {
    GridSize {
        columns: columns.clamp(GRID_LEAST.columns, GRID_MOST.columns),
        lines: lines.clamp(GRID_LEAST.lines, GRID_MOST.lines),
    }
}

/// What is in `folder`, or that it is not there.
fn listing(folder: Option<String>, desk: &dyn Desk) -> Tell {
    match desk.folder(folder.as_deref()) {
        Some(Listing { name, items }) => Tell::Folder {
            folder,
            name,
            items,
        },
        None => Tell::NoFolder { folder },
    }
}

/// What is at `path`, for a device that looked for it.
fn found(path: String, desk: &dyn Desk) -> Tell {
    match desk.find(&path) {
        Some((folder, stamp)) => Tell::Found {
            path,
            folder,
            stamp,
        },
        None => Tell::NotFound { path },
    }
}

/// What became of the piece of `file` a device wrote. Nothing is said before the last.
fn wrote(file: String, taken: Option<Wrote>) -> Option<Tell> {
    match taken {
        Some(Wrote::More) => None,
        Some(Wrote::Done(Stamp { size, changed })) => Some(Tell::Written {
            file,
            size,
            changed,
        }),
        Some(Wrote::Kept(Stamp { size, changed })) => Some(Tell::Kept {
            file,
            size,
            changed,
        }),
        None => Some(Tell::NoFile {
            file,
            picture: None,
        }),
    }
}

/// Where a `read` starts: in a file, or in a picture on its pages.
struct Wanted {
    file: String,
    picture: Option<usize>,
    from: u64,
}

/// Up to `length` bytes of what is `wanted`, or that it can't be read.
fn piece(wanted: Wanted, length: usize, desk: &dyn Desk) -> Tell {
    let Wanted {
        file,
        picture,
        from,
    } = wanted;
    match desk.read(&file, picture, from, length.min(READ_MOST_BYTES)) {
        Some(Piece {
            size,
            changed,
            bytes,
        }) => Tell::Bytes {
            file,
            picture,
            from,
            size,
            changed,
            data: crate::update::sha512::base64(&bytes),
        },
        None => Tell::NoFile { file, picture },
    }
}

/// `file`'s sheets, or that it is no table.
fn table(file: String, desk: &dyn Desk) -> Tell {
    match desk.table(&file) {
        Some(sheets) => Tell::Table { file, sheets },
        None => Tell::NoTable { file },
    }
}

/// The rows of a sheet a device asked for.
struct Window {
    sheet: usize,
    from: usize,
    count: usize,
}

/// A window of a sheet's rows, in as many messages as hold them, or that `file` is no table.
fn rows(file: String, window: Window, desk: &dyn Desk) -> Vec<Tell> {
    let Window { sheet, from, count } = window;
    let Some(rows) = desk.rows(&file, sheet, from, count.min(ROWS_MOST)) else {
        return vec![Tell::NoTable { file }];
    };
    let mut from = from;
    let pieces = tables::pieces(rows).into_iter().map(|rows| {
        let first = from;
        from += rows.len();
        Tell::Rows {
            file: file.clone(),
            sheet,
            from: first,
            rows,
        }
    });
    pieces.collect()
}

/// `file`'s pages, or that it has none to show.
fn pages(file: String, desk: &dyn Desk) -> Tell {
    match desk.pages(&file) {
        Some(Pages {
            width,
            height,
            count,
        }) => Tell::Pages {
            file,
            width,
            height,
            count,
        },
        None => Tell::NoPages { file },
    }
}

/// What a page of `file` draws at a width a page can be, or that the file has no pages.
fn page_marks(file: String, page: usize, width: f64, desk: &dyn Desk) -> Tell {
    let width = normalize_width(width);
    match desk.marks(&file, page, width) {
        Some(marks) => Tell::Marks {
            fields: desk.fields(&file, page, width),
            file,
            page,
            width,
            marks,
        },
        None => Tell::NoPages { file },
    }
}

/// What a cell is typed over, or why it is not.
fn cell(file: String, at: CellAt, desk: &dyn Desk) -> Tell {
    let (text, why) = match desk.cell(&file, at) {
        Ok(text) => (Some(text), None),
        Err(why) => (None, Some(why)),
    };
    Tell::Cell {
        file,
        sheet: at.sheet,
        row: at.row,
        column: at.column,
        text,
        why,
    }
}

/// Makes `change` to `file`, or says why the file did not take it. `None` is a change that
/// could not be read, which no file takes.
fn changed(file: String, change: Option<Change>, desk: &dyn Desk) -> Tell {
    let made = change
        .ok_or(Why::Value)
        .and_then(|change| desk.change(&file, &change));
    match made {
        Ok(()) => Tell::Changed { file },
        Err(why) => Tell::Unchanged { file, why },
    }
}

/// What a `set-field` holds: text, or a tick.
fn field_value(text: Option<String>, checked: Option<bool>) -> Option<crate::pdf::forms::Value> {
    use crate::pdf::forms::Value;
    match (text, checked) {
        (Some(text), None) => Some(Value::Text(text)),
        (None, Some(checked)) => Some(Value::Checked(checked)),
        _ => None,
    }
}

/// What was said in `session`, or that it has no history to read, its code blocks in their
/// colours on `grounds` when the device said them. The log of an agent its agent started is
/// kept no more (ADR-0026): asked for by a phone that opened one, it has none.
fn history(
    session: String,
    (agent, grounds): (Option<String>, Option<Grounds>),
    window: Which,
    desk: &dyn Desk,
) -> Tell {
    if agent.is_some() {
        return Tell::NoHistory { session, agent };
    }
    let said = desk.history(&session, window);
    said_told(session, said, grounds.as_ref(), Some(&Voice::default()))
}

/// What was read of what was said in `session`, as a device is told it that `knew` of the agent's
/// voice, if anything.
fn said_told(
    session: String,
    said: Option<Said>,
    grounds: Option<&Grounds>,
    knew: Option<&Voice>,
) -> Tell {
    match said {
        Some(Said {
            conversation,
            from,
            total,
            parts,
            voice,
            ..
        }) => Tell::History {
            session,
            conversation,
            from,
            total,
            parts: told(parts, grounds),
            voice: (Some(&voice) != knew).then_some(voice),
        },
        None => Tell::NoHistory {
            session,
            agent: None,
        },
    }
}

/// `parts` as a device is sent them: what the agent said with its code blocks in their colours
/// on `grounds`, the newest parts first while the answer's budget lasts, since they are the ones
/// on screen.
fn told(parts: Vec<Part>, grounds: Option<&Grounds>) -> Vec<SentPart> {
    let Some(grounds) = grounds else {
        let plain = |part| SentPart::of(part, Vec::new());
        return parts.into_iter().map(plain).collect();
    };
    let mut budget = Budget::default();
    let mut told: Vec<SentPart> = parts
        .into_iter()
        .rev()
        .map(|part| {
            let code = match &part {
                Part::Said { text } => colours::of_said(text, grounds, &mut budget),
                _ => Vec::new(),
            };
            SentPart::of(part, code)
        })
        .collect();
    told.reverse();
    told
}

/// The source file `file` in its colours, or that it has none.
fn coloured(file: String, grounds: &Grounds, desk: &dyn Desk) -> Tell {
    match desk.colours(&file, grounds) {
        Some((units, colours)) => Tell::Colours {
            file,
            units,
            colours: Box::new(colours),
        },
        None => Tell::NoColours { file },
    }
}

/// A piece of what the theme calls `name`, or that the theme in use has none so called.
fn art_piece(name: String, from: u64, length: usize, desk: &dyn Desk) -> Tell {
    match desk.art(&name, from, length.min(READ_MOST_BYTES)) {
        Some(Piece { size, bytes, .. }) => Tell::Art {
            name,
            from,
            size,
            data: crate::remote::bytes::written(&bytes),
        },
        None => Tell::NoArt { name },
    }
}

/// A piece of the 3D model `file` made ready for a device to draw, or that it has none.
fn scene_piece(file: String, from: u64, length: usize, desk: &dyn Desk) -> Tell {
    match desk.scene(&file, from, length.min(READ_MOST_BYTES)) {
        Some(Piece { size, bytes, .. }) => Tell::Scene {
            file,
            from,
            size,
            data: crate::remote::bytes::written(&bytes),
        },
        None => Tell::NoScene { file },
    }
}

/// Whether `file` is a 3D model, and its still.
fn modelled(file: String, desk: &dyn Desk) -> Tell {
    let (still, drawing) = match desk.model(&file) {
        None => return Tell::NoModel { file },
        Some(ModelStill::Png(png)) => (Some(crate::remote::bytes::written(&png)), false),
        Some(ModelStill::Drawing) => (None, true),
        Some(ModelStill::Undrawn) => (None, false),
    };
    Tell::Model {
        file,
        still,
        drawing,
    }
}

/// What a chart draws, or that there is no such chart.
fn charted(file: String, at: ChartAt, grounds: &Grounds, desk: &dyn Desk) -> Tell {
    match desk.chart(&file, at, grounds) {
        Some(marks) => Tell::Chart {
            file,
            sheet: at.sheet,
            chart: at.chart,
            width: at.size.0,
            height: at.size.1,
            marks,
        },
        None => Tell::NoChart {
            file,
            sheet: at.sheet,
            chart: at.chart,
        },
    }
}

/// The diagram `source` drawn in both of a device's looks, or why it cannot be.
fn sketched(token: String, source: &str, light: &Paper, dark: &Paper) -> Tell {
    match diagrams::sketches(source, light, dark) {
        Ok([light, dark]) => Tell::Diagram { token, light, dark },
        Err(why) => Tell::NoDiagram { token, why },
    }
}

fn refused(link: u64, why: Refusal) -> Vec<Out> {
    turned_away(link, Tell::Refused { why, when: None })
}

fn turned_away(link: u64, why: Tell) -> Vec<Out> {
    vec![Out::Tell(link, why), Out::Close(link)]
}

/// Answers an ask about changing a file: what a cell, a run or a file's held text says, or the
/// change itself.
fn answer_change(ask: Ask, desk: &dyn Desk) -> Option<Tell> {
    Some(match ask {
        Ask::Cell {
            file,
            sheet,
            row,
            column,
        } => cell(file, CellAt { sheet, row, column }, desk),
        Ask::SetCell {
            file,
            sheet,
            row,
            column,
            text,
        } => {
            let at = CellAt { sheet, row, column };
            changed(file, Some(Change::Cell { at, text }), desk)
        }
        Ask::Run { file, run } => {
            let text = run_named(&run).and_then(|run| desk.run(&file, &run));
            Tell::Run { file, run, text }
        }
        Ask::SetRun { file, run, text } => {
            let change = run_named(&run).map(|run| Change::Run { run, text });
            changed(file, change, desk)
        }
        Ask::SetField {
            file,
            page,
            field,
            text,
            checked,
        } => {
            let change =
                field_value(text, checked).map(|value| Change::Field { page, field, value });
            changed(file, change, desk)
        }
        Ask::Held { file } => {
            let (text, labelled) = match desk.held(&file) {
                Some((text, labelled)) => (Some(text), labelled),
                None => (None, false),
            };
            Tell::Held {
                file,
                text,
                labelled,
            }
        }
        Ask::SetHeld { file, text } => changed(file, Some(Change::Held { text }), desk),
        Ask::Source { file } => match desk.source(&file) {
            Some(stamp) => Tell::Source {
                file,
                size: stamp.size,
                changed: stamp.changed,
            },
            None => Tell::NoSource { file },
        },
        Ask::Turn { file, clockwise } => changed(file, Some(Change::Turn { clockwise }), desk),
        // Every other ask is answered where it is matched (`Service::answer`).
        _ => return None,
    })
}

impl Service {
    pub fn new(host: String, devices: Devices, has_bridge: bool) -> Self {
        Self {
            host,
            has_bridge,
            devices,
            offer: None,
            at: None,
            links: HashMap::new(),
            carry: Arc::new(|_, _| {}),
            waits: Arc::new(|_| Waiting::default()),
            skip: Arc::new(|_| {}),
            told: Told::default(),
            pages: crate::remote::blocks::Pages::default(),
            done: Done::default(),
        }
    }

    /// Goes by what was `done` before, by whichever program served this computer then.
    pub fn after(&mut self, done: Done) {
        self.done = done;
    }

    /// Sends followed sessions' output through `carry` from now on, where `waits` says what has
    /// not gone yet and `skip` takes it back.
    pub fn carried_by(&mut self, carry: Carry, waits: Waits, skip: Skip) {
        (self.carry, self.waits, self.skip) = (carry, waits, skip);
    }

    pub fn devices(&self) -> &Devices {
        &self.devices
    }

    /// Shows a new pairing code, replacing any shown before, and returns it.
    pub fn offer(&mut self, now: Instant) -> String {
        let offer = Offer::new(now);
        let code = offer.code().to_owned();
        self.offer = Some(offer);
        code
    }

    /// The share of its time the pairing code on screen still has at `now`. Nothing once a
    /// device has used it, it has gone stale or it was withdrawn.
    pub fn offer_left(&self, now: Instant) -> f64 {
        self.offer
            .as_ref()
            .map_or(0.0, |offer| offer.share_left(now))
    }

    /// Takes the pairing code off screen; it no longer works.
    pub fn withdraw_offer(&mut self) {
        self.offer = None;
    }

    /// Forgets the device with `key` and ends its links, whether or not the list without it
    /// could be saved. One that was not saved is paired again at the next launch, which the
    /// error is for.
    pub fn forget(&mut self, key: &Key, desk: &dyn Desk) -> (Vec<Out>, std::io::Result<()>) {
        if !self.devices.is_paired(key) {
            return (Vec::new(), Ok(()));
        }
        let saved = self.devices.forgets(key);
        let out = self.turns_away(key, desk);
        desk.set_changed();
        (out, saved)
    }

    /// Ends the links of the device with `key`, which is let in no more, and lets go of what it
    /// is as a computer.
    fn turns_away(&mut self, key: &Key, desk: &dyn Desk) -> Vec<Out> {
        self.pages.forget(key);
        let ended: Vec<u64> = self
            .links
            .iter()
            .filter(|(_, linked)| linked.peer == *key)
            .map(|(link, _)| *link)
            .collect();
        for link in &ended {
            self.closed(*link, desk);
        }
        if let Some(dialled) = desk
            .reach()
            .and_then(|reach| reach.dialled_as(&key_hex(key)))
        {
            desk.let_go_of(&dialled);
        }
        ended.into_iter().map(Out::Close).collect()
    }

    /// Where devices dial this computer, once that is known or has changed.
    pub fn stands_at(&mut self, mut at: At, desk: &dyn Desk) {
        // One that has lost its relay for a moment has it back soon.
        let relay = self.at.as_ref().and_then(|at| at.relay.clone());
        at.relay = at.relay.or(relay);
        if self.at.as_ref() != Some(&at) {
            self.at = Some(at);
            desk.set_changed();
        }
    }

    /// The person just paired this computer with another, by that one's code.
    pub fn joins(&mut self, desk: &dyn Desk) {
        if let Err(failed) = self.devices.joins() {
            eprintln!("phone link\twhen this computer was paired was not kept: {failed}");
        }
        desk.set_changed();
    }

    /// The device with `key` took this computer out: neither knows the other any more. Nothing is
    /// said of it to the rest, which that device does.
    pub fn is_left_by(&mut self, key: &Key, desk: &dyn Desk) -> Vec<Out> {
        if let Err(failed) = self.devices.forget(key) {
            eprintln!("phone link\ta device is known again at the next launch: {failed}");
        }
        self.turns_away(key, desk)
    }

    /// The person's devices as this computer knows them. `None` where they are no set.
    pub fn set(&self, desk: &dyn Desk) -> Option<Set> {
        let reach = desk.reach()?;
        let own = Member {
            key: reach.key(),
            name: self.host.clone(),
            joined: self.devices.joined(),
            at: self.at.clone(),
        };
        let let_in = self.devices.list().iter();
        let others = let_in.map(|device| Member {
            key: device.key.clone(),
            name: device.name.clone(),
            joined: device.joined,
            at: reach.stands_at(&device.key),
        });
        Some(Set::of(own, others.collect(), self.devices.gone().to_vec()))
    }

    /// Takes over what another device `said` of the person's devices: who is new is let in and,
    /// when it is a computer, reached; who was taken out is turned away. Only from one that may
    /// already work here, or that the person just paired this computer with.
    pub fn hears_set(&mut self, said: &Set, desk: &dyn Desk) -> Vec<Out> {
        let Some(reach) = desk.reach() else {
            return Vec::new();
        };
        let own = reach.key();
        if said
            .left(&own)
            .is_some_and(|when| when >= self.devices.joined())
        {
            return self.leaves(said, desk);
        }
        let before = self.devices.list().len();
        let mut out = Vec::new();
        for gone in said.gone.iter().filter(|gone| gone.key != own) {
            let news = self.devices.takes_out(&gone.key, gone.when);
            if let (Ok(true), Some(key)) = (news, parse_key_hex(&gone.key)) {
                out.extend(self.turns_away(&key, desk));
            }
        }
        // Before any is reached: one that has not heard says when it was taken out (`why_not`).
        for itself in said.members.iter().filter(|member| member.key == own) {
            self.was_paired(itself.joined);
        }
        let mut news = !out.is_empty() || self.devices.list().len() != before;
        for member in said.members.iter().filter(|member| member.key != own) {
            news |= self.lets_in(member);
            news |= self.reaches(member, Some(member) == said.teller(), &reach);
        }
        if news {
            desk.set_changed();
        }
        out
    }

    /// Another device says this computer was paired last at `when`.
    fn was_paired(&mut self, when: u64) {
        if let Err(failed) = self.devices.joined_at(when) {
            eprintln!("phone link\twhen this computer was paired was not kept: {failed}");
        }
    }

    /// Reaches `member` from now on where it is a computer, as it says itself (`by_itself`) or
    /// another does. Whether that is news. Not one that is not let in: the person took it out, and
    /// whoever tells of it has not heard.
    fn reaches(&self, member: &Member, by_itself: bool, reach: &Reach) -> bool {
        let is_let_in = parse_key_hex(&member.key).is_some_and(|key| self.devices.is_paired(&key));
        let at = member.at.as_ref().filter(|_| is_let_in);
        at.is_some_and(|at| reach.learns(member, at, by_itself))
    }

    /// Lets in `member`, which another device of the person's knows. Whether that is news: not
    /// when it is let in already, as paired then or later, or was taken out since it was paired.
    /// Every device goes by the latest time any of them knows, so that one taken out on one is
    /// out on all.
    fn lets_in(&mut self, member: &Member) -> bool {
        let Some(key) = parse_key_hex(&member.key) else {
            return false;
        };
        let (written, joined) = (&member.key, member.joined);
        if self.devices.lets_in(written, joined) || self.devices.is_gone(written, joined) {
            return false;
        }
        let saved = self.devices.let_in(&key, &member.name, joined);
        if let Err(failed) = &saved {
            eprintln!("phone link\ta device of the person's was not kept: {failed}");
        }
        saved.is_ok()
    }

    /// The person took this computer out on another device: it and those `said` go their own ways.
    fn leaves(&mut self, said: &Set, desk: &dyn Desk) -> Vec<Out> {
        let mut out = Vec::new();
        for member in &said.members {
            let Some(key) = parse_key_hex(&member.key) else {
                continue;
            };
            out.extend(self.is_left_by(&key, desk));
        }
        out
    }

    /// The set, for `link`'s device, once it differs from what that one was told.
    fn tell_set(&mut self, link: u64, desk: &dyn Desk) -> Option<Out> {
        if !self.links.get(&link)?.keeps_set {
            return None;
        }
        let set = self.set(desk)?;
        let linked = self.links.get_mut(&link)?;
        if linked.set_told.as_ref() == Some(&set) {
            return None;
        }
        linked.set_told = Some(set.clone());
        Some(Out::Tell(link, Tell::Set(set)))
    }

    /// The person just paired this computer with one that `said` it was taken out: that was before,
    /// whatever time the clock there had.
    fn is_back(&mut self, said: &Set, desk: &dyn Desk) {
        let left = desk.reach().and_then(|reach| said.left(&reach.key()));
        if let Some(when) = left {
            self.was_paired(when.saturating_add(1));
        }
    }

    /// `link`'s device said which devices the person has.
    fn heard_set(&mut self, link: u64, said: &Set, desk: &dyn Desk) -> Vec<Out> {
        let Some(linked) = self.links.get_mut(&link) else {
            return Vec::new();
        };
        // A program of this computer's own person is no device of theirs.
        if linked.peer == [0; 32] {
            return Vec::new();
        }
        linked.keeps_set = true;
        if std::mem::take(&mut linked.just_paired) {
            self.is_back(said, desk);
        }
        let mut out = self.hears_set(said, desk);
        out.extend(self.tell_set(link, desk));
        out
    }

    /// The device with key `peer` connected on `link`.
    pub fn opened(&mut self, link: u64, peer: Key) {
        let paired = self.devices.is_paired(&peer);
        self.links.insert(
            link,
            Linked {
                peer,
                paired,
                just_paired: false,
                watching: None,
                following: BTreeSet::new(),
                flows: HashMap::new(),
                screens: BTreeSet::new(),
                kept_up: None,
                typed_behind: false,
                scrollback_goes: false,
                taken_back: 0,
                logs: BTreeSet::new(),
                sessions_told: None,
                look_told: None,
                drive_look_told: None,
                tabs_told: None,
                alike: Exchange::default(),
                keeps_set: false,
                set_told: None,
                starts_told: None,
                opened_told: 0,
                sees_drive: false,
                drive: None,
                folders: Vec::new(),
                search: None,
                upload: Upload::default(),
                screen_told: None,
                typed: None,
                hears: None,
                live: Live::default(),
            },
        );
    }

    /// A program of this computer's own person connected on `link`, through the socket only
    /// they can open: it is let in as a paired device is, with no key and no code.
    pub fn opened_here(&mut self, link: u64) {
        self.links.insert(
            link,
            Linked {
                peer: [0; 32],
                paired: true,
                just_paired: false,
                watching: None,
                following: BTreeSet::new(),
                flows: HashMap::new(),
                screens: BTreeSet::new(),
                kept_up: None,
                typed_behind: false,
                scrollback_goes: false,
                taken_back: 0,
                logs: BTreeSet::new(),
                sessions_told: None,
                look_told: None,
                drive_look_told: None,
                tabs_told: None,
                alike: Exchange::default(),
                keeps_set: false,
                set_told: None,
                starts_told: None,
                opened_told: 0,
                sees_drive: false,
                drive: None,
                folders: Vec::new(),
                search: None,
                upload: Upload::default(),
                screen_told: None,
                typed: None,
                hears: None,
                live: Live::default(),
            },
        );
    }

    /// `link` ended. A terminal its device watched gets its own size back.
    pub fn closed(&mut self, link: u64, desk: &dyn Desk) {
        let Some(linked) = self.links.remove(&link) else {
            return;
        };
        self.saw(&linked.peer);
        for session in &linked.following {
            desk.unfollow(session, link);
        }
        for session in &linked.logs {
            desk.leave_log(session, link);
        }
        desk.leave_folders(link);
        desk.leave_writes(link);
        for session in linked.watching.iter().chain(&linked.following) {
            self.release(session, desk);
        }
    }

    /// Every link ended, with what carried them (`closed`).
    pub fn all_closed(&mut self, desk: &dyn Desk) {
        let links: Vec<u64> = self.links.keys().copied().collect();
        for link in links {
            self.closed(link, desk);
        }
    }

    /// The device with `key` is connected, or was until now.
    fn saw(&mut self, key: &Key) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let saved = self.devices.saw(key, now.map_or(0, |now| now.as_secs()));
        if let Err(failed) = saved {
            eprintln!("phone link\twhen a device was connected was not kept: {failed}");
        }
    }

    /// Whether the device with `key` is connected.
    pub fn is_connected(&self, key: &str) -> bool {
        let mut links = self.links.values();
        links.any(|linked| linked.paired && crate::remote::devices::key_hex(&linked.peer) == key)
    }

    /// Gives `session`'s terminal its own size back unless another device still watches it.
    fn release(&self, session: &str, desk: &dyn Desk) {
        let watched = self.links.values().any(|linked| {
            linked.watching.as_deref() == Some(session) || linked.following.contains(session)
        });
        if !watched {
            desk.fit(session, None);
        }
    }

    /// Answers the message `bytes` from `link`.
    pub fn message(&mut self, link: u64, bytes: &[u8], desk: &dyn Desk, now: Instant) -> Vec<Out> {
        let Some(paired) = self.links.get(&link).map(|linked| linked.paired) else {
            return Vec::new();
        };
        match (parse_ask(bytes), paired) {
            (None, _) => refused(link, Refusal::NotUnderstood),
            (Some(Ask::Pair { code, name }), _) => self.pair(link, &code, &name, desk, now),
            (Some(_), false) => turned_away(link, self.why_not(link)),
            (Some(ask), true) => {
                if matches!(ask, Ask::Type { .. } | Ask::Keys { .. } | Ask::Press { .. }) {
                    if let Some(linked) = self.links.get_mut(&link) {
                        linked.typed = Some(now);
                    }
                }
                self.answer(link, ask, desk)
            }
        }
    }

    /// Pairs `link`'s device when `code` is the one on screen. The code works once.
    fn pair(
        &mut self,
        link: u64,
        code: &str,
        name: &str,
        desk: &dyn Desk,
        now: Instant,
    ) -> Vec<Out> {
        let fresh = self
            .offer
            .as_ref()
            .is_some_and(|offer| offer.accepts(code, now));
        let Some(linked) = self.links.get_mut(&link).filter(|_| fresh) else {
            return refused(link, Refusal::WrongCode);
        };
        if self.devices.pair(&linked.peer, name).is_err() {
            return refused(link, Refusal::WrongCode);
        }
        (linked.paired, linked.just_paired) = (true, true);
        self.offer = None;
        desk.paired(name);
        desk.set_changed();
        // It says hello next, and is told the rest then.
        vec![Out::Tell(link, self.welcome(None))]
    }

    /// Why `link`'s device, which is not paired, may not come in.
    fn why_not(&self, link: u64) -> Tell {
        let peer = self.links.get(&link).map(|linked| key_hex(&linked.peer));
        let when = peer.and_then(|key| self.devices.taken_out_at(&key));
        let why = when.map_or(Refusal::NotPaired, |_| Refusal::TakenOut);
        Tell::Refused { why, when }
    }

    fn welcome(&self, home: Option<String>) -> Tell {
        let can = crate::remote::protocol::CAN;
        let can = if self.has_bridge {
            can
        } else {
            can.strip_suffix(&["compose"]).unwrap_or(can)
        };
        Tell::Welcome {
            host: self.host.clone(),
            version: env!("CARGO_PKG_VERSION"),
            can,
            home,
        }
    }

    /// Does what a paired device asked.
    fn answer(&mut self, link: u64, ask: Ask, desk: &dyn Desk) -> Vec<Out> {
        match ask {
            Ask::Pair { .. } => Vec::new(),
            Ask::Resolve {
                token,
                session,
                path,
            } => {
                vec![receipt(
                    link,
                    token,
                    desk.resolve(session.as_deref(), &path),
                )]
            }
            Ask::Upload {
                token,
                name,
                from,
                data,
                last,
                beside,
            } => {
                let named = (name, beside);
                let value = self
                    .links
                    .get_mut(&link)
                    .and_then(|linked| linked.upload.append(named, from, &data, last, desk));
                // Only the last piece of a file for an order says anything of use.
                let says = !beside || last || value.is_none();
                let said = says.then(|| receipt(link, token, value));
                said.into_iter().collect()
            }
            Ask::Order {
                token,
                session,
                conversation,
                line,
            } => {
                let done = self.order(&token, || desk.order(&session, &conversation, &line));
                vec![receipt(link, token, done.then(String::new))]
            }
            Ask::Call {
                token,
                session,
                conversation,
                offer,
            } => {
                let id = token.clone();
                let line = Order::Call { id, offer }.line();
                let done = self.order(&token, || desk.order(&session, &conversation, &line));
                vec![receipt(link, token, done.then(String::new))]
            }
            Ask::HangUp {
                token,
                session,
                conversation,
            } => {
                desk.order(&session, &conversation, &Order::HangUp(token).line());
                Vec::new()
            }
            Ask::Log {
                session,
                conversation,
                from,
            } => self.follow_log(link, session, conversation, from, desk),
            Ask::LogTaken { session, upto } => {
                desk.log_taken(&session, link, upto);
                Vec::new()
            }
            Ask::Compose {
                token,
                program,
                folder,
            } => {
                let session = desk.compose(&program, folder.as_deref());
                let mut out = self.tell_sessions(link, desk);
                out.push(receipt(link, token, session));
                out
            }
            Ask::Message {
                token,
                session,
                bridge,
                text,
                files,
            } => {
                let ok = desk.message(&session, &bridge, text, &files);
                vec![receipt(link, token, ok.then(String::new))]
            }
            Ask::Decide {
                session,
                token,
                allow,
            } => {
                let ok = desk.decide(&session, &token, allow);
                vec![Out::Tell(
                    link,
                    Tell::Receipt {
                        token,
                        ok,
                        value: None,
                    },
                )]
            }
            Ask::Answer {
                session,
                token,
                given,
            } => {
                let ok = desk.answer(&session, &token, &given);
                vec![Out::Tell(
                    link,
                    Tell::Receipt {
                        token,
                        ok,
                        value: None,
                    },
                )]
            }
            Ask::Hello => self.hello(link, desk),
            Ask::Watch {
                session,
                columns,
                lines,
            } => self.watch(link, session, normalize_grid(columns, lines), desk),
            Ask::Leave => {
                self.leave(link, desk);
                Vec::new()
            }
            Ask::Type { session, text } => {
                desk.paste(&session, &text);
                Vec::new()
            }
            Ask::Press { session, key } => {
                if let Some(pressed) = parse_key(&key) {
                    desk.press(&session, pressed);
                }
                Vec::new()
            }
            Ask::Keys { session, text } => {
                desk.keys(&session, &text);
                Vec::new()
            }
            Ask::List { folder } => vec![Out::Tell(link, listing(folder, desk))],
            Ask::Read {
                file,
                picture,
                from,
                length,
            } => {
                let wanted = Wanted {
                    file,
                    picture,
                    from,
                };
                vec![Out::Tell(link, piece(wanted, length, desk))]
            }
            Ask::Find { path } => vec![Out::Tell(link, found(path, desk))],
            Ask::Search { words, hidden } => {
                let told = self.search(link, words, hidden, desk);
                told.map(|told| Out::Tell(link, told)).into_iter().collect()
            }
            Ask::SearchOver => {
                if let Some(linked) = self.links.get_mut(&link) {
                    linked.search = None;
                }
                Vec::new()
            }
            Ask::Checks { session } => {
                let checks = desk.checks(&session).unwrap_or_default();
                vec![Out::Tell(link, Tell::Checks { session, checks })]
            }
            Ask::Table { file } => vec![Out::Tell(link, table(file, desk))],
            Ask::Rows {
                file,
                sheet,
                from,
                count,
            } => {
                let window = Window { sheet, from, count };
                rows(file, window, desk)
                    .into_iter()
                    .map(|tell| Out::Tell(link, tell))
                    .collect()
            }
            Ask::Pages { file } => vec![Out::Tell(link, pages(file, desk))],
            Ask::Page { file, page, width } => {
                vec![Out::Tell(link, page_marks(file, page, width, desk))]
            }
            Ask::Start {
                folder,
                command,
                token,
            } => self.start(link, (folder.as_deref(), command.as_deref()), token, desk),
            Ask::Seen { session } => {
                desk.seen(&session);
                Vec::new()
            }
            Ask::Scroll { session, lines } => {
                desk.scroll(&session, lines.clamp(-SCROLL_MOST_LINES, SCROLL_MOST_LINES));
                // What scrolled into view is sent now, not at the next look for changes.
                self.tell_screen(link, desk)
            }
            Ask::Follow {
                session,
                columns,
                lines,
            } => self.follow(link, session, normalize_grid(columns, lines), desk),
            Ask::Fit {
                session,
                columns,
                lines,
            } => {
                self.fit(link, &session, normalize_grid(columns, lines), desk);
                Vec::new()
            }
            Ask::Unfollow { session } => {
                self.unfollow(link, &session, desk);
                Vec::new()
            }
            Ask::Input { session, data } => {
                self.input(link, &session, &data, desk);
                Vec::new()
            }
            Ask::Write {
                file,
                from,
                data,
                last,
                was,
                new,
            } => {
                let ends = last.then_some(Ends { was, new });
                let taken = crate::remote::bytes::read(&data)
                    .and_then(|bytes| desk.write(link, &file, from, &bytes, ends));
                if last {
                    desk.arranged(link);
                }
                let told = wrote(file, taken);
                told.map(|told| Out::Tell(link, told)).into_iter().collect()
            }
            Ask::Folders { folders } => self.show_folders(link, folders, desk),
            Ask::Arrange { token, change } => self.arrange(link, token, &change, desk),
            Ask::DriveLook { token, look } => self.set_drive_look(link, token, look, desk),
            Ask::Tabs { token, was, now } => self.take_tabs(link, token, (was, now), desk),
            Ask::Alike(said) => self.alike(link, said, desk),
            Ask::Set(said) => self.heard_set(link, &said, desk),
            Ask::StartsWith {
                agent,
                option,
                value,
            } => {
                desk.start_with(&agent, &option, &value);
                self.tell_starts_again(link, desk)
            }
            Ask::Notify {
                token,
                sandbox,
                key,
            } => self.notify(link, token.zip(key), sandbox),
            Ask::History {
                session,
                agent,
                before,
                from,
                count,
                grounds,
            } => {
                let window = Which {
                    before,
                    from,
                    count,
                };
                let told = history(session, (agent, grounds), window, desk);
                vec![Out::Tell(link, told)]
            }
            Ask::Hear {
                session,
                from,
                count,
                grounds,
            } => {
                let linked = self.links.get_mut(&link);
                let told = linked.and_then(|linked| {
                    linked.hears = session.map(|session| Hearing {
                        session,
                        from,
                        count,
                        grounds,
                        told: None,
                    });
                    linked.hears.as_mut()?.news(desk)
                });
                told.map(|told| Out::Tell(link, told)).into_iter().collect()
            }
            Ask::Colours { file, grounds } => vec![Out::Tell(link, coloured(file, &grounds, desk))],
            Ask::Chart {
                file,
                sheet,
                chart,
                width,
                height,
                grounds,
            } => {
                let at = ChartAt {
                    sheet,
                    chart,
                    size: (width, height),
                };
                vec![Out::Tell(link, charted(file, at, &grounds, desk))]
            }
            Ask::Diagram {
                token,
                source,
                light,
                dark,
            } => vec![Out::Tell(link, sketched(token, &source, &light, &dark))],
            Ask::Model { file } => vec![Out::Tell(link, modelled(file, desk))],
            Ask::Scene { file, from, length } => {
                vec![Out::Tell(link, scene_piece(file, from, length, desk))]
            }
            Ask::Art { name, from, length } => {
                vec![Out::Tell(link, art_piece(name, from, length, desk))]
            }
            Ask::End { session } => {
                desk.end(&session);
                // The list without it is sent now, not at the next look for changes.
                self.tell_sessions(link, desk)
            }
            live @ (Ask::Live { .. }
            | Ask::Fetch { .. }
            | Ask::FetchMore { .. }
            | Ask::CloseLive { .. }) => self.answer_live(link, live, desk),
            page @ (Ask::Blocks { .. } | Ask::EditBlocks { .. } | Ask::CloseBlocks { .. }) => {
                self.answer_blocks(link, page, desk)
            }
            other => answer_change(other, desk)
                .map(|tell| Out::Tell(link, tell))
                .into_iter()
                .collect(),
        }
    }

    /// `link`'s device is there: what this computer can do, and its sessions.
    fn hello(&mut self, link: u64, desk: &dyn Desk) -> Vec<Out> {
        if let Some(peer) = self.links.get(&link).map(|linked| linked.peer) {
            self.saw(&peer);
        }
        let mut out = vec![Out::Tell(link, self.welcome(desk.home()))];
        out.extend(self.tell_sessions(link, desk));
        out
    }

    /// What `words` find in the drive for `link`'s device, which walks it once.
    fn search(&mut self, link: u64, words: String, hidden: bool, desk: &dyn Desk) -> Option<Tell> {
        let linked = self.links.get_mut(&link)?;
        if linked.search.is_none() {
            let walk = desk.walk(DotNames::as_tree(hidden));
            linked.search = walk.map(|(drive, walk)| Searching {
                drive,
                walk,
                words: String::new(),
                ranked: 0,
            });
        }
        let search = linked.search.as_mut()?;
        search.words = words;
        Some(search.answer())
    }

    /// Tells `link`'s device what sessions start with, though it is what it was told before: it
    /// asked for a change, and what it is told now holds.
    fn tell_starts_again(&mut self, link: u64, desk: &dyn Desk) -> Vec<Out> {
        if let Some(linked) = self.links.get_mut(&link) {
            linked.starts_told = None;
        }
        self.tell_starts(link, desk)
    }

    /// Fits `session` to the `grid` of `link`'s device, if that follows it.
    fn fit(&self, link: u64, session: &str, grid: GridSize, desk: &dyn Desk) {
        if self.follows(link, session) {
            desk.fit(session, Some(grid));
        }
    }

    /// Sets how the drive is shown, as `link`'s device asked by `token`.
    fn set_drive_look(
        &mut self,
        link: u64,
        token: String,
        look: DriveLook,
        desk: &dyn Desk,
    ) -> Vec<Out> {
        let ok = self.order(&token, || {
            look_from_root(look).is_some_and(|look| desk.set_drive_look(look))
        });
        if let Some(linked) = self.links.get_mut(&link) {
            linked.drive_look_told = None;
        }
        // First how it is now: the receipt says that holds.
        let mut out = self.tell_drive_look(link, desk);
        out.push(receipt(link, token, ok.then(String::new)));
        out
    }

    /// Does to the drive's tabs what `link`'s device did to them, as it asked by `token`.
    fn take_tabs(
        &mut self,
        link: u64,
        token: String,
        (was, now): (Vec<SharedTab>, Vec<SharedTab>),
        desk: &dyn Desk,
    ) -> Vec<Out> {
        let ok = desk.take_tabs(was, now);
        if let Some(linked) = self.links.get_mut(&link) {
            linked.tabs_told = None;
        }
        // First how they are now, as with the look.
        let mut out: Vec<Out> = self.tell_tabs(link, desk).into_iter().collect();
        out.push(receipt(link, token, ok.then(String::new)));
        out
    }

    /// Does what `link`'s device asked of the live pages it runs. A request is answered later,
    /// apart from the link's lock, since it may wait on a database for seconds.
    fn answer_live(&mut self, link: u64, ask: Ask, desk: &dyn Desk) -> Vec<Out> {
        let Some(linked) = self.links.get_mut(&link) else {
            return Vec::new();
        };
        let pages = &mut linked.live;
        let out = match ask {
            Ask::Live { file } => Out::Tell(
                link,
                match desk.live(&file) {
                    Some(path) => pages.open(file, &path),
                    None => Tell::NoLive { file },
                },
            ),
            Ask::Fetch {
                live,
                request,
                url,
                range,
            } => Out::Fetch(link, pages.fetch(&live, request, url, range)),
            Ask::FetchMore {
                live,
                request,
                from,
            } => Out::Fetch(link, pages.more(&live, request, from)),
            Ask::CloseLive { live } => {
                pages.close(&live);
                return Vec::new();
            }
            _ => return Vec::new(),
        };
        vec![out]
    }

    /// Does what `link`'s device asked of a page it types in as it is laid out.
    fn answer_blocks(&mut self, link: u64, ask: Ask, desk: &dyn Desk) -> Vec<Out> {
        let Some(device) = self.links.get(&link).map(|linked| linked.peer) else {
            return Vec::new();
        };
        let files = DeskPages(desk);
        let (file, read, batch) = match ask {
            Ask::Blocks {
                file,
                revision,
                grounds,
            } => {
                let read = self.pages.look(device, &file, revision, grounds, &files);
                (file, read, None)
            }
            Ask::EditBlocks { file, batch, steps } => {
                let read = self.pages.edit(device, &file, batch, &steps, &files);
                (file, read, Some(batch))
            }
            Ask::CloseBlocks { file } => {
                self.pages.close(device, &file);
                return Vec::new();
            }
            _ => return Vec::new(),
        };
        vec![Out::Tell(link, blocks_told(file, read, batch))]
    }

    fn follows(&self, link: u64, session: &str) -> bool {
        self.links
            .get(&link)
            .is_some_and(|linked| linked.following.contains(session))
    }

    /// Fits `session` to `grid` and starts sending `link`'s device its output, or says it is
    /// gone.
    fn follow(&mut self, link: u64, session: String, grid: GridSize, desk: &dyn Desk) -> Vec<Out> {
        if !self.links.contains_key(&link) {
            return Vec::new();
        }
        desk.fit(&session, Some(grid));
        if self.hand_output(link, &session, Extent::Screen, desk) {
            return Vec::new();
        }
        self.release(&session, desk);
        vec![Out::Tell(link, Tell::Gone { session })]
    }

    /// Gives `link`'s device `session`'s state to this `extent`, then its output as it is
    /// written, until it falls behind. False when the session is not running.
    fn hand_output(&mut self, link: u64, session: &str, extent: Extent, desk: &dyn Desk) -> bool {
        let flow = Arc::<Flow>::default();
        let sink = self.output_sink(link, session.to_owned(), Arc::clone(&flow));
        let running = desk.follow(session, link, extent, sink);
        if let Some(linked) = self.links.get_mut(&link).filter(|_| running) {
            linked.following.insert(session.to_owned());
            linked.flows.insert(session.to_owned(), flow);
            linked.scrollback_goes |= extent == Extent::Whole;
            match extent {
                Extent::Whole => linked.screens.remove(session),
                Extent::Screen => linked.screens.insert(session.to_owned()),
            };
        }
        running
    }

    fn output_sink(&self, link: u64, session: String, flow: Arc<Flow>) -> Sink {
        let (carry, waits) = (Arc::clone(&self.carry), Arc::clone(&self.waits));
        // What may wait: nothing is known of it until the state has been given.
        let most = AtomicUsize::new(0);
        Box::new(move |bytes| {
            if flow.behind.load(Ordering::SeqCst) {
                return;
            }
            // Said before, for a look that takes it back, and after, for one that came between
            // and saw nothing wait (`Linked::skip_late`).
            flow.waits.store(true, Ordering::SeqCst);
            for piece in bytes.chunks(OUTPUT_MOST_BYTES) {
                let output = Tell::Output {
                    session: session.clone(),
                    data: crate::remote::bytes::written(piece),
                };
                carry(link, output);
            }
            flow.waits.store(true, Ordering::SeqCst);
            let waiting = waits(link).output;
            let most_waits = most.load(Ordering::Relaxed);
            if most_waits == 0 {
                most.store(waiting + BACKLOG_MOST_BYTES, Ordering::Relaxed);
                return;
            }
            flow.written.fetch_add(bytes.len(), Ordering::SeqCst);
            if waiting > most_waits {
                flow.behind.store(true, Ordering::SeqCst);
            }
        })
    }

    /// Types what `data` carries into `session`. What it brings up is to be seen before any
    /// scrollback.
    fn input(&mut self, link: u64, session: &str, data: &str, desk: &dyn Desk) {
        if let Some(bytes) = crate::remote::bytes::read(data) {
            desk.input(session, &bytes);
        }
        if let Some(linked) = self.links.get_mut(&link) {
            (linked.kept_up, linked.typed_behind) = (None, true);
        }
    }

    /// Keeps `link`'s device with what the sessions it follows show now: what waits too long of
    /// their output is taken back, and those whose output was held back are given as they are,
    /// once there is room.
    fn catch_up(&mut self, link: u64, desk: &dyn Desk, now: Instant) {
        let Some(linked) = self.links.get_mut(&link) else {
            return;
        };
        let following = &linked.following;
        linked.flows.retain(|one, _| following.contains(one));
        linked.screens.retain(|one| following.contains(one));
        linked.skip_late(|| (self.waits)(link), || (self.skip)(link), now);
        for (session, extent) in linked.to_be_given(now) {
            // The shell's scrollback is not in the state of a program that covers it, such as
            // vim: it comes once that has ended.
            if extent == Extent::Whole && desk.is_full_screen(&session) {
                continue;
            }
            if (self.waits)(link).output <= BACKLOG_LEFT_BYTES {
                self.hand_output(link, &session, extent, desk);
            }
        }
    }

    /// Does the order that goes by `token`, once: said again, because its answer was lost with
    /// a link, it was done.
    fn order(&mut self, token: &str, order: impl FnOnce() -> bool) -> bool {
        if self.done.of(token).is_some() {
            return true;
        }
        let done = order();
        if done {
            self.done.add(token, "");
        }
        done
    }

    /// Makes the change `link`'s device asked for by `token`, once.
    fn arrange(&mut self, link: u64, token: String, change: &Arrange, desk: &dyn Desk) -> Vec<Out> {
        let mut why = None;
        let ok = self.order(&token, || match desk.arrange(change) {
            Ok(()) => true,
            Err(refused) => {
                why = Some(refused);
                false
            }
        });
        desk.arranged(link);
        let value = why;
        vec![Out::Tell(link, Tell::Receipt { token, ok, value })]
    }

    /// Starts telling `link`'s device what each of `folders` holds.
    fn show_folders(&mut self, link: u64, folders: Vec<String>, desk: &dyn Desk) -> Vec<Out> {
        // Before they are shown: one chosen meanwhile is then shown next (`show_drive`).
        let drive = desk.drive();
        if desk.show_folders(link, folders.clone(), self.view_sink(link)) {
            if let Some(linked) = self.links.get_mut(&link) {
                (linked.drive, linked.folders) = (drive, folders);
                if !linked.sees_drive {
                    // Those of before are none of its.
                    linked.opened_told = desk.opened_since(usize::MAX).1;
                }
                linked.sees_drive = true;
            }
            return self.tell_drive(link, desk);
        }
        let gone = folders.into_iter().map(|folder| Tell::NoListing { folder });
        gone.map(|gone| Out::Tell(link, gone)).collect()
    }

    /// Tells `link`'s device what its folders hold.
    fn view_sink(&self, link: u64) -> ViewSink {
        let carry = Arc::clone(&self.carry);
        Box::new(move |found| {
            let told = match found {
                Found::Folder(folder, at, Some(holds)) => {
                    let data = packed(&serde_json::to_vec(holds).unwrap_or_default());
                    let at = told_path(at).unwrap_or_else(|| at.to_string_lossy().into_owned());
                    return listing_parts(folder, &at, &data).for_each(|part| carry(link, part));
                }
                Found::Folder(folder, _, None) => Tell::NoListing {
                    folder: folder.to_owned(),
                },
                Found::All(arranged) => Tell::Listed { arranged },
            };
            carry(link, told);
        })
    }

    /// Shows `link`'s device, which shows the drive, the one there is now when the person here
    /// chose another folder for it since.
    fn show_drive(&mut self, link: u64, desk: &dyn Desk) -> Vec<Out> {
        let now = desk.drive();
        let linked = self.links.get_mut(&link).filter(|linked| linked.sees_drive);
        let Some(linked) = linked.filter(|linked| now.is_some() && linked.drive != now) else {
            return Vec::new();
        };
        // What it searched was the other one, and so is all it was told its folders hold.
        linked.search = None;
        let folders = std::mem::take(&mut linked.folders);
        desk.show_folders(link, Vec::new(), self.view_sink(link));
        self.show_folders(link, folders, desk)
    }

    /// Starts sending `link`'s device the log of `conversation`, or says `session` is not that
    /// one.
    fn follow_log(
        &mut self,
        link: u64,
        session: String,
        conversation: String,
        from: u64,
        desk: &dyn Desk,
    ) -> Vec<Out> {
        let Some(linked) = self.links.get_mut(&link) else {
            return Vec::new();
        };
        let carry = Arc::clone(&self.carry);
        let named = (session.clone(), conversation.clone());
        let sink: LogSink = Box::new(move |from, size, bytes| {
            let log = Tell::Log {
                session: named.0.clone(),
                conversation: named.1.clone(),
                from,
                size,
                data: packed(bytes),
            };
            carry(link, log);
        });
        if desk.log((&session, &conversation), from, link, sink) {
            linked.logs.insert(session);
            return Vec::new();
        }
        let gone = Tell::NoLog {
            session,
            conversation,
        };
        vec![Out::Tell(link, gone)]
    }

    fn unfollow(&mut self, link: u64, session: &str, desk: &dyn Desk) {
        let followed = self
            .links
            .get_mut(&link)
            .is_some_and(|linked| linked.following.remove(session));
        if followed {
            desk.unfollow(session, link);
            self.release(session, desk);
        }
        let logged = self
            .links
            .get_mut(&link)
            .is_some_and(|linked| linked.logs.remove(session));
        if logged {
            desk.leave_log(session, link);
        }
    }

    /// Tells `link`'s device which of the sessions it follows are gone, and stops following
    /// them.
    fn tell_gone(&mut self, link: u64, desk: &dyn Desk) -> Vec<Out> {
        let running: BTreeSet<String> = desk.sessions().into_iter().map(|one| one.id).collect();
        let Some(linked) = self.links.get_mut(&link) else {
            return Vec::new();
        };
        let gone: Vec<String> = linked.following.difference(&running).cloned().collect();
        for session in &gone {
            linked.following.remove(session);
            desk.unfollow(session, link);
            if linked.logs.remove(session) {
                desk.leave_log(session, link);
            }
        }
        gone.into_iter()
            .map(|session| Out::Tell(link, Tell::Gone { session }))
            .collect()
    }

    /// Starts a session and tells `link`'s device which it is, after the list that holds it.
    /// Starts a session, in its folder and with its command, where it says them; once for a
    /// `token`.
    fn start(
        &mut self,
        link: u64,
        (folder, command): (Option<&str>, Option<&str>),
        token: Option<String>,
        desk: &dyn Desk,
    ) -> Vec<Out> {
        let before = token.as_ref().and_then(|token| self.done.of(token));
        let before = before.map(str::to_owned);
        let started = before.is_none();
        let Some(session) = before.or_else(|| desk.start(folder, command)) else {
            let refused = token.map(|token| receipt(link, token, None));
            return refused.into_iter().collect();
        };
        if let Some(token) = token.as_ref().filter(|_| started) {
            self.done.add(token, &session);
        }
        let mut out = self.tell_sessions(link, desk);
        out.push(Out::Tell(link, Tell::Started { session, token }));
        out
    }

    fn watch(&mut self, link: u64, session: String, grid: GridSize, desk: &dyn Desk) -> Vec<Out> {
        self.leave(link, desk);
        desk.fit(&session, Some(grid));
        if let Some(linked) = self.links.get_mut(&link) {
            linked.watching = Some(session);
        }
        self.tell_screen(link, desk)
    }

    fn leave(&mut self, link: u64, desk: &dyn Desk) {
        let Some(linked) = self.links.get_mut(&link) else {
            return;
        };
        linked.screen_told = None;
        if let Some(session) = linked.watching.take() {
            self.release(&session, desk);
        }
    }

    /// The skin's look and the sessions, each when it differs from what `link`'s device was last
    /// told.
    fn tell_sessions(&mut self, link: u64, desk: &dyn Desk) -> Vec<Out> {
        let mut out = self.tell_look(link, desk);
        let mut now = listed(&desk.sessions());
        for row in &mut now {
            desk.describe(row);
        }
        let Some(linked) = self.links.get_mut(&link) else {
            return out;
        };
        if linked.sessions_told.as_ref() != Some(&now) {
            linked.sessions_told = Some(now.clone());
            out.push(Out::Tell(link, Tell::Sessions { sessions: now }));
        }
        out
    }

    /// The skin's look, when it differs from what `link`'s device was last told.
    fn tell_look(&mut self, link: u64, desk: &dyn Desk) -> Vec<Out> {
        let (Some(looks), Some(linked)) = (desk.look(), self.links.get_mut(&link)) else {
            return Vec::new();
        };
        if (linked.look_told.as_ref()).is_some_and(|told| Arc::ptr_eq(told, &looks)) {
            return Vec::new();
        }
        let same = linked.look_told.as_deref() == Some(&*looks);
        linked.look_told = Some(Arc::clone(&looks));
        if same {
            return Vec::new();
        }
        vec![Out::Tell(
            link,
            Tell::Look {
                light: Box::new(looks.light.clone()),
                dark: Box::new(looks.dark.clone()),
                mode: looks.mode,
                moves: looks.moves,
                shader: looks.shader.clone(),
            },
        )]
    }

    /// What changed of the drive for `link`'s device, which shows it: how it looks, its tabs, what a
    /// new session can start with, and the files that were opened.
    fn tell_drive(&mut self, link: u64, desk: &dyn Desk) -> Vec<Out> {
        let mut out = self.tell_drive_look(link, desk);
        out.extend(self.tell_tabs(link, desk));
        out.extend(self.tell_alike(link, desk));
        out.extend(self.tell_starts(link, desk));
        out.extend(self.tell_opened(link, desk));
        out
    }

    /// How this computer's Northroom looks, once it was changed later than `link`'s knows.
    fn tell_alike(&mut self, link: u64, desk: &dyn Desk) -> Option<Out> {
        let linked = self.links.get_mut(&link).filter(|linked| linked.sees_drive);
        let look = linked?.alike.says(desk.wearer()?)?;
        Some(Out::Tell(link, Tell::Alike(look)))
    }

    /// `link`'s computer said how its Northroom looks, or part of its theme.
    fn alike(&mut self, link: u64, said: Alike, desk: &dyn Desk) -> Vec<Out> {
        let Some((linked, wearer)) = self.links.get_mut(&link).zip(desk.wearer()) else {
            return Vec::new();
        };
        let heard = linked.alike.hears(said, wearer);
        if let Some((changed, appearance)) = heard.follow {
            wearer.follow(changed, appearance);
        }
        let say = heard.say.map(|say| Out::Tell(link, Tell::Alike(say)));
        say.into_iter().collect()
    }

    fn tell_starts(&mut self, link: u64, desk: &dyn Desk) -> Vec<Out> {
        let linked = self.links.get_mut(&link).filter(|linked| linked.sees_drive);
        let Some((linked, starts)) = linked.zip(desk.starts()) else {
            return Vec::new();
        };
        let told = linked.starts_told.as_ref();
        if told.is_some_and(|told| Arc::ptr_eq(told, &starts) || *told == starts) {
            return Vec::new();
        }
        linked.starts_told = Some(Arc::clone(&starts));
        let starts = Starts::clone(&starts);
        vec![Out::Tell(link, Tell::Starts { starts })]
    }

    fn tell_opened(&mut self, link: u64, desk: &dyn Desk) -> Vec<Out> {
        let Some(linked) = self.links.get_mut(&link).filter(|linked| linked.sees_drive) else {
            return Vec::new();
        };
        let (opened, count) = desk.opened_since(linked.opened_told);
        linked.opened_told = count;
        let told = |path: PathBuf| {
            let stamp = Stamp::of(&path)?;
            let path = told_path(&path)?;
            Some(Out::Tell(link, Tell::Opened { path, stamp }))
        };
        opened.into_iter().filter_map(told).collect()
    }

    /// How the drive looks, when it differs from what `link`'s device, which shows it, was last
    /// told.
    fn tell_drive_look(&mut self, link: u64, desk: &dyn Desk) -> Vec<Out> {
        let linked = self.links.get_mut(&link).filter(|linked| linked.sees_drive);
        let Some((linked, look)) = linked.zip(desk.drive_look()) else {
            return Vec::new();
        };
        if linked.drive_look_told.as_ref() == Some(&look) {
            return Vec::new();
        }
        linked.drive_look_told = Some(look.clone());
        let mut look = look;
        for widget in &mut look.widgets.pages {
            if let Some(path) = told_path(&widget.path) {
                widget.path = path.into();
            }
        }
        vec![Out::Tell(link, Tell::DriveLook { look })]
    }

    /// The drive's tabs, when they differ from what `link`'s device, which shows it, was last told.
    fn tell_tabs(&mut self, link: u64, desk: &dyn Desk) -> Option<Out> {
        let linked = self.links.get_mut(&link).filter(|linked| linked.sees_drive);
        let (linked, tabs) = linked.zip(desk.tabs())?;
        if linked.tabs_told.as_ref() == Some(&tabs) {
            return None;
        }
        linked.tabs_told = Some(tabs.clone());
        let named = |path: &Path| told_path(path).map(PathBuf::from);
        let tabs = tabs.into_iter().filter_map(|tab| tab.placed(named));
        let tabs = tabs.collect();
        Some(Out::Tell(link, Tell::Tabs { tabs }))
    }

    /// The watched screen, when it differs from what `link`'s device was last told, or that the
    /// session is gone.
    fn tell_screen(&mut self, link: u64, desk: &dyn Desk) -> Vec<Out> {
        let Some(linked) = self.links.get_mut(&link) else {
            return Vec::new();
        };
        let Some(session) = linked.watching.clone() else {
            return Vec::new();
        };
        let Some(screen) = desk.screen(&session) else {
            linked.watching = None;
            linked.screen_told = None;
            return vec![Out::Tell(link, Tell::Gone { session })];
        };
        if linked.screen_told.as_ref() == Some(&screen) {
            return Vec::new();
        }
        linked.screen_told = Some(screen.clone());
        vec![Out::Tell(link, Tell::Screen { session, screen })]
    }

    /// What was said since in the conversation `link`'s device has on screen. While much is still on
    /// its way there, what is said meanwhile waits, and goes in one.
    fn tell_heard(&mut self, link: u64, desk: &dyn Desk) -> Option<Out> {
        let hearing = self.links.get_mut(&link)?.hears.as_mut()?;
        if (self.waits)(link).live > BACKLOG_LEFT_BYTES {
            return None;
        }
        hearing.news(desk).map(|told| Out::Tell(link, told))
    }

    /// Whether a device typed just now into the session it watches: what that does shows in a few
    /// thousandths of a second, and the person waits for it.
    pub fn awaits_echo(&self, now: Instant) -> bool {
        self.links.values().any(|linked| linked.awaits_echo(now))
    }

    /// The watched screens of the devices that `awaits_echo`, where they changed. While much is
    /// still on its way to one, more would only come later: `changes` tells it the last.
    pub fn echoes(&mut self, desk: &dyn Desk, now: Instant) -> Vec<Out> {
        let typed = |(link, linked): (&u64, &Linked)| {
            let soon = linked.awaits_echo(now) && (self.waits)(*link).live <= BACKLOG_LEFT_BYTES;
            soon.then_some(*link)
        };
        let typed: Vec<u64> = self.links.iter().filter_map(typed).collect();
        let mut out = Vec::new();
        for link in typed {
            out.extend(self.tell_screen(link, desk));
        }
        out
    }

    /// What has changed for each paired device since it was last told. Call a few times a
    /// second while any device is connected.
    pub fn changes(&mut self, desk: &dyn Desk) -> Vec<Out> {
        let mut paired: Vec<u64> = self
            .links
            .iter()
            .filter(|(_, linked)| linked.sessions_told.is_some())
            .map(|(link, _)| *link)
            .collect();
        paired.sort_unstable();
        let mut out = self.tell_pages(&paired);
        for link in paired {
            out.extend(self.tell_sessions(link, desk));
            out.extend(self.tell_set(link, desk));
            out.extend(self.show_drive(link, desk));
            out.extend(self.tell_drive(link, desk));
            out.extend(self.tell_screen(link, desk));
            out.extend(self.tell_heard(link, desk));
            out.extend(self.tell_gone(link, desk));
            self.catch_up(link, desk, Instant::now());
            out.extend(self.tell_live(link));
            let linked = self.links.get_mut(&link);
            let search = linked.and_then(|linked| linked.search.as_mut());
            let grew = search.filter(|search| search.walk.grew_since(search.ranked));
            out.extend(grew.map(|search| Out::Tell(link, search.answer())));
        }
        out
    }

    /// Which of the pages that the devices of `links` type in someone else changed. A device can
    /// have two links for a while, as when it changed networks: each is told, since only one of
    /// them still reaches it.
    fn tell_pages(&mut self, links: &[u64]) -> Vec<Out> {
        let mut devices: BTreeMap<Key, Vec<u64>> = BTreeMap::new();
        for link in links {
            devices
                .entry(self.links[link].peer)
                .or_default()
                .push(*link);
        }
        let mut out = Vec::new();
        for (device, links) in devices {
            for file in self.pages.changed(&device) {
                let told =
                    |link: &u64| Out::Tell(*link, Tell::BlocksChanged { file: file.clone() });
                out.extend(links.iter().map(told));
            }
        }
        out
    }

    /// What changed for the live pages `link`'s device runs.
    fn tell_live(&mut self, link: u64) -> Vec<Out> {
        let Some(linked) = self.links.get_mut(&link) else {
            return Vec::new();
        };
        linked
            .live
            .changes()
            .into_iter()
            .map(|told| Out::Tell(link, told))
            .collect()
    }

    /// Keeps where `link`'s device takes notices: at the token and key of `at`, or nowhere.
    fn notify(&mut self, link: u64, at: Option<(String, String)>, sandbox: bool) -> Vec<Out> {
        let Some(peer) = self.links.get(&link).map(|linked| linked.peer) else {
            return Vec::new();
        };
        let notify = at.and_then(|(token, key)| Notify::read(&token, sandbox, &key));
        let on = notify.is_some();
        // A link through the computer's own socket is no device, and nothing is kept for it.
        let kept = self.devices.is_paired(&peer) && self.devices.notify(&peer, notify).is_ok();
        vec![Out::Tell(link, Tell::Notifying { on: on && kept })]
    }

    /// Whether any paired device takes notices, so `notices` is worth calling.
    pub fn takes_notices(&self) -> bool {
        self.devices
            .list()
            .iter()
            .any(|device| device.notify.is_some())
    }

    /// The paired devices that take notices, and whether each is connected. A connected one
    /// shows the sessions itself.
    fn takers(&self) -> Vec<Taker> {
        let here: Vec<String> = self
            .links
            .values()
            .filter(|linked| linked.paired)
            .map(|linked| key_hex(&linked.peer))
            .collect();
        let taker = |device: &crate::remote::devices::Device| {
            Some(Taker {
                device: device.key.clone(),
                at: device.notify.clone()?,
                here: here.contains(&device.key),
            })
        };
        self.devices.list().iter().filter_map(taker).collect()
    }

    /// A notice for each device that is away, of each session that has come to wait for the
    /// person and still does after a moment: it needs them, or it finished with nobody
    /// watching. Call it about once a second, connected or not.
    pub fn notices(&mut self, desk: &dyn Desk, now: Instant) -> Vec<Notice> {
        let running: Vec<Running> = sessions::grouped(&desk.sessions())
            .into_iter()
            .flat_map(|(_, group)| group)
            .cloned()
            .collect();
        let takers = self.takers();
        self.told.look(&running, &takers, now)
    }

    /// Forgets the address `token`: nothing takes notices there any more.
    pub fn forget_token(&mut self, token: &str) {
        let _ = self.devices.forget_token(token);
    }

    /// Whether any device is connected, so `changes` is worth calling.
    pub fn is_linked(&self) -> bool {
        !self.links.is_empty()
    }
}

#[cfg(test)]
mod tests;
