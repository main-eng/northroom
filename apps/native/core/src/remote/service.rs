//! What this computer answers a device: who may stay, and what each message does to the
//! sessions. It works on a `Desk` (the running terminals) and returns what to send, so the rules
//! are checked without a network or a terminal.

use crate::deck::Origin;
use crate::remote::blocks::{PageFiles, Sent, Unread};
use crate::remote::change::{run_named, CellAt, Change, Field, Why};
use crate::remote::charts::Drawn as ChartDrawn;
use crate::remote::colours::{self, Budget, Colours, Grounds};
use crate::remote::devices::{key_hex, Devices, Key, Notify};
use crate::remote::live::{Fetch, Live};
use crate::remote::notice::{Notice, Taker, Told};
use crate::remote::pages::{normalize_width, Drawn, Pages};
use crate::remote::pairing::Offer;
use crate::remote::protocol::{
    parse_ask, parse_key, Ask, Given, Listing, Piece, Pressed, Refusal, SentPart, Session, Stamp,
    Tell, Wrote,
};
use crate::remote::screen::Screen;
use crate::remote::tables::{self, Head, Row, ROWS_MOST};
use crate::sessions::history::{Part, Which};
use crate::sessions::{self, Running};
use crate::terminal::cells::GridSize;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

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

    fn describe(&self, _session: &mut Session) {}
    /// The skin's look for a device's light and dark looks (`Tell::Look`); `None` sends none.
    fn look(&self) -> Option<super::protocol::Looks> {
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
    fn start(&self, folder: Option<&str>) -> Option<String>;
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
    /// The sheets `file` is shown as; `None` when it is not shown as a table or can't be read.
    fn table(&self, file: &str) -> Option<Vec<Head>>;
    /// Up to `count` rows of sheet `sheet` of `file` from row `from`; `None` as for `table`.
    fn rows(&self, file: &str, sheet: usize, from: usize, count: usize) -> Option<Vec<Row>>;
    /// `file`'s pages; `None` when it is not shown as pages or can't be read as them.
    fn pages(&self, file: &str) -> Option<Pages>;
    /// What page `page` of `file` draws laid out `width` points wide; `None` as for `pages`.
    fn marks(&self, file: &str, page: usize, width: f64) -> Option<Vec<Drawn>>;
    fn press(&self, session: &str, pressed: Pressed);
    /// Hands `sink` what brings a fresh terminal to `session`'s state now, then each piece of
    /// its output as it is written, until `follower` unfollows. False when it is not running.
    fn follow(&self, session: &str, follower: u64, sink: Sink) -> bool;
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
    fn write(&self, file: &str, from: u64, bytes: &[u8], ends: Option<Ends>) -> Option<Wrote>;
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
}

/// The last piece of a write: what the file was when the device last saw it, if it says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ends {
    pub was: Option<Stamp>,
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

/// The most bytes of a session's output one `output` message carries.
const OUTPUT_MOST_BYTES: usize = 256 * 1024;

/// A file in transit belongs to a single paired link. It enters the drive
/// as one new, numbered file only after the last contiguous chunk arrives.
#[derive(Default)]
struct Upload {
    name: String,
    bytes: Vec<u8>,
}

impl Upload {
    fn append(
        &mut self,
        name: String,
        from: usize,
        data: &str,
        last: bool,
        desk: &dyn Desk,
    ) -> Option<String> {
        if from == 0 {
            *self = Self::default();
            if !valid_filename(&name) {
                return None;
            }
            self.name = name.clone();
        }
        if self.name.is_empty() || name != self.name || self.bytes.len() != from {
            return None;
        }
        let chunk = crate::remote::bytes::read(data)?;
        if chunk.len() > 1024 * 1024 || from + chunk.len() > 20 * 1024 * 1024 {
            return None;
        }
        self.bytes.extend(chunk);
        if !last {
            return Some(String::new());
        }
        let done = std::mem::take(self);
        desk.import(&done.name, &done.bytes)
    }
}

fn valid_filename(name: &str) -> bool {
    !name.trim().is_empty()
        && name.len() <= 240
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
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

/// One connected device.
struct Linked {
    peer: Key,
    paired: bool,
    /// The session it watches.
    watching: Option<String>,
    /// The sessions it follows as another computer's terminals.
    following: BTreeSet<String>,
    /// What it was last told, so only changes are sent.
    sessions_told: Option<Vec<Session>>,
    /// The skin's look the device was last told (`Tell::Look`).
    look_told: Option<super::protocol::Looks>,
    upload: Upload,
    screen_told: Option<Screen>,
    /// The HTML files it runs as live pages.
    live: Live,
}

/// This computer's side of every link.
pub struct Service {
    /// This computer's name, as devices show it.
    host: String,
    has_bridge: bool,
    devices: Devices,
    offer: Option<Offer>,
    links: HashMap<u64, Linked>,
    carry: Carry,
    /// What each session was doing when notices were last looked for (`notices`); `None`
    /// until the first look, which tells of nothing.
    told: Told,
    /// The pages each device types in, by its key, so a link that comes back finds them.
    pages: crate::remote::blocks::Pages,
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
        Some(Piece { size, bytes }) => Tell::Bytes {
            file,
            picture,
            from,
            size,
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
    match desk.history(&session, window) {
        Some(Said {
            conversation,
            from,
            total,
            parts,
        }) => Tell::History {
            session,
            conversation,
            from,
            total,
            parts: told(parts, grounds.as_ref()),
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
        return parts.into_iter().map(SentPart::from).collect();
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
            SentPart { part, code }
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

/// A piece of the 3D model `file` made ready for a device to draw, or that it has none.
fn scene_piece(file: String, from: u64, length: usize, desk: &dyn Desk) -> Tell {
    match desk.scene(&file, from, length.min(READ_MOST_BYTES)) {
        Some(Piece { size, bytes }) => Tell::Scene {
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

fn refused(link: u64, why: Refusal) -> Vec<Out> {
    vec![Out::Tell(link, Tell::Refused { why }), Out::Close(link)]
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
            links: HashMap::new(),
            carry: Arc::new(|_, _| {}),
            told: Told::default(),
            pages: crate::remote::blocks::Pages::default(),
        }
    }

    /// Sends followed sessions' output through `carry` from now on.
    pub fn carried_by(&mut self, carry: Carry) {
        self.carry = carry;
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

    /// Forgets the device with `key` and ends its links.
    pub fn forget(&mut self, key: &Key, desk: &dyn Desk) -> std::io::Result<Vec<Out>> {
        self.devices.forget(key)?;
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
        Ok(ended.into_iter().map(Out::Close).collect())
    }

    /// The device with key `peer` connected on `link`.
    pub fn opened(&mut self, link: u64, peer: Key) {
        let paired = self.devices.is_paired(&peer);
        self.links.insert(
            link,
            Linked {
                peer,
                paired,
                watching: None,
                following: BTreeSet::new(),
                sessions_told: None,
                look_told: None,
                upload: Upload::default(),
                screen_told: None,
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
                watching: None,
                following: BTreeSet::new(),
                sessions_told: None,
                look_told: None,
                upload: Upload::default(),
                screen_told: None,
                live: Live::default(),
            },
        );
    }

    /// `link` ended. A terminal its device watched gets its own size back.
    pub fn closed(&mut self, link: u64, desk: &dyn Desk) {
        let Some(linked) = self.links.remove(&link) else {
            return;
        };
        for session in &linked.following {
            desk.unfollow(session, link);
        }
        for session in linked.watching.iter().chain(&linked.following) {
            self.release(session, desk);
        }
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
            (Some(Ask::Pair { code, name }), _) => self.pair(link, &code, &name, now),
            (Some(_), false) => refused(link, Refusal::NotPaired),
            (Some(ask), true) => self.answer(link, ask, desk),
        }
    }

    /// Pairs `link`'s device when `code` is the one on screen. The code works once.
    fn pair(&mut self, link: u64, code: &str, name: &str, now: Instant) -> Vec<Out> {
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
        linked.paired = true;
        self.offer = None;
        vec![Out::Tell(link, self.welcome())]
    }

    fn welcome(&self) -> Tell {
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
            } => {
                let value = self
                    .links
                    .get_mut(&link)
                    .and_then(|linked| linked.upload.append(name, from, &data, last, desk));
                vec![receipt(link, token, value)]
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
            Ask::Hello => {
                let mut out = vec![Out::Tell(link, self.welcome())];
                out.extend(self.tell_sessions(link, desk));
                out
            }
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
            Ask::Start { folder } => self.start(link, folder.as_deref(), desk),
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
                if self.follows(link, &session) {
                    desk.fit(&session, Some(normalize_grid(columns, lines)));
                }
                Vec::new()
            }
            Ask::Unfollow { session } => {
                self.unfollow(link, &session, desk);
                Vec::new()
            }
            Ask::Input { session, data } => {
                if let Some(bytes) = crate::remote::bytes::read(&data) {
                    desk.input(&session, &bytes);
                }
                Vec::new()
            }
            Ask::Write {
                file,
                from,
                data,
                last,
                was,
            } => {
                let ends = last.then_some(Ends { was });
                let taken = crate::remote::bytes::read(&data)
                    .and_then(|bytes| desk.write(&file, from, &bytes, ends));
                let told = match taken {
                    Some(Wrote::More) => return Vec::new(),
                    Some(Wrote::Done(Stamp { size, changed })) => Tell::Written {
                        file,
                        size,
                        changed,
                    },
                    Some(Wrote::Kept(Stamp { size, changed })) => Tell::Kept {
                        file,
                        size,
                        changed,
                    },
                    None => Tell::NoFile {
                        file,
                        picture: None,
                    },
                };
                vec![Out::Tell(link, told)]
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
            Ask::Model { file } => vec![Out::Tell(link, modelled(file, desk))],
            Ask::Scene { file, from, length } => {
                vec![Out::Tell(link, scene_piece(file, from, length, desk))]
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
        let Some(linked) = self.links.get_mut(&link) else {
            return Vec::new();
        };
        desk.fit(&session, Some(grid));
        let (carry, named) = (Arc::clone(&self.carry), session.clone());
        let sink: Sink = Box::new(move |bytes| {
            for piece in bytes.chunks(OUTPUT_MOST_BYTES) {
                let output = Tell::Output {
                    session: named.clone(),
                    data: crate::remote::bytes::written(piece),
                };
                carry(link, output);
            }
        });
        if desk.follow(&session, link, sink) {
            linked.following.insert(session);
            return Vec::new();
        }
        self.release(&session, desk);
        vec![Out::Tell(link, Tell::Gone { session })]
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
        }
        gone.into_iter()
            .map(|session| Out::Tell(link, Tell::Gone { session }))
            .collect()
    }

    /// Starts a session and tells `link`'s device which it is, after the list that holds it.
    fn start(&mut self, link: u64, folder: Option<&str>, desk: &dyn Desk) -> Vec<Out> {
        let Some(session) = desk.start(folder) else {
            return Vec::new();
        };
        let mut out = self.tell_sessions(link, desk);
        out.push(Out::Tell(link, Tell::Started { session }));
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
        if linked.look_told.as_ref() == Some(&looks) {
            return Vec::new();
        }
        linked.look_told = Some(looks.clone());
        vec![Out::Tell(
            link,
            Tell::Look {
                light: Box::new(looks.light),
                dark: Box::new(looks.dark),
            },
        )]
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
        let mut out = Vec::new();
        for link in paired {
            out.extend(self.tell_sessions(link, desk));
            out.extend(self.tell_screen(link, desk));
            out.extend(self.tell_gone(link, desk));
            out.extend(self.tell_live(link));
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
