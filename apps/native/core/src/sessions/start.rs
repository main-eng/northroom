//! What a new session can start with (ADR-0005): the agents Northroom knows that are installed
//! on this computer, the person's own commands from the settings file, and a plain terminal.
//!
//! A known agent needs no program of its own installed to be listed: the app's bridge fetches and
//! runs it (ADR-0021). Those a person picked as they first opened the app are plain commands in the
//! settings file, and with none installed and none listed there are the ones to pick from
//! (`or_picked_from`).
//!
//! An agent is the command that starts it, and its row shows that command as typed. Two rows
//! are the same only when their commands are, so one agent can be listed twice with different
//! flags. The settings file's `agents` key is the person's own, each a command, flags
//! included; `agents_hidden` holds the known agents' commands taken off the menu, since they
//! would list again by being installed:
//!
//! ```json
//! "agents": ["claude --dangerously-skip-permissions", "aider --model sonnet"],
//! "agents_hidden": ["agy"]
//! ```
//!
//! The menu writes both keys: its X on a row takes that command off, and Add Agent adds the
//! command typed. Files from before 2026-11-30 list objects with a `name` and a `command`, or a
//! known agent's name marked `hidden`; they still read, and the menu's next change writes them
//! as commands.
//!
//! The person or their agent edits that file (ADR-0014), so a command in it may be one the
//! person never saw. It runs only once they have approved it (`Approved`): the first start of
//! a command from the file asks, showing the command, and each later one runs.

use crate::terminal::agent::Agent;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// The settings file's key for the person's own commands.
pub const AGENTS: &str = "agents";
/// The settings file's key for the known agents' commands taken off the menu.
pub const AGENTS_HIDDEN: &str = "agents_hidden";
/// The longest command taken from the settings file, in characters.
const COMMAND_MAX_CHARS: usize = 400;
/// The file in the app's own folder that keeps the approved commands.
const APPROVED_FILE: &str = "approved-commands.json";

/// One line a person could have typed: something, no control characters, at most `most` long.
fn typeable(text: &str, most: usize) -> Option<String> {
    let line = text.trim();
    let sound =
        !line.is_empty() && line.chars().count() <= most && !line.chars().any(char::is_control);
    sound.then(|| line.to_owned())
}

/// The command a known agent's row runs: its program with nothing added.
pub(crate) fn plain(agent: Agent) -> &'static str {
    agent.programs()[0]
}

/// The known agent named `name` in a file from before commands were the rows.
fn known_named(name: &str) -> Option<Agent> {
    Agent::ALL
        .into_iter()
        .find(|agent| agent.label().eq_ignore_ascii_case(name.trim()))
}

/// The person's own commands and the known agents' commands taken off the menu, as the
/// settings file lists them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Listed {
    pub commands: Vec<String>,
    pub hidden: Vec<String>,
}

impl Listed {
    /// What `settings` lists, in its order. An entry that is not one line of a sensible length
    /// is passed over, and so is a command listed already.
    pub fn read(settings: &Map<String, Value>) -> Self {
        let mut listed = Self::default();
        let entries = |key: &str| {
            settings
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        };
        for entry in entries(AGENTS) {
            listed.read_agent(entry);
        }
        for entry in entries(AGENTS_HIDDEN) {
            if let Some(command) = entry
                .as_str()
                .and_then(|text| typeable(text, COMMAND_MAX_CHARS))
            {
                push(&mut listed.hidden, &command);
            }
        }
        listed
    }

    /// Takes one `AGENTS` entry: a command, or from a file before 2026-11-30,
    /// `{ "name", "command" }` or `{ "name", "hidden" }`.
    fn read_agent(&mut self, entry: &Value) {
        if entry.get("hidden").and_then(Value::as_bool) == Some(true) {
            let known = entry
                .get("name")
                .and_then(Value::as_str)
                .and_then(known_named);
            if let Some(agent) = known {
                push(&mut self.hidden, plain(agent));
            }
            return;
        }
        let command = entry.as_str().or_else(|| entry.get("command")?.as_str());
        if let Some(command) = command.and_then(|text| typeable(text, COMMAND_MAX_CHARS)) {
            push(&mut self.commands, &command);
        }
    }

    /// The two keys as the settings file holds them, `AGENTS` then `AGENTS_HIDDEN`.
    pub fn values(&self) -> [(&'static str, Value); 2] {
        let list = |commands: &[String]| {
            Value::Array(commands.iter().cloned().map(Value::String).collect())
        };
        [
            (AGENTS, list(&self.commands)),
            (AGENTS_HIDDEN, list(&self.hidden)),
        ]
    }

    /// The list once the row that runs `command` is off the menu: the person's own command of
    /// it goes, and a known agent's plain command is marked hidden, since it would list again
    /// by being installed.
    pub fn removed(mut self, command: &str) -> Self {
        self.commands.retain(|listed| listed != command);
        if Agent::ALL.into_iter().any(|agent| plain(agent) == command) {
            push(&mut self.hidden, command);
        }
        self
    }

    /// The list with a row that runs `command`, typed by the person, and that command as kept.
    /// A command listed already changes nothing, and a hidden known agent's shows again.
    /// `None` for a command that is not one line of a sensible length.
    pub fn added(mut self, command: &str) -> Option<(Self, String)> {
        let command = typeable(command, COMMAND_MAX_CHARS)?;
        self.hidden.retain(|hidden| *hidden != command);
        push(&mut self.commands, &command);
        Some((self, command))
    }
}

/// Adds `command` to `list` unless it is there already.
fn push(list: &mut Vec<String>, command: &str) {
    if !list.iter().any(|listed| listed == command) {
        list.push(command.to_owned());
    }
}

/// Where a row's command comes from, which decides whether it is asked about before it runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// An agent Northroom knows, started by its own name with nothing added.
    Known,
    /// The settings file.
    Settings,
    /// The person's shell, with nothing run in it.
    Terminal,
}

/// One row of what a new session can start with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// What the row shows: its command as typed, or the terminal's name for a plain terminal.
    pub name: String,
    /// The command it runs; empty for a plain terminal.
    pub command: String,
    /// The known agent it is, for its mark.
    pub agent: Option<Agent>,
    pub source: Source,
}

/// The known agent `command` starts, by its first word.
fn agent_of(command: &str) -> Option<Agent> {
    let program = command.split_whitespace().next()?;
    let program = program.rsplit(['/', '\\']).next().unwrap_or(program);
    Agent::ALL
        .into_iter()
        .find(|agent| agent.programs().contains(&program))
}

/// The row that runs `command`: a known agent's own when it is no more than its name.
pub fn choice_of(command: &str) -> Choice {
    let agent = agent_of(command);
    let known = agent.is_some_and(|agent| plain(agent) == command);
    Choice {
        name: command.to_owned(),
        command: command.to_owned(),
        agent,
        source: if known {
            Source::Known
        } else {
            Source::Settings
        },
    }
}

/// The row of a plain terminal, called `name`.
pub fn terminal(name: &str) -> Choice {
    Choice {
        name: name.to_owned(),
        command: String::new(),
        agent: None,
        source: Source::Terminal,
    }
}

/// The program `command` starts, which names it in the question before it first runs.
pub fn program_of(command: &str) -> &str {
    let program = command.split_whitespace().next().unwrap_or(command);
    program.rsplit(['/', '\\']).next().unwrap_or(program)
}

/// The agents a new session is offered that the person listed none of (`choices`): those
/// `installed`, or where there is none and they `listed` no command of their own, the ones to pick
/// from, which the bridge `fetches`. A window with nothing to start a session with is one a person
/// can do nothing in.
pub fn or_picked_from(installed: Vec<Agent>, listed: &Listed, fetches: bool) -> Vec<Agent> {
    if fetches && installed.is_empty() && listed.commands.is_empty() {
        Agent::PICKED_FROM.to_vec()
    } else {
        installed
    }
}

/// What a new session can start with: each of `installed` not hidden in `listed`, by its plain
/// command, then the person's own commands, then a plain terminal called `terminal`.
pub fn choices(installed: &[Agent], listed: &Listed, terminal: &str) -> Vec<Choice> {
    let mut rows: Vec<Choice> = installed
        .iter()
        .filter(|&&agent| !listed.hidden.iter().any(|hidden| hidden == plain(agent)))
        .map(|&agent| Choice {
            name: plain(agent).to_owned(),
            command: plain(agent).to_owned(),
            agent: Some(agent),
            source: Source::Known,
        })
        .collect();
    for command in &listed.commands {
        if rows.iter().any(|row| row.command == *command) {
            continue;
        }
        rows.push(choice_of(command));
    }
    rows.push(Choice {
        name: terminal.to_owned(),
        command: String::new(),
        agent: None,
        source: Source::Terminal,
    });
    rows
}

/// The row of `choices` a new session starts with at one press, given the command started
/// `last`: the row that runs exactly it, else the row of the same program. `None` before
/// anything was started, and for a command no row runs.
pub fn default_of(choices: &[Choice], last: Option<&str>) -> Option<usize> {
    let last = last?;
    let program = |command: &str| command.split_whitespace().next().map(str::to_owned);
    choices
        .iter()
        .position(|choice| choice.command == last)
        .or_else(|| {
            let started = program(last)?;
            choices
                .iter()
                .position(|choice| program(&choice.command).as_ref() == Some(&started))
        })
}

// MARK: Which known agents are installed

/// The file names a program called `name` may have in a folder of the search path: its own,
/// and on Windows the kinds of file a shell runs by that name.
fn file_names(name: &str) -> Vec<String> {
    let endings: &[&str] = if cfg!(windows) {
        &["", ".exe", ".cmd", ".bat", ".ps1"]
    } else {
        &[""]
    };
    endings
        .iter()
        .map(|ending| format!("{name}{ending}"))
        .collect()
}

/// The known agents found on this computer.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    /// Those with a program of their own here (`installed_in`).
    pub installed: Vec<Agent>,
    /// What the person's shell gives every program it starts, the folders it looks for them in
    /// among it (`PATH`).
    pub environment: Vec<(String, String)>,
}

impl Found {
    pub fn of(environment: Vec<(String, String)>) -> Self {
        let mut named = environment.iter();
        let path = named.find(|(name, _)| name.eq_ignore_ascii_case("PATH"));
        let folders: Vec<PathBuf> = path
            .map(|(_, path)| std::env::split_paths(path).collect())
            .unwrap_or_default();
        Self {
            installed: installed_in(&folders),
            environment,
        }
    }
}

/// The known agents with a program in one of `folders`, the search path's folders, in
/// `Agent::ALL`'s order.
pub fn installed_in(folders: &[PathBuf]) -> Vec<Agent> {
    let found = |name: &str| {
        folders.iter().any(|folder| {
            file_names(name)
                .iter()
                .any(|file| folder.join(file).is_file())
        })
    };
    Agent::ALL
        .into_iter()
        .filter(|agent| agent.programs().iter().any(|name| found(name)))
        .collect()
}

// MARK: Approved commands

/// The commands from the settings file the person has let run, kept in the app's own folder.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Approved {
    commands: Vec<String>,
}

impl Approved {
    /// The file the list is kept in.
    pub fn file(support: &Path) -> PathBuf {
        support.join(APPROVED_FILE)
    }

    /// The list kept in `support`; empty when nothing was kept or what was kept does not
    /// parse, so every command asks again.
    pub fn read(support: &Path) -> Self {
        std::fs::read_to_string(support.join(APPROVED_FILE))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Whether `choice` runs without asking: anything but a command from the settings file
    /// that has not been approved, to the letter.
    pub fn lets_run(&self, choice: &Choice) -> bool {
        choice.source != Source::Settings || self.commands.contains(&choice.command)
    }

    /// Approves `command` and keeps the list in `support`.
    pub fn approve(&mut self, support: &Path, command: &str) -> std::io::Result<()> {
        if !self.commands.iter().any(|kept| kept == command) {
            self.commands.push(command.to_owned());
        }
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::create_dir_all(support)?;
        let staged = support.join(format!("{APPROVED_FILE}.writing"));
        std::fs::write(&staged, text)?;
        std::fs::rename(staged, support.join(APPROVED_FILE))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn settings(value: Value) -> Map<String, Value> {
        value.as_object().expect("an object").clone()
    }

    fn rows(choices: &[Choice]) -> Vec<(&str, &str, Source)> {
        choices
            .iter()
            .map(|choice| (choice.name.as_str(), choice.command.as_str(), choice.source))
            .collect()
    }

    fn own(commands: &[&str]) -> Listed {
        Listed {
            commands: commands.iter().map(|&command| command.to_owned()).collect(),
            hidden: Vec::new(),
        }
    }

    #[test]
    fn the_persons_own_commands_are_read_and_a_broken_entry_is_passed_over() {
        let read = Listed::read(&settings(json!({
            "agents": [
                " aider --model local ",
                "two\nlines",
                "x\u{1b}[2J",
                "",
                3,
                "aider --model local",
                "claude --model opus",
            ],
            "agents_hidden": ["agy", 7],
        })));
        assert_eq!(
            read.commands,
            ["aider --model local", "claude --model opus"]
        );
        assert_eq!(read.hidden, ["agy"]);
        // No key, or a key that is not a list, is nothing of the person's own.
        assert_eq!(Listed::read(&Map::new()), Listed::default());
        assert_eq!(
            Listed::read(&settings(json!({ "agents": "claude" }))),
            Listed::default()
        );
    }

    #[test]
    fn a_file_from_before_commands_were_the_rows_still_reads() {
        let read = Listed::read(&settings(json!({
            "agents": [
                { "name": "Claude Code", "command": "claude --yolo" },
                { "name": "Aider" },
                { "name": "Antigravity", "hidden": true },
                { "name": "Not known", "hidden": true },
            ],
        })));
        assert_eq!(read.commands, ["claude --yolo"]);
        assert_eq!(read.hidden, ["agy"]);
        // The next change writes it as commands.
        let [(agents, commands), (hidden_key, hidden)] = read.values();
        assert_eq!((agents, commands), (AGENTS, json!(["claude --yolo"])));
        assert_eq!((hidden_key, hidden), (AGENTS_HIDDEN, json!(["agy"])));
    }

    #[test]
    fn each_row_shows_its_command_and_the_same_agent_can_be_listed_twice() {
        let listed = Listed {
            commands: vec![
                "claude --dangerously-skip-permissions".to_owned(),
                "claude --model opus".to_owned(),
                "codex".to_owned(),
                "/opt/bin/aider".to_owned(),
            ],
            hidden: vec!["agy".to_owned()],
        };
        let rows_now = choices(
            &[Agent::Claude, Agent::Codex, Agent::Antigravity],
            &listed,
            "Terminal",
        );
        assert_eq!(
            rows(&rows_now),
            [
                ("claude", "claude", Source::Known),
                ("codex", "codex", Source::Known),
                (
                    "claude --dangerously-skip-permissions",
                    "claude --dangerously-skip-permissions",
                    Source::Settings
                ),
                (
                    "claude --model opus",
                    "claude --model opus",
                    Source::Settings
                ),
                ("/opt/bin/aider", "/opt/bin/aider", Source::Settings),
                ("Terminal", "", Source::Terminal),
            ],
            "codex is listed once, and hidden agy not at all"
        );
        // Its mark is the known agent its command starts.
        assert_eq!(
            rows_now
                .iter()
                .map(|choice| choice.agent)
                .collect::<Vec<_>>(),
            [
                Some(Agent::Claude),
                Some(Agent::Codex),
                Some(Agent::Claude),
                Some(Agent::Claude),
                None,
                None
            ]
        );
        assert_eq!(program_of("/opt/bin/aider --yes"), "aider");
        // With nothing installed and nothing of the person's own there is still a terminal.
        assert_eq!(rows(&choices(&[], &Listed::default(), "Terminal")).len(), 1);
    }

    #[test]
    fn an_agent_picked_with_no_program_of_it_installed_is_listed_and_runs_without_a_question() {
        let picked = own(&["codex", "copilot", "codex --yolo"]);
        let rows_now = choices(&[], &picked, "Terminal");
        assert_eq!(
            rows(&rows_now),
            [
                ("codex", "codex", Source::Known),
                ("copilot", "copilot", Source::Known),
                // Flags are still what the file says and the person may not have seen.
                ("codex --yolo", "codex --yolo", Source::Settings),
                ("Terminal", "", Source::Terminal),
            ]
        );
        let nothing = Approved::default();
        let runs: Vec<bool> = rows_now.iter().map(|row| nothing.lets_run(row)).collect();
        assert_eq!(runs, [true, true, false, true]);
    }

    #[test]
    fn with_no_agent_at_all_the_ones_to_pick_from_are_offered() {
        let nothing = Listed::default();
        assert_eq!(
            or_picked_from(Vec::new(), &nothing, true),
            Agent::PICKED_FROM
        );
        // One that is there, or listed, is what the person has; and where the bridge doesn't run
        // there is nothing to fetch them.
        let installed = vec![Agent::Gemini];
        assert_eq!(or_picked_from(installed.clone(), &nothing, true), installed);
        assert!(or_picked_from(Vec::new(), &own(&["aider"]), true).is_empty());
        assert!(or_picked_from(Vec::new(), &nothing, false).is_empty());
        // Each is one the bridge can start, by a name of its own.
        for agent in Agent::PICKED_FROM {
            assert!(agent.bridged().is_some(), "{agent:?}");
        }
    }

    #[test]
    fn one_press_starts_what_was_started_last() {
        let listed = choices(
            &[Agent::Claude, Agent::Codex],
            &own(&["codex --model mini"]),
            "Terminal",
        );
        assert_eq!(default_of(&listed, None), None, "nothing started yet");
        assert_eq!(default_of(&listed, Some("codex --model mini")), Some(2));
        assert_eq!(default_of(&listed, Some("codex")), Some(1));
        // Flags the person typed themselves: the row of the same program.
        assert_eq!(default_of(&listed, Some("claude --model opus")), Some(0));
        assert_eq!(default_of(&listed, Some("aider")), None);
    }

    #[test]
    fn the_menus_x_takes_a_command_off_and_add_agent_puts_one_on() {
        let listed = own(&["aider", "claude --yolo"]);
        // The person's own command goes.
        let off = listed.clone().removed("aider");
        assert_eq!(off, own(&["claude --yolo"]));
        // A known agent's plain command is marked hidden, as it would list again by being
        // installed; its flagged rows stay.
        let off = off.removed("claude");
        assert_eq!(off.commands, ["claude --yolo"]);
        assert_eq!(off.hidden, ["claude"]);
        assert_eq!(rows(&choices(&[Agent::Claude], &off, "T")).len(), 2);
        // Adding a command lists it once, and shows a hidden known agent again.
        let (on, kept) = off.added(" claude ").expect("a command");
        assert_eq!(kept, "claude");
        assert!(on.hidden.is_empty());
        let (again, _) = on.clone().added("claude").expect("a command");
        assert_eq!(again, on, "a command listed already changes nothing");
        let (more, _) = on.clone().added("claude --model opus").expect("a command");
        assert_eq!(
            more.commands,
            ["claude --yolo", "claude", "claude --model opus"]
        );
        assert!(on.clone().added("  ").is_none());
        assert!(on.added("two\nlines").is_none());
    }

    #[test]
    fn a_known_agent_is_installed_when_a_folder_of_the_path_holds_its_program() {
        let path = tempfile::tempdir().expect("a folder");
        let (one, two) = (path.path().join("one"), path.path().join("two"));
        std::fs::create_dir_all(&one).expect("one");
        std::fs::create_dir_all(&two).expect("two");
        std::fs::write(one.join("codex"), "").expect("codex");
        std::fs::write(two.join("cursor-agent"), "").expect("cursor");
        std::fs::create_dir(two.join("claude")).expect("a folder is no program");
        assert_eq!(
            installed_in(&[one, two, path.path().join("gone")]),
            [Agent::Codex, Agent::Cursor]
        );
        assert!(installed_in(&[]).is_empty());
        // The search path is what the shell says it is.
        let path = std::env::join_paths([path.path().join("one")]).expect("a path");
        let path = path.into_string().expect("text");
        let found = Found::of(vec![
            ("KEY".to_owned(), "a=b".to_owned()),
            ("PATH".to_owned(), path),
        ]);
        assert_eq!(found.installed, [Agent::Codex]);
        assert!(Found::of(Vec::new()).installed.is_empty());
    }

    #[test]
    fn a_command_from_the_settings_file_runs_only_once_approved_to_the_letter() {
        let support = tempfile::tempdir().expect("support");
        let listed = choices(&[Agent::Claude], &own(&["aider"]), "Terminal");
        let (claude, aider, terminal) = (&listed[0], &listed[1], &listed[2]);
        let mut approved = Approved::read(support.path());
        assert!(approved.lets_run(claude) && approved.lets_run(terminal));
        assert!(!approved.lets_run(aider));
        approved.approve(support.path(), "aider").expect("kept");
        approved
            .approve(support.path(), "aider")
            .expect("kept once");
        let again = Approved::read(support.path());
        assert_eq!(again, approved);
        assert!(again.lets_run(aider));
        // Another command asks again.
        let changed = Choice {
            command: "aider --yes-always".to_owned(),
            ..aider.clone()
        };
        assert!(!again.lets_run(&changed));
        // A list that does not parse approves nothing.
        std::fs::write(support.path().join(APPROVED_FILE), "{").expect("broken");
        assert!(!Approved::read(support.path()).lets_run(aider));
    }
}
