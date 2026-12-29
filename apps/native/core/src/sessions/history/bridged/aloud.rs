//! What is said aloud in a call with the agent (ADR-0035), as the parts of the conversation it is:
//! the person's words and those of the agent's voice, each a few at a time as they are said, then
//! whole. They are the agent's maker's, shown as it tells them. The two may speak at once, so
//! either's part may not be the last.

use super::{said as says, text_at, Held, Log, Part, TEXT_MOST_CHARS};
use serde_json::Value;

/// How many parts of what was said aloud may follow the one the agent is writing, for it to go on
/// with that one: whoever shows them is told all of them again with each word (`Log::grows_from`).
const OVER_MOST: usize = 8;

/// Takes in what the note `voice` says was said aloud. False when it says something else.
pub(super) fn said(voice: &Value, held: &mut Held) -> bool {
    let text = |at: &str| text_at(voice, at);
    if let Some(more) = text("/hears") {
        goes_on(true, more, &mut held.log);
    } else if let Some(more) = text("/says") {
        goes_on(false, more, &mut held.log);
    } else if let Some(words) = text("/you") {
        whole(true, words, held);
    } else if let Some(words) = text("/said") {
        whole(false, words, held);
    } else {
        return false;
    }
    true
}

/// `more` of what the person is saying, or the voice, which begins a part unless they were saying
/// something already.
fn goes_on(person: bool, more: &str, log: &mut Log) {
    if let Some(at) = *part_of(person, log) {
        return grows(at, more, log);
    }
    let begins = more.trim_start();
    if begins.is_empty() {
        return;
    }
    if !log.parted && matches!(log.parts.last(), Some(Part::Said { .. })) {
        log.aloud.writes = log.parts.len().checked_sub(1);
    }
    log.parts.push(part(person, begins));
    *part_of(person, log) = log.parts.len().checked_sub(1);
    let_go(log);
    // What the agent writes next is no more of what its voice says.
    log.parted |= !person;
}

/// The agent writes `more` of its `message`. True when it was writing that as someone began to
/// speak: it goes on where it is, before what was said aloud since.
pub(super) fn writes_on(more: &str, message: Option<&str>, log: &mut Log) -> bool {
    let same = message.is_some() && message == log.saying.as_deref();
    log.aloud.writes.take_if(|_| !same);
    let_go(log);
    let Some(at) = log.aloud.writes else {
        return false;
    };
    grows(at, more, log);
    true
}

/// The part the agent was writing is gone on with no more once something else than words followed
/// it, a step say, or too much did.
fn let_go(log: &mut Log) {
    let parts = &log.parts;
    log.aloud.writes.take_if(|at| {
        let since = parts.get(*at + 1..).unwrap_or_default();
        let words = |part: &Part| matches!(part, Part::You { .. } | Part::Said { .. });
        since.len() > OVER_MOST || !since.iter().all(words)
    });
}

/// Adds `more` to the words of part `at`.
fn grows(at: usize, more: &str, log: &mut Log) {
    let words = match log.parts.get_mut(at) {
        Some(Part::You { text, .. } | Part::Said { text }) => text,
        _ => return,
    };
    if words.len() < TEXT_MOST_CHARS {
        words.push_str(more);
        log.changed(at);
    }
}

/// What the person said, or the voice, whole: in place of its pieces, where those came.
fn whole(person: bool, words: &str, held: &mut Held) {
    let empty = words.is_empty();
    let whole = part(person, words);
    if let Some(at) = part_of(person, &mut held.log).take() {
        if let Some(pieces) = held.log.parts.get_mut(at).filter(|_| !empty) {
            *pieces = whole;
            held.log.changed(at);
        }
    } else if person && !empty {
        says(whole, held);
    } else if !empty {
        held.log.parts.push(whole);
        held.log.parted = true;
    }
}

fn part(person: bool, words: &str) -> Part {
    let text = words.to_owned();
    match person {
        true => Part::You {
            text,
            pictures: Vec::new(),
        },
        false => Part::Said { text },
    }
}

/// Where the part of what the person is saying is, or of what the voice is.
fn part_of(person: bool, log: &mut Log) -> &mut Option<usize> {
    match person {
        true => &mut log.aloud.person,
        false => &mut log.aloud.voice,
    }
}
