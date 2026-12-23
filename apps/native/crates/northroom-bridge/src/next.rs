//! What an agent's next conversation opens with, kept in a small file for each agent in the
//! folder the bridge keeps its files in.
//!
//! The model and how hard it thinks (`CARRIED`) are what the person last picked in any of the
//! agent's conversations, on any device: the bridge sets them as it begins a new one, over what
//! the agent's own settings say. Nothing else is carried. The mode is what the agent does
//! without asking, so one picked for a conversation ends with it; and the hardest thinking
//! (`MOST`) is for the conversation it was picked in, as Claude's own program has it.
//!
//! With them is kept what the last conversation opened with, as the agent said it, so the app
//! can show what a new one will be set to before its agent is there to say; and the commands it
//! last said it takes, for the box a session begins in to list. A model or an effort picked in
//! that box (`pick`) is kept as one picked in a conversation is.
//!
//! The file is the app's own: the agent's settings are not written, so its program in a
//! terminal starts as it did.

use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{fs, io};

/// The options carried to the next conversation, by the category the protocol gives each, in
/// the order they are set: which efforts there are depends on the model.
pub const CARRIED: [&str; 2] = [MODEL, EFFORT];
const MODEL: &str = "model";
const EFFORT: &str = "thought_level";
const MODE: &str = "mode";
/// How long keeping waits for another program that keeps at the same time.
const PATIENCE: Duration = Duration::from_millis(250);
/// The effort that is only for the conversation it was picked in.
pub const MOST: &str = "max";
/// The folder the files are in, inside the one the bridge keeps its files in.
const FOLDER: &str = "next";

/// What the person picked, by the option's category.
pub type Picked = BTreeMap<String, String>;

/// What an agent's next conversation opens with.
#[derive(Clone, Debug, PartialEq)]
pub struct Next {
    /// The options and modes the last one opened with, with those picked since, as an agent
    /// gives them in its answer to `session/new`.
    pub opens: Value,
    pub picked: Picked,
    /// The commands the agent last said it takes, as it gives them.
    pub commands: Value,
}

impl Default for Next {
    fn default() -> Self {
        Self {
            opens: json!({ "configOptions": [] }),
            picked: Picked::new(),
            commands: json!([]),
        }
    }
}

/// What is to change of it: the options of each of `categories` are those `said` has, and
/// what was `picked`.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    said: Value,
    categories: Vec<&'static str>,
    picked: Picked,
}

fn options(said: &Value) -> impl Iterator<Item = &Value> {
    let options = said.get("configOptions").and_then(Value::as_array);
    options.into_iter().flatten()
}

fn text<'a>(option: &'a Value, name: &str) -> Option<&'a str> {
    option.get(name).and_then(Value::as_str)
}

/// The option of `category` in what an agent `said`: its id, and the value it has.
fn option_of<'a>(said: &'a Value, category: &str) -> Option<(&'a str, &'a Value)> {
    let option = options(said).find(|option| text(option, "category") == Some(category))?;
    Some((text(option, "id")?, option))
}

/// Whether `option` lists `value`: plainly, or in one of the groups it lists.
fn lists(option: &Value, value: &str) -> bool {
    let listed = option.get("options").and_then(Value::as_array);
    listed
        .into_iter()
        .flatten()
        .any(|one| text(one, "value") == Some(value) || lists(one, value))
}

/// The id of the option of `category` in what the agent `said`, when it is to be set to
/// `value`: it lists that value and has another.
pub fn to_set(said: &Value, category: &str, value: &str) -> Option<String> {
    let (id, option) = option_of(said, category)?;
    let lists = lists(option, value);
    (lists && text(option, "currentValue") != Some(value)).then(|| id.to_owned())
}

/// A new conversation opened as the agent `said`. The options in `apart`, by their ids, were
/// asked for it alone, by the command that started it. `None` when it said nothing of any.
pub fn opened(said: &Value, apart: &[String]) -> Option<Change> {
    if options(said).next().is_none() && !said["modes"].is_object() {
        return None;
    }
    let was_asked = |category: &str| {
        let id = option_of(said, category).map_or(category, |(id, _)| id);
        apart.iter().any(|asked| asked == id)
    };
    Some(Change {
        said: said.clone(),
        categories: [MODEL, EFFORT, MODE]
            .into_iter()
            .filter(|category| !was_asked(category))
            .collect(),
        picked: Picked::new(),
    })
}

/// The person picked a value of option `id`, and the agent `said` what it is set to now: the
/// model and the effort, whichever was picked, since an agent may change one with the other.
/// `None` when nothing of it is carried.
pub fn picked(said: &Value, id: &str, apart: &[String]) -> Option<Change> {
    let carried = |category: &&'static str| {
        let Some((of, option)) = option_of(said, category) else {
            // The model has no such option: none is said to be set, and what was picked for
            // another stays for that one.
            return true;
        };
        let most = *category == EFFORT && text(option, "currentValue") == Some(MOST);
        !most && (of == id || !apart.iter().any(|asked| asked == of))
    };
    let categories: Vec<&'static str> = CARRIED.into_iter().filter(carried).collect();
    let mut picked = Picked::new();
    let mut is_carried = false;
    for category in &categories {
        let Some((of, option)) = option_of(said, category) else {
            continue;
        };
        is_carried |= of == id;
        if let Some(value) = text(option, "currentValue") {
            picked.insert((*category).to_owned(), value.to_owned());
        }
    }
    is_carried.then(|| Change {
        said: said.clone(),
        categories,
        picked,
    })
}

impl Change {
    /// What was picked, for the conversations this bridge begins after.
    pub fn picks(&self) -> &Picked {
        &self.picked
    }
}

impl Next {
    fn take(&mut self, change: &Change) {
        let is_of = |option: &Value| {
            let category = text(option, "category");
            category.is_some_and(|category| change.categories.contains(&category))
        };
        let kept = options(&self.opens).filter(|option| !is_of(option));
        let said = options(&change.said).filter(|option| is_of(option));
        let options: Vec<Value> = kept.chain(said).cloned().collect();
        let modes = match change.categories.contains(&MODE) {
            true => change.said.get("modes"),
            false => self.opens.get("modes"),
        };
        let mut opens = json!({ "configOptions": options });
        if let Some(modes) = modes.filter(|modes| modes.is_object()) {
            opens["modes"] = modes.clone();
        }
        self.opens = opens;
        self.picked.extend(change.picked.clone());
    }

    fn pick(&mut self, id: &str, value: &str) {
        let options = self.opens.get_mut("configOptions");
        let options = options.and_then(Value::as_array_mut);
        let option = options
            .into_iter()
            .flatten()
            .find(|option| text(option, "id") == Some(id));
        let Some(option) = option.filter(|option| lists(option, value)) else {
            return;
        };
        let category = text(option, "category").and_then(|category| {
            CARRIED
                .into_iter()
                .find(|carried| *carried == category && (category, value) != (EFFORT, MOST))
        });
        if let Some(category) = category {
            option["currentValue"] = json!(value);
            self.picked.insert(category.to_owned(), value.to_owned());
        }
    }
}

/// The file kept for `agent`, by its id in the registry; `None` for a name that is no id.
fn file(keeps_in: &Path, agent: &str) -> Option<PathBuf> {
    let plain = |letter: char| letter.is_ascii_alphanumeric() || "-_".contains(letter);
    let named = !agent.is_empty() && agent.chars().all(plain);
    named.then(|| keeps_in.join(FOLDER).join(format!("{agent}.json")))
}

/// What `agent`'s next conversation opens with, as far as is known: nothing before its first,
/// or when the file can't be read.
pub fn read(keeps_in: &Path, agent: &str) -> Next {
    let kept = file(keeps_in, agent).and_then(|file| fs::read(file).ok());
    let kept = kept.and_then(|kept| serde_json::from_slice::<Value>(&kept).ok());
    let Some(kept) = kept else {
        return Next::default();
    };
    let picked = kept.get("picked").and_then(Value::as_object);
    let picked = picked
        .into_iter()
        .flatten()
        .filter_map(|(category, value)| {
            let carried = CARRIED.contains(&category.as_str());
            carried.then_some((category.clone(), value.as_str()?.to_owned()))
        });
    Next {
        picked: picked.collect(),
        opens: kept.get("opens").cloned().unwrap_or_default(),
        commands: kept.get("commands").cloned().unwrap_or(json!([])),
    }
}

/// Keeps `change` for `agent`, over what other conversations kept since.
pub fn keep(keeps_in: &Path, agent: &str, change: &Change) -> io::Result<()> {
    keep_with(keeps_in, agent, |next| next.take(change))
}

/// Keeps the `commands` that `agent` says it takes, in place of those it said before.
pub fn keep_commands(keeps_in: &Path, agent: &str, commands: &Value) -> io::Result<()> {
    keep_with(keeps_in, agent, |next| next.commands = commands.clone())
}

/// The person picked `value` for option `id` of `agent` with no conversation open: its next
/// starts with it. Nothing for an option that is not carried, a value the agent does not list,
/// or the effort that is for one conversation alone (`MOST`).
pub fn pick(keeps_in: &Path, agent: &str, id: &str, value: &str) -> io::Result<()> {
    keep_with(keeps_in, agent, |next| next.pick(id, value))
}

/// Changes what is kept for `agent`. The file is put in place whole: a conversation begun
/// meanwhile reads all of it.
fn keep_with(keeps_in: &Path, agent: &str, change: impl FnOnce(&mut Next)) -> io::Result<()> {
    let Some(file) = file(keeps_in, agent) else {
        return Ok(());
    };
    fs::create_dir_all(keeps_in.join(FOLDER))?;
    // Another conversation's bridge may be keeping its own meanwhile: one at a time, until the
    // lock is dropped at the end.
    let turn = fs::File::create(file.with_extension("lock"))?;
    wait_for(&turn)?;
    let before = read(keeps_in, agent);
    let mut next = before.clone();
    change(&mut next);
    if next == before {
        return Ok(());
    }
    let apart = file.with_extension(std::process::id().to_string());
    let kept = json!({
        "opens": next.opens,
        "picked": next.picked,
        "commands": next.commands,
    });
    // Which models and commands someone has is nobody else's on the computer to read, as what
    // they say is not (`log`).
    let mut writes = fs::OpenOptions::new();
    writes.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut writes, 0o600);
    writes
        .open(&apart)?
        .write_all(kept.to_string().as_bytes())?;
    fs::rename(&apart, file)
}

/// Waits for the lock of `turn` as long as keeping one small file takes and no longer: the app
/// picks on its window's thread, and a bridge that was stopped while it held the lock would
/// stop that too.
fn wait_for(turn: &fs::File) -> io::Result<()> {
    let until = Instant::now() + PATIENCE;
    loop {
        match turn.try_lock() {
            Ok(()) => return Ok(()),
            Err(fs::TryLockError::Error(error)) => return Err(error),
            Err(fs::TryLockError::WouldBlock) if Instant::now() >= until => {
                return Err(io::ErrorKind::TimedOut.into());
            }
            Err(fs::TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn option(id: &str, category: &str, current: &str, values: &[&str]) -> Value {
        let values: Vec<Value> = values
            .iter()
            .map(|value| json!({ "value": value }))
            .collect();
        json!({ "id": id, "category": category, "currentValue": current, "options": values })
    }

    fn said(model: &str, effort: &str, mode: &str) -> Value {
        json!({ "configOptions": [
            option("model", MODEL, model, &["opus", "fable"]),
            option("effort", EFFORT, effort, &["medium", "high", "max"]),
            option("fast", "speed", "off", &["on", "off"]),
            option("mode", MODE, mode, &["auto", "bypass"]),
        ] })
    }

    /// The values the next conversation is said to open with, by category.
    fn opens(next: &Next) -> Vec<(&str, &str)> {
        let named = |option| Some((text(option, "category")?, text(option, "currentValue")?));
        let mut opens: Vec<_> = options(&next.opens).filter_map(named).collect();
        opens.sort_unstable();
        opens
    }

    fn picks(next: &Next) -> Vec<(&str, &str)> {
        let picks = next.picked.iter();
        picks
            .map(|(one, other)| (one.as_str(), other.as_str()))
            .collect()
    }

    #[test]
    fn a_model_and_an_effort_picked_are_carried_and_a_mode_is_not() {
        let folder = tempfile::tempdir().expect("folder");
        let keep = |change: Option<Change>| {
            let change = change.expect("a change");
            keep(folder.path(), "claude-acp", &change).expect("kept");
            read(folder.path(), "claude-acp")
        };
        assert_eq!(read(folder.path(), "claude-acp"), Next::default());
        let next = keep(opened(&said("opus", "medium", "auto"), &[]));
        let usual = [("mode", "auto"), ("model", "opus"), (EFFORT, "medium")];
        assert_eq!(opens(&next), usual);
        assert!(picks(&next).is_empty());

        // Set to skip every question first, then to think harder: only that is carried.
        assert_eq!(picked(&said("opus", "medium", "bypass"), "mode", &[]), None);
        let next = keep(picked(&said("opus", "high", "bypass"), "effort", &[]));
        let harder = [("mode", "auto"), ("model", "opus"), (EFFORT, "high")];
        assert_eq!(opens(&next), harder);
        assert_eq!(picks(&next), [("model", "opus"), (EFFORT, "high")]);

        // The hardest is this conversation's alone, and stays so as the model is changed.
        assert_eq!(picked(&said("opus", "max", "auto"), "effort", &[]), None);
        let next = keep(picked(&said("fable", "max", "auto"), "model", &[]));
        assert_eq!(picks(&next), [("model", "fable"), (EFFORT, "high")]);
        assert_eq!(opens(&next)[1..], [("model", "fable"), (EFFORT, "high")]);

        // Another agent has its own, and a name that is no agent's has none.
        assert_eq!(read(folder.path(), "codex-acp"), Next::default());
        assert_eq!(file(folder.path(), "../claude-acp"), None);
    }

    #[test]
    fn a_pick_with_no_conversation_open_is_what_the_next_starts_with() {
        let kept = tempfile::tempdir().expect("folder");
        let folder = kept.path();
        // Nothing is known of an agent that never opened a conversation.
        pick(folder, "claude", "model", "fable").expect("kept");
        assert_eq!(read(folder, "claude"), Next::default());
        let change = opened(&said("opus", "medium", "auto"), &[]).expect("opened");
        keep(folder, "claude", &change).expect("kept");
        for (id, value) in [
            ("model", "fable"),
            ("effort", "high"),
            // For one conversation alone, not carried, not listed, and no option.
            ("effort", "max"),
            ("mode", "bypass"),
            ("model", "retired"),
            ("speed", "on"),
        ] {
            pick(folder, "claude", id, value).expect("kept");
        }
        let next = read(folder, "claude");
        let set = [("mode", "auto"), ("model", "fable"), (EFFORT, "high")];
        assert_eq!(opens(&next), set);
        assert_eq!(picks(&next), [("model", "fable"), (EFFORT, "high")]);
    }

    #[test]
    fn the_commands_last_said_are_kept_beside_what_was_picked() {
        let kept = tempfile::tempdir().expect("folder");
        let folder = kept.path();
        let change = picked(&said("fable", "high", "auto"), "model", &[]).expect("picked");
        keep(folder, "claude", &change).expect("kept");
        let commands = json!([{ "name": "review", "description": "Review" }]);
        keep_commands(folder, "claude", &json!([{ "name": "old" }])).expect("kept");
        keep_commands(folder, "claude", &commands).expect("kept");
        let next = read(folder, "claude");
        assert_eq!(next.commands, commands);
        assert_eq!(picks(&next), [("model", "fable"), (EFFORT, "high")]);
        keep(folder, "claude", &change).expect("kept");
        assert_eq!(read(folder, "claude").commands, commands);
    }

    #[test]
    fn what_a_command_asked_for_one_conversation_is_not_carried_unless_picked() {
        let asked = ["model".to_owned(), "mode".to_owned()];
        let mut next = Next::default();
        next.take(&opened(&said("opus", "medium", "auto"), &[]).expect("opened"));
        next.take(&opened(&said("fable", "high", "bypass"), &asked).expect("opened"));
        let usual = [("mode", "auto"), ("model", "opus"), (EFFORT, "high")];
        assert_eq!(opens(&next), usual);
        next.take(&picked(&said("fable", "medium", "bypass"), "effort", &asked).expect("picked"));
        assert_eq!(picks(&next), [(EFFORT, "medium")]);
        next.take(&picked(&said("opus", "medium", "bypass"), "model", &asked).expect("picked"));
        assert_eq!(picks(&next), [("model", "opus"), (EFFORT, "medium")]);
    }

    #[test]
    fn a_model_with_no_effort_keeps_the_one_picked_for_the_others() {
        let mut next = Next::default();
        next.take(&picked(&said("opus", "high", "auto"), "effort", &[]).expect("picked"));
        let plain = json!({ "configOptions": [option("model", MODEL, "small", &["small"])] });
        next.take(&picked(&plain, "model", &[]).expect("picked"));
        assert_eq!(opens(&next), [("model", "small")]);
        assert_eq!(picks(&next), [("model", "small"), (EFFORT, "high")]);
    }

    #[test]
    fn an_option_is_set_only_to_another_value_the_agent_lists() {
        let said = said("opus", "medium", "auto");
        assert_eq!(to_set(&said, MODEL, "fable").as_deref(), Some("model"));
        assert_eq!(to_set(&said, MODEL, "opus"), None);
        assert_eq!(to_set(&said, MODEL, "retired"), None);
        assert_eq!(to_set(&json!({}), MODEL, "fable"), None);
    }

    #[test]
    fn modes_given_the_old_way_are_kept_and_a_broken_file_is_none() {
        let folder = tempfile::tempdir().expect("folder");
        let modes = json!({ "currentModeId": "plan", "availableModes": [{ "id": "plan" }] });
        let change = opened(&json!({ "modes": modes }), &[]).expect("opened");
        keep(folder.path(), "gemini", &change).expect("kept");
        assert_eq!(read(folder.path(), "gemini").opens["modes"], modes);
        assert_eq!(opened(&json!({ "sessionId": "one" }), &[]), None);
        let file = file(folder.path(), "gemini").expect("a file");
        fs::write(file, "{").expect("written");
        assert_eq!(read(folder.path(), "gemini"), Next::default());
    }

    #[test]
    fn two_conversations_keeping_at_once_lose_nothing() {
        let kept = tempfile::tempdir().expect("folder");
        let folder = kept.path();
        for _ in 0..20 {
            let _ = fs::remove_dir_all(folder.join(FOLDER));
            let model = picked(
                &said("fable", "medium", "auto"),
                "model",
                &["effort".to_owned()],
            );
            let effort = picked(
                &said("opus", "high", "auto"),
                "effort",
                &["model".to_owned()],
            );
            let changes = [model.expect("a model"), effort.expect("an effort")];
            std::thread::scope(|scope| {
                for change in &changes {
                    scope.spawn(move || keep(folder, "claude", change).expect("kept"));
                }
            });
            let picked = read(folder, "claude").picked;
            assert_eq!(picked.get(MODEL).map(String::as_str), Some("fable"));
            assert_eq!(picked.get(EFFORT).map(String::as_str), Some("high"));
        }
    }

    #[test]
    fn a_value_listed_in_a_group_is_set_as_one_listed_plainly_is() {
        let grouped = json!({ "configOptions": [{
            "id": "model", "category": MODEL, "currentValue": "opus",
            "options": [
                { "group": "new", "name": "New", "options": [{ "value": "opus" }] },
                { "group": "old", "name": "Old", "options": [{ "value": "fable" }] },
            ],
        }] });
        assert_eq!(to_set(&grouped, MODEL, "fable").as_deref(), Some("model"));
        assert_eq!(to_set(&grouped, MODEL, "gone"), None);
        assert_eq!(to_set(&grouped, MODEL, "old"), None);
    }

    #[test]
    fn a_pick_waits_for_no_bridge_that_stopped_while_it_kept_its_own() {
        let folder = tempfile::tempdir().expect("folder");
        keep_commands(folder.path(), "claude", &json!([])).expect("nothing to keep");
        keep_commands(folder.path(), "claude", &json!([{ "name": "a" }])).expect("kept");
        let kept = file(folder.path(), "claude").expect("a file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&kept).expect("there").permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let held = fs::File::open(kept.with_extension("lock")).expect("the lock");
        held.lock().expect("held");
        let late = keep_commands(folder.path(), "claude", &json!([{ "name": "b" }]));
        assert_eq!(
            late.map_err(|error| error.kind()),
            Err(io::ErrorKind::TimedOut)
        );
        drop(held);
        keep_commands(folder.path(), "claude", &json!([{ "name": "b" }])).expect("kept");
    }
}
