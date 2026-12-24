//! What a new session can start with, as one computer tells it to another that shows its drive
//! (ADR-0032). While the window shows that drive, the new-session menu and the box a tab begins
//! a session in offer that computer's agents, models and efforts, and not this one's.

use super::start::{self, Choice, Source};
use crate::strings::{self, key};
use crate::terminal::agent::Agent;
use crate::Relock;
use northroom_bridge::next::{self, Next};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Starts {
    /// The commands its new-session menu lists, in that order. A plain terminal is not among them:
    /// every computer has one.
    pub commands: Vec<String>,
    /// Those whose session is a conversation, which the box begins.
    pub converses: Vec<String>,
    /// What each agent's next conversation opens with, by the agent's id in the registry
    /// (`Next::kept`).
    pub next: BTreeMap<String, Value>,
}

impl Starts {
    /// The rows of its new-session menu.
    pub fn choices(&self, language: &str) -> Vec<Choice> {
        let commands = self.commands.iter();
        let mut rows: Vec<Choice> = commands.map(|command| start::choice_of(command)).collect();
        rows.push(start::terminal(strings::text(
            language,
            key::TERMINAL_SHELL_LABEL,
        )));
        rows
    }

    /// What that computer runs at a plain press, given the command started `last` anywhere: that
    /// one, or its own first agent when it has none by that name.
    pub fn runs(&self, last: &str) -> Option<String> {
        let rows: Vec<Choice> = self
            .commands
            .iter()
            .map(|one| start::choice_of(one))
            .collect();
        let row = start::default_of(&rows, Some(last)).unwrap_or(0);
        rows.into_iter().nth(row).map(|choice| choice.command)
    }

    /// What `agent`'s next conversation there opens with.
    pub fn next_of(&self, agent: Agent) -> Next {
        let kept = agent.bridged().and_then(|name| self.next.get(name));
        kept.map(Next::of).unwrap_or_default()
    }

    /// Has the next conversation of the agent called `agent` start with `option` set to `value`.
    pub fn pick(&mut self, agent: &str, option: &str, value: &str) {
        if let Some(kept) = self.next.get_mut(agent) {
            let mut next = Next::of(kept);
            next.pick(option, value);
            *kept = next.kept();
        }
    }
}

/// What `here` is read from: the agents that are installed, and when each file last changed.
#[derive(PartialEq)]
struct From {
    installed: Vec<Agent>,
    changed: [Option<SystemTime>; 3],
}

impl From {
    fn now(settings: &Path, bridge: &Path, support: &Path) -> Self {
        let changed = |path: PathBuf| path.metadata().and_then(|about| about.modified()).ok();
        Self {
            installed: crate::app().installed_agents.relock().clone(),
            changed: [
                changed(settings.to_owned()),
                changed(next::folder(bridge)),
                changed(start::Approved::file(support)),
            ],
        }
    }
}

/// What a new session of this computer can start with, for those that show its drive. It is
/// wanted several times a second, and read again only once what it is read from has changed.
pub(crate) fn here() -> Arc<Starts> {
    static READ: Mutex<Option<(From, Arc<Starts>)>> = Mutex::new(None);
    let paths = crate::paths::get();
    let from = From::now(&paths.settings_file, &paths.bridge(), &paths.support);
    let mut read = READ.relock();
    if let Some((_, starts)) = read.as_ref().filter(|(then, _)| *then == from) {
        return Arc::clone(starts);
    }
    let starts = Arc::new(read_here(&paths));
    *read = Some((from, Arc::clone(&starts)));
    starts
}

fn read_here(paths: &crate::paths::Paths) -> Starts {
    let approved = start::Approved::read(&paths.support);
    let choices = crate::menus::ffi::own_choices().into_iter();
    let choices: Vec<Choice> = choices
        .filter(|choice| choice.source != Source::Terminal && approved.lets_run(choice))
        .collect();
    let top = crate::places::with_own(|columns| columns.workspace().root().to_owned());
    let top = top.unwrap_or_default();
    let converses =
        |choice: &&Choice| super::bridge::through(&choice.command, &top) != choice.command;
    let agents = choices.iter().filter_map(|choice| choice.agent?.bridged());
    let kept = |agent| {
        (
            String::from(agent),
            next::read(&paths.bridge(), agent).kept(),
        )
    };
    Starts {
        converses: choices
            .iter()
            .filter(converses)
            .map(|choice| choice.command.clone())
            .collect(),
        next: agents.map(kept).collect(),
        commands: choices.into_iter().map(|choice| choice.command).collect(),
    }
}

/// What a new session can start with on the computer whose drive the window shows, when that is
/// another and said so.
pub(crate) fn shown() -> Option<Starts> {
    crate::remote::app::starts(&crate::places::shown()?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn starts() -> Starts {
        let model = json!({ "configOptions": [{ "id": "model", "category": "model",
            "type": "select", "currentValue": "opus", "options": [
                { "value": "opus", "name": "Opus" }, { "value": "fable", "name": "Fable" }] }] });
        let next = Next {
            opens: model,
            ..Next::default()
        };
        Starts {
            commands: vec!["claude".to_owned(), "aider --model local".to_owned()],
            converses: vec!["claude".to_owned()],
            next: BTreeMap::from([("claude-acp".to_owned(), next.kept())]),
        }
    }

    #[test]
    fn a_new_session_there_starts_with_what_that_computer_has() {
        let starts = starts();
        let rows: Vec<(String, Source)> = starts
            .choices("en")
            .into_iter()
            .map(|choice| (choice.command, choice.source))
            .collect();
        assert_eq!(
            rows,
            [
                ("claude".to_owned(), Source::Known),
                ("aider --model local".to_owned(), Source::Settings),
                (String::new(), Source::Terminal),
            ]
        );
        assert_eq!(starts.runs("aider").as_deref(), Some("aider --model local"));
        // Codex is on this computer alone.
        assert_eq!(starts.runs("codex").as_deref(), Some("claude"));
        assert_eq!(Starts::default().runs("codex"), None);
    }

    #[test]
    fn a_model_picked_for_a_session_there_is_what_its_next_starts_with() {
        let mut starts = starts();
        let set = |starts: &Starts| {
            let next = starts.next_of(Agent::Claude);
            next.opens["configOptions"][0]["currentValue"].clone()
        };
        assert_eq!(set(&starts), "opus");
        starts.pick("claude-acp", "model", "fable");
        assert_eq!(set(&starts), "fable");
        starts.pick("claude-acp", "model", "retired");
        assert_eq!(set(&starts), "fable");
        starts.pick("codex-acp", "model", "fable");
        assert_eq!(starts.next_of(Agent::Codex), Next::default());
    }
}
