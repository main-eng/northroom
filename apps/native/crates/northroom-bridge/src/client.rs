//! The bridge's side of the Agent Client Protocol (version 1), as what to do about each thing
//! heard: a message from the agent, or an order from the app. Nothing here reads or writes
//! anything, so the whole exchange is tested without an agent.
//!
//! The bridge offers the agent none of the protocol's optional services (reading and writing
//! files, running terminals): the agent does its work with its own tools, as it does in its
//! own program, and asks the person for leave through the protocol.

use crate::order::Order;
use crate::wire::{self, Heard};
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};

/// The protocol's version spoken.
const VERSION: u64 = 1;
/// The most characters reported of what the agent said as its turn ended, and of one line.
const SAID_MOST_CHARS: usize = 1200;
const LINE_MOST_CHARS: usize = 200;
/// The notice by which an agent takes back a request it made, which agents send for a request
/// for leave that something else settled (JSON-RPC's own, not the protocol's).
pub const WITHDRAWN: &str = "$/cancel_request";

/// One thing for the bridge to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Send the agent this message, and keep it in the log.
    Send(Value),
    /// Keep this message in the log as sent: it is sent later (`Deliver`), when the agent
    /// can take it.
    Keep(Value),
    /// Send the agent this message, which is in the log already.
    Deliver(Value),
    /// Keep this note in the log.
    Note(Value),
    /// Report this through the terminal (OSC 6973), the words after `northroom;`.
    Report(String),
}

/// What a request of the bridge's asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Begin,
    New,
    Resume,
    Load,
    Prompt,
    /// The agent's earlier conversations, to list.
    List,
    /// One of them, to go on with.
    Earlier,
    Other,
}

/// One conversation with an agent, as far as it has gone.
pub struct Client {
    /// The folder the agent works in.
    folder: String,
    /// The agent's id for a conversation to take up again, until it has, or could not.
    resumes: Option<String>,
    next: u64,
    /// The bridge's requests the agent has not answered, by their number.
    waiting: BTreeMap<u64, Asked>,
    /// The agent's id for the conversation, once it is open.
    session: Option<String>,
    /// The conversation that was open, while an earlier one is being taken up in its place.
    before: Option<String>,
    pictures: bool,
    /// The agent lists its earlier conversations.
    lists: bool,
    /// How the agent takes up an earlier conversation: saying it again when it can, so the
    /// person reads it, else going on from where it ended. `None` when it can do neither.
    takes_up: Option<&'static str>,
    /// The agent is saying again what was said before, which the log holds already.
    replaying: bool,
    /// The number of the prompt the agent is answering.
    turn: Option<u64>,
    /// What the person said that the agent could not take yet, each with its number.
    queued: VecDeque<(u64, Value)>,
    /// The agent's requests for leave the person has not answered.
    asks: Vec<Value>,
    /// What the agent said last in this turn.
    said: String,
    failed: bool,
}

impl Client {
    /// A conversation in `folder`, begun with what to do first; `resumes` is the agent's id
    /// for the one to take up again.
    pub fn begin(folder: &str, resumes: Option<String>) -> (Self, Vec<Out>) {
        let mut client = Self {
            folder: folder.to_owned(),
            resumes,
            next: 1,
            waiting: BTreeMap::new(),
            session: None,
            before: None,
            pictures: false,
            lists: false,
            takes_up: None,
            replaying: false,
            turn: None,
            queued: VecDeque::new(),
            asks: Vec::new(),
            said: String::new(),
            failed: false,
        };
        let hello = json!({
            "protocolVersion": VERSION,
            "clientCapabilities": {},
            "clientInfo": {
                "name": "northroom",
                "title": "Northroom",
                "version": env!("CARGO_PKG_VERSION"),
            },
        });
        let first = client.request(Asked::Begin, "initialize", hello);
        (client, vec![Out::Send(first)])
    }

    /// Whether the agent takes pictures as pictures.
    pub fn takes_pictures(&self) -> bool {
        self.pictures
    }

    /// The conversation could not be opened: there is nothing more to do.
    pub fn failed(&self) -> bool {
        self.failed
    }

    /// Whether `message`, from the agent, goes in the log: all but what it says again of a
    /// conversation taken up, which the log holds from when it was first said.
    pub fn keeps(&self, message: &Value) -> bool {
        let update = matches!(
            wire::heard(message),
            Some(Heard::Notice {
                method: "session/update",
                ..
            })
        );
        !(self.replaying && update)
    }

    /// What to do about `message` from the agent.
    pub fn heard(&mut self, message: &Value) -> Vec<Out> {
        match wire::heard(message) {
            Some(Heard::Result { id, result }) => self.answered(id, Ok(result)),
            Some(Heard::Failure { id, error }) => self.answered(id, Err(error)),
            Some(Heard::Request { id, method, params }) => self.asked(id, method, params),
            Some(Heard::Notice { method, params }) => self.noticed(method, params),
            None => Vec::new(),
        }
    }

    /// What to do about the person saying something, as the `blocks` the agent is given.
    pub fn say(&mut self, blocks: Vec<Value>) -> Vec<Out> {
        if self.failed || blocks.is_empty() {
            return Vec::new();
        }
        let number = self.number();
        let params = json!({ "sessionId": self.session, "prompt": blocks });
        let message = wire::request(number, "session/prompt", params);
        let mut outs = vec![Out::Keep(message.clone())];
        self.queued.push_back((number, message));
        outs.extend(self.next_turn());
        outs
    }

    /// What to do about an `order` of the app's other than something said (`say`).
    pub fn told(&mut self, order: &Order) -> Vec<Out> {
        match order {
            Order::Say { .. } => Vec::new(),
            Order::Answer { request, option } => self.answer(request, option.as_deref()),
            Order::Set { option, value } => self.set(
                "session/set_config_option",
                json!({ "configId": option, "value": value }),
            ),
            Order::Mode(mode) => self.set("session/set_mode", json!({ "modeId": mode })),
            Order::Stop => self.stop(),
            Order::Earlier(session) => self.earlier(session),
        }
    }

    fn number(&mut self) -> u64 {
        let number = self.next;
        self.next += 1;
        number
    }

    /// A request of the bridge's, remembered until it is answered.
    fn request(&mut self, asked: Asked, method: &str, params: Value) -> Value {
        let number = self.number();
        self.waiting.insert(number, asked);
        wire::request(number, method, params)
    }

    // MARK: What the agent answers

    fn answered(&mut self, id: &Value, answer: Result<&Value, &Value>) -> Vec<Out> {
        let asked = wire::number(id).and_then(|number| self.waiting.remove(&number));
        match asked {
            Some(Asked::Begin) => self.begun(answer),
            Some(way @ (Asked::New | Asked::Resume | Asked::Load)) => self.opened(way, answer),
            Some(Asked::Prompt) => self.turn_ended(answer),
            Some(Asked::Earlier) => self.taken_up(answer),
            Some(Asked::Other) => answer.err().map(failure).into_iter().collect(),
            // A list that did not come is a list not offered.
            Some(Asked::List) | None => Vec::new(),
        }
    }

    /// The agent said what it can do: the conversation is opened, taken up again when there
    /// is one to take up and the agent can.
    fn begun(&mut self, answer: Result<&Value, &Value>) -> Vec<Out> {
        let can = match answer {
            Ok(can) => can,
            Err(error) => return self.fail(error),
        };
        let has = |at: &str| can.pointer(at).is_some_and(|flag| !is_off(flag));
        self.pictures = has("/agentCapabilities/promptCapabilities/image");
        self.lists = has("/agentCapabilities/sessionCapabilities/list");
        self.takes_up = [
            ("/agentCapabilities/loadSession", "session/load"),
            (
                "/agentCapabilities/sessionCapabilities/resume",
                "session/resume",
            ),
        ]
        .into_iter()
        .find_map(|(at, method)| has(at).then_some(method));
        let way = match self.resumes {
            None => Asked::New,
            Some(_) if has("/agentCapabilities/sessionCapabilities/resume") => Asked::Resume,
            Some(_) if has("/agentCapabilities/loadSession") => Asked::Load,
            Some(_) => return self.anew(),
        };
        vec![self.open(way)]
    }

    fn open(&mut self, way: Asked) -> Out {
        let mut params = json!({ "cwd": self.folder, "mcpServers": [] });
        let method = match way {
            Asked::Resume => "session/resume",
            Asked::Load => "session/load",
            _ => "session/new",
        };
        if way != Asked::New {
            params["sessionId"] = json!(self.resumes);
        }
        self.replaying = way == Asked::Load;
        Out::Send(self.request(way, method, params))
    }

    /// The conversation can't be taken up again: another is begun, and the log says so.
    fn anew(&mut self) -> Vec<Out> {
        self.resumes = None;
        vec![Out::Note(json!({ "anew": true })), self.open(Asked::New)]
    }

    fn opened(&mut self, way: Asked, answer: Result<&Value, &Value>) -> Vec<Out> {
        self.replaying = false;
        let opened = match answer {
            Ok(opened) => opened,
            Err(_) if way != Asked::New => return self.anew(),
            Err(error) => return self.fail(error),
        };
        let named = opened.get("sessionId").and_then(Value::as_str);
        self.session = named.map(str::to_owned).or(self.resumes.take());
        let mut outs = vec![Out::Report("activity=idle".to_owned())];
        outs.extend(self.next_turn());
        outs.extend(self.list());
        outs
    }

    /// Asks the agent for its earlier conversations in this folder, when it lists them and
    /// one can be taken up: the log then holds them for the app to offer.
    fn list(&mut self) -> Option<Out> {
        (self.lists && self.takes_up.is_some()).then(|| {
            let params = json!({ "cwd": self.folder });
            Out::Send(self.request(Asked::List, "session/list", params))
        })
    }

    fn fail(&mut self, error: &Value) -> Vec<Out> {
        self.failed = true;
        vec![failure(error)]
    }

    // MARK: Turns

    /// Gives the agent the next thing the person said, when it can take one.
    fn next_turn(&mut self) -> Vec<Out> {
        let (Some(session), None) = (&self.session, self.turn) else {
            return Vec::new();
        };
        let Some((number, mut message)) = self.queued.pop_front() else {
            return Vec::new();
        };
        message["params"]["sessionId"] = json!(session);
        self.turn = Some(number);
        self.waiting.insert(number, Asked::Prompt);
        self.said.clear();
        vec![
            Out::Deliver(message),
            Out::Report("activity=working".to_owned()),
        ]
    }

    fn turn_ended(&mut self, answer: Result<&Value, &Value>) -> Vec<Out> {
        self.turn = None;
        let mut outs: Vec<Out> = answer.err().map(failure).into_iter().collect();
        let said = std::mem::take(&mut self.said);
        if let Some(said) = shortened(&said, SAID_MOST_CHARS) {
            outs.push(Out::Report(format!("said={}", escaped(&said))));
        }
        outs.push(Out::Report("activity=finished".to_owned()));
        outs.extend(self.next_turn());
        outs
    }

    // MARK: What the agent says and asks

    fn noticed(&mut self, method: &str, params: &Value) -> Vec<Out> {
        match method {
            "session/update" if !self.replaying => self.updated(params),
            WITHDRAWN => return self.withdrawn(params),
            _ => {}
        }
        Vec::new()
    }

    fn updated(&mut self, params: &Value) {
        let kind = params
            .pointer("/update/sessionUpdate")
            .and_then(Value::as_str);
        match kind {
            Some("agent_message_chunk") => {
                let text = params
                    .pointer("/update/content/text")
                    .and_then(Value::as_str);
                self.said.push_str(text.unwrap_or(""));
            }
            // What it said before it went on working is not what it ended its turn with.
            Some("tool_call") => self.said.clear(),
            _ => {}
        }
    }

    /// The agent takes back a request for leave it made: the person has nothing to answer.
    fn withdrawn(&mut self, params: &Value) -> Vec<Out> {
        let before = self.asks.len();
        self.asks
            .retain(|asked| Some(asked) != params.get("requestId"));
        if self.asks.len() == before || !self.asks.is_empty() || self.turn.is_none() {
            return Vec::new();
        }
        vec![Out::Report("activity=working".to_owned())]
    }

    /// The agent asks for leave: the person is to answer. Anything else it asks of the bridge
    /// is something the bridge does not offer.
    fn asked(&mut self, id: &Value, method: &str, params: &Value) -> Vec<Out> {
        if method != "session/request_permission" {
            return vec![Out::Send(wire::refusal(id))];
        }
        self.asks.push(id.clone());
        let title = params.pointer("/toolCall/title").and_then(Value::as_str);
        let what = shortened(&title.unwrap_or("").replace(';', ","), LINE_MOST_CHARS);
        vec![
            Out::Report(format!("allow={};", escaped(&what.unwrap_or_default()))),
            Out::Report("activity=needs-you".to_owned()),
        ]
    }

    // MARK: What the app orders

    fn answer(&mut self, request: &Value, option: Option<&str>) -> Vec<Out> {
        let Some(at) = self.asks.iter().position(|asked| asked == request) else {
            return Vec::new();
        };
        self.asks.remove(at);
        let mut outs = vec![Out::Send(wire::result(request, outcome(option)))];
        if self.asks.is_empty() && self.turn.is_some() {
            outs.push(Out::Report("activity=working".to_owned()));
        }
        outs
    }

    /// Takes up the agent's earlier conversation `session` in place of the one open, between
    /// turns. The log notes it first, since the agent says the conversation again before it
    /// answers. What the person says meanwhile waits for it.
    fn earlier(&mut self, session: &str) -> Vec<Out> {
        let (Some(method), Some(_), None) = (self.takes_up, &self.session, self.turn) else {
            return Vec::new();
        };
        self.before = self.session.take();
        self.resumes = Some(session.to_owned());
        let params = json!({ "sessionId": session, "cwd": self.folder, "mcpServers": [] });
        vec![
            Out::Note(json!({ "earlier": { "session": session } })),
            Out::Send(self.request(Asked::Earlier, method, params)),
        ]
    }

    /// The earlier conversation is the one open now; or it could not be taken up, which the
    /// log notes, and the one that was open still is.
    fn taken_up(&mut self, answer: Result<&Value, &Value>) -> Vec<Out> {
        let earlier = self.resumes.take();
        let before = self.before.take();
        let mut outs = Vec::new();
        match answer {
            Ok(_) => self.session = earlier,
            Err(error) => {
                self.session = before;
                outs.push(failure(error));
            }
        }
        // What it said again is not what it ends its next turn with.
        self.said.clear();
        outs.extend(self.next_turn());
        outs
    }

    fn set(&mut self, method: &str, mut params: Value) -> Vec<Out> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        params["sessionId"] = json!(session);
        vec![Out::Send(self.request(Asked::Other, method, params))]
    }

    /// Stops the turn: the agent is told, and each thing it asked leave for is answered with
    /// no choice made, as the protocol has it. The agent then ends the turn itself.
    fn stop(&mut self) -> Vec<Out> {
        let (Some(session), Some(_)) = (&self.session, self.turn) else {
            return Vec::new();
        };
        let cancel = wire::notice("session/cancel", json!({ "sessionId": session }));
        let mut outs = vec![Out::Send(cancel)];
        for asked in self.asks.drain(..) {
            outs.push(Out::Send(wire::result(&asked, outcome(None))));
        }
        outs
    }
}

/// A capability the agent names but says it has not.
fn is_off(flag: &Value) -> bool {
    matches!(flag, Value::Null | Value::Bool(false))
}

/// The answer to a request for leave: the choice picked, or none.
fn outcome(option: Option<&str>) -> Value {
    match option {
        Some(option) => json!({ "outcome": { "outcome": "selected", "optionId": option } }),
        None => json!({ "outcome": { "outcome": "cancelled" } }),
    }
}

/// The note that says the agent answered with `error`.
fn failure(error: &Value) -> Out {
    let text = error.get("message").and_then(Value::as_str);
    Out::Note(json!({ "error": {
        "text": text.unwrap_or("The agent failed."),
        "code": error.get("code"),
    } }))
}

/// `text` with its ends trimmed, cut to `most` characters. `None` for nothing.
fn shortened(text: &str, most: usize) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| text.chars().take(most).collect())
}

/// `text` as it is written inside a JSON string, which is how a report carries words: no
/// control character is left in it to end the report early.
fn escaped(text: &str) -> String {
    let quoted = Value::from(text).to_string();
    quoted[1..quoted.len() - 1].to_owned()
}

#[cfg(test)]
mod tests;
