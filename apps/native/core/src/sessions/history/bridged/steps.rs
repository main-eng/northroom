//! What an agent does between its words, read from its updates: each thing it begins is a
//! step, by what the agent calls it, which holds what the agent gave the tool and what came
//! of it. Its thinking is a step too, which holds what it thought.

use super::{list_at, step_of, text_at};
use crate::sessions::history::{did, HeldStep, Log, Part};
use crate::sessions::history::{CAME_MOST_CHARS, GIVEN_MOST_CHARS};
use crate::sessions::shortened;
use crate::strings;
use serde_json::Value;

/// A step's place: its part, and where it is among the part's steps.
type Place = (usize, usize);

/// The agent begins something: a step, by what the agent calls it.
pub(super) fn does(update: &Value, log: &mut Log) {
    let Some(id) = text_at(update, "/toolCallId") else {
        return;
    };
    log.thinks = None;
    if log.steps.contains_key(id) {
        return does_more(update, log);
    }
    let title = step_of(text_at(update, "/title").unwrap_or(""));
    log.tools += 1;
    log.last.clone_from(&title);
    let at = step(log, title);
    log.steps.insert(id.to_owned(), at);
    holds_more(update, log, at);
}

/// The agent says more of something it began: what it calls it now is its step, and what it
/// gives the tool and gets from it now is what the step holds.
pub(super) fn does_more(update: &Value, log: &mut Log) {
    let id = text_at(update, "/toolCallId");
    let Some(at) = id.and_then(|id| log.steps.get(id).copied()) else {
        return;
    };
    if let Some(title) = text_at(update, "/title") {
        call(log, at, step_of(title));
    }
    holds_more(update, log, at);
}

/// The agent thinks `more`: a step that holds what it thinks, as it comes.
pub(super) fn thinks(more: Option<&str>, log: &mut Log) {
    let Some(more) = more.filter(|more| !more.is_empty()) else {
        return;
    };
    // A thought goes on only while nothing else was said or done since it began.
    let goes_on = log.thinks.filter(|(part, _)| part + 1 == log.parts.len());
    let at = goes_on.unwrap_or_else(|| {
        let language = crate::ffi::interface_language();
        let thought = strings::text(language, strings::key::SESSIONS_AGENT_THOUGHT);
        step(log, thought.to_owned())
    });
    log.thinks = Some(at);
    let holds = log.holds.entry(at).or_default();
    if holds.came.len() < CAME_MOST_CHARS {
        holds.came.push_str(more);
    }
    log.changed(at.0);
}

/// Adds `step` to what the agent is doing. Where it is.
fn step(log: &mut Log, step: String) -> Place {
    did(&mut log.parts, step);
    let steps = match log.parts.last() {
        Some(Part::Did { steps }) => steps.len(),
        _ => 0,
    };
    (log.parts.len().saturating_sub(1), steps.saturating_sub(1))
}

/// The step at `at` is called `title` now. The last step its tools took is, when it is that.
fn call(log: &mut Log, at: Place, title: String) {
    let last = log.steps.values().max() == Some(&at);
    let Some(Part::Did { steps }) = log.parts.get_mut(at.0) else {
        return;
    };
    let Some(called) = steps.get_mut(at.1).filter(|called| **called != title) else {
        return;
    };
    if last {
        log.last.clone_from(&title);
    }
    *called = title;
    log.changed(at.0);
}

/// Takes in what `update` says the step at `at` was given, and what came of it. Each is all
/// of it as it stands, not more to add. A file it changed is one more its agent changed.
fn holds_more(update: &Value, log: &mut Log, at: Place) {
    let given = update.get("rawInput").and_then(given);
    let came = update.get("content").filter(|came| came.is_array());
    for changed in list_at(came.unwrap_or(&Value::Null), "") {
        let path = (text_at(changed, "/type") == Some("diff")).then(|| text_at(changed, "/path"));
        if let Some(path) = path.flatten().filter(|path| !path.is_empty()) {
            log.files.insert(path.to_owned());
        }
    }
    if given.is_none() && came.is_none() {
        return;
    }
    let was = log.holds.get(&at).cloned().unwrap_or_default();
    let now = HeldStep {
        given: given.unwrap_or_else(|| was.given.clone()),
        came: came.map_or_else(|| was.came.clone(), came_of),
    };
    if now == was {
        return;
    }
    if now == HeldStep::default() {
        log.holds.remove(&at);
    } else {
        log.holds.insert(at, now);
    }
    log.changed(at.0);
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

/// The most a change's lines are compared one against another: the lines taken out times
/// the lines put in. A longer change is all of the old taken out and all of the new put in.
const COMPARED_MOST: usize = 250_000;

/// A change to a file: its path, then its lines, those taken out and those put in each
/// marked. A line both texts have, in the same order, is the same before and after, and is
/// marked as neither.
fn change(item: &Value) -> String {
    let lines = |at: &str| -> Vec<&str> { text_at(item, at).unwrap_or("").lines().collect() };
    let (old, new) = (lines("/oldText"), lines("/newText"));
    // What both begin and end with is not compared.
    let before = alike(old.iter(), new.iter());
    let after = alike(old[before..].iter().rev(), new[before..].iter().rev());
    let (old_end, new_end) = (old.len() - after, new.len() - after);
    let kept =
        |lines: &[&str]| -> Vec<String> { lines.iter().map(|line| format!(" {line}")).collect() };
    let within = compared(&old[before..old_end], &new[before..new_end]);
    let changed = [
        kept(&old[..before]),
        within
            .iter()
            .map(|(mark, line)| format!("{mark}{line}"))
            .collect(),
        kept(&old[old_end..]),
    ]
    .concat();
    let path = text_at(item, "/path").unwrap_or("");
    format!("`{path}`\n\n{}", fenced("diff", &changed.join("\n")))
}

/// How many lines `old` and `new` begin with alike.
fn alike<'a>(
    old: impl Iterator<Item = &'a &'a str>,
    new: impl Iterator<Item = &'a &'a str>,
) -> usize {
    old.zip(new).take_while(|(old, new)| old == new).count()
}

/// The lines of `old` and `new` in one run, each with its mark: a space for a line both
/// have in the same order (as many of those as there can be), `-` for one only `old` has,
/// `+` for one only `new` has. Lines taken out come before those put in their place.
fn compared<'a>(old: &[&'a str], new: &[&'a str]) -> Vec<(char, &'a str)> {
    let mut marked = Vec::with_capacity(old.len() + new.len());
    let (mut at_old, mut at_new) = (0, 0);
    if old.len().saturating_mul(new.len()) <= COMPARED_MOST {
        let across = new.len() + 1;
        let shared = shared(old, new);
        while at_old < old.len() && at_new < new.len() {
            let (without_old, without_new) = (
                shared[(at_old + 1) * across + at_new],
                shared[at_old * across + at_new + 1],
            );
            if old[at_old] == new[at_new] {
                marked.push((' ', old[at_old]));
                (at_old, at_new) = (at_old + 1, at_new + 1);
            } else if without_old >= without_new {
                marked.push(('-', old[at_old]));
                at_old += 1;
            } else {
                marked.push(('+', new[at_new]));
                at_new += 1;
            }
        }
    }
    marked.extend(old[at_old..].iter().map(|line| ('-', *line)));
    marked.extend(new[at_new..].iter().map(|line| ('+', *line)));
    marked
}

/// For each line of `old` and each of `new`, how many lines the two have alike in the same
/// order from there on: a table a row to a line of `old` and one more, `new.len() + 1`
/// across.
fn shared(old: &[&str], new: &[&str]) -> Vec<u32> {
    let across = new.len() + 1;
    let mut shared = vec![0; (old.len() + 1) * across];
    for (at_old, old) in old.iter().enumerate().rev() {
        for (at_new, new) in new.iter().enumerate().rev() {
            let (here, under) = (at_old * across + at_new, (at_old + 1) * across + at_new);
            shared[here] = if old == new {
                shared[under + 1] + 1
            } else {
                shared[under].max(shared[here + 1])
            };
        }
    }
    shared
}

/// `text` as a block of code of `kind`, in a fence longer than any run of its mark in it.
fn fenced(kind: &str, text: &str) -> String {
    let longest = text.split(|letter| letter != '`').map(str::len).max();
    let fence = "`".repeat(longest.unwrap_or(0).max(2) + 1);
    format!("{fence}{kind}\n{text}\n{fence}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn marked(old: &[&str], new: &[&str]) -> String {
        let lines = compared(old, new);
        let lines: Vec<String> = lines
            .iter()
            .map(|(mark, line)| format!("{mark}{line}"))
            .collect();
        lines.join("|")
    }

    #[test]
    fn a_line_both_texts_have_is_neither_taken_out_nor_put_in() {
        // One taken out before, one put in after, and the line between is as it was.
        assert_eq!(
            marked(&["2019", "2020"], &["2020", "2021"]),
            "-2019| 2020|+2021"
        );
        // With nothing alike, all that was is taken out before what is put in.
        assert_eq!(marked(&["a", "b"], &["c", "d"]), "-a|-b|+c|+d");
        assert_eq!(marked(&[], &["c"]), "+c");
        assert_eq!(marked(&["a"], &[]), "-a");
        assert_eq!(marked(&[], &[]), "");
        // Lines moved apart keep the most that can be kept in order.
        assert_eq!(
            marked(&["a", "b", "c", "d"], &["a", "x", "c", "y", "d"]),
            " a|-b|+x| c|+y| d"
        );
        // Too long to compare line by line: the old out, the new in.
        let old = vec!["same"; 600];
        let new = vec!["same"; 600];
        let long = compared(&old, &new);
        assert_eq!(long.len(), 1200);
        assert_eq!((long[0].0, long[600].0), ('-', '+'));
    }

    #[test]
    fn a_change_is_its_path_over_its_lines_marked() {
        let item = json!({ "type": "diff", "path": "receipts/index.md",
            "oldText": "# Receipts\n- 2019\n- 2020\n\nEnd\n",
            "newText": "# Receipts\n- 2020\n- 2021\n\nEnd\n" });
        assert_eq!(
            change(&item),
            "`receipts/index.md`\n\n```diff\n # Receipts\n-- 2019\n - 2020\n+- 2021\n \n End\n```"
        );
        // A file that is new has every line put in.
        let new = json!({ "type": "diff", "path": "a.md", "newText": "one\ntwo" });
        assert_eq!(change(&new), "`a.md`\n\n```diff\n+one\n+two\n```");
    }
}
