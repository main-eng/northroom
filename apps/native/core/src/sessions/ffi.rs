//! Running sessions (`sessions`) for the shell: where each sits in the drive, for the title
//! bar's sessions menu, and what the sessions button shows.

use crate::columns::Columns;
use crate::ffi::with_columns;
use crate::sessions::history::{self, Past};
use crate::sessions::{self, recent, Running, Signal};
use crate::terminal::activity::{look, Activity, Sign};
use crate::terminal::agent::Agent;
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

// MARK: Past conversations

/// How long the conversations read from the agents' stores stand before they are read again.
const PAST_FRESH_SECONDS: i64 = 30;
/// How many past conversations a column lists under its sessions.
const PAST_SHOWN: usize = 5;

fn now_seconds() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

/// Reads the conversations the agents keep for the open drive (`history::read`), off this
/// thread, and tells the shell when they are in. The read is marked as started first, so a
/// second one does not start beside it.
pub(crate) fn read_past() {
    let Some(drive) = with_columns(|columns| columns.workspace().root().to_path_buf()) else {
        return;
    };
    let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else {
        return;
    };
    crate::app().past.relock().1 = now_seconds();
    std::thread::spawn(move || {
        let read = history::read(&home, &drive);
        let mut past = crate::app().past.relock();
        let changed = past.0 != read;
        past.0 = read;
        drop(past);
        if changed {
            crate::notify_changed();
        }
    });
}

/// The conversations last read, read again when they have stood for `PAST_FRESH_SECONDS`.
fn past_now() -> Vec<Past> {
    let (past, read_at) = crate::app().past.relock().clone();
    if now_seconds() - read_at >= PAST_FRESH_SECONDS {
        read_past();
    }
    past
}

/// A past conversation's row in a column's sessions list, under the sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ListedPast {
    /// The id its agent resumes it by.
    pub id: String,
    /// What it was about (`history::Past::title`).
    pub words: String,
    /// The name of its agent's mark among the app's pictures; empty for none.
    pub logo: &'static str,
    /// The column of the active tab whose list holds its row (`Columns::folder_column`).
    pub column: usize,
}

/// Whether `past` is open in a session now: by its id where the agent reports one, else by
/// its agent running in its folder, since that agent resumes the folder's latest.
fn is_open(past: &Past, open_ids: &[String], open_in: &[(Agent, std::path::PathBuf)]) -> bool {
    open_ids.contains(&past.id)
        || (past.agent != Agent::Claude
            && open_in
                .iter()
                .any(|(agent, folder)| *agent == past.agent && *folder == past.folder))
}

/// The past conversations each column lists (`history`): those of its folder that no session
/// has open, most recent first, at most `PAST_SHOWN` to a column. One in a folder that is not
/// open is listed in the deepest open folder that holds it, as a session is.
pub fn listed_past() -> Vec<ListedPast> {
    let past = past_now();
    if past.is_empty() {
        return Vec::new();
    }
    let open_ids = recent::ffi::running();
    let agents: Vec<(String, Agent)> = crate::app()
        .sessions
        .relock()
        .iter()
        .filter_map(|(id, session)| Some((id.clone(), session.agent()?)))
        .collect();
    with_columns(|columns| {
        let open_in: Vec<(Agent, std::path::PathBuf)> = agents
            .iter()
            .filter_map(|(id, agent)| Some((*agent, columns.session(id)?.folder.clone())))
            .collect();
        let mut listed: Vec<ListedPast> = Vec::new();
        for each in past
            .iter()
            .filter(|each| !is_open(each, &open_ids, &open_in))
        {
            let column = columns.folder_column(&each.folder);
            if listed.iter().filter(|row| row.column == column).count() < PAST_SHOWN {
                listed.push(ListedPast {
                    id: each.id.clone(),
                    words: each.title.clone(),
                    logo: each.agent.logo().unwrap_or(""),
                    column,
                });
            }
        }
        listed
    })
    .unwrap_or_default()
}

/// Resumes the past conversation `id`, as a press on its row does: a session starts in its
/// folder with the agent's own command to open it again typed and entered. Nothing happens for
/// a conversation no longer in the store, or whose folder has gone.
pub fn resume_listed_past(id: &str) {
    let found = crate::app()
        .past
        .relock()
        .0
        .iter()
        .find(|each| each.id == id)
        .cloned();
    let Some(past) = found else {
        return;
    };
    let Some(resume) = crate::terminal::resume::command(past.agent, Some(&past.id), None, &[])
    else {
        return;
    };
    let started = with_columns(|columns| {
        let inside = columns.workspace().location_at(&past.folder)?;
        columns.start_terminal_in(&inside, crate::ffi::interface_language())
    });
    match started {
        Some(Ok(session)) => {
            crate::ffi::run_at_start(&session, &resume.command);
        }
        Some(Err(error)) => eprintln!("the conversation was not resumed: {error}"),
        None => {}
    }
    crate::ffi::watch_open_columns();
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
    fn a_past_conversation_is_open_by_its_id_or_by_its_agent_running_in_its_folder() {
        let past = |agent: Agent, id: &str| Past {
            agent,
            id: id.to_owned(),
            folder: "/drive/Films".into(),
            title: "Cut".to_owned(),
            seen: 0,
        };
        let ids = ["aaaa".to_owned()];
        // Claude Code says which conversation it has open, so only that one is.
        assert!(is_open(&past(Agent::Claude, "aaaa"), &ids, &[]));
        let claude_there = [(Agent::Claude, "/drive/Films".into())];
        assert!(!is_open(&past(Agent::Claude, "bbbb"), &ids, &claude_there));
        // Codex does not: one running in the folder has the folder's conversation.
        let codex_there = [(Agent::Codex, "/drive/Films".into())];
        assert!(is_open(&past(Agent::Codex, "cccc"), &[], &codex_there));
        let codex_elsewhere = [(Agent::Codex, "/drive".into())];
        assert!(!is_open(&past(Agent::Codex, "cccc"), &[], &codex_elsewhere));
    }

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
