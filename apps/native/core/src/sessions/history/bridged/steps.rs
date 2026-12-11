//! What an agent does between its words, read from its updates: each thing it begins is a
//! step, by what the agent calls it, which holds what the agent gave the tool and what came
//! of it. Its thinking is a step too, which holds what it thought.

use super::{changed, list_at, step_of, text_at};
use crate::sessions::history::{did, Held, HeldStep, Part};
use crate::sessions::history::{CAME_MOST_CHARS, GIVEN_MOST_CHARS};
use crate::sessions::shortened;
use crate::strings;
use serde_json::Value;

/// A step's place: its part, and where it is among the part's steps.
type Place = (usize, usize);

/// The agent begins something: a step, by what the agent calls it.
pub(super) fn does(update: &Value, held: &mut Held) {
    let Some(id) = text_at(update, "/toolCallId") else {
        return;
    };
    held.thinks = None;
    if held.steps.contains_key(id) {
        return does_more(update, held);
    }
    let title = text_at(update, "/title").unwrap_or("");
    let at = step(held, step_of(title));
    held.steps.insert(id.to_owned(), at);
    holds_more(update, held, at);
}

/// The agent says more of something it began: what it calls it now is its step, and what it
/// gives the tool and gets from it now is what the step holds.
pub(super) fn does_more(update: &Value, held: &mut Held) {
    let id = text_at(update, "/toolCallId");
    let Some(at) = id.and_then(|id| held.steps.get(id).copied()) else {
        return;
    };
    if let Some(title) = text_at(update, "/title") {
        call(held, at, step_of(title));
    }
    holds_more(update, held, at);
}

/// The agent thinks `more`: a step that holds what it thinks, as it comes.
pub(super) fn thinks(more: Option<&str>, held: &mut Held) {
    let Some(more) = more.filter(|more| !more.is_empty()) else {
        return;
    };
    let at = held.thinks.unwrap_or_else(|| {
        let language = crate::ffi::interface_language();
        let thought = strings::text(language, strings::key::SESSIONS_AGENT_THOUGHT);
        step(held, thought.to_owned())
    });
    held.thinks = Some(at);
    let holds = held.holds.entry(at).or_default();
    if holds.came.len() < CAME_MOST_CHARS {
        holds.came.push_str(more);
    }
    changed(held, at.0);
}

/// Adds `step` to what the agent is doing. Where it is.
fn step(held: &mut Held, step: String) -> Place {
    did(&mut held.parts, step);
    let steps = match held.parts.last() {
        Some(Part::Did { steps }) => steps.len(),
        _ => 0,
    };
    (held.parts.len().saturating_sub(1), steps.saturating_sub(1))
}

/// The step at `at` is called `title` now.
fn call(held: &mut Held, at: Place, title: String) {
    let Some(Part::Did { steps }) = held.parts.get_mut(at.0) else {
        return;
    };
    let Some(called) = steps.get_mut(at.1).filter(|called| **called != title) else {
        return;
    };
    *called = title;
    changed(held, at.0);
}

/// Takes in what `update` says the step at `at` was given, and what came of it. Each is all
/// of it as it stands, not more to add.
fn holds_more(update: &Value, held: &mut Held, at: Place) {
    let given = update.get("rawInput").and_then(given);
    let came = update.get("content").filter(|came| came.is_array());
    if given.is_none() && came.is_none() {
        return;
    }
    let was = held.holds.get(&at).cloned().unwrap_or_default();
    let now = HeldStep {
        given: given.unwrap_or_else(|| was.given.clone()),
        came: came.map_or_else(|| was.came.clone(), came_of),
    };
    if now == was {
        return;
    }
    if now == HeldStep::default() {
        held.holds.remove(&at);
    } else {
        held.holds.insert(at, now);
    }
    changed(held, at.0);
}

/// What a tool was given, as a block of Markdown: the command for one that runs commands,
/// else everything it was given as the agent wrote it. `None` when it was given nothing.
fn given(raw: &Value) -> Option<String> {
    let fields = raw.as_object().filter(|fields| !fields.is_empty())?;
    let (kind, written) = match fields.get("command").and_then(Value::as_str) {
        Some(command) => ("", command.to_owned()),
        None => ("json", serde_json::to_string_pretty(raw).ok()?),
    };
    Some(fenced(kind, &shortened(&written, GIVEN_MOST_CHARS)))
}

/// What came of a tool, as Markdown: the words it answered with as they are, and each file
/// it changed as the lines taken out and put in.
fn came_of(content: &Value) -> String {
    let blocks: Vec<String> = list_at(content, "").filter_map(block).collect();
    shortened(blocks.join("\n\n").trim(), CAME_MOST_CHARS)
}

fn block(item: &Value) -> Option<String> {
    match text_at(item, "/type") {
        Some("content") => text_at(item, "/content/text").map(str::to_owned),
        Some("diff") => Some(change(item)),
        _ => None,
    }
}

/// A change to a file: its path, then its lines, those taken out and those put in each
/// marked. The lines both texts begin with and end with are the same before and after, and
/// are marked as neither.
fn change(item: &Value) -> String {
    let lines = |at: &str| -> Vec<&str> { text_at(item, at).unwrap_or("").lines().collect() };
    let (old, new) = (lines("/oldText"), lines("/newText"));
    let same = |old: &mut dyn Iterator<Item = &&str>, new: &mut dyn Iterator<Item = &&str>| {
        old.zip(new).take_while(|(old, new)| old == new).count()
    };
    let before = same(&mut old.iter(), &mut new.iter());
    let after = same(
        &mut old[before..].iter().rev(),
        &mut new[before..].iter().rev(),
    );
    let marked = |lines: &[&str], mark: char| -> Vec<String> {
        lines.iter().map(|line| format!("{mark}{line}")).collect()
    };
    let changed = [
        marked(&old[..before], ' '),
        marked(&old[before..old.len() - after], '-'),
        marked(&new[before..new.len() - after], '+'),
        marked(&old[old.len() - after..], ' '),
    ]
    .concat();
    let path = text_at(item, "/path").unwrap_or("");
    format!("`{path}`\n\n{}", fenced("diff", &changed.join("\n")))
}

/// `text` as a block of code of `kind`, in a fence longer than any run of its mark in it.
fn fenced(kind: &str, text: &str) -> String {
    let longest = text.split(|letter| letter != '`').map(str::len).max();
    let fence = "`".repeat(longest.unwrap_or(0).max(2) + 1);
    format!("{fence}{kind}\n{text}\n{fence}")
}
