//! The start box: the message box at the foot of an empty tab, where a session
//! begins with what is said in it. A person who has just opened a folder is shown where to
//! type, not a row to find at the foot of the sidebar.
//!
//! It is the conversation's own box where a conversation has it, at the tab's foot
//! (`conversation::layout::message_box_over_footer`), so it is where it was once the session
//! shows, and a skin's picture is whole over it. It has that box's buttons in their places: a
//! plus that attaches files, the microphone and the button that says what is in it. On the line
//! under it, where a conversation says what its agent is set to, is the name of the agent a
//! session would start with, and a press on it lists the others over the box. While it
//! is empty the tab's hint, "Search ⌘K", is at the end of its line (`Placed::hint`). Return,
//! or the button at its right, starts a session in the folder worked in, as the sessions list's first row does
//! (`Columns::start_terminal`), and what was typed is the first thing said in it, once its
//! conversation shows (`take_first`).
//!
//! It offers only what starts a conversation (`offered`): a known agent the app's bridge runs
//! (ADR-0021), by its plain command or by one from the settings file the person has let run.
//! With none of those the tab has no box, and the sessions list's first row starts a terminal
//! as before.

use super::conversation::layout::{self, Attached};
use super::start::{self, Choice, Source};
use crate::board::Frame;
use crate::menus::{Entry, Menu};
use crate::strings::{self, key};
use crate::Relock;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;

/// The room the box keeps at the end of its line for the tab's hint while it is empty, and
/// the least its words are across for it to keep any: in a narrower box the hint would be over
/// what the box says it takes.
const HINT_ROOM: f64 = 96.0;
const HINT_LEAST: f64 = 420.0;
/// The room between the box's menu and the top of the box, or of what is attached over it.
const MENU_OVER: f64 = 8.0;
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

/// The box's menu: the rows of `offered`, each by its command as typed, the one it `starts`
/// ticked.
pub fn menu(offered: &[Choice], starts: Option<usize>) -> Menu {
    let row = |(at, choice): (usize, &Choice)| {
        Entry::item(format!("{ENTRY}{}", choice.command), choice.name.clone())
            .ticked(starts == Some(at))
    };
    Menu::new("", offered.iter().enumerate().map(row).collect()).wide(200.0)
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
    /// The room at the end of its first line for the tab's hint while nothing is typed; none
    /// in a box too narrow for it.
    pub hint: Option<Frame>,
    /// The square at its left end of the button that attaches files, at the last line, and the
    /// plus on it.
    pub attach: Frame,
    pub plus: Frame,
    /// The microphone's square, where the app dictates.
    pub microphone: Option<Frame>,
    /// The square at its right end of the button that starts the session, and the arrow on
    /// it.
    pub says: Frame,
    pub arrow: Frame,
    /// The rows of tiles over it that show what is attached, when something is.
    pub attached: Option<Frame>,
    /// The line under it, which names the agent it starts.
    pub line: Frame,
}

impl Placed {
    /// The top of the box, or of what is attached over it.
    pub fn top(&self) -> f64 {
        self.attached.map_or(self.frame.y, |row| row.y)
    }

    /// The top of a menu `height` tall that opens over the box.
    pub fn menu_top(&self, height: f64) -> f64 {
        (self.top() - MENU_OVER - height).max(0.0)
    }
}

/// The box in a tab at `area` at rest: one line tall, with nothing attached.
pub fn rests(area: Frame) -> Frame {
    place(area, 1, &[], false).frame
}

/// The line under the box in a tab at `area`, which stays where it is as the box grows.
pub fn line_under(area: Frame) -> Frame {
    place(area, 1, &[], false).line
}

/// The box in a tab at `area` when what is typed in it is set in `lines` lines: where a
/// conversation in that tab has its box over the line that says what its agent is set to, as
/// wide as a conversation's column, at the tab's foot. Lines are added over its foot, as a
/// conversation's are; what is `attached` is over it, and it has a microphone when it
/// `dictates`.
pub fn place(area: Frame, lines: usize, attached: &[Attached], dictates: bool) -> Placed {
    let laid = layout::message_box_over_footer(area.width, area.height, lines, attached, dictates);
    let foot = laid.frame.y + laid.frame.height;
    let moved = |frame: Frame| Frame {
        x: frame.x + area.x,
        y: frame.y + area.y,
        ..frame
    };
    let words = moved(laid.words);
    let hint = (words.width >= HINT_LEAST).then_some(Frame {
        x: words.x + words.width - HINT_ROOM,
        width: HINT_ROOM,
        height: laid.face.1,
        ..words
    });
    Placed {
        frame: moved(laid.frame),
        words,
        face: laid.face,
        hint,
        attach: moved(laid.lists),
        plus: moved(layout::lists_mark(laid.lists)),
        microphone: laid.microphone.map(moved),
        says: moved(laid.says),
        arrow: moved(layout::says_arrow(laid.says)),
        attached: laid.attached.map(moved),
        line: moved(laid.footer.unwrap_or(Frame {
            y: foot,
            height: 0.0,
            ..laid.frame
        })),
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

impl Waiting {
    /// Keeps `first` for session `id`, and lets go of those kept for a session that is not
    /// among `open` any more: it ended before its conversation showed.
    fn keep(&mut self, id: &str, first: First, open: &[String]) {
        self.0.retain(|kept, _| open.contains(kept));
        self.0.insert(id.to_owned(), first);
    }

    fn take(&mut self, id: &str) -> Option<First> {
        self.0.remove(id)
    }
}

static WAITING: Mutex<Waiting> = Mutex::new(Waiting(BTreeMap::new()));

// MARK: For the shell

/// The box as a tab shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Begins {
    /// The command of the row it starts.
    pub command: String,
    /// What the line under the box calls it: the agent's name, or the command as typed when it
    /// is one from the settings file.
    pub name: String,
    /// What the box says while it is empty.
    pub asks: String,
    /// What the pointer resting on that name is told.
    pub hint: String,
    /// Whether it offers more than the one row, so the name takes a press.
    pub chooses: bool,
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
    offered(
        crate::menus::ffi::start_choices(),
        |choice| approved.lets_run(choice),
        |command| super::bridge::through(command, &folder) != command,
    )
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
    Some(Begins {
        command: choice.command.clone(),
        name: match choice.source {
            Source::Settings => choice.name.clone(),
            Source::Known | Source::Terminal => agent.label().to_owned(),
        },
        asks: says(key::SESSIONS_BEGIN),
        hint: says(if chooses {
            key::SESSIONS_BEGIN_CHOOSES
        } else {
            key::SESSIONS_BEGIN_STARTS
        }),
        chooses,
    })
}

/// What the pointer resting on the button at the box's right is told: what a conversation's
/// box says of the button that says what is in it.
pub fn says_hint() -> &'static str {
    strings::text(language(), key::SESSIONS_MESSAGE_SAYS)
}

/// What the pointer resting on the plus is told.
pub fn attach_hint() -> &'static str {
    strings::text(language(), key::SESSIONS_BEGIN_ATTACH)
}

/// The box's menu as it stands (`menu`), the row it starts ticked.
pub fn begins_menu(picked: Option<&str>) -> Menu {
    let offered = offered_now();
    let last = crate::ffi::agent_started_last();
    menu(&offered, starts(&offered, picked, last.as_deref()))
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::Check;
    use crate::terminal::agent::Agent;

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
    fn its_menu_lists_what_it_offers_with_the_one_it_starts_ticked() {
        let offers = offered(listed(), |_| true, |command| command != "cursor-agent");
        let menu = menu(&offers, Some(1));
        let rows: Vec<(&str, &str)> = menu
            .entries
            .iter()
            .map(|entry| (entry.id.as_str(), entry.title.as_str()))
            .collect();
        assert_eq!(
            rows[..2],
            [("begin:claude", "claude"), ("begin:codex", "codex")]
        );
        assert_eq!(rows.len(), 4);
        let ticked = menu.entries.iter().map(|entry| entry.check == Check::On);
        assert_eq!(ticked.collect::<Vec<bool>>(), [false, true, false, false]);
        assert_eq!(
            picked("begin:claude --model opus"),
            Some("claude --model opus")
        );
        assert_eq!(picked("start-terminal"), None);
    }

    #[test]
    fn the_box_is_where_a_conversation_has_its_own_at_the_tabs_foot() {
        let area = Frame {
            x: 240.0,
            y: 42.0,
            width: 1040.0,
            height: 758.0,
        };
        let placed = place(area, 1, &[], true);
        assert_eq!(placed.frame, rests(area));
        // As wide as a conversation's column, in the middle of the tab's width.
        assert_eq!((placed.frame.x, placed.frame.width), (400.0, 720.0));
        // Where a conversation in this tab has its box, so it does not move as a session shows.
        let theirs = layout::message_box_over_footer(1040.0, 758.0, 1, &[], false);
        assert_eq!(placed.frame.y, 42.0 + theirs.frame.y);
        assert_eq!(placed.frame.height, 44.0);
        // Under it is the room of the line a conversation has there, and no more.
        let under = 42.0 + 758.0 - (placed.frame.y + placed.frame.height);
        assert_eq!(under, 32.0);
        // Its buttons are where a conversation's are: the plus, the microphone, and the one that
        // says what is typed, the words between.
        let theirs = layout::message_box_over_footer(1040.0, 758.0, 1, &[], true);
        let microphone = placed.microphone.expect("a microphone");
        assert_eq!(placed.attach.x, 240.0 + theirs.lists.x);
        assert_eq!(placed.says.x, 240.0 + theirs.says.x);
        assert_eq!(microphone.x, 240.0 + theirs.microphone.expect("theirs").x);
        assert!(placed.attach.x > placed.frame.x && placed.attach.x < placed.words.x);
        assert!(placed.words.x + placed.words.width < microphone.x);
        // The agent's name is on the line a conversation has under its box.
        assert_eq!(placed.line.y, 42.0 + theirs.footer.expect("a line").y);
        assert!(placed.says.x + placed.says.width < placed.frame.x + placed.frame.width);
        let within = |inner: Frame, outer: Frame| {
            inner.x >= outer.x
                && inner.y >= outer.y
                && inner.x + inner.width <= outer.x + outer.width
                && inner.y + inner.height <= outer.y + outer.height
        };
        assert!(within(placed.arrow, placed.says) && within(placed.says, placed.frame));
        assert!(within(placed.plus, placed.attach) && within(placed.attach, placed.frame));
        assert!(within(microphone, placed.frame) && within(placed.words, placed.frame));
        assert_eq!(placed.face, (15.0, 24.0));
    }

    #[test]
    fn the_hint_has_the_end_of_the_boxs_line_unless_the_box_is_narrow() {
        let tab = |width: f64| Frame {
            x: 0.0,
            y: 0.0,
            width,
            height: 758.0,
        };
        let placed = place(tab(1040.0), 1, &[], true);
        let hint = placed.hint.expect("a wide box keeps room for the hint");
        // On the words' line, ending where the words end, before the button.
        assert_eq!((hint.y, hint.height), (placed.words.y, 24.0));
        assert_eq!(hint.x + hint.width, placed.words.x + placed.words.width);
        assert!(hint.x + hint.width < placed.says.x);
        assert_eq!(hint.width, HINT_ROOM);
        // A narrow tab's box says only what it takes.
        assert_eq!(place(tab(420.0), 1, &[], true).hint, None);
    }

    #[test]
    fn lines_are_added_over_its_foot_as_a_conversations_are() {
        let area = Frame {
            x: 0.0,
            y: 0.0,
            width: 1040.0,
            height: 758.0,
        };
        let (one, four) = (place(area, 1, &[], false), place(area, 4, &[], false));
        let foot = |placed: &Placed| placed.frame.y + placed.frame.height;
        assert_eq!(foot(&four), foot(&one));
        assert_eq!(four.frame.height, one.frame.height + 3.0 * 24.0);
        // Its buttons stay at the last line, at its foot.
        assert_eq!((four.says.y, four.attach.y), (one.says.y, one.says.y));
        // The box never leaves a short tab.
        let short = Frame {
            height: 120.0,
            ..area
        };
        assert!(place(short, 8, &[], false).frame.y >= 0.0);
    }

    #[test]
    fn what_is_attached_and_the_menu_are_over_the_box_which_does_not_move() {
        let area = Frame {
            x: 240.0,
            y: 42.0,
            width: 1040.0,
            height: 758.0,
        };
        let files = [Attached::File("notes.md".to_owned())];
        let (bare, with) = (place(area, 1, &[], true), place(area, 1, &files, true));
        assert_eq!(with.frame, bare.frame);
        let row = with.attached.expect("a row of tiles");
        assert!(row.y + row.height < with.frame.y);
        assert_eq!((with.top(), bare.top()), (row.y, bare.frame.y));
        // The menu ends over the box, clear of the line under it where it was pressed: hung
        // under the box it was moved up over the pointer, and the press's release picked a row.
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
    }
}
