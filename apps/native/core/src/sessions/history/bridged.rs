//! A conversation read from the log the app's bridge keeps of it (`northroom_bridge::log`):
//! every message the bridge and the agent sent each other in the Agent Client Protocol, and
//! the bridge's own notes. What the person said is the prompts the bridge sent; what the agent
//! said and did is the updates it sent back; and what it offers and asks now (`Live`) is
//! what its latest messages say of its commands, its options, its requests for leave and its
//! questions.

mod account;
mod agents;
mod aloud;
mod asked;
mod back;
mod plans;
mod steps;

use super::{did, with_names, Call, Command, Earlier, Held, Kind, Leaving, Log, Part, Picture};
use super::{Aloud, Voice, SWITCHED_OFF, SWITCHED_ON};
use super::{Limit, Role, Setting, Stands, Value as Offered, LIMIT_NEAR_PERCENT};
use super::{STEP_MOST_CHARS, TEXT_MOST_CHARS};
use crate::sessions::shortened;
use crate::strings;
use crate::workspace::{media_of_extension, Media};
use northroom_bridge::attach::path_at;
use northroom_bridge::log::{AT, GOT, KEPT, NOTE, SENT};
use serde_json::Value;
use std::path::Path;

/// The notice an agent takes a request back by (`northroom_bridge::client::WITHDRAWN`, which
/// only a system with a bridge has).
const WITHDRAWN: &str = "$/cancel_request";
/// The requests an agent takes up an earlier conversation by, and the one it begins a new one
/// by.
const TAKES_UP: [&str; 2] = ["session/load", "session/resume"];
const BEGINS: &str = "session/new";
/// The notice an agent tells how the limits of the person's plan stand by (Claude's and
/// Codex's adapters, 2026-12-20; a draft of the protocol's).
const LIMITS: &str = "quota/status_update";
/// The requests that give the agent what the person said: as a turn, or into the turn it is in
/// (`northroom_bridge::client`, Claude's and Codex's adapters' own request).
const PROMPTS: [&str; 2] = ["session/prompt", "_session/steering"];
/// The most earlier conversations kept to offer.
const EARLIER_MOST: usize = 50;
/// How full of a hundred the agent's context is when the conversation says so: at each of
/// these, once as it is passed.
const FULL_TOLD: [u64; 2] = [80, 90];

/// One line of the log, written when it says, when it does.
pub(super) fn line(line: &Value, held: &mut Held) {
    held.now = line.get(AT).and_then(Value::as_u64);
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
    shortened(&one_line(words), STEP_MOST_CHARS)
}

// MARK: What the bridge sent

/// A prompt is what the person said, where they said it: logged then, whether the agent took it
/// at once, into the turn it was in or as a turn once that ended. An answer to something the
/// agent asked settles it, and answers to its questions are what the person said too.
fn sent_by_bridge(sent: &Value, held: &mut Held) {
    let method = text_at(sent, "/method");
    if method.is_some_and(|method| PROMPTS.contains(&method)) {
        if let Some(prompted) = prompted(sent) {
            said(prompted, held);
            back::said(sent.get("id"), &mut held.log);
        }
    } else if method == Some(back::GOES_BACK) {
        back::asked(sent, &mut held.log);
    } else if let Some(opens) =
        method.filter(|method| TAKES_UP.contains(method) || *method == BEGINS)
    {
        opening(opens, sent.get("id"), held);
    } else if method.is_none() {
        settle(held, sent.get("id"));
        if let Some(text) = asked::answered(sent) {
            held.log.parts.push(Part::You {
                text,
                pictures: Vec::new(),
            });
        }
    }
}

/// The bridge asks the agent to open a conversation by `method`, as request `id`: an earlier
/// one, which it says again when it loads it, or a new one.
fn opening(method: &str, id: Option<&Value>, held: &mut Held) {
    let id = id.cloned().unwrap_or(Value::Null);
    // The request an earlier conversation is said again for, once it was noted.
    if held.again == Some(Value::Null) && method != BEGINS {
        held.again = Some(id.clone());
    }
    // The request that opens the conversation the person went to.
    if let Some(leaving) = held.leaving.as_mut().filter(|left| left.request.is_null()) {
        (leaving.request, leaving.begun) = (id, method == BEGINS);
    }
}

/// The person said `part`. While the agent has yet to open the conversation they went to, the
/// one left keeps it too: the bridge gives it to that one when the other is not opened.
fn said(part: Part, held: &mut Held) {
    if let Some(leaving) = held.leaving.as_mut() {
        leaving.said.push(part.clone());
    }
    held.log.parts.push(part);
}

/// What the person said in the prompt `sent`: their words, under them the names of the files
/// they attached, and the pictures among those apart. `None` for nothing.
fn prompted(sent: &Value) -> Option<Part> {
    let mut words = Vec::new();
    let mut files = Vec::new();
    let mut pictures = Vec::new();
    for block in list_at(sent, "/params/prompt") {
        match text_at(block, "/type") {
            Some("text") => words.extend(text_at(block, "/text")),
            Some("resource_link") => match linked_picture(block) {
                Some(picture) => pictures.push(picture),
                None => files.extend(text_at(block, "/name")),
            },
            Some("image") => pictures.extend(picture(block)),
            _ => {}
        }
    }
    let text = with_names(words.join("\n").trim(), files.into_iter());
    let text = super::said(&text).unwrap_or_default();
    (!text.is_empty() || !pictures.is_empty()).then_some(Part::You { text, pictures })
}

/// The picture that `block` gave the agent: the file the bridge kept of it, else, in a log from
/// before it kept them, the one it was sent from.
fn picture(block: &Value) -> Option<Picture> {
    let from = text_at(block, "/uri");
    let kept = text_at(block, &format!("/{KEPT}")).map(str::to_owned);
    let sent_from = || from.map(|from| path_at(from).unwrap_or_else(|| from.to_owned()));
    Some(Picture {
        path: kept.or_else(sent_from)?,
        name: from.map(named).unwrap_or_default(),
    })
}

/// The picture the link `block` leads to: one the agent takes only as a file, or that was sent
/// before it said what it takes. `None` for a link to anything else.
fn linked_picture(block: &Value) -> Option<Picture> {
    let picture = picture(block)?;
    let ending = Path::new(&picture.name).extension()?.to_str()?;
    let is_one = media_of_extension(&ending.to_lowercase()) == Some(Media::Image);
    is_one.then_some(picture)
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
        Some("session/update") => updated(&got["params"], held),
        Some("session/request_permission") => asked::leave(got, held),
        Some(asked::QUESTIONS) => asked::questions(got, held),
        Some(WITHDRAWN) => settle(held, got.pointer("/params/requestId")),
        Some(LIMITS) => limited(&got["params"], held),
        Some(account::TOLD) => account::told(&got["params"], held),
        Some(_) => {}
        None => {
            // Answered either way, the earlier conversation has been said again.
            if held.again.is_some() && held.again.as_ref() == got.get("id") {
                held.again = None;
            }
            went(got, held);
            back::answered(got, held);
            answered(&got["result"], held);
        }
    }
}

/// Takes in how the agent says the limits of the person's plan stand: every meter of every
/// pool it tells of, in its order, in place of those it told of before.
fn limited(params: &Value, held: &mut Held) {
    let mut limits: Vec<Limit> = Vec::new();
    for pool in list_at(params, "/pools") {
        for meter in list_at(pool, "/meters") {
            limits.extend(limit(pool, meter, &limits));
        }
    }
    if limits != held.live.limits {
        held.live.limits = limits;
        held.live.revision += 1;
    }
}

/// One meter of a pool as a limit. It is called what the agent calls the meter, or what it
/// calls the pool when a limit `told` of already has the meter's name: Claude's adapter calls
/// the week's limit of the plan and the week's limit of one model both "Weekly limit". `None`
/// for one called nothing.
fn limit(pool: &Value, meter: &Value, told: &[Limit]) -> Option<Limit> {
    let named = |name: &&str| !name.is_empty() && !told.iter().any(|limit| limit.name == *name);
    let name = [text_at(meter, "/label"), text_at(pool, "/label")]
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(named)?;
    let used = meter.pointer("/usedPercent").and_then(Value::as_f64);
    // Never a hundred until it is: 99.6 of a limit is not all of it.
    let used_percent = used.map(|used| used.clamp(0.0, 100.0).floor() as u8);
    let stands = match (text_at(meter, "/status"), used_percent) {
        (Some("exceeded"), _) | (_, Some(100)) => Stands::Reached,
        (Some("warning"), _) => Stands::Near,
        (_, Some(used)) if used >= LIMIT_NEAR_PERCENT => Stands::Near,
        _ => Stands::Free,
    };
    Some(Limit {
        name: name.to_owned(),
        used_percent,
        resets: text_at(meter, "/resetsAt").unwrap_or("").to_owned(),
        stands,
    })
}

/// An answer of the agent's: the options and modes it has when it gives them, as it does
/// when a conversation opens and when one of them is set, and the end of its turn.
pub(super) fn answered(result: &Value, held: &mut Held) {
    if result.get("agentCapabilities").is_some() {
        account::begun(result, held);
    }
    if result.get("configOptions").is_some_and(Value::is_array) {
        set_options(result, held);
    }
    if let Some(modes) = result.get("modes").filter(|value| value.is_object()) {
        set_modes(modes, held);
    }
    if result.get("sessions").is_some_and(Value::is_array) {
        set_earlier(result, held);
    }
    if result.get("stopReason").is_some() {
        turn_ended(held);
    }
}

/// The agent's turn ended: what it planned, and thought, was that turn's, what it says next is
/// a part of its own, and what it asked went with it. An agent it started may work on, and what
/// that asks waits.
fn turn_ended(held: &mut Held) {
    held.log.plans.clear();
    (held.log.thinks, held.log.parted) = (None, true);
    held.log.aloud.writes = None;
    if held.live.asks.iter().any(|ask| ask.by.is_none()) {
        held.live.asks.retain(|ask| ask.by.is_some());
        held.live.revision += 1;
    }
}

/// An update of the agent's, by the session it is of: the conversation's own, or that of an
/// agent started in it, whose row it changes.
fn updated(params: &Value, held: &mut Held) {
    let update = &params["update"];
    let session = text_at(params, "/sessionId");
    match text_at(update, "/sessionUpdate") {
        Some("subagent_update") => return agents::announced(session, update, held),
        Some("session_message") => return agents::message(update, held),
        _ => {}
    }
    match session.filter(|session| held.agents.contains_key(*session)) {
        Some(agent) => agents::works(agent, update, held),
        None => updated_here(update, held),
    }
}

/// An update of the conversation's own agent's: what it says and does, and what it offers.
fn updated_here(update: &Value, held: &mut Held) {
    if of_log(update, &mut held.log) {
        return;
    }
    match text_at(update, "/sessionUpdate") {
        Some("user_message_chunk") if held.again.is_some() => {
            said_before(text_at(update, "/content/text"), held);
        }
        Some("usage_update") => fills(update, &mut held.log),
        Some("available_commands_update") => lists(update, held),
        Some("config_option_update") => set_options(update, held),
        Some("current_mode_update") => in_mode(text_at(update, "/currentModeId"), held),
        Some(back::PLACE) => back::placed(update, held),
        _ => {}
    }
}

/// Takes in an update that says what an agent said, did and planned, in its `log`. False for
/// an update that says something else.
fn of_log(update: &Value, log: &mut Log) -> bool {
    match text_at(update, "/sessionUpdate") {
        Some("agent_message_chunk") => {
            let message = text_at(update, "/messageId");
            says(text_at(update, "/content/text"), message, log);
        }
        Some("agent_thought_chunk") => steps::thinks(text_at(update, "/content/text"), log),
        Some("tool_call") => steps::does(update, log),
        Some("tool_call_update") => steps::does_more(update, log),
        Some("notice") => steps::noticed(update, log),
        Some("compaction_update") => {
            steps::compacted(update, log);
            emptied(update, log);
            back::compacted(update, log);
        }
        Some("compaction_summary_chunk") => steps::summed_up(update, log),
        Some("plan") => plans::listed(update, log),
        Some("plan_update") => plans::updated(&update["plan"], log),
        Some("plan_removed") => plans::removed(text_at(update, "/planId"), log),
        _ => return false,
    }
    true
}

/// The agent says `more`: its words as they come, added to what it is saying, unless they are
/// of another `message` than those, which begins a part of its own.
fn says(more: Option<&str>, message: Option<&str>, log: &mut Log) {
    let Some(more) = more.filter(|more| !more.is_empty()) else {
        return;
    };
    log.thinks = None;
    if aloud::writes_on(more, message, log) {
        return;
    }
    // What it plans is its own part, not words to add to; nor is another message, nor words
    // after the turn ended.
    let planned = log.plans.values().any(|plan| plan + 1 == log.parts.len());
    let another = matches!((message, log.saying.as_deref()), (Some(new), Some(was)) if new != was);
    if message.is_some() {
        log.saying = message.map(str::to_owned);
    }
    let parted = std::mem::take(&mut log.parted);
    if let (false, false, false, Some(Part::Said { text })) =
        (planned, another, parted, log.parts.last_mut())
    {
        if text.len() < TEXT_MOST_CHARS {
            text.push_str(more);
        }
        return;
    }
    let begins = more.trim_start();
    // A part that has only blanks yet begins with the words that come after them.
    log.parted = begins.is_empty();
    if !begins.is_empty() {
        let text = begins.to_owned();
        log.parts.push(Part::Said { text });
    }
}

/// What the person said in an earlier conversation, as the agent says it again: its words
/// as they come. Only an earlier conversation's: what the person says in this one is the
/// prompts the bridge sent, which an agent may say back too.
fn said_before(more: Option<&str>, held: &mut Held) {
    let Some(more) = more.filter(|more| !more.is_empty()) else {
        return;
    };
    if let Some(Part::You { text, .. }) = held.log.parts.last_mut() {
        if text.len() < TEXT_MOST_CHARS {
            text.push_str(more);
        }
        return;
    }
    let text = more.trim_start().to_owned();
    if !text.is_empty() {
        held.log.parts.push(Part::You {
            text,
            pictures: Vec::new(),
        });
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

/// `words` as one line.
fn one_line(words: &str) -> String {
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// How much of its context the agent has used: a step says so as it passes each of
/// `FULL_TOLD`, and again only once it has been under it.
fn fills(update: &Value, log: &mut Log) {
    let count = |at: &str| update.pointer(at).and_then(Value::as_u64);
    let (Some(used), Some(size)) = (count("/used"), count("/size").filter(|size| *size > 0)) else {
        return;
    };
    let full = used.saturating_mul(100) / size;
    let passed = FULL_TOLD.iter().rev().find(|told| full >= **told);
    let passed = passed.copied().unwrap_or(0);
    if passed > log.full {
        let step = strings::format(
            crate::ffi::interface_language(),
            strings::key::SESSIONS_AGENT_FULL,
            &[("percent", &full.to_string())],
        );
        did(&mut log.parts, step);
    }
    log.full = passed;
    log.filled = (passed > 0).then_some(full);
}

/// The agent compacted its context: it is no longer nearly full, whatever it last said, and a
/// step says so again once it fills again.
fn emptied(update: &Value, log: &mut Log) {
    if text_at(update, "/status") == Some("completed") {
        (log.full, log.filled) = (0, None);
    }
}

/// The agent said which commands it takes: those `update` lists.
pub(super) fn lists(update: &Value, held: &mut Held) {
    held.live.commands = list_at(update, "/availableCommands")
        .filter_map(|command| {
            Some(Command {
                name: text_at(command, "/name")?.to_owned(),
                input: command.get("input").is_some_and(Value::is_object),
                about: text_at(command, "/description").unwrap_or("").to_owned(),
            })
        })
        .collect();
    held.live.revision += 1;
}

/// The agent's options as `from` gives them, all of them: those the person sets by name.
fn set_options(from: &Value, held: &mut Held) {
    let mut settings: Vec<_> = list_at(from, "/configOptions")
        .filter_map(setting)
        .collect();
    // A provider can offer the model as a config option and modes separately.
    if !settings.iter().any(|setting| setting.id == "mode") {
        let modes = held.live.settings.drain(..);
        settings.extend(modes.filter(|setting| setting.kind == Kind::Mode));
    }
    held.live.settings = settings;
    held.live.revision += 1;
}

fn setting(option: &Value) -> Option<Setting> {
    // Categories are optional. Claude's agent picker has none, and Codex
    // supplies its own for collaboration mode. The id is what the bridge sends.
    let id = text_at(option, "/id")?;
    if id.is_empty() || id.contains(['/', '\0']) || id.contains(char::is_whitespace) {
        return None;
    }
    let (kind, values, current) = match text_at(option, "/type") {
        Some("select") => (
            Kind::Choice,
            chosen(option),
            text_at(option, "/currentValue"),
        ),
        Some("boolean") => (Kind::Switch, switched(), switched_to(option)),
        _ => return None,
    };
    if values.is_empty() {
        return None;
    }
    Some(Setting {
        id: id.to_owned(),
        name: text_at(option, "/name").unwrap_or("").to_owned(),
        current: current.unwrap_or("").to_owned(),
        values,
        kind,
        role: role(text_at(option, "/category")),
    })
}

/// What an option chooses, by the `category` the protocol gives it. One with none, or one of
/// an agent's own, is the agent's to explain.
fn role(category: Option<&str>) -> Role {
    match category {
        Some("model") => Role::Model,
        Some("thought_level") => Role::Effort,
        Some("mode") => Role::Mode,
        Some(_) | None => Role::Other,
    }
}

/// The values an option set to one of them lists: plainly, or in groups of them.
fn chosen(option: &Value) -> Vec<Offered> {
    list_at(option, "/options")
        .flat_map(|value| match value.get("options") {
            Some(_) => list_at(value, "/options").collect::<Vec<_>>(),
            None => vec![value],
        })
        .filter_map(|value| offered(value, "/value"))
        .collect()
}

/// The two values of an option the agent turns on and off, in the words of the interface.
fn switched() -> Vec<Offered> {
    let language = crate::ffi::interface_language();
    [
        (SWITCHED_ON, strings::key::SESSIONS_AGENT_ON),
        (SWITCHED_OFF, strings::key::SESSIONS_AGENT_OFF),
    ]
    .into_iter()
    .map(|(id, name)| Offered {
        id: id.to_owned(),
        name: strings::text(language, name).to_owned(),
        about: String::new(),
    })
    .collect()
}

/// Which of those values an option the agent turns on and off has now.
fn switched_to(option: &Value) -> Option<&'static str> {
    let on = option.get("currentValue")?.as_bool()?;
    Some(if on { SWITCHED_ON } else { SWITCHED_OFF })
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
    if held
        .live
        .settings
        .iter()
        .any(|setting| setting.id == "mode" && setting.kind != Kind::Mode)
    {
        return;
    }
    held.live
        .settings
        .retain(|setting| setting.kind != Kind::Mode);
    held.live.revision += 1;
    let values: Vec<Offered> = list_at(modes, "/availableModes")
        .filter_map(|mode| offered(mode, "/id"))
        .collect();
    if values.is_empty() {
        return;
    }
    held.live.settings.push(Setting {
        id: "mode".to_owned(),
        name: String::new(),
        current: text_at(modes, "/currentModeId").unwrap_or("").to_owned(),
        values,
        kind: Kind::Mode,
        role: Role::Mode,
    });
}

fn in_mode(mode: Option<&str>, held: &mut Held) {
    let modes = held
        .live
        .settings
        .iter_mut()
        .find(|setting| setting.kind == Kind::Mode);
    if let (Some(mode), Some(modes)) = (mode, modes) {
        mode.clone_into(&mut modes.current);
        held.live.revision += 1;
    }
}

// MARK: What the bridge notes

/// A note of the bridge's the person should see is a step: that the agent's program is being
/// fetched, that the agent is being signed in to or the person was signed out of it, that the
/// conversation could not be taken up and was begun anew, that an earlier one is taken up,
/// and what failed. A place the agent can go back to is kept with what was said there
/// (`back::noted`). That the person cleared the conversation, or took up an earlier one, puts
/// the one shown by (`leave`). The ways of signing in it lists are asked of the person
/// (`account::asked`), and a page the agent sends them to is shown (`asked::page`), as is what
/// it says as it signs them in (`asked::says`).
fn noted(note: &Value, held: &mut Held) {
    // Its agent went with a bridge that ended, as one that begins has a new one.
    if let Some(opened) = note.get("opened") {
        held.agent = agents::named(text_at(opened, "/agent").unwrap_or(""));
        starts_with(opened, held);
        return begun(held);
    }
    if note.get("ended").is_some() {
        return begun(held);
    }
    if let Some(ways) = note.pointer("/sign-in/ways") {
        return account::asked(note, ways, held);
    }
    if let Some(page) = note.get("page") {
        return asked::page(page, held);
    }
    if let Some(lines) = note.get("says") {
        return asked::says(lines, held);
    }
    if let Some(place) = note.get("back") {
        return back::noted(place, &mut held.log);
    }
    if let Some(settles) = note.get("settles").and_then(Value::as_bool) {
        held.live.settles = settles;
        held.live.revision += 1;
        return;
    }
    if let Some(voice) = note.get("voice") {
        return voiced(voice, held);
    }
    let step = signing_noted(note, held).or_else(|| conversation_noted(note, held));
    if let Some(step) = step {
        did(&mut held.log.parts, step_of(&step));
    }
}

/// What the command the bridge `opened` the conversation for asks of it (`Live::asked`).
fn starts_with(opened: &Value, held: &mut Held) {
    let sets = opened.get("sets").and_then(Value::as_object);
    let sets = sets.into_iter().flatten();
    let asked: Vec<_> = sets
        .filter_map(|(id, value)| Some((id.clone(), value.as_str()?.to_owned())))
        .collect();
    if asked != held.live.asked {
        held.live.asked = asked;
        held.live.revision += 1;
    }
}

/// Something of the agent's voice: whether it has one, how a call stands, or what is said aloud
/// (`aloud`).
fn voiced(voice: &Value, held: &mut Held) {
    if aloud::said(voice, held) {
        return;
    }
    let text = |at: &str| text_at(voice, at).map(str::to_owned);
    if let Some(offers) = voice.get("offers").and_then(Value::as_bool) {
        held.live.voice.offers = offers;
    } else if let Some(id) = text("/call") {
        held.live.voice.call = Some(Call {
            id,
            answer: text("/answer"),
            over: text("/over"),
        });
        if voice.get("over").is_some() {
            (held.log.aloud.person, held.log.aloud.voice) = (None, None);
        }
    }
    held.live.revision += 1;
}

/// The step a note about signing in or out is: the agent is signing the person in the way
/// they picked or the only way it has, so they are asked for none; it has not said where, so a
/// browser is where; or it signed them out.
fn signing_noted(note: &Value, held: &mut Held) -> Option<String> {
    let language = crate::ffi::interface_language();
    if let Some(name) = text_at(note, "/signing-in") {
        account::picked(held);
        let key = strings::key::SESSIONS_AGENT_SIGNING_IN;
        return Some(strings::format(language, key, &[("name", name)]));
    }
    if note.get("signing-in-there").is_some() {
        let key = strings::key::SESSIONS_AGENT_SIGNING_IN_THERE;
        return Some(strings::text(language, key).to_owned());
    }
    note.get("signed-out")?;
    account::signed_out(held);
    Some(strings::text(language, strings::key::SESSIONS_AGENT_SIGNED_OUT).to_owned())
}

/// The step a note about the conversation is, where it is one.
fn conversation_noted(note: &Value, held: &mut Held) -> Option<String> {
    let language = crate::ffi::interface_language();
    if note.get("anew").is_some() {
        // Its places were in the conversation that could not be taken up.
        back::forgotten(&mut held.log);
        return Some(strings::text(language, strings::key::SESSIONS_AGENT_ANEW).to_owned());
    }
    if note.get("earlier").is_some() {
        // What follows is the earlier conversation, said again and then gone on with, under
        // a line that says what it is: an agent that takes one up unseen says none of it.
        leave(held);
        held.again = Some(Value::Null);
        return Some(strings::text(language, strings::key::SESSIONS_AGENT_EARLIER).to_owned());
    }
    if note.get("fresh").is_some() {
        // What follows is a new conversation, with nothing of this one.
        leave(held);
        return None;
    }
    text_at(note, "/error/text").map(str::to_owned)
}

/// A bridge begins, as the session starts and each time it is started again, or ends: its
/// agent asks nothing. What an earlier bridge's agent asked and was never answered went with
/// that bridge, as did a call with it and the turn it was in: asked on, it would be answered to nobody, or to
/// another request the next agent gave the same number. A conversation the person went to
/// that its agent never said it opened was not: the next bridge opens the one left.
fn begun(held: &mut Held) {
    let voice = std::mem::take(&mut held.live.voice);
    if !held.live.asks.is_empty() || held.live.settles || voice != Voice::default() {
        held.live.asks.clear();
        held.live.settles = false;
        held.live.revision += 1;
    }
    stay(held);
    back::begun(&mut held.log);
    (held.again, held.log.thinks) = (None, None);
    held.log.aloud = Aloud::default();
    held.log.plans.clear();
    agents::gone(held);
}

// MARK: Another conversation

/// The person leaves the conversation for another, a new one or an earlier one taken up, as
/// other chat apps do: what shows is the other alone, from its start. The one left is put by
/// until the agent has opened the other, and the agents started in it are stopped and left,
/// as the bridge leaves them, so nothing they say after shows.
fn leave(held: &mut Held) {
    agents::gone(held);
    for child in held.agents.values_mut() {
        child.left = true;
    }
    let next = held.log.after();
    let left = std::mem::replace(&mut held.log, next);
    // Left twice before the agent answered, the one still open is the first.
    if held.leaving.is_none() {
        held.leaving = Some(Leaving {
            log: left,
            request: Value::Null,
            begun: false,
            said: Vec::new(),
        });
    }
    held.replaced += 1;
}

/// The agent answered `got`: when it is the request that opens the conversation the person
/// went to, the one left is let go once it opened it, and shows again when it did not. A new
/// one is opened only when the answer names it.
fn went(got: &Value, held: &mut Held) {
    let Some(leaving) = &held.leaving else {
        return;
    };
    if leaving.request.is_null() || got.get("id") != Some(&leaving.request) {
        return;
    }
    let result = got.get("result");
    let named = || {
        let id = result.and_then(|result| text_at(result, "/sessionId"));
        id.is_some_and(|id| !id.trim().is_empty())
    };
    if result.is_some() && (!leaving.begun || named()) {
        held.leaving = None;
    } else {
        stay(held);
    }
}

/// The conversation the person went to was not opened: the one left is open still, and
/// shows again, with what the person said meanwhile under it, since the bridge gives it to
/// that one; all else said in the other while it waited goes with it. So do the rows of agents
/// told of meanwhile, which were in the other: they are left, as are the ones left before.
fn stay(held: &mut Held) {
    let Some(leaving) = held.leaving.take() else {
        return;
    };
    let changes = held.log.changes;
    held.log = leaving.log;
    held.log.changes = held.log.changes.max(changes);
    held.log.parts.extend(leaving.said);
    for child in held.agents.values_mut() {
        child.left = true;
    }
    held.replaced += 1;
}

#[cfg(test)]
mod tests;
