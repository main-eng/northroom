//! The start box: the message box at the foot of an empty tab, where a session
//! begins with what is said in it. A person who has just opened a folder is shown where to
//! type, not a row to find at the foot of the sidebar.
//!
//! It is the conversation's own box where a conversation has it, at the tab's foot
//! (`conversation::layout::message_box`), so it is where it was once the session shows, and a
//! skin's picture is whole over it. It has that box's buttons in their places: a plus that lists
//! what the box takes, the microphone and, once it holds something, the button that says it. Where a
//! conversation says what its agent is set to (`conversation::options`) are the model and effort
//! a session would start with, and a press on them lists the others, which are set for the next
//! (`northroom_bridge::next`), and the agents to start in place of the one the box asks for. The
//! mark that begins a command and the plus list what the agent last said it takes
//! (`Begins::takes`) over the box, as no agent runs yet to say it. Return, or the button at its
//! right, starts a session in the folder worked in, as the sessions list's first row does
//! (`Columns::start_terminal`), and what was typed is the first thing said in it, once its
//! conversation shows (`take_first`).
//!
//! A web address typed in it is a page to open and not something to say: the list over the box
//! has a row for it, which Return picks and which opens it in a web tab (`opens`). Escape puts
//! the row away, and the address is said to the agent.
//!
//! It offers only what starts a conversation (`offered`): a known agent the app's bridge runs
//! (ADR-0021), by its plain command or by one from the settings file the person has let run.
//! With none of those the tab has no box, and the sessions list's first row starts a terminal
//! as before.

use super::conversation::commands;
use super::conversation::layout::{self, Holds};
use super::conversation::options::{self, Names, Options};
use super::history::{self, Live};
use super::start::{self, Choice, Source};
use crate::board::Frame;
use crate::menus::{Entry, Menu};
use crate::strings::{self, key};
use crate::terminal::agent::Agent;
use crate::terminal::launch::Elsewhere;
use crate::Relock;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// What the box dictates as (`dictation`), where a conversation's box does as its terminal's
/// number: those begin at 1.
pub const NUMBER: u64 = 0;
/// What an entry of the box's menu begins with, before the command its row starts.
const ENTRY: &str = "begin:";

/// What of `choices` the box offers: each known agent's row that `runs` without a question
/// first and `converses`, in the order the new-session menu lists them.
pub fn offered(
    choices: Vec<Choice>,
    runs: impl Fn(&Choice) -> bool,
    converses: impl Fn(&str) -> bool,
) -> Vec<Choice> {
    let offers =
        |choice: &Choice| choice.agent.is_some() && runs(choice) && converses(&choice.command);
    choices.into_iter().filter(offers).collect()
}

/// The row of `offered` the box starts: the one `picked` in its menu while it is still
/// offered, else the one a plain press on the sessions list's first row starts
/// (`start::default_of` of the command started `last`), else the first. `None` with nothing
/// offered.
pub fn starts(offered: &[Choice], picked: Option<&str>, last: Option<&str>) -> Option<usize> {
    if offered.is_empty() {
        return None;
    }
    let at = |command: &str| offered.iter().position(|choice| choice.command == command);
    picked
        .and_then(at)
        .or_else(|| start::default_of(offered, last))
        .or(Some(0))
}

/// The rows of the box's menu for the agents `offered`, each by its command as typed, the one it
/// `starts` ticked. None where there is one alone to start.
pub fn agents(offered: &[Choice], starts: Option<usize>) -> Vec<Entry> {
    let row = |(at, choice): (usize, &Choice)| {
        Entry::item(format!("{ENTRY}{}", choice.command), choice.name.clone())
            .ticked(starts == Some(at))
    };
    match offered.len() {
        0 | 1 => Vec::new(),
        _ => offered.iter().enumerate().map(row).collect(),
    }
}

/// The command of the row of the box's menu with entry `id`.
pub fn picked(id: &str) -> Option<&str> {
    id.strip_prefix(ENTRY)
}

/// Where the box and what is in it are drawn, in the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed {
    pub frame: Frame,
    /// Where its lines go: the top of the first and the room for those that show.
    pub words: Frame,
    /// Its type's size and its line.
    pub face: (f64, f64),
    /// The square at its left end of the button that lists what the box takes, at the last
    /// line, and the plus on it.
    pub lists: Frame,
    pub plus: Frame,
    /// The microphone's square, where the app dictates.
    pub microphone: Option<Frame>,
    /// Where the words that say what a session starts with go (`Begins::options`).
    pub options: Frame,
    /// The square at its right end of the button that starts the session, and the arrow on it,
    /// while the box has that button (`conversation::sending`).
    pub says: Option<Frame>,
    pub arrow: Option<Frame>,
    /// The rows of tiles over it that show what is attached, when something is.
    pub attached: Option<Frame>,
}

impl Placed {
    /// The top of the box, or of what is attached over it.
    pub fn top(&self) -> f64 {
        self.attached.map_or(self.frame.y, |row| row.y)
    }

    /// The top of a menu `height` tall that opens over the box.
    pub fn menu_top(&self, height: f64) -> f64 {
        options::menu_top(self.top(), height)
    }
}

/// The box in a tab at `area` at rest: one line tall, with nothing attached.
pub fn rests(area: Frame) -> Frame {
    place(area, Holds::default()).frame
}

/// What is left of the tab at `area` under the box, where the dots of Home's pages are.
pub fn under(area: Frame) -> Frame {
    let rests = rests(area);
    let foot = rests.y + rests.height;
    Frame {
        y: foot,
        height: (area.y + area.height - foot).max(0.0),
        ..rests
    }
}

/// How wide the words that say what a session starts with may be in the box of a tab at `area`
/// (`Begins::options`), with a microphone when it `dictates`.
pub fn options_room(area: Frame, dictates: bool) -> f64 {
    layout::options_room(area.width, dictates)
}

/// The box in a tab at `area` that holds `holds`: where a conversation in that tab has its box,
/// as wide as a conversation's column, at the tab's foot. Lines are added over its foot, as a
/// conversation's are, and what is attached is over it.
pub fn place(area: Frame, holds: Holds) -> Placed {
    let laid = layout::message_box(area.width, area.height, holds);
    let moved = |frame: Frame| Frame {
        x: frame.x + area.x,
        y: frame.y + area.y,
        ..frame
    };
    Placed {
        frame: moved(laid.frame),
        words: moved(laid.words),
        face: laid.face,
        lists: moved(laid.lists),
        plus: moved(layout::lists_mark(laid.lists)),
        microphone: laid.microphone.map(moved),
        options: moved(laid.options),
        says: laid.says.map(moved),
        arrow: laid.says.map(layout::says_arrow).map(moved),
        attached: laid.attached.map(moved),
    }
}

/// The first thing said in a session: the words, and the files attached to them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct First {
    pub words: String,
    pub files: Vec<PathBuf>,
}

/// What was said in the box for each session it started, by the session's id, until that
/// session's conversation shows.
#[derive(Debug, Default)]
struct Waiting(BTreeMap<String, First>);

/// What was said to start a session on another computer, by what the asking goes by, until that
/// computer says which session it is.
static ASKED: Mutex<BTreeMap<String, First>> = Mutex::new(BTreeMap::new());

/// What was said to another computer and not taken there, until the box it came from has it
/// again: by the session's id, or under no name what an empty tab's box said.
static GIVEN_BACK: Mutex<BTreeMap<String, First>> = Mutex::new(BTreeMap::new());

/// What was said in `session` was not taken: its box gets it back, or the empty tab's when it runs
/// no more.
pub(crate) fn give_back(session: Option<&Elsewhere>, first: First) {
    let id = session.map(Elsewhere::id).unwrap_or_default();
    let mut given_back = GIVEN_BACK.relock();
    let before = given_back.remove(&id).unwrap_or_default();
    given_back.insert(id, before.then(first));
    drop(given_back);
    // The box is drawn with it.
    crate::notify_shown();
}

/// The session asked for by `token` was not started: what was said to start it goes back.
pub(crate) fn refused(token: &str) {
    let first = ASKED.relock().remove(token);
    if let Some(first) = first {
        give_back(None, first);
    }
}

/// The computer with `key` started `session` for what was asked by `token`: what was said to
/// start it is the first thing said in it.
pub(crate) fn started(token: &str, key: &str, session: &str) {
    let Some(first) = ASKED.relock().remove(token) else {
        return;
    };
    let far = Elsewhere {
        computer: key.to_owned(),
        session: session.to_owned(),
    };
    WAITING.relock().0.insert(far.id(), first);
}

impl First {
    /// This, and `next` after it.
    fn then(mut self, next: Self) -> Self {
        self.words = self.before(&next.words);
        self.files.extend(next.files);
        self
    }

    /// Its words with what is `typed` in the box by now after them.
    pub fn before(&self, typed: &str) -> String {
        match (self.words.is_empty(), typed.is_empty()) {
            (_, true) => self.words.clone(),
            (true, _) => typed.to_owned(),
            _ => format!("{}\n\n{typed}", self.words),
        }
    }
}

impl Waiting {
    /// Keeps `first` for session `id`, and lets go of those kept for a session of this computer's
    /// that is not among `open` any more: it ended before its conversation showed. `open` says
    /// nothing of another computer's.
    fn keep(&mut self, id: &str, first: First, open: &[String]) {
        self.0
            .retain(|kept, _| open.contains(kept) || Elsewhere::of(kept).is_some());
        self.0.insert(id.to_owned(), first);
    }

    fn take(&mut self, id: &str) -> Option<First> {
        self.0.remove(id)
    }
}

static WAITING: Mutex<Waiting> = Mutex::new(Waiting(BTreeMap::new()));

// MARK: For the shell

/// The box as a tab shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct Begins {
    pub agent: Agent,
    /// The command of the row it starts.
    pub command: String,
    /// What it is called: the agent's name, or the command as typed when it is one from the
    /// settings file.
    pub name: String,
    /// What the box says while it is empty.
    pub asks: String,
    /// What the pointer resting on the words that say what it starts with is told.
    pub hint: String,
    /// Whether it offers more than the one agent.
    pub chooses: bool,
    /// What the agent takes by name, and the options its next conversation starts with
    /// (`history::starts_with`). No options for a command from the settings file, which may ask
    /// for a model itself.
    pub takes: Live,
}

impl Begins {
    /// What a session starts with, laid out in at most `room` of the box: the model, or for an
    /// agent that is not known to have any, its name while there is another to choose. The box
    /// names the agent itself while it is empty.
    pub fn options(&self, room: f64) -> Options {
        let mut names = self.names();
        if self.chooses {
            names.model = names.model.or(Some(&self.name));
        }
        options::lay_out(names, room, &mut crate::text::typeset::measure)
    }

    /// Whether the agent's model or effort is known.
    fn has_options(&self) -> bool {
        self.names().model.is_some()
    }

    fn names(&self) -> Names<'_> {
        Names::of(&self.takes.settings, &self.takes.settings)
    }
}

fn language() -> &'static str {
    crate::ffi::interface_language()
}

/// What the box offers now (`offered`) of what a new session can start with. Nothing before a
/// drive is open.
fn offered_now() -> Vec<Choice> {
    let folder = crate::ffi::with_columns(|columns| {
        let top = crate::workspace::Location::ROOT;
        columns.workspace().require_directory(&top).ok()
    });
    let Some(folder) = folder.flatten() else {
        return Vec::new();
    };
    let approved = start::Approved::read(&crate::paths::get().support);
    let runs = |choice: &Choice| approved.lets_run(choice);
    let choices = crate::menus::ffi::start_choices();
    match super::starts::shown() {
        Some(there) => offered(choices, runs, |command| {
            there.converses.iter().any(|converses| converses == command)
        }),
        None => offered(choices, runs, |command| {
            super::bridge::through(command, &folder) != command
        }),
    }
}

/// The box a tab that shows nothing has, starting the row `picked` in its menu while that is
/// offered. `None` when it offers nothing, and the tab has no box.
pub fn begins(picked: Option<&str>) -> Option<Begins> {
    let offered = offered_now();
    let last = crate::ffi::agent_started_last();
    let choice = offered.get(starts(&offered, picked, last.as_deref())?)?;
    let agent = choice.agent?;
    let chooses = offered.len() > 1;
    let says = |key| strings::text(language(), key).replace("{agent}", agent.label());
    let mut begins = Begins {
        agent,
        command: choice.command.clone(),
        name: match choice.source {
            Source::Settings => choice.name.clone(),
            Source::Known | Source::Terminal => agent.label().to_owned(),
        },
        asks: says(match crate::web::TABS {
            true => key::SESSIONS_BEGIN_WEB,
            false => key::SESSIONS_BEGIN,
        }),
        hint: String::new(),
        chooses,
        takes: takes(choice, agent),
    };
    begins.hint = says(match (begins.has_options(), chooses) {
        (true, true) => key::SESSIONS_OPTIONS_BEGIN,
        (true, false) => key::SESSIONS_OPTIONS_HINT,
        (false, _) => key::SESSIONS_BEGIN_CHOOSES,
    })
    .replace("{set}", &options::said(&begins.takes.settings));
    Some(begins)
}

fn takes(choice: &Choice, agent: Agent) -> Live {
    let mut takes = match super::starts::shown() {
        Some(there) => history::offers(&there.next_of(agent)),
        None => history::starts_with(&crate::paths::get().bridge(), agent),
    };
    if choice.source != Source::Known {
        takes.settings.clear();
    }
    takes
}

/// Has the next conversation of the agent `begins` names start with `option` set to `value`, as
/// one picked in a conversation would.
pub fn set(begins: &Begins, option: &str, value: &str) {
    let Some(agent) = begins.agent.bridged() else {
        return;
    };
    if let Some(there) = crate::places::shown() {
        return crate::remote::app::starts_with(&there, agent, option, value);
    }
    let kept = northroom_bridge::next::pick(&crate::paths::get().bridge(), agent, option, value);
    if let Err(error) = kept {
        eprintln!("what a new session starts with was not kept: {error}");
    }
}

/// What `said` in the box does in place of starting a session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
    /// The person is asked which files go with what is said.
    PicksFiles,
    /// The next session starts with this option (its id) set to this value.
    Sets(String, String),
}

/// What `said` does of `takes` other than being the first thing said (`Does`), as it would in a
/// conversation. `None` when it is said.
pub fn does(takes: &Live, said: &str) -> Option<Does> {
    if commands::attaches(takes, said) {
        return Some(Does::PicksFiles);
    }
    let (setting, value) = commands::sets(takes, said)?;
    Some(Does::Sets(setting.id.clone(), value.to_owned()))
}

/// The address of the page that what is `typed` opens in a web tab, where there are web tabs
/// (ADR-0028): an address alone, as in Search ⌘K (`commands::web_row`). Words are said to the
/// agent, and never searched for on the web from here.
pub fn opens(typed: &str) -> Option<String> {
    crate::web::typed_address(typed).filter(|_| crate::web::TABS)
}

/// What the row that opens a page says after its address.
pub(crate) fn opens_words() -> &'static str {
    strings::text(language(), key::PALETTE_OPEN_WEB)
}

/// What the pointer resting on the button at the box's right is told: what a conversation's
/// box says of the button that says what is in it.
pub fn says_hint() -> &'static str {
    strings::text(language(), key::SESSIONS_MESSAGE_SAYS)
}

/// What the pointer resting on the plus is told, as a conversation's box says of its own.
pub fn lists_hint() -> &'static str {
    strings::text(language(), key::SESSIONS_MESSAGE_LISTS)
}

/// The menu a press on what `begins` starts with opens (`options::menu`): the agent's models and
/// efforts, and the agents to choose from, the one of the row `chosen` in it as the one it is at.
pub fn begins_menu(begins: &Begins, chosen: Option<&str>) -> Menu {
    let offered = offered_now();
    let last = crate::ffi::agent_started_last();
    let agents = agents(&offered, starts(&offered, chosen, last.as_deref()));
    options::menu(&begins.takes.settings, Some(agents), language())
}

/// Starts a session that runs `command` in the folder worked in and shows it, as choosing its
/// row of the new-session menu does, so the next plain press starts it again; `words`
/// with the `files` attached are the first thing said in it (`take_first`). False when nothing
/// is typed or attached or the drive refuses, and the box keeps what it holds.
pub fn begin(command: &str, words: &str, files: &[PathBuf]) -> bool {
    let words = words.trim();
    if (words.is_empty() && files.is_empty()) || command.is_empty() {
        return false;
    }
    let first = First {
        words: words.to_owned(),
        files: files.to_vec(),
    };
    let there = crate::ffi::with_columns(|columns| {
        let folder = columns.worked_in();
        columns.starts_there(&folder)
    });
    if let Some((key, folder)) = there.flatten() {
        // Held while it is asked: the answer waits for what was said.
        let mut asked = ASKED.relock();
        let token = crate::remote::app::start(&key, &folder, Some(command));
        if let Some(token) = &token {
            crate::terminal::resume::chose(command);
            asked.insert(token.clone(), first);
        }
        return token.is_some();
    }
    let started = crate::ffi::with_columns(|columns| {
        let id = columns.start_terminal(language())?;
        let open = columns.sessions().iter().map(|open| open.id.clone());
        Ok::<_, crate::workspace::DriveError>((id, open.collect::<Vec<String>>()))
    });
    let (id, open) = match started {
        Some(Ok(started)) => started,
        Some(Err(error)) => {
            eprintln!("a session was not started from the empty tab: {error}");
            return false;
        }
        None => return false,
    };
    crate::terminal::resume::chose(command);
    crate::ffi::run_at_start(&id, command);
    WAITING.relock().keep(&id, first, &open);
    true
}

/// What was said in the box to start the session the terminal on screen as `number` shows,
/// once: the conversation's view says it as it first shows the conversation.
pub fn take_first(number: u64) -> Option<First> {
    let id = crate::app()
        .shown_terminals
        .relock()
        .file(number)?
        .to_owned();
    WAITING.relock().take(&id)
}

/// What another computer did not take of what was said in the empty tab's box, once: it goes back
/// in the box, before what is typed there by now (`First::before`).
pub fn given_back() -> Option<First> {
    GIVEN_BACK.relock().remove("")
}

/// As `given_back`, of what was said in the conversation the terminal on screen as `number` shows.
pub(super) fn given_back_in(number: u64) -> Option<First> {
    // Asked with each frame, and there is hardly ever any.
    if GIVEN_BACK.relock().is_empty() {
        return None;
    }
    let shown = crate::app().shown_terminals.relock();
    let id = shown.file(number)?.to_owned();
    drop(shown);
    GIVEN_BACK.relock().remove(&id)
}

#[cfg(test)]
mod tests {
    use super::super::conversation::layout::{Attached, Lines};
    use super::*;
    use crate::menus::Check;
    use crate::sessions::history::{Kind, Role, Setting, Value};

    fn row(command: &str, agent: Option<Agent>, source: Source) -> Choice {
        Choice {
            name: command.to_owned(),
            command: command.to_owned(),
            agent,
            source,
        }
    }

    fn listed() -> Vec<Choice> {
        vec![
            row("claude", Some(Agent::Claude), Source::Known),
            row("codex", Some(Agent::Codex), Source::Known),
            row("cursor-agent", Some(Agent::Cursor), Source::Known),
            row("claude --model opus", Some(Agent::Claude), Source::Settings),
            row("claude --resume", Some(Agent::Claude), Source::Settings),
            row("aider", None, Source::Settings),
            row("", None, Source::Terminal),
        ]
    }

    fn commands(rows: &[Choice]) -> Vec<&str> {
        rows.iter().map(|row| row.command.as_str()).collect()
    }

    fn begins_with_a_model() -> Begins {
        let value = |id: &str, name: &str| Value {
            id: id.to_owned(),
            name: name.to_owned(),
            about: String::new(),
        };
        Begins {
            agent: Agent::Claude,
            command: "claude".to_owned(),
            name: "Claude Code".to_owned(),
            asks: String::new(),
            hint: String::new(),
            chooses: false,
            takes: Live {
                settings: vec![Setting {
                    id: "model".to_owned(),
                    name: "Model".to_owned(),
                    current: "opus".to_owned(),
                    values: vec![value("opus", "Opus 5.6"), value("fable", "")],
                    kind: Kind::Choice,
                    role: Role::Model,
                }],
                ..Live::default()
            },
        }
    }

    #[test]
    fn a_command_of_the_box_s_own_starts_no_session() {
        let takes = begins_with_a_model().takes;
        assert_eq!(does(&takes, "/attach "), Some(Does::PicksFiles));
        let sets = Does::Sets("model".to_owned(), "fable".to_owned());
        assert_eq!(does(&takes, "/model fable"), Some(sets));
        // An option is set, whatever words a command of the same name takes.
        let mut begins = begins_with_a_model();
        begins.takes.commands = vec![crate::sessions::history::Command {
            name: "model".to_owned(),
            input: true,
            about: String::new(),
        }];
        let listed = crate::sessions::conversation::ffi::begin_command(&begins, "/model", 0);
        assert!(!listed.expect("the option").input);
        // The agent's to answer.
        assert_eq!(does(&takes, "/model retired"), None);
        assert_eq!(does(&takes, "/review"), None);
        assert_eq!(does(&takes, "Tidy the notes"), None);
    }

    #[test]
    fn a_web_address_alone_is_a_page_to_open_and_words_are_the_agents() {
        use crate::sessions::conversation::ffi::begin_command;
        let begins = begins_with_a_model();
        for said in [
            "Tidy the notes",
            "Summarise example.com",
            "/model",
            "",
            "a@b.com",
        ] {
            assert_eq!(opens(said), None, "{said}");
        }
        let row = begin_command(&begins, " example.com/news ", 0);
        if !crate::web::TABS {
            assert_eq!((opens("example.com"), row), (None, None));
            return;
        }
        let page = "https://example.com/news".to_owned();
        assert_eq!(opens(" example.com/news "), Some(page));
        let row = row.expect("a row that opens it");
        // Return picks the row as it is, and what it says is the address.
        assert!(row.command && !row.goes_on && !row.input);
        assert_eq!(opens(&row.typed), opens("example.com/news"));
        assert_eq!(begin_command(&begins, "example.com", 1), None);
    }

    #[test]
    fn the_box_offers_the_agents_that_start_a_conversation_without_a_question() {
        // Cursor's session is its own terminal program, and one command was never approved.
        let offers = offered(
            listed(),
            |choice| choice.command != "claude --resume",
            |command| !command.starts_with("cursor"),
        );
        assert_eq!(
            commands(&offers),
            ["claude", "codex", "claude --model opus"]
        );
        // A terminal and a command of no known agent are never a conversation.
        let all = offered(listed(), |_| true, |_| true);
        assert!(all.iter().all(|choice| choice.agent.is_some()));
        assert_eq!(all.len(), 5);
        assert!(offered(listed(), |_| true, |_| false).is_empty());
    }

    #[test]
    fn it_starts_what_was_picked_then_what_was_started_last_then_the_first() {
        let offers = offered(listed(), |_| true, |_| true);
        assert_eq!(starts(&offers, None, None), Some(0));
        assert_eq!(starts(&offers, None, Some("codex")), Some(1));
        // Flags that carry over name the same program's row.
        assert_eq!(starts(&offers, None, Some("codex --full-auto")), Some(1));
        assert_eq!(
            starts(&offers, Some("claude --model opus"), Some("codex")),
            Some(3)
        );
        // What was picked and is offered no more, or started last and is no row: the next.
        assert_eq!(starts(&offers, Some("gemini"), Some("codex")), Some(1));
        assert_eq!(starts(&offers, None, Some("zsh")), Some(0));
        assert_eq!(starts(&[], Some("claude"), Some("claude")), None);
    }

    #[test]
    fn its_menu_lists_the_agents_it_offers_with_the_one_it_starts_ticked() {
        let offers = offered(listed(), |_| true, |command| command != "cursor-agent");
        let rows = agents(&offers, Some(1));
        let named: Vec<(&str, &str)> = rows
            .iter()
            .map(|entry| (entry.id.as_str(), entry.title.as_str()))
            .collect();
        assert_eq!(
            named[..2],
            [("begin:claude", "claude"), ("begin:codex", "codex")]
        );
        assert_eq!(named.len(), 4);
        let ticked = rows.iter().map(|entry| entry.check == Check::On);
        assert_eq!(ticked.collect::<Vec<bool>>(), [false, true, false, false]);
        assert_eq!(
            picked("begin:claude --model opus"),
            Some("claude --model opus")
        );
        assert_eq!(picked("start-terminal"), None);
        // One alone is no choice.
        assert!(agents(&offers[..1], Some(0)).is_empty());
    }

    #[test]
    fn the_box_names_the_model_a_session_starts_with_or_the_agent_where_none_is_known() {
        let texts = |begins: &Begins| -> Vec<String> {
            let marks = begins.options(400.0).marks;
            let text = |(mark, _)| match mark {
                crate::board::card::Mark::Line { text, .. } => Some(text),
                _ => None,
            };
            marks.into_iter().filter_map(text).collect()
        };
        let mut begins = begins_with_a_model();
        assert_eq!(texts(&begins), ["Opus 5.6"]);
        begins.takes.settings.clear();
        // The empty box asks for the agent by name, and there is no other to choose.
        assert!(texts(&begins).is_empty());
        begins.chooses = true;
        assert_eq!(texts(&begins), ["Claude Code"]);
    }

    const TAB: Frame = Frame {
        x: 240.0,
        y: 42.0,
        width: 1040.0,
        height: 758.0,
    };

    #[test]
    fn the_box_is_where_a_conversation_has_its_own_at_the_tabs_foot() {
        let holds = Holds {
            dictates: true,
            says: true,
            options: 120.0,
            ..Holds::default()
        };
        let placed = place(TAB, holds);
        assert_eq!(placed.frame, rests(TAB));
        // As wide as a conversation's column, in the middle of the tab's width.
        assert_eq!((placed.frame.x, placed.frame.width), (400.0, 720.0));
        assert_eq!(placed.frame.height, 44.0);
        // Where a conversation in this tab has its box, so it does not move as a session shows,
        // and its buttons where a conversation's are, the words between.
        let theirs = layout::message_box(1040.0, 758.0, holds);
        assert_eq!(placed.frame.y, 42.0 + theirs.frame.y);
        let microphone = placed.microphone.expect("a microphone");
        assert_eq!(placed.lists.x, 240.0 + theirs.lists.x);
        let (says, arrow) = placed.says.zip(placed.arrow).expect("a button");
        assert_eq!(says.x, 240.0 + theirs.says.expect("theirs").x);
        assert_eq!(placed.options.x, 240.0 + theirs.options.x);
        assert_eq!(microphone.x, 240.0 + theirs.microphone.expect("theirs").x);
        assert!(placed.lists.x > placed.frame.x && placed.lists.x < placed.words.x);
        assert!(placed.words.x + placed.words.width < placed.options.x);
        assert!(placed.options.x + placed.options.width < microphone.x);
        assert!(says.x + says.width < placed.frame.x + placed.frame.width);
        let within = |inner: Frame, outer: Frame| {
            inner.x >= outer.x
                && inner.y >= outer.y
                && inner.x + inner.width <= outer.x + outer.width
                && inner.y + inner.height <= outer.y + outer.height
        };
        assert!(within(arrow, says) && within(says, placed.frame));
        assert!(within(placed.plus, placed.lists) && within(placed.lists, placed.frame));
        assert!(within(microphone, placed.frame) && within(placed.words, placed.frame));
        assert!(within(placed.options, placed.frame));
        assert_eq!(placed.face, (15.0, 24.0));
        // The dots of Home's pages are in what is left of the tab under it.
        let under = under(TAB);
        assert_eq!(under.y, placed.frame.y + placed.frame.height);
        assert_eq!((under.y + under.height, under.height), (800.0, 16.0));
        assert_eq!((under.x, under.width), (400.0, 720.0));
    }

    #[test]
    fn lines_are_added_over_its_foot_as_a_conversations_are() {
        let lines = |lines| Holds {
            lines,
            ..Holds::default()
        };
        let one = place(TAB, Holds::default());
        let four = place(TAB, lines(Lines::Over(4)));
        let foot = |placed: &Placed| placed.frame.y + placed.frame.height;
        assert_eq!(foot(&four), foot(&one));
        assert!(four.frame.height > one.frame.height + 3.0 * 24.0);
        // Its buttons stay at its foot.
        assert_eq!(four.lists.y, one.lists.y);
        // The box never leaves a short tab.
        let short = Frame {
            height: 120.0,
            ..TAB
        };
        assert!(place(short, lines(Lines::Over(8))).frame.y >= 42.0);
    }

    #[test]
    fn what_is_attached_is_over_the_box_which_does_not_move() {
        let files = [Attached::File("notes.md".to_owned())];
        let bare = place(TAB, Holds::default());
        let holds = Holds {
            attached: &files,
            ..Holds::default()
        };
        let with = place(TAB, holds);
        assert_eq!(with.frame, bare.frame);
        let row = with.attached.expect("a row of tiles");
        assert!(row.y + row.height < with.frame.y);
        assert_eq!((with.top(), bare.top()), (row.y, bare.frame.y));
        // The menu ends over both, clear of the words that open it.
        for placed in [bare, with] {
            assert!(placed.menu_top(120.0) + 120.0 < placed.top());
        }
    }

    #[test]
    fn what_was_said_waits_for_its_session_and_is_taken_once() {
        let mut waiting = Waiting::default();
        let first = |words: &str| First {
            words: words.to_owned(),
            files: vec![PathBuf::from("/notes.md")],
        };
        let open =
            |ids: &[&str]| -> Vec<String> { ids.iter().map(|id| (*id).to_owned()).collect() };
        waiting.keep("session-1", first("Tidy the notes"), &open(&["session-1"]));
        waiting.keep(
            "session-2",
            first("Fix the build"),
            &open(&["session-1", "session-2"]),
        );
        assert_eq!(waiting.take("session-3"), None);
        assert_eq!(waiting.take("session-1"), Some(first("Tidy the notes")));
        assert_eq!(waiting.take("session-1"), None);
        // A session that ended before its conversation showed keeps nothing waiting.
        waiting.keep(
            "session-4",
            first("Draft the letter"),
            &open(&["session-4"]),
        );
        assert_eq!(waiting.take("session-2"), None);
        assert_eq!(waiting.take("session-4"), Some(first("Draft the letter")));
        // One of another computer's is not among this one's, and waits all the same.
        waiting
            .0
            .insert("far-ab12-s1".to_owned(), first("Sort them"));
        waiting.keep("session-5", first("Next"), &open(&["session-5"]));
        assert_eq!(waiting.take("far-ab12-s1"), Some(first("Sort them")));
    }

    #[test]
    fn what_another_computer_did_not_take_goes_back_before_what_is_typed_by_now() {
        let first = |words: &str, file: &str| First {
            words: words.to_owned(),
            files: vec![PathBuf::from(file)],
        };
        ASKED
            .relock()
            .insert("t1".to_owned(), first("Fix the build", "/a.md"));
        refused("t1");
        refused("t1");
        // A session that is gone has no box: its words go to the same one.
        give_back(None, first("Then test it", "/b.md"));
        let back = given_back().expect("it is given back");
        assert_eq!(back.words, "Fix the build\n\nThen test it");
        assert_eq!(back.files, [PathBuf::from("/a.md"), "/b.md".into()]);
        assert_eq!(given_back(), None);
        assert!(ASKED.relock().get("t1").is_none());

        assert_eq!(back.before(""), back.words);
        assert_eq!(first("One", "/a").before("two"), "One\n\ntwo");
        assert_eq!(First::default().before("two"), "two");
    }
}
