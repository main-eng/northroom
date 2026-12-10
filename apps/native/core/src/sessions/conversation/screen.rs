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

use super::commands::{self, Listed};
use super::layout::{attached_row, column, lay_out, working_line};
use super::readings::Read;
use super::view::View;
use crate::app;
use crate::board::ffi::{lent_card, rect, LentCard, NrCardMark};
use crate::ffi::{interface_language, with_shown, NrRect};
use crate::sessions::history::{Ask, Live, Part, Reading};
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
    /// How much of the view the parts scroll in, how long the conversation is as far as it is
    /// known, and how far down it the view's top is.
    pub view: f64,
    pub length: f64,
    pub offset: f64,
}

/// The list over a conversation's message box, as it shows now: its marks, from the column's
/// left edge and the view's top, the rows in view, the first of them and the one lit, and
/// whether it is the choices the agent gives with something it asks.
pub(super) struct Menu<'a> {
    pub lent: &'a Lent,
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
    /// The list over the message box, lent while it shows.
    menu: Option<Lent>,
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
            menu: None,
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
        }
    }

    /// Runs `action` on the conversation's parts as far as they are read, unless they are
    /// being read this moment.
    pub fn with_parts<T>(&self, action: impl FnOnce(&[Part]) -> T) -> Option<T> {
        let reading = unless_read(self.reading.as_ref()?)?;
        Some(action(reading.parts()))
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
        let across = self.across;
        let copied = self.with_parts(|parts| {
            self.view.copied(parts, &mut |_, part, open| {
                lay_out(part, open, across, language, &mut typeset::measure)
            })
        })?;
        (!copied.is_empty()).then_some(copied)
    }

    /// The conversation as it is kept while no view shows it: the marks lent are let go.
    fn put_away(mut self) -> Self {
        self.lent.clear();
        self.working = None;
        (self.menu, self.row) = (None, None);
        self
    }

    /// The files at these `paths` go with the next thing said.
    pub fn attach(&mut self, paths: impl IntoIterator<Item = String>) {
        self.attached.extend(paths);
    }

    /// No file goes with the next thing said any more. True when some did.
    pub fn detach(&mut self) -> bool {
        let held = !self.attached.is_empty();
        self.attached.clear();
        held
    }

    /// Whether files go with the next thing said.
    pub fn attached(&self) -> bool {
        !self.attached.is_empty()
    }

    /// The row that names what is attached, its top at `top` (`layout::attached_row`). Its
    /// marks are lent until it is next asked for.
    pub fn attached_row(&mut self, top: f64) -> &Lent {
        let names: Vec<String> = self.attached.iter().map(|path| named(path)).collect();
        let marks = attached_row(&names, self.across, top);
        self.row.insert(Lent::of(&marks))
    }

    /// What the agent takes by name that what is typed in the message box could be
    /// (`commands::matching`).
    pub fn commands(&self, typed: &str) -> Vec<Listed> {
        commands::matching(&self.live, typed)
    }

    /// What the agent asks leave for and the person has not answered, the first of them.
    pub fn asks(&self) -> Option<&Ask> {
        self.live.asks.first()
    }

    /// What the app orders the bridge when the person says `text`: an earlier conversation
    /// taken up (`commands::takes_up`) or an option set (`commands::sets`), when that is what
    /// it says, else the words said to the agent with what is attached.
    pub fn order(&self, text: &str) -> Order {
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
                text: text.to_owned(),
                files: self.attached.clone(),
            },
        }
    }

    /// The list over a message box whose top is `bottom` under the view's, row `lit` lit and
    /// the list scrolled from `first` (`commands::lay_out`): what `typed` in the box could be
    /// of what the agent takes by name, else the choices the agent gives with what it asks.
    /// Its marks are lent until it is next asked for.
    pub fn menu(&mut self, typed: &str, lit: usize, first: usize, bottom: f64) -> Option<Menu<'_>> {
        let commanding = commands::being_typed(typed).is_some();
        let asks = self.live.asks.first().filter(|_| !commanding);
        let found = asks.map_or_else(|| self.commands(typed), commands::choices);
        let heading = asks.map(|asks| asks.title.as_str());
        let asked = asks.is_some();
        let Some(menu) = commands::lay_out(&found, heading, (lit, first), self.across, bottom)
        else {
            self.menu = None;
            return None;
        };
        let lent = self.menu.insert(Lent::of(&menu.marks));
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

    /// Something was just said to the agent: the view goes to the end, where it will show, and
    /// the log is caught up for a moment even if the bridge is slow to report that it works.
    pub fn said(&mut self) {
        self.draft.clear();
        self.attached.clear();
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
        let line = working.then(|| working_line(across, height, interface_language()));
        let under = line.as_ref().map_or(0.0, |(_, room)| *room);
        self.working = line.map(|(mark, _)| Lent::of(&[mark]));
        self.scrolls_in = height - under;
        let reading = self.reading.clone();
        if let Some(reading) = reading.as_ref().and_then(unless_read) {
            if !reading.parts().is_empty() {
                self.lay_out(reading.parts(), (across, self.scrolls_in), wanted);
            }
        }
        self.showing()
    }

    /// Has the view show `parts`, and lends the marks of the parts that are in it.
    fn lay_out(&mut self, parts: &[Part], room: Room, wanted: f64) {
        let language = interface_language();
        let mut laid_again = Vec::new();
        self.view.show(parts, room, wanted, &mut |at, part, open| {
            laid_again.push(at);
            lay_out(part, open, room.0, language, &mut typeset::measure)
        });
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
            view: self.scrolls_in,
            length: shown.length,
            offset: shown.offset,
        }
    }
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

fn works(number: u64) -> bool {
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
    let Some(kept) = PUT_AWAY.relock().remove(id) else {
        return;
    };
    if kept.held == *held {
        all.insert(number, kept.back());
    }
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
    let watched: Vec<(u64, Held, Option<Read>, u64)> = on_screen()
        .iter()
        .map(|(number, shown)| {
            let reading = shown.reading.clone();
            (*number, shown.held.clone(), reading, shown.live.revision)
        })
        .collect();
    let mut lively = false;
    for (number, held, reading, revision) in watched {
        lively |= catch_up(number, &held, reading, revision);
    }
    lively
}

/// Finds the log of the conversation `held` terminal `number` shows, when it is not found
/// yet, and reads what was written to it since; `revision` is which state of what the agent
/// offers and asks is kept. True while it is to be caught up again.
fn catch_up(number: u64, held: &Held, reading: Option<Read>, revision: u64) -> bool {
    let found = reading.is_none();
    let reading = reading.or_else(|| begin(held));
    // A log another view had already read grows by nothing and still says something.
    let mut changed = reading.as_ref().is_some_and(grows) || (found && reading.is_some());
    let live = reading
        .as_ref()
        .and_then(|reading| offers(reading, revision));
    changed |= live.is_some();
    let working = works(number);
    let now = Instant::now();
    let lively = shown(number, |shown| {
        if shown.held != *held {
            return true;
        }
        shown.reading = reading;
        if let Some(live) = live {
            shown.live = live;
        }
        if working {
            shown.lively_until = now + LINGER;
        }
        now < shown.lively_until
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

/// Reads what was written to `reading`'s log since it was last read. True when that added to
/// its parts.
fn grows(reading: &Read) -> bool {
    let extent = |parts: &[Part]| (parts.len(), parts.last().map_or(0, Part::weight));
    let mut reading = reading.relock();
    let before = extent(reading.parts());
    reading.catch_up();
    extent(reading.parts()) != before
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;
    use std::sync::Arc;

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

    const ASKED: &str = "{\"type\":\"user\",\"message\":{\"content\":\"Sort the receipts\"}}\n";
    const SAID: &str = "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"text\",\"text\":\"Done. See [the list](https://list.example).\"}]}}\n";

    fn on_screen_with(reading: &Read) -> OnScreen {
        let mut shown = OnScreen::of((Agent::Claude, "one".to_owned()));
        shown.reading = Some(Arc::clone(reading));
        shown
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
