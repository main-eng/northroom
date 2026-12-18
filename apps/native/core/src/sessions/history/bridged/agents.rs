//! The agents an agent starts (the protocol's subagents, which the bridge says the app shows):
//! each runs in a session of its own, which its agent announces before anything of it
//! (`subagent_update`) and says how it stands by after. Its row goes in the log of the agent
//! that started it, where it was started; what it says and does goes in its own log; and the
//! messages between the two (`session_message`) are what it was told to do and what it sent
//! back, which is all the agent that started it sees of its work.

use super::{list_at, step_of, text_at};
use crate::sessions::history::{did, Child, Held, Log, Part, Sub, SubState};
use crate::strings;
use crate::terminal::agent::Agent;
use serde_json::Value;

/// The agent `update` tells of was started in the session `session`, or how it stands now.
/// Every field of it but its session is a patch: one left out is as it was, and one that is
/// `null` is cleared.
pub(super) fn announced(session: Option<&str>, update: &Value, held: &mut Held) {
    let Some(id) = text_at(update, "/sessionId").filter(|id| !id.is_empty()) else {
        return;
    };
    let id = id.to_owned();
    if is_new(held, &id) {
        let parent = session
            .filter(|session| *session != id && held.agents.contains_key(*session))
            .map(str::to_owned);
        let row = placed(held, parent.as_deref(), &id);
        // One an agent left started is left with it.
        let left = parent
            .as_deref()
            .and_then(|parent| held.agents.get(parent))
            .is_some_and(|parent| parent.left);
        let child = Child {
            parent,
            row,
            title: String::new(),
            about: String::new(),
            state: SubState::Working,
            cancels: false,
            left,
            log: Log::default(),
        };
        held.agents.insert(id.clone(), child);
    }
    let Some(child) = held.agents.get_mut(&id) else {
        return;
    };
    if let Some(title) = update.get("title") {
        child.title = step_of(title.as_str().unwrap_or(""));
    }
    if let Some(about) = update.get("description") {
        child.about = step_of(about.as_str().unwrap_or(""));
    }
    if let Some(can) = update.get("capabilities") {
        child.cancels = can.get("cancel").is_some_and(Value::is_object);
    }
    if let Some(state) = update.get("state") {
        child.state = state_of(state);
    }
    held.refresh(&id);
}

/// Whether the agent `id` is told of for the first time in the conversation that shows: one
/// never told of, or one of a conversation left that the agent tells of again as it says an
/// earlier conversation again (`session/load`), which may be the one left.
fn is_new(held: &Held, id: &str) -> bool {
    let replaying = held
        .leaving
        .as_ref()
        .is_some_and(|leaving| !leaving.begun && !leaving.request.is_null());
    held.agents
        .get(id)
        .is_none_or(|child| child.left && replaying)
}

/// Puts the row of the agent `id` in the log of the one that started it, `parent`: in the part
/// that lists those it started last, when nothing was said or done since, else in a part of its
/// own. Where it is.
fn placed(held: &mut Held, parent: Option<&str>, id: &str) -> (usize, usize) {
    let log = held.log_of(parent);
    log.thinks = None;
    let row = Sub {
        id: id.to_owned(),
        title: String::new(),
        about: String::new(),
        state: SubState::Working,
        steps: 0,
        last: String::new(),
        files: 0,
        stops: false,
    };
    let last = log.parts.len().saturating_sub(1);
    if let Some(Part::Agents { agents }) = log.parts.last_mut() {
        agents.push(row);
        let at = (last, agents.len() - 1);
        log.changed(last);
        return at;
    }
    log.parts.push(Part::Agents { agents: vec![row] });
    (log.parts.len() - 1, 0)
}

/// How an agent stands, as the protocol's `state` says: a state that is cleared says nothing
/// sure of it.
fn state_of(state: &Value) -> SubState {
    match text_at(state, "/state") {
        Some("running") => SubState::Working,
        Some("requires_action") => SubState::NeedsYou,
        Some("idle") => match text_at(state, "/stopReason") {
            Some("cancelled") => SubState::Stopped,
            Some("error" | "refusal" | "max_tokens" | "max_turn_requests") => SubState::Failed,
            _ => SubState::Finished,
        },
        _ => SubState::Unknown,
    }
}

/// A message between an agent and one it started, as either's transcript tells it (each tells
/// it, by the same id). What one is told goes in its log; what one sends back goes in its log
/// too, as what the one that started it sees of it.
pub(super) fn message(update: &Value, held: &mut Held) {
    let Some(message) = text_at(update, "/messageId") else {
        return;
    };
    let text = words(update);
    let known = |id: Option<&str>| {
        id.filter(|id| held.agents.contains_key(*id))
            .map(str::to_owned)
    };
    let (sender, recipient) = (
        known(text_at(update, "/senderSessionId")),
        known(text_at(update, "/recipientSessionId")),
    );
    if let Some(to) = recipient.as_ref().filter(|to| sender.as_ref() != Some(to)) {
        let by = held.name_of(sender.as_deref());
        told(held, (to, sender.as_deref()), message, text.clone(), by);
    }
    // What an agent sends the one that started it is what it sent back; what it sends one it
    // started is that one's to be told.
    let back = sender.filter(|from| {
        let parent = held.agents.get(from).and_then(|child| child.parent.clone());
        parent == recipient
    });
    if let Some(from) = back {
        let to = held.name_of(recipient.as_deref());
        reported(held, &from, message, text, to);
    }
}

/// More of a message, as the transcript of `session` tells it: added to it, where that is the
/// log it went in. The other transcript's copy is passed over, as the message is in one log.
pub(super) fn message_more(session: Option<&str>, update: &Value, held: &mut Held) {
    let (Some(session), Some(message)) = (session, text_at(update, "/messageId")) else {
        return;
    };
    let more = text_at(update, "/content/text").unwrap_or("");
    let Some(child) = held.agents.get_mut(session) else {
        return;
    };
    let log = &mut child.log;
    let at = ["told", "reported"]
        .iter()
        .find_map(|kind| log.messages.get(&format!("{kind}:{message}")).copied());
    let Some(at) = at else {
        return;
    };
    if let Some(Part::Told { text, .. } | Part::Reported { text, .. }) = log.parts.get_mut(at) {
        text.push_str(more);
        log.changed(at);
    }
}

/// The agent `to` is told `text` `by` the one that started it, `from` (`None` for the
/// conversation's own agent). The first time is what it was started to do; a later one says
/// in the log of the one that told it that it wrote to it.
fn told(
    held: &mut Held,
    (to, from): (&str, Option<&str>),
    message: &str,
    text: String,
    by: String,
) {
    let Some(child) = held.agents.get_mut(to) else {
        return;
    };
    let log = &mut child.log;
    let key = format!("told:{message}");
    if log.messages.contains_key(&key) {
        return;
    }
    let later = log
        .parts
        .iter()
        .any(|part| matches!(part, Part::Told { .. }));
    log.thinks = None;
    log.messages.insert(key, log.parts.len());
    log.parts.push(Part::Told { text, by });
    let name = child.title.clone();
    if later && !name.is_empty() {
        let language = crate::ffi::interface_language();
        let wrote = strings::format(
            language,
            strings::key::SESSIONS_AGENT_WROTE,
            &[("name", &name)],
        );
        did(&mut held.log_of(from).parts, step_of(&wrote));
    }
}

/// The agent `from` sent `text` back `to` the one that started it. What it said last is what it
/// sent, when that is the same words: that part becomes what it sent.
fn reported(held: &mut Held, from: &str, message: &str, text: String, to: String) {
    let Some(child) = held.agents.get_mut(from) else {
        return;
    };
    let log = &mut child.log;
    let key = format!("reported:{message}");
    if log.messages.contains_key(&key) {
        return;
    }
    log.thinks = None;
    let last = log.parts.len().saturating_sub(1);
    let same =
        matches!(log.parts.last(), Some(Part::Said { text: said }) if said.trim() == text.trim());
    if same {
        log.parts[last] = Part::Reported { text, to };
        log.messages.insert(key, last);
        log.changed(last);
    } else {
        log.messages.insert(key, log.parts.len());
        log.parts.push(Part::Reported { text, to });
    }
}

/// The words of a message: its text, and the names of what it links to.
fn words(update: &Value) -> String {
    let blocks = list_at(update, "/content").filter_map(|block| match text_at(block, "/type") {
        Some("text") => text_at(block, "/text"),
        Some("resource_link") => text_at(block, "/name"),
        _ => None,
    });
    blocks.collect::<Vec<_>>().join("\n").trim().to_owned()
}

/// The agent that asked what `got` asks: one started in the conversation, by its id and title,
/// when the request is of its session; `None` for the conversation's own agent.
pub(super) fn asker(got: &Value, held: &Held) -> Option<(String, String)> {
    let session = text_at(got, "/params/sessionId")?;
    let child = held.agents.get(session)?;
    Some((session.to_owned(), child.title.clone()))
}

/// The bridge went, and with it the agents its agent started: each still at work or waiting is
/// stopped.
pub(super) fn gone(held: &mut Held) {
    let busy: Vec<String> = held
        .agents
        .iter()
        .filter(|(_, child)| child.state.busy())
        .map(|(id, _)| id.clone())
        .collect();
    for id in busy {
        if let Some(child) = held.agents.get_mut(&id) {
            child.state = SubState::Stopped;
        }
        held.refresh(&id);
    }
}

/// What the agents a conversation's agent starts are told it is called: its own name for the
/// agent the registry lists as `registry`, else that.
pub(super) fn named(registry: &str) -> String {
    let known = Agent::ALL
        .iter()
        .find(|agent| agent.bridged() == Some(registry));
    known.map_or_else(|| registry.to_owned(), |agent| agent.label().to_owned())
}
