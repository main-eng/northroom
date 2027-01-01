//! The conversations on screen: which sessions show as one, each one's view and the marks lent
//! to the shell, and the thread that keeps them read.
//!
//! A session shows as a conversation when the app's bridge runs its agent (ADR-0021): the
//! bridge keeps a log of the conversation, which is what is read here. Any other session is
//! a terminal.
//!
//! No log is found or read on the thread that draws. One thread (`stir`) finds each
//! conversation's log and catches it up, five times a second while its agent works and for a
//! moment after, and not at all otherwise: the bridge writes only while something happens,
//! and what it reports of the session (`terminal::activity`) draws the window again, which
//! stirs the thread. The thread has the window drawn again when a conversation has changed.

use super::as_sheet;
use super::commands::{self, Listed, Lists, Offers, Place};
use super::export;
use super::find;
use super::footer;
use super::gap::{self, Gap, Over, Settled};
use super::layout::Looks;
use super::layout::{
    attached_row, column, edit_line, gap_line, latest_button, lay_out, tray, tray_agent_at,
    tray_lines,
};
use super::layout::{status_line, Attached, Judgement, OnTray, Opened, Verdict, TRAY_LINGERS};
use super::mentions;
use super::options;
use super::questions::{Answering, Picked};
use super::readings::Read;
use super::select::{self, At};
use super::sending::Sending;
use super::skills;
use super::view::{CopyAt, EditAt, SheetAt, SourceAt, SpeakAt, Unfolded, View};
use crate::app;
use crate::board::ffi::{lent_card, rect, LentCard, NrCardMark};
use crate::board::Frame;
use crate::ffi::{interface_language, with_shown, NrRect};
use crate::sessions::history::{opens_with, with_names, SWITCHED_ON};
use crate::sessions::history::{
    Choice, Kind, Live, Log, Part, Reading, Setting, Sub, SubState, Wants,
};
use crate::strings;
use crate::terminal::activity::Activity;
use crate::terminal::agent::Agent;
use crate::terminal::files::Files;
use crate::text::typeset;
use crate::Relock;
use northroom_bridge::{next, order::Order};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

/// How often a conversation on screen is caught up while its agent works.
const BEAT: Duration = Duration::from_millis(200);
/// How often while its agent opens: a third of a second in all, which a `BEAT` would add most of
/// itself to. The log is a few lines then.
const OPENING_BEAT: Duration = Duration::from_millis(16);
/// How long a conversation is still caught up after its agent was last seen working, and after
/// it came on screen: what the agent says last may be written just after it reports its end.
const LINGER: Duration = Duration::from_secs(2);
/// The room above a conversation's first part.
const LEAD: f64 = 16.0;
/// The room between the end of a conversation and the list of what its agent asks.
const ASKED_OVER: f64 = 8.0;

/// A conversation an agent is in, by the agent and the id it gave it.
pub(super) type Held = (Agent, String);

/// One part's marks as the boundary hands them out, each with the frame none of it is outside.
pub(super) struct Lent {
    card: LentCard,
    bounds: Vec<NrRect>,
}

impl Lent {
    pub(super) fn of(marks: &[(crate::board::card::Mark, crate::board::Frame)]) -> Self {
        Self {
            card: lent_card(marks.iter().map(|(mark, _)| mark.clone()).collect()),
            bounds: marks.iter().map(|(_, bounds)| rect(*bounds)).collect(),
        }
    }

    pub(super) fn marks(&self) -> &[NrCardMark] {
        self.card.lent()
    }

    pub(super) fn bounds(&self) -> &[NrRect] {
        &self.bounds
    }
}

/// What a conversation on screen shows now, from the view's top left corner.
pub(super) struct Showing<'a> {
    /// The column's left edge.
    pub left: f64,
    /// Each part in view with its top, in order.
    pub parts: Vec<(f64, &'a Lent)>,
    /// The line at the view's bottom (`layout::status_line`), when there is one.
    pub status: Option<&'a Lent>,
    /// How much of the view the parts scroll in, how long the conversation is as far as it is
    /// known, and how far down it the view's top is.
    pub view: f64,
    pub length: f64,
    pub offset: f64,
}

/// The list over a conversation's message box, as it shows now: its marks and its rows', from
/// the column's left edge and the view's top; where it is, where its rows show and how tall
/// they all are; the rows in view, the first of them, the one lit and how far they are
/// scrolled; whether it is the choices the agent gives with something it asks, and whether
/// that is asked anew, so it is listed from its first choice.
pub(super) struct Menu {
    pub lent: Lent,
    pub row_lent: Lent,
    pub frame: crate::board::Frame,
    pub view: crate::board::Frame,
    pub length: f64,
    pub rows: Vec<crate::board::Frame>,
    pub first: usize,
    pub lit: Option<usize>,
    pub scrolled: f64,
    pub asked: bool,
    pub anew: bool,
}

/// A folder listed for a file's name: what is in it, and which state of its computer's files
/// that is of (`Files::changes`).
struct Folder {
    path: std::path::PathBuf,
    entries: Vec<mentions::Entry>,
    of: u64,
}

/// One conversation on screen, in place of the terminal its session runs in.
pub(super) struct OnScreen {
    held: Held,
    /// Its log as far as it is read, once the reading thread has found it.
    reading: Option<Read>,
    /// What its agent offers and asks (`Reading::live`), as the reading thread last saw.
    live: Live,
    /// What its agent's next conversation opens with (`history::opens_with`): the message box
    /// names it until this one's agent is open, and after, what is not as that has it
    /// (`options::Names`). `None` until that is looked for.
    usual: Option<Vec<Setting>>,
    /// The questions it asks, as far as the person has answered them.
    answering: Answering,
    /// How many changes to parts already read (`Reading::changed_since`) the view has taken
    /// in.
    changes_seen: u64,
    /// How many times the log was put in the place of the one shown (`Reading::replaced`),
    /// as the view last took in.
    replaced_seen: u64,
    /// The folder its session was started in, once a file was named in its message box or
    /// its checks were looked for (`gap`), and the folder last listed for a file's name, with
    /// what is in it.
    folder: Option<std::path::PathBuf>,
    listed: Option<Folder>,
    /// Whose files it names.
    files: Files,
    /// The top of a list of answers. The conversation ends above it.
    asked_under: Option<f64>,
    /// Which request was actually displayed. The reader may have received
    /// a different one before a key or click reaches this view.
    displayed_request: Option<serde_json::Value>,
    /// The files that go with the next thing said, by their paths, and the row that names
    /// them, lent while it shows.
    attached: Vec<String>,
    row: Option<Lent>,
    /// What is typed in its message box and not said yet.
    pub draft: String,
    /// The view that shows it is another than the one that last did, so where its scrollbar
    /// says the view is means nothing yet.
    unplaced: bool,
    /// It was drawn while its log was being read, so without what the log says: it is drawn
    /// again once that is read, though nothing more was written.
    missed: bool,
    pub view: View,
    /// The marks of the parts in view, lent until those parts are laid out again.
    lent: BTreeMap<usize, Lent>,
    status: Option<Lent>,
    /// What the agent left running in the background, in words, which the line under the
    /// conversation says while the agent rests (`sessions::jobs_words`).
    pub left_running: Option<String>,
    /// The column's left edge and width, and the height the parts scroll in, as last shown.
    left: f64,
    across: f64,
    scrolls_in: f64,
    /// The word a press was last asked about, and whether it names a file.
    pub named: Option<(String, bool)>,
    lively_until: Instant,
    /// The agents in the tray over the message box (ADR-0026), as last found: those the
    /// conversation's agent started that are at work or wait on the person, and those that
    /// ended a moment ago.
    tray: Vec<Sub>,
    /// The tray shows a row for each of them, not only the first few.
    tray_open: bool,
    /// The agent whose row of the tray the pointer is on, by its id.
    tray_pointed: Option<String>,
    /// The tray as last laid out: where it is, from the view's top left corner; its marks,
    /// lent until it is next laid out; and where a press on it acts, from the column's left
    /// edge and the view's top.
    tray_frame: Option<Frame>,
    tray_lent: Option<Lent>,
    tray_presses: Vec<(Frame, OnTray)>,
    /// The part that would wait on the person as a receipt, as last shown: the last, while
    /// it is what the agent said, its turn is over and it asks nothing (`waiting`).
    waits: Option<usize>,
    /// How many parts the conversation had when the person approved the receipt that ended
    /// it: its buttons are gone until the approval is read back.
    judged: Option<usize>,
    /// The gap check's line over the message box (`gap`).
    gap: Gap,
    /// The button of the message box that says what is in it or stops the agent.
    pub sending: Sending,
    /// While the person says anew something they said, from when they press the button
    /// beside it until they send what the box holds or end it: what the bridge is ordered as
    /// they send it, before the words, so the conversation is as it was before them.
    editing: Option<Order>,
}

/// The tray over a message box as it shows: its marks, drawn from the column's left edge and
/// the view's top, and in how many milliseconds it says something else though nothing else
/// changes (`tray_changes_in`).
pub(super) struct TrayShown<'a> {
    pub lent: &'a Lent,
    pub changes_in: Option<u64>,
}

/// A view's `width` × `height`, the room at its bottom where the status line goes taken off
/// the height.
type Room = (f64, f64);

/// What row `index` of the `choices` for leave answers with: a choice's id, or none for the row
/// that cancels, where there is one (`commands::needs_cancel`). `None` past the last.
fn leave_at(choices: &[Choice], index: usize) -> Option<Option<String>> {
    match index.checked_sub(usize::from(commands::needs_cancel(choices))) {
        None => Some(None),
        Some(row) => choices.get(row).map(|choice| Some(choice.id.clone())),
    }
}

impl OnScreen {
    fn of(held: Held) -> Self {
        Self {
            held,
            reading: None,
            live: Live::default(),
            usual: None,
            answering: Answering::default(),
            changes_seen: 0,
            replaced_seen: 0,
            folder: None,
            listed: None,
            files: Files::default(),
            asked_under: None,
            displayed_request: None,
            attached: Vec::new(),
            row: None,
            draft: String::new(),
            unplaced: false,
            missed: false,
            view: View::led(LEAD),
            lent: BTreeMap::new(),
            status: None,
            left_running: None,
            left: 0.0,
            across: 0.0,
            scrolls_in: 0.0,
            named: None,
            lively_until: Instant::now() + LINGER,
            tray: Vec::new(),
            tray_open: false,
            tray_pointed: None,
            tray_frame: None,
            tray_lent: None,
            tray_presses: Vec::new(),
            waits: None,
            judged: None,
            gap: Gap::default(),
            sending: Sending::default(),
            editing: None,
        }
    }

    /// Runs `action` on the conversation's parts as far as they are read, unless they are
    /// being read this moment.
    pub fn with_parts<T>(&self, action: impl FnOnce(&[Part]) -> T) -> Option<T> {
        let reading = unless_read(self.reading.as_ref()?)?;
        Some(action(reading.log().parts()))
    }

    /// The step the agent asks leave for now, by its part and its place among the part's
    /// steps: what it holds shows while it is asked about.
    fn asked_step(&self) -> Option<(usize, usize)> {
        self.live.asks.first()?.step
    }

    /// The column's left edge as last shown.
    pub fn left(&self) -> f64 {
        self.left
    }

    /// Changes what is selected with `change`, given the view and how many parts are read.
    /// True when it changed, and then the marks lent are lent again with it marked.
    pub fn select(&mut self, change: impl FnOnce(&mut View, usize) -> bool) -> bool {
        let parts = self.with_parts(<[Part]>::len).unwrap_or(0);
        let changed = change(&mut self.view, parts);
        if changed {
            self.lent.clear();
        }
        changed
    }

    /// What is selected, as words; `None` when nothing is, or the history is being read this
    /// moment.
    pub fn copied(&self) -> Option<String> {
        let language = interface_language();
        let (across, asked, waits) = (self.across, self.asked_step(), self.waits);
        let reading = unless_read(self.reading.as_ref()?)?;
        let log = reading.log();
        let looks = (self.view.looks(), self.view.sources(), &self.files);
        let copied = self.view.copied(log.parts(), &mut |at, part, unfolded| {
            let opened = opened(log, at, unfolded, (asked, waits), looks);
            lay_out(part, &opened, across, language, &mut typeset::measure)
        });
        (!copied.is_empty()).then_some(copied)
    }

    // MARK: Finding, copying, and going to the end

    /// Finds `query` (`find`): every place it is drawn is marked, and the match shown is the
    /// last at or above the bottom of the view, else the last of all. An empty `query` finds
    /// nothing. True when it is drawn somewhere.
    pub fn find(&mut self, query: &str) -> bool {
        self.view.find(Some(query));
        self.lent.clear();
        let parts = self.with_parts(<[Part]>::len).unwrap_or(0);
        let bottom = self.view.last_in_view().or(parts.checked_sub(1));
        bottom.is_some_and(|bottom| self.find_from(At::end_of(bottom), true))
    }

    /// Shows the match of what is being found before the one shown (`older`), or after it.
    /// True when there is one.
    pub fn find_next(&mut self, older: bool) -> bool {
        match self.view.found() {
            Some(found) => self.find_from(found.from, older),
            None => self
                .view
                .finding()
                .map(str::to_owned)
                .is_some_and(|query| self.find(&query)),
        }
    }

    /// Stops finding: nothing is marked any more.
    pub fn find_end(&mut self) {
        self.view.find(None);
        self.lent.clear();
    }

    /// Shows the match of what is being found next to `from`, up the conversation (`older`)
    /// or down it, and brings it into view. True when there is one.
    fn find_from(&mut self, from: At, older: bool) -> bool {
        let Some(query) = self.view.finding().map(str::to_owned) else {
            return false;
        };
        let language = interface_language();
        let (across, asked, waits) = (self.across, self.asked_step(), self.waits);
        let reading = self.reading.clone();
        let Some(reading) = reading.as_ref().and_then(unless_read) else {
            return false;
        };
        let log = reading.log();
        let parts = log.parts();
        let view = &self.view;
        let looks = (view.looks(), view.sources(), &self.files);
        let lay = &mut |at: usize, part: &Part, unfolded: Unfolded| {
            let opened = opened(log, at, unfolded, (asked, waits), looks);
            lay_out(part, &opened, across, language, &mut typeset::measure)
        };
        let found = find::next(parts, &query, (from, older), &mut |at| {
            view.lay_now(at, parts, lay)
        });
        let Some(found) = found else {
            return false;
        };
        let laid = view.lay_now(found.from.part, parts, lay);
        let y = select::frame_of(found.from.part, &laid, &found).map_or(0.0, |frame| frame.y);
        self.view.show_found(found, y);
        self.lent.clear();
        true
    }

    /// The buttons that copy at (`x`, `y`) of the view last shown, `x` from the column's left
    /// edge (`View::copy_buttons`).
    pub fn copy_buttons(&self, x: f64, y: f64) -> Vec<CopyAt> {
        self.with_parts(|parts| self.view.copy_buttons(parts, x, y))
            .unwrap_or_default()
    }

    /// Scrolls the code block at (`x`, `y`) of the view last shown, `x` from the column's left
    /// edge, `by` points across its lines (`View::scroll_code`). True when it moved: its part
    /// is lent again.
    pub fn scroll_code(&mut self, x: f64, y: f64, by: f64) -> bool {
        let Some(code) = self.view.code_at(x, y) else {
            return false;
        };
        let moved = self.view.scroll_code(code.part, code.code, by);
        if moved {
            self.lent.remove(&code.part);
        }
        moved
    }

    /// The button at (`x`, `y`) of the view last shown, `x` from the column's left edge, that
    /// shows the diagram there as its source, or as its diagram again (`View::source_button`).
    pub fn source_button(&self, x: f64, y: f64) -> Option<SourceAt> {
        self.view.source_button(x, y)
    }

    /// The button at (`x`, `y`) of the view last shown, `x` from the column's left edge, that
    /// opens the table there as a sheet (`View::sheet_button`).
    pub fn sheet_button(&self, x: f64, y: f64) -> Option<SheetAt> {
        self.view.sheet_button(x, y)
    }

    /// Saves table `code` of part `part` in the conversation's session's folder
    /// (`as_sheet::save`). Why not, as the person is told, when it was not saved.
    pub fn save_sheet(&self, part: usize, code: usize) -> Result<std::path::PathBuf, String> {
        let language = interface_language();
        let Some(folder) = self.folder.as_deref() else {
            return Err(as_sheet::no_folder(language).to_owned());
        };
        let cells = self.view.code_source(part, code).unwrap_or_default();
        as_sheet::save(folder, cells, language)
            .map_err(|error| as_sheet::why(&error, folder, language))
    }

    /// A press at (`x`, `y`) of the view last shown, `x` from the column's left edge: on the
    /// button that shows a diagram's source, the diagram shows as its source, or as its diagram
    /// again. True when it did: its part is laid out and lent again.
    pub fn show_other(&mut self, x: f64, y: f64) -> bool {
        let Some(button) = self.view.source_button(x, y) else {
            return false;
        };
        let square = button.square;
        let on = (square.x..square.x + square.width).contains(&x)
            && (square.y..square.y + square.height).contains(&y);
        if !on || !self.view.show_other(button.part, button.code) {
            return false;
        }
        self.lent.remove(&button.part);
        true
    }

    // MARK: Saying something anew

    /// The button that edits what the person said at `y` of the view last shown, while the
    /// box is empty, the agent rests and asks nothing, and the conversation can be as it was before
    /// those words (`goes_back`).
    pub fn edit_button(&self, y: f64, working: bool) -> Option<EditAt> {
        if working || !self.live.asks.is_empty() || !self.draft.is_empty() || self.has_files() {
            return None;
        }
        let reading = unless_read(self.reading.as_ref()?)?;
        let log = reading.log();
        let button = self.view.edit_at(log.parts(), y)?;
        goes_back(log, button.part).map(|_| button)
    }

    /// A press at (`x`, `y`) of the view last shown, `x` from the column's left edge, on the
    /// button that edits what the person said: those words, for the message box to hold, with
    /// the pictures sent with them attached again. They are being said anew from then on: the
    /// line over the box says so, and nothing of the conversation changes until they are sent
    /// (`edit_order`) or it is given up (`give_up_edit`).
    pub fn edit(&mut self, (x, y): (f64, f64), working: bool) -> Option<String> {
        let button = self.edit_button(y, working)?;
        if !inside(&button.square, x, y) {
            return None;
        }
        let (order, text, pictures) = {
            let reading = unless_read(self.reading.as_ref()?)?;
            let log = reading.log();
            let Some(Part::You { text, pictures }) = log.parts().get(button.part) else {
                return None;
            };
            (goes_back(log, button.part)?, text.clone(), pictures.clone())
        };
        self.editing = Some(order);
        // One that is gone, or not here yet from another computer, is its name in the words.
        let mut gone = Vec::new();
        for picture in pictures {
            let read = self.files.read(std::path::Path::new(&picture.path)).ok();
            match read.filter(|path| path.is_file()) {
                Some(path) => self.attached.push(path.to_string_lossy().into_owned()),
                None => gone.push(picture.name),
            }
        }
        Some(with_names(&text, gone.iter().map(String::as_str)))
    }

    /// The person gave up the editing: nothing is said anew, and what was attached goes from
    /// the box as the words do. True when something was being said anew.
    pub fn give_up_edit(&mut self) -> bool {
        let edited = self.end_edit();
        if edited {
            self.attached.clear();
        }
        edited
    }

    /// Whether something the person said is being said anew.
    pub fn edits(&self) -> bool {
        self.editing.is_some()
    }

    /// The editing is over: nothing is said anew. True when something was.
    pub fn end_edit(&mut self) -> bool {
        self.editing.take().is_some()
    }

    /// What the bridge is ordered before the words being said anew are sent, so the conversation
    /// is as it was before them. None while nothing is said anew. They are being said anew until
    /// it took that order (`end_edit`): one that can't be reached now is ordered again.
    pub fn edit_order(&self) -> Option<Order> {
        self.editing.clone()
    }

    /// The button that reads aloud the answer of the turn at `y` of the view last shown
    /// (`View::speak_at`).
    pub fn speak_button(&self, y: f64) -> Option<SpeakAt> {
        self.with_parts(|parts| self.view.speak_at(parts, y))
            .flatten()
    }

    /// What a voice says of the answer part `part` ends (`aloud::speakable`), a line of the
    /// answer to a line. None when there is nothing to say.
    pub fn spoken(&self, part: usize) -> Option<String> {
        let answer = self.copy_text(part, None)?;
        let lines = crate::aloud::speakable(&answer, interface_language());
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// What the button that copies code block `code` of part `part`, or the answer the part
    /// ends, copies (`View::copy_text`).
    pub fn copy_text(&self, part: usize, code: Option<usize>) -> Option<String> {
        self.with_parts(|parts| self.view.copy_text(parts, part, code))
            .flatten()
    }

    /// The disc of the button that goes to the conversation's end, from the view's top left
    /// corner, while the view is far from there.
    pub fn latest(&self) -> Option<crate::board::Frame> {
        let far = self.view.far_from_end(self.scrolls_in);
        far.then(|| latest_button(self.left, self.across, self.scrolls_in))
    }

    /// What the person said `back` times before the last thing they said: with 0, that last
    /// thing.
    pub fn recalled(&self, back: usize) -> Option<String> {
        self.with_parts(|parts| recalled_in(parts, back)).flatten()
    }

    /// The conversation as it is kept while no view shows it: the marks lent are let go.
    fn put_away(mut self) -> Self {
        self.lent.clear();
        self.status = None;
        self.row = None;
        self.tray_lent = None;
        self
    }

    /// The files at these `paths` go with the next thing said.
    pub fn attach(&mut self, paths: impl IntoIterator<Item = String>) {
        self.attached.extend(paths);
    }

    /// The file `index` among those attached does not go with the next thing said any more;
    /// the others still do. True when there was one there.
    pub fn detach(&mut self, index: usize) -> bool {
        let held = index < self.attached.len();
        if held {
            self.attached.remove(index);
        }
        held
    }

    /// Whether files go with the next thing said, which is something to say with no words.
    pub fn has_files(&self) -> bool {
        !self.attached.is_empty()
    }

    /// The files that go with the next thing said, in order, as their tiles show them.
    pub fn tiles(&self) -> Vec<Attached> {
        self.attached.iter().map(|path| tile_of(path)).collect()
    }

    /// The tiles of what is attached, in rows `across` wide with their top at `top`
    /// (`layout::attached_row`), and the square that a press takes each off by. The marks
    /// are lent until they are next asked for.
    pub fn attached_row(&mut self, top: f64, across: f64) -> (&Lent, Vec<Frame>) {
        let (marks, offs) = attached_row(&self.tiles(), across, top);
        (self.row.insert(Lent::of(&marks)), offs)
    }

    /// What the list offers for what is typed in the message box: what the agent takes by
    /// name that it could be (`commands::matching`), else the skills of the agent's
    /// (`skills`) or the files (`mentions`) it could name, with where in `typed` the name
    /// begins.
    pub fn offers(&mut self, typed: &str) -> (Vec<Listed>, Option<usize>) {
        if commands::being_typed(typed).is_some() {
            return (commands::listed(&self.live, typed), None);
        }
        if let Some((at, name)) = skills::being_typed(typed) {
            return (skills::matching(&self.live, name), Some(at));
        }
        let Some((at, path)) = mentions::being_typed(typed) else {
            return (Vec::new(), None);
        };
        (self.files(path), Some(at))
    }

    /// Whether what is typed in the message box and not said yet ends with the start of a
    /// skill's name that the agent has one for.
    fn names_skill(&self) -> bool {
        skills::being_typed(&self.draft)
            .is_some_and(|(_, name)| !skills::matching(&self.live, name).is_empty())
    }

    // MARK: What the agent is set to

    /// What a conversation begun as this one was opens with (`options::usual`).
    fn usual(&self) -> Vec<Setting> {
        options::usual(self.usual.as_deref().unwrap_or_default(), &self.live)
    }

    /// What the pointer resting on the model is told (`options::hint`).
    pub fn options_hint(&self) -> String {
        options::hint(&self.live.settings, &self.usual(), interface_language())
    }

    /// What the agent is set to, laid out in at most `room` of the message box
    /// (`options::lay_out`). While it opens, the words are what it will be set to, and no press
    /// acts on them; while it asks to be signed in to first there are none.
    pub fn options(&self, room: f64) -> options::Options {
        let opens = options::opens(&self.live);
        let usual = self.usual();
        let settings = match opens {
            false => self.live.settings.as_slice(),
            true if self.live.asks.is_empty() => usual.as_slice(),
            true => &[],
        };
        let names = options::Names::of(settings, &usual);
        let mut laid = options::lay_out(names, room, &mut typeset::measure);
        if opens {
            laid.words.clear();
        }
        laid
    }

    /// The menu a press on `which` of the message box's words opens.
    pub fn options_menu(&self, which: options::Which) -> Option<crate::menus::Menu> {
        if options::opens(&self.live) {
            return None;
        }
        match which {
            options::Which::Mode => options::mode(&self.live).map(options::mode_menu),
            options::Which::Model => {
                let settings = &self.live.settings;
                Some(options::menu(settings, None, interface_language()))
            }
        }
    }

    /// The order that sets the agent's `option` to `value`, both by its ids for them. `None` for
    /// one it does not list.
    pub fn sets(&self, option: &str, value: &str) -> Option<Order> {
        let setting = self
            .live
            .settings
            .iter()
            .find(|setting| setting.id == option)?;
        let lists = setting.values.iter().any(|one| one.id == value);
        lists.then(|| set_to(setting, value))
    }

    // MARK: The line under the box

    /// Whether the message box is laid out over the room of the line under it now
    /// (`footer::has_room`).
    pub fn footer_has_room(&self) -> bool {
        footer::has_room(&self.live, seconds_now())
    }

    /// The line under the message box, laid out at `line` from the view's top left corner
    /// (`footer::lay_out`), in the person's own time zone.
    pub fn footer(&self, line: Frame) -> Option<Lent> {
        let at = (seconds_now(), &crate::list::local as footer::Zone);
        let language = interface_language();
        let laid = footer::lay_out(&self.live, line, at, language, &mut typeset::measure)?;
        Some(Lent::of(&[laid]))
    }

    /// The order that sets the agent's mode to the next of its values (`options::next_value`),
    /// when it has a mode with another value.
    pub fn next_mode(&self) -> Option<Order> {
        let mode = options::mode(&self.live)?;
        Some(set_to(mode, options::next_value(mode)?))
    }

    /// An order that sets an option was just given to the bridge: the log is caught up for a
    /// moment, since the agent answers with what the option is set to now, and the view stays
    /// where it is.
    pub fn set(&mut self) {
        self.lively_until = Instant::now() + LINGER;
    }

    /// Whether the folder files are named from is still to be told (`named_from`).
    pub fn names_from_nowhere(&self) -> bool {
        self.folder.is_none()
    }

    /// Files named in the message box, and the checks of the gap check's line, are looked for
    /// from `folder`, which the session was started in.
    pub fn named_from(&mut self, folder: std::path::PathBuf) {
        self.files.look_in(&folder);
        self.folder = Some(folder);
    }

    /// The files and folders the `path` being typed could name. The folder it is among is
    /// listed once, and again when the path is among another.
    fn files(&mut self, path: &str) -> Vec<Listed> {
        let Some(folder) = &self.folder else {
            return Vec::new();
        };
        let (among, _) = mentions::among(folder, path);
        let of = self.files.changes();
        let known = self.listed.take().filter(|listed| listed.path == among);
        if known.is_none() {
            self.files.look_in(&among);
        }
        let known = known.filter(|listed| listed.of == of);
        let listed = self.listed.insert(known.unwrap_or_else(|| Folder {
            entries: mentions::entries(&among),
            path: among,
            of,
        }));
        mentions::matching(&listed.entries, path)
    }

    /// Answers what the agent asks with row `index` of those the list shows for it while
    /// `typed` is in the message box: what picking it did, and the order that tells the
    /// bridge, once there is an answer to tell. Leave is answered by the choice picked; a
    /// question by the answer picked, and the agent is told once the last one has an answer
    /// (`questions`).
    ///
    /// `chosen` is whether the person went to that row themself (`returned`).
    pub fn answer(&mut self, index: usize, typed: &str, chosen: bool) -> (Picked, Option<Order>) {
        let Some(asks) = self.live.asks.first() else {
            return (Picked::Nothing, None);
        };
        if self.displayed_request.as_ref() != Some(&asks.request) {
            return (Picked::Nothing, None);
        }
        let request = asks.request.clone();
        let Some(index) = self.returned(&asks.wants, index, typed, chosen) else {
            return (Picked::Nothing, None);
        };
        match &asks.wants {
            Wants::Leave(choices) => match leave_at(choices, index) {
                Some(option) => {
                    let order = Order::Answer { request, option };
                    (Picked::Next { in_words: false }, Some(order))
                }
                None => (Picked::Nothing, None),
            },
            Wants::Answers(questions) => {
                match self
                    .answering
                    .pick(&request, questions, index, typed.trim())
                {
                    Picked::Done { answers, in_words } => {
                        let content = Some(answers);
                        let order = Order::Reply { request, content };
                        (Picked::Next { in_words }, Some(order))
                    }
                    picked => (picked, None),
                }
            }
            Wants::SignIn(ways) => match ways.get(index) {
                Some(way) => {
                    let order = Order::SignIn(way.id.clone());
                    (Picked::Next { in_words: false }, Some(order))
                }
                None => (Picked::Nothing, None),
            },
        }
    }

    /// The row Return picks of those listed for what the agent `wants`, while `typed` is in the
    /// message box: the one at `index`, which is the first unless the person went to another.
    /// Words they typed are no choice of it (`chosen`): "no, stop" is not a yes, and nor is a
    /// message that was being typed when the agent asked. They answer a question that takes
    /// words, and no other. A way of signing in gives the agent nothing, so Return begins it.
    fn returned(&self, wants: &Wants, index: usize, typed: &str, chosen: bool) -> Option<usize> {
        let typed = typed.trim();
        if chosen || typed.is_empty() {
            return Some(index);
        }
        match wants {
            Wants::Leave(_) => None,
            Wants::Answers(questions) => self.answering.in_words(questions, typed),
            Wants::SignIn(_) => Some(index),
        }
    }

    /// Takes in what the agent offers and asks now. The step it asked leave for, and the
    /// one it asks leave for now, are laid out again: what such a step holds shows while it
    /// is asked about.
    fn offered(&mut self, live: Live) {
        let was = self.asked_step();
        self.live = live;
        let asked = self.live.asks.first().map(|asks| &asks.request);
        self.answering.keep_only_for(asked);
        for (part, _) in was.into_iter().chain(self.asked_step()) {
            self.view.forget(part);
        }
    }

    /// Takes in that the conversation's own log was put in the place of the one shown, the
    /// `replaced`th time: the person cleared the conversation or took up an earlier one (or
    /// that could not be done, and the one they left is back). None of what showed is in it,
    /// so the conversation's own log shows from a view begun again, at its end.
    fn begin_again(&mut self, replaced: u64) {
        self.replaced_seen = replaced;
        self.view = View::led(LEAD);
        self.unplaced = true;
        self.lent.clear();
        (self.waits, self.judged, self.editing) = (None, None, None);
    }

    /// Takes in that the parts at `changed` are other than when they were laid out, which
    /// makes `told` changes in all.
    fn revised(&mut self, changed: &[usize], told: u64) {
        for part in changed {
            self.view.forget(*part);
        }
        self.changes_seen = told;
    }

    /// What the app orders the bridge when the person says `text`: an earlier conversation
    /// taken up (`commands::takes_up`), a new one begun (`commands::clears`) or an option set
    /// (`commands::sets`), when that is what it says, else the words said to the agent with
    /// what is attached.
    pub fn order(&self, text: &str) -> Order {
        if commands::clears(&self.live, text) {
            return Order::Fresh;
        }
        if commands::signs_out(&self.live, text) {
            return Order::SignOut;
        }
        if let Some(earlier) = commands::takes_up(&self.live, text) {
            return Order::Earlier(earlier.to_owned());
        }
        match commands::sets(&self.live, text) {
            Some((setting, value)) => set_to(setting, value),
            None => Order::Say {
                text: text.to_owned(),
                files: self.attached.clone(),
            },
        }
    }

    /// The list over a message box whose top is `bottom` under the view's, lit and scrolled
    /// as `place` has it (`commands::lay_out`): what `typed` in the box could be
    /// of what the agent takes by name or the files it could name, as it `offers`; else the
    /// choices the agent gives with what it asks. While the agent asks something, a command or
    /// a file's name being typed is listed in place of the answers, and they are back once
    /// nothing is listed for it: once it is typed out, or Escape put the list away.
    /// The list owns its marks through paint, even if the conversation changes.
    pub fn menu(
        &mut self,
        (typed, offers): (&str, Offers),
        place: Place,
        bottom: f64,
    ) -> Option<Menu> {
        let offered = match offers {
            Offers::Listed => self.offers(typed).0,
            Offers::PutAway => Vec::new(),
        };
        let asks = self.live.asks.first().filter(|_| offered.is_empty());
        let request = asks.map(|ask| &ask.request);
        // What the agent asks anew is listed from its first choice.
        let anew = self.displayed_request.as_ref() != request;
        let place = if anew {
            self.displayed_request = request.cloned();
            Place::TOP
        } else {
            place
        };
        // The folder a file's name is among is listed anew each time one begins.
        if mentions::being_typed(typed).is_none() {
            self.listed = None;
        }
        let (asked, found) = match asks.map(|asks| (asks, &asks.wants)) {
            None => (None, None),
            Some((asks, Wants::Leave(choices))) => {
                let asked = Some(asks.title.clone());
                (Some(asked), Some(commands::choices(choices)))
            }
            Some((asks, Wants::SignIn(ways))) => {
                let asked = Some(asks.title.clone());
                (Some(asked), Some(commands::ways(ways)))
            }
            Some((asks, Wants::Answers(questions))) => {
                let listed = self
                    .answering
                    .listed(&asks.request, questions, typed.trim());
                // The questions are under what they are about, each asked in its row there.
                let (asked, found) = listed.unzip();
                (
                    Some(asked.flatten().or_else(|| Some(asks.title.clone()))),
                    found,
                )
            }
        };
        let by = asks.and_then(|asks| asks.by.as_ref());
        let asked = asked.map(|heading| asked_by(heading, by));
        let lists = match &asked {
            Some(asked) => Lists::Answers(asked.as_deref().filter(|asked| !asked.is_empty())),
            None => Lists::Commands,
        };
        let found = match asked {
            Some(_) => found,
            None => Some(offered),
        };
        let asked = asked.is_some();
        let lit = place.lit.unwrap_or(0);
        let lit = match self.live.asks.first().filter(|_| asked) {
            Some(asks) => self.returned(&asks.wants, lit, typed, place.chosen),
            None => Some(lit),
        };
        let place = Place { lit, ..place };
        let laid = found.and_then(|found| {
            let room = (self.across, bottom);
            commands::lay_out(&found, lists, place, room, &mut typeset::measure)
        });
        let Some(menu) = laid else {
            self.asked_under = None;
            return None;
        };
        self.asked_under = asked.then_some(menu.frame.y);
        Some(Menu {
            lent: Lent::of(&menu.marks),
            row_lent: Lent::of(&menu.row_marks),
            frame: menu.frame,
            view: menu.view,
            length: menu.length,
            rows: menu.rows,
            first: menu.first,
            lit: menu.lit,
            scrolled: menu.scrolled,
            asked,
            anew,
        })
    }

    /// The conversation on screen again in another view: it stays where it was scrolled to
    /// whatever the new view's scrollbar says, and is caught up with what was written since.
    fn back(mut self) -> Self {
        self.unplaced = true;
        self.lively_until = Instant::now() + LINGER;
        self
    }

    /// A provider command that expects words, unless a setting or the list of
    /// earlier conversations has taken its place.
    pub fn takes_input(&self, name: &str) -> bool {
        self.live
            .commands
            .iter()
            .any(|command| command.name == name && command.input)
            && !self.live.settings.iter().any(|setting| setting.id == name)
            && !(name == "resume" && !self.live.earlier.is_empty())
    }

    /// Whether saying `said` asks for files to attach, and is said to nobody
    /// (`commands::attaches`).
    pub fn picks_files(&self, said: &str) -> bool {
        commands::attaches(&self.live, said)
    }

    /// Whether saying `said` saves the conversation as a Markdown file (`export`), which the
    /// agent is not told of.
    pub fn exports(&self, said: &str) -> bool {
        commands::exports(&self.live, said)
    }

    /// Saves the conversation as read so far as a Markdown file named for `title` in its
    /// session's folder, at `seconds` since 1970 (`export`); with no title, for its agent, as
    /// the session is named then. `None` when it is being read this moment or there is no
    /// folder to save it in, and logged when it could not be written.
    pub fn export(&self, title: &str, seconds: i64) -> Option<std::path::PathBuf> {
        let folder = self.folder.as_deref()?;
        let title = Some(title.trim()).filter(|title| !title.is_empty());
        let title = title.unwrap_or(self.held.0.label());
        let language = interface_language();
        let you = strings::text(language, strings::key::SESSIONS_EXPORT_YOU);
        let named = (you, self.held.0.label());
        let written = self.with_parts(|parts| export::markdown(parts, title, named))?;
        export::save(folder, title, &written, seconds)
            .inspect_err(|why| {
                eprintln!(
                    "the conversation was not saved in {}: {why}",
                    folder.display()
                )
            })
            .ok()
    }

    /// `order` was just given to the bridge: the view goes to the end, where what was said
    /// will show, and the log is caught up for a moment even if the bridge is slow to report
    /// that it works. What was typed and attached went with words said, and stays for the
    /// next ones when the order was something else, such as an option set from the list.
    pub fn said(&mut self, order: &Order) {
        if let Order::Say { .. } = order {
            self.draft.clear();
            self.attached.clear();
            self.gap.said();
            self.sending.said(Instant::now());
        }
        self.view.go_to_end();
        self.lively_until = Instant::now() + LINGER;
    }

    /// What shows in a view `width` × `height` with the scrollbar at `wanted` (`View::show`),
    /// and the line at its bottom, while the agent is `working` or not: no parts until something
    /// said has been read. While the history is being read this moment, it is what was last shown.
    pub fn show(&mut self, (width, height): Room, wanted: f64, working: bool) -> Showing<'_> {
        let (left, across) = column(width);
        (self.left, self.across) = (left, across);
        let wanted = if std::mem::take(&mut self.unplaced) {
            self.view.shown().offset
        } else {
            wanted
        };
        let over_asked = self.asked_under.map(|list| (list - ASKED_OVER).max(0.0));
        let height = over_asked.map_or(height, |over| height.min(over));
        let language = interface_language();
        let reading = self.reading.clone();
        let reading = reading.as_ref().and_then(unless_read);
        self.missed = self.reading.is_some() && reading.is_none();
        let full = reading
            .as_ref()
            .and_then(|reading| reading.log().context_full());
        let left = self.left_running.as_deref();
        let line = status_line(across, height, (language, left, full));
        let under = line.as_ref().map_or(0.0, |(_, room)| *room);
        self.scrolls_in = height - under;
        if let Some(reading) = &reading {
            self.wait_on(reading.log().parts(), working);
            if !reading.log().parts().is_empty() {
                self.lay_out(reading, (across, self.scrolls_in), wanted);
            }
        }
        self.status = line.map(|(mark, _)| Lent::of(&[mark]));
        self.showing()
    }

    // MARK: The gap check

    /// Keeps `text` as what is typed in the message box and not said yet, which changed at
    /// `now` when it is other than it was.
    pub fn keep_draft(&mut self, text: &str, now: Instant) {
        if self.draft != text {
            text.clone_into(&mut self.draft);
            self.gap.typed(text, now);
        }
    }

    /// Words heard are about to be put in the message box (ADR-0022).
    pub fn heard(&mut self) {
        self.gap.heard();
    }

    /// Settles what the gap check's line does at `now` (`Gap::settle`), with `over` what the
    /// shell shows over the box. Everything else that wants the room over the box comes first:
    /// what the agent asks, a list of commands, skills or files for what is typed, the list the
    /// button opened, and a receipt being sent back, whose next receipt says what was checked.
    /// The tray and the tiles stand over the line.
    pub fn settle_gap(&mut self, over: Over, now: Instant) -> Settled {
        let language = interface_language();
        let typing = commands::being_typed(&self.draft).is_some()
            || mentions::being_typed(&self.draft).is_some()
            || self.names_skill();
        let sent_back = strings::text(language, strings::key::SESSIONS_RECEIPT_SENT_BACK);
        let taken = typing
            || !self.live.asks.is_empty()
            || over == Over::List
            || self.draft.starts_with(sent_back);
        let room = if taken {
            gap::Room::Taken
        } else {
            gap::Room::Free
        };
        self.gap.settle(room, now, language)
    }

    /// The folder the session was started in is looked in for its checks, never above
    /// `ceiling`, the folder of the drive, on the reading thread; with none, nothing is found.
    pub fn look_for_checks(&mut self, ceiling: Option<std::path::PathBuf>) {
        let Some(folder) = self.folder.clone() else {
            self.gap.nowhere();
            return;
        };
        let ceiling = ceiling.unwrap_or_else(|| folder.clone());
        self.gap.look(folder, ceiling);
    }

    /// Whether a line shows over the message box: the one that says something said is edited
    /// (`edit`), else the gap check's, as last settled.
    pub fn gap_shows(&self) -> bool {
        self.editing.is_some() || self.gap.shows().is_some()
    }

    /// The marks of the line over the message box at `line`, from the view's top left corner,
    /// while one shows: that something said is edited, else the gap check's.
    pub fn gap_marks(&self, line: Frame) -> Option<Lent> {
        if self.editing.is_some() {
            let words = strings::text(interface_language(), strings::key::SESSIONS_EDIT_LINE);
            return Some(Lent::of(&edit_line(words, line, &mut typeset::measure)));
        }
        let offer = self.gap.shows()?;
        Some(Lent::of(&gap_line(offer, line, &mut typeset::measure)))
    }

    /// The person took the gap check's line: what the message box holds then, `typed` with
    /// the line's sentence after it. `None` while the line does not show, or says that
    /// something said is edited.
    pub fn take_gap(&mut self, typed: &str) -> Option<String> {
        if self.editing.is_some() {
            return None;
        }
        self.gap.take(typed)
    }

    // MARK: The tray

    /// How many lines the tray over the message box takes now (`layout::tray_lines`): none
    /// while no agent the conversation's agent started works, waits on the person, or ended a
    /// moment ago.
    pub fn tray_lines(&mut self) -> usize {
        self.find_tray(now());
        tray_lines(&self.tray, self.tray_open)
    }

    /// Finds the agents in the tray at `now`, milliseconds since 1970, unless the log is being
    /// read this moment: then they are those last found. With none, the tray is gone: closed
    /// again, and nothing of where it was takes a press, which is the conversation's again.
    fn find_tray(&mut self, now: u64) {
        let reading = self.reading.as_ref().and_then(unless_read);
        if let Some(reading) = reading {
            self.tray = reading.agents_that(|state, ended| in_tray(state, ended, now));
        }
        if self.tray.is_empty() {
            (self.tray_open, self.tray_pointed) = (false, None);
            (self.tray_frame, self.tray_lent) = (None, None);
            self.tray_presses.clear();
        }
    }

    /// Lays the tray out at `frame`, from the view's top left corner, at `now`: its marks are lent
    /// until it is next laid out.
    pub fn tray_at(&mut self, frame: Frame) -> TrayShown<'_> {
        let now = now();
        self.find_tray(now);
        let language = interface_language();
        let state = (self.tray_open, self.tray_pointed.as_deref());
        let top = (frame.y, frame.width);
        let laid = tray(
            &self.tray,
            state,
            top,
            (now, language),
            &mut typeset::measure,
        );
        self.tray_frame = Some(frame);
        self.tray_presses = laid.presses;
        TrayShown {
            lent: self.tray_lent.insert(Lent::of(&laid.marks)),
            changes_in: tray_changes_in(&self.tray, now),
        }
    }

    /// The pointer is at (`x`, `y`) of the view, from its top left corner: on an agent's row of
    /// the tray as last laid out, or not. True when that is another agent's than it was, and the
    /// tray is to be drawn again.
    pub fn tray_point(&mut self, x: f64, y: f64) -> bool {
        let tray = self.tray_frame.filter(|tray| inside(tray, x, y));
        let on = tray.and_then(|tray| tray_agent_at(&self.tray, self.tray_open, y - tray.y));
        let on = on.map(str::to_owned);
        std::mem::replace(&mut self.tray_pointed, on.clone()) != on
    }

    /// What a press at (`x`, `y`) of the view, from its top left corner, is on of the tray as
    /// last laid out.
    pub fn on_tray(&self, x: f64, y: f64) -> Option<OnTray> {
        let left = self.tray_frame?.x;
        let presses = self.tray_presses.iter();
        let mut on = presses.filter(|(square, _)| inside(square, x - left, y));
        on.next().map(|(_, on)| on.clone())
    }

    /// Where the tray was last laid out, from the view's top left corner.
    pub fn tray_frame(&self) -> Option<Frame> {
        self.tray_frame
    }

    /// The tray shows a row for every agent in it, or only the first few again.
    pub fn open_tray(&mut self) {
        self.tray_open = !self.tray_open;
    }

    // MARK: A receipt that waits on the person

    /// Takes in which part of `parts` waits on the person as a receipt would (`waiting`) while
    /// the agent is `working` or not. The part that did and the one that does are laid out
    /// again: the buttons that judge a receipt come and go with it.
    fn wait_on(&mut self, parts: &[Part], working: bool) {
        let waits = self.waiting(parts, working);
        if waits != self.waits {
            for part in [self.waits, waits].into_iter().flatten() {
                self.view.forget(part);
            }
            self.waits = waits;
        }
    }

    /// The part of `parts` that waits on the person as a receipt would: the last, while it is
    /// what the agent said, its turn is over (it is not `working`), it asks nothing, and the
    /// person has not approved it. What it said is a receipt when it holds pictures or films
    /// (`layout::pieces`), which the layout finds.
    fn waiting(&self, parts: &[Part], working: bool) -> Option<usize> {
        let last = parts.len().checked_sub(1)?;
        let said = matches!(parts[last], Part::Said { .. });
        let judged = self.judged == Some(parts.len());
        (said && !working && self.live.asks.is_empty() && !judged).then_some(last)
    }

    /// The buttons under the receipt that waits on the person, from the column's left edge and
    /// the view's top, while all of them are in view as last shown.
    fn verdict_in_view(&self) -> Option<Verdict> {
        let part = self.waits?;
        let verdict = self.view.laid(part)?.verdict?;
        let at = self.view.shown().parts.iter().find(|at| at.part == part)?;
        let down = |square: Frame| Frame {
            y: square.y + at.top,
            ..square
        };
        let (approve, send_back) = (down(verdict.approve), down(verdict.send_back));
        let shows = approve.y >= 0.0 && approve.y + approve.height <= self.scrolls_in;
        shows.then_some(Verdict { approve, send_back })
    }

    /// Whether a receipt waits on the person with its buttons in view and nothing attached to
    /// the next thing said: Return in an empty box approves it and Escape sends it back.
    pub fn awaits(&self) -> bool {
        self.verdict_in_view().is_some() && !self.has_files()
    }

    /// The button that judges a receipt at (`x`, `y`) of the view last shown, `x` from the
    /// column's left edge and `y` from the view's top: which, and its square there.
    pub fn verdict_at(&self, x: f64, y: f64) -> Option<(Judgement, Frame)> {
        self.verdict_in_view()?.at(x, y)
    }

    /// The person approved the receipt that waits on them, and the agent was told: its buttons
    /// go until what they said is read back, so a second press tells it nothing twice, and the
    /// view goes to the end, where what they said will show.
    pub fn approved(&mut self) {
        self.judged = self.with_parts(<[Part]>::len);
        if let Some(part) = self.waits.take() {
            self.view.forget(part);
        }
        self.view.go_to_end();
        self.lively_until = Instant::now() + LINGER;
    }

    /// Has the view show the parts of `reading`, and lends the marks of the parts that are
    /// in it.
    fn lay_out(&mut self, reading: &Reading, room: Room, wanted: f64) {
        let language = interface_language();
        let (asked, waits) = (self.asked_step(), self.waits);
        let looks = crate::started().map(|app| Looks::of(&app.theme.relock()));
        let made = crate::diagram::made() + self.files.changes();
        self.view.colour(looks, made);
        let (sources, files) = (self.view.sources().clone(), self.files.clone());
        let mut laid_again = Vec::new();
        let log = reading.log();
        let lay = &mut |at: usize, part: &Part, unfolded: Unfolded| {
            laid_again.push(at);
            let opened = opened(log, at, unfolded, (asked, waits), (looks, &sources, &files));
            lay_out(part, &opened, room.0, language, &mut typeset::measure)
        };
        self.view.show(log.parts(), room, wanted, lay);
        let in_view: Vec<usize> = self.view.shown().parts.iter().map(|at| at.part).collect();
        self.lent
            .retain(|at, _| in_view.contains(at) && !laid_again.contains(at));
        for at in in_view {
            if let (false, Some(marks)) = (self.lent.contains_key(&at), self.view.drawn(at)) {
                self.lent.insert(at, Lent::of(&marks));
            }
        }
    }

    fn showing(&self) -> Showing<'_> {
        let shown = self.view.shown();
        let parts: Vec<(f64, &Lent)> = shown
            .parts
            .iter()
            .filter_map(|at| Some((at.top, self.lent.get(&at.part)?)))
            .collect();
        Showing {
            left: self.left,
            parts,
            status: self.status.as_ref(),
            view: self.scrolls_in,
            length: shown.length,
            offset: shown.offset,
        }
    }
}

/// The order that sets the agent's option `setting` to the value `value`: its mode, a value it
/// lists, or on or off, which the agent is told as true or false.
fn set_to(setting: &Setting, value: &str) -> Order {
    let option = setting.id.clone();
    match setting.kind {
        Kind::Mode => Order::Mode(value.to_owned()),
        Kind::Choice => Order::Set {
            option,
            value: value.into(),
        },
        Kind::Switch => Order::Set {
            option,
            value: (value == SWITCHED_ON).into(),
        },
    }
}

/// How the steps of part `at` of `log` show: as the person has them `unfolded`, and with what
/// the step `asked` leave for holds, while it is one of them; and whether it is the part that
/// `waits` on the person, as a receipt would (`OnScreen::waiting`).
pub(super) fn opened(
    log: &Log,
    at: usize,
    unfolded: Unfolded,
    (asked, waits): (Option<(usize, usize)>, Option<usize>),
    (looks, sources, files): (Option<Looks>, &BTreeSet<u64>, &Files),
) -> Opened {
    let asked = asked.filter(|(part, _)| *part == at).map(|(_, step)| step);
    let shows = |step: usize| asked == Some(step) || unfolded.steps.contains(&step);
    let holds = log.holding(at).map(|step| {
        let held = shows(step).then(|| log.held_by(at, step));
        (step, held.flatten())
    });
    Opened {
        listed: unfolded.listed || asked.is_some(),
        holds: holds.collect(),
        answer: super::layout::ends_turn(log.parts(), at),
        awaits: waits == Some(at),
        looks,
        sources: sources.clone(),
        files: files.clone(),
    }
}

/// What the bridge is ordered for the conversation of `log` to be as it was before what the
/// person said in part `part`: the agent goes back to the place it named before those words;
/// or, before the first thing said in a log read from its start, a new conversation begins,
/// which is what there was before it. None for words neither is so of.
fn goes_back(log: &Log, part: usize) -> Option<Order> {
    if let Some(place) = log.back_to(part) {
        return Some(Order::Back(place.to_owned()));
    }
    let said = |part: &Part| matches!(part, Part::You { .. });
    let first = log.parts().iter().position(said) == Some(part);
    (first && log.from_start()).then_some(Order::Fresh)
}

/// Whether an agent that stands so is in the tray at `now`, milliseconds since 1970: one at
/// work or waiting on the person, or one that `ended` less than `TRAY_LINGERS` before.
fn in_tray(state: SubState, ended: Option<u64>, now: u64) -> bool {
    state.busy() || ended.is_some_and(|ended| now.saturating_sub(ended) < TRAY_LINGERS)
}

/// In how many milliseconds from `now` the tray of `agents` says something else though nothing
/// is heard of them: the clock of one that goes on shows its next second, and one that ended
/// goes. `None` for never.
fn tray_changes_in(agents: &[Sub], now: u64) -> Option<u64> {
    let next = |sub: &Sub| match (sub.ended, sub.began) {
        (Some(ended), _) => ended.saturating_add(TRAY_LINGERS).checked_sub(now),
        (None, Some(began)) => Some(1000 - now.saturating_sub(began) % 1000),
        (None, None) => None,
    };
    agents
        .iter()
        .filter_map(next)
        .filter(|left| *left > 0)
        .min()
}

/// Now, in milliseconds since 1970, as the bridge's log says when (`northroom_bridge::log::AT`).
/// The time now in whole seconds since 1970.
fn seconds_now() -> i64 {
    i64::try_from(now() / 1000).unwrap_or(i64::MAX)
}

fn now() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    u64::try_from(since.unwrap_or_default().as_millis()).unwrap_or(u64::MAX)
}

/// Whether (`x`, `y`) is inside `frame`.
fn inside(frame: &Frame, x: f64, y: f64) -> bool {
    (frame.x..frame.x + frame.width).contains(&x) && (frame.y..frame.y + frame.height).contains(&y)
}

/// What the person said in `parts` `back` times before the last thing they said.
fn recalled_in(parts: &[Part], back: usize) -> Option<String> {
    let said = parts.iter().rev().filter_map(|part| match part {
        Part::You { text, .. } if !text.is_empty() => Some(text),
        _ => None,
    });
    said.into_iter().nth(back).cloned()
}

/// `reading`, unless its history is being read this moment: the thread that draws waits for
/// no file.
fn unless_read(reading: &Read) -> Option<MutexGuard<'_, Reading>> {
    match reading.try_lock() {
        Ok(reading) => Some(reading),
        Err(TryLockError::Poisoned(held)) => Some(held.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

/// The name of the file at `path`.
fn named(path: &str) -> String {
    let name = std::path::Path::new(path).file_name();
    name.map_or_else(
        || path.to_owned(),
        |name| name.to_string_lossy().into_owned(),
    )
}

/// How the tile of the file attached at `path` shows it: as the picture, when it is one the
/// platform decodes (`workspace::decodes_still`), else by its name.
/// What stands over what is asked in the message box, `heading`: under the name of the agent
/// that asks, `by`, when it is one the conversation's agent started.
fn asked_by(heading: Option<String>, by: Option<&(String, String)>) -> Option<String> {
    let Some((_, name)) = by else {
        return heading;
    };
    let language = interface_language();
    let name = match name.is_empty() {
        true => strings::text(language, strings::key::SESSIONS_AGENT_UNTITLED).to_owned(),
        false => name.clone(),
    };
    Some(match heading.filter(|heading| !heading.is_empty()) {
        Some(heading) => strings::format(
            language,
            strings::key::SESSIONS_AGENT_ASKS,
            &[("name", &name), ("asked", &heading)],
        ),
        None => name,
    })
}

pub(super) fn tile_of(path: &str) -> Attached {
    let ending = std::path::Path::new(path).extension();
    let ending = ending.map(|ending| ending.to_string_lossy().to_lowercase());
    if ending.is_some_and(|ending| crate::workspace::decodes_still(&ending)) {
        Attached::Picture(path.to_owned())
    } else {
        Attached::File(named(path))
    }
}

// MARK: Which sessions show as one

/// The conversation session `id` is, when the bridge runs its agent, here or on another
/// computer, and has said which conversation it keeps.
fn held_by(id: &str) -> Option<Held> {
    let drawn = app().sessions.relock().get(id)?.drawn()?;
    Some((drawn.agent, drawn.conversation))
}

/// The conversation the terminal on screen as `number` shows in its place, and whether its
/// agent is working. `None` when it is a terminal and nothing else. One put away when the
/// session's last view went is on screen again as it was.
pub(super) fn wanted(number: u64) -> Option<(Held, bool)> {
    let id = app().shown_terminals.relock().file(number)?.to_owned();
    let held = held_by(&id)?;
    bring_back(number, &id, &held);
    Some((held, works(number)))
}

/// What the agent of the terminal on screen as `number` left running in the background, in
/// words; `None` for nothing, and while it works.
pub(super) fn left_running(number: u64) -> Option<String> {
    let jobs = with_shown(number, crate::terminal::Terminal::jobs)?;
    crate::sessions::jobs_words(&jobs, interface_language())
}

/// Whether the agent of the terminal on screen as `number` is working.
pub(super) fn works(number: u64) -> bool {
    let activity = with_shown(number, crate::terminal::Terminal::activity);
    matches!(activity, Some(Activity::Working | Activity::Starting))
}

// MARK: The conversations on screen

static ON_SCREEN: Mutex<BTreeMap<u64, OnScreen>> = Mutex::new(BTreeMap::new());

fn on_screen() -> MutexGuard<'static, BTreeMap<u64, OnScreen>> {
    ON_SCREEN.relock()
}

/// Runs `action` on the conversation `held` that terminal `number` shows, put on screen when
/// it was not; one begun for another conversation starts over.
pub(super) fn with<T>(number: u64, held: Held, action: impl FnOnce(&mut OnScreen) -> T) -> T {
    let known = |shown: &OnScreen| shown.held == held;
    // Asked first: no session is asked anything while the conversations are held.
    let far = match on_screen().get(&number).is_some_and(known) {
        true => None,
        false => crate::started().and_then(|_| with_shown(number, far_files).flatten()),
    };
    let mut all = on_screen();
    if all.get(&number).is_some_and(|shown| shown.held != held) {
        all.remove(&number);
    }
    action(all.entry(number).or_insert_with(|| {
        let mut shown = OnScreen::of(held);
        if let Some((files, folder)) = far {
            shown.files = files;
            folder
                .into_iter()
                .for_each(|folder| shown.named_from(folder));
        }
        shown
    }))
}

/// Whose files the session of `terminal` names, and where the folder it started in is here,
/// when it runs on another computer.
fn far_files(terminal: &crate::terminal::Terminal) -> Option<(Files, Option<std::path::PathBuf>)> {
    let files = terminal.files();
    files.far()?;
    Some((files, terminal.started_in()))
}

/// Runs `action` on the conversation terminal `number` shows, when it shows one.
pub(super) fn shown<T>(number: u64, action: impl FnOnce(&mut OnScreen) -> T) -> Option<T> {
    on_screen().get_mut(&number).map(action)
}

/// The answer being read aloud, by the conversation it is in and the part it ends with. One
/// for the app, as the voice is, and not a view's: the view that shows the conversation next
/// (a tab shown again) knows it too.
static ALOUD: Mutex<Option<(Held, usize)>> = Mutex::new(None);

/// Whether the answer part `part` ends, in the conversation terminal `number` shows, is the
/// one being read aloud.
pub(super) fn reads_aloud(number: u64, part: usize) -> bool {
    let held = shown(number, |shown| shown.held.clone());
    held.is_some_and(|held| *ALOUD.relock() == Some((held, part)))
}

/// That answer is the one being read aloud from now on.
pub(super) fn read_aloud(number: u64, part: usize) {
    if let Some(held) = shown(number, |shown| shown.held.clone()) {
        *ALOUD.relock() = Some((held, part));
    }
}

/// The voice read all it was given, or was stopped: no answer is being read aloud.
pub(super) fn read_out() {
    *ALOUD.relock() = None;
}

/// Takes terminal `number`'s conversation off screen.
pub(super) fn forget(number: u64) {
    on_screen().remove(&number);
}

/// The conversations whose view went, by their session: each kept as it was, read as far as
/// it was and scrolled where it was, for the view that shows the session next (a tab shown
/// again makes its view again). None is caught up while it is here.
static PUT_AWAY: Mutex<BTreeMap<String, OnScreen>> = Mutex::new(BTreeMap::new());

/// Takes terminal `number`'s conversation off screen as its view goes, and keeps it for the
/// session's next view. Those of sessions that ended are let go. True when an answer of this
/// conversation was being read aloud and its session ended: it is read no further.
pub(super) fn put_away(number: u64) -> bool {
    let Some(shown) = on_screen().remove(&number) else {
        return false;
    };
    let id = app()
        .shown_terminals
        .relock()
        .file(number)
        .map(str::to_owned);
    let open: Vec<String> = {
        let kept: Vec<String> = PUT_AWAY.relock().keys().cloned().collect();
        let sessions = app().sessions.relock();
        kept.into_iter()
            .filter(|id| sessions.get(id).is_some())
            .collect()
    };
    let ended = {
        let sessions = app().sessions.relock();
        id.as_ref().is_some_and(|id| sessions.get(id).is_none())
    };
    let silenced = ended && silence(&shown.held);
    let mut kept = PUT_AWAY.relock();
    kept.retain(|id, _| open.contains(id));
    if let Some(id) = id {
        kept.insert(id, shown.put_away());
    }
    silenced
}

/// No answer of the conversation `held` is being read aloud any more. True when one was.
fn silence(held: &Held) -> bool {
    let mut aloud = ALOUD.relock();
    let was = aloud.as_ref().is_some_and(|(read, _)| read == held);
    if was {
        *aloud = None;
    }
    was
}

/// Puts the conversation `held` kept for session `id` on screen again for terminal `number`,
/// when that shows none yet.
fn bring_back(number: u64, id: &str, held: &Held) {
    let mut all = on_screen();
    if all.contains_key(&number) {
        return;
    }
    // A replacement can draw before the previous view is dropped (e.g. sidebar
    // toggled). Hand over the live state, including unsent files and scroll position.
    if let Some(previous) = take_previous(&mut all, number, held) {
        all.insert(number, previous.back());
        return;
    }
    let Some(kept) = PUT_AWAY.relock().remove(id) else {
        return;
    };
    if kept.held == *held {
        all.insert(number, kept.back());
    }
}

/// Terminal numbers increase as views are made. An older view cannot take a
/// conversation back from its replacement.
fn take_previous(all: &mut BTreeMap<u64, OnScreen>, number: u64, held: &Held) -> Option<OnScreen> {
    let previous = all
        .range(..number)
        .rev()
        .find(|(_, view)| &view.held == held)?
        .0;
    let previous = *previous;
    all.remove(&previous)
}

// MARK: Keeping them read

static READER: OnceLock<thread::Thread> = OnceLock::new();

/// Has the conversations on screen caught up now, on the reading thread.
pub(super) fn stir() {
    READER
        .get_or_init(|| {
            thread::Builder::new()
                .name("conversations".to_owned())
                .spawn(read_on)
                .expect("the thread that reads conversations")
                .thread()
                .clone()
        })
        .unpark();
}

/// Catches the conversations on screen up, never more often than `beat` says, for as long as
/// one of them is lively; then waits to be stirred.
fn read_on() {
    loop {
        let lively = catch_all_up();
        // Named, so the conversations are let go before the sleep: held through it, they would
        // stop the window's drawing for as long.
        let rest = beat(on_screen().values());
        thread::sleep(rest);
        if !lively {
            thread::park();
        }
    }
}

/// How long until the conversations `shown` are caught up again: sooner while the agent of one
/// is opening, for as long as that one is lively.
fn beat<'a>(mut shown: impl Iterator<Item = &'a OnScreen>) -> Duration {
    let now = Instant::now();
    match shown.any(|shown| options::opens(&shown.live) && now < shown.lively_until) {
        true => OPENING_BEAT,
        false => BEAT,
    }
}

/// Looks in the folders of the conversations on screen whose gap check wants their checks
/// (`gap::find`), and has the window drawn again for each.
fn look_for_checks() {
    let wanted: Vec<_> = on_screen()
        .iter_mut()
        .filter_map(|(number, shown)| {
            let wanted = shown.gap.take_wanted()?;
            Some((*number, wanted, shown.files.clone()))
        })
        .collect();
    for (number, (folder, ceiling), files) in wanted {
        let found = move |found| {
            shown(number, |shown| shown.gap.found(found));
            crate::terminal::draw_again();
        };
        // Another computer looks in its own folder, and says what it found when it has.
        match files.far() {
            None => found(gap::find(&folder, &ceiling)),
            Some(far) => far.checks(Box::new(found)),
        }
    }
}

/// True while any conversation on screen is still to be caught up again.
fn catch_all_up() -> bool {
    look_for_checks();
    let watched: Vec<(u64, Watched)> = on_screen()
        .iter()
        .map(|(number, shown)| {
            let watched = Watched {
                held: shown.held.clone(),
                reading: shown.reading.clone(),
                revision: shown.live.revision,
                changes_seen: shown.changes_seen,
                replaced_seen: shown.replaced_seen,
                opens: options::opens(&shown.live),
                looked: shown.usual.is_some(),
                far: shown.files.far().is_some(),
            };
            (*number, watched)
        })
        .collect();
    let mut lively = false;
    for (number, watched) in watched {
        lively |= catch_up(number, watched);
    }
    lively
}

/// One conversation on screen, as the reading thread found it: which it is, its log as far
/// as it is found, which state of what the agent offers and asks it keeps, how many changes
/// to parts already read it has taken in, how many times it took in that the log was replaced,
/// whether its agent `opens`, whether what the next one opens with was `looked` for, and whether
/// it is in another computer's session.
struct Watched {
    held: Held,
    reading: Option<Read>,
    revision: u64,
    changes_seen: u64,
    replaced_seen: u64,
    opens: bool,
    looked: bool,
    far: bool,
}

/// What the reading thread found of a conversation on screen: its log, how many times the log
/// was replaced when that is more than the view took in, what its agent offers and asks when
/// that changed, what that agent's next one opens with when that was looked for, the parts
/// changed (with how many changes there have been), and whether its agent works.
struct Found {
    reading: Option<Read>,
    replaced: Option<u64>,
    live: Option<Live>,
    usual: Option<Vec<Setting>>,
    revised: (Vec<usize>, u64),
    working: bool,
}

impl OnScreen {
    /// Takes in what the reading thread `found` at `now`. True while it is to be caught up
    /// again.
    fn take_in(&mut self, found: Found, now: Instant) -> bool {
        self.reading = found.reading;
        if let Some(replaced) = found.replaced {
            self.begin_again(replaced);
        }
        if let Some(live) = found.live {
            self.offered(live);
        }
        if found.usual.is_some() {
            self.usual = found.usual;
        }
        let (revised, told) = found.revised;
        self.revised(&revised, told);
        if found.working {
            self.lively_until = now + LINGER;
        }
        now < self.lively_until
    }
}

/// What `agent`'s next conversation opens with, from what this computer's bridge `keeps_in` its
/// folder; for a session on another computer, as that one last said.
fn usual(keeps_in: &std::path::Path, agent: Agent, far: bool) -> Vec<Setting> {
    let next = match far {
        false => agent.bridged().map(|agent| next::read(keeps_in, agent)),
        true => crate::sessions::starts::shown().map(|there| there.next_of(agent)),
    };
    next.map(|next| opens_with(&next)).unwrap_or_default()
}

/// Finds the log of the conversation terminal `number` shows, when it is not found yet,
/// and reads what was written to it since. True while it is to be caught up again.
fn catch_up(number: u64, watched: Watched) -> bool {
    let Watched { held, reading, .. } = &watched;
    let (held, reading) = (held.clone(), reading.clone());
    let found = reading.is_none();
    // Where the log is kept: the bridge's own folder, or the copies of another computer's.
    let keeps_in = with_shown(number, crate::terminal::Terminal::drawn)
        .flatten()
        .map(|drawn| drawn.keeps_in);
    let reading = reading.or_else(|| {
        let keeps_in = keeps_in.as_ref()?;
        app().conversations.bridged(keeps_in, &held.1)
    });
    // A log another view had already read grows by nothing and still says something.
    let mut changed = reading.as_ref().is_some_and(grows) || (found && reading.is_some());
    let live = reading
        .as_ref()
        .and_then(|reading| offers(reading, watched.revision));
    let replaced = reading
        .as_ref()
        .and_then(|reading| replaced(reading, watched.replaced_seen));
    let (revised, told) = reading.as_ref().map_or((Vec::new(), 0), |reading| {
        revised(reading, watched.changes_seen)
    });
    let opens = live.as_ref().map_or(watched.opens, options::opens);
    // Looked for anew as the agent begins to open, since something else may have been picked, and
    // once it is open, since it may be the first to say.
    let looks = !watched.looked || opens != watched.opens;
    let usual = keeps_in
        .filter(|_| looks)
        .map(|keeps_in| usual(&keeps_in, held.0, watched.far));
    changed |= replaced.is_some() || live.is_some() || !revised.is_empty() || usual.is_some();
    let found = Found {
        reading,
        replaced,
        live,
        usual,
        revised: (revised, told),
        working: works(number),
    };
    let now = Instant::now();
    let lively = shown(number, |shown| {
        changed |= std::mem::take(&mut shown.missed);
        shown.held != held || shown.take_in(found, now)
    });
    if changed {
        crate::terminal::draw_again();
    }
    lively.unwrap_or(false)
}

/// What the agent offers and asks in `reading`'s log, when that is another state than the
/// one `kept`.
fn offers(reading: &Read, kept: u64) -> Option<Live> {
    let reading = reading.relock();
    let live = reading.live();
    (live.revision != kept).then(|| live.clone())
}

/// How many times `reading`'s log was put in the place of the one shown, when that is another
/// count than the one `seen`.
fn replaced(reading: &Read, seen: u64) -> Option<u64> {
    Some(reading.relock().replaced()).filter(|replaced| *replaced != seen)
}

/// The parts of `reading`'s log changed after they were first read, since `seen` such changes
/// were taken in, and how many changes there have been.
fn revised(reading: &Read, seen: u64) -> (Vec<usize>, u64) {
    reading.relock().log().changed_since(seen)
}

/// Reads what was written to `reading`'s log since it was last read. True when that added to
/// what was said or done.
fn grows(reading: &Read) -> bool {
    // The thread that draws gives up on a reading in use, and a computer that saves power wakes
    // the two threads together: the reading is held only when there is something to read.
    let (file, read) = reading.relock().read_to();
    if std::fs::metadata(file).is_ok_and(|now| now.len() == read) {
        return false;
    }
    let mut reading = reading.relock();
    let before = reading.extent();
    reading.catch_up();
    reading.extent() != before
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;

    #[test]
    fn replacing_a_view_before_it_is_dropped_keeps_the_draft_and_files() {
        let held = (Agent::Claude, "one".to_owned());
        let mut shown = OnScreen::of(held.clone());
        shown.draft = "unsent".into();
        shown.attach(["image.png".into()]);
        let mut all = BTreeMap::from([(7, shown)]);
        assert!(take_previous(&mut all, 6, &held).is_none());
        assert!(take_previous(&mut all, 8, &(Agent::Claude, "two".into())).is_none());
        let replacement = take_previous(&mut all, 8, &held).unwrap().back();
        assert_eq!(replacement.draft, "unsent");
        assert_eq!(replacement.attached, ["image.png"]);
        assert!(all.is_empty());
    }

    #[test]
    fn what_an_agent_the_agent_started_asks_has_that_agent_s_name_over_it() {
        let by = ("child".to_owned(), "Read the app log".to_owned());
        assert_eq!(
            asked_by(Some("Run ls".into()), Some(&by)).as_deref(),
            Some("Read the app log asks: Run ls")
        );
        assert_eq!(
            asked_by(None, Some(&by)).as_deref(),
            Some("Read the app log")
        );
        let untitled = ("child".to_owned(), String::new());
        assert_eq!(
            asked_by(Some("Run ls".into()), Some(&untitled)).as_deref(),
            Some("Agent asks: Run ls")
        );
        // What the conversation's own agent asks is as it was.
        assert_eq!(
            asked_by(Some("Run ls".into()), None).as_deref(),
            Some("Run ls")
        );
    }

    #[test]
    fn a_press_takes_off_only_the_file_it_is_on_and_pictures_show_as_themselves() {
        let mut shown = OnScreen::of((Agent::Claude, "one".to_owned()));
        shown.attach([
            "/Desktop/Screenshot 1.png".into(),
            "/Desktop/Screenshot 2.PNG".into(),
            "/notes/plan.md".into(),
        ]);
        assert_eq!(
            shown.tiles(),
            [
                Attached::Picture("/Desktop/Screenshot 1.png".into()),
                Attached::Picture("/Desktop/Screenshot 2.PNG".into()),
                Attached::File("plan.md".into()),
            ]
        );
        assert!(shown.detach(0));
        assert_eq!(
            shown.attached,
            ["/Desktop/Screenshot 2.PNG", "/notes/plan.md"]
        );
        assert!(!shown.detach(2));
        assert!(shown.detach(1));
        assert!(shown.detach(0));
        assert!(shown.tiles().is_empty());
    }

    #[test]
    fn only_the_last_words_of_a_finished_turn_wait_on_the_person_until_they_approve() {
        use crate::sessions::history::{Ask, Choice};
        let said = |text: &str| Part::Said {
            text: text.to_owned(),
        };
        let mut parts = vec![
            Part::You {
                text: "Fade the tabs".to_owned(),
                pictures: Vec::new(),
            },
            said("Done."),
        ];
        let mut shown = OnScreen::of((Agent::Claude, "one".to_owned()));
        assert_eq!(shown.waiting(&parts, false), Some(1));
        // Not while the agent works, nor while it asks something.
        assert_eq!(shown.waiting(&parts, true), None);
        shown.live.asks.push(Ask {
            request: 7.into(),
            title: "Run ls?".into(),
            wants: Wants::Leave(vec![Choice {
                id: "once".into(),
                name: "Allow".into(),
                allows_once: true,
            }]),
            step: None,
            by: None,
        });
        assert_eq!(shown.waiting(&parts, false), None);
        shown.live.asks.clear();
        // Nor when the turn ended on a step, or on what the person said.
        parts.push(Part::Did {
            steps: vec!["Read notes.md".to_owned()],
        });
        assert_eq!(shown.waiting(&parts, false), None);
        parts.pop();
        // Taken in, the part that waits is laid out again; approved, it waits no more until
        // the conversation has moved on.
        shown.wait_on(&parts, false);
        assert_eq!(shown.waits, Some(1));
        shown.judged = Some(parts.len());
        assert_eq!(shown.waiting(&parts, false), None);
        parts.push(Part::You {
            text: "Approved. Commit it.".to_owned(),
            pictures: Vec::new(),
        });
        parts.push(said("Committed."));
        assert_eq!(shown.waiting(&parts, false), Some(3));
        // With nothing laid out yet, no buttons are in view, so no key judges anything.
        assert!(!shown.awaits());
        assert_eq!(shown.verdict_at(10.0, 10.0), None);
    }

    #[test]
    fn up_in_an_empty_box_goes_back_through_what_the_person_said_newest_first() {
        let you = |text: &str| Part::You {
            text: text.to_owned(),
            pictures: Vec::new(),
        };
        let parts = [
            you("first"),
            Part::Said {
                text: "Done.".to_owned(),
            },
            you("second"),
            Part::Did {
                steps: vec!["Read notes.md".to_owned()],
            },
        ];
        assert_eq!(recalled_in(&parts, 0).as_deref(), Some("second"));
        assert_eq!(recalled_in(&parts, 1).as_deref(), Some("first"));
        assert_eq!(recalled_in(&parts, 2), None);
        // Pictures sent with no words are nothing to say again.
        let shot = Part::You {
            text: String::new(),
            pictures: vec![crate::sessions::history::Picture {
                path: "/shot.png".to_owned(),
                name: "shot.png".to_owned(),
            }],
        };
        let after = [you("first"), shot];
        assert_eq!(recalled_in(&after, 0).as_deref(), Some("first"));
        assert_eq!(recalled_in(&[], 0), None);
    }

    /// A reading of a Claude Code history that holds `lines`, and the file to add to.
    fn reading(lines: &str) -> (tempfile::TempDir, PathBuf, Read) {
        let home = tempfile::tempdir().expect("home");
        let folder = home.path().join(".claude/projects/-Users-someone-Work");
        fs::create_dir_all(&folder).expect("folder");
        let file = folder.join("one.jsonl");
        fs::write(&file, lines).expect("history");
        let reading = crate::sessions::history::Reading::of(Agent::Claude, home.path(), "one")
            .expect("a history");
        (home, file, Arc::new(Mutex::new(reading)))
    }

    /// A reading of the log the bridge keeps of a conversation, holding the messages `got` from
    /// the agent after the person said "Look into the logs".
    fn bridged(got: &[serde_json::Value]) -> (tempfile::TempDir, Read) {
        const ID: &str = "3f2a6c1e-0b7d-4e55-9a41-c91d2f6e8b10";
        let folder = tempfile::tempdir().expect("folder");
        let file = northroom_bridge::log::file(folder.path(), ID);
        let mut log = northroom_bridge::log::Log::open(&file).expect("log");
        log.note(&serde_json::json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
        log.sent(&serde_json::json!({ "id": 3, "method": "session/prompt", "params": {
            "sessionId": "theirs", "prompt": [{ "type": "text", "text": "Look into the logs" }] } }));
        for message in got {
            log.got(message);
        }
        let mut reading = Reading::bridged(folder.path(), ID).expect("a log");
        reading.catch_up();
        (folder, Arc::new(Mutex::new(reading)))
    }

    fn update_of(session: &str, update: serde_json::Value) -> serde_json::Value {
        serde_json::json!({ "method": "session/update",
            "params": { "sessionId": session, "update": update } })
    }

    fn agent(child: &str, title: &str) -> serde_json::Value {
        update_of(
            "theirs",
            serde_json::json!({ "sessionUpdate": "subagent_update",
            "sessionId": child, "title": title, "capabilities": { "cancel": {} },
            "state": { "state": "running" } }),
        )
    }

    #[test]
    fn an_answer_is_read_aloud_from_the_button_beside_the_one_that_copies_it() {
        const ID: &str = "7c1e3f2a-0b7d-4e55-9a41-c91d2f6e8b11";
        let folder = tempfile::tempdir().expect("folder");
        let file = northroom_bridge::log::file(folder.path(), ID);
        let mut log = northroom_bridge::log::Log::open(&file).expect("log");
        log.note(&serde_json::json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
        log.sent(
            &serde_json::json!({ "id": 3, "method": "session/prompt", "params": {
            "sessionId": "theirs", "prompt": [{ "type": "text", "text": "Fix it" }] } }),
        );
        let answer = "Fixed in `client.rs`, in v1.13.0:\n\n```\nlet a = 1;\n```";
        log.got(&update_of(
            "theirs",
            serde_json::json!({ "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": answer } }),
        ));
        log.got(&serde_json::json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
        let mut reading = Reading::bridged(folder.path(), ID).expect("a log");
        reading.catch_up();
        let reading: Read = Arc::new(Mutex::new(reading));
        let mut shown = on_screen_with(&reading);
        let tops: Vec<f64> = {
            let showing = shown.show((1000.0, 600.0), 0.0, false);
            showing.parts.iter().map(|(top, _)| *top).collect()
        };
        // Level with the answer: the button, right of the one that copies it. Level with what
        // the person said: none.
        let speak = shown.speak_button(tops[1] + 12.0).expect("a button");
        let copies = shown.copy_buttons(0.0, tops[1] + 12.0);
        assert_eq!((speak.part, copies.len()), (1, 1));
        assert!(copies[0].square.x < speak.square.x && copies[0].square.y == speak.square.y);
        assert_eq!(shown.speak_button(tops[0] + 12.0), None);
        // What a voice says of it: its names as they are spoken, and its code block named.
        assert_eq!(
            shown.spoken(1).as_deref(),
            Some(
                "Fixed in client dot R S, in version 1 point 13 point 0:\n\
                 There's a code block here."
            )
        );
        assert_eq!(shown.spoken(0), None);
    }

    #[test]
    fn one_answer_is_the_one_being_read_aloud_whichever_view_shows_its_conversation() {
        // Terminal numbers no other test shows.
        let (first, again, other) = (9_100_001, 9_100_002, 9_100_003);
        let held: Held = (Agent::Claude, "read-aloud".to_owned());
        with(first, held.clone(), |_| ());
        with(other, (Agent::Claude, "another".to_owned()), |_| ());
        assert!(!reads_aloud(first, 3));
        read_aloud(first, 3);
        assert!(reads_aloud(first, 3));
        // Not another answer of it, nor that part of another conversation.
        assert!(!reads_aloud(first, 1) && !reads_aloud(other, 3));
        // The view that shows the conversation next knows it too.
        forget(first);
        with(again, held.clone(), |_| ());
        assert!(reads_aloud(again, 3));
        // Another answer takes its place: the voice reads one thing at a time.
        read_aloud(other, 5);
        assert!(reads_aloud(other, 5) && !reads_aloud(again, 3));
        // A conversation let go of is read no further; one that was not being read changes
        // nothing.
        assert!(!silence(&held));
        assert!(silence(&(Agent::Claude, "another".to_owned())));
        assert!(!reads_aloud(other, 5));
        read_aloud(again, 3);
        read_out();
        assert!(!reads_aloud(again, 3));
        forget(again);
        forget(other);
    }

    /// A reading of a conversation through the bridge in which the person said three things
    /// and was answered each time, the agent naming a place before the second and the third.
    fn said_thrice() -> (tempfile::TempDir, Read) {
        const ID: &str = "3f2a6c1e-0b7d-4e55-9a41-c91d2f6e8b10";
        let folder = tempfile::tempdir().expect("folder");
        let file = northroom_bridge::log::file(folder.path(), ID);
        let mut log = northroom_bridge::log::Log::open(&file).expect("log");
        log.note(&serde_json::json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
        for (id, text) in [
            (3, "Paint the hall"),
            (4, "Paint it green"),
            (5, "And the door"),
        ] {
            log.sent(
                &serde_json::json!({ "id": id, "method": "session/prompt", "params": {
                "sessionId": "theirs", "prompt": [{ "type": "text", "text": text }] } }),
            );
            if id > 3 {
                let to = format!("before:m{id}");
                log.note(&serde_json::json!({ "back": { "to": to, "said": id } }));
            }
            log.got(&update_of(
                "theirs",
                serde_json::json!({ "sessionUpdate": "agent_message_chunk",
                    "content": { "type": "text", "text": "Done." } }),
            ));
            log.got(&serde_json::json!({ "id": id, "result": { "stopReason": "end_turn" } }));
        }
        let mut reading = Reading::bridged(folder.path(), ID).expect("a log");
        reading.catch_up();
        (folder, Arc::new(Mutex::new(reading)))
    }

    #[test]
    fn what_the_person_said_is_said_anew_from_the_button_beside_it() {
        let (_folder, reading) = said_thrice();
        let mut shown = on_screen_with(&reading);
        let room = (1000.0, 600.0);
        let tops: Vec<f64> = {
            let showing = shown.show(room, 0.0, false);
            showing.parts.iter().map(|(top, _)| *top).collect()
        };
        assert_eq!(tops.len(), 6);
        let level = |part: usize| tops[part] + 12.0;
        // Level with what the agent said there is no button; level with each thing the
        // person said there is one, left of its words.
        assert_eq!(shown.edit_button(level(1), false), None);
        let buttons: Vec<EditAt> = [0, 2, 4]
            .into_iter()
            .map(|part| shown.edit_button(level(part), false).expect("a button"))
            .collect();
        assert_eq!(
            buttons.iter().map(|at| at.part).collect::<Vec<_>>(),
            [0, 2, 4]
        );
        // None while the agent works.
        assert_eq!(shown.edit_button(level(2), true), None);
        let on = |button: &EditAt| (button.square.x + 4.0, button.square.y + 4.0);

        // A press beside the button is no press on it; one on it gives the words to say anew,
        // and nothing of the conversation changes yet.
        assert_eq!(shown.edit((2.0, level(2)), false), None);
        assert!(!shown.edits() && !shown.gap_shows());
        let words = shown.edit(on(&buttons[1]), false);
        assert_eq!(words.as_deref(), Some("Paint it green"));
        assert!(shown.edits() && shown.gap_shows());
        assert_eq!(shown.with_parts(<[Part]>::len), Some(6));
        // The line over the box says so, and is not the gap check's to take.
        assert_eq!(shown.take_gap("Paint it blue"), None);
        // Ended, nothing is said anew.
        assert!(shown.end_edit());
        assert!(!shown.edits() && !shown.gap_shows());
        assert_eq!(shown.edit_order(), None);

        // Sent, the agent first goes back to the place it named before those words.
        shown.edit(on(&buttons[2]), false);
        assert_eq!(
            shown.edit_order(),
            Some(Order::Back("before:m5".to_owned()))
        );
        assert!(shown.end_edit());
        // Before the first thing said the agent names no place: a new conversation begins.
        assert_eq!(
            shown.edit(on(&buttons[0]), false).as_deref(),
            Some("Paint the hall")
        );
        assert_eq!(shown.edit_order(), Some(Order::Fresh));
    }

    #[test]
    fn the_pictures_sent_with_words_said_anew_are_attached_again_until_it_is_given_up() {
        const ID: &str = "3f2a6c1e-0b7d-4e55-9a41-c91d2f6e8b10";
        let folder = tempfile::tempdir().expect("folder");
        let shot = folder.path().join("shot.png");
        fs::write(&shot, "a picture").expect("a file");
        let shot = shot.to_string_lossy().into_owned();
        let file = northroom_bridge::log::file(folder.path(), ID);
        let mut log = northroom_bridge::log::Log::open(&file).expect("log");
        log.note(&serde_json::json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
        log.sent(
            &serde_json::json!({ "id": 3, "method": "session/prompt", "params": {
            "sessionId": "theirs", "prompt": [
                { "type": "text", "text": "Paint it so" },
                { "type": "image", "uri": "file:///tmp/shot.png", "kept": shot },
                { "type": "image", "uri": "file:///no/such/gone.png" },
            ] } }),
        );
        log.got(&serde_json::json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
        let mut reading = Reading::bridged(folder.path(), ID).expect("a log");
        reading.catch_up();
        let mut shown = on_screen_with(&Arc::new(Mutex::new(reading)));
        let level = shown.show((1000.0, 600.0), 0.0, false).parts[0].0 + 12.0;
        let button = shown.edit_button(level, false).expect("a button");
        let at = (button.square.x + 4.0, button.square.y + 4.0);
        // One that is gone is its name, so the words still say it was there.
        let words = shown.edit(at, false);
        assert_eq!(words.as_deref(), Some("Paint it so\n\ngone.png"));
        assert_eq!(shown.attached, [shot]);
        // Given up, they go as the words do; with nothing said anew, what is attached stays.
        assert!(shown.give_up_edit());
        assert!(shown.attached.is_empty() && !shown.edits());
        shown.attach(["other.png".to_owned()]);
        assert!(!shown.give_up_edit());
        assert_eq!(shown.attached, ["other.png"]);
    }

    #[test]
    fn words_said_anew_that_reach_nobody_are_still_said_anew_the_next_time() {
        crate::start();
        let (_folder, reading) = said_thrice();
        let mut shown = on_screen_with(&reading);
        let level = shown.show((1000.0, 600.0), 0.0, false).parts[2].0 + 12.0;
        let button = shown.edit_button(level, false).expect("a button");
        let at = (button.square.x + 4.0, button.square.y + 4.0);
        assert!(shown.edit(at, false).is_some());
        // No terminal has this number, so no order gets anywhere.
        const NOBODY: u64 = u64::MAX - 43;
        on_screen().insert(NOBODY, shown);
        let said = super::super::ffi::conversation_say(NOBODY, "Paint it blue");
        let shown = on_screen().remove(&NOBODY).expect("on screen");
        assert!(!said && shown.edits());
    }

    #[test]
    fn editing_an_earlier_message_never_replaces_an_unsent_draft_or_takes_its_files() {
        let (_folder, reading) = said_thrice();
        let mut shown = on_screen_with(&reading);
        let level = shown.show((1000.0, 600.0), 0.0, false).parts[0].0 + 12.0;
        let button = shown.edit_button(level, false).expect("a button");
        let at = (button.square.x + 4.0, button.square.y + 4.0);
        shown.draft = "still typing".into();
        assert_eq!(shown.edit(at, false), None);
        shown.draft.clear();
        shown.attach(["unsent.png".into()]);
        assert_eq!(shown.edit(at, false), None);
        shown.detach(0);
        assert_eq!(shown.edit(at, false).as_deref(), Some("Paint the hall"));
    }

    #[test]
    fn only_words_the_conversation_can_be_as_it_was_before_are_said_anew() {
        // An agent that names no place: only before the first thing said is there a way.
        let (_folder, reading) =
            bridged(&[serde_json::json!({ "id": 3, "result": { "stopReason": "end_turn" } })]);
        {
            let reading = reading.relock();
            let log = reading.log();
            assert_eq!(goes_back(log, 0), Some(Order::Fresh));
            assert_eq!(goes_back(log, 1), None);
        }
        let mut shown = on_screen_with(&reading);
        let level = shown.show((1000.0, 600.0), 0.0, false).parts[0].0 + 12.0;
        assert!(shown.edit_button(level, false).is_some());
        // Not while the agent asks something.
        shown.live.asks.push(crate::sessions::history::Ask {
            request: serde_json::json!(7),
            title: "Delete old receipts".to_owned(),
            wants: Wants::Leave(Vec::new()),
            step: None,
            by: None,
        });
        assert_eq!(shown.edit_button(level, false), None);
    }

    #[test]
    fn agents_at_work_are_in_the_tray_whose_cross_stops_one_and_nothing_opens() {
        let (_folder, reading) = bridged(&[
            agent("a", "Read the app log"),
            agent("b", "Read the web log"),
            update_of(
                "a",
                serde_json::json!({ "sessionUpdate": "tool_call", "toolCallId": "t1",
                "title": "cd /work && grep -n error app.log",
                "rawInput": { "command": "cd /work && grep -n error app.log",
                    "description": "Find the errors in the app log" } }),
            ),
        ]);
        let mut shown = on_screen_with(&reading);
        let room = (1000.0, 600.0);
        shown.show(room, 0.0, true);
        // What was said, and the one line for the agents started together.
        assert_eq!(shown.with_parts(<[Part]>::len), Some(2));
        assert_eq!(shown.tray_lines(), 2);
        let frame = Frame {
            x: 140.0,
            y: 400.0,
            width: 720.0,
            height: 56.0,
        };
        let laid = shown.tray_at(frame);
        assert!(!laid.lent.marks().is_empty());
        // Its row says what the agent is doing in the words Claude gave for it, not the command.
        let doing: Vec<&str> = shown.tray.iter().map(|sub| sub.last.as_str()).collect();
        assert_eq!(doing, ["Find the errors in the app log", ""]);
        // Nothing to press until the pointer is on a row: then its cross stops that agent.
        assert_eq!(shown.on_tray(820.0, 410.0), None);
        assert!(shown.tray_point(400.0, 410.0));
        assert!(!shown.tray_point(410.0, 412.0));
        shown.tray_at(frame);
        let cross = (140.0 + 720.0 - 20.0, 412.0);
        assert_eq!(
            shown.on_tray(cross.0, cross.1),
            Some(OnTray::Stop("a".to_owned()))
        );
        assert!(shown.tray_point(400.0, 300.0));
        shown.tray_at(frame);
        assert_eq!(shown.on_tray(cross.0, cross.1), None);
        // Pointed at again, then gone: once no agent is in the tray, where its cross was is the
        // conversation's again.
        shown.tray_point(400.0, 410.0);
        shown.tray_at(frame);
        assert!(shown.on_tray(cross.0, cross.1).is_some());
        shown.reading = None;
        shown.tray.clear();
        assert_eq!(shown.tray_lines(), 0);
        assert_eq!(shown.on_tray(cross.0, cross.1), None);
        assert!(!shown.tray_point(400.0, 410.0));
        assert_eq!(shown.tray_frame(), None);
        // What is said goes to the conversation's agent as it is, with nothing over the box.
        assert!(shown.tiles().is_empty());
        assert_eq!(
            shown.order("Only errors."),
            Order::Say {
                text: "Only errors.".to_owned(),
                files: Vec::new()
            }
        );
    }

    #[test]
    fn the_cross_under_a_still_pointer_never_comes_to_stop_another_agent() {
        let sub = |id: &str| Sub {
            id: id.to_owned(),
            title: id.to_owned(),
            about: String::new(),
            state: SubState::Working,
            steps: 1,
            last: String::new(),
            files: 0,
            stops: true,
            began: Some(1_000),
            ended: None,
        };
        // Six at work: the tray shows a, b and c over "+3 more". Rows are 24 pt from 4 pt down.
        let mut shown = OnScreen::of((Agent::Claude, "one".to_owned()));
        shown.tray = ["a", "b", "c", "d", "e", "f"].map(sub).into();
        let frame = Frame {
            x: 140.0,
            y: 400.0,
            width: 720.0,
            height: 104.0,
        };
        let cross = 140.0 + 720.0 - 20.0;
        let row = |at: f64| 400.0 + 4.0 + 24.0 * at + 12.0;
        let stops = |id: &str| Some(OnTray::Stop(id.to_owned()));
        shown.tray_at(frame);
        assert!(shown.tray_point(cross, row(1.0)));
        shown.tray_at(frame);
        assert_eq!(shown.on_tray(cross, row(1.0)), stops("b"));
        // a ends, so the rows are b, c and d, and c's row is under the pointer that did not
        // move: a press there stops nothing, and b's cross went up with b.
        shown.tray[0].state = SubState::Finished;
        shown.tray_at(frame);
        assert_eq!(shown.on_tray(cross, row(1.0)), None);
        assert_eq!(shown.on_tray(cross, row(0.0)), stops("b"));
        // On d's row, e comes to need the person: the rows are b, c and e, and the row under the
        // pointer is e's, the very one that waits on an answer. Still nothing to press there.
        assert!(shown.tray_point(cross, row(2.0)));
        shown.tray_at(frame);
        assert_eq!(shown.on_tray(cross, row(2.0)), stops("d"));
        shown.tray[4].state = SubState::NeedsYou;
        shown.tray_at(frame);
        assert_eq!(shown.on_tray(cross, row(2.0)), None);
    }

    #[test]
    fn an_agent_stays_in_the_tray_while_it_works_and_a_moment_after_it_ends() {
        let now = 10_000_000;
        let sub = |id: &str, state: SubState, ended: Option<u64>| Sub {
            id: id.to_owned(),
            title: id.to_owned(),
            about: String::new(),
            state,
            steps: 1,
            last: String::new(),
            files: 0,
            stops: true,
            began: Some(now - 60_000),
            ended,
        };
        let agents = [
            sub("working", SubState::Working, None),
            sub("asks", SubState::NeedsYou, None),
            sub("just", SubState::Finished, Some(now - 1_000)),
            sub("before", SubState::Finished, Some(now - TRAY_LINGERS)),
            sub("stopped", SubState::Stopped, Some(now - 2_000)),
            // A log kept before it said when does not say when one ended: it is gone at once.
            sub("unknown", SubState::Finished, None),
        ];
        let shows = |sub: &&Sub| in_tray(sub.state, sub.ended, now);
        let shown: Vec<Sub> = agents.iter().filter(shows).cloned().collect();
        let ids: Vec<&str> = shown.iter().map(|sub| sub.id.as_str()).collect();
        assert_eq!(ids, ["working", "asks", "just", "stopped"]);
        // It is drawn again only when it says something else: as a clock shows its next second,
        // or one that ended goes.
        assert_eq!(tray_changes_in(&shown, now), Some(1_000));
        assert_eq!(tray_changes_in(&shown, now + 250), Some(750));
        assert_eq!(tray_changes_in(&shown[3..], now), Some(1_000));
        assert_eq!(tray_changes_in(&shown[3..], now + 1_000), None);
        assert_eq!(tray_changes_in(&[], now), None);
    }

    const ASKED: &str = "{\"type\":\"user\",\"message\":{\"content\":\"Sort the receipts\"}}\n";
    const SAID: &str = "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"Done. See [the list](https://list.example).\"}]}}\n";

    fn on_screen_with(reading: &Read) -> OnScreen {
        let mut shown = OnScreen::of((Agent::Claude, "one".to_owned()));
        shown.reading = Some(Arc::clone(reading));
        shown
    }

    #[test]
    fn what_the_command_that_began_a_conversation_asks_for_is_not_named_as_unusual() {
        const ID: &str = "5b0c9d1e-0b7d-4e55-9a41-c91d2f6e8b12";
        // The model, how hard it thinks and the mode, as Claude's adapter gives them.
        let set_to = |effort: &str, mode: &str| {
            let option = |id: &str, category: &str, now: &str, values: &[&str]| {
                let values = values.iter();
                let values: Vec<_> = values
                    .map(|value| serde_json::json!({ "value": value, "name": value }))
                    .collect();
                serde_json::json!({ "id": id, "category": category, "type": "select",
                    "name": id, "currentValue": now, "options": values })
            };
            serde_json::json!({ "sessionId": "theirs", "configOptions": [
                option("model", "model", "opus", &["opus"]),
                option("effort", "thought_level", effort, &["high", "max"]),
                option("mode", "mode", mode, &["auto", "plan", "bypass"]),
            ] })
        };
        let of = |said: serde_json::Value| {
            opens_with(&next::Next {
                opens: said,
                ..next::Next::default()
            })
        };
        let folder = tempfile::tempdir().expect("folder");
        let file = northroom_bridge::log::file(folder.path(), ID);
        let mut log = northroom_bridge::log::Log::open(&file).expect("log");
        let named = |usual: &[Setting]| {
            let mut reading = Reading::bridged(folder.path(), ID).expect("a log");
            reading.catch_up();
            let mut shown = on_screen_with(&Arc::new(Mutex::new(reading)));
            shown.live = offers(shown.reading.as_ref().expect("a reading"), 0).expect("offers");
            shown.usual = Some(usual.to_vec());
            let marks = shown.options(400.0).marks.into_iter();
            marks
                .map(|(mark, _)| match mark {
                    crate::board::card::Mark::Line { text, .. } => text,
                    _ => panic!("a line of words"),
                })
                .collect::<Vec<_>>()
        };
        let begins = |sets: serde_json::Value| {
            serde_json::json!({ "opened":
                { "agent": "claude-acp", "folder": "/work", "sets": sets } })
        };
        let opened = |effort: &str, mode: &str| {
            let result = set_to(effort, mode);
            serde_json::json!({ "id": 2, "result": result })
        };
        let settles = |settles: bool| serde_json::json!({ "settles": settles });
        let usual = of(set_to("high", "auto"));

        // The same word from before the agent is there until after it is set: none comes late.
        log.note(&begins(serde_json::json!({ "mode": "bypass" })));
        assert_eq!(named(&usual), ["opus"]);
        log.got(&opened("high", "auto"));
        log.note(&settles(true));
        assert_eq!(named(&usual), ["opus"]);
        log.got(&opened("high", "bypass"));
        log.note(&settles(false));
        assert_eq!(named(&usual), ["opus"]);
        // So where no conversation opened without that command, and nothing is known of one.
        assert_eq!(named(&[]), ["opus"]);
        // Another mode than it was begun with is named, though new ones open with it.
        log.got(&opened("high", "auto"));
        assert_eq!(named(&usual), ["auto", "opus"]);
        // Its agent gone, it was begun as it was.
        log.got(&opened("high", "bypass"));
        log.note(&serde_json::json!({ "ended": 0 }));
        assert_eq!(named(&usual), ["opus"]);
        // Taken up with another command, it goes by that one.
        log.note(&begins(serde_json::json!({ "effort": "max" })));
        log.got(&opened("max", "bypass"));
        assert_eq!(named(&usual), ["bypass", "opus"]);
        // A mode set with no command that asks for it is named, as before.
        log.note(&serde_json::json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
        assert_eq!(named(&usual), ["bypass", "opus", "max"]);
    }

    #[test]
    fn a_conversation_is_caught_up_sooner_while_its_agent_opens_and_only_then() {
        let mut shown = OnScreen::of((Agent::Claude, "one".to_owned()));
        assert_eq!(beat([&shown].into_iter()), OPENING_BEAT);
        // One that never opens is not looked at so often for ever.
        shown.lively_until = Instant::now();
        assert_eq!(beat([&shown].into_iter()), BEAT);
        // An open agent says what it takes.
        shown.lively_until = Instant::now() + LINGER;
        shown.live.commands.push(crate::sessions::history::Command {
            name: "review".to_owned(),
            input: false,
            about: String::new(),
        });
        assert_eq!(beat([&shown].into_iter()), BEAT);
        assert_eq!(beat(std::iter::empty()), BEAT);
    }

    #[test]
    fn the_window_can_draw_while_the_reading_thread_rests() {
        // Drawing one message takes the conversations several times over. The shortest of a few
        // waits, so another test at work on them or a busy computer does not count.
        let waited = (0..5).map(|_| {
            stir();
            thread::sleep(BEAT / 10);
            let asked = Instant::now();
            drop(on_screen());
            asked.elapsed()
        });
        let shortest = waited.min().expect("a wait");
        assert!(shortest < BEAT / 4, "{shortest:?}");
    }

    #[test]
    fn a_cleared_conversation_shows_from_a_view_begun_again_on_its_own_log() {
        let (folder, reading) = bridged(&[
            agent("a", "Read the app log"),
            update_of(
                "theirs",
                serde_json::json!({ "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": "Splitting it up." } }),
            ),
        ]);
        let mut shown = on_screen_with(&reading);
        let room = (1000.0, 600.0);
        shown.show(room, 0.0, true);
        assert_eq!(shown.with_parts(<[Part]>::len), Some(3));
        assert_eq!(replaced(&reading, shown.replaced_seen), None);
        assert_eq!(shown.tray_lines(), 1);

        // The person clears the conversation.
        const ID: &str = "3f2a6c1e-0b7d-4e55-9a41-c91d2f6e8b10";
        let file = northroom_bridge::log::file(folder.path(), ID);
        let mut log = northroom_bridge::log::Log::open(&file).expect("log");
        log.got(&serde_json::json!({ "id": 3, "result": { "stopReason": "end_turn" } }));
        log.note(&serde_json::json!({ "fresh": true }));
        reading.relock().catch_up();
        let found = Found {
            reading: Some(Arc::clone(&reading)),
            replaced: replaced(&reading, shown.replaced_seen),
            live: None,
            usual: None,
            revised: (Vec::new(), 0),
            working: false,
        };
        assert_eq!(found.replaced, Some(1));
        shown.take_in(found, Instant::now());

        // The conversation's own log shows, empty, with no agent of the one left in the tray,
        // and the next reading finds nothing new.
        assert_eq!(shown.with_parts(<[Part]>::len), Some(0));
        assert_eq!(shown.tray_lines(), 0);
        let showing = shown.show(room, 0.0, false);
        assert!(showing.parts.is_empty());
        assert_eq!(replaced(&reading, shown.replaced_seen), None);
    }

    #[test]
    fn a_conversation_drawn_while_its_log_is_read_is_to_be_drawn_again() {
        let (_folder, reading) = bridged(&[]);
        let mut shown = on_screen_with(&reading);
        let room = (1000.0, 600.0);
        let read = reading.relock();
        assert!(shown.show(room, 0.0, true).parts.is_empty());
        assert!(shown.missed);
        drop(read);
        assert_eq!(shown.show(room, 0.0, true).parts.len(), 1);
        assert!(!shown.missed);
    }

    #[test]
    fn clearing_is_ordered_of_the_bridge_and_anything_else_is_said() {
        let shown = OnScreen::of((Agent::Claude, "one".to_owned()));
        assert_eq!(shown.order("/clear"), Order::Fresh);
        let said = Order::Say {
            text: "/clear the table".to_owned(),
            files: Vec::new(),
        };
        assert_eq!(shown.order("/clear the table"), said);
    }

    #[test]
    fn a_way_of_signing_in_is_picked_from_the_list_and_signing_out_is_ordered() {
        use crate::sessions::history::{Account, Ask, Way};
        let mut shown = OnScreen::of((Agent::Codex, "one".to_owned()));
        let way = |id: &str, name: &str| Way {
            id: id.to_owned(),
            name: name.to_owned(),
            about: String::new(),
        };
        let listed = serde_json::json!({ "sign-in": { "ways": [] } });
        shown.live.asks.push(Ask {
            request: listed,
            title: "Sign in".into(),
            wants: Wants::SignIn(vec![way("chat-gpt", "ChatGPT"), way("api-key", "API Key")]),
            step: None,
            by: None,
        });
        shown.across = 500.0;
        // A row a way, the first lit, with no row that cancels: Return signs in the first.
        let menu = shown.menu(("", Offers::Listed), Place::TOP, 400.0).unwrap();
        assert_eq!((menu.lit, menu.rows.len(), menu.asked), (Some(0), 2, true));
        assert_eq!(
            shown.answer(1, "", false).1,
            Some(Order::SignIn("api-key".to_owned()))
        );
        assert_eq!(shown.answer(2, "", false).1, None);

        // Signing out is ordered of the bridge while the agent offers it, and said otherwise.
        let said = Order::Say {
            text: "/account sign-out".to_owned(),
            files: Vec::new(),
        };
        assert_eq!(shown.order("/account sign-out"), said);
        shown.live.account = Some(Account {
            label: "ChatGPT".to_owned(),
            email: String::new(),
        });
        shown.live.signs_out = true;
        assert_eq!(shown.order("/account sign-out"), Order::SignOut);
    }

    #[test]
    fn an_option_is_ordered_as_its_kind_is_set() {
        use crate::sessions::history::{Value, SWITCHED_OFF};
        let mut shown = OnScreen::of((Agent::Claude, "one".to_owned()));
        let option = |id: &str, kind: Kind, values: &[&str]| Setting {
            id: id.to_owned(),
            name: String::new(),
            current: values[0].to_owned(),
            values: values
                .iter()
                .map(|value| Value {
                    id: (*value).to_owned(),
                    name: (*value).to_owned(),
                    about: String::new(),
                })
                .collect(),
            kind,
            role: crate::sessions::history::Role::Other,
        };
        shown.live.settings = vec![
            option("fast", Kind::Switch, &[SWITCHED_ON, SWITCHED_OFF]),
            option("model", Kind::Choice, &["opus", "sonnet"]),
            option("mode", Kind::Mode, &["plan", "build"]),
        ];
        let set = |option: &str, value: serde_json::Value| Order::Set {
            option: option.to_owned(),
            value,
        };
        assert_eq!(shown.order("/fast off"), set("fast", false.into()));
        assert_eq!(shown.order("/fast on"), set("fast", true.into()));
        assert_eq!(shown.order("/model sonnet"), set("model", "sonnet".into()));
        assert_eq!(shown.order("/mode plan"), Order::Mode("plan".to_owned()));
    }

    #[test]
    fn a_history_grows_only_when_what_was_written_adds_to_what_was_said() {
        let (_home, file, reading) = reading(ASKED);
        assert!(grows(&reading));
        assert!(!grows(&reading));
        let mut written = fs::read_to_string(&file).expect("read");
        // A line that says nothing adds nothing.
        written.push_str("{\"type\":\"summary\"}\n");
        fs::write(&file, &written).expect("write");
        assert!(!grows(&reading));
        written.push_str(SAID);
        fs::write(&file, &written).expect("write");
        assert!(grows(&reading));
    }

    #[test]
    fn nothing_shows_until_something_said_is_read_then_the_parts_in_a_centred_column() {
        let (_home, _file, reading) = reading(&format!("{ASKED}{SAID}"));
        let mut shown = on_screen_with(&reading);
        // Found but not read yet: the terminal goes on showing.
        assert!(shown.show((1000.0, 600.0), 0.0, false).parts.is_empty());
        assert!(grows(&reading));
        let showing = shown.show((1000.0, 600.0), 0.0, false);
        // 720 wide in the middle of 1000.
        assert_eq!(showing.left, 140.0);
        assert_eq!(showing.parts.len(), 2);
        assert_eq!(showing.parts[0].0, LEAD);
        assert!(showing.status.is_none());
        assert_eq!(showing.offset, 0.0);
        let marks = showing.parts[1].1;
        assert_eq!(marks.marks().len(), marks.bounds().len());
        assert!(!marks.marks().is_empty());

        // A narrow view keeps its room at the sides.
        let showing = shown.show((300.0, 600.0), 0.0, false);
        assert_eq!(showing.left, 24.0);
    }

    #[test]
    fn only_a_line_takes_room_from_the_bottom_of_the_view() {
        let long = format!("{ASKED}{SAID}").repeat(40);
        let (_home, _file, reading) = reading(&long);
        assert!(grows(&reading));
        let mut shown = on_screen_with(&reading);
        let length = |showing: &Showing| (showing.length, showing.offset);
        let resting = shown.show((1000.0, 300.0), 0.0, false);
        let (whole, offset) = length(&resting);
        assert_eq!(offset, whole - 300.0);
        // Working is the message box's to show: nothing here moves.
        let working = shown.show((1000.0, 300.0), offset, true);
        assert!(working.status.is_none());
        assert_eq!(length(&working), (whole, offset));
        // With a line the view is that much shorter and still at the end, the line under it.
        shown.left_running = Some("Running: Build".to_owned());
        let lined = shown.show((1000.0, 300.0), offset, false);
        assert!(lined.status.is_some());
        let (_, lower) = length(&lined);
        assert!(lower > offset && lower < offset + 40.0, "{lower} {offset}");
    }

    #[test]
    fn the_line_at_the_bottom_says_how_full_the_context_is_while_it_is_nearly_full() {
        use crate::board::card::Mark;
        let line = |left: Option<&str>, full: Option<u64>| {
            let line = status_line(600.0, 300.0, ("en", left, full));
            line.map(|((mark, _), _)| match mark {
                Mark::Line { text, .. } => text,
                other => panic!("a line: {other:?}"),
            })
        };
        assert_eq!(line(None, None), None);
        assert_eq!(line(None, Some(86)).as_deref(), Some("Context 86% full"));
        let left = Some("Running: Build");
        assert_eq!(line(left, None).as_deref(), left);
        assert_eq!(
            line(left, Some(86)).as_deref(),
            Some("Running: Build · Context 86% full")
        );
    }

    #[test]
    fn a_new_request_cannot_inherit_a_grant_or_an_old_click() {
        use crate::sessions::history::{Ask, Choice};
        let mut shown = OnScreen::of((Agent::Codex, "one".to_owned()));
        shown.live.asks.push(Ask {
            request: 1.into(),
            title: "Save changes?".into(),
            wants: Wants::Leave(vec![Choice {
                id: "always".into(),
                name: "Always".into(),
                allows_once: false,
            }]),
            step: None,
            by: None,
        });
        shown.across = 500.0;
        let menu = shown
            .menu(
                ("", Offers::Listed),
                Place {
                    lit: Some(1),
                    ..Place::TOP
                },
                400.0,
            )
            .unwrap();
        assert_eq!((menu.lit, menu.rows.len()), (Some(0), 2));
        assert_eq!(
            shown.answer(0, "", false).1,
            Some(Order::Answer {
                request: 1.into(),
                option: None
            })
        );
        assert_eq!(
            shown.answer(1, "", false).1,
            Some(Order::Answer {
                request: 1.into(),
                option: Some("always".into())
            })
        );
        shown.live.asks[0].request = 2.into();
        assert_eq!(shown.answer(1, "", false).1, None);
        assert_eq!(
            shown
                .menu(
                    ("", Offers::Listed),
                    Place {
                        lit: Some(1),
                        ..Place::TOP
                    },
                    400.0
                )
                .unwrap()
                .lit,
            Some(0)
        );
    }

    #[test]
    fn words_in_the_box_give_no_leave_unless_the_person_went_to_the_choice() {
        use crate::sessions::history::{Ask, Choice};
        let mut shown = OnScreen::of((Agent::Claude, "one".to_owned()));
        shown.live.asks.push(Ask {
            request: 1.into(),
            title: "rm -rf build".into(),
            wants: Wants::Leave(vec![Choice {
                id: "once".into(),
                name: "Allow".into(),
                allows_once: true,
            }]),
            step: None,
            by: None,
        });
        shown.across = 500.0;
        // The row lit is the one Return picks: none, until the person goes to one.
        let mut lit = |typed: &str, place: Place| {
            let menu = shown.menu((typed, Offers::Listed), place, 400.0);
            menu.expect("what it asks is listed").lit
        };
        let went_to_it = Place {
            chosen: true,
            ..Place::TOP
        };
        assert_eq!(lit("no, stop", Place::TOP), None);
        assert_eq!(lit("no, stop", went_to_it), Some(0));
        assert_eq!(lit("", Place::TOP), Some(0));
        let given = Some(Order::Answer {
            request: 1.into(),
            option: Some("once".into()),
        });
        assert_eq!(shown.answer(0, "no, stop", false), (Picked::Nothing, None));
        assert_eq!(shown.answer(0, "no, stop", true).1, given);
        assert_eq!(shown.answer(0, " ", false).1, given);
    }

    /// A conversation whose agent asks which file, answered by one it offers or in words, in
    /// a session started in a folder that holds `notes.md`.
    fn asking_which_file(folder: &std::path::Path) -> OnScreen {
        use crate::sessions::history::{Ask, Pick, Question, Takes, Typed};
        fs::write(folder.join("notes.md"), "").expect("a file");
        let mut shown = OnScreen::of((Agent::Claude, "one".to_owned()));
        shown.named_from(folder.to_path_buf());
        shown.across = 500.0;
        shown.live.asks.push(Ask {
            request: 7.into(),
            title: "Which file?".into(),
            wants: Wants::Answers(vec![Question {
                field: "file".into(),
                text: "Which file?".into(),
                picks: vec![Pick {
                    value: "none".into(),
                    name: "Neither".into(),
                    about: String::new(),
                }],
                many: false,
                typed: Some(Typed {
                    field: "file_custom".into(),
                    takes: Takes::Words,
                }),
            }]),
            step: None,
            by: None,
        });
        shown
    }

    #[test]
    fn a_file_s_name_typed_while_the_agent_asks_lists_the_files_until_it_is_typed_out() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut shown = asking_which_file(folder.path());
        let listed = |shown: &mut OnScreen, typed: &str, offers: Offers| {
            let menu = shown
                .menu((typed, offers), Place::TOP, 400.0)
                .expect("a list");
            (menu.asked, menu.rows.len())
        };
        assert_eq!(listed(&mut shown, "", Offers::Listed), (true, 1));
        // The files in place of the answers, and no answer goes from a row of them.
        assert_eq!(listed(&mut shown, "see @no", Offers::Listed), (false, 1));
        assert_eq!(shown.offers("see @no").0[0].name, "notes.md");
        assert_eq!(shown.answer(0, "see @no", false), (Picked::Nothing, None));
        // A name nothing is like, or the list put away with Escape, leaves the question.
        assert_eq!(listed(&mut shown, "see @zzz", Offers::Listed), (true, 2));
        assert_eq!(listed(&mut shown, "see @no", Offers::PutAway), (true, 2));
        // Typed out, the question is back with what is typed as an answer of its own.
        let typed = "see @notes.md ";
        assert_eq!(listed(&mut shown, typed, Offers::Listed), (true, 2));
        let (picked, order) = shown.answer(1, typed, false);
        assert_eq!(picked, Picked::Next { in_words: true });
        assert_eq!(
            order,
            Some(Order::Reply {
                request: 7.into(),
                content: Some(serde_json::json!({ "file_custom": "see @notes.md" })),
            })
        );
    }

    /// Return sent the first answer offered, "Neither", in place of the words typed.
    #[test]
    fn words_typed_answer_a_question_unless_the_person_went_to_another_answer() {
        let folder = tempfile::tempdir().expect("a folder");
        let typed = "the other one";
        let replied = |chosen: bool| {
            let mut shown = asking_which_file(folder.path());
            let place = Place {
                chosen,
                ..Place::TOP
            };
            // Asked anew, it is listed from its first; the person goes to one after.
            shown.menu((typed, Offers::Listed), Place::TOP, 400.0);
            let menu = shown.menu((typed, Offers::Listed), place, 400.0);
            let lit = menu.expect("the answers are listed").lit;
            let Some(Order::Reply { content, .. }) = shown.answer(0, typed, chosen).1 else {
                panic!("it was not answered");
            };
            (lit, content.expect("an answer"))
        };
        let words = serde_json::json!({ "file_custom": typed });
        assert_eq!(replied(false), (Some(1), words));
        assert_eq!(
            replied(true),
            (Some(0), serde_json::json!({ "file": "none" }))
        );
    }

    #[test]
    fn a_skill_is_offered_after_its_own_mark_wherever_it_is_typed() {
        let mut shown = OnScreen::of((Agent::Codex, "c".to_owned()));
        let command = |name: &str| crate::sessions::history::Command {
            name: name.to_owned(),
            about: String::new(),
            input: false,
        };
        shown.live.commands = vec![command("review"), command("$tidy-notes")];
        let offered = |shown: &mut OnScreen, typed: &str| {
            let (rows, at) = shown.offers(typed);
            let rows: Vec<String> = rows.into_iter().filter_map(|row| row.calls).collect();
            (rows, at)
        };
        // After its mark, with where the name begins: picking it types it there.
        let tidy = vec!["$tidy-notes".to_owned()];
        assert_eq!(offered(&mut shown, "$"), (tidy.clone(), Some(0)));
        assert_eq!(offered(&mut shown, "now $ti"), (tidy, Some(4)));
        assert_eq!(offered(&mut shown, "now $zzz"), (Vec::new(), Some(4)));
        // Not among the commands, and a command is not among the skills.
        let (commands, at) = shown.offers("/");
        assert!(commands.iter().all(|row| !row.name.starts_with('$')));
        assert!(commands.iter().any(|row| row.name == "review"));
        assert_eq!(at, None);
        // The gap check's line gives its room to the list, and to no list that does not show.
        let now = Instant::now();
        shown.keep_draft("add a test to the parser and $ti", now);
        assert!(shown.names_skill());
        shown.keep_draft("add a test to the parser for $5", now);
        assert!(!shown.names_skill());
    }

    #[test]
    fn a_command_typed_while_the_agent_asks_is_listed_and_put_away_the_same_way() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut shown = asking_which_file(folder.path());
        shown.live.commands.push(crate::sessions::history::Command {
            name: "review".to_owned(),
            about: String::new(),
            input: false,
        });
        let asked = |shown: &mut OnScreen, typed: &str, offers: Offers| {
            shown
                .menu((typed, offers), Place::TOP, 400.0)
                .map(|menu| menu.asked)
        };
        assert_eq!(asked(&mut shown, "/rev", Offers::Listed), Some(false));
        assert_eq!(asked(&mut shown, "/rev", Offers::PutAway), Some(true));
        // With nothing asked, a list put away is no list.
        shown.live.asks.clear();
        assert_eq!(asked(&mut shown, "/rev", Offers::PutAway), None);
        assert_eq!(asked(&mut shown, "/rev", Offers::Listed), Some(false));
    }

    #[test]
    fn the_gap_line_gives_way_to_what_the_agent_asks_a_list_and_a_receipt_sent_back() {
        let folder = tempfile::tempdir().expect("a folder");
        fs::write(folder.path().join("test_parser.py"), "").expect("a test");
        let mut shown = OnScreen::of((Agent::Claude, "one".to_owned()));
        shown.named_from(folder.path().to_path_buf());
        let start = Instant::now();
        let ask = "fix the crash when a session ends";
        shown.keep_draft(ask, start);
        assert_eq!(shown.settle_gap(Over::Nothing, start), Settled::Look);
        shown.look_for_checks(Some(folder.path().to_path_buf()));
        let (from, ceiling) = shown.gap.take_wanted().expect("a look");
        shown.gap.found(gap::find(&from, &ceiling));
        let after = start + gap::PAUSE;
        assert_eq!(shown.settle_gap(Over::Nothing, after), Settled::Shows);
        assert!(shown.gap_shows());
        // The list the button at the box's left opened.
        assert_eq!(shown.settle_gap(Over::List, after), Settled::Nothing);
        assert!(!shown.gap_shows());
        // A file's name or a command being typed, whose list may show.
        for typed in [format!("{ask} @no"), "/review the crash fix".to_owned()] {
            shown.keep_draft(&typed, after);
            assert_eq!(
                shown.settle_gap(Over::Nothing, after + gap::PAUSE),
                Settled::Nothing
            );
        }
        // A receipt sent back, whose next receipt says what was checked.
        shown.keep_draft(&format!("Sent back: {ask}"), after);
        assert_eq!(
            shown.settle_gap(Over::Nothing, after + gap::PAUSE),
            Settled::Nothing
        );
        // What the agent asks.
        let mut asked = asking_which_file(folder.path());
        asked.gap = shown.gap.clone();
        asked.keep_draft(ask, after);
        assert_eq!(
            asked.settle_gap(Over::Nothing, after + gap::PAUSE),
            Settled::Nothing
        );
        // With nothing else there, it is back.
        shown.keep_draft(ask, after);
        assert_eq!(
            shown.settle_gap(Over::Nothing, after + gap::PAUSE),
            Settled::Shows
        );
        let taken = shown.take_gap(ask).expect("its sentence");
        assert!(taken.starts_with(&format!("{ask}\nCheck: run `python3 -m pytest`")));
        // Said while it shows, it was passed over; said after it was taken, it was not.
        shown.said(&Order::Say {
            text: taken,
            files: Vec::new(),
        });
        assert!(!shown.gap_shows());
    }

    #[test]
    fn what_the_agent_asks_takes_its_room_from_the_end_of_the_conversation() {
        use crate::sessions::history::{Ask, Choice};
        let long = format!("{ASKED}{SAID}").repeat(40);
        let (_home, _file, reading) = reading(&long);
        assert!(grows(&reading));
        let mut shown = on_screen_with(&reading);
        let resting = shown.show((1000.0, 300.0), 0.0, false);
        let offset = resting.offset;
        assert_eq!(resting.view, 300.0);
        // The agent asks leave: its choices are listed over the message box, and the
        // conversation ends over the list, still at its end, so what is asked about shows.
        shown.live.asks.push(Ask {
            request: serde_json::json!(41),
            title: "rm -rf old".to_owned(),
            wants: Wants::Leave(vec![Choice {
                id: "once".to_owned(),
                name: "Allow".to_owned(),
                allows_once: true,
            }]),
            step: None,
            by: None,
        });
        assert!(shown
            .menu(("", Offers::Listed), Place::TOP, 308.0)
            .is_some());
        let list = shown.asked_under.expect("the list's top");
        assert!(list < 300.0 - 60.0, "{list}");
        let asked = shown.show((1000.0, 300.0), offset, false);
        assert_eq!(asked.view, list - ASKED_OVER);
        assert_eq!(asked.offset, asked.length - asked.view);
        assert!(asked.offset > offset);
        // A list of the agent's commands takes none, and once it is answered the room is
        // the conversation's again.
        shown.live.asks.clear();
        let _ = shown.menu(("", Offers::Listed), Place::TOP, 308.0);
        assert_eq!(shown.asked_under, None);
        assert_eq!(shown.show((1000.0, 300.0), offset, false).view, 300.0);
    }

    #[test]
    fn while_the_history_is_being_read_what_was_last_shown_shows() {
        let (_home, _file, reading) = reading(&format!("{ASKED}{SAID}"));
        assert!(grows(&reading));
        let mut shown = on_screen_with(&reading);
        let before = shown.show((1000.0, 600.0), 0.0, false).parts.len();
        let held = reading.relock();
        let during = shown.show((1000.0, 600.0), 0.0, false).parts.len();
        drop(held);
        assert_eq!((before, during), (2, 2));
    }
}
