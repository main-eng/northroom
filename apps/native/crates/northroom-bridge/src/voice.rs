//! A call with an agent that has a voice of its own (ADR-0035): the person talks, the agent
//! answers aloud, and what it does for them is done in the conversation that is open.
//!
//! Codex alone has one that another program can use. Its adapter runs Codex's own program and
//! speaks to it (`codex app-server`), but has no way to ask it for a call. So the bridge names
//! itself to the adapter as that program: started so, it starts the real one and passes every line
//! on as it came (`relay`). Between them it says what the bridge that runs the conversation wants
//! said (`Line`), over that bridge's door, and tells it what comes of it.
//!
//! The sound itself goes between the person's device and the agent's maker, and never through
//! here. What each needs to find the other does: the device's offer and the maker's answer.
//!
//! What a call needs of Codex is marked experimental there. An answer that is another than what is
//! read here offers no voice, and the conversation is none the worse for it.

mod relay;

pub use relay::as_codex;

use crate::door::Door;
pub(crate) use crate::door::Stream;
use serde_json::{json, Value};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;

/// The agent of the registry's that has a voice.
const AGENT: &str = "codex-acp";
/// Names Codex's program to its adapter.
const PROGRAM: &str = "CODEX_PATH";
/// Names the relay the program the person named themselves in `PROGRAM`.
const THEIRS: &str = "NORTHROOM_CODEX";
/// Names the relay the door of the bridge that runs the conversation. That it is there is how this
/// program knows it was started as Codex.
const DOOR: &str = "NORTHROOM_VOICE";
/// What the relay says first as it comes in: that it tells what Codex says, or that it takes what
/// Codex is to be told. Each has a way of its own, since a pipe of Windows' can't be read and
/// written at once.
const TELLS: &str = "tells";
const TAKES: &str = "takes";
/// What each request of the bridge's to Codex is numbered with, so its answer is told from the
/// adapter's.
const OURS: &str = "northroom-voice-";
/// The version of Codex's calls that is spoken: the one it takes for a person signed in with their
/// ChatGPT account (0.180.0).
const VERSION: &str = "v3";

/// What comes over the door.
pub(crate) enum Line {
    /// The relay takes what Codex is to be told.
    Open(Stream),
    /// Codex said this.
    Said(Value),
    /// Codex has gone, and any call with it.
    Gone,
}

/// The door the relay comes in through, open while this is held.
pub(crate) struct Listening {
    door: Door,
}

impl Listening {
    /// Listens for the relay of the agent `agent`, at a door named `name`. `None` for an agent with
    /// no voice.
    pub fn to(
        agent: &str,
        (keeps_in, name): (&Path, &str),
        came: impl Fn(Line) + Clone + Send + 'static,
    ) -> io::Result<Option<Self>> {
        if agent != AGENT {
            return Ok(None);
        }
        let short: String = name.chars().filter(|c| *c != '-').take(12).collect();
        let door = Door::open(keeps_in, &short, move |stream| {
            let came = came.clone();
            thread::spawn(move || read(stream, came));
        })?;
        Ok(Some(Self { door }))
    }

    /// Has the adapter that `command` starts run this program as Codex's.
    pub fn stand_in(&self, command: &mut Command) -> io::Result<()> {
        let this = std::env::current_exe()?;
        if let Some(theirs) = std::env::var_os(PROGRAM) {
            command.env(THEIRS, theirs);
        }
        command.env(PROGRAM, this).env(DOOR, &self.door.address);
        Ok(())
    }
}

/// Reads what comes over `stream`, one way of the relay's.
fn read(stream: Stream, came: impl Fn(Line)) {
    let mut reader = BufReader::new(stream);
    let mut first = String::new();
    if reader.read_line(&mut first).is_err() {
        return;
    }
    match first.trim() {
        TAKES => came(Line::Open(reader.into_inner())),
        TELLS => {
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(said) = serde_json::from_str(&line) {
                    came(Line::Said(said));
                }
            }
            came(Line::Gone);
        }
        _ => {}
    }
}

/// Writes `message` to the relay at `stream`, for Codex.
pub(crate) fn tell(mut stream: &Stream, message: &Value) -> io::Result<()> {
    writeln!(stream, "{message}")?;
    stream.flush()
}

/// What to do about something that happened.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Does {
    /// Tell Codex this.
    Tell(Value),
    /// Say this in the log.
    Note(Value),
    /// The agent began to do what was asked of it aloud, which nobody typed.
    Works,
    /// It is done with that.
    Rests,
}

/// A call, by the id its caller gave it.
struct Call {
    id: String,
    /// The number of the request that began it.
    asked: String,
    /// The person is saying something. The voice may be at the same time.
    hears: bool,
    /// The voice is saying something, and whether the log says what.
    says: Option<bool>,
    /// The agent wrote something since the person last began to speak. What the voice says after is
    /// that in other words.
    wrote: bool,
}

impl Call {
    /// Whether `words` are for the log, said by the person or by the voice. That is settled as they
    /// begin, which they do with a word: a pause is told as a space or a full stop.
    fn logs(&mut self, by_person: bool, words: &str) -> bool {
        let begun = if by_person {
            self.hears
        } else {
            self.says.is_some()
        };
        if !begun && !words.contains(char::is_alphanumeric) {
            return false;
        }
        if by_person {
            self.wrote &= std::mem::replace(&mut self.hears, true);
            return true;
        }
        *self.says.get_or_insert(!self.wrote)
    }
}

/// Whether there is a voice, while that is asked: the number of each request, and what was answered
/// to it. Codex answers them in the order it is done with them.
struct Asks {
    account: (String, Option<bool>),
    voices: (String, Option<bool>),
}

impl Asks {
    /// Takes the `result` of the request `id`. False when that is neither of them.
    fn take(&mut self, id: &str, result: &Value) -> bool {
        if id == self.account.0 {
            // A call is the ChatGPT account's: one signed in with a key has none.
            self.account.1 = Some(result["account"]["type"] == "chatgpt");
        } else if id == self.voices.0 {
            let any = result["voices"][VERSION].as_array();
            self.voices.1 = Some(any.is_some_and(|voices| !voices.is_empty()));
        } else {
            return false;
        }
        true
    }

    /// Whether there is one, once that is known: with no account for it, whatever the voices.
    fn found(&self) -> Option<bool> {
        Some(self.account.1? && self.voices.1?)
    }
}

/// The voice of one conversation's agent.
#[derive(Default)]
pub(crate) struct Voice {
    /// The conversation, by the agent's id for it.
    thread: String,
    next: u64,
    asks: Option<Asks>,
    /// Whether the log says there is one.
    offers: bool,
    call: Option<Call>,
    /// The number of the request that ended the last call, until Codex says that one closed: what
    /// it says so of has no name, so another begins only after.
    ending: Option<String>,
    /// One to begin once the one before it has ended.
    waits: Option<(String, String)>,
    /// What the agent does for what was said aloud, by Codex's id for it.
    turn: Option<String>,
}

impl Voice {
    /// Whether the conversation it is of is `thread`.
    pub fn is_of(&self, thread: &str) -> bool {
        self.thread == thread
    }

    /// The conversation `thread` opened, or its account changed: whether there is a voice for it is
    /// asked.
    pub fn opened(&mut self, thread: &str) -> Vec<Does> {
        let mut does = Vec::new();
        if self.thread != thread {
            does.extend(self.left());
            // That its call closed is said of the conversation left, which is no longer heard.
            self.ending = None;
            thread.clone_into(&mut self.thread);
        }
        let (account, asks_account) = self.request("account/read", json!({}));
        let (voices, asks_voices) = self.request("thread/realtime/listVoices", json!({}));
        self.asks = Some(Asks {
            account: (account, None),
            voices: (voices, None),
        });
        does.extend([asks_account, asks_voices]);
        does
    }

    /// The person left the conversation: a call in it ends.
    fn left(&mut self) -> Vec<Does> {
        self.waits = None;
        self.turn = None;
        let ends = self.call.is_some().then(|| self.stop());
        let over = self.over(None);
        ends.into_iter().chain(over).collect()
    }

    /// The person calls. One that is on ends first.
    pub fn call(&mut self, id: &str, offer: &str) -> Vec<Does> {
        if !self.offers {
            return vec![over(id, Some("This agent has no voice to call."))];
        }
        if self.call.is_some() || self.ending.is_some() {
            let unanswered = self.waits.replace((id.to_owned(), offer.to_owned()));
            let given_up = unanswered.map(|(id, _)| over(&id, None));
            let ends = self.call.is_some().then(|| self.stop());
            let ended = self.over(None);
            return given_up.into_iter().chain(ends).chain(ended).collect();
        }
        let (asked, begins) = self.request(
            "thread/realtime/start",
            json!({
                "threadId": self.thread,
                "outputModality": "audio",
                "version": VERSION,
                "transport": { "type": "webrtc", "sdp": offer },
            }),
        );
        self.call = Some(Call {
            id: id.to_owned(),
            asked,
            hears: false,
            says: None,
            wrote: false,
        });
        vec![begins]
    }

    /// The person hangs up the call `id`. One that is over already stays so.
    pub fn hang_up(&mut self, id: &str) -> Vec<Does> {
        if self.waits.as_ref().is_some_and(|(waits, _)| waits == id) {
            self.waits = None;
            return vec![over(id, None)];
        }
        if self.call.as_ref().is_none_or(|call| call.id != id) {
            return Vec::new();
        }
        let ends = self.stop();
        std::iter::once(ends).chain(self.over(None)).collect()
    }

    /// The person stops what the agent does: what it does for what was said aloud, too.
    pub fn interrupt(&mut self) -> Option<Does> {
        let turn = self.turn.clone()?;
        let params = json!({ "threadId": self.thread, "turnId": turn });
        Some(self.request("turn/interrupt", params).1)
    }

    /// Codex has gone, and any call with it.
    pub fn gone(&mut self) -> Vec<Does> {
        (self.asks, self.waits, self.ending) = (None, None, None);
        let mut does = self.over(None);
        does.extend(self.offer(false));
        does.extend(self.turn.take().map(|_| Does::Rests));
        does
    }

    /// Codex said `message`. `answers` is whether the agent is answering what the person typed: its
    /// turn is no call's then.
    pub fn heard(&mut self, message: &Value, answers: bool) -> Vec<Does> {
        if let Some(id) = message.get("id").and_then(Value::as_str) {
            return self.answered(id, message);
        }
        let params = &message["params"];
        let method = message.get("method").and_then(Value::as_str);
        if method == Some("account/updated") && !self.thread.is_empty() {
            let thread = self.thread.clone();
            return self.opened(&thread);
        }
        if params.get("threadId").and_then(Value::as_str) != Some(&self.thread) {
            return Vec::new();
        }
        match method.unwrap_or("") {
            "turn/started" => self.took_up(params, answers),
            "turn/completed" => self.finished(params),
            "thread/realtime/sdp" => self.connects(params),
            "thread/realtime/transcript/delta" => self.goes_on(params).into_iter().collect(),
            "thread/realtime/transcript/done" => self.said(params).into_iter().collect(),
            "thread/realtime/error" => {
                let why = in_words(params["message"].as_str().unwrap_or(""));
                let ends = self.call.is_some().then(|| self.stop());
                ends.into_iter().chain(self.over(Some(&why))).collect()
            }
            "thread/realtime/closed" => self.closed(),
            _ => Vec::new(),
        }
    }

    /// What Codex answered to the request `id`.
    fn answered(&mut self, id: &str, message: &Value) -> Vec<Does> {
        if let Some(asks) = self.asks.as_mut() {
            if asks.take(id, &message["result"]) {
                let found = asks.found();
                self.asks.take_if(|_| found.is_some());
                return found.and_then(|any| self.offer(any)).into_iter().collect();
            }
        }
        let error = message["error"]["message"].as_str();
        if error.is_some() && self.ending.as_deref() == Some(id) {
            return self.closed();
        }
        let began = self.call.as_ref().is_some_and(|call| call.asked == id);
        match error.filter(|_| began) {
            Some(why) => self.over(Some(&in_words(why))),
            None => Vec::new(),
        }
    }

    /// The log says whether there is a voice each time that changes.
    fn offer(&mut self, offers: bool) -> Option<Does> {
        let was = std::mem::replace(&mut self.offers, offers);
        (was != offers).then(|| Does::Note(json!({ "voice": { "offers": offers } })))
    }

    fn connects(&mut self, params: &Value) -> Vec<Does> {
        let answer = params["sdp"].as_str();
        let call = self.call.as_ref().zip(answer);
        call.map(|(call, answer)| Does::Note(on(&call.id, answer)))
            .into_iter()
            .collect()
    }

    /// The agent began a turn. One nobody typed, while a call is on, is what was asked aloud.
    fn took_up(&mut self, params: &Value, answers: bool) -> Vec<Does> {
        if answers || self.call.is_none() {
            return Vec::new();
        }
        self.turn = params["turn"]["id"].as_str().map(str::to_owned);
        self.turn.iter().map(|_| Does::Works).collect()
    }

    fn finished(&mut self, params: &Value) -> Vec<Does> {
        let ended = params["turn"]["id"].as_str();
        let ours = ended.is_some() && ended == self.turn.as_deref();
        self.turn
            .take_if(|_| ours)
            .map(|_| Does::Rests)
            .into_iter()
            .collect()
    }

    /// The adapter passed on `message`. The words the agent writes in this conversation are what the
    /// voice says next.
    pub fn reads(&mut self, message: &Value) {
        let params = &message["params"];
        let writes = params["update"]["sessionUpdate"] == "agent_message_chunk";
        if let Some(call) = self.call.as_mut().filter(|_| writes) {
            call.wrote |= params["sessionId"] == *self.thread;
        }
    }

    /// Someone said a few words more: each comes as it is said.
    fn goes_on(&mut self, params: &Value) -> Option<Does> {
        let (call, words) = (self.call.as_mut()?, params["delta"].as_str()?);
        let by_person = params["role"] == "user";
        let who = if by_person { "hears" } else { "says" };
        let logs = call.logs(by_person, words);
        logs.then(|| Does::Note(json!({ "voice": { who: words } })))
    }

    /// What someone said was written down whole.
    fn said(&mut self, params: &Value) -> Option<Does> {
        let (call, words) = (self.call.as_mut()?, params["text"].as_str()?);
        let by_person = params["role"] == "user";
        let logs = call.logs(by_person, words);
        let who = if by_person {
            call.hears = false;
            "you"
        } else {
            call.says = None;
            "said"
        };
        logs.then(|| Does::Note(json!({ "voice": { who: words.trim() } })))
    }

    /// The call closed: the one that was being ended, else the one that is on. One that waited for
    /// it begins.
    fn closed(&mut self) -> Vec<Does> {
        let mut does = match self.ending.take() {
            Some(_) => Vec::new(),
            None => self.over(None),
        };
        if let Some((id, offer)) = self.waits.take() {
            does.extend(self.call(&id, &offer));
        }
        does
    }

    /// The call is over, for the reason `why` when it was not the person who ended it.
    fn over(&mut self, why: Option<&str>) -> Vec<Does> {
        let ended = self.call.take();
        ended.map(|call| over(&call.id, why)).into_iter().collect()
    }

    fn stop(&mut self) -> Does {
        let params = json!({ "threadId": self.thread });
        let (id, ends) = self.request("thread/realtime/stop", params);
        self.ending = Some(id);
        ends
    }

    /// A request to Codex, with its number.
    fn request(&mut self, method: &str, params: Value) -> (String, Does) {
        self.next += 1;
        let id = format!("{OURS}{}", self.next);
        let asks = json!({ "id": id, "method": method, "params": params });
        (id, Does::Tell(asks))
    }
}

/// The log's line for the call `id`, answered with what connects it.
fn on(id: &str, answer: &str) -> Value {
    json!({ "voice": { "call": id, "answer": answer } })
}

/// The log's line for the call `id`, which is over.
fn over(id: &str, why: Option<&str>) -> Does {
    Does::Note(json!({ "voice": { "call": id, "over": why.unwrap_or("") } }))
}

/// What went wrong, as a person reads it: Codex passes on what its maker answered as it came, which
/// is JSON with the words inside.
fn in_words(why: &str) -> String {
    let inside: Option<Value> = serde_json::from_str(why).ok();
    let inside = inside.and_then(|said| Some(said.pointer("/error/message")?.as_str()?.to_owned()));
    let words = inside.unwrap_or_else(|| why.to_owned());
    match words.trim() {
        "" => "The call could not be made.".to_owned(),
        words => words.to_owned(),
    }
}

/// Where Codex's own program is, for the relay: the one the person named, else the first on the
/// `PATH`, which npm begins with the programs of the package it runs, the adapter's own Codex among
/// them.
fn program() -> Option<PathBuf> {
    let theirs = std::env::var_os(THEIRS).map(PathBuf::from);
    theirs.or_else(|| crate::programs::on_path("codex"))
}

#[cfg(test)]
mod tests;
