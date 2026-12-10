//! A conversation read from the log the app's bridge keeps of it (`northroom_bridge::log`):
//! every message the bridge and the agent sent each other in the Agent Client Protocol, and
//! the bridge's own notes. What the person said is the prompts the bridge sent; what the agent
//! said and did is the updates it sent back; and what it offers and asks now (`Live`) is
//! what its latest messages say of its commands, its options and its requests for leave.

use super::{did, Ask, Choice, Command, Earlier, Held, Part, Setting, Value as Offered};
use super::{STEP_MOST_CHARS, TEXT_MOST_CHARS};
use crate::sessions::shortened;
use crate::strings;
use northroom_bridge::log::{GOT, NOTE, SENT};
use serde_json::Value;

/// The notice an agent takes a request back by (`northroom_bridge::client::WITHDRAWN`, which
/// only a system with a bridge has).
const WITHDRAWN: &str = "$/cancel_request";
/// The kinds of option the person sets by name, by the protocol's category for each.
const SET_BY_NAME: [&str; 5] = ["model", "thought_level", "mode", "speed", "model_config"];
/// The requests an agent takes up an earlier conversation by.
const TAKES_UP: [&str; 2] = ["session/load", "session/resume"];
/// The most earlier conversations kept to offer.
const EARLIER_MOST: usize = 50;

/// One line of the log.
pub(super) fn line(line: &Value, held: &mut Held) {
    if let Some(sent) = line.get(SENT) {
        sent_by_bridge(sent, held);
    } else if let Some(got) = line.get(GOT) {
        sent_by_agent(got, held);
    } else if let Some(note) = line.get(NOTE) {
        noted(note, held);
    }
}

fn text_at<'a>(value: &'a Value, at: &str) -> Option<&'a str> {
    value.pointer(at).and_then(Value::as_str)
}

fn list_at<'a>(value: &'a Value, at: &str) -> impl Iterator<Item = &'a Value> {
    let list = value.pointer(at).and_then(Value::as_array);
    list.into_iter().flatten()
}

/// `words` as one line, cut to a step's length.
fn step_of(words: &str) -> String {
    let line = words.split_whitespace().collect::<Vec<_>>().join(" ");
    shortened(&line, STEP_MOST_CHARS)
}

// MARK: What the bridge sent

/// A prompt is what the person said; an answer to a request for leave settles it.
fn sent_by_bridge(sent: &Value, held: &mut Held) {
    let method = text_at(sent, "/method");
    if method == Some("session/prompt") {
        if let Some(text) = prompted(sent) {
            held.parts.push(Part::You { text });
        }
    } else if method.is_some_and(|method| TAKES_UP.contains(&method)) {
        // The request an earlier conversation is said again for, once it was noted.
        if held.again == Some(Value::Null) {
            held.again = sent.get("id").cloned();
        }
    } else if method.is_none() {
        settle(held, sent.get("id"));
    }
}

/// What the person said in the prompt `sent`: their words, and under them the names of the
/// files they attached.
fn prompted(sent: &Value) -> Option<String> {
    let mut words = Vec::new();
    let mut files = Vec::new();
    for block in list_at(sent, "/params/prompt") {
        match text_at(block, "/type") {
            Some("text") => words.extend(text_at(block, "/text")),
            Some("resource_link") => files.extend(text_at(block, "/name").map(str::to_owned)),
            Some("image") => files.extend(text_at(block, "/uri").map(named)),
            _ => {}
        }
    }
    let mut said = words.join("\n").trim().to_owned();
    if !files.is_empty() {
        said = format!("{said}\n\n{}", files.join(", "));
    }
    super::said(&said)
}

/// The name of the file at the address `uri`, as the bridge writes one (`%` and two
/// hexadecimal digits for a byte that is not plainly part of a path).
fn named(uri: &str) -> String {
    let name = uri.rsplit('/').next().unwrap_or(uri).as_bytes();
    let mut bytes = Vec::with_capacity(name.len());
    let mut at = 0;
    while at < name.len() {
        let coded = (name[at] == b'%')
            .then(|| name.get(at + 1..at + 3))
            .flatten()
            .and_then(|digits| std::str::from_utf8(digits).ok())
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        bytes.push(coded.unwrap_or(name[at]));
        at += if coded.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// The request of the agent's with this `id` is asked no longer.
fn settle(held: &mut Held, id: Option<&Value>) {
    let before = held.live.asks.len();
    held.live.asks.retain(|ask| Some(&ask.request) != id);
    if held.live.asks.len() != before {
        held.live.revision += 1;
    }
}

// MARK: What the agent sent

fn sent_by_agent(got: &Value, held: &mut Held) {
    match text_at(got, "/method") {
        Some("session/update") => updated(&got["params"]["update"], held),
        Some("session/request_permission") => asked(got, held),
        Some(WITHDRAWN) => settle(held, got.pointer("/params/requestId")),
        Some(_) => {}
        None => {
            // Answered either way, the earlier conversation has been said again.
            if held.again.is_some() && held.again.as_ref() == got.get("id") {
                held.again = None;
            }
            answered(&got["result"], held);
        }
    }
}

/// An answer of the agent's: the options and modes it has when it gives them, as it does
/// when a conversation opens and when one of them is set, and the end of its turn.
fn answered(result: &Value, held: &mut Held) {
    if result.get("configOptions").is_some_and(Value::is_array) {
        set_options(result, held);
    } else if result.get("modes").is_some_and(Value::is_object) {
        set_modes(&result["modes"], held);
    } else if result.get("sessions").is_some_and(Value::is_array) {
        set_earlier(result, held);
    }
    if result.get("stopReason").is_some() && !held.live.asks.is_empty() {
        held.live.asks.clear();
        held.live.revision += 1;
    }
}

fn updated(update: &Value, held: &mut Held) {
    match text_at(update, "/sessionUpdate") {
        Some("agent_message_chunk") => says(text_at(update, "/content/text"), held),
        Some("user_message_chunk") if held.again.is_some() => {
            said_before(text_at(update, "/content/text"), held);
        }
        Some("tool_call") => does(update, held),
        Some("tool_call_update") => does_more(update, held),
        Some("available_commands_update") => lists(update, held),
        Some("config_option_update") => set_options(update, held),
        Some("current_mode_update") => in_mode(text_at(update, "/currentModeId"), held),
        _ => {}
    }
}

/// The agent says `more`: its words as they come, added to what it is saying.
fn says(more: Option<&str>, held: &mut Held) {
    let Some(more) = more.filter(|more| !more.is_empty()) else {
        return;
    };
    if let Some(Part::Said { text }) = held.parts.last_mut() {
        if text.len() < TEXT_MOST_CHARS {
            text.push_str(more);
        }
        return;
    }
    let begins = more.trim_start();
    if !begins.is_empty() {
        let text = begins.to_owned();
        held.parts.push(Part::Said { text });
    }
}

/// What the person said in an earlier conversation, as the agent says it again: its words
/// as they come. Only an earlier conversation's: what the person says in this one is the
/// prompts the bridge sent, which an agent may say back too.
fn said_before(more: Option<&str>, held: &mut Held) {
    let Some(more) = more.filter(|more| !more.is_empty()) else {
        return;
    };
    if let Some(Part::You { text }) = held.parts.last_mut() {
        if text.len() < TEXT_MOST_CHARS {
            text.push_str(more);
        }
        return;
    }
    let text = more.trim_start().to_owned();
    if !text.is_empty() {
        held.parts.push(Part::You { text });
    }
}

/// The agent's earlier conversations as `result` lists them, the newest first.
fn set_earlier(result: &Value, held: &mut Held) {
    let mut earlier: Vec<Earlier> = list_at(result, "/sessions")
        .filter_map(|session| {
            Some(Earlier {
                id: text_at(session, "/sessionId")?.to_owned(),
                title: step_of(text_at(session, "/title").unwrap_or("")),
                updated: text_at(session, "/updatedAt").unwrap_or("").to_owned(),
            })
        })
        .collect();
    earlier.sort_by(|one, other| other.updated.cmp(&one.updated));
    earlier.truncate(EARLIER_MOST);
    held.live.earlier = earlier;
    held.live.revision += 1;
}

/// The agent begins something: a step, by what the agent calls it.
fn does(update: &Value, held: &mut Held) {
    let Some(id) = text_at(update, "/toolCallId") else {
        return;
    };
    if held.steps.contains_key(id) {
        return does_more(update, held);
    }
    let title = text_at(update, "/title").unwrap_or("");
    did(&mut held.parts, step_of(title));
    let part = held.parts.len() - 1;
    let Some(Part::Did { steps }) = held.parts.last() else {
        return;
    };
    held.steps.insert(id.to_owned(), (part, steps.len() - 1));
}

/// The agent says more of something it began: what it calls it now is its step.
fn does_more(update: &Value, held: &mut Held) {
    let (Some(id), Some(title)) = (text_at(update, "/toolCallId"), text_at(update, "/title"))
    else {
        return;
    };
    let Some((part, step)) = held.steps.get(id).copied() else {
        return;
    };
    if let Some(Part::Did { steps }) = held.parts.get_mut(part) {
        if let Some(step) = steps.get_mut(step) {
            *step = step_of(title);
        }
    }
}

fn lists(update: &Value, held: &mut Held) {
    held.live.commands = list_at(update, "/availableCommands")
        .filter_map(|command| {
            Some(Command {
                name: text_at(command, "/name")?.to_owned(),
                about: text_at(command, "/description").unwrap_or("").to_owned(),
            })
        })
        .collect();
    held.live.revision += 1;
}

/// The agent's options as `from` gives them, all of them: those the person sets by name.
fn set_options(from: &Value, held: &mut Held) {
    held.live.settings = list_at(from, "/configOptions")
        .filter_map(setting)
        .collect();
    held.live.revision += 1;
}

fn setting(option: &Value) -> Option<Setting> {
    let chosen = text_at(option, "/type") == Some("select");
    let category = text_at(option, "/category").unwrap_or("");
    if !(chosen && SET_BY_NAME.contains(&category)) {
        return None;
    }
    // Values are listed plainly, or in groups of them.
    let values = list_at(option, "/options")
        .flat_map(|value| match value.get("options") {
            Some(_) => list_at(value, "/options").collect::<Vec<_>>(),
            None => vec![value],
        })
        .filter_map(|value| offered(value, "/value"))
        .collect();
    Some(Setting {
        id: text_at(option, "/id")?.to_owned(),
        name: text_at(option, "/name").unwrap_or("").to_owned(),
        current: text_at(option, "/currentValue").unwrap_or("").to_owned(),
        values,
        mode: false,
    })
}

fn offered(value: &Value, id_at: &str) -> Option<Offered> {
    let id = text_at(value, id_at)?;
    Some(Offered {
        id: id.to_owned(),
        name: text_at(value, "/name").unwrap_or(id).to_owned(),
        about: text_at(value, "/description").unwrap_or("").to_owned(),
    })
}

/// The agent's modes as the protocol first had them, as the one option they are.
fn set_modes(modes: &Value, held: &mut Held) {
    let values: Vec<Offered> = list_at(modes, "/availableModes")
        .filter_map(|mode| offered(mode, "/id"))
        .collect();
    if values.is_empty() {
        return;
    }
    held.live.settings = vec![Setting {
        id: "mode".to_owned(),
        name: String::new(),
        current: text_at(modes, "/currentModeId").unwrap_or("").to_owned(),
        values,
        mode: true,
    }];
    held.live.revision += 1;
}

fn in_mode(mode: Option<&str>, held: &mut Held) {
    let modes = held.live.settings.iter_mut().find(|setting| setting.mode);
    if let (Some(mode), Some(modes)) = (mode, modes) {
        mode.clone_into(&mut modes.current);
        held.live.revision += 1;
    }
}

/// The agent asks leave for something, with the choices it gives.
fn asked(got: &Value, held: &mut Held) {
    let Some(request) = got.get("id") else {
        return;
    };
    let choices = list_at(got, "/params/options")
        .filter_map(|choice| {
            let id = text_at(choice, "/optionId")?;
            let name = text_at(choice, "/name").unwrap_or(id).to_owned();
            let id = id.to_owned();
            Some(Choice { id, name })
        })
        .collect();
    let title = text_at(got, "/params/toolCall/title").unwrap_or("");
    held.live.asks.push(Ask {
        request: request.clone(),
        title: step_of(title),
        choices,
    });
    held.live.revision += 1;
}

// MARK: What the bridge notes

/// A note of the bridge's the person should see is a step: that the agent's program is being
/// fetched, that the conversation could not be taken up and was begun anew, that an earlier
/// one is taken up from here on, and what failed.
fn noted(note: &Value, held: &mut Held) {
    let language = crate::ffi::interface_language();
    let step = if let Some(name) = text_at(note, "/fetching") {
        strings::format(
            language,
            strings::key::SESSIONS_AGENT_FETCHING,
            &[("name", name)],
        )
    } else if note.get("anew").is_some() {
        strings::text(language, strings::key::SESSIONS_AGENT_ANEW).to_owned()
    } else if note.get("earlier").is_some() {
        // What follows is the earlier conversation, said again and then gone on with.
        held.again = Some(Value::Null);
        strings::text(language, strings::key::SESSIONS_AGENT_EARLIER).to_owned()
    } else if let Some(failed) = text_at(note, "/error/text") {
        failed.to_owned()
    } else {
        return;
    };
    did(&mut held.parts, step_of(&step));
}

#[cfg(test)]
mod tests;
