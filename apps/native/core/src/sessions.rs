//! All running terminal sessions as one list (ADR-0005): what the sidebar's sessions list
//! shows (`list`), and where the "next session" key goes.
//!
//! Sessions are grouped by what they need from the person, regardless of folder: those waiting
//! for an answer, then unseen finished ones, then working, then idle. Within a group they sort
//! by folder and name, so a row stays put while the sessions around it change.

pub mod begin;
pub mod bridge;
pub mod conversation;
pub mod ffi;
pub mod history;
pub mod kept;
pub mod list;
pub mod open;
pub mod start;
pub mod starts;
pub mod tools;

use crate::terminal::activity::Activity;
use std::collections::HashMap;

/// One running session: the terminal file it belongs to and what it is doing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    /// The terminal file's id in the drive.
    pub id: String,
    /// What the session is called until it reports a task (`name_of`): its terminal file's
    /// name when the person gave it one, else its agent's, else for a plain shell the program
    /// running in it or the folder it works in.
    pub name: String,
    /// The file's folder path joined with " / ", or the drive's name for a file at the top of the
    /// drive.
    pub folder: String,
    /// What the program says it is doing (`doing_of`); empty when it says nothing.
    pub doing: String,
    /// The agent running in it (`Agent::label`), or empty for a plain shell.
    pub agent: String,
    /// What it asks the person (`Asked::words`); empty unless it needs them and said what for.
    pub question: String,
    pub activity: Activity,
}

/// The session groups in display order, each named by the activity its sessions share.
pub const GROUPS: [Activity; 4] = [
    Activity::NeedsYou,
    Activity::Finished,
    Activity::Working,
    Activity::Idle,
];

/// What a session's agent left running in the background, in `language`: "Running: " and the
/// first of `jobs`, and how many more there are. `None` with none.
pub fn jobs_words(jobs: &[String], language: &str) -> Option<String> {
    use crate::strings::{self, key};
    let (first, more) = jobs.split_first()?;
    let more = more.len().to_string();
    Some(match jobs.len() {
        1 => strings::format(language, key::SESSIONS_RUNNING, &[("job", first)]),
        _ => strings::format(
            language,
            key::SESSIONS_RUNNING_MORE,
            &[("job", first), ("more", &more)],
        ),
    })
}

/// What a terminal's session is listed as doing, or `None` when it is not listed. A terminal is
/// listed while something runs in it. An agent is always listed (`agent_runs`); a shell running
/// anything else (`busy`) is working; a shell at its prompt is not listed unless what last ran
/// there still waits for the person.
pub fn listed_activity(activity: Activity, agent_runs: bool, busy: bool) -> Option<Activity> {
    match activity {
        Activity::NeedsYou | Activity::Finished | Activity::Working => Some(activity),
        Activity::Ended => None,
        Activity::Starting | Activity::Idle if agent_runs => Some(activity),
        Activity::Starting | Activity::Idle if busy => Some(Activity::Working),
        Activity::Starting | Activity::Idle => None,
    }
}

/// What a terminal's session is listed as doing for a paired device, or `None` once it ended. A
/// device lists every open terminal, so a shell waiting at its prompt can be typed into: what
/// `listed_activity` leaves out is idle.
pub fn device_activity(activity: Activity, agent_runs: bool, busy: bool) -> Option<Activity> {
    match activity {
        Activity::Ended => None,
        Activity::NeedsYou
        | Activity::Finished
        | Activity::Working
        | Activity::Starting
        | Activity::Idle => {
            Some(listed_activity(activity, agent_runs, busy).unwrap_or(Activity::Idle))
        }
    }
}

/// The group for a session doing `activity`. A starting session counts as working: it is on its
/// way to it. An ended one is not listed.
pub fn group_of(activity: Activity) -> Option<Activity> {
    match activity {
        Activity::NeedsYou => Some(Activity::NeedsYou),
        Activity::Finished => Some(Activity::Finished),
        Activity::Working | Activity::Starting => Some(Activity::Working),
        Activity::Idle => Some(Activity::Idle),
        Activity::Ended => None,
    }
}

/// The sessions of `running` listed in `group`, by folder and then name, in the tree's order
/// of names (`workspace::compare_names`).
fn listed_in(running: &[Running], group: Activity) -> Vec<&Running> {
    use crate::workspace::compare_names;
    let mut listed: Vec<&Running> = running
        .iter()
        .filter(|session| group_of(session.activity) == Some(group))
        .collect();
    listed.sort_by(|left, right| {
        compare_names(&left.folder, &right.folder)
            .then_with(|| compare_names(&left.name, &right.name))
            .then_with(|| left.id.cmp(&right.id))
    });
    listed
}

/// `running` in its groups as the sidebar's sessions list shows them, the empty ones left out:
/// by what they need of the person (`GROUPS`), so one that waits is never below one that does
/// not.
pub fn grouped(running: &[Running]) -> Vec<(Activity, Vec<&Running>)> {
    GROUPS
        .into_iter()
        .map(|group| (group, listed_in(running, group)))
        .filter(|(_, listed)| !listed.is_empty())
        .collect()
}

/// Whether `name` is one a new session gives its terminal file: `label`, the terminal word,
/// alone or numbered ("Terminal", "Terminal 2"). A person who names the file gives it another.
pub fn is_new_name(name: &str, label: &str) -> bool {
    name == label
        || name
            .strip_prefix(label)
            .and_then(|rest| rest.strip_prefix(' '))
            .is_some_and(|number| {
                !number.is_empty() && number.chars().all(|digit| digit.is_ascii_digit())
            })
}

/// What a plain shell shows of itself, for its name (`name_of`): the program the person
/// started in it (`Terminal::program`), and the name of the folder it works in
/// (`Terminal::folder`, `folder_name`).
#[derive(Clone, Copy, Debug, Default)]
pub struct Shell<'a> {
    pub program: Option<&'a str>,
    pub folder: Option<&'a str>,
}

/// What a session is called until it reports a task (`Running::name`): the name the person
/// gave its terminal file `title`; under the name a new session gave it (`is_new_name` of
/// `label`), its `agent`'s name, or for a plain shell the program running in it, else the
/// folder it works in, as a terminal's tab names its shell, else that name. Forty shells
/// called "Terminal" could not be told apart (`Northroom/Plans/2026-12-17-many-items.html`).
pub fn name_of(title: &str, agent: &str, label: &str, shell: Shell<'_>) -> String {
    if !is_new_name(title, label) {
        return title.to_owned();
    }
    let plain = shell.program.or(shell.folder).unwrap_or(title);
    if agent.is_empty() { plain } else { agent }.to_owned()
}

/// The name a folder is shown by: its own, or its whole path where it has none ("/").
pub fn folder_name(folder: &std::path::Path) -> String {
    folder
        .file_name()
        .unwrap_or(folder.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// What joins the folder names of `Running::folder`.
pub const FOLDER_JOINT: &str = " / ";

/// The sessions waiting for the person: those that need them, then the finished ones.
pub fn waiting(running: &[Running]) -> Vec<&Running> {
    let mut waiting = listed_in(running, Activity::NeedsYou);
    waiting.extend(listed_in(running, Activity::Finished));
    waiting
}

/// The session the "next session" key goes to: the first waiting one, or, when one of them is
/// `shown`, the one after it, wrapping round. `None` when no other session is waiting.
pub fn next<'a>(running: &'a [Running], shown: Option<&str>) -> Option<&'a Running> {
    let waiting = waiting(running);
    let on_screen = waiting
        .iter()
        .position(|session| Some(session.id.as_str()) == shown);
    match on_screen {
        None => waiting.first().copied(),
        Some(_) if waiting.len() == 1 => None,
        Some(at) => Some(waiting[(at + 1) % waiting.len()]),
    }
}

/// Each session's activity at the last check, kept to notify the person of sessions that have
/// started waiting for them since, and the notices told that they have not seen yet.
#[derive(Debug, Default)]
pub struct Watch {
    seen: HashMap<String, Activity>,
    /// The sessions told of, each by the activity told of, until the person has seen it.
    told: HashMap<String, Activity>,
}

/// What a look at the sessions found for the person, each session by its terminal file id.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct News {
    /// Those that just started needing the person, or finished, unseen: to tell of.
    pub told: Vec<String>,
    /// Those told of before whose notice is old news: the person looked at the session, or it
    /// no longer waits as it was told of (answered from the phone, at work again, ended).
    pub seen: Vec<String>,
}

impl Watch {
    /// Takes every session's current activity, keyed by terminal file id, and returns what is
    /// news (`News`). `watched` is the session on screen in the window the person is at, if
    /// any, whose change they see for themselves.
    pub fn take_news(&mut self, states: &[(String, Activity)], watched: Option<&str>) -> News {
        let told: Vec<(String, Activity)> = states
            .iter()
            .filter(|(id, activity)| {
                matches!(activity, Activity::NeedsYou | Activity::Finished)
                    && self.seen.get(id) != Some(activity)
                    && Some(id.as_str()) != watched
            })
            .cloned()
            .collect();
        let seen = self.seen_since(states, watched, &told);
        self.told.extend(told.iter().cloned());
        self.seen = states.iter().cloned().collect();
        News {
            told: told.into_iter().map(|(id, _)| id).collect(),
            seen,
        }
    }

    /// The sessions told of that the person has seen since, by `states` and the one `watched`,
    /// no longer kept as told. One told of anew (`told`) is not among them: its new notice
    /// takes the old one's place.
    fn seen_since(
        &mut self,
        states: &[(String, Activity)],
        watched: Option<&str>,
        told: &[(String, Activity)],
    ) -> Vec<String> {
        let now: HashMap<&str, Activity> = states
            .iter()
            .map(|(id, activity)| (id.as_str(), *activity))
            .collect();
        let anew = |id: &str| told.iter().any(|(told, _)| told == id);
        let mut seen: Vec<String> = self
            .told
            .iter()
            .filter(|(id, was)| Some(id.as_str()) == watched || now.get(id.as_str()) != Some(was))
            .map(|(id, _)| id.clone())
            .collect();
        seen.sort();
        for id in &seen {
            self.told.remove(id);
        }
        seen.retain(|id| !anew(id));
        seen
    }
}

/// What a program says it is doing: the title it set, minus the leading spinner or mark
/// (`terminal::activity::read_title_activity`) that the row's dot already shows.
pub fn doing_of(title: &str) -> String {
    title
        .trim_start_matches(|letter: char| {
            letter.is_whitespace() || (!letter.is_ascii() && !letter.is_alphanumeric())
        })
        .trim_end()
        .to_owned()
}

/// The task a session's program reports, or `None` when its title names no task: empty, only the
/// program's own name (which the terminal's name or the agent already shows), or a place
/// (`is_place`).
pub fn task_of(session: &Running) -> Option<&str> {
    task_said(&session.doing, &session.name, &session.agent)
}

/// The task in what a program says it is `doing` (`doing_of`), for a terminal called `name`
/// running `agent` (its label, or empty): `task_of` for a session that is not listed.
pub fn task_said<'a>(doing: &'a str, name: &str, agent: &str) -> Option<&'a str> {
    let said = doing.to_lowercase();
    let only_a_name =
        said.is_empty() || name.to_lowercase().starts_with(&said) || said == agent.to_lowercase();
    (!only_a_name && !is_place(doing)).then_some(doing)
}

/// Whether a title is a place, as a shell's is: "~/drive/Finance", "me@mac:~", and on Windows the
/// shell's own program, after who runs it when that is an administrator, said in the system's
/// language ("Administrator: C:\Windows\System32\cmd.exe").
fn is_place(title: &str) -> bool {
    let on_a_drive = |words: &str| {
        let [letter, b':', b'\\', ..] = words.as_bytes() else {
            return false;
        };
        letter.is_ascii_alphabetic()
    };
    let is_program = |words: &str| words.to_ascii_lowercase().ends_with(".exe");
    title.starts_with(['~', '/'])
        || on_a_drive(title)
        || title
            .split_once(": ")
            .is_some_and(|(_, words)| on_a_drive(words) && is_program(words))
        || (title.contains('@') && title.contains(':'))
}

/// What a session is called wherever it is named, in its row, its tab and a notice: its task when it reports one, else its name (`Running::name`).
pub fn heading_of(session: &Running) -> String {
    task_of(session).map_or_else(|| session.name.clone(), str::to_owned)
}

/// `words` cut to at most `most` characters, ending in "…" when cut.
pub fn shortened(words: &str, most: usize) -> String {
    if words.chars().count() <= most {
        return words.to_owned();
    }
    let kept: String = words.chars().take(most.saturating_sub(1)).collect();
    format!("{}…", kept.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(id: &str, folder: &str, name: &str, activity: Activity) -> Running {
        Running {
            id: id.to_owned(),
            name: name.to_owned(),
            folder: folder.to_owned(),
            doing: String::new(),
            agent: String::new(),
            question: String::new(),
            activity,
        }
    }

    fn ids(listed: &[&Running]) -> Vec<String> {
        listed.iter().map(|session| session.id.clone()).collect()
    }

    #[test]
    fn a_device_lists_a_shell_at_its_prompt_as_idle_and_an_ended_one_not_at_all() {
        assert_eq!(listed_activity(Activity::Idle, false, false), None);
        assert_eq!(
            device_activity(Activity::Idle, false, false),
            Some(Activity::Idle)
        );
        assert_eq!(
            device_activity(Activity::Idle, false, true),
            Some(Activity::Working)
        );
        assert_eq!(device_activity(Activity::Ended, true, true), None);
    }

    #[test]
    fn sessions_are_grouped_by_what_they_ask_and_ordered_by_folder_and_name() {
        let running = [
            session("w", "Finance", "Bookkeeping", Activity::Working),
            session("n2", "Sales", "Outreach", Activity::NeedsYou),
            session("s", "Website", "Copy", Activity::Starting),
            session("n1", "Legal", "Review", Activity::NeedsYou),
            session("f", "Marketing", "Film", Activity::Finished),
            session("e", "Legal", "Old", Activity::Ended),
            session("i", "Finance", "Shell", Activity::Idle),
        ];
        let groups: Vec<(Activity, Vec<String>)> = grouped(&running)
            .iter()
            .map(|(group, listed)| (*group, ids(listed)))
            .collect();
        assert_eq!(
            groups,
            [
                (Activity::NeedsYou, vec!["n1".to_owned(), "n2".to_owned()]),
                (Activity::Finished, vec!["f".to_owned()]),
                (Activity::Working, vec!["w".to_owned(), "s".to_owned()]),
                (Activity::Idle, vec!["i".to_owned()]),
            ],
            "a starting session is listed with the working, an ended one not at all"
        );
        assert_eq!(grouped(&running[5..6]), [], "only an ended session");
    }

    #[test]
    fn sessions_are_ordered_as_the_tree_orders_names() {
        let running = [
            session("ten", "Space 10", "Terminal", Activity::Idle),
            session("upper", "Space 2", "Zed", Activity::Idle),
            session("lower", "Space 2", "notes", Activity::Idle),
        ];
        let listed = grouped(&running);
        assert_eq!(ids(&listed[0].1), ["lower", "upper", "ten"]);
    }

    #[test]
    fn a_terminal_is_listed_while_something_runs_in_it() {
        use Activity::{Ended, Finished, Idle, NeedsYou, Starting, Working};
        // An agent, whatever it does.
        assert_eq!(listed_activity(Idle, true, true), Some(Idle));
        assert_eq!(listed_activity(Starting, true, true), Some(Starting));
        assert_eq!(listed_activity(NeedsYou, true, true), Some(NeedsYou));
        // Another program running in the shell is at work.
        assert_eq!(listed_activity(Idle, false, true), Some(Working));
        assert_eq!(listed_activity(Starting, false, true), Some(Working));
        // A shell at its prompt is not listed, but an agent that finished unseen still is.
        assert_eq!(listed_activity(Idle, false, false), None);
        assert_eq!(listed_activity(Starting, false, false), None);
        assert_eq!(listed_activity(Finished, false, false), Some(Finished));
        assert_eq!(listed_activity(Working, false, false), Some(Working));
        assert_eq!(listed_activity(Ended, true, true), None);
    }

    #[test]
    fn the_next_session_is_one_that_waits_and_goes_round_them() {
        let running = [
            session("w", "A", "w", Activity::Working),
            session("f", "A", "f", Activity::Finished),
            session("n1", "A", "n1", Activity::NeedsYou),
            session("n2", "B", "n2", Activity::NeedsYou),
        ];
        let next_id = |shown: Option<&str>| next(&running, shown).map(|session| session.id.clone());
        assert_eq!(next_id(None), Some("n1".to_owned()));
        assert_eq!(
            next_id(Some("w")),
            Some("n1".to_owned()),
            "from one at work"
        );
        assert_eq!(next_id(Some("n1")), Some("n2".to_owned()));
        assert_eq!(
            next_id(Some("n2")),
            Some("f".to_owned()),
            "then the finished"
        );
        assert_eq!(next_id(Some("f")), Some("n1".to_owned()), "and round again");
        assert_eq!(
            next(&running[2..3], Some("n1")),
            None,
            "the only one waiting is already on screen"
        );
        assert_eq!(next(&running[..1], None), None, "nothing waits");
    }

    fn states(pairs: &[(&str, Activity)]) -> Vec<(String, Activity)> {
        pairs
            .iter()
            .map(|(id, activity)| ((*id).to_owned(), *activity))
            .collect()
    }

    #[test]
    fn a_session_is_news_once_when_it_comes_to_wait_unseen() {
        let mut watch = Watch::default();
        let mut told =
            |states: &[(String, Activity)], watched| watch.take_news(states, watched).told;
        let working = states(&[("a", Activity::Working), ("b", Activity::Working)]);
        assert_eq!(told(&working, None), Vec::<String>::new());
        let asked = states(&[("a", Activity::NeedsYou), ("b", Activity::Working)]);
        assert_eq!(told(&asked, None), ["a"]);
        assert_eq!(told(&asked, None), Vec::<String>::new(), "said once");
        // Answered, at work again, and asking a second time: news again.
        told(&working, None);
        assert_eq!(told(&asked, None), ["a"]);
        // The session the person is looking at is not news; the other finishing is.
        let both = states(&[("a", Activity::Finished), ("b", Activity::Finished)]);
        assert_eq!(told(&both, Some("a")), ["b"]);
        assert_eq!(told(&[], None), Vec::<String>::new());
    }

    #[test]
    fn a_notice_is_taken_back_once_its_session_is_seen_or_waits_no_more() {
        let mut watch = Watch::default();
        let asked = states(&[("a", Activity::NeedsYou), ("b", Activity::Finished)]);
        assert_eq!(watch.take_news(&asked, None).told, ["a", "b"]);
        // Nothing seen while the person is elsewhere.
        assert_eq!(watch.take_news(&asked, None), News::default());
        // Looking at one is seeing it; the other, answered from the phone, waits no more.
        let answered = states(&[("a", Activity::NeedsYou), ("b", Activity::Working)]);
        let news = watch.take_news(&answered, Some("a"));
        assert_eq!(
            (news.told, news.seen),
            (Vec::new(), vec!["a".to_owned(), "b".to_owned()])
        );
        // Each is taken back once.
        assert_eq!(watch.take_news(&answered, None), News::default());
        // One told of again in another way has its notice replaced, not taken back; one that
        // ended has it taken back.
        watch.take_news(
            &states(&[("a", Activity::Working), ("b", Activity::Working)]),
            None,
        );
        watch.take_news(
            &states(&[("a", Activity::NeedsYou), ("b", Activity::NeedsYou)]),
            None,
        );
        let news = watch.take_news(&states(&[("a", Activity::Finished)]), None);
        assert_eq!(
            (news.told, news.seen),
            (vec!["a".to_owned()], vec!["b".to_owned()])
        );
    }

    #[test]
    fn what_a_session_is_doing_is_its_title_without_the_spinner() {
        assert_eq!(doing_of("⠋ Reconciling October"), "Reconciling October");
        assert_eq!(doing_of("✳ Fix the login form "), "Fix the login form");
        assert_eq!(doing_of("✋  Approve?"), "Approve?");
        assert_eq!(doing_of("~/drive/Finance"), "~/drive/Finance");
        assert_eq!(doing_of("日本語"), "日本語");
        assert_eq!(doing_of("⠙"), "");
    }

    #[test]
    fn a_session_no_one_named_is_called_by_its_agent() {
        assert!(is_new_name("Terminal", "Terminal") && is_new_name("Terminal 12", "Terminal"));
        assert!(!is_new_name("Terminal two", "Terminal") && !is_new_name("Terminals", "Terminal"));
        let shell = Shell {
            program: Some("npm"),
            folder: Some("Space 02"),
        };
        assert_eq!(
            name_of("Terminal 2", "Claude Code", "Terminal", shell),
            "Claude Code"
        );
        // A name a person gave is kept, whatever runs there.
        assert_eq!(
            name_of("Outreach", "Claude Code", "Terminal", shell),
            "Outreach"
        );
        assert_eq!(name_of("Outreach", "", "Terminal", shell), "Outreach");
    }

    #[test]
    fn a_plain_shell_is_called_by_its_program_else_its_folder() {
        let at_prompt = Shell {
            program: None,
            folder: Some("Space 02"),
        };
        assert_eq!(name_of("Terminal", "", "Terminal", at_prompt), "Space 02");
        let running = Shell {
            program: Some("npm"),
            ..at_prompt
        };
        assert_eq!(name_of("Terminal 3", "", "Terminal", running), "npm");
        // Knowing neither, as for a session of another computer, it keeps the terminal word.
        let unknown = Shell::default();
        assert_eq!(name_of("Terminal 2", "", "Terminal", unknown), "Terminal 2");
        assert_eq!(
            folder_name(std::path::Path::new("/drive/Space 02")),
            "Space 02"
        );
        assert_eq!(folder_name(std::path::Path::new("/")), "/");
    }

    #[test]
    fn a_shells_place_is_no_task() {
        let shell = r"C:\WINDOWS\System32\WindowsPowerShell\v1.0\powershell.exe";
        for place in [
            "~/drive/Finance",
            "me@mac:~",
            shell,
            &format!("Administrator: {shell}"),
            &format!("Administrador: {shell}"),
        ] {
            assert_eq!(task_said(place, "OpenCode", "OpenCode"), None, "{place}");
        }
        for task in [
            "Budget: 2027",
            "C: or D:",
            "Fix the login form",
            r"Review: C:\Users\me\notes.md",
        ] {
            assert_eq!(task_said(task, "OpenCode", "OpenCode"), Some(task));
        }
    }

    #[test]
    fn a_session_is_called_by_its_task_when_it_reports_one() {
        let mut row = session("a", "Sales / Q4 leads", "Terminal 2", Activity::Working);
        // Nothing said: the terminal's name leads.
        assert_eq!(heading_of(&row), "Terminal 2");
        row.agent = "Claude Code".to_owned();
        row.doing = "Drafting emails".to_owned();
        assert_eq!(heading_of(&row), "Drafting emails");
        // The agent's own name is not a task.
        row.doing = "Claude Code".to_owned();
        assert_eq!(heading_of(&row), "Terminal 2");
        // Nor is a shell's place.
        row.doing = "~/drive/Sales".to_owned();
        assert_eq!(heading_of(&row), "Terminal 2");
        row.doing = "me@mac:~/drive".to_owned();
        assert_eq!(task_of(&row), None);
    }

    #[test]
    fn what_was_left_running_is_said_with_how_many_more() {
        let words = |jobs: &[&str]| {
            let jobs: Vec<String> = jobs.iter().map(|job| (*job).to_owned()).collect();
            jobs_words(&jobs, "en")
        };
        assert_eq!(words(&[]), None);
        assert_eq!(words(&["Build"]).as_deref(), Some("Running: Build"));
        assert_eq!(
            words(&["Build", "Tests", "Server"]).as_deref(),
            Some("Running: Build + 2 more")
        );
    }

    #[test]
    fn long_words_are_cut_with_an_ellipsis() {
        assert_eq!(shortened("Fix the login form", 30), "Fix the login form");
        assert_eq!(shortened("Research three competitors", 12), "Research th…");
        assert_eq!(shortened("Research three", 10), "Research…");
    }
}
