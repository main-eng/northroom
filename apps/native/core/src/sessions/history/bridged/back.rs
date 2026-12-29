//! Going back in a conversation: the places the agent can go back to, each before something
//! the person said, and what is read once it went back to one. The bridge notes each place
//! with the request it gave the agent those words by (`northroom_bridge::client`); an agent
//! that says an earlier conversation again names each place right after the words it is
//! before. Once the agent answers that it went back, what was said from those words on is
//! read no longer, as the agent holds none of it; a step says so, and that files were kept.
//! Once it compacts its context it goes back to nothing said before that.

use super::{step_of, text_at};
use crate::sessions::history::{did, Aloud, Going, Held, Log, Part};
use crate::strings;
use serde_json::Value;
use std::collections::BTreeMap;

/// The request the bridge has the agent go back by, and the update an agent names a place by
/// (the protocol's, a draft Claude's adapter takes, 2026-12-20).
pub(super) const GOES_BACK: &str = "session/rewind";
pub(super) const PLACE: &str = "cursor_update";

/// The bridge gave the agent what the person said, the log's last part, by request `id`.
pub(super) fn said(id: Option<&Value>, log: &mut Log) {
    let (Some(id), Some(part)) = (id.and_then(Value::as_u64), log.parts.len().checked_sub(1))
    else {
        return;
    };
    log.said_by.insert(id, part);
}

/// The bridge notes a place the agent can go `back` to: before what the person said by the
/// request the note names.
pub(super) fn noted(back: &Value, log: &mut Log) {
    let said = back.get("said").and_then(Value::as_u64);
    let part = said.and_then(|said| log.said_by.get(&said).copied());
    if let (Some(part), Some(place)) = (part, text_at(back, "/to")) {
        place_before(part, place, log);
    }
}

/// The agent names a place in `update`. One it can go back to no longer is taken out. One it
/// can, named while it says an earlier conversation again, is before what the person said
/// last, whose words it follows; named in a turn, it is the bridge's to note (`noted`).
pub(super) fn placed(update: &Value, held: &mut Held) {
    let Some(place) = text_at(update, "/cursorId") else {
        return;
    };
    let goes_back = update.pointer("/capabilities/rewind");
    let log = &mut held.log;
    if !goes_back.is_some_and(Value::is_object) {
        log.backs.retain(|_, known| known != place);
        return;
    }
    let last = log.parts.len().checked_sub(1);
    let said = last.filter(|last| matches!(log.parts[*last], Part::You { .. }));
    if let (true, Some(part)) = (held.again.is_some(), said) {
        place_before(part, place, log);
    }
}

/// `place` is before part `part`, and before no other.
fn place_before(part: usize, place: &str, log: &mut Log) {
    log.backs.retain(|_, known| known != place);
    log.backs.insert(part, place.to_owned());
}

/// The bridge asks the agent, in `sent`, to go back to a place: what there is from the part
/// it is before up to here goes once the agent says it did.
pub(super) fn asked(sent: &Value, log: &mut Log) {
    let place = text_at(sent, "/params/cursorId");
    let from = place.and_then(|place| log.backs.iter().find(|(_, known)| *known == place));
    let Some((from, _)) = from else {
        return;
    };
    log.going = Some(Going {
        request: sent.get("id").cloned().unwrap_or(Value::Null),
        from: *from,
        to: log.parts.len(),
    });
}

/// The agent answered `got`: when it is the request to go back and says it did, the parts
/// from the one it went back to before, up to those there were when it was asked, are read
/// no longer. One it refused changes nothing: the bridge notes why.
pub(super) fn answered(got: &Value, held: &mut Held) {
    let asked = held.log.going.as_ref().map(|going| &going.request);
    if asked.is_none() || asked != got.get("id") {
        return;
    }
    let Some(going) = held.log.going.take() else {
        return;
    };
    if got.get("result").is_some() {
        cut(held, going.from, going.to);
    }
}

/// The agent's conversation is another than the one its places were in: none can be gone
/// back to.
pub(super) fn forgotten(log: &mut Log) {
    log.backs.clear();
    log.going = None;
}

/// The agent compacted its context, as `update` says once it is done: it holds what was said
/// before only as a summary, and goes back to none of it (Claude's adapter refuses a place
/// before its newest compaction).
pub(super) fn compacted(update: &Value, log: &mut Log) {
    if text_at(update, "/status") == Some("completed") {
        log.backs.clear();
    }
}

/// A bridge begins or ends: its requests went with it, the next one's are numbered anew.
pub(super) fn begun(log: &mut Log) {
    log.said_by.clear();
    log.going = None;
}

/// Takes the parts from `from` up to `to` out of what is read, with a step in their place
/// that says the conversation went back; what was said after `to` follows it. Who shows the
/// parts begins again.
fn cut(held: &mut Held, from: usize, to: usize) {
    let log = &mut held.log;
    let to = to.clamp(from, log.parts.len());
    let after: Vec<Part> = log.parts.drain(to..).collect();
    log.parts.truncate(from);
    let language = crate::ffi::interface_language();
    let went = strings::text(language, strings::key::SESSIONS_AGENT_WENT_BACK);
    did(&mut log.parts, step_of(went));
    let kept = log.parts.len();
    log.parts.extend(after);
    let now_at = |part: usize| match part {
        part if part < from => Some(part),
        part if part >= to => Some(part - to + kept),
        _ => None,
    };
    moved(log, &now_at);
    moved_rows(held, &now_at);
    held.replaced += 1;
}

/// Where each part is now, for what the `log` keeps by part: what was kept of the parts taken
/// out goes with them, and the turn they ended in is over.
fn moved(log: &mut Log, now_at: &dyn Fn(usize) -> Option<usize>) {
    let step_at = |(part, step): (usize, usize)| Some((now_at(part)?, step));
    log.steps = within(std::mem::take(&mut log.steps), |id, at| {
        Some((id, step_at(at)?))
    });
    log.compactions = within(std::mem::take(&mut log.compactions), |id, at| {
        Some((id, step_at(at)?))
    });
    log.holds = within(std::mem::take(&mut log.holds), |at, held| {
        Some((step_at(at)?, held))
    });
    log.failed = std::mem::take(&mut log.failed)
        .into_iter()
        .filter_map(step_at)
        .collect();
    log.changed = within(std::mem::take(&mut log.changed), |part, change| {
        Some((now_at(part)?, change))
    });
    log.backs = within(std::mem::take(&mut log.backs), |part, place| {
        Some((now_at(part)?, place))
    });
    log.said_by = within(std::mem::take(&mut log.said_by), |id, part| {
        Some((id, now_at(part)?))
    });
    log.plans.clear();
    log.aloud = Aloud {
        person: log.aloud.person.and_then(now_at),
        voice: log.aloud.voice.and_then(now_at),
        writes: log.aloud.writes.and_then(now_at),
    };
    (log.thinks, log.saying, log.parted) = (None, None, true);
}

/// `kept` with each entry as `now` has it, without those it has no more.
fn within<K: Ord, V>(
    kept: BTreeMap<K, V>,
    mut now: impl FnMut(K, V) -> Option<(K, V)>,
) -> BTreeMap<K, V> {
    kept.into_iter()
        .filter_map(|(key, value)| now(key, value))
        .collect()
}

/// Where each part is now, for the rows of the agents started in the conversation and the
/// steps the agent asks leave for: an agent whose row went is left, as its row shows no more.
fn moved_rows(held: &mut Held, now_at: &dyn Fn(usize) -> Option<usize>) {
    for child in held.agents.values_mut() {
        match now_at(child.row.0) {
            Some(part) => child.row.0 = part,
            None => child.left = true,
        }
    }
    for ask in &mut held.live.asks {
        ask.step = ask
            .step
            .and_then(|(part, step)| Some((now_at(part)?, step)));
    }
}
