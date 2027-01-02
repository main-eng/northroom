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
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, io};

/// The options carried to the next conversation, by the category the protocol gives each, in
/// the order they are set: which efforts there are depends on the model.
pub const CARRIED: [&str; 2] = [MODEL, EFFORT];
const MODEL: &str = "model";
const EFFORT: &str = "thought_level";
const MODE: &str = "mode";
/// How long keeping something waits for another program that keeps at the same time.
const PATIENCE: Duration = Duration::from_millis(250);
/// The largest file read: many times what the longest lists of models and commands take.
const LARGEST: u64 = 16 * 1024 * 1024;
/// The efforts that are only for the conversation they were picked in: the most a model thinks,
/// and Codex's step past it, which hands parts of the work to more agents.
pub const MOST: [&str; 2] = ["max", "ultra"];
/// The folder the files are in, inside the one the bridge keeps its files in.
const FOLDER: &str = "next";
/// What a note's name ends in (`note`).
const NOTE: &str = "note";

/// The free models of OpenCode's whose providers keep nothing of what they are sent and train on
/// none of it, as its own page says (opencode.ai/docs/zen, read 2026-12-24), the one to begin with
/// first. The others learn from it while they are free, the one it begins with among them.
const KEEP_NOTHING: [&str; 2] = [
    "opencode/deepseek-v4.1-flash-free",
    "opencode/hy4-flash-free",
];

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
        let is_kept = text(option, "currentValue").is_none_or(|value| lasts(category, value));
        is_kept && (of == id || !apart.iter().any(|asked| asked == of))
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

/// Whether `value`, picked for a carried option of this `category`, outlasts its conversation.
fn lasts(category: &str, value: &str) -> bool {
    category != EFFORT || !MOST.contains(&value)
}

impl Change {
    /// What was picked, for the conversations this bridge begins after.
    pub fn picks(&self) -> &Picked {
        &self.picked
    }
}

impl Next {
    /// As it was `kept`, in the agent's file or on the computer that has it.
    pub fn of(kept: &Value) -> Self {
        let picked = kept.get("picked").and_then(Value::as_object);
        let picked = picked
            .into_iter()
            .flatten()
            .filter_map(|(category, value)| {
                let value = value.as_str()?;
                let is_carried = CARRIED.contains(&category.as_str()) && lasts(category, value);
                is_carried.then(|| (category.clone(), value.to_owned()))
            });
        Self {
            picked: picked.collect(),
            opens: kept.get("opens").cloned().unwrap_or_default(),
            commands: kept.get("commands").cloned().unwrap_or(json!([])),
        }
    }

    pub fn kept(&self) -> Value {
        json!({
            "opens": self.opens,
            "picked": self.picked,
            "commands": self.commands,
        })
    }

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

    /// Whether it begins with a model that is free because it learns from what it is sent: one of
    /// OpenCode's, which a person with no account of theirs begins with.
    pub fn learns(&self) -> bool {
        let model =
            option_of(&self.opens, MODEL).and_then(|(_, model)| text(model, "currentValue"));
        model.is_some_and(|model| {
            let is_free = model == "opencode/big-pickle"
                || (model.starts_with("opencode/") && model.ends_with("-free"));
            is_free && !KEEP_NOTHING.contains(&model)
        })
    }

    /// As the function of this name.
    pub fn pick(&mut self, id: &str, value: &str) {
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
                .find(|carried| *carried == category && lasts(category, value))
        });
        if let Some(category) = category {
            option["currentValue"] = json!(value);
            self.picked.insert(category.to_owned(), value.to_owned());
        }
    }
}

/// The folder the files are kept in.
pub fn folder(keeps_in: &Path) -> PathBuf {
    keeps_in.join(FOLDER)
}

/// The file kept for `agent`, by its id in the registry; `None` for a name that is no id.
fn file(keeps_in: &Path, agent: &str) -> Option<PathBuf> {
    let plain = |letter: char| letter.is_ascii_alphanumeric() || "-_".contains(letter);
    let named = !agent.is_empty() && agent.chars().all(plain);
    named.then(|| folder(keeps_in).join(format!("{agent}.json")))
}

/// What `agent`'s next conversation opens with, as far as is known: nothing before its first,
/// or when the file can't be read. What is noted beside the file is in it.
pub fn read(keeps_in: &Path, agent: &str) -> Next {
    let Some(file) = file(keeps_in, agent) else {
        return Next::default();
    };
    // Notes put in the file while both are read would go over what came after them.
    const TRIES: usize = 10;
    let mut next = Next::default();
    let mut notes = notes(&file);
    for _ in 0..TRIES {
        let noted: Vec<News> = notes.iter().filter_map(|note| News::noted(note)).collect();
        let kept = held(&file).ok().flatten();
        next = kept.as_ref().map(Next::of).unwrap_or_default();
        noted.iter().for_each(|news| news.change(&mut next));
        let now = self::notes(&file);
        if now == notes {
            break;
        }
        notes = now;
    }
    next
}

/// What `file` holds; `None` when there is no such file. It is asked for on the window's
/// thread, so only a plain file of a size it could have is opened: a pipe would be waited for.
fn held(file: &Path) -> io::Result<Option<Value>> {
    let about = match fs::metadata(file) {
        Ok(about) => about,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if !about.is_file() || about.len() > LARGEST {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let kept = serde_json::from_slice(&fs::read(file)?);
    kept.map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

/// Keeps `change` for `agent`, over what other conversations kept since.
pub fn keep(keeps_in: &Path, agent: &str, change: &Change) -> io::Result<()> {
    tell(keeps_in, agent, &News::Said(change.clone()))
}

/// Keeps the `commands` that `agent` says it takes, in place of those it said before.
pub fn keep_commands(keeps_in: &Path, agent: &str, commands: &Value) -> io::Result<()> {
    tell(keeps_in, agent, &News::Commands(commands.clone()))
}

/// The person picked `value` for option `id` of `agent` with no conversation open: its next
/// starts with it. Nothing for an option that is not carried, a value the agent does not list,
/// or an effort that is for one conversation alone (`MOST`).
pub fn pick(keeps_in: &Path, agent: &str, id: &str, value: &str) -> io::Result<()> {
    tell(
        keeps_in,
        agent,
        &News::Pick(id.to_owned(), value.to_owned()),
    )
}

/// Has `agent`'s next conversation begin with a model that keeps nothing (`KEEP_NOTHING`) where it
/// would begin with a free one that `learns`, and the person picked none.
pub fn spare(keeps_in: &Path, agent: &str) -> io::Result<()> {
    let next = read(keeps_in, agent);
    if next.picked.contains_key(MODEL) || !next.learns() {
        return Ok(());
    }
    let model = option_of(&next.opens, MODEL).and_then(|(id, model)| {
        let kept = KEEP_NOTHING.into_iter().find(|kept| lists(model, kept))?;
        Some((id, kept))
    });
    model.map_or(Ok(()), |(id, kept)| pick(keeps_in, agent, id, kept))
}

/// Something to keep.
enum News {
    Said(Change),
    Commands(Value),
    /// An option's id and the value picked for it.
    Pick(String, String),
}

impl News {
    fn change(&self, next: &mut Next) {
        match self {
            Self::Said(change) => next.take(change),
            Self::Commands(commands) => next.commands = commands.clone(),
            Self::Pick(id, value) => next.pick(id, value),
        }
    }

    fn written(&self) -> Value {
        match self {
            Self::Said(change) => json!({
                "said": change.said,
                "categories": change.categories,
                "picked": change.picked,
            }),
            Self::Commands(commands) => json!({ "commands": commands }),
            Self::Pick(id, value) => json!({ "id": id, "value": value }),
        }
    }

    /// What `note` holds; `None` when it says nothing, or is there no more.
    fn noted(note: &Path) -> Option<Self> {
        let written = held(note).ok()??;
        if let Some(commands) = written.get("commands") {
            return Some(Self::Commands(commands.clone()));
        }
        if let Some(said) = written.get("said") {
            let named = written.get("categories")?.as_array()?;
            let categories = [MODEL, EFFORT, MODE].into_iter();
            return Some(Self::Said(Change {
                said: said.clone(),
                categories: categories
                    .filter(|category| named.iter().any(|name| name == category))
                    .collect(),
                picked: Next::of(&written).picked,
            }));
        }
        let word = |name| text(&written, name).map(str::to_owned);
        Some(Self::Pick(word("id")?, word("value")?))
    }
}

/// The notes beside `file`, in the order they came.
fn notes(file: &Path) -> Vec<PathBuf> {
    let Some((folder, agent)) = file.parent().zip(file.file_stem()) else {
        return Vec::new();
    };
    let starts = format!("{}.", agent.to_string_lossy());
    let is_note = |path: &PathBuf| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        name.starts_with(&starts) && path.extension().is_some_and(|end| end == NOTE)
    };
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    let mut notes: Vec<PathBuf> = entries.map(|entry| entry.path()).filter(is_note).collect();
    notes.sort();
    notes
}

/// The note beside `file` for something said now: after every note there is.
fn note_now(file: &Path) -> PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    let (now, count) = (
        now.unwrap_or_default().as_nanos(),
        COUNT.fetch_add(1, Ordering::Relaxed),
    );
    let name = format!("{now:020}-{count:010}-{}.{NOTE}", std::process::id());
    file.with_extension(name)
}

/// Keeps `news` for `agent`.
///
/// The app picks on its window's thread, and a bridge passes on what is said on the one that
/// calls this. A bridge stopped while it held the lock would stop both, so what waits longer
/// than keeping one small file takes is noted beside the file, where every program reads it.
fn tell(keeps_in: &Path, agent: &str, news: &News) -> io::Result<()> {
    let Some(file) = file(keeps_in, agent) else {
        return Ok(());
    };
    // Notes are there because the lock is held for long: it is not waited for again.
    let patience = match notes(&file).is_empty() {
        true => PATIENCE,
        false => Duration::ZERO,
    };
    let note = note_now(&file);
    match keep_with(&file, patience, &note, news) {
        // For `read`, and for whoever next has the lock to put in the file.
        Err(error) if error.kind() == io::ErrorKind::TimedOut => {
            write_whole(&note, &news.written())
        }
        kept => kept,
    }
}

/// Puts `news` in `file`. It is put in place whole: a conversation begun meanwhile
/// reads all of it. What was noted beside it goes in with it, each in its turn: `news` is as old
/// as `note`, and more may have been noted while this program was stopped. `TimedOut` when others
/// hold the lock for longer than `patience`.
fn keep_with(file: &Path, patience: Duration, note: &Path, news: &News) -> io::Result<()> {
    file.parent().map_or(Ok(()), fs::create_dir_all)?;
    // Another conversation's bridge may be keeping its own meanwhile: one at a time, until the
    // lock is dropped at the end.
    let turn = file.with_extension("lock");
    if fs::metadata(&turn).is_ok_and(|about| !about.is_file()) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let turn = fs::File::create(turn)?;
    lock_soon(&turn, patience)?;
    let before = match held(file) {
        Ok(kept) => kept.as_ref().map(Next::of).unwrap_or_default(),
        // Words that say nothing would never be read again: they are set aside, for a person to
        // look at, and what is kept begins anew.
        Err(error) if error.kind() == io::ErrorKind::InvalidData => {
            fs::rename(file, file.with_extension("damaged"))?;
            Next::default()
        }
        // One that can't be read now may be the next time, and is not written over.
        Err(error) => return Err(error),
    };
    let notes = notes(file);
    let mut next = before.clone();
    let (earlier, later) = notes.split_at(notes.partition_point(|other| other.as_path() < note));
    let put_in = |notes: &[PathBuf], next: &mut Next| {
        let noted = notes.iter().filter_map(|note| News::noted(note));
        noted.for_each(|noted| noted.change(next));
    };
    put_in(earlier, &mut next);
    news.change(&mut next);
    put_in(later, &mut next);
    if next != before {
        let kept = next.kept();
        write_whole(file, &kept)?;
    }
    // The first first: one left by a program that ended here is then followed by all that came
    // after it, and going in again changes nothing.
    notes.iter().try_for_each(fs::remove_file)
}

/// Puts `written` in `file`, whole or not at all.
fn write_whole(file: &Path, written: &Value) -> io::Result<()> {
    let apart = file.with_extension(std::process::id().to_string());
    // Which models and commands someone has is nobody else's on the computer to read, as what
    // they say is not (`log`). One left by a write that was cut short is not written into.
    let _ = fs::remove_file(&apart);
    let mut writes = fs::OpenOptions::new();
    writes.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut writes, 0o600);
    writes
        .open(&apart)?
        .write_all(written.to_string().as_bytes())?;
    fs::rename(&apart, file)
}

/// Locks `turn`, or gives up after `patience` (`TimedOut`).
fn lock_soon(turn: &fs::File, patience: Duration) -> io::Result<()> {
    let until = Instant::now() + patience;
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
            option("effort", EFFORT, effort, &["medium", "high", "max", "ultra"]),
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
    fn a_free_model_that_learns_gives_way_to_one_that_keeps_nothing_unless_it_was_picked() {
        let kept = tempfile::tempdir().expect("folder");
        let opens = |current: &str, listed: &[&str]| {
            let listed: Vec<Value> = listed
                .iter()
                .map(|value| json!({ "value": value }))
                .collect();
            let said = json!({ "configOptions": [{ "id": "model", "category": "model",
                "currentValue": current, "options": listed }] });
            opened(&said, &[]).expect("a change")
        };
        let begins = |agent: &str| read(kept.path(), agent).picked.get(MODEL).cloned();
        let (learns, other) = ("opencode/big-pickle", "opencode/iceman-free");
        let [first, second] = KEEP_NOTHING;
        for (agent, current, listed, then) in [
            ("one", learns, vec![learns, second, first], Some(first)),
            ("two", other, vec![learns, second, other], Some(second)),
            // None that keeps nothing is there, one is what it begins with, and a model of an
            // account of theirs: each is left as it is.
            ("three", learns, vec![learns, other], None),
            ("four", second, vec![first, second], None),
            (
                "five",
                "anthropic/claude",
                vec!["anthropic/claude", first],
                None,
            ),
        ] {
            keep(kept.path(), agent, &opens(current, &listed)).expect("kept");
            spare(kept.path(), agent).expect("kept");
            assert_eq!(begins(agent).as_deref(), then, "{agent}");
        }
        assert!(read(kept.path(), "three").learns() && !read(kept.path(), "one").learns());
        // The person's own pick stands.
        pick(kept.path(), "three", "model", learns).expect("kept");
        keep(kept.path(), "three", &opens(learns, &[learns, first])).expect("kept");
        spare(kept.path(), "three").expect("kept");
        assert_eq!(begins("three").as_deref(), Some(learns));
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
        for most in MOST {
            assert_eq!(picked(&said("opus", most, "auto"), "effort", &[]), None);
        }
        let next = keep(picked(&said("fable", "max", "auto"), "model", &[]));
        assert_eq!(picks(&next), [("model", "fable"), (EFFORT, "high")]);
        // One kept by a version that carried it is not carried on.
        let older = json!({ "picked": { MODEL: "fable", EFFORT: "ultra" } });
        assert_eq!(picks(&Next::of(&older)), [("model", "fable")]);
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
            ("effort", "ultra"),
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

    /// The lock of the file kept for "claude", held as by a bridge that was stopped there. It is
    /// unlocked, not only closed: a program another test is just starting holds it too until it
    /// runs.
    fn hold(folder: &Path) -> fs::File {
        let file = file(folder, "claude").expect("a file");
        let held = fs::File::open(file.with_extension("lock")).expect("the lock");
        held.lock().expect("held");
        held
    }

    #[test]
    fn nothing_waits_for_a_bridge_that_holds_the_lock_and_nothing_is_lost() {
        let kept = tempfile::tempdir().expect("folder");
        let folder = kept.path();
        let change = opened(&said("opus", "medium", "auto"), &[]).expect("opened");
        keep(folder, "claude", &change).expect("kept");
        let held = hold(folder);
        let commands = json!([{ "name": "review" }]);
        let effort = picked(
            &said("opus", "high", "auto"),
            "effort",
            &["model".to_owned()],
        );
        let (to, takes) = (folder.to_owned(), commands.clone());
        soon(move || {
            keep(&to, "claude", &effort.expect("an effort")).expect("taken");
            keep_commands(&to, "claude", &takes).expect("taken");
            pick(&to, "claude", "model", "opus").expect("taken");
            pick(&to, "claude", "model", "fable").expect("taken");
            pick(&to, "claude", "model", "one it does not list").expect("taken");
        });
        // Every program reads it, this one gone or not, and the next to have the lock puts it in.
        let is_kept = |next: &Next, commands: &Value| {
            assert_eq!(picks(next), [("model", "fable"), (EFFORT, "high")]);
            assert_eq!(next.commands, *commands);
        };
        is_kept(&read(folder, "claude"), &commands);
        let file = file(folder, "claude").expect("a file");
        assert_eq!(notes(&file).len(), 5);
        held.unlock().expect("let go");
        let commands = json!([{ "name": "compact" }]);
        keep_commands(folder, "claude", &commands).expect("kept");
        assert_eq!(notes(&file), [] as [PathBuf; 0]);
        let written = super::held(&file).expect("read").expect("there");
        is_kept(&Next::of(&written), &commands);
    }

    /// The first program was stopped before it had put in what it was to keep.
    #[test]
    fn what_was_picked_last_stays_when_an_earlier_pick_is_kept_after_it() {
        let kept = tempfile::tempdir().expect("folder");
        let folder = kept.path();
        let change = opened(&said("opus", "medium", "auto"), &[]).expect("opened");
        keep(folder, "claude", &change).expect("kept");
        let file = file(folder, "claude").expect("a file");
        let pick_of = |model: &str| News::Pick("model".to_owned(), model.to_owned());
        let earlier = note_now(&file);
        let held = hold(folder);
        pick(folder, "claude", "model", "fable").expect("noted");
        held.unlock().expect("let go");
        keep_with(&file, PATIENCE, &earlier, &pick_of("opus")).expect("kept");
        assert_eq!(picks(&read(folder, "claude")), [("model", "fable")]);
        assert_eq!(notes(&file), [] as [PathBuf; 0]);
        // One picked after what was noted takes its place.
        let held = hold(folder);
        pick(folder, "claude", "model", "fable").expect("noted");
        held.unlock().expect("let go");
        pick(folder, "claude", "model", "opus").expect("kept");
        assert_eq!(picks(&read(folder, "claude")), [("model", "opus")]);
    }

    /// Notes put in the file as it is read are not taken for newer than what it has.
    #[test]
    fn what_is_read_while_notes_are_put_in_is_never_older_than_what_was_read_before() {
        let kept = tempfile::tempdir().expect("folder");
        let folder = kept.path();
        let change = opened(&said("opus", "medium", "auto"), &[]).expect("opened");
        keep(folder, "claude", &change).expect("kept");
        let file = file(folder, "claude").expect("a file");
        let count = |next: &Next| next.commands[0]["name"].as_u64().unwrap_or_default();
        std::thread::scope(|scope| {
            let writes = scope.spawn(|| {
                for number in 1..=300_u64 {
                    let news = News::Commands(json!([{ "name": number }]));
                    match number % 3 {
                        0 => tell(folder, "claude", &news).expect("kept"),
                        _ => write_whole(&note_now(&file), &news.written()).expect("noted"),
                    }
                }
            });
            let mut last = 0;
            while !writes.is_finished() {
                let now = count(&read(folder, "claude"));
                assert!(now >= last, "{now} after {last}");
                last = now;
            }
        });
        assert_eq!(count(&read(folder, "claude")), 300);
    }

    #[test]
    #[cfg(unix)]
    fn what_is_kept_is_for_the_person_alone_whatever_was_left_there() {
        use std::os::unix::fs::PermissionsExt;
        let kept = tempfile::tempdir().expect("folder");
        let file = file(kept.path(), "claude").expect("a file");
        fs::create_dir_all(kept.path().join(FOLDER)).expect("the folder");
        let theirs = kept.path().join("theirs");
        fs::write(&theirs, "theirs").expect("written");
        let apart = file.with_extension(std::process::id().to_string());
        std::os::unix::fs::symlink(&theirs, apart).expect("a link");
        keep_commands(kept.path(), "claude", &json!([{ "name": "a" }])).expect("kept");
        assert_eq!(fs::read_to_string(theirs).expect("read"), "theirs");
        let mode = fs::symlink_metadata(&file)
            .expect("there")
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }

    fn with_picks() -> (tempfile::TempDir, PathBuf) {
        let folder = tempfile::tempdir().expect("folder");
        let change = picked(&said("fable", "high", "auto"), "model", &[]).expect("picked");
        keep(folder.path(), "claude", &change).expect("kept");
        let file = file(folder.path(), "claude").expect("a file");
        (folder, file)
    }

    #[test]
    fn a_damaged_file_is_set_aside_and_not_lost() {
        let (folder, file) = with_picks();
        let whole = fs::read_to_string(&file).expect("read");
        let damaged = whole.strip_suffix('}').expect("an object");
        fs::write(&file, damaged).expect("damaged");
        let commands = json!([{ "name": "review" }]);
        keep_commands(folder.path(), "claude", &commands).expect("kept");
        assert_eq!(read(folder.path(), "claude").commands, commands);
        let aside = fs::read_to_string(file.with_extension("damaged"));
        assert_eq!(aside.expect("set aside"), damaged);
    }

    #[test]
    #[cfg(unix)]
    fn a_file_that_cannot_be_read_now_keeps_what_was_picked() {
        use std::os::unix::fs::PermissionsExt;
        let (folder, file) = with_picks();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).expect("closed");
        if fs::read(&file).is_ok() {
            // Root reads it all the same.
            return;
        }
        assert!(keep_commands(folder.path(), "claude", &json!([{ "name": "a" }])).is_err());
        fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).expect("opened");
        let next = read(folder.path(), "claude");
        assert_eq!(picks(&next), [("model", "fable"), (EFFORT, "high")]);
    }

    /// What `asked` answers, on a thread of its own: a test that waits for good says so.
    fn soon<T: Send + 'static>(asked: impl FnOnce() -> T + Send + 'static) -> T {
        let (done, waits) = std::sync::mpsc::channel();
        std::thread::spawn(move || done.send(asked()));
        let answer = waits.recv_timeout(Duration::from_secs(5));
        answer.expect("it still waits")
    }

    #[test]
    #[cfg(unix)]
    fn a_pipe_in_place_of_a_file_is_not_waited_for() {
        let pipe = |at: &Path| {
            let made = std::process::Command::new("mkfifo").arg(at).status();
            assert!(made.expect("mkfifo").success());
        };
        let (folder, file) = with_picks();
        let keeps_in = folder.path().to_owned();
        let lock = file.with_extension("lock");
        fs::remove_file(&lock).expect("removed");
        pipe(&lock);
        let within = keeps_in.clone();
        assert!(soon(move || pick(&within, "claude", "model", "opus")).is_err());
        fs::remove_file(&file).expect("removed");
        pipe(&file);
        assert_eq!(soon(move || read(&keeps_in, "claude")), Next::default());
    }
}
