//! What a new session can start with (ADR-0005): the agents Northroom knows that are installed
//! on this computer, the person's own from the settings file, and a plain terminal.
//!
//! The settings file's `agents` key lists the person's own, each a name and the command it
//! runs, flags included. One named as a known agent replaces that agent's row, which is how its
//! flags are set; any other adds a row, which is how a new agent is used the day it ships. One
//! marked `hidden` takes a known agent's row off the menu:
//!
//! ```json
//! "agents": [
//!   { "name": "Claude Code", "command": "claude --dangerously-skip-permissions" },
//!   { "name": "Aider", "command": "aider" },
//!   { "name": "Antigravity", "hidden": true }
//! ]
//! ```
//!
//! The menu writes the key too: its X on a row takes the row off (`removed`), and Add Agent
//! adds a row from the command typed (`added`).
//!
//! The person or their agent edits that file (ADR-0014), so a command in it may be one the
//! person never saw. It runs only once they have approved it (`Approved`): the first start of
//! a command from the file asks, naming the command, and each later one runs.
//!
//! A later version that takes more about a row adds a key to its object; an entry is read by
//! the keys it has, so a file written for this version still reads.

use crate::terminal::agent::Agent;
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};

/// The settings file's key for the person's own agents.
pub const AGENTS: &str = "agents";
/// The longest name and command taken from the settings file, in characters.
const NAME_MAX_CHARS: usize = 60;
const COMMAND_MAX_CHARS: usize = 400;
/// The file in the app's own folder that keeps the approved commands.
const APPROVED_FILE: &str = "approved-commands.json";

/// One of the person's own agents, as the settings file gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Custom {
    pub name: String,
    pub command: String,
}

/// One line a person could have typed: something, no control characters, at most `most` long.
fn typeable(text: &str, most: usize) -> Option<String> {
    let line = text.trim();
    let sound =
        !line.is_empty() && line.chars().count() <= most && !line.chars().any(char::is_control);
    sound.then(|| line.to_owned())
}

/// The person's own agents in `settings` (`AGENTS`), in their order. An entry that is not a
/// name and a command, each one line of a sensible length, is passed over, and so is a second
/// entry under a name already taken.
pub fn customs(settings: &Map<String, Value>) -> Vec<Custom> {
    let listed = settings.get(AGENTS).and_then(Value::as_array);
    let mut customs: Vec<Custom> = Vec::new();
    for entry in listed.into_iter().flatten() {
        if entry.get("hidden").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let read = |key: &str, most: usize| typeable(entry.get(key)?.as_str()?, most);
        let (Some(name), Some(command)) = (
            read("name", NAME_MAX_CHARS),
            read("command", COMMAND_MAX_CHARS),
        ) else {
            continue;
        };
        if !customs.iter().any(|taken| same_name(&taken.name, &name)) {
            customs.push(Custom { name, command });
        }
    }
    customs
}

fn same_name(left: &str, right: &str) -> bool {
    left.eq_ignore_ascii_case(right)
}

/// The entry's name, when it has one.
fn name_in(entry: &Value) -> Option<&str> {
    entry.get("name")?.as_str().map(str::trim)
}

/// The known agents `settings` takes off the menu: those with an entry of their name marked
/// `hidden`.
pub fn hidden(settings: &Map<String, Value>) -> Vec<Agent> {
    let listed = settings.get(AGENTS).and_then(Value::as_array);
    let marked: Vec<&str> = listed
        .into_iter()
        .flatten()
        .filter(|entry| entry.get("hidden").and_then(Value::as_bool) == Some(true))
        .filter_map(name_in)
        .collect();
    Agent::ALL
        .into_iter()
        .filter(|agent| marked.iter().any(|name| same_name(name, agent.label())))
        .collect()
}

/// The known agent called `name`.
fn known_named(name: &str) -> Option<Agent> {
    Agent::ALL
        .into_iter()
        .find(|agent| same_name(name, agent.label()))
}

/// The `agents` key's entries, `listed`, once the row called `name` is off the menu: every
/// entry of that name goes, and a known agent's name is then marked `hidden`, since the agent
/// would list again by being installed. Other entries are kept as written.
pub fn removed(listed: &[Value], name: &str) -> Vec<Value> {
    let mut kept: Vec<Value> = listed
        .iter()
        .filter(|entry| !name_in(entry).is_some_and(|their| same_name(their, name)))
        .cloned()
        .collect();
    if let Some(agent) = known_named(name) {
        kept.push(serde_json::json!({ "name": agent.label(), "hidden": true }));
    }
    kept
}

/// The `agents` key's entries, `listed`, with a row that runs `command`, typed by the person,
/// and that row's name: a known agent's name when the command starts one, so it replaces that
/// agent's row (and shows it again if it was taken off), else the program's own name. `None`
/// for a command that is not one line of a sensible length.
pub fn added(listed: &[Value], command: &str) -> Option<(Vec<Value>, String)> {
    let command = typeable(command, COMMAND_MAX_CHARS)?;
    let program = command.split_whitespace().next()?;
    let name = match agent_of(&command) {
        Some(agent) => agent.label().to_owned(),
        None => program
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(program)
            .to_owned(),
    };
    let mut kept: Vec<Value> = listed
        .iter()
        .filter(|entry| !name_in(entry).is_some_and(|their| same_name(their, &name)))
        .cloned()
        .collect();
    kept.push(serde_json::json!({ "name": name, "command": command }));
    Some((kept, name))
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
    Agent::ALL
        .into_iter()
        .find(|agent| agent.programs().contains(&program))
}

/// What a new session can start with: each of `installed` (a known agent, replaced by the
/// person's own entry of its name), then the person's other entries, then a plain terminal
/// called `terminal`.
pub fn choices(installed: &[Agent], customs: &[Custom], terminal: &str) -> Vec<Choice> {
    let own = |custom: &Custom| Choice {
        name: custom.name.clone(),
        command: custom.command.clone(),
        agent: agent_of(&custom.command),
        source: Source::Settings,
    };
    let replacing = |agent: Agent| {
        customs
            .iter()
            .find(|custom| same_name(&custom.name, agent.label()))
    };
    let known = installed.iter().map(|&agent| match replacing(agent) {
        Some(custom) => own(custom),
        None => Choice {
            name: agent.label().to_owned(),
            command: agent.programs()[0].to_owned(),
            agent: Some(agent),
            source: Source::Known,
        },
    });
    let others = customs
        .iter()
        .filter(|custom| {
            !installed
                .iter()
                .any(|agent| same_name(&custom.name, agent.label()))
        })
        .map(own);
    known
        .chain(others)
        .chain(std::iter::once(Choice {
            name: terminal.to_owned(),
            command: String::new(),
            agent: None,
            source: Source::Terminal,
        }))
        .collect()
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

    fn settings(agents: Value) -> Map<String, Value> {
        json!({ "agents": agents })
            .as_object()
            .expect("an object")
            .clone()
    }

    fn rows(choices: &[Choice]) -> Vec<(&str, &str, Source)> {
        choices
            .iter()
            .map(|choice| (choice.name.as_str(), choice.command.as_str(), choice.source))
            .collect()
    }

    #[test]
    fn the_persons_own_agents_are_read_and_a_broken_entry_is_passed_over() {
        let read = customs(&settings(json!([
            { "name": " Aider ", "command": "aider --model local" },
            { "name": "No command" },
            { "name": "Two\nlines", "command": "x" },
            { "name": "Control", "command": "x\u{1b}[2J" },
            "not an object",
            { "name": "aider", "command": "second of the name" },
            { "name": "Later key", "command": "amp", "mark": "amp" },
        ])));
        assert_eq!(
            read,
            [
                Custom {
                    name: "Aider".to_owned(),
                    command: "aider --model local".to_owned()
                },
                Custom {
                    name: "Later key".to_owned(),
                    command: "amp".to_owned()
                },
            ]
        );
        // No key, or a key that is not a list, is no agents of the person's own.
        assert!(customs(&Map::new()).is_empty());
        assert!(customs(&settings(json!("claude"))).is_empty());
    }

    #[test]
    fn installed_agents_come_first_the_persons_own_replace_or_follow_and_a_terminal_ends() {
        let own = customs(&settings(json!([
            { "name": "claude code", "command": "claude --dangerously-skip-permissions" },
            { "name": "Codex (fast)", "command": "codex --model mini" },
            { "name": "Aider", "command": "aider" },
        ])));
        let listed = choices(&[Agent::Claude, Agent::Codex], &own, "Terminal");
        assert_eq!(
            rows(&listed),
            [
                (
                    "claude code",
                    "claude --dangerously-skip-permissions",
                    Source::Settings
                ),
                ("Codex", "codex", Source::Known),
                ("Codex (fast)", "codex --model mini", Source::Settings),
                ("Aider", "aider", Source::Settings),
                ("Terminal", "", Source::Terminal),
            ]
        );
        // Its mark is the known agent its command starts, whatever it is called.
        assert_eq!(
            listed.iter().map(|choice| choice.agent).collect::<Vec<_>>(),
            [
                Some(Agent::Claude),
                Some(Agent::Codex),
                Some(Agent::Codex),
                None,
                None
            ]
        );
        // With nothing installed and nothing of the person's own there is still a terminal.
        assert_eq!(rows(&choices(&[], &[], "Terminal")).len(), 1);
    }

    #[test]
    fn one_press_starts_what_was_started_last() {
        let listed = choices(
            &[Agent::Claude, Agent::Codex],
            &[Custom {
                name: "Codex (fast)".to_owned(),
                command: "codex --model mini".to_owned(),
            }],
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
    fn the_menus_x_takes_a_row_off_and_add_agent_puts_one_on() {
        let listed = vec![
            json!({ "name": "aider", "command": "aider", "theme": "kept" }),
            json!({ "name": "Claude Code", "command": "claude --yolo" }),
            json!({ "name": "Codex (fast)", "command": "codex -m mini" }),
        ];
        // The person's own row goes, and so does its entry.
        let off = removed(&listed, "Aider");
        assert_eq!(off, listed[1..]);
        // A known agent is marked hidden, as it would list again by being installed.
        let off = removed(&off, "Antigravity");
        let settings = json!({ "agents": off })
            .as_object()
            .expect("an object")
            .clone();
        assert_eq!(hidden(&settings), [Agent::Antigravity]);
        assert_eq!(
            customs(&settings).len(),
            2,
            "a hidden mark is no row of its own"
        );
        let off = removed(&off, "claude code");
        assert_eq!(
            off.last(),
            Some(&json!({ "name": "Claude Code", "hidden": true }))
        );
        // A typed command that starts a known agent takes its name and shows it again.
        let (on, name) = added(&off, " agy --flag ").expect("a command");
        assert_eq!(name, "Antigravity");
        assert_eq!(
            on.last(),
            Some(&json!({ "name": "Antigravity", "command": "agy --flag" }))
        );
        let settings = json!({ "agents": on.clone() })
            .as_object()
            .expect("an object")
            .clone();
        assert_eq!(hidden(&settings), [Agent::Claude]);
        // Any other is named by its program.
        let (_, name) = added(&on, "/opt/bin/goose session").expect("a command");
        assert_eq!(name, "goose");
        assert!(added(&on, "  ").is_none());
        assert!(added(&on, "two\nlines").is_none());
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
    }

    #[test]
    fn a_command_from_the_settings_file_runs_only_once_approved_to_the_letter() {
        let support = tempfile::tempdir().expect("support");
        let listed = choices(
            &[Agent::Claude],
            &[Custom {
                name: "Aider".to_owned(),
                command: "aider".to_owned(),
            }],
            "Terminal",
        );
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
        // The same name with another command asks again.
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
