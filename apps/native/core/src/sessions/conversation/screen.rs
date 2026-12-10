//! The conversations on screen: which sessions show as one, each one's view and the marks lent
//! to the shell, and the thread that keeps them read.
//!
//! No history is found or read on the thread that draws. One thread (`stir`) finds each
//! conversation's history and catches it up, five times a second while its agent works and for
//! a moment after, and not at all otherwise: an agent writes its history only while it works,
//! and what it reports about itself (`terminal::activity`) draws the window again, which stirs
//! the thread. The thread has the window drawn again when a conversation has grown.

use super::commands::{self, Listed};
use super::layout::{attached_row, column, lay_out, working_line};
use super::readings::Read;
use super::shows::{Chosen, Face, Known};
use super::view::View;
use crate::app;
use crate::board::ffi::{lent_card, rect, LentCard, NrCardMark};
use crate::ffi::{interface_language, with_shown, NrRect};
use crate::sessions::history::{Command, Part, Reading};
use crate::terminal::activity::Activity;
use crate::terminal::agent::Agent;
use crate::text::typeset;
use crate::Relock;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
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

/// The list of commands over a conversation's message box, as it shows now: its marks, from
/// the column's left edge and the view's top, the rows in view, the first of them and the
/// one lit.
pub(super) struct Menu<'a> {
    pub lent: &'a Lent,
    pub rows: Vec<crate::board::Frame>,
    pub first: usize,
    pub lit: usize,
}

/// One conversation on screen, in place of the terminal its session runs in.
pub(super) struct OnScreen {
    held: Held,
    /// Its history as far as it is read, once the reading thread has found it, and whether
    /// something is said in it, as the reading thread last saw.
    reading: Option<Read>,
    said: bool,
    /// How many things the person said in it, as the reading thread last saw.
    asked: usize,
    /// The commands its agent listed in it, and which listing of the history's they are
    /// (`Reading::commands`), as the reading thread last saw.
    commands: Vec<Command>,
    listed: u64,
    /// The list of commands over the message box, lent while it shows.
    menu: Option<Lent>,
    /// The files handed to the agent for the next thing said, by name, and the row that names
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
            said: false,
            asked: 0,
            commands: Vec::new(),
            listed: 0,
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

    /// The agent was handed files by these `names` for the next thing said.
    pub fn attach(&mut self, names: impl IntoIterator<Item = String>) {
        self.attached.extend(names);
    }

    /// The agent holds no files for the next thing said any more. True when it held some.
    pub fn detach(&mut self) -> bool {
        let held = !self.attached.is_empty();
        self.attached.clear();
        held
    }

    /// Whether the agent holds files for the next thing said.
    pub fn attached(&self) -> bool {
        !self.attached.is_empty()
    }

    /// The row that names what is attached, its top at `top` (`layout::attached_row`). Its
    /// marks are lent until it is next asked for.
    pub fn attached_row(&mut self, top: f64) -> &Lent {
        let marks = attached_row(&self.attached, self.across, top);
        self.row.insert(Lent::of(&marks))
    }

    /// The commands its agent takes that what is typed in the message box could be
    /// (`commands::matching`).
    pub fn commands(&self, typed: &str) -> Vec<Listed> {
        commands::matching(self.held.0, &self.commands, typed, interface_language())
    }

    /// Where its agent answers what is `said` to it, when that calls a command
    /// (`commands::answers`).
    pub fn answers(&self, said: &str) -> Option<commands::Answers> {
        commands::answers(self.held.0, &self.commands, said)
    }

    /// The list of the commands that what is typed in the message box could be, over a box
    /// whose top is `bottom` under the view's, command `lit` lit and the list scrolled from
    /// `first` (`commands::lay_out`). Its marks are lent until it is next asked for.
    pub fn menu(&mut self, typed: &str, lit: usize, first: usize, bottom: f64) -> Option<Menu<'_>> {
        let found = self.commands(typed);
        let Some(menu) = commands::lay_out(&found, lit, first, self.across, bottom) else {
            self.menu = None;
            return None;
        };
        let lent = self.menu.insert(Lent::of(&menu.marks));
        Some(Menu {
            lent,
            rows: menu.rows,
            first: menu.first,
            lit: menu.lit,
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
    /// the history is caught up for a moment even if the agent never reports that it works.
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

// MARK: Which face a session shows

/// What the person chose for each session they turned over (`shows::Chosen`), by id, until
/// the app quits.
static CHOSEN: Mutex<BTreeMap<String, Chosen>> = Mutex::new(BTreeMap::new());

/// The conversation session `id`'s agent is in, when its history is on this computer, and
/// whether the agent asks the person something.
fn held_by(id: &str) -> Option<(Held, bool)> {
    let sessions = app().sessions.relock();
    let terminal = sessions.get(id)?;
    let held = terminal
        .runs_here()
        .then(|| terminal.conversation())
        .flatten()?;
    Some((held, terminal.activity() == Activity::NeedsYou))
}

/// The moment a conversation is at, for a choice that ends with it (`Chosen::settled`):
/// another once the person has said something more, or the agent is in another conversation.
fn moment((_, conversation): &Held, asked: usize) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (conversation, asked).hash(&mut hasher);
    hasher.finish()
}

/// The sessions something was said in since the app started, by id. One of them is in a
/// conversation the person takes part in from its message box, so a conversation its agent
/// begins anew (`/clear`) shows as one from its first moment, with nothing said in it yet.
static SPOKEN_IN: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// Whether something counts as said in session `id`, given whether something is `said` in
/// the conversation its agent is in now: it does once it has in any (`SPOKEN_IN`).
fn spoken_in(id: &str, said: bool) -> bool {
    let mut spoken = SPOKEN_IN.relock();
    if said && !spoken.contains(id) {
        spoken.insert(id.to_owned());
    }
    said || spoken.contains(id)
}

/// What is known of session `id` for the face it shows, and the moment its conversation is
/// at. `None` when its agent is in no conversation that is known.
fn known(id: &str) -> Option<(Known, u64)> {
    let (held, asks) = held_by(id)?;
    let read = on_screen()
        .values()
        .find(|shown| shown.held == held)
        .map(|shown| (shown.said, shown.asked));
    let (said, asked) = read.unwrap_or_default();
    let said = spoken_in(id, said);
    Some((Known { said, asks }, moment(&held, asked)))
}

/// What the person chose for session `id`, as it stands while the session asks or not at
/// `moment` of its conversation (`Chosen::settled`).
fn chosen(id: &str, asks: bool, moment: u64) -> Chosen {
    let mut all = CHOSEN.relock();
    let Some(chosen) = all.get_mut(id) else {
        return Chosen::default();
    };
    *chosen = chosen.settled(asks, moment);
    *chosen
}

/// Whether session `id` shows its terminal and not its conversation (`shows`). `None` when it
/// has only its terminal: no agent runs in it, or one whose conversation is not known or not
/// read here, or nothing was said in it yet.
pub(crate) fn shows_terminal(id: &str) -> Option<bool> {
    let (known, moment) = known(id).filter(|(known, _)| known.said)?;
    Some(chosen(id, known.asks, moment).shows(known) == Face::Terminal)
}

/// Turns session `id` over, to its other face (`Chosen::turned`). False when it has only its
/// terminal (`shows_terminal`).
pub(crate) fn flip(id: &str) -> bool {
    let turned = known(id).and_then(|(known, moment)| chosen(id, known.asks, moment).turned(known));
    let Some(turned) = turned else {
        return false;
    };
    CHOSEN.relock().insert(id.to_owned(), turned);
    true
}

/// The person called a command of the agent's own that it answers in the terminal on screen
/// as `number`: its session shows its terminal until the person next says something
/// (`Chosen::commanding`).
pub(super) fn commands(number: u64) {
    let id = app()
        .shown_terminals
        .relock()
        .file(number)
        .map(str::to_owned);
    let Some(id) = id else {
        return;
    };
    let Some((known, moment)) = known(&id) else {
        return;
    };
    let commanding = chosen(&id, known.asks, moment).commanding(moment);
    CHOSEN.relock().insert(id, commanding);
}

/// The conversation of the agent in the terminal on screen as `number`, whether it shows in
/// the terminal's place (`shows`), and whether the agent is working. `None` when its agent is
/// in no conversation that is known. The conversation is on screen from then on, whichever
/// face shows: it is kept read, which is how it is known that something was said in it. One
/// put away when the session's last view went is on screen again as it was.
pub(super) fn wanted(number: u64) -> Option<(Held, bool, bool)> {
    let id = app().shown_terminals.relock().file(number)?.to_owned();
    let (held, asks) = held_by(&id)?;
    bring_back(number, &id, &held);
    let (said, asked) = with(number, held.clone(), |shown| (shown.said, shown.asked));
    let said = spoken_in(&id, said);
    let face = chosen(&id, asks, moment(&held, asked)).shows(Known { said, asks });
    Some((held, face == Face::Conversation, works(number)))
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
/// it was not: one begun for another conversation (the agent began a new one) starts over,
/// with the commands the same agent listed in the one before until it lists them again.
pub(super) fn with<T>(number: u64, held: Held, action: impl FnOnce(&mut OnScreen) -> T) -> T {
    let mut all = on_screen();
    let before = all
        .get(&number)
        .is_some_and(|shown| shown.held != held)
        .then(|| all.remove(&number))
        .flatten();
    action(all.entry(number).or_insert_with(|| {
        let mut shown = OnScreen::of(held);
        if let Some(before) = before.filter(|before| before.held.0 == shown.held.0) {
            shown.commands = before.commands;
        }
        shown
    }))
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
            (*number, shown.held.clone(), reading, shown.listed)
        })
        .collect();
    let mut lively = false;
    for (number, held, reading, listed) in watched {
        lively |= catch_up(number, &held, reading, listed);
    }
    lively
}

/// Finds the history of the conversation `held` terminal `number` shows, when it is not found
/// yet, and reads what was written to it since; `listed` is which of its listings of commands
/// is kept. True while it is to be caught up again.
fn catch_up(number: u64, held: &Held, reading: Option<Read>, listed: u64) -> bool {
    let reading = reading.or_else(|| begin(held));
    let mut grew = reading.as_ref().is_some_and(grows);
    let (said, asked) = reading.as_ref().map(says).unwrap_or_default();
    let commands = reading.as_ref().and_then(|reading| lists(reading, listed));
    let working = works(number);
    let now = Instant::now();
    let lively = shown(number, |shown| {
        if shown.held != *held {
            return true;
        }
        // A history another view had already read grows by nothing and still says something.
        grew |= said != shown.said;
        (shown.reading, shown.said, shown.asked) = (reading, said, asked);
        if let Some((commands, listed)) = commands {
            (shown.commands, shown.listed) = (commands, listed);
        }
        if working {
            shown.lively_until = now + LINGER;
        }
        now < shown.lively_until
    });
    if grew {
        crate::terminal::draw_again();
    }
    lively.unwrap_or(false)
}

fn begin((agent, conversation): &Held) -> Option<Read> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    app().conversations.reading(*agent, &home, conversation)
}

/// The commands the agent listed in `reading`'s history and which of its listings they are,
/// when that is another than the one `kept`.
fn lists(reading: &Read, kept: u64) -> Option<(Vec<Command>, u64)> {
    let reading = reading.relock();
    let (commands, listed) = reading.commands();
    (listed != kept).then(|| (commands.to_vec(), listed))
}

/// Whether something is said in `reading`'s history as far as it is read, and how many times
/// it moved on by the person (`Reading::turns`).
fn says(reading: &Read) -> (bool, usize) {
    let reading = reading.relock();
    (!reading.parts().is_empty(), reading.turns())
}

/// Reads what was written to `reading`'s history since it was last read. True when that added
/// to its parts.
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
