//! Running sessions (`sessions`) for the shell: where each sits in the drive, for the title
//! bar's sessions menu, and what the sessions button shows.

use crate::columns::Columns;
use crate::ffi::with_columns;
use crate::sessions::{self, Running, Signal};
use crate::terminal::activity::{look, Activity, Sign};
use crate::theme::Token;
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
}

/// Every session `listed` keeps.
fn session_states(listed: Listed) -> Vec<State> {
    let language = crate::ffi::interface_language();
    crate::app()
        .sessions
        .relock()
        .iter()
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
    Some(Running {
        id: state.id,
        name: sessions::name_of(&open.title, state.agent, new_session_name()),
        folder: folder_words(&folders),
        doing: sessions::doing_of(&state.title),
        agent: state.agent.to_owned(),
        question: state.question,
        activity: state.activity,
    })
}

/// Every session running now. Empty before a drive is open.
pub fn running_now() -> Vec<Running> {
    running_listed(sessions::listed_activity)
}

/// Every open terminal's session, as a paired device lists them: shells waiting at their prompt
/// too.
pub fn running_for_devices() -> Vec<Running> {
    running_listed(sessions::device_activity)
}

fn running_listed(listed: Listed) -> Vec<Running> {
    // Read and release the sessions before asking the drive where their files are.
    let states = session_states(listed);
    with_columns(|columns| {
        states
            .into_iter()
            .filter_map(|state| placed_session(columns, state))
            .collect()
    })
    .unwrap_or_default()
}

/// A row of the sessions list beside the columns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedSession {
    /// The terminal file's id.
    pub id: String,
    /// What it is called (`sessions::heading_of`), the same as on its tab.
    pub words: String,
    /// The name of its agent's mark among the app's pictures; empty for none.
    pub logo: &'static str,
    /// What it is doing, as a row's `terminal::activity` number.
    pub activity: u32,
    /// The active tab shows it.
    pub shown: bool,
    /// The column of the active tab whose list holds its row (`Columns::session_column`).
    pub column: usize,
}

/// Every open terminal's session, as the columns' sessions lists show them (`sessions::listed`),
/// each in the column of its folder: shells waiting at their prompt too, since no folder lists
/// a terminal file and its row is the way back to one.
pub fn listed_sessions() -> Vec<ListedSession> {
    let running = running_for_devices();
    let listed = sessions::listed(&running);
    let (shown, places) = with_columns(|columns| {
        let places: Vec<usize> = listed
            .iter()
            .map(|session| columns.session_column(&session.id))
            .collect();
        (columns.tab_terminal_ids(columns.active_tab()), places)
    })
    .unwrap_or_default();
    listed
        .into_iter()
        .zip(places)
        .map(|(session, column)| {
            let state = crate::ffi::running_session(&session.id);
            ListedSession {
                column,
                id: session.id.clone(),
                words: sessions::heading_of(session),
                logo: state.as_ref().map_or("", |state| state.logo()),
                activity: state.map_or(0, |state| state.activity),
                shown: shown.contains(&session.id),
            }
        })
        .collect()
}

/// Shows the session of terminal file `id`, as a press on its row in the list does
/// (`Columns::show_session`). A session whose file has gone is not shown, and says why in the
/// log.
/// The share of a column its sessions list may take (`window::sessions_list_height`).
pub fn sessions_share() -> f64 {
    with_columns(|columns| columns.sessions_share()).unwrap_or(crate::window::SESSIONS_SHARE)
}

/// Sets that share as the line above a list is dragged, and keeps it when the drag ends
/// (`keep`).
pub fn set_sessions_share(share: f64, keep: bool) {
    with_columns(|columns| columns.set_sessions_share(share, keep));
}

pub fn show_listed_session(id: &str) {
    if let Some(Err(error)) = with_columns(|columns| columns.show_session(id)) {
        eprintln!("the session was not shown: {error}");
    }
    crate::ffi::watch_open_columns();
}

// MARK: Installed agents

/// What the shell's answer starts with on its own line, apart from anything its profile prints.
const PATH_MARK: &str = "__northroom_search_path__";

/// The folders the person's `shell` looks for programs in, as it says after reading their
/// profile. The app itself is started with the system's bare search path, which has none of
/// the folders agents are installed in. `None` when the shell does not answer.
fn shell_search_path(shell: &str) -> Option<String> {
    let asked = format!("printf '\\n{PATH_MARK}%s\\n' \"$PATH\"");
    let answer = std::process::Command::new(shell)
        .args(["-l", "-i", "-c", &asked])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .output()
        .ok()?;
    String::from_utf8_lossy(&answer.stdout)
        .lines()
        .find_map(|line| line.strip_prefix(PATH_MARK).map(str::to_owned))
}

/// The folders programs are looked for in: the person's shell's on a POSIX system, else the
/// app's own, which Windows gives every program whole.
fn search_folders() -> Vec<std::path::PathBuf> {
    use crate::terminal::launch::{choose_shell, ShellKind, HOST_SHELL};
    let shell = choose_shell(std::env::var("SHELL").ok().as_deref());
    let said = match HOST_SHELL {
        ShellKind::Posix => shell_search_path(&shell),
        ShellKind::PowerShell => None,
    };
    let path = said
        .map(std::ffi::OsString::from)
        .or_else(|| std::env::var_os("PATH"))
        .unwrap_or_default();
    std::env::split_paths(&path).collect()
}

/// Finds which known agents are installed (`start::installed_in`), off this thread, for the
/// new-session button's menu.
pub(crate) fn find_installed_agents() {
    std::thread::spawn(|| {
        let found = sessions::start::installed_in(&search_folders());
        *crate::app().installed_agents.relock() = found;
    });
}

/// The sessions menu entry that ends the session of terminal file `id`, as the X on its row in
/// a column's sessions list does when run (`nr_menu_run` with `NrMenu::Sessions`): it asks first
/// while the session is working or waiting.
pub fn end_listed_session_entry(id: &str) -> String {
    crate::menus::end_session_entry_of(id)
}

/// The longest task a tab shows before it is cut with "…".
const TAB_TASK_CHARACTERS: usize = 32;

/// What the session of terminal file `id` is called (`sessions::heading_of`), shortened for a
/// tab, or `None` when nothing runs there. `title` is the terminal file's own name.
pub fn tab_name(id: &str, title: &str) -> Option<String> {
    let (doing, agent) = {
        let running = crate::app().sessions.relock();
        let session = running.get(id)?;
        (
            session.title(),
            session.agent().map_or("", |agent| agent.label()),
        )
    };
    let session = Running {
        id: id.to_owned(),
        name: sessions::name_of(title, agent, new_session_name()),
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

/// The title bar's sessions button as it stands (`sessions::Signal`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SessionsButton {
    /// The button's text, such as "2 need you", drawn as a pill in the colour of a session that
    /// needs the person. Empty when none does, leaving only the glyph.
    pub words: String,
    /// The dot at the glyph's corner, as on a card (`terminal::activity::Look`): a session finished
    /// unseen, or one is working. `None` for no dot.
    pub dot: Option<Token>,
    /// The shape the dot takes.
    pub sign: Sign,
    /// No session is running, so the glyph is drawn muted.
    pub quiet: bool,
}

/// Every session, counted by activity only, so the drive is not asked where the files are.
fn counted_sessions() -> Vec<Running> {
    session_states(sessions::listed_activity)
        .into_iter()
        .map(|state| Running {
            id: state.id,
            name: String::new(),
            folder: String::new(),
            doing: String::new(),
            agent: String::new(),
            question: String::new(),
            activity: state.activity,
        })
        .collect()
}

/// The button for what `signal` says, in `language`.
fn button_of(signal: Signal, language: &str) -> SessionsButton {
    let dotted = |activity: Activity| {
        let shown = look(Some(activity));
        (String::new(), shown.dot, shown.sign)
    };
    let (words, dot, sign) = match signal {
        Signal::NeedsYou(sessions) => {
            (sessions::needing_words(sessions, language), None, Sign::Dot)
        }
        Signal::Finished => dotted(Activity::Finished),
        Signal::Working => dotted(Activity::Working),
        Signal::Idle | Signal::Nothing => (String::new(), None, Sign::Dot),
    };
    SessionsButton {
        words,
        dot,
        sign,
        quiet: signal == Signal::Nothing,
    }
}

/// What the title bar's sessions button says now.
pub fn sessions_button() -> SessionsButton {
    button_of(
        sessions::signal(&counted_sessions()),
        crate::ffi::interface_language(),
    )
}

/// What the sessions button says when the pointer rests on it (`sessions::summary`).
pub fn sessions_summary() -> String {
    sessions::summary(&counted_sessions(), crate::ffi::interface_language())
}

/// How many sessions wait for the person (`sessions::waiting`), for the Dock's icon.
pub fn sessions_waiting() -> usize {
    session_states(sessions::listed_activity)
        .iter()
        .filter(|state| matches!(state.activity, Activity::NeedsYou | Activity::Finished))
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
    /// What it asks the person when it said (`Running::question`), else what it waits for and
    /// the folder it is in.
    pub body: String,
}

/// Sessions that started needing the person, or finished, since the last call
/// (`sessions::Watch`). `at_window` says whether the person is at the app's window, in which
/// case the session on screen is not news. The shell asks whenever a session changes, so the
/// conversations that changed are recorded here too (`recent::ffi::keep_changed`).
pub fn session_news(at_window: bool) -> Vec<SessionNotice> {
    sessions::recent::ffi::keep_changed();
    let app = crate::app();
    let states: Vec<(String, Activity)> = session_states(sessions::listed_activity)
        .into_iter()
        .map(|state| (state.id, state.activity))
        .collect();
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
    if news.is_empty() {
        return Vec::new();
    }
    let language = crate::ffi::interface_language();
    running_now()
        .into_iter()
        .filter(|session| news.contains(&session.id))
        .map(|session| SessionNotice {
            entry: crate::menus::session_entry_of(&session.id),
            body: notice_body(&session, language),
            title: sessions::heading_of(&session),
        })
        .collect()
}

/// What a notice of `session` says under its title: its question when it said one, else what
/// it waits for and its folder.
fn notice_body(session: &Running, language: &str) -> String {
    if session.question.is_empty() {
        format!("{} · {}", session.activity.label(language), session.folder)
    } else {
        session.question.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::{Crumb, Location};

    #[test]
    fn the_button_is_a_pill_of_words_only_while_a_session_needs_the_person() {
        let needing = button_of(Signal::NeedsYou(2), "en");
        assert_eq!((needing.words.as_str(), needing.dot), ("2 need you", None));
        assert_eq!(
            button_of(Signal::Finished, "en"),
            SessionsButton {
                words: String::new(),
                dot: Some(Token::StatusSuccess),
                sign: Sign::Check,
                quiet: false,
            }
        );
        let working = button_of(Signal::Working, "en");
        assert_eq!(
            (working.dot, working.sign),
            (Some(Token::StatusInfo), Sign::Comet)
        );
        let idle = button_of(Signal::Idle, "en");
        assert_eq!((idle.dot, idle.quiet), (None, false));
        assert!(button_of(Signal::Nothing, "en").quiet);
    }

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
        assert_eq!(notice_body(&session, "en"), "Needs you · Sales");
        session.question = "Allow Bash: rm -rf build/?".to_owned();
        assert_eq!(notice_body(&session, "en"), "Allow Bash: rm -rf build/?");
        session.question.clear();
        session.activity = Activity::Finished;
        assert_eq!(notice_body(&session, "en"), "Finished · Sales");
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
