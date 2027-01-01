//! The messages a phone and this computer exchange, each one JSON object with a `type`. They are
//! an outside contract (`docs/phone-link.md`): other people's devices speak them too, so a
//! change an older device can't read takes the link's next protocol number
//! (`northroom_link::PROTOCOL`).

use crate::columns::{read_tabs, DriveLook, SharedTab};
use crate::remote::alike::Alike;
use crate::remote::blocks::{Landed, Shown, Step};
use crate::remote::change::{Field, Why};
use crate::remote::colours::{Colours, Grounds};
use crate::remote::diagrams::{Paper, Sketch};
use crate::remote::pages::Drawn;
use crate::remote::screen::Screen;
use crate::remote::set::Set;
use crate::remote::tables::{Head, Row};
use crate::sessions::history::{with_names, Part, Voice};
use crate::sessions::starts::Starts;
use crate::sessions::Running;
use crate::terminal::activity::{Activity, Asked};
use crate::terminal::input::Key;
use crate::workspace::{Entry, EntryKind};
use northroom_link::Lane;
use serde::{Deserialize, Serialize};
use std::path::{Path, MAIN_SEPARATOR};

/// What a device asks.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Ask {
    /// Pair this device, proving it read the code this computer showed. `name` is what the
    /// person will see the device listed as.
    Pair {
        code: String,
        name: String,
    },
    /// A paired device has connected and wants the sessions.
    Hello,
    Resolve {
        token: String,
        session: Option<String>,
        path: String,
    },
    Compose {
        token: String,
        program: String,
        folder: Option<String>,
    },
    Message {
        token: String,
        session: String,
        bridge: String,
        text: String,
        files: Vec<String>,
    },
    Upload {
        token: String,
        name: String,
        from: usize,
        data: String,
        last: bool,
        /// Keep the file beside the conversations and not in the drive: the receipt's `value`
        /// is then its path, for an `order` to name. Only for a computer whose `can` lists
        /// `order`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        beside: bool,
    },
    Decide {
        session: String,
        token: String,
        allow: bool,
    },
    /// Answer what `session`'s agent asks, as its row's `asked` named `token` showed it: with
    /// one of its choices, or with an answer to each of its questions. Answered with a
    /// `receipt`. Only of a computer whose `can` lists `answer`.
    Answer {
        session: String,
        token: String,
        #[serde(flatten)]
        given: Given,
    },
    /// Show `session`'s terminal, fitted to a grid of this size, until another `watch` or a
    /// `leave`.
    Watch {
        session: String,
        columns: usize,
        lines: usize,
    },
    /// Stop watching.
    Leave,
    /// Read up to `length` bytes of `file` starting at byte `from`, or of the picture numbered
    /// `picture` on its pages; picture 0 of a file that is itself a picture is that picture
    /// small (`remote::pictures`). Answered with `bytes`, or `no-file` when it can't be read.
    Read {
        file: String,
        #[serde(default)]
        picture: Option<usize>,
        #[serde(default)]
        from: u64,
        length: usize,
    },
    /// Whether there is a file or folder at `path`. Answered with `found`, or `not-found`. Only of
    /// a computer whose `can` lists `folders`.
    Find {
        path: String,
    },
    /// The files and folders of the drive that match `words` best, by their names: the drive is
    /// walked for the first, and again after `search-over`. `hidden` is whether those whose names
    /// start with a dot are looked at. Answered with `matches`, and again as more is found, until
    /// the next. Only of a computer whose `can` lists `folders`.
    Search {
        words: String,
        hidden: bool,
    },
    SearchOver,
    /// How the work in the folder `session` started in is checked (`gap::find`). Answered with
    /// `checks`. Only of a computer whose `can` lists `folders`.
    Checks {
        session: String,
    },
    /// The sheets `file` is shown as. Answered with `table`, or `no-table` when it is not a
    /// kind shown as a table or can't be read as one.
    Table {
        file: String,
    },
    /// Up to `count` rows of sheet `sheet` of `file` from row `from` (the first is 0). Answered
    /// with `rows`, or `no-table`.
    Rows {
        file: String,
        sheet: usize,
        from: usize,
        count: usize,
    },
    /// How many pages `file` has and their size. Answered with `pages`, or `no-pages` when it
    /// is not a kind shown as pages or can't be read as one.
    Pages {
        file: String,
    },
    /// What page `page` of `file` (the first is 0) draws when laid out `width` points wide.
    /// Answered with `marks`, or `no-pages`.
    Page {
        file: String,
        page: usize,
        width: f64,
    },
    /// Make a terminal and start its session, in `folder` or at the top of the drive when it
    /// names none. Answered with `started`. A folder is named only to a computer that says it
    /// takes one (`welcome`'s `can` lists `start-in`). By its path, with a `command` the session
    /// starts with, and with a `token`, only to one whose `can` lists `folders`: said again under
    /// the same one it is answered and none is started again, and one that could not be started
    /// is answered with a `receipt`.
    Start {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        folder: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        command: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<String>,
    },
    /// The device shows `session` to its person: one that finished no longer waits to be seen.
    /// Only for a computer whose `can` lists `folders`.
    Seen {
        session: String,
    },
    /// Type `text` into `session`, as a paste.
    Type {
        session: String,
        text: String,
    },
    /// Type `text` into `session` as keys pressed one after another, not as a paste.
    Keys {
        session: String,
        text: String,
    },
    /// List what is in `folder`, or at the top of the drive when it names none. Answered with
    /// `folder`, or `no-folder` when it is not there.
    List {
        #[serde(default)]
        folder: Option<String>,
    },
    /// Press one key in `session`: `enter`, `escape`, `tab`, `backspace`, `up`, `down`, `left`,
    /// `right` or `interrupt` (Control-C).
    Press {
        session: String,
        key: String,
    },
    /// Move through `session`'s earlier output by `lines`, towards older output when positive,
    /// as the wheel does on this computer.
    Scroll {
        session: String,
        lines: i32,
    },
    /// Follow `session` as another computer's own terminal shows it: fit it to `columns` by
    /// `lines`, then send its output as `output`, first what brings a fresh terminal of that
    /// size to its state now and from then on each piece as the session writes it. A device
    /// may follow several sessions at once.
    Follow {
        session: String,
        columns: usize,
        lines: usize,
    },
    /// Fit a followed `session` to `columns` by `lines`, as the terminal showing it now is.
    Fit {
        session: String,
        columns: usize,
        lines: usize,
    },
    /// Stop following `session`. It keeps running.
    Unfollow {
        session: String,
    },
    /// Send `session` the bytes `data` carries as base64, as if typed at its terminal.
    Input {
        session: String,
        data: String,
    },
    /// Follow the log of `conversation`, the one `session` is (its row's `bridge`), from byte
    /// `from`: answered with `log` messages for what it holds from there on and, from then on,
    /// for what is added to it, or with `no-log` when the session is not that conversation. One
    /// at a time for a session. This and `log-taken` are only for a computer whose `can` lists
    /// `log`.
    Log {
        session: String,
        conversation: String,
        #[serde(default)]
        from: u64,
    },
    /// This device has `session`'s log up to byte `upto`: more of it may come.
    LogTaken {
        session: String,
        upto: u64,
    },
    /// Order the bridge that runs `session`, when it is still `conversation`, by the `line` it
    /// reads from its terminal (`northroom_bridge::order`). Answered with a `receipt`. Said
    /// again under the same `token`, on this link or a later one, it is answered and not done
    /// again. Only for a computer whose `can` lists `order`.
    Order {
        token: String,
        session: String,
        conversation: String,
        line: String,
    },
    /// Call the agent whose voice `session`'s conversation offers (`Tell::History`), when it is
    /// still `conversation`. `offer` is what the device connects by (SDP), and `token` names the
    /// call. Answered with a `receipt`, then as the conversation's `voice` says. The sound goes
    /// between the device and the agent's maker. Said again under the same `token`, it is answered
    /// and not done again. This and `hang-up` are only for a computer whose `can` lists `call`.
    Call {
        token: String,
        session: String,
        conversation: String,
        offer: String,
    },
    /// End the call `token` names. It is over once the conversation's `voice` says so.
    HangUp {
        token: String,
        session: String,
        conversation: String,
    },
    /// Write `data` (base64) into `file`, a file a `list` gave, from byte `from`; the pieces
    /// come in order from byte 0, and the file takes them all at once after the piece marked
    /// `last`, which is answered with `written`. With `was` on that piece, the file takes them
    /// only while its size and time are still those: written by someone else since, it is
    /// left as it is and the answer is `kept`. A piece that can't be taken is answered with
    /// `no-file`, and the file is left as it was. Only for a computer whose `can` lists
    /// `write`.
    Write {
        file: String,
        #[serde(default)]
        from: u64,
        data: String,
        #[serde(default)]
        last: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        was: Option<Stamp>,
        /// The file is a new one, by its path: one that is there by now is left as it is, and the
        /// answer is `kept`. Only for a computer whose `can` lists `folders`.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        new: bool,
    },
    /// The folders of this computer the device has in view, each by its path, or by an empty name
    /// for the drive itself; they replace the ones named before. Answered with a `listing` for
    /// each, or `no-listing` when it is not there, and again whenever what it holds changes. This
    /// and `arrange` are only for a computer whose `can` lists `folders`; so is a `read` or a
    /// `write` that names its `file` by its path, from the root (`/`).
    Folders {
        folders: Vec<String>,
    },
    /// Make this change to the drive. Answered with a `receipt`, whose `value` is why not when it
    /// was not made. Said again under the same `token`, it is answered and not made again.
    Arrange {
        token: String,
        #[serde(flatten)]
        change: Arrange,
    },
    /// Make the drive look so, all of it: how its Home is laid out, the files named by their
    /// paths, and the icons chosen for its files, named from the drive down. Answered with
    /// `drive-look` and then a `receipt`. Only for a computer whose `can` lists `folders`.
    DriveLook {
        token: String,
        #[serde(flatten)]
        look: DriveLook,
    },
    /// The drive's tabs were `was` when this computer and the one that asks last had the same, and
    /// are `now` there: do the same to the row here (`columns::merge`), its files named by their
    /// paths. Answered with `tabs` and then a `receipt`. Only for a computer whose `can` lists
    /// `tabs`.
    Tabs {
        token: String,
        #[serde(deserialize_with = "read_tabs")]
        was: Vec<SharedTab>,
        #[serde(deserialize_with = "read_tabs")]
        now: Vec<SharedTab>,
    },
    /// How the person's Northroom looks on the computer that asks, or part of the theme it has on
    /// (`remote::alike`): both computers show the look that was changed last. Answered with an
    /// `alike` while a theme is on its way. Only for a computer whose `can` lists `folders`.
    Alike(Alike),
    /// The person's devices as the one that asks knows them (`remote::set`). Answered with `set`,
    /// now and whenever it changes here. Only for a computer whose `can` lists `set`.
    Set(Set),
    /// The next conversation of `agent`, by its id in the registry, starts with `option` set to
    /// `value`. Answered with `starts`. Only for a computer whose `can` lists `folders`.
    StartsWith {
        agent: String,
        option: String,
        value: String,
    },
    /// End `session`: its shell ends, as when the person ends it at this computer. Only for a
    /// computer that says it can (`welcome`'s `can` lists `end`).
    End {
        session: String,
    },
    /// What the cell at `row`, `column` of sheet `sheet` of `file` is typed over. Answered
    /// with `cell`. This and the asks below are only for a computer whose `can` lists
    /// `change`.
    Cell {
        file: String,
        sheet: usize,
        row: usize,
        column: usize,
    },
    /// Make that cell say `text`. Answered with `changed` or `unchanged`, as every ask that
    /// changes a file is.
    SetCell {
        file: String,
        sheet: usize,
        row: usize,
        column: usize,
        text: String,
    },
    /// What the run `run` of `file` says, a run a `marks` named on its words. Answered with
    /// `run`.
    Run {
        file: String,
        run: String,
    },
    /// Make that run say `text`.
    SetRun {
        file: String,
        run: String,
        text: String,
    },
    /// Make field `field` of page `page` of the PDF `file` hold `text`, or be ticked or not as
    /// `checked` says: a field a `marks` listed.
    SetField {
        file: String,
        page: usize,
        field: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        checked: Option<bool>,
    },
    /// The text `file` holds though it is not text: what a sound, a font or a film says of
    /// itself, a model's notes, an Apple document's words. Answered with `held`.
    Held {
        file: String,
    },
    /// Make `file` hold `text` in that text's place, the rest of the file as it was.
    SetHeld {
        file: String,
        text: String,
    },
    /// Turn the picture or film `file` a quarter turn, clockwise or not.
    Turn {
        file: String,
        #[serde(default)]
        clockwise: bool,
    },
    /// What was said in `session`, as its agent's own history tells it: up to `count` parts
    /// from part `from` on, else the ones just before part `before`, else the newest. Answered
    /// with `history`, or `no-history` when the session has none that can be read, which leaves
    /// its terminal to show. Only for a computer whose `can` lists `history`. With `agent`, the
    /// log of an agent the session's agent started, by its id (ADR-0023), which is kept no more
    /// (ADR-0026): always answered with `no-history`.
    History {
        session: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<usize>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<usize>,
        count: usize,
        /// What the device draws code on: each part's code blocks come in their colours
        /// (`remote::colours`). Only for a computer whose `can` lists `colours`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grounds: Option<Grounds>,
    },
    /// Say what was said in `session` as `history` does, its newest `count` parts or the ones from
    /// part `from` on, and from then on say each time what is new: the last part once it has grown,
    /// and those after it. For the conversation on a device's screen, one at a time: it takes the
    /// place of the one heard before, and with no `session` none is heard any more. Only for a
    /// computer whose `can` lists `hear`.
    Hear {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<usize>,
        #[serde(default)]
        count: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grounds: Option<Grounds>,
    },
    /// Send this device a notice, while it is not connected, when a session comes to need the
    /// person or finishes: to `token`, the address its maker gave it, sealed with `key`. With
    /// no `token` it takes none from now on. Answered with `notifying`.
    Notify {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        token: Option<String>,
        #[serde(default)]
        sandbox: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
    },
    /// Run the HTML file `file`, a file a `list` gave, as a live page whose web view is on the
    /// device (`remote::live`). Answered with `live`, or `no-live` when it is no HTML file of
    /// the drive. Only for a computer whose `can` lists `live`.
    Live {
        file: String,
    },
    /// A request the web view of live page `live` made, numbered by the device: its `url` and
    /// its `Range` header, if any. Answered with `fetched`.
    Fetch {
        live: String,
        request: u64,
        url: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        range: Option<String>,
    },
    /// The rest of the body a `fetched` began, from byte `from`. Answered with `fetched`.
    FetchMore {
        live: String,
        request: u64,
        from: u64,
    },
    /// The device closed live page `live`.
    CloseLive {
        live: String,
    },
    /// The page (Markdown) `file` as blocks to type in where they are laid out
    /// (`remote::blocks`). With `revision`, the revision the device has: the blocks are left
    /// out when the page is as it was then. Answered with `blocks`, or `no-blocks` when it is no
    /// page of the drive that may be typed in. This and the two asks below are only for a
    /// computer whose `can` lists `blocks`.
    Blocks {
        file: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        revision: Option<u64>,
        /// What the device draws code on: the page's code blocks come in their colours from
        /// then on (`remote::colours`). Only for a computer whose `can` lists `colours`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grounds: Option<Grounds>,
    },
    /// Batch `batch` of the steps typed in the page `file`, numbered by the device from 1.
    /// Answered with `blocks`.
    EditBlocks {
        file: String,
        batch: u64,
        steps: Vec<Step>,
    },
    /// The device left the page `file`.
    CloseBlocks {
        file: String,
    },
    /// Whether `file` is text with a view of its own (an HTML page, an SVG, delimited text, a
    /// 3D model written as text, contacts and events), which the device may show as its source,
    /// read with `read` and written with `write`, as View ▸ Show Source does on the computer.
    /// Answered with `source` or `no-source`. Only for a computer whose `can` lists `source`.
    Source {
        file: String,
    },
    /// `file`, a source file the device shows as its text, in its colours on `grounds`, what the
    /// device draws it on in its light and dark looks (`remote::colours`). Answered with
    /// `colours`, or `no-colours` for a kind the computer colours no text of. Only for a
    /// computer whose `can` lists `colours`.
    Colours {
        file: String,
        grounds: Grounds,
    },
    /// Chart `chart` of sheet `sheet` of `file`, a chart its `table` placed, laid out `width` ×
    /// `height` points (`remote::charts`), its data in their colours on `grounds`, what the
    /// device draws the sheet on. Answered with `chart`, or `no-chart`. Only for a computer
    /// whose `can` lists `charts`.
    Chart {
        file: String,
        sheet: usize,
        chart: usize,
        width: f64,
        height: f64,
        grounds: Grounds,
    },
    /// The Mermaid diagram `source`, wherever the device read it, drawn on what the device draws it
    /// on in its light and dark looks (`remote::diagrams`). Answered with `diagram` or
    /// `no-diagram`, by `token`. Only for a computer whose `can` lists `diagrams`.
    Diagram {
        token: String,
        source: String,
        light: Paper,
        dark: Paper,
    },
    /// Whether `file` is a 3D model, and its still (`model_still`). Answered with `model`, or
    /// `no-model`. Only for a computer whose `can` lists `models`.
    Model {
        file: String,
    },
    /// Up to `length` bytes from byte `from` of the 3D model `file` made ready for the device to
    /// draw itself (`model::sent`). Answered with `scene`, or `no-scene` when it is no model or
    /// cannot be drawn. Only for a computer whose `can` lists `models`.
    Scene {
        file: String,
        #[serde(default)]
        from: u64,
        length: usize,
    },
    /// Up to `length` bytes from byte `from` of what the last `look` calls `name`: a picture, a
    /// depth, the scene's shader or a face (`remote::dress`). Answered with `art`, or `no-art`
    /// when the theme in use no longer has it.
    Art {
        name: String,
        #[serde(default)]
        from: u64,
        length: usize,
    },
}

/// A change to the drive that says nothing of what a file holds, by paths from the root.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(tag = "change", rename_all = "kebab-case")]
pub enum Arrange {
    MakeFolder {
        path: String,
    },
    /// Move or rename; nothing that is at `to` is replaced.
    Move {
        path: String,
        to: String,
    },
    /// Copy what is at `path`, a folder with all in it; one that finds `to` taken gets a number.
    Copy {
        path: String,
        to: String,
    },
    /// Write these into one archive beside the first. The answer does not wait for it: it is
    /// listed once it is whole.
    Compress {
        paths: Vec<String>,
    },
    /// To that computer's trash: the file only while it is as it `was`, when that is said.
    Trash {
        path: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        was: Option<Stamp>,
    },
    /// Puts what a `trash` last took from `path` back, at `to`.
    Restore {
        path: String,
        to: String,
    },
}

/// How a device answers what a session's agent asks (`answer`): one choice, or an answer to
/// each question, and never both.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(try_from = "GivenFields", into = "GivenFields")]
pub enum Given {
    /// The choice at this place among those `asked` listed, from 0.
    Choice(usize),
    /// An answer to each question `asked` listed, in their order.
    Answers(Vec<Answered>),
}

/// One answer a device gives a question: the answers it offers that were picked, by their
/// places from 0, and the person's own words. Neither, for a question passed over.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Answered {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub picks: Vec<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
}

/// `Given` as it is written in an `answer`.
#[derive(Clone, Debug, Deserialize, Serialize)]
struct GivenFields {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    choice: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    answers: Option<Vec<Answered>>,
}

/// Why an `answer` can't be read: it gives no choice and no answers, or both.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotOneAnswer;

impl std::fmt::Display for NotOneAnswer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("an answer gives one choice or the answers to the questions")
    }
}

impl TryFrom<GivenFields> for Given {
    type Error = NotOneAnswer;

    fn try_from(fields: GivenFields) -> Result<Self, Self::Error> {
        match (fields.choice, fields.answers) {
            (Some(choice), None) => Ok(Self::Choice(choice)),
            (None, Some(answers)) => Ok(Self::Answers(answers)),
            (Some(_), Some(_)) | (None, None) => Err(NotOneAnswer),
        }
    }
}

impl From<Given> for GivenFields {
    fn from(given: Given) -> Self {
        match given {
            Given::Choice(choice) => Self {
                choice: Some(choice),
                answers: None,
            },
            Given::Answers(answers) => Self {
                choice: None,
                answers: Some(answers),
            },
        }
    }
}

/// The messages this computer takes that the first devices did not know (`Tell::Welcome`).
/// `compose` is last: a computer with no bridge takes all but it.
pub const CAN: &[&str] = &[
    "end", "start-in", "write", "change", "notify", "history", "decide", "message", "upload", LIVE,
    "resolve", "answer", "blocks", "source", "colours", "charts", "diagrams", "models", "log",
    "order", LANES, FOLDERS, "hear", CHANGES, "call", SET, OUTPUT, TABS, "compose",
];

/// That a computer says when a page a device has open changed (`Tell::BlocksChanged`), so the
/// device need not ask.
const CHANGES: &str = "blocks-changed";

/// That a computer takes a link's lanes (`northroom_link::Client::open_lanes`).
pub const LANES: &str = "lanes";

/// That a computer takes a lane for what terminals write, beside those (`Lane::Output`).
pub const OUTPUT: &str = "output";

/// That a computer shows its drive to another: the folders in view are listed as they change,
/// files are read and written by their paths, and the drive is arranged (`folders`, `arrange`).
pub const FOLDERS: &str = "folders";

/// That the tabs of a computer's drive are the same on every computer that shows it
/// (`columns::shared`).
pub const TABS: &str = "tabs";

/// That a computer runs the HTML files of its drive as live pages (`remote::live`).
pub const LIVE: &str = "live";

/// That a computer keeps the person's devices as one set (`remote::set`).
pub const SET: &str = "set";

/// The block list a device's web view compiles for a live page (WebKit content rule format),
/// and the name its compiled copy is kept under.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LiveRules {
    pub name: &'static str,
    pub list: &'static str,
}

/// What a live page's web view may do without the person: play video or sound, open windows,
/// take the whole screen, send media to another device (`page::host::Web`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct LiveWeb {
    pub video: bool,
    pub sound: bool,
    pub windows: bool,
    pub fullscreen: bool,
    pub airplay: bool,
}

impl LiveWeb {
    pub fn of(web: crate::page::host::Web) -> Self {
        Self {
            video: web.video_plays_alone,
            sound: web.sound_plays_alone,
            windows: web.opens_windows,
            fullscreen: web.fullscreen,
            airplay: web.airplay,
        }
    }
}

/// Why a device was turned away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Refusal {
    /// The device is not paired and did not ask to pair.
    NotPaired,
    /// The person took the device out of their set, here or on another device of theirs.
    TakenOut,
    /// The pairing code is wrong, used or older than it may be.
    WrongCode,
    /// The message could not be read.
    NotUnderstood,
}

/// The colours a device draws a session's states and its accent in, each `#rrggbb`: the skin's
/// (ADR-0027), so the phone's sessions look as the computer's do; and the rest of the theme.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Look {
    pub accent: String,
    pub needs_you: String,
    pub finished: String,
    pub working: String,
    pub idle: String,
    /// What a device that shows the theme whole dresses in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dress: Option<Dress>,
}

/// A theme in one mode, as a phone dresses in it (`remote::dress`).
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dress {
    /// Every colour by its token's name, `#rrggbbaa`: what a widget's page has as `--nr-<name>`,
    /// over glass when there is a picture. `ground` is then the glass's tint and how opaque it
    /// is, and `scene` what lies over the picture where there is no glass.
    pub colors: std::collections::BTreeMap<&'static str, String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<Pictured>,
    /// The art that is the face of headings.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
}

/// A theme's painting and the scene in it. The files are named as `Ask::Art` asks for them.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Pictured {
    pub picture: String,
    /// How near each spot is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub depth: Option<String>,
    /// The same place by night, while the day passes into it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub night: Option<String>,
    /// The glass where the picture makes it worst for text, `#rrggbb`: what code is coloured to
    /// be read on.
    pub worst: String,
    /// The shader's numbers (`scene::sent::at_rest`).
    pub scene: Vec<f32>,
    /// How its glass blurs, for a phone that draws the copy behind it as large as that needs.
    pub blur: crate::scene::sent::Blur,
}

impl Look {
    pub fn of(theme: &crate::theme::Theme) -> Self {
        let hex = |color| {
            let [red, green, blue] = crate::theme::oklch_to_srgb8(color);
            format!("#{red:02x}{green:02x}{blue:02x}")
        };
        let statuses = &theme.statuses;
        Self {
            accent: hex(theme.primary),
            needs_you: hex(statuses.needs_you),
            finished: hex(statuses.finished),
            working: hex(statuses.working),
            idle: hex(statuses.idle),
            dress: None,
        }
    }
}

/// The skin's look for each of a device's own two.
#[derive(Clone, Debug, PartialEq)]
pub struct Looks {
    pub light: Look,
    pub dark: Look,
    /// The mode the device keeps to, `light` or `dark`; `None` leaves it to the device's own.
    pub mode: Option<&'static str>,
    /// Whether the person lets themes move.
    pub moves: bool,
    /// The art that is the scene's shader (`scene::sent::Shader`), when either has a picture.
    pub shader: Option<String>,
}

/// One running session, as `sessions::Running` lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub doing: String,
    pub agent: String,
    /// What the session asks the person, cut as a notice cuts it, so a device can tell
    /// whether a notice it shows is still the question.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub question: String,
    /// `needs-you`, `finished`, `working` or `idle`.
    pub activity: &'static str,
    /// What kind of thing it asks the person (`asks_word`), so a device need not read the
    /// words of `question`; absent while it asks nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asks: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bridge: Option<String>,
    /// A request for leave as a device from before answers it (`decide`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review: Option<super::review::Review>,
    /// What its agent asks, with every way to answer it there is here (`answer`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub asked: Option<super::review::Asked>,
    /// The folders its programs work in, the foreground one's first, and the one it started in:
    /// what a file its text names is looked for in.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub works_in: Vec<String>,
}

impl Session {
    pub fn of(running: &Running) -> Self {
        Self {
            id: running.id.clone(),
            name: running.name.clone(),
            folder: running.folder.clone(),
            doing: running.doing.clone(),
            agent: running.agent.clone(),
            question: crate::remote::notice::question(&running.question),
            activity: activity_word(running.activity),
            asks: None,
            bridge: None,
            review: None,
            asked: None,
            works_in: Vec::new(),
        }
    }
}

/// The word a device reads for what a session asks: leave for a tool (`permission`), a
/// question of the agent's own (`question`), that it waits (`notice`), or a password a program
/// in its terminal reads with the terminal's echo off (`password`), which is typed and never
/// answered with Enter or Escape.
pub fn asks_word(asked: &Asked) -> &'static str {
    match asked {
        Asked::Permission { .. } => "permission",
        Asked::Question(_) => "question",
        Asked::Notice(_) => "notice",
        Asked::Password => "password",
    }
}

/// The word a device reads for `activity`. A starting session reads as idle, as the sessions
/// list groups it, and an ended one is not listed.
fn activity_word(activity: Activity) -> &'static str {
    match activity {
        Activity::NeedsYou => "needs-you",
        Activity::Finished => "finished",
        Activity::Working => "working",
        Activity::Starting | Activity::Idle | Activity::Ended => "idle",
    }
}

/// One file or folder in a listed folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Item {
    pub id: String,
    /// The name as the drive shows it.
    pub name: String,
    /// `folder`, `page`, `terminal`, `image`, `video`, `audio` or `file`.
    pub kind: &'static str,
    /// A file's size in bytes; absent for a folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    /// A file's extension without the dot, as written; absent for a folder or a bare name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub extension: Option<String>,
    /// When a file was last written, in milliseconds since 1970; absent for a folder, and
    /// from a computer that does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changed: Option<u64>,
}

/// A file's size and when it was last written, in milliseconds since 1970: what tells one
/// state of a file from the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub struct Stamp {
    pub size: u64,
    pub changed: u64,
}

/// What became of a piece a device wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrote {
    /// It waits for the pieces after it.
    More,
    /// It was the last, and the file is all of them, with this stamp.
    Done(Stamp),
    /// The file was not as the device said it was: it is left as it is, with this stamp.
    Kept(Stamp),
}

impl Stamp {
    /// The stamp of the file at `path`; `None` when it is no file.
    pub fn of(path: &std::path::Path) -> Option<Self> {
        Self::of_details(&std::fs::metadata(path).ok()?)
    }

    pub fn of_details(details: &std::fs::Metadata) -> Option<Self> {
        if !details.is_file() {
            return None;
        }
        let written = details.modified().ok()?;
        let since = written.duration_since(std::time::UNIX_EPOCH).ok()?;
        Some(Self {
            size: details.len(),
            changed: since.as_millis() as u64,
        })
    }
}

impl Item {
    pub fn of(entry: &Entry) -> Self {
        Self {
            id: entry.id.clone(),
            name: entry.title.clone(),
            kind: kind_word(entry.kind),
            size: entry.size_bytes,
            extension: entry.extension.clone(),
            changed: None,
        }
    }
}

/// The word a device reads for `kind`.
fn kind_word(kind: EntryKind) -> &'static str {
    match kind {
        EntryKind::Folder => "folder",
        EntryKind::Page => "page",
        EntryKind::Terminal => "terminal",
        EntryKind::Image => "image",
        EntryKind::Video => "video",
        EntryKind::Audio => "audio",
        // A web page is no entry of the drive, so it never reaches a device; were it to, it
        // would read as a file.
        EntryKind::File | EntryKind::Web => "file",
    }
}

/// A file or folder a `search` found, by its path from the drive.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct Match {
    pub path: String,
    pub kind: crate::commands::files::Kind,
    #[serde(flatten)]
    pub stamp: Stamp,
}

/// Part of a file's bytes, how long the whole file is, and when it was written, where that is
/// known.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    pub size: u64,
    pub changed: Option<u64>,
    pub bytes: Vec<u8>,
}

/// A folder's name and what is in it, in the drive's name order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listing {
    pub name: String,
    pub items: Vec<Item>,
}

/// What this computer tells a device.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum Tell {
    /// The device may stay. `host` is this computer's name, `version` its Northroom's, and
    /// `can` the messages it takes beyond the first set (`CAN`), which a device asks only of a
    /// computer that lists them: an older one would not understand, and close the link.
    Welcome {
        host: String,
        version: &'static str,
        can: &'static [&'static str],
        /// The person's own folder, which `~` stands for in what a session says.
        #[serde(skip_serializing_if = "Option::is_none")]
        home: Option<String>,
    },
    /// The device may not; the link closes after this.
    Refused {
        why: Refusal,
        /// When the person took the device out, by which it knows whether it was paired since.
        #[serde(skip_serializing_if = "Option::is_none")]
        when: Option<u64>,
    },
    /// There is a file of this stamp at `path`, or a `folder`.
    Found {
        path: String,
        folder: bool,
        #[serde(flatten)]
        stamp: Stamp,
    },
    NotFound {
        path: String,
    },
    /// The best matches for the `words` of the last `search`, best first.
    Matches {
        words: String,
        matches: Vec<Match>,
    },
    /// How the drive looks (the ask of this name). Sent after `folders`, again whenever it
    /// changes, and for each the device asks.
    DriveLook {
        #[serde(flatten)]
        look: DriveLook,
    },
    /// The drive's tabs, in their order. Sent after `folders`, again whenever they change, and for
    /// each the device asks.
    Tabs {
        tabs: Vec<SharedTab>,
    },
    /// The other side of the ask of this name. A computer says how it looks after `folders`, and
    /// again whenever that changes.
    Alike(Alike),
    /// The person's devices as this computer knows them. Sent to a device that said the same, and
    /// again whenever it changes.
    Set(Set),
    /// What a new session can start with. Sent after `folders`, and again whenever it changes.
    Starts {
        #[serde(flatten)]
        starts: Starts,
    },
    /// A program or an agent there opened the file at `path`, for a device that has asked for
    /// `folders`. A computer that knows `tabs` has it from those, and this can go once nobody runs
    /// 1.27.0 or older.
    Opened {
        path: String,
        #[serde(flatten)]
        stamp: Stamp,
    },
    /// The commands that check the work of `session`; neither when nothing does.
    Checks {
        session: String,
        #[serde(flatten)]
        checks: crate::sessions::conversation::gap::Checks,
    },
    /// Every running session, in the order the sessions list shows them. Sent after `hello` and
    /// again whenever it changes.
    Sessions {
        sessions: Vec<Session>,
    },
    /// The skin's colours for the device's light and dark looks. Sent before the first
    /// `sessions` and again whenever the skin changes. A device that does not know it passes it
    /// by.
    Look {
        light: Box<Look>,
        dark: Box<Look>,
        /// The one the device keeps to, when that is not its own to say (`Looks::mode`).
        #[serde(skip_serializing_if = "Option::is_none")]
        mode: Option<&'static str>,
        moves: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        shader: Option<String>,
    },
    /// The watched session's screen. Sent after `watch` and again whenever it changes.
    Screen {
        session: String,
        screen: Screen,
    },
    /// The watched session has ended or its terminal is gone.
    Gone {
        session: String,
    },
    /// Whether this device is sent notices from now on, after its `notify`.
    Notifying {
        on: bool,
    },
    /// Output of a followed session, as base64: the bytes its terminal reads, in order.
    Output {
        session: String,
        data: String,
    },
    /// What the log of `conversation`, which `session` is, holds from byte `from`, of the
    /// `size` it has now: `data` is the bytes packed (raw deflate), at most 256 KiB of them,
    /// as base64. One whose `from` is 0 begins the log again.
    Log {
        session: String,
        conversation: String,
        from: u64,
        size: u64,
        data: String,
    },
    /// What `folder`, one the device has in view, holds: `data` is a JSON list of its files and
    /// folders (`remote::folders::Listed`), packed as a `log`'s bytes are. `at` is the folder's
    /// path. One too long for a message comes in several, each with the next part of `data` and
    /// all but the last with `more`.
    Listing {
        folder: String,
        at: String,
        data: String,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        more: bool,
    },
    /// `folder` is not there, or can't be read.
    NoListing {
        folder: String,
    },
    /// All the device has in view was as last said when `arranged` of its `arrange` asks and
    /// whole `write`s on this link had been answered. Said after each. Until a device was told
    /// of as many as it sent, what it was told a folder holds is of before.
    Listed {
        arranged: u64,
    },
    /// `session` is not the conversation a `log` named.
    NoLog {
        session: String,
        conversation: String,
    },
    /// The session a `start` made, already in the `sessions` sent just before.
    Started {
        session: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        token: Option<String>,
    },
    Receipt {
        token: String,
        ok: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        value: Option<String>,
    },
    /// What is in `folder`, or at the top of the drive when it names none.
    Folder {
        #[serde(skip_serializing_if = "Option::is_none")]
        folder: Option<String>,
        name: String,
        items: Vec<Item>,
    },
    /// Bytes of `file` from byte `from`, as base64, and the whole file's `size`. Fewer bytes
    /// than asked for means the file ends there.
    Bytes {
        file: String,
        /// The picture these are bytes of, when a picture was read.
        #[serde(skip_serializing_if = "Option::is_none")]
        picture: Option<usize>,
        from: u64,
        size: u64,
        /// When the file was last written, for one read by its path.
        #[serde(skip_serializing_if = "Option::is_none")]
        changed: Option<u64>,
        data: String,
    },
    /// `file` took every piece a `write` sent: it is `size` bytes now, written at `changed`.
    Written {
        file: String,
        size: u64,
        changed: u64,
    },
    /// `file` was not as a `write` said it `was`, and is kept as it is: `size` bytes, written
    /// at `changed`.
    Kept {
        file: String,
        size: u64,
        changed: u64,
    },
    /// The file a `read` or `write` named is not in the drive, or can't be read or written.
    NoFile {
        file: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        picture: Option<usize>,
    },
    /// `file` is shown as `count` pages, each `width` × `height` points.
    Pages {
        file: String,
        width: f64,
        height: f64,
        count: usize,
    },
    /// What page `page` of `file` draws, back to front, laid out `width` points wide.
    Marks {
        file: String,
        page: usize,
        width: f64,
        marks: Vec<Drawn>,
        /// The fields of a PDF's form on the page that can be filled in, placed as the marks
        /// are; absent when there are none.
        #[serde(skip_serializing_if = "Vec::is_empty")]
        fields: Vec<Field>,
    },
    /// `file` is not shown as pages, or could not be read as them.
    NoPages {
        file: String,
    },
    /// `file` is shown as these sheets.
    Table {
        file: String,
        sheets: Vec<Head>,
    },
    /// Rows of sheet `sheet` of `file` from row `from`. What was asked for comes in as many of
    /// these as hold it, in order; `table` says where the sheet ends.
    Rows {
        file: String,
        sheet: usize,
        from: usize,
        rows: Vec<Row>,
    },
    /// `file` is not shown as a table, or could not be read as one.
    NoTable {
        file: String,
    },
    /// The folder a `list` named is not in the drive.
    NoFolder {
        #[serde(skip_serializing_if = "Option::is_none")]
        folder: Option<String>,
    },
    /// What a cell is typed over: `text`, or `why` it takes no change.
    Cell {
        file: String,
        sheet: usize,
        row: usize,
        column: usize,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        why: Option<Why>,
    },
    /// What a run says as it is typed over; `text` is absent when it takes no change.
    Run {
        file: String,
        run: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
    },
    /// The text `file` holds though it is not text, and whether it is `labelled` lines
    /// (`Title: Blue Monday`), a fact of the file a line. `text` is absent when it holds none.
    Held {
        file: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        text: Option<String>,
        labelled: bool,
    },
    /// `file` took the change a device asked for, and was written.
    Changed {
        file: String,
    },
    /// Parts of what was said in `session`, oldest first, from part `from` of the `total` its
    /// history holds now. `conversation` names the conversation they are of: after a session
    /// starts another, the parts count from 0 again.
    History {
        session: String,
        conversation: String,
        from: usize,
        total: usize,
        parts: Vec<SentPart>,
        /// The voice the agent has of its own, and how the last call with it stands. Left out
        /// when it is as the device was last told by what it hears, or there is none.
        #[serde(skip_serializing_if = "Option::is_none")]
        voice: Option<Voice>,
    },
    /// `session` has no history that can be read: it runs no agent, its agent keeps none
    /// known here, or nothing has been said yet. With `agent`, the log of an agent it started
    /// was asked for, and none is kept.
    NoHistory {
        session: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<String>,
    },
    /// `file` did not take the change, and is as it was. `why` is `value` (the file cannot
    /// hold that there, or says it already), `formula` (a formula that reads the cell cannot
    /// be worked out here), `formula-cell` (a formula works the cell out), `same-length` (the
    /// file keeps text the length it had) or `no-room` (a title has only the room it had).
    Unchanged {
        file: String,
        why: Why,
    },
    /// `file` runs as live page `live`. The device's web view loads `entry`, runs `scripts`
    /// first in every frame, compiles `rules` and refuses every request they block, navigates
    /// only to `schemes`, follows `web`, and passes every request for this computer's scheme
    /// as a `fetch`. `told` is what it runs in the page when `live-changed` says a database
    /// the page asked changed.
    Live {
        file: String,
        live: String,
        entry: String,
        scripts: Vec<&'static str>,
        rules: LiveRules,
        schemes: &'static [&'static str],
        web: LiveWeb,
        told: &'static str,
    },
    /// `file` is no HTML file of the drive, and runs as no live page.
    NoLive {
        file: String,
    },
    /// The answer to request `request` of live page `live`: its `status` and `headers` in the
    /// first piece only, then bytes of its body from `from`, as base64, and the whole body's
    /// `size`. A device asks with `fetch-more` from where these end until it has `size`. A
    /// page or a request this computer no longer runs is answered with status 410 and no body.
    Fetched {
        live: String,
        request: u64,
        #[serde(skip_serializing_if = "Option::is_none")]
        status: Option<u16>,
        #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        headers: std::collections::BTreeMap<&'static str, String>,
        from: u64,
        size: u64,
        data: String,
    },
    /// Something live page `live` read changed: with `reload` a file of its folder, so the
    /// page loads again; otherwise a database it asked, so the device runs `live`'s `told`.
    LiveChanged {
        live: String,
        reload: bool,
    },
    /// The page (Markdown) `file` as blocks, at `revision`: its title, typed in when the file
    /// states it (`titled`), and its blocks, left out when the page is as it was at the revision
    /// the device said it has. After an `edit-blocks`, `batch` is the batch it answers and
    /// `landing` where the caret goes. `undo` and `redo` say whether a change of the device's
    /// can be taken back or made again.
    Blocks {
        file: String,
        revision: u64,
        title: String,
        titled: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        blocks: Option<Vec<Shown>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        batch: Option<u64>,
        #[serde(skip_serializing_if = "Option::is_none")]
        landing: Option<Landed>,
        undo: bool,
        redo: bool,
    },
    /// Someone else changed the page `file`, which the device has open: it asks for the blocks
    /// once nothing typed there is on its way.
    BlocksChanged {
        file: String,
    },
    /// `file` is no page of the drive that may be typed in.
    NoBlocks {
        file: String,
    },
    /// `file` is text with a view of its own, shown as its source on the device as on the
    /// computer: it is this size, written at this time, for the `was` of the device's `write`.
    Source {
        file: String,
        size: u64,
        changed: u64,
    },
    /// `file` has no source to show apart from its view: it is shown as its text anyway, or is
    /// not text.
    NoSource {
        file: String,
    },
    /// `file`'s text in its colours, as it was `units` UTF-16 units long when it was read: a
    /// device whose copy is another length lets them go.
    Colours {
        file: String,
        units: u64,
        #[serde(flatten)]
        colours: Box<Colours>,
    },
    /// `file` is no text the computer colours: a kind with no grammar, too long, or not text.
    NoColours {
        file: String,
    },
    /// What chart `chart` of sheet `sheet` of `file` draws laid out `width` × `height` points,
    /// back to front.
    Chart {
        file: String,
        sheet: usize,
        chart: usize,
        width: f64,
        height: f64,
        marks: Vec<crate::remote::charts::Drawn>,
    },
    /// The sheet has no such chart, or the file is no longer read as a table.
    NoChart {
        file: String,
        sheet: usize,
        chart: usize,
    },
    /// The diagram asked for as `token`, drawn in both of the device's looks.
    Diagram {
        token: String,
        light: Sketch,
        dark: Sketch,
    },
    /// The diagram asked for as `token` cannot be drawn, and why, in one line.
    NoDiagram {
        token: String,
        why: String,
    },
    /// `file` is a 3D model: its still, a PNG as base64, once drawn; while it is being drawn
    /// `drawing` is true, and the device asks again; with neither, it cannot be drawn.
    Model {
        file: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        still: Option<String>,
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        drawing: bool,
    },
    /// `file` is no 3D model.
    NoModel {
        file: String,
    },
    /// Bytes of the 3D model `file` made ready to draw, from `from`, as base64, at most 1 MiB a
    /// message, and the whole's `size`.
    Scene {
        file: String,
        from: u64,
        size: u64,
        data: String,
    },
    /// `file` is no 3D model, or cannot be drawn.
    NoScene {
        file: String,
    },
    /// Bytes of the theme's `name` from `from`, as base64, at most 1 MiB a message, and the
    /// whole's `size`.
    Art {
        name: String,
        from: u64,
        size: u64,
        data: String,
    },
    /// The theme in use has no `name`: a newer `look` is here or on its way.
    NoArt {
        name: String,
    },
}

/// A part of what was said as a device is sent it, with its code blocks in their colours when
/// the device said what it draws code on (`remote::colours::of_said`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SentPart {
    #[serde(flatten)]
    pub part: Part,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub code: Vec<crate::remote::colours::Said>,
    /// What the person asked without the names of the pictures below, for a device that draws
    /// them; one that does not has their names in the part's own text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words: Option<String>,
    /// The pictures the person sent that can be read here.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pictures: Vec<SentPicture>,
}

/// A picture the person sent, as a device is told of it: the path to `read` it by (whole, or
/// small as its picture 0), what its file was called, and its size in pixels as it is shown, so
/// its place is kept until it is there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SentPicture {
    pub file: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
}

impl SentPart {
    /// `part` with its code blocks in their colours (`code`), and the pictures the person sent.
    pub fn of(part: Part, code: Vec<crate::remote::colours::Said>) -> Self {
        let mut pictures = Vec::new();
        let mut words = None;
        if let Part::You {
            text,
            pictures: sent,
        } = &part
        {
            let mut unread = Vec::new();
            for picture in sent {
                match crate::media::picture_size_once(Path::new(&picture.path)) {
                    Some((width, height)) => pictures.push(SentPicture {
                        file: picture.path.replace(MAIN_SEPARATOR, "/"),
                        name: picture.name.clone(),
                        width,
                        height,
                    }),
                    None => unread.push(picture.name.as_str()),
                }
            }
            words = (!pictures.is_empty()).then(|| with_names(text, unread.into_iter()));
        }
        Self {
            part: part.in_words(),
            code,
            words,
            pictures,
        }
    }
}

impl Tell {
    pub fn encoded(&self) -> Vec<u8> {
        // Every field is a string, a number, a flag or a list of them, which always encode.
        serde_json::to_vec(self).unwrap_or_default()
    }

    /// The lane it goes down, on a link that has them.
    pub fn lane(&self) -> Lane {
        match self {
            Self::Log { .. }
            | Self::Listing { .. }
            | Self::NoListing { .. }
            | Self::Listed { .. } => Lane::Logs,
            Self::Bytes { .. }
            | Self::Scene { .. }
            | Self::Art { .. }
            | Self::Fetched { .. }
            | Self::Alike(Alike::Part { .. }) => Lane::Files,
            Self::Output { .. } => Lane::Output,
            _ => Lane::Live,
        }
    }
}

impl Ask {
    /// The lane it goes down, on a link that has them.
    pub fn lane(&self) -> Lane {
        match self {
            Self::Write { .. } | Self::Upload { .. } | Self::Alike(Alike::Part { .. }) => {
                Lane::Files
            }
            _ => Lane::Live,
        }
    }
}

/// Reads a device's message. `None` for anything that is not one.
pub fn parse_ask(bytes: &[u8]) -> Option<Ask> {
    serde_json::from_slice(bytes).ok()
}

/// What pressing the key named `name` sends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pressed {
    Key(Key),
    /// Control-C.
    Interrupt,
}

/// Reads a `press` message's key name.
pub fn parse_key(name: &str) -> Option<Pressed> {
    Some(Pressed::Key(match name {
        "enter" => Key::Return,
        "escape" => Key::Escape,
        "tab" => Key::Tab,
        "backspace" => Key::Backspace,
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "interrupt" => return Some(Pressed::Interrupt),
        _ => return None,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_s_messages_are_read_by_their_type() {
        assert_eq!(parse_ask(br#"{"type":"hello"}"#), Some(Ask::Hello));
        assert_eq!(
            parse_ask(br#"{"type":"pair","code":"abc","name":"My phone"}"#),
            Some(Ask::Pair {
                code: "abc".to_owned(),
                name: "My phone".to_owned()
            })
        );
        assert_eq!(
            parse_ask(br#"{"type":"watch","session":"s1","columns":48,"lines":30}"#),
            Some(Ask::Watch {
                session: "s1".to_owned(),
                columns: 48,
                lines: 30
            })
        );
        assert_eq!(parse_ask(br#"{"type":"leave"}"#), Some(Ask::Leave));
    }

    #[test]
    fn anything_else_is_not_a_message() {
        assert_eq!(parse_ask(b"hello"), None);
        assert_eq!(parse_ask(br#"{"type":"format-disk"}"#), None);
        assert_eq!(parse_ask(br#"{"type":"watch","session":"s1"}"#), None);
    }

    #[test]
    fn what_a_device_is_told_names_its_type_in_words() {
        let told = Tell::Refused {
            why: Refusal::WrongCode,
            when: None,
        };
        assert_eq!(
            String::from_utf8(told.encoded()).unwrap(),
            r#"{"type":"refused","why":"wrong-code"}"#
        );
    }

    #[test]
    fn a_session_reads_as_the_sessions_list_groups_it() {
        let running = Running {
            id: "s1".to_owned(),
            name: "Build".to_owned(),
            folder: "Work".to_owned(),
            doing: "Fixing the tests".to_owned(),
            agent: "Claude Code".to_owned(),
            question: String::new(),
            activity: Activity::Starting,
        };
        assert_eq!(Session::of(&running).activity, "idle");
        assert_eq!(activity_word(Activity::NeedsYou), "needs-you");
    }

    #[test]
    fn a_live_page_s_requests_are_read_with_a_range_or_without() {
        assert_eq!(
            parse_ask(br#"{"type":"fetch","live":"l1","request":4,"url":"nr://files/a.html"}"#),
            Some(Ask::Fetch {
                live: "l1".to_owned(),
                request: 4,
                url: "nr://files/a.html".to_owned(),
                range: None
            })
        );
        assert_eq!(
            parse_ask(
                br#"{"type":"fetch","live":"l1","request":5,"url":"nr://files/b.mp4","range":"bytes=0-1"}"#
            ),
            Some(Ask::Fetch {
                live: "l1".to_owned(),
                request: 5,
                url: "nr://files/b.mp4".to_owned(),
                range: Some("bytes=0-1".to_owned())
            })
        );
        assert_eq!(
            parse_ask(br#"{"type":"fetch-more","live":"l1","request":5,"from":1048576}"#),
            Some(Ask::FetchMore {
                live: "l1".to_owned(),
                request: 5,
                from: 1_048_576
            })
        );
        assert_eq!(
            parse_ask(br#"{"type":"close-live","live":"l1"}"#),
            Some(Ask::CloseLive {
                live: "l1".to_owned()
            })
        );
    }

    #[test]
    fn an_answer_says_its_status_and_headers_in_its_first_piece_only() {
        let first = Tell::Fetched {
            live: "l1".to_owned(),
            request: 4,
            status: Some(200),
            headers: std::collections::BTreeMap::from([("Content-Type", "text/plain".to_owned())]),
            from: 0,
            size: 3,
            data: "YQ==".to_owned(),
        };
        assert_eq!(
            String::from_utf8(first.encoded()).unwrap(),
            r#"{"type":"fetched","live":"l1","request":4,"status":200,"headers":{"Content-Type":"text/plain"},"from":0,"size":3,"data":"YQ=="}"#
        );
        let later = Tell::Fetched {
            live: "l1".to_owned(),
            request: 4,
            status: None,
            headers: std::collections::BTreeMap::new(),
            from: 1,
            size: 3,
            data: "YmM=".to_owned(),
        };
        assert_eq!(
            String::from_utf8(later.encoded()).unwrap(),
            r#"{"type":"fetched","live":"l1","request":4,"from":1,"size":3,"data":"YmM="}"#
        );
        let changed = Tell::LiveChanged {
            live: "l1".to_owned(),
            reload: false,
        };
        assert_eq!(
            String::from_utf8(changed.encoded()).unwrap(),
            r#"{"type":"live-changed","live":"l1","reload":false}"#
        );
    }

    #[test]
    fn an_answer_gives_one_choice_or_an_answer_to_each_question_and_never_both() {
        let answer = |given: Given| Ask::Answer {
            session: "s1".to_owned(),
            token: "t".to_owned(),
            given,
        };
        assert_eq!(
            parse_ask(br#"{"type":"answer","session":"s1","token":"t","choice":2}"#),
            Some(answer(Given::Choice(2)))
        );
        assert_eq!(
            parse_ask(
                br#"{"type":"answer","session":"s1","token":"t","answers":[{"picks":[1]},{"picks":[0,2],"words":"Attic"},{}]}"#
            ),
            Some(answer(Given::Answers(vec![
                Answered {
                    picks: vec![1],
                    words: None
                },
                Answered {
                    picks: vec![0, 2],
                    words: Some("Attic".to_owned())
                },
                Answered::default(),
            ])))
        );
        for neither_or_both in [
            br#"{"type":"answer","session":"s1","token":"t"}"#.as_slice(),
            br#"{"type":"answer","session":"s1","token":"t","choice":0,"answers":[]}"#,
            br#"{"type":"answer","session":"s1","token":"t","choice":-1}"#,
        ] {
            assert_eq!(parse_ask(neither_or_both), None);
        }
        assert!(CAN.contains(&"answer"));
    }

    /// A session waiting on a password is told apart by its kind, not its words: Enter there
    /// would send an empty password, and Escape is a letter of one.
    #[test]
    fn what_a_session_asks_is_told_by_its_kind() {
        assert_eq!(asks_word(&Asked::Password), "password");
        assert_eq!(asks_word(&Asked::Question("Which?".to_owned())), "question");
        let leave = Asked::Permission {
            tool: "Bash".to_owned(),
            what: "ls".to_owned(),
        };
        assert_eq!(asks_word(&leave), "permission");
        assert_eq!(asks_word(&Asked::Notice("Waiting".to_owned())), "notice");
        let running = Running {
            id: "s1".to_owned(),
            name: "sudo".to_owned(),
            folder: "Work".to_owned(),
            doing: String::new(),
            agent: String::new(),
            question: "Asks for a password".to_owned(),
            activity: Activity::NeedsYou,
        };
        let mut row = Session::of(&running);
        let told = |row: &Session| serde_json::to_value(row).expect("a row");
        assert!(told(&row).get("asks").is_none());
        row.asks = Some(asks_word(&Asked::Password));
        assert_eq!(told(&row)["asks"], "password");
    }

    #[test]
    fn only_the_listed_keys_can_be_pressed() {
        assert_eq!(parse_key("enter"), Some(Pressed::Key(Key::Return)));
        assert_eq!(parse_key("interrupt"), Some(Pressed::Interrupt));
        assert_eq!(parse_key("f13"), None);
    }
}
