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

use super::commands::{self, Listed, Lists};
use super::find;
use super::layout::{attached_row, bar, busy_line, column, latest_button, lay_out, working_line};
use super::layout::{Attached, Opened, BAR};
use super::mentions;
use super::questions::{Answering, Picked};
use super::readings::Read;
use super::select::{self, At};
use super::view::{CopyAt, Unfolded, View};
use crate::app;
use crate::board::ffi::{lent_card, rect, LentCard, NrCardMark};
use crate::board::Frame;
use crate::ffi::{interface_language, with_shown, NrRect};
use crate::sessions::history::{Live, Log, Part, Reading, Wants};
use crate::strings;
use crate::terminal::activity::Activity;
use crate::terminal::agent::Agent;
use crate::text::typeset;
use crate::Relock;
use northroom_bridge::order::Order;
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

/// How often a conversation on screen is caught up while its agent works.
const BEAT: Duration = Duration::from_millis(200);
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
    fn of(marks: &[(crate::board::card::Mark, crate::board::Frame)]) -> Self {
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
    /// The line that says the agent is working, when it is.
    pub working: Option<&'a Lent>,
    /// The bar over the log of an agent another started, while that log shows.
    pub bar: Option<&'a Lent>,
    /// How much of the view the parts scroll in, how long the conversation is as far as it is
    /// known, and how far down it the view's top is.
    pub view: f64,
    pub length: f64,
    pub offset: f64,
}

/// The list over a conversation's message box, as it shows now: its marks, from the column's
/// left edge and the view's top, the rows in view, the first of them and the one lit, and
/// whether it is the choices the agent gives with something it asks.
pub(super) struct Menu {
    pub lent: Lent,
    pub rows: Vec<crate::board::Frame>,
    pub first: usize,
    pub lit: usize,
    pub asked: bool,
}

/// One conversation on screen, in place of the terminal its session runs in.
pub(super) struct OnScreen {
    held: Held,
    /// Its log as far as it is read, once the reading thread has found it.
    reading: Option<Read>,
    /// What its agent offers and asks (`Reading::live`), as the reading thread last saw.
    live: Live,
    /// The questions it asks, as far as the person has answered them.
    answering: Answering,
    /// How many changes to parts already read (`Reading::changed_since`) the view has taken
    /// in.
    changes_seen: u64,
    /// How many times the log was put in the place of the one shown (`Reading::replaced`),
    /// as the view last took in.
    replaced_seen: u64,
    /// The folder its session was started in, once a file was named in its message box,
    /// and the folder last listed for one, with what is in it.
    folder: Option<std::path::PathBuf>,
    listed: Option<(std::path::PathBuf, Vec<mentions::Entry>)>,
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
    pub view: View,
    /// The marks of the parts in view, lent until those parts are laid out again.
    lent: BTreeMap<usize, Lent>,
    working: Option<Lent>,
    /// The column's left edge and width, and the height the parts scroll in, as last shown.
    left: f64,
    across: f64,
    scrolls_in: f64,
    /// The word a press was last asked about, and whether it names a file.
    pub named: Option<(String, bool)>,
    lively_until: Instant,
    /// The logs of agents another started that are open, one opened from another's: each
    /// with how the view of the log it was opened from stood, which it comes back to. The last
    /// is the log shown.
    inside: Vec<Inside>,
    /// The bar over the log shown, while it is an agent's: lent while it shows, and where its
    /// buttons are.
    bar: Option<(Lent, Buttons)>,
    /// The person took off what said the message box is about the agent whose log shows.
    about_off: bool,
    /// The working line, while it names agents at work: where it is, and the part a press
    /// on it brings into view, the one the first of them was started in.
    working_at: Option<(crate::board::Frame, usize)>,
}

/// The log of an agent another started, opened: which agent, and the view of the log it was
/// opened from as it stood.
struct Inside {
    id: String,
    view: View,
    lent: BTreeMap<usize, Lent>,
    changes_seen: u64,
}

/// Where the buttons of the bar over an agent's log are, from the column's left edge and the
/// view's top.
struct Buttons {
    back: crate::board::Frame,
    previous: Option<crate::board::Frame>,
    next: Option<crate::board::Frame>,
    stop: Option<crate::board::Frame>,
    height: f64,
}

/// What a press on the bar over an agent's log is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum OnBar {
    /// Back to the log it was opened from.
    Back,
    /// To another agent started with it, the one before or the one after.
    Sibling { later: bool },
    /// Stops the agent.
    Stop,
    /// The bar, where nothing is.
    Bar,
}

/// A view's `width` × `height`, the room at its bottom where the working line goes taken off
/// the height.
type Room = (f64, f64);

impl OnScreen {
    fn of(held: Held) -> Self {
        Self {
            held,
            reading: None,
            live: Live::default(),
            answering: Answering::default(),
            changes_seen: 0,
            replaced_seen: 0,
            folder: None,
            listed: None,
            asked_under: None,
            displayed_request: None,
            attached: Vec::new(),
            row: None,
            draft: String::new(),
            unplaced: false,
            view: View::led(LEAD),
            lent: BTreeMap::new(),
            working: None,
            left: 0.0,
            across: 0.0,
            scrolls_in: 0.0,
            named: None,
            lively_until: Instant::now() + LINGER,
            inside: Vec::new(),
            bar: None,
            about_off: false,
            working_at: None,
        }
    }

    /// The agent whose log shows, by its id; `None` while the conversation's own shows.
    pub fn focus(&self) -> Option<&str> {
        self.inside.last().map(|inside| inside.id.as_str())
    }

    /// Shows the log of the agent `id`, another agent started, from the log that shows now: at
    /// its end while it works, at its start once it is done.
    pub fn open(&mut self, id: &str) {
        let done = self
            .reading
            .as_ref()
            .and_then(unless_read)
            .is_some_and(|reading| {
                reading
                    .started(id)
                    .is_some_and(|started| !started.sub.state.busy())
            });
        let mut view = View::led(LEAD + BAR);
        if done {
            view.go_to_start();
        }
        self.inside.push(Inside {
            id: id.to_owned(),
            view: std::mem::replace(&mut self.view, view),
            lent: std::mem::take(&mut self.lent),
            changes_seen: std::mem::take(&mut self.changes_seen),
        });
        self.about_off = false;
    }

    /// Shows the log the one shown was opened from, as it was left. True when an agent's log
    /// showed.
    pub fn go_back(&mut self) -> bool {
        let Some(inside) = self.inside.pop() else {
            return false;
        };
        self.view = inside.view;
        self.lent = inside.lent;
        self.changes_seen = inside.changes_seen;
        self.bar = None;
        self.about_off = false;
        true
    }

    /// Shows the log of the agent started with the one shown before it, or after it (`later`),
    /// round at the ends, in its place.
    pub fn sibling(&mut self, later: bool) {
        let Some(id) = self.focus().map(str::to_owned) else {
            return;
        };
        let siblings = self
            .reading
            .as_ref()
            .and_then(unless_read)
            .and_then(|reading| reading.started(&id).map(|started| started.siblings));
        let Some(siblings) = siblings.filter(|siblings| siblings.len() > 1) else {
            return;
        };
        let at = siblings
            .iter()
            .position(|sibling| *sibling == id)
            .unwrap_or(0);
        let to = (if later {
            at + 1
        } else {
            at + siblings.len() - 1
        }) % siblings.len();
        let Some(inside) = self.inside.pop() else {
            return;
        };
        (self.view, self.lent, self.changes_seen) = (inside.view, inside.lent, inside.changes_seen);
        self.open(&siblings[to]);
    }

    /// What a press at (`x`, `y`) of the view last shown, `x` from the column's left edge, is on
    /// of the bar over an agent's log. `None` off the bar, or while no agent's log shows.
    pub fn on_bar(&self, x: f64, y: f64) -> Option<OnBar> {
        let (_, buttons) = self.bar.as_ref()?;
        if y >= buttons.height {
            return None;
        }
        let on = |frame: &crate::board::Frame| {
            (frame.x..frame.x + frame.width).contains(&x)
                && (frame.y..frame.y + frame.height).contains(&y)
        };
        Some(if on(&buttons.back) {
            OnBar::Back
        } else if buttons.previous.as_ref().is_some_and(on) {
            OnBar::Sibling { later: false }
        } else if buttons.next.as_ref().is_some_and(on) {
            OnBar::Sibling { later: true }
        } else if buttons.stop.as_ref().is_some_and(on) {
            OnBar::Stop
        } else {
            OnBar::Bar
        })
    }

    /// The part the working line brings into view, when a press at (`x`, `y`) of the view last
    /// shown, `x` from the column's left edge, is on it while it names agents at work.
    pub fn on_working(&self, x: f64, y: f64) -> Option<usize> {
        let (frame, part) = self.working_at?;
        let on = (frame.x..frame.x + frame.width).contains(&x)
            && (frame.y..frame.y + frame.height).contains(&y);
        on.then_some(part)
    }

    /// The log that shows of `reading`: the agent's whose log is open, else the conversation's
    /// own agent's.
    fn log<'r>(&self, reading: &'r Reading) -> &'r Log {
        reading.log(self.focus())
    }

    /// Runs `action` on the conversation's parts as far as they are read, unless they are
    /// being read this moment.
    pub fn with_parts<T>(&self, action: impl FnOnce(&[Part]) -> T) -> Option<T> {
        let reading = unless_read(self.reading.as_ref()?)?;
        Some(action(self.log(&reading).parts()))
    }

    /// The step the agent asks leave for now, by its part and its place among the part's
    /// steps: what it holds shows while it is asked about, in the log of the agent that asks.
    fn asked_step(&self) -> Option<(usize, usize)> {
        let asks = self.live.asks.first()?;
        let by = asks.by.as_ref().map(|(id, _)| id.as_str());
        (by == self.focus()).then_some(asks.step).flatten()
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
        let (across, asked) = (self.across, self.asked_step());
        let reading = unless_read(self.reading.as_ref()?)?;
        let log = self.log(&reading);
        let copied = self.view.copied(log.parts(), &mut |at, part, unfolded| {
            let opened = opened(log, at, unfolded, asked);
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
        let (across, asked) = (self.across, self.asked_step());
        let reading = self.reading.clone();
        let Some(reading) = reading.as_ref().and_then(unless_read) else {
            return false;
        };
        let log = reading.log(self.focus());
        let parts = log.parts();
        let view = &self.view;
        let lay = &mut |at: usize, part: &Part, unfolded: Unfolded| {
            let opened = opened(log, at, unfolded, asked);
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
        self.working = None;
        self.row = None;
        self
    }

    /// The files at these `paths` go with the next thing said.
    pub fn attach(&mut self, paths: impl IntoIterator<Item = String>) {
        self.attached.extend(paths);
    }

    /// The tile `index` among those over the message box does not go with the next thing
    /// said any more; the others still do. While an agent's log shows, the first tile says
    /// what is said is about that agent, and taking it off says it is not. True when there
    /// was one there.
    pub fn detach(&mut self, index: usize) -> bool {
        let index = match (self.about().is_some(), index) {
            (true, 0) => {
                self.about_off = true;
                return true;
            }
            (true, index) => index - 1,
            (false, index) => index,
        };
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

    /// What goes with the next thing said, in order, as its tiles show it: while an agent's
    /// log shows, first who what is said goes to and that it is about that agent; then the
    /// files.
    pub fn tiles(&self) -> Vec<Attached> {
        let about = self.about().map(|title| {
            let language = interface_language();
            let to = strings::format(
                language,
                strings::key::SESSIONS_AGENT_TO,
                &[("name", &self.agent())],
            );
            let about = strings::format(
                language,
                strings::key::SESSIONS_AGENT_ABOUT,
                &[("title", &title)],
            );
            Attached::About(format!("{to} · {about}"))
        });
        let files = self.attached.iter().map(|path| tile_of(path));
        about.into_iter().chain(files).collect()
    }

    /// The tiles of what is attached, in rows `across` wide with their top at `top`
    /// (`layout::attached_row`), and the square that a press takes each off by. The marks
    /// are lent until they are next asked for.
    pub fn attached_row(&mut self, top: f64, across: f64) -> (&Lent, Vec<Frame>) {
        let (marks, offs) = attached_row(&self.tiles(), across, top);
        (self.row.insert(Lent::of(&marks)), offs)
    }

    /// The agent whose log shows, by its title, while what is said next is about it.
    fn about(&self) -> Option<String> {
        let id = self.focus().filter(|_| !self.about_off)?;
        let reading = unless_read(self.reading.as_ref()?)?;
        let started = reading.started(id)?;
        Some(super::layout::titled(&started.sub, interface_language()))
    }

    /// The name of the conversation's own agent, which what is said goes to.
    fn agent(&self) -> String {
        let reading = self.reading.as_ref().and_then(unless_read);
        let named = reading.map(|reading| reading.agent().to_owned());
        named
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.held.0.label().to_owned())
    }

    /// What the list offers for what is typed in the message box: what the agent takes by
    /// name that it could be (`commands::matching`), else the files it could name
    /// (`mentions`), with where in `typed` the name begins.
    pub fn offers(&mut self, typed: &str) -> (Vec<Listed>, Option<usize>) {
        if commands::being_typed(typed).is_some() {
            return (commands::listed(&self.live, typed), None);
        }
        let Some((at, path)) = mentions::being_typed(typed) else {
            return (Vec::new(), None);
        };
        (self.files(path), Some(at))
    }

    /// Whether the folder files are named from is still to be told (`named_from`).
    pub fn names_from_nowhere(&self) -> bool {
        self.folder.is_none()
    }

    /// Files named in the message box are looked for from `folder`, which the session was
    /// started in.
    pub fn named_from(&mut self, folder: std::path::PathBuf) {
        self.folder = Some(folder);
    }

    /// The files and folders the `path` being typed could name. The folder it is among is
    /// listed once, and again when the path is among another.
    fn files(&mut self, path: &str) -> Vec<Listed> {
        let Some(folder) = &self.folder else {
            return Vec::new();
        };
        let (among, _) = mentions::among(folder, path);
        if self
            .listed
            .as_ref()
            .is_none_or(|(listed, _)| *listed != among)
        {
            let entries = mentions::entries(&among);
            self.listed = Some((among, entries));
        }
        let entries = self.listed.as_ref().map(|(_, entries)| entries.as_slice());
        mentions::matching(entries.unwrap_or(&[]), path)
    }

    /// Answers what the agent asks with row `index` of those the list shows for it while
    /// `typed` is in the message box: what picking it did, and the order that tells the
    /// bridge, once there is an answer to tell. Leave is answered by the choice picked; a
    /// question by the answer picked, and the agent is told once the last one has an answer
    /// (`questions`).
    pub fn answer(&mut self, index: usize, typed: &str) -> (Picked, Option<Order>) {
        let Some(asks) = self.live.asks.first() else {
            return (Picked::Nothing, None);
        };
        if self.displayed_request.as_ref() != Some(&asks.request) {
            return (Picked::Nothing, None);
        }
        let request = asks.request.clone();
        match &asks.wants {
            Wants::Leave(choices) => {
                let cancel = usize::from(commands::needs_cancel(choices));
                let option = match index.checked_sub(cancel) {
                    None => None,
                    Some(row) => {
                        let Some(choice) = choices.get(row) else {
                            return (Picked::Nothing, None);
                        };
                        Some(choice.id.clone())
                    }
                };
                let order = Order::Answer { request, option };
                (Picked::Next { in_words: false }, Some(order))
            }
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
        if let Some(own) = self.inside.drain(..).next() {
            self.changes_seen = own.changes_seen;
        }
        self.view = View::led(LEAD);
        self.unplaced = true;
        self.lent.clear();
        (self.bar, self.working_at, self.about_off) = (None, None, false);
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
        if let Some(earlier) = commands::takes_up(&self.live, text) {
            return Order::Earlier(earlier.to_owned());
        }
        match commands::sets(&self.live, text) {
            Some((setting, value)) if setting.mode => Order::Mode(value.to_owned()),
            Some((setting, value)) => Order::Set {
                option: setting.id.clone(),
                value: value.into(),
            },
            None => Order::Say {
                text: self.about_said(text),
                files: self.attached.clone(),
            },
        }
    }

    /// `text` as it is said to the conversation's agent: under a line that says it is about
    /// the agent whose log shows, while it is.
    fn about_said(&self, text: &str) -> String {
        match self.about() {
            Some(title) => {
                let language = interface_language();
                let about = strings::format(
                    language,
                    strings::key::SESSIONS_AGENT_ABOUT_SAID,
                    &[("title", &title)],
                );
                format!("{about}\n\n{text}")
            }
            None => text.to_owned(),
        }
    }

    /// The list over a message box whose top is `bottom` under the view's, row `lit` lit and
    /// the list scrolled from `first` (`commands::lay_out`): what `typed` in the box could be
    /// of what the agent takes by name, else the choices the agent gives with what it asks.
    /// The list owns its marks through paint, even if the conversation changes.
    pub fn menu(&mut self, typed: &str, lit: usize, first: usize, bottom: f64) -> Option<Menu> {
        let commanding = commands::being_typed(typed).is_some();
        let asks = self.live.asks.first().filter(|_| !commanding);
        let request = asks.map(|ask| &ask.request);
        let (lit, first) = if self.displayed_request.as_ref() == request {
            (lit, first)
        } else {
            self.displayed_request = request.cloned();
            (0, 0)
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
            None => Some(self.offers(typed).0),
        };
        let asked = asked.is_some();
        let laid = found.and_then(|found| {
            let room = (self.across, bottom);
            commands::lay_out(&found, lists, (lit, first), room, &mut typeset::measure)
        });
        let Some(menu) = laid else {
            self.asked_under = None;
            return None;
        };
        self.asked_under = asked.then_some(menu.frame.y);
        let lent = Lent::of(&menu.marks);
        Some(Menu {
            lent,
            rows: menu.rows,
            first: menu.first,
            lit: menu.lit,
            asked,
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

    /// `order` was just given to the bridge: the view goes to the end, where what was said
    /// will show, and the log is caught up for a moment even if the bridge is slow to report
    /// that it works. What was typed and attached went with words said, and stays for the
    /// next ones when the order was something else, such as an option set from the list.
    pub fn said(&mut self, order: &Order) {
        if let Order::Say { .. } = order {
            self.draft.clear();
            self.attached.clear();
            // What was said goes to the conversation's agent, whose log shows its answer.
            while self.go_back() {}
        }
        self.view.go_to_end();
        self.lively_until = Instant::now() + LINGER;
    }

    /// What shows in a view `width` × `height` with the scrollbar at `wanted` (`View::show`),
    /// and the working line while `working`: no parts until something said has been read.
    /// While the history is being read this moment, it is what was last shown.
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
        let started = reading
            .as_deref()
            .and_then(|reading| self.shown_agent(reading));
        // An agent's log says it works while that agent does.
        let working = started
            .as_ref()
            .map_or(working, |started| started.sub.state.busy());
        let mut line = working.then(|| working_line(across, height, language));
        let under = line.as_ref().map_or(0.0, |(_, room)| *room);
        self.scrolls_in = height - under;
        self.working_at = None;
        if let Some(reading) = &reading {
            if !self.log(reading).parts().is_empty() {
                self.lay_out(reading, (across, self.scrolls_in), wanted);
            }
            if let (Some(((mark, frame), _)), None) = (&mut line, &started) {
                self.name_busy(reading, mark, *frame);
            }
            self.bar = started.map(|started| self.bar_over(reading, &started, across));
        }
        self.working = line.map(|(mark, _)| Lent::of(&[mark]));
        self.showing()
    }

    /// The agent of `reading` whose log shows, while one does. One whose log is no longer read
    /// (the log was read again from its start) is left for the conversation's own.
    fn shown_agent(&mut self, reading: &Reading) -> Option<crate::sessions::history::Started> {
        let id = self.focus()?;
        let started = reading.started(id);
        if started.is_none() {
            while self.go_back() {}
        }
        started
    }

    /// The bar over the log of agent `started` in `reading`, `across` wide, and where its
    /// buttons are.
    fn bar_over(
        &self,
        reading: &Reading,
        started: &crate::sessions::history::Started,
        across: f64,
    ) -> (Lent, Buttons) {
        let above = started.above.last().map(|(_, title)| title.clone());
        let name = above.unwrap_or_else(|| self.agent());
        let parts = self.log(reading).parts();
        let told = parts.iter().any(|part| matches!(part, Part::Told { .. }));
        let language = interface_language();
        let laid = bar(
            started,
            (&name, &name, told),
            across,
            language,
            &mut typeset::measure,
        );
        let buttons = Buttons {
            back: laid.back,
            previous: laid.previous,
            next: laid.next,
            stop: laid.stop,
            height: laid.height,
        };
        (Lent::of(&laid.marks), buttons)
    }

    /// The working line `mark` at `frame` names the agents started in the conversation that
    /// are at work, while none of their rows is in view; a press on it then brings the first of
    /// them into view.
    fn name_busy(
        &mut self,
        reading: &Reading,
        mark: &mut crate::board::card::Mark,
        frame: crate::board::Frame,
    ) {
        let busy = reading.busy();
        let in_view: Vec<usize> = self.view.shown().parts.iter().map(|at| at.part).collect();
        if busy.is_empty() || busy.iter().any(|(_, _, part)| in_view.contains(part)) {
            return;
        }
        let titles: Vec<String> = busy.iter().map(|(_, title, _)| title.clone()).collect();
        if let crate::board::card::Mark::Line { text, .. } = mark {
            *text = busy_line(&titles, interface_language());
        }
        self.working_at = Some((frame, busy[0].2));
    }

    /// Has the view show the parts of `reading`, and lends the marks of the parts that are
    /// in it.
    fn lay_out(&mut self, reading: &Reading, room: Room, wanted: f64) {
        let language = interface_language();
        let asked = self.asked_step();
        let mut laid_again = Vec::new();
        let log = reading.log(self.focus());
        let lay = &mut |at: usize, part: &Part, unfolded: Unfolded| {
            laid_again.push(at);
            let opened = opened(log, at, unfolded, asked);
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
            working: self.working.as_ref(),
            bar: self.bar.as_ref().map(|(lent, _)| lent),
            view: self.scrolls_in,
            length: shown.length,
            offset: shown.offset,
        }
    }
}

/// How the steps of part `at` of `log` show: as the person has them `unfolded`, and with what
/// the step `asked` leave for holds, while it is one of them.
pub(super) fn opened(
    log: &Log,
    at: usize,
    unfolded: Unfolded,
    asked: Option<(usize, usize)>,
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
    }
}

/// What the person said in `parts` `back` times before the last thing they said.
fn recalled_in(parts: &[Part], back: usize) -> Option<String> {
    let said = parts.iter().rev().filter_map(|part| match part {
        Part::You { text } => Some(text),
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

fn tile_of(path: &str) -> Attached {
    let ending = std::path::Path::new(path).extension();
    let ending = ending.map(|ending| ending.to_string_lossy().to_lowercase());
    if ending.is_some_and(|ending| crate::workspace::decodes_still(&ending)) {
        Attached::Picture(path.to_owned())
    } else {
        Attached::File(named(path))
    }
}

// MARK: Which sessions show as one

/// The conversation session `id` is, when the bridge runs its agent on this computer and has
/// said which conversation it keeps.
fn held_by(id: &str) -> Option<Held> {
    let sessions = app().sessions.relock();
    let terminal = sessions.get(id)?;
    (terminal.runs_here() && terminal.bridged())
        .then(|| terminal.conversation())
        .flatten()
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
    let mut all = on_screen();
    if all.get(&number).is_some_and(|shown| shown.held != held) {
        all.remove(&number);
    }
    action(all.entry(number).or_insert_with(|| OnScreen::of(held)))
}

/// Runs `action` on the conversation terminal `number` shows, when it shows one.
pub(super) fn shown<T>(number: u64, action: impl FnOnce(&mut OnScreen) -> T) -> Option<T> {
    on_screen().get_mut(&number).map(action)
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
/// session's next view. Those of sessions that ended are let go.
pub(super) fn put_away(number: u64) {
    let Some(shown) = on_screen().remove(&number) else {
        return;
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
    let mut kept = PUT_AWAY.relock();
    kept.retain(|id, _| open.contains(id));
    if let Some(id) = id {
        kept.insert(id, shown.put_away());
    }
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

/// Catches the conversations on screen up, never more often than `BEAT`, for as long as one of
/// them is lively; then waits to be stirred.
fn read_on() {
    loop {
        let lively = catch_all_up();
        thread::sleep(BEAT);
        if !lively {
            thread::park();
        }
    }
}

/// True while any conversation on screen is still to be caught up again.
fn catch_all_up() -> bool {
    let watched: Vec<(u64, Watched)> = on_screen()
        .iter()
        .map(|(number, shown)| {
            let watched = Watched {
                held: shown.held.clone(),
                reading: shown.reading.clone(),
                revision: shown.live.revision,
                changes_seen: shown.changes_seen,
                replaced_seen: shown.replaced_seen,
                focus: shown.focus().map(str::to_owned),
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
/// to parts already read it has taken in, and how many times it took in that the log was
/// replaced.
struct Watched {
    held: Held,
    reading: Option<Read>,
    revision: u64,
    changes_seen: u64,
    replaced_seen: u64,
    /// The agent whose log shows, by its id; `None` for the conversation's own.
    focus: Option<String>,
}

/// What the reading thread found of a conversation on screen: its log, how many times the log
/// was replaced when that is more than the view took in, what its agent offers and asks when
/// that changed, the parts changed in the log of the agent that showed (with how many changes
/// there have been, and which agent's log it was), and whether its agent works.
struct Found {
    reading: Option<Read>,
    replaced: Option<u64>,
    live: Option<Live>,
    revised: (Vec<usize>, u64, Option<String>),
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
        // Another log shows than the one these changes are of: the next reading tells its own.
        let (revised, told, focus) = found.revised;
        if self.focus() == focus.as_deref() {
            self.revised(&revised, told);
        }
        if found.working {
            self.lively_until = now + LINGER;
        }
        now < self.lively_until
    }
}

/// Finds the log of the conversation terminal `number` shows, when it is not found yet,
/// and reads what was written to it since. True while it is to be caught up again.
fn catch_up(number: u64, watched: Watched) -> bool {
    let Watched { held, reading, .. } = &watched;
    let (held, reading) = (held.clone(), reading.clone());
    let found = reading.is_none();
    let reading = reading.or_else(|| begin(&held));
    // A log another view had already read grows by nothing and still says something.
    let mut changed = reading.as_ref().is_some_and(grows) || (found && reading.is_some());
    let live = reading
        .as_ref()
        .and_then(|reading| offers(reading, watched.revision));
    let replaced = reading
        .as_ref()
        .and_then(|reading| replaced(reading, watched.replaced_seen));
    // The parts changed are those of the view begun again, which has taken in none of them.
    let focus = watched.focus.as_deref().filter(|_| replaced.is_none());
    let (revised, told) = reading.as_ref().map_or((Vec::new(), 0), |reading| {
        revised(reading, focus, watched.changes_seen)
    });
    changed |= replaced.is_some() || live.is_some() || !revised.is_empty();
    let found = Found {
        reading,
        replaced,
        live,
        revised: (revised, told, focus.map(str::to_owned)),
        working: works(number),
    };
    let now = Instant::now();
    let lively = shown(number, |shown| {
        shown.held != held || shown.take_in(found, now)
    });
    if changed {
        crate::terminal::draw_again();
    }
    lively.unwrap_or(false)
}

fn begin((_, conversation): &Held) -> Option<Read> {
    let keeps_in = crate::paths::get().bridge();
    app().conversations.bridged(&keeps_in, conversation)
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

/// The parts of the log of agent `focus` in `reading` (the conversation's own agent's with
/// `None`) changed after they were first read, since `seen` such changes were taken in, and how
/// many changes there have been.
fn revised(reading: &Read, focus: Option<&str>, seen: u64) -> (Vec<usize>, u64) {
    reading.relock().log(focus).changed_since(seen)
}

/// Reads what was written to `reading`'s log since it was last read. True when that added to
/// what any agent in it said or did.
fn grows(reading: &Read) -> bool {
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
    fn up_in_an_empty_box_goes_back_through_what_the_person_said_newest_first() {
        let you = |text: &str| Part::You {
            text: text.to_owned(),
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
    fn an_agent_s_row_shows_its_log_under_a_bar_and_back_shows_the_conversation_again() {
        let (_folder, reading) = bridged(&[
            agent("a", "Read the app log"),
            agent("b", "Read the web log"),
            update_of(
                "a",
                serde_json::json!({ "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": "Reading it now." } }),
            ),
        ]);
        let mut shown = on_screen_with(&reading);
        let room = (1000.0, 600.0);
        assert!(shown.show(room, 0.0, true).bar.is_none());
        assert_eq!(shown.with_parts(<[Part]>::len), Some(2));
        // The first agent's log, under the bar that goes back and steps to the other.
        shown.open("a");
        assert_eq!(shown.focus(), Some("a"));
        let showing = shown.show(room, 0.0, true);
        assert!(showing.bar.is_some());
        // Its agent works, so its log says it works whatever the session is doing.
        assert!(showing.working.is_some());
        assert_eq!(
            shown.with_parts(<[Part]>::to_vec),
            Some(vec![Part::Said {
                text: "Reading it now.".to_owned()
            }])
        );
        assert_eq!(shown.on_bar(4.0, 16.0), Some(OnBar::Back));
        assert_eq!(shown.on_bar(4.0, 400.0), None);
        shown.sibling(true);
        assert_eq!(shown.focus(), Some("b"));
        shown.sibling(true);
        assert_eq!(shown.focus(), Some("a"));
        // What is said in an agent's log goes to the conversation's agent, about that agent,
        // until the person takes that off.
        assert!(!shown.tiles().is_empty());
        let said = shown.order("Only errors, please.");
        let Order::Say { text, .. } = &said else {
            panic!("{said:?}");
        };
        assert_eq!(
            text,
            "About your agent \u{201c}Read the app log\u{201d}:\n\nOnly errors, please."
        );
        // That is the first tile over the box, before the files, and comes off as one does.
        shown.attach(["/notes/plan.md".into()]);
        assert_eq!(
            shown.tiles(),
            [
                Attached::About("To Claude Code · About: Read the app log".into()),
                Attached::File("plan.md".into()),
            ]
        );
        assert!(shown.detach(1));
        assert!(shown.detach(0));
        assert!(!shown.detach(0));
        assert_eq!(
            shown.order("Only errors."),
            Order::Say {
                text: "Only errors.".to_owned(),
                files: Vec::new()
            }
        );
        // Said, it shows the conversation again, where the answer comes.
        shown.said(&said);
        assert_eq!(shown.focus(), None);
        assert!(!shown.go_back());
        assert!(shown.tiles().is_empty());
    }

    #[test]
    fn the_working_line_names_the_agents_at_work_while_none_of_their_rows_shows() {
        let mut got = vec![agent("a", "Read the app log")];
        // Enough said after the row for it to scroll out of view.
        for at in 0..40 {
            got.push(update_of(
                "theirs",
                serde_json::json!({ "sessionUpdate": "agent_message_chunk",
                "content": { "type": "text", "text": format!("Line {at}.\n\n") } }),
            ));
        }
        let (_folder, reading) = bridged(&got);
        let mut shown = on_screen_with(&reading);
        let showing = shown.show((1000.0, 300.0), 0.0, true);
        assert!(showing.working.is_some());
        let (frame, part) = shown.working_at.expect("names the agents at work");
        assert_eq!(part, 1);
        assert_eq!(shown.on_working(frame.x + 2.0, frame.y + 2.0), Some(1));
    }

    const ASKED: &str = "{\"type\":\"user\",\"message\":{\"content\":\"Sort the receipts\"}}\n";
    const SAID: &str = "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"Done. See [the list](https://list.example).\"}]}}\n";

    fn on_screen_with(reading: &Read) -> OnScreen {
        let mut shown = OnScreen::of((Agent::Claude, "one".to_owned()));
        shown.reading = Some(Arc::clone(reading));
        shown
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
        shown.open("a");
        shown.show(room, 0.0, true);
        assert!(shown.bar.is_some());

        // The person clears the conversation, from the agent's log that shows.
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
            revised: (Vec::new(), 0, None),
            working: false,
        };
        assert_eq!(found.replaced, Some(1));
        shown.take_in(found, Instant::now());

        // The conversation's own log shows, empty, and the next reading finds nothing new.
        assert_eq!(shown.focus(), None);
        assert!(shown.bar.is_none());
        assert_eq!(shown.with_parts(<[Part]>::len), Some(0));
        let showing = shown.show(room, 0.0, false);
        assert!(showing.parts.is_empty());
        assert_eq!(replaced(&reading, shown.replaced_seen), None);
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
        assert!(showing.working.is_none());
        assert_eq!(showing.offset, 0.0);
        let marks = showing.parts[1].1;
        assert_eq!(marks.marks().len(), marks.bounds().len());
        assert!(!marks.marks().is_empty());

        // A narrow view keeps its room at the sides.
        let showing = shown.show((300.0, 600.0), 0.0, false);
        assert_eq!(showing.left, 24.0);
    }

    #[test]
    fn the_working_line_takes_its_room_from_the_bottom_of_the_view() {
        let long = format!("{ASKED}{SAID}").repeat(40);
        let (_home, _file, reading) = reading(&long);
        assert!(grows(&reading));
        let mut shown = on_screen_with(&reading);
        let length = |showing: &Showing| (showing.length, showing.offset);
        let resting = shown.show((1000.0, 300.0), 0.0, false);
        let (whole, offset) = length(&resting);
        assert_eq!(offset, whole - 300.0);
        // Working: the view is that much shorter and still at the end, the line under it.
        let working = shown.show((1000.0, 300.0), offset, true);
        assert!(working.working.is_some());
        let (_, lower) = length(&working);
        assert!(lower > offset && lower < offset + 40.0, "{lower} {offset}");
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
        let menu = shown.menu("", 1, 0, 400.0).unwrap();
        assert_eq!((menu.lit, menu.rows.len()), (0, 2));
        assert_eq!(
            shown.answer(0, "").1,
            Some(Order::Answer {
                request: 1.into(),
                option: None
            })
        );
        assert_eq!(
            shown.answer(1, "").1,
            Some(Order::Answer {
                request: 1.into(),
                option: Some("always".into())
            })
        );
        shown.live.asks[0].request = 2.into();
        assert_eq!(shown.answer(1, "").1, None);
        assert_eq!(shown.menu("", 1, 0, 400.0).unwrap().lit, 0);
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
        assert!(shown.menu("", 0, 0, 308.0).is_some());
        let list = shown.asked_under.expect("the list's top");
        assert!(list < 300.0 - 60.0, "{list}");
        let asked = shown.show((1000.0, 300.0), offset, false);
        assert_eq!(asked.view, list - ASKED_OVER);
        assert_eq!(asked.offset, asked.length - asked.view);
        assert!(asked.offset > offset);
        // A list of the agent's commands takes none, and once it is answered the room is
        // the conversation's again.
        shown.live.asks.clear();
        let _ = shown.menu("", 0, 0, 308.0);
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
