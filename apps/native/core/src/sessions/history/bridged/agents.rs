//! The agents an agent starts (the protocol's subagents, which the bridge says the app shows):
//! each runs in a session of its own, which its agent announces before anything of it
//! (`subagent_update`) and says how it stands by after. Its row goes in the conversation's own
//! log, where it was started. Of what it says and does, only what its row says is kept
//! (ADR-0026): how many steps it took, the last of them in its agent's own words for what the
//! step is for, the files they changed, and when it began and ended. What it is told and what
//! it sends back are the agent's to pass on.

use super::{list_at, step_of, text_at};
use crate::sessions::history::{did, Child, Held, Part, Sub, SubState};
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
    // What an agent says again as it takes up an earlier conversation happened then, not now.
    let again = held.again.is_some();
    let now = held.now.filter(|_| !again);
    if is_new(held, &id) {
        begins(held, (session, &id), (now, again));
    }
    if let Some(child) = held.agents.get_mut(&id) {
        patched(child, update, (now, again));
    }
    held.refresh(&id);
}

/// The agent `id` was started in the session `session`, at `now`: its row goes where it was
/// started. One first told of `again`, as an earlier conversation is taken up, is not at work,
/// whatever else is said of it: it went with the agent that ran it.
fn begins(held: &mut Held, (session, id): (Option<&str>, &str), (now, again): Stood) {
    // One an agent left started is left with it, and has no row in the conversation that
    // shows: nothing it says after would change it.
    let left = session
        .filter(|session| *session != id)
        .and_then(|session| held.agents.get(session))
        .is_some_and(|parent| parent.left);
    let row = if left {
        (usize::MAX, 0)
    } else {
        placed(held, id)
    };
    let child = Child {
        row,
        title: String::new(),
        about: String::new(),
        state: if again {
            SubState::Stopped
        } else {
            SubState::Working
        },
        cancels: false,
        left,
        told: Vec::new(),
        calls: Vec::new(),
        last: String::new(),
        described: false,
        files: std::collections::BTreeSet::new(),
        began: now,
        ended: None,
    };
    held.agents.insert(id.to_owned(), child);
}

/// When an update is of, as milliseconds since 1970 when known, and whether it is said `again`
/// as an earlier conversation is taken up.
type Stood = (Option<u64>, bool);

/// Takes in what `update` says of `child` at `now`: its title, its kind, whether it can be
/// stopped alone, and how it stands. One told of `again` was at work when the agent that ran it
/// went, with it.
fn patched(child: &mut Child, update: &Value, (now, again): Stood) {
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
        let state = match state_of(state) {
            busy if again && busy.busy() => SubState::Stopped,
            state => state,
        };
        stands(child, state, now);
    }
}

/// `child` stands as `state` from `now`: one that goes to work again begins then, and one that
/// stops working ends then.
fn stands(child: &mut Child, state: SubState, now: Option<u64>) {
    match (child.state.busy(), state.busy()) {
        (false, true) => (child.began, child.ended) = (now, None),
        (true, false) => child.ended = now,
        _ => {}
    }
    child.state = state;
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

/// Puts the row of the agent `id` in the conversation's own log: in the part that lists those
/// started last, when nothing was said or done since, else in a part of its own. Where it is.
fn placed(held: &mut Held, id: &str) -> (usize, usize) {
    let log = &mut held.log;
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
        began: None,
        ended: None,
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

/// An update of the session of the agent `id`, one started in the conversation: a step its
/// tools take, which it `begins` (`tool_call`), or more of one (`tool_call_update`). Anything
/// else it says is its own.
pub(super) fn works(id: &str, update: &Value, held: &mut Held) {
    let begins = match text_at(update, "/sessionUpdate") {
        Some("tool_call") => true,
        Some("tool_call_update") => false,
        _ => return,
    };
    stepped(id, update, begins, held);
}

/// The agent `id` started in the conversation takes the step `step` tells of, or says more of
/// it unless it `begins` it: its row counts the step, says it as the last, and counts the
/// files it changes. A step said again as begun is said more of.
pub(super) fn stepped(id: &str, step: &Value, begins: bool, held: &mut Held) {
    let (Some(child), Some(call)) = (held.agents.get_mut(id), text_at(step, "/toolCallId")) else {
        return;
    };
    let known = child.calls.iter().any(|known| known == call);
    if begins && !known {
        child.calls.push(call.to_owned());
        (child.last, child.described) = (String::new(), false);
    }
    // What the step is called counts only while it is the last.
    if child.calls.last().is_some_and(|last| last == call) {
        let (words, described) = words_of(step);
        let better = described || !child.described;
        if let Some(words) = words.filter(|words| better && *words != child.last) {
            (child.last, child.described) = (words, described);
        }
    }
    let changed = list_at(step, "/content").filter_map(|item| {
        let path = (text_at(item, "/type") == Some("diff")).then(|| text_at(item, "/path"));
        path.flatten().filter(|path| !path.is_empty())
    });
    child.files.extend(changed.map(str::to_owned));
    held.refresh(id);
}

/// What `step` is in words: what its agent said it is for (Claude's `description`), which says
/// it is that (`true`); else what its agent calls it. `None` when it says neither.
fn words_of(step: &Value) -> (Option<String>, bool) {
    let said = |at: &str| {
        text_at(step, at)
            .map(step_of)
            .filter(|words| !words.is_empty())
    };
    match said("/rawInput/description") {
        Some(purpose) => (Some(purpose), true),
        None => (said("/title"), false),
    }
}

/// A message between an agent and one it started, as either's session tells it (each tells it,
/// by the same id). The first an agent is told is what it is to do; one told after is the agent
/// that started it writing to it again, which the conversation says as a step when that is the
/// conversation's own agent. What either sends back is that agent's to pass on.
pub(super) fn message(update: &Value, held: &mut Held) {
    let (Some(message), Some(to)) = (
        text_at(update, "/messageId"),
        text_at(update, "/recipientSessionId"),
    ) else {
        return;
    };
    let from = text_at(update, "/senderSessionId");
    let by_own = from.is_none_or(|from| !held.agents.contains_key(from));
    let Some(child) = held.agents.get_mut(to).filter(|_| from != Some(to)) else {
        return;
    };
    if child.told.iter().any(|told| told == message) {
        return;
    }
    let again = !child.told.is_empty();
    child.told.push(message.to_owned());
    if again && by_own && !child.title.is_empty() {
        let language = crate::ffi::interface_language();
        let wrote = strings::format(
            language,
            strings::key::SESSIONS_AGENT_WROTE,
            &[("name", &child.title)],
        );
        did(&mut held.log.parts, step_of(&wrote));
    }
}

/// The agent that asked what `got` asks: one started in the conversation, by its id and title,
/// when the request is of its session; `None` for the conversation's own agent.
pub(super) fn asker(got: &Value, held: &Held) -> Option<(String, String)> {
    let session = text_at(got, "/params/sessionId")?;
    let child = held.agents.get(session)?;
    Some((session.to_owned(), child.title.clone()))
}

/// The bridge went, and with it the agents its agent started: each still at work or waiting is
/// stopped, and ends then.
pub(super) fn gone(held: &mut Held) {
    let now = held.now;
    let busy: Vec<String> = held
        .agents
        .iter()
        .filter(|(_, child)| child.state.busy())
        .map(|(id, _)| id.clone())
        .collect();
    for id in busy {
        if let Some(child) = held.agents.get_mut(&id) {
            stands(child, SubState::Stopped, now);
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
