//! Running sessions (`sessions`) for the shell: where each sits in the drive, and the rows of
//! the sidebar's sessions list (`sessions::list`).

use crate::columns::Columns;
use crate::ffi::with_columns;
use crate::remote::reach::{FarSession, Seen, Standing};
use crate::sessions::list::Row;
use crate::sessions::{self, Running};
use crate::terminal::activity::Activity;
use crate::terminal::launch::Elsewhere;
use crate::Relock;

/// What a session is listed as doing, from its activity, whether an agent runs in it and
/// whether its shell is busy; `None` leaves it out (`sessions::listed_activity`,
/// `sessions::device_activity`).
type Listed = fn(Activity, bool, bool) -> Option<Activity>;

/// A session as its terminal reports it, before the drive says where its file is.
struct State {
    /// The terminal file's id.
    id: String,
    /// What it is listed as doing.
    activity: Activity,
    /// The title its program set.
    title: String,
    /// The agent running in it (`Agent::label`), or empty.
    agent: &'static str,
    /// What it asks the person (`Terminal::question`), or empty.
    question: String,
    /// The program the person started in it (`Terminal::program`), and the name of the folder
    /// its shell works in (`Terminal::folder`): what a plain shell is called by.
    program: Option<String>,
    folder: Option<String>,
}

impl State {
    /// What it shows of itself as a plain shell (`sessions::name_of`).
    fn shell(&self) -> sessions::Shell<'_> {
        sessions::Shell {
            program: self.program.as_deref(),
            folder: self.folder.as_deref(),
        }
    }
}

/// Every session of this computer `listed` keeps.
fn session_states(listed: Listed) -> Vec<State> {
    let language = crate::ffi::interface_language();
    crate::app()
        .sessions
        .relock()
        .iter()
        // What another computer's is doing, that computer says (`there`).
        .filter(|(id, _)| Elsewhere::of(id).is_none())
        .filter_map(|(id, session)| {
            let activity = listed(
                session.activity(),
                session.agent().is_some(),
                session.busy(),
            )?;
            Some(State {
                id: id.clone(),
                activity,
                title: session.title(),
                agent: session.agent().map_or("", |agent| agent.label()),
                question: session.question(language).unwrap_or_default(),
                program: session.program(),
                folder: session.folder().as_deref().map(sessions::folder_name),
            })
        })
        .collect()
}

/// The name a new session gives its terminal file, before any number (`sessions::is_new_name`).
fn new_session_name() -> &'static str {
    crate::strings::text(
        crate::ffi::interface_language(),
        crate::strings::key::TERMINAL_SHELL_LABEL,
    )
}

/// A file's folder path as the sessions list writes it, joined with " / ", or the drive's name
/// for a file at the top of the drive.
pub(crate) fn folder_words(folders: &[crate::workspace::Crumb]) -> String {
    let below: Vec<&str> = folders
        .iter()
        .skip(1)
        .map(|crumb| crumb.title.as_str())
        .collect();
    match (below.is_empty(), folders.first()) {
        (true, Some(drive)) => drive.title.clone(),
        _ => below.join(sessions::FOLDER_JOINT),
    }
}

/// The session `state` as the list shows it. `None` when it is no longer among the open
/// sessions, as one that was just ended.
fn placed_session(columns: &mut Columns, state: State) -> Option<Running> {
    let open = columns.session(&state.id)?.clone();
    let workspace = columns.workspace();
    // A folder that has gone, or is outside the drive, reads as the drive's own.
    let inside = workspace
        .location_at(&open.folder)
        .unwrap_or(crate::workspace::Location::ROOT);
    let folders = workspace.path(&inside).ok()?;
    let name = sessions::name_of(&open.title, state.agent, new_session_name(), state.shell());
    Some(Running {
        id: state.id,
        name,
        folder: folder_words(&folders),
        doing: sessions::doing_of(&state.title),
        agent: state.agent.to_owned(),
        question: state.question,
        activity: state.activity,
    })
}

/// The sessions running on `computer`, as it lists them; none while it is not connected, when what
/// it said last may be old.
fn there(computer: &Seen) -> Vec<Running> {
    if computer.standing != Standing::Connected {
        return Vec::new();
    }
    let running = |session: &FarSession| Running {
        id: Elsewhere {
            computer: computer.key.clone(),
            session: session.id.clone(),
        }
        .id(),
        name: session.name.clone(),
        folder: session.folder.clone(),
        doing: session.doing.clone(),
        agent: session.agent.clone(),
        question: session.question.clone(),
        activity: session.doing_what(),
    };
    computer.sessions.iter().map(running).collect()
}

/// Every session running now, here and on the computers this one paired with, whose are in a
/// folder that names their computer first. Empty before a drive is open.
pub fn running_now() -> Vec<Running> {
    let mut running = running_listed(sessions::listed_activity);
    for computer in crate::remote::app::computers() {
        running.extend(there(&computer).into_iter().map(|session| Running {
            folder: format!(
                "{}{}{}",
                computer.name,
                sessions::FOLDER_JOINT,
                session.folder
            ),
            ..session
        }));
    }
    running
}

/// Every open terminal's session, as a paired device lists them: shells waiting at their prompt
/// too.
pub fn running_for_devices() -> Vec<Running> {
    running_listed(sessions::device_activity)
}

fn running_listed(listed: Listed) -> Vec<Running> {
    // Read and release the sessions before asking the drive where their files are.
    let states = session_states(listed);
    crate::places::with_own(|columns| {
        states
            .into_iter()
            .filter_map(|state| placed_session(columns, state))
            .collect()
    })
    .unwrap_or_default()
}

/// The rows of the sidebar's sessions list (`sessions::list`): the row that starts a session, the
/// sessions of the computer whose drive the window shows under a heading for what each is doing
/// (`sessions::grouped`), each with what its agent left running (`Row::left`; shells waiting at
/// their prompt too, since no folder lists a terminal file and its row is the way back to one),
/// and those of every other computer that need the person, under its name.
pub fn listed_rows() -> Vec<Row> {
    let language = crate::ffi::interface_language();
    let place = crate::places::shown();
    let computers = crate::remote::app::computers();
    let is_shown = |computer: &&Seen| Some(&computer.key) == place.as_ref();
    let mut own = running_for_devices();
    // One that has ended has no row.
    crate::places::with_own(|columns| own.retain(|one| columns.session(&one.id).is_some()));
    let running = match &place {
        Some(_) => computers.iter().find(is_shown).map_or_else(Vec::new, there),
        None => std::mem::take(&mut own),
    };
    let shown = with_columns(|columns| {
        let active = columns.active_tab()?;
        Some(columns.tab_terminal_ids(active))
    })
    .flatten()
    .unwrap_or_default();
    let sessions = sessions::list::headed(
        sessions::grouped(&running)
            .into_iter()
            .map(|(doing, sessions)| {
                let rows = sessions.into_iter().map(|one| row_of(one, &shown));
                (
                    Row::heading(doing.label(language), doing.number()),
                    rows.collect(),
                )
            })
            .collect(),
    );
    let this = place.is_some().then(crate::remote::run::computer_name);
    let mut elsewhere: Vec<(String, Vec<Running>)> =
        this.map(|name| (name, own)).into_iter().collect();
    let others = computers.iter().filter(|computer| !is_shown(computer));
    elsewhere.extend(others.map(|computer| (computer.name.clone(), there(computer))));
    let others = elsewhere.into_iter().filter_map(|(name, running)| {
        let needs = running
            .iter()
            .filter(|one| one.activity == Activity::NeedsYou);
        let rows: Vec<Row> = needs.map(|one| row_of(one, &[])).collect();
        (!rows.is_empty()).then(|| (Row::heading(&name, 0), rows))
    });
    let others = sessions::list::headed(others.collect());
    let start = Row::start(crate::strings::text(
        language,
        crate::strings::key::MENU_NEW_TERMINAL,
    ));
    sessions::list::rows(start, sessions, others)
}

/// The row of the open `session`, one of which the active tab shows.
fn row_of(session: &Running, shown: &[String]) -> Row {
    let state = crate::ffi::running_session(&session.id);
    let jobs = state.as_ref().map_or(&[][..], |state| &state.jobs);
    let language = crate::ffi::interface_language();
    Row {
        left: sessions::jobs_words(jobs, language).unwrap_or_default(),
        logo: state.as_ref().map_or("", |state| state.logo()),
        // What it is listed as doing, so its mark agrees with the heading over it: a shell
        // running a program is working, though the program says nothing of itself.
        activity: session.activity.number(),
        shown: shown.contains(&session.id),
        ..Row::session(
            &session.id,
            sessions::heading_of(session),
            crate::menus::end_session_entry_of(&session.id),
        )
    }
}

/// The share of the sidebar its sessions list takes, once the person dragged the line above
/// it (`window::sessions_list_height`).
pub fn sessions_share() -> Option<f64> {
    with_columns(|columns| columns.sessions_share()).flatten()
}

/// Sets that share as the line above the list is dragged, or forgets it (`None`), and keeps it
/// when the drag ends (`keep`).
pub fn set_sessions_share(share: Option<f64>, keep: bool) {
    with_columns(|columns| columns.set_sessions_share(share, keep));
}

/// Shows the session `id`, as a press on its row in the sessions list does
/// (`Columns::show_session`). A session that has ended is not shown.
pub fn show_listed_session(id: &str) {
    crate::places::go_to(id);
}

/// Shows, for each agent that has just opened a conversation another open session is already
/// in (`/resume` in a new session, or two sessions resuming one at launch), that session, and
/// ends the one that opened it again: a conversation is open in one session. The one ended has
/// only just opened it, so nothing said there is lost. Returns whether any was.
pub fn merge_reopened() -> bool {
    let sessions = || crate::app().sessions.relock();
    let opened: Vec<(String, String)> = sessions()
        .iter()
        .filter_map(|(id, session)| Some((id.clone(), session.take_opened()?)))
        .collect();
    let mut merged = false;
    for (id, conversation) in opened {
        let holds = |(other, session): (&String, &crate::terminal::Terminal)| {
            (*other != id && session.holds_conversation(&conversation)).then(|| other.clone())
        };
        let other = sessions().iter().find_map(holds);
        if let Some(other) = other {
            show_listed_session(&other);
            crate::ffi::end_session(&id);
            merged = true;
        }
    }
    merged
}

// MARK: Installed agents

/// What the shell's answer comes after, apart from anything its profile prints.
const ENVIRONMENT_MARK: &str = "__northroom_environment__";

/// What the person's `shell` gives every program it starts, as it says after reading their
/// profile: where it looks for programs, and what they set there for their agents (a key, a proxy,
/// a folder of their settings). The app itself is started with the system's bare environment,
/// which has none of it. `None` when the shell does not answer.
fn shell_environment(shell: &str) -> Option<Vec<(String, String)>> {
    // An `env` that ends no line with a zero byte ends each with a line's end, and what one
    // variable has after its first line is lost.
    let asked = format!("printf '{ENVIRONMENT_MARK}'; /usr/bin/env -0 2>/dev/null || /usr/bin/env");
    let answer = std::process::Command::new(shell)
        .args(["-l", "-i", "-c", &asked])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    let answer = String::from_utf8_lossy(&answer.stdout);
    let (_, said) = answer.rsplit_once(ENVIRONMENT_MARK)?;
    let ends = if said.contains('\0') { '\0' } else { '\n' };
    let named = said.split(ends).filter_map(|set| set.split_once('='));
    Some(
        named
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect(),
    )
}

/// What programs the person starts are given: by their shell on a POSIX system, else the app's own,
/// which Windows gives every program whole.
fn environment() -> Vec<(String, String)> {
    use crate::terminal::launch::{choose_shell, ShellKind, HOST_SHELL};
    let shell = choose_shell(std::env::var("SHELL").ok().as_deref());
    let said = match HOST_SHELL {
        ShellKind::Posix => shell_environment(&shell),
        ShellKind::PowerShell => None,
    };
    let own = || {
        let own = std::env::vars_os();
        own.filter_map(|(name, value)| Some((name.into_string().ok()?, value.into_string().ok()?)))
            .collect()
    };
    said.unwrap_or_else(own)
}

/// Finds which known agents are installed (`start::Found`), off this thread, for the new-session
/// menu and for a person who picks theirs (`first_run`).
pub(crate) fn find_installed_agents() {
    std::thread::spawn(|| {
        let found = sessions::start::Found::of(environment());
        *crate::app().found_agents.relock() = Some(found);
        // The empty tab's box offers them (`sessions::begin`), and shows once they are known.
        crate::notify_changed();
    });
}

/// The longest task a tab shows before it is cut with "…".
const TAB_TASK_CHARACTERS: usize = 32;

/// What the session of terminal file `id` is called (`sessions::heading_of`), shortened for a
/// tab, or `None` when nothing runs there. `title` is the terminal file's own name.
pub fn tab_name(id: &str, title: &str) -> Option<String> {
    if let Some(far) = Elsewhere::of(id) {
        let session = crate::remote::app::session(&far)?;
        let task = sessions::task_said(&session.doing, &session.name, &session.agent);
        let name = task.unwrap_or(&session.name);
        return Some(sessions::shortened(name, TAB_TASK_CHARACTERS));
    }
    let (doing, agent, program, folder) = {
        let running = crate::app().sessions.relock();
        let session = running.get(id)?;
        (
            session.title(),
            session.agent().map_or("", |agent| agent.label()),
            session.program(),
            session.folder().as_deref().map(sessions::folder_name),
        )
    };
    let shell = sessions::Shell {
        program: program.as_deref(),
        folder: folder.as_deref(),
    };
    let session = Running {
        id: id.to_owned(),
        name: sessions::name_of(title, agent, new_session_name(), shell),
        folder: String::new(),
        doing: sessions::doing_of(&doing),
        agent: agent.to_owned(),
        question: String::new(),
        activity: Activity::Working,
    };
    Some(sessions::shortened(
        &sessions::heading_of(&session),
        TAB_TASK_CHARACTERS,
    ))
}

/// What every session is doing, here and on the computers this one paired with, by its id.
fn activities() -> Vec<(String, Activity)> {
    let own = session_states(sessions::listed_activity).into_iter();
    let own = own.map(|state| (state.id, state.activity));
    let computers = crate::remote::app::computers();
    let there = computers.iter().flat_map(there);
    own.chain(there.map(|session| (session.id, session.activity)))
        .collect()
}

/// How many sessions wait for the person (`sessions::waiting`), for the Dock's icon.
pub fn sessions_waiting() -> usize {
    activities()
        .iter()
        .filter(|(_, activity)| matches!(activity, Activity::NeedsYou | Activity::Finished))
        .count()
}

/// A notice for the system's notification centre: a session came to wait for the person
/// while they were not looking at it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionNotice {
    /// The sessions menu's entry for it (`menus::session_entry`): what choosing the notice
    /// runs, and what a later notice of the same session replaces.
    pub entry: String,
    /// The session's task, or the terminal's name when it reports none (`sessions::heading_of`).
    pub title: String,
    /// What happened (`notice_body`).
    pub body: String,
}

/// What the system's notification centre is to be told since the last look (`sessions::News`):
/// a notice for each session that came to wait for the person unseen, and the notices to take
/// back, by their entries, of sessions the person has seen since.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionNews {
    pub notices: Vec<SessionNotice>,
    pub withdrawn: Vec<String>,
    /// The skin's sound to play once for the notices: its needs-you sound when one of them needs
    /// the person, else its finished one, while the person lets sounds play (ADR-0027).
    pub sound: Option<std::path::PathBuf>,
}

/// What changed for the person since the last call (`sessions::Watch`). `at_window` says
/// whether the person is at the app's window, in which case the session on screen is not news,
/// and its notice is seen.
pub fn session_news(at_window: bool) -> SessionNews {
    let app = crate::app();
    let states = activities();
    let on_screen = app
        .shown_terminals
        .relock()
        .front_file()
        .map(str::to_owned)
        .filter(|_| at_window);
    let news = app
        .session_watch
        .relock()
        .take_news(&states, on_screen.as_deref());
    let withdrawn = news
        .seen
        .iter()
        .map(|id| crate::menus::session_entry_of(id))
        .collect();
    if news.told.is_empty() {
        return SessionNews {
            notices: Vec::new(),
            withdrawn,
            sound: None,
        };
    }
    let calls = states
        .iter()
        .any(|(id, activity)| *activity == Activity::NeedsYou && news.told.contains(id));
    let moment = if calls {
        crate::skin::Moment::NeedsYou
    } else {
        crate::skin::Moment::Finished
    };
    let sound = crate::ffi::with_appearance(|settings| settings.sound(moment));
    let language = crate::ffi::interface_language();
    let notices = running_now()
        .into_iter()
        .filter(|session| news.told.contains(&session.id))
        .map(|session| SessionNotice {
            entry: crate::menus::session_entry_of(&session.id),
            body: notice_body(&session, said_in(&session.id).as_deref(), language),
            title: sessions::heading_of(&session),
        })
        .collect();
    SessionNews {
        notices,
        withdrawn,
        sound,
    }
}

/// What the agent of session `id` said as its last turn ended, as it wrote it.
fn said_in(id: &str) -> Option<String> {
    crate::app().sessions.relock().get(id)?.said()
}

/// The most letters of what an agent said that a notice shows: about the four lines Notification
/// Center shows of a notice opened.
const NOTICE_SAID_CHARS: usize = 160;

/// What a notice of `session` says under its title: its question when it said one; for one that
/// finished, its folder and the end of what its agent `said` last, where what it came to and
/// what it asks next are; else what it waits for and its folder.
fn notice_body(session: &Running, said: Option<&str>, language: &str) -> String {
    if !session.question.is_empty() {
        return session.question.clone();
    }
    let ending = said
        .map(plain_words)
        .and_then(|said| ending_of(&said, NOTICE_SAID_CHARS));
    match ending {
        Some(said) if session.activity == Activity::Finished => {
            format!("{}: {said}", session.folder)
        }
        _ => format!("{} · {}", session.activity.label(language), session.folder),
    }
}

/// The words of `markdown` as one line, without the marks that set them: a heading, a list's
/// items and a block of code run on, as a notice shows text.
fn plain_words(markdown: &str) -> String {
    use pulldown_cmark::{Event, Parser, TagEnd};
    let mut words = String::new();
    for event in Parser::new(markdown) {
        match event {
            Event::Text(text) | Event::Code(text) => words.push_str(&text),
            // The end of a run of words inside a line is no space; the end of a block is.
            Event::End(
                TagEnd::Emphasis
                | TagEnd::Strong
                | TagEnd::Strikethrough
                | TagEnd::Superscript
                | TagEnd::Subscript
                | TagEnd::Link
                | TagEnd::Image,
            ) => {}
            Event::SoftBreak | Event::HardBreak | Event::End(_) => words.push(' '),
            _ => {}
        }
    }
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The last `most` letters of `words` at most, from the start of a word, after "…" when that is
/// not all of them. `None` for no words.
fn ending_of(words: &str, most: usize) -> Option<String> {
    let count = words.chars().count();
    if count <= most {
        return (!words.is_empty()).then(|| words.to_owned());
    }
    let cut = words
        .char_indices()
        .nth(count - most)
        .map_or(0, |(at, _)| at);
    let rest = &words[cut..];
    // Begun in the middle of a word, the ending begins at the next one.
    let begins = match words[..cut].ends_with(' ') {
        true => rest,
        false => rest.find(' ').map_or(rest, |space| &rest[space + 1..]),
    };
    Some(format!("…{begins}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{Crumb, Location};

    #[test]
    fn a_notice_says_what_the_session_asks_when_it_is_known() {
        let mut session = Running {
            id: "a".to_owned(),
            name: "Outreach".to_owned(),
            folder: "Sales".to_owned(),
            doing: String::new(),
            agent: String::new(),
            question: String::new(),
            activity: Activity::NeedsYou,
        };
        assert_eq!(notice_body(&session, None, "en"), "Needs you · Sales");
        session.question = "Allow Bash: rm -rf build/?".to_owned();
        assert_eq!(
            notice_body(&session, Some("Done."), "en"),
            "Allow Bash: rm -rf build/?"
        );
        session.question.clear();
        session.activity = Activity::Finished;
        assert_eq!(notice_body(&session, None, "en"), "Finished · Sales");
    }

    #[test]
    fn a_notice_of_a_finished_session_says_what_its_agent_came_to() {
        let session = Running {
            id: "a".to_owned(),
            name: "Outreach".to_owned(),
            folder: "Sales".to_owned(),
            doing: String::new(),
            agent: "Claude Code".to_owned(),
            question: String::new(),
            activity: Activity::Finished,
        };
        // Its folder, then what it said, as words without the marks that set them.
        assert_eq!(
            notice_body(
                &session,
                Some("## Done\nTests **pass**; pushed `3` commits.\n- See [the log](x.md)"),
                "en"
            ),
            "Sales: Done Tests pass; pushed 3 commits. See the log"
        );
        // Of a long answer, its end, where it says what it came to and asks what next.
        let long = format!(
            "{} All 42 tests pass. Push it?",
            "I read the files. ".repeat(20)
        );
        let body = notice_body(&session, Some(&long), "en");
        assert!(body.starts_with("Sales: …"), "{body}");
        assert!(body.ends_with("All 42 tests pass. Push it?"), "{body}");
        assert!(body.chars().count() <= "Sales: …".chars().count() + NOTICE_SAID_CHARS);
        // Nothing said, or only marks, says what it waits for.
        assert_eq!(notice_body(&session, Some("---"), "en"), "Finished · Sales");
    }

    #[test]
    fn the_ending_of_words_begins_at_a_word() {
        assert_eq!(
            ending_of("one two three", 20).as_deref(),
            Some("one two three")
        );
        assert_eq!(ending_of("one two three", 7).as_deref(), Some("…three"));
        assert_eq!(ending_of("one two three", 9).as_deref(), Some("…two three"));
        assert_eq!(
            ending_of("one two three", 10).as_deref(),
            Some("…two three")
        );
        assert_eq!(ending_of("", 10), None);
        assert_eq!(ending_of("ééé ééé", 3).as_deref(), Some("…ééé"));
    }

    #[test]
    fn a_sessions_folder_is_written_from_under_the_drive_down() {
        let crumb = |title: &str| Crumb {
            location: Location::ROOT,
            title: title.to_owned(),
        };
        assert_eq!(folder_words(&[crumb("My Drive")]), "My Drive");
        assert_eq!(
            folder_words(&[crumb("My Drive"), crumb("Sales"), crumb("Q4 leads")]),
            "Sales / Q4 leads"
        );
    }
}
