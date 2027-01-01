//! The bridge's side of the Agent Client Protocol (version 1), as what to do about each thing
//! heard: a message from the agent, or an order from the app. Nothing here reads or writes
//! anything, so the whole exchange is tested without an agent.
//!
//! The bridge offers the agent none of the protocol's services that act for it (reading and
//! writing files, running terminals): the agent does its work with its own tools, as it does
//! in its own program. What it wants of the person it asks through the protocol: leave for
//! something, by the choices it gives, answers to questions, as a form filled in, and that
//! they go to a page on the web (`Client::sent_to`).
//!
//! It says the app shows what agents send only to an app that says so, all of which the log
//! keeps for the app to read: its plans (a list of what it is to do, or a plan written out),
//! its notices (an MCP server that failed, a warning), its context compacted with the summary
//! it kept, and options it turns on and off.
//!
//! The bridge says the app shows the agents an agent starts (the protocol's subagents): the
//! agent then runs each in a session of its own, announced first, and what each says and does
//! is of that session. What the session as a whole is doing counts them: it works while its
//! agent or any agent it started works, and stopping it stops them all.
//!
//! What the person says while the agent works goes into the turn in flight, which the agent
//! takes at its next step (`_session/steering`, Claude's and Codex's adapters' own request,
//! offered in their answer to `initialize`). An agent that does not offer it, or that ended
//! its turn as it was told, is given it as a turn of its own once the turn ends.
//!
//! The bridge says the app goes back in a conversation (the protocol's cursors and
//! `session/rewind`, a draft of it Claude's adapter takes, 2026-12-20): the agent then names a
//! place before what the person says in a turn, which the bridge notes with what was said
//! there, and going back to it has the agent forget what was said from there on. Every file
//! stays as it is. An agent that names no such place is asked to go back to none.

use crate::attach;
use crate::next::{self, Change, Picked};
use crate::order::Order;
use crate::sign_in;
use crate::wire::{self, Heard};
use crate::words::Words;
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};

/// The protocol's version spoken.
const VERSION: u64 = 1;
/// The most characters reported of what the agent said as its turn ended, and of one line.
const SAID_MOST_CHARS: usize = 1200;
const LINE_MOST_CHARS: usize = 200;
/// The notice by which a request is taken back, which agents send for a request for leave that
/// something else settled, and the bridge for a sign-in the person stopped (JSON-RPC's own, not
/// the protocol's).
pub const WITHDRAWN: &str = "$/cancel_request";
/// What failed when an agent says nothing of what did.
const FAILED: &str = "The agent failed.";
/// The request an agent asks the person questions by.
const QUESTIONS: &str = "elicitation/create";
/// The request that gives the agent what the person said into the turn it is in, and where the
/// agent says it takes it (`InitializeResponse._meta`).
const STEER: &str = "_session/steering";
const STEERS_AT: &str = "/_meta/steering/supported";
/// Where the agent says it works in folders besides the one a conversation is opened in.
const ADDS_AT: &str = "/agentCapabilities/sessionCapabilities/additionalDirectories";
/// Where an agent says it signs the person out when asked.
const SIGNS_OUT_AT: &str = "/agentCapabilities/auth/logout";
/// What a session asks while the person is to pick a way of signing in.
const SIGN_IN: &str = "Sign in";
/// The person's answers to an agent that sends them to a page: they went there, or will not.
pub const WENT: &str = "accept";
pub const WILL_NOT_GO: &str = "decline";
/// What the app is asked with for the program that signs the person in, before a number: no
/// agent's request is called that. And the one field of the form it is.
const PROGRAM_ASKS: &str = "northroom-sign-in-";
const ANSWER: &str = "answer";
/// What a program that signs somebody in is told they are: at another computer, by what `ssh`
/// sets for one who is. Copilot's then shows a page and a code, where it would have the browser
/// come back to this computer (1.0.129). One it means nothing to does as it always does.
const FROM_AFAR: (&str, &str) = ("SSH_CONNECTION", "127.0.0.1 0 127.0.0.1 22");
/// How an address the app opens begins: the web's, over an encrypted line.
const WEB: &str = "https://";
/// The request that has the agent go back to a place it named, and the update it names one by.
const GO_BACK: &str = "session/rewind";
const PLACE: &str = "cursor_update";
/// What the agent answers a request to steer with when it took what was said: into the turn in
/// flight, or as a turn it began itself.
const STEER_TAKEN: [&str; 2] = ["injected", "startedNewTurn"];

/// One thing for the bridge to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    /// Send the agent this message, and keep it in the log.
    Send(Value),
    /// Keep this message in the log as sent: it is sent later (`Deliver`), when the agent
    /// can take it.
    Keep(Value),
    /// Send the agent this message, which is in the log already or is not kept in it.
    Deliver(Value),
    /// Keep this note in the log.
    Note(Value),
    /// Report this through the terminal (OSC 6973), the words after `northroom;`.
    Report(String),
    /// Name the session this, as a program names its terminal.
    Title(String),
    /// Run the agent's own program this way, which signs the person in, and say how it ended
    /// (`Client::ran`).
    SignIn(Runs),
    /// Type this to the program that is signing the person in. The log keeps none of it: it is as
    /// good as a password for as long as it is taken.
    Type(String),
    /// End the program that is signing the person in.
    EndSignIn,
    /// Say again in a while that this sign-in was begun, by its request's number
    /// (`Client::look_again`).
    LookAgain(u64),
    /// Start the agent again, in place of the one running: what follows is for the new one.
    StartAgain,
    /// Keep this in the log as the agent's request: it is asked by its program, for it.
    Ask(Value),
    /// Keep this of what the agent's next conversation opens with.
    Next(Change),
    /// Keep these commands, which the agent says it takes, for the box its next conversation
    /// begins in.
    Commands(Value),
}

/// How a way of signing in that is the agent's own program is taken: the program is run with
/// these arguments after its own, and with this in its environment besides.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Runs {
    /// The program the agent names for it, which is run with nothing of its own before the
    /// arguments. `None` is the agent as it was started.
    pub program: Option<String>,
    pub arguments: Vec<String>,
    pub environment: Vec<(String, String)>,
    /// The person can answer what the program asks (`Out::Type`).
    pub typed: bool,
}

/// What a request of the agent's waits on the person for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wants {
    /// Leave for something, by one of the choices it gave.
    Leave,
    /// Answers to its questions.
    Answers,
    /// Going to a page on the web.
    Page,
}

/// An agent the agent started, as it last said how it stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Started {
    busy: bool,
    cancels: bool,
    /// Started in a conversation the person has left: what it says no longer counts.
    left: bool,
}

/// What a request of the bridge's asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Begin,
    New,
    Resume,
    Load,
    /// To be signed in to, one of the ways the agent has.
    SignIn,
    /// To sign the person out of their account.
    SignOut,
    Prompt,
    /// The agent's earlier conversations, to list.
    List,
    /// One of them, to go on with.
    Earlier,
    /// A new conversation, in place of the one open.
    Fresh,
    /// A new conversation in place of one nothing was said in, opened once the person signed
    /// in by the agent's program: it sees the sign-in at once, as the one open may not.
    SignedIn,
    /// The conversation a new one took the place of, to be closed.
    Close,
    /// What the person said, into the turn in flight.
    Steer,
    /// An option the conversation starts with, to be set.
    Start,
    /// An option carried from the person's last pick, to be set.
    Carry,
    /// An option the person picked a value of.
    Set,
    /// To go back to a place it named.
    Back,
    Other,
}

/// A way of signing in to the agent, as the agent names it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Way {
    id: String,
    name: String,
    /// What the agent says of it, when it says anything.
    about: String,
    /// How it is taken, when it is the agent's own program run for it (the protocol's
    /// `terminal`, and `NAMES_PROGRAM`): the bridge runs it. `None` for one the agent is asked
    /// for.
    runs: Option<Runs>,
    /// It is a key the person sets where the agent starts (the protocol's `env_var`, and Codex's
    /// `KEY`), and not a sign-in to press.
    by_key: bool,
}

/// What a sign-in is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SignsIn {
    /// A conversation the agent would not open without one, which is opened this way after.
    ToOpen(Asked),
    /// The conversation that is open, which the person signed out in.
    Again,
    /// The conversation that is open, in which the agent would not take what the person said
    /// until they sign in: it is said again once they have.
    ToSay,
}

/// What a conversation starts with (`crate::SETS`, `crate::ADDS`): to the agent each one the
/// bridge opens is new, so each is opened with all of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartsWith {
    /// The agent's options that are set, each by its id and the value it is set to, in the
    /// order asked.
    pub sets: Vec<(String, String)>,
    /// The folders the agent works in besides the session's, each by its whole path.
    pub adds: Vec<String>,
}

/// One conversation with an agent, as far as it has gone.
pub struct Client {
    /// The folder the agent works in.
    folder: String,
    /// The agent's id for a conversation to take up again, until it has, or could not.
    resumes: Option<String>,
    /// What a conversation starts with: its options are set as each conversation opens, and
    /// each is opened in its folders, since to the agent each is a new one.
    starts_with: StartsWith,
    /// The servers of tools the agent is given with each conversation: the app's own.
    servers: Vec<Value>,
    /// Those of them asked for and not yet answered, by the request's number. Nothing is said
    /// to the agent until all are: a turn must not begin in another mode than the one asked.
    starting: BTreeMap<u64, (String, String)>,
    /// The model and effort the person last picked, which each new conversation is set to
    /// (`next`); those still to be set in the one just opened, and what its agent last said
    /// it is set to, until they all are.
    picked: Picked,
    carrying: VecDeque<(String, String)>,
    opens: Option<Value>,
    /// The log says the conversation is being set to them, or to what it starts with.
    settles: bool,
    /// The options the person picked a value of, by the request that sets each.
    picking: BTreeMap<u64, String>,
    next: u64,
    /// The bridge's requests the agent has not answered, by their number.
    waiting: BTreeMap<u64, Asked>,
    /// The agent's ways of signing in to it, in its order.
    ways: Vec<Way>,
    /// What the agent is being signed in to for, from when it wants a sign-in until it has
    /// one: while the person picks the way, and while the agent signs them in.
    signs_in: Option<SignsIn>,
    /// The agent's only way of signing in was tried for a conversation that would not open:
    /// refused again, the conversation has failed.
    tried_only_way: bool,
    /// The agent is only got ready (`prepares`): no sign-in begins before the person asks.
    prepares: bool,
    /// The agent's own program is running to sign the person in.
    program: bool,
    /// What that program waits for an answer to, by the request the app is asked with.
    program_asks: Option<Value>,
    /// The agent that is signing the person in has shown where.
    shown: bool,
    /// The agent signs the person out when asked.
    signs_out: bool,
    /// Something was said and answered in the conversation that is open, here or before it
    /// was taken up: a new one in its place would lose it.
    holds: bool,
    /// What the person said that the agent is answering, kept while the agent has ways of
    /// signing in: a turn refused for want of a sign-in is said again after one.
    asking: Option<Value>,
    /// The agent's id for the conversation, once it is open.
    session: Option<String>,
    /// The conversation that was open, while an earlier one is being taken up in its place,
    /// or a new one begun.
    before: Option<String>,
    pictures: bool,
    /// The agent lists its earlier conversations.
    lists: bool,
    /// How the agent takes up an earlier conversation: saying it again when it can, so the
    /// person reads it, else going on from where it ended. `None` when it can do neither.
    takes_up: Option<&'static str>,
    /// The agent closes a conversation it is asked to.
    closes: bool,
    /// The agent takes what is said in the middle of its turn at its next step.
    steers: bool,
    /// The agent is saying again what was said before, which the log holds already.
    replaying: bool,
    /// The number of the prompt the agent is answering.
    turn: Option<u64>,
    /// The agent works though the person said nothing it has not answered: Claude goes on by
    /// itself when what it left in the background ends, or another session writes to it. From
    /// the first it says or does so (`goes_on`) until it says that work is over (`work_over`).
    own: bool,
    /// The agent says when a piece of its work is over, as it did of one in this conversation.
    /// What one that does not say so does by itself would keep the session at work for ever.
    says_over: bool,
    /// The conversations the person left. What the agent still says or asks there is of none that
    /// is open.
    left: Vec<String>,
    /// What the person said that the agent could not take yet, each with its number.
    queued: VecDeque<(u64, Value)>,
    /// What the person said into the turn in flight that the agent has not answered yet, by
    /// the request's number: said as a turn of its own when the agent does not take it, and
    /// before anything said after it.
    steering: BTreeMap<u64, Vec<Value>>,
    /// The turns that say what the log holds as said by another request, each by its number
    /// with that request's: what was said into a turn the agent did not take it into.
    said_as: BTreeMap<u64, u64>,
    /// The agent's requests the person has not answered, each with what it waits for and the
    /// session it is of, when that is one of an agent it started.
    asks: Vec<(Value, Wants, Option<String>)>,
    /// The agents it started, by the sessions they run in: whether each is at work or waits on
    /// the person, and whether it can be stopped on its own.
    agents: BTreeMap<String, Started>,
    /// What the agent said last in this turn.
    said: String,
    failed: bool,
}

impl Client {
    /// A conversation in `folder`, begun with what to do first; `resumes` is the agent's id
    /// for the one to take up again, and `starts_with` what it starts with.
    pub fn begin(
        folder: &str,
        resumes: Option<String>,
        starts_with: StartsWith,
    ) -> (Self, Vec<Out>) {
        let mut client = Self {
            folder: folder.to_owned(),
            resumes,
            starts_with,
            servers: Vec::new(),
            starting: BTreeMap::new(),
            picked: Picked::new(),
            carrying: VecDeque::new(),
            opens: None,
            settles: false,
            picking: BTreeMap::new(),
            next: 1,
            waiting: BTreeMap::new(),
            ways: Vec::new(),
            signs_in: None,
            tried_only_way: false,
            prepares: false,
            program: false,
            program_asks: None,
            shown: false,
            signs_out: false,
            holds: false,
            asking: None,
            session: None,
            before: None,
            pictures: false,
            lists: false,
            takes_up: None,
            closes: false,
            steers: false,
            replaying: false,
            turn: None,
            own: false,
            says_over: false,
            left: Vec::new(),
            queued: VecDeque::new(),
            steering: BTreeMap::new(),
            said_as: BTreeMap::new(),
            asks: Vec::new(),
            agents: BTreeMap::new(),
            said: String::new(),
            failed: false,
        };
        let first = client.hello();
        (client, vec![first])
    }

    /// What the agent is told first: what the bridge is, and what the app shows.
    fn hello(&mut self) -> Out {
        let hello = json!({
            "protocolVersion": VERSION,
            // Questions are taken as a form, and a page to send the person to is shown: Codex's
            // adapter lists the sign-in that can be finished on a phone to no app that does not
            // say so. The agents an agent starts are shown, each in a session of
            // its own. The places a conversation can go back to are taken, and it is asked to
            // (`back`). A way of signing in that is the agent's own program to run is taken, and
            // run (`Out::SignIn`): Claude's adapter lists its ways to no app that does not say so.
            "clientCapabilities": {
                "auth": { "terminal": true },
                "elicitation": { "form": {}, "url": {} },
                "subagents": {},
                "plan": {},
                "session": {
                    "notices": {},
                    "compaction": {},
                    "configOptions": { "boolean": {} },
                    "cursors": {},
                    "rewind": {},
                },
            },
            "clientInfo": {
                "name": "northroom",
                "title": "Northroom",
                "version": env!("CARGO_PKG_VERSION"),
            },
        });
        Out::Send(self.request(Asked::Begin, "initialize", hello))
    }

    /// Has the conversation opened only to see that the agent is ready (`preparing`): the person
    /// is asked before the one way of signing in is taken too, and may take it again when it
    /// failed.
    pub(crate) fn prepares(&mut self) {
        self.prepares = true;
    }

    /// Whether a conversation is open with someone signed in, as far as the agent has said.
    pub(crate) fn is_open(&self) -> bool {
        self.session.is_some() && self.signs_in.is_none() && !self.signing_in()
    }

    /// The person is signed out, though the agent opened a conversation: its ways of signing in
    /// are listed, as after a sign-out. One with none has failed for want of a sign-in.
    pub(crate) fn found_signed_out(&mut self) -> Vec<Out> {
        if self.ways.is_empty() {
            return self.fail(&json!({
                "code": wire::NOT_SIGNED_IN,
                "message": "Authentication required",
            }));
        }
        self.signs_in = Some(SignsIn::Again);
        self.offer_ways()
    }

    /// The agent's own first way of signing in that is one to press, by its id: the one with the
    /// account most people have, as each agent lists them.
    pub(crate) fn first_way(&self) -> Option<&str> {
        let pressed = self.ways.iter().find(|way| !way.by_key)?;
        Some(&pressed.id)
    }

    /// Gives the agent `server` of tools with each conversation opened from now on.
    pub fn serve(&mut self, server: Value) {
        self.servers.push(server);
    }

    /// Has each new conversation set to what the person last `picked`.
    pub fn carry(&mut self, picked: Picked) {
        self.picked = picked;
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
    /// conversation taken up, which the log holds from when it was first said, and the last of one
    /// that was left.
    pub fn keeps(&self, message: &Value) -> bool {
        if own_tool(message) || self.is_of_one_left(&message["params"]) {
            return false;
        }
        if !self.replaying {
            return true;
        }
        // A load replays the transcript, but this adapter's commands and settings
        // may have changed since the log was written.
        match wire::heard(message) {
            Some(Heard::Notice {
                method: "session/update",
                params,
            }) => matches!(
                params
                    .pointer("/update/sessionUpdate")
                    .and_then(Value::as_str),
                Some("available_commands_update" | "config_option_update" | "current_mode_update")
            ),
            _ => true,
        }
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

    /// The agent's id for the conversation that is open.
    pub(crate) fn session(&self) -> Option<&str> {
        self.session.as_deref()
    }

    /// Whether the agent answers what the person typed.
    pub(crate) fn answers(&self) -> bool {
        self.turn.is_some()
    }

    /// The agent began on what the person asked aloud (`voice`): it is at work though nobody
    /// typed.
    pub(crate) fn asked_aloud(&mut self) -> Vec<Out> {
        self.holds = true;
        self.works_by_itself()
    }

    /// The agent is done with what the person asked aloud.
    pub(crate) fn answered_aloud(&mut self) -> Vec<Out> {
        self.rests()
    }

    /// What to do about the person saying something, as the `blocks` the agent is given: into
    /// the turn in flight where the agent takes that, else as a turn of its own.
    pub fn say(&mut self, blocks: Vec<Value>) -> Vec<Out> {
        if self.failed || blocks.is_empty() {
            return Vec::new();
        }
        if self.steerable() {
            return self.steer(blocks);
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
            // Those are the bridge's to do (`run`, `desk`, `voice`).
            Order::Say { .. } | Order::Done { .. } | Order::Call { .. } | Order::HangUp(_) => {
                Vec::new()
            }
            Order::Answer { request, option } if self.sends_to_page(request) => {
                self.answer(request, Wants::Page, went(option.as_deref()))
            }
            Order::Answer { request, option } => {
                self.answer(request, Wants::Leave, outcome(option.as_deref()))
            }
            Order::Reply { request, content } if self.program_asks.as_ref() == Some(request) => {
                self.answer_program(content.as_ref())
            }
            Order::Reply { request, content } => {
                self.answer(request, Wants::Answers, filled(content.as_ref()))
            }
            Order::Set { option, value } => self.pick(option, value),
            Order::Mode(mode) => {
                self.set(Asked::Other, "session/set_mode", json!({ "modeId": mode }))
            }
            Order::Stop => self.stop(),
            Order::StopAgent(session) => self.stop_agent(session),
            Order::Earlier(session) => self.earlier(session),
            Order::Fresh => self.fresh(),
            Order::SignIn(way) => self.sign_in(way),
            Order::SignOut => self.sign_out(),
            Order::Back(place) => self.back(place),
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
        let number = wire::number(id);
        let asked = number.and_then(|number| self.waiting.remove(&number));
        match asked {
            Some(Asked::Begin) => self.begun(answer),
            Some(way @ (Asked::New | Asked::Resume | Asked::Load)) => self.opened(way, answer),
            Some(Asked::SignIn) => self.signed_in(answer, false),
            Some(Asked::SignOut) => self.signed_out(answer),
            Some(Asked::Prompt) => self.turn_ended(answer),
            Some(Asked::Earlier) => self.taken_up(answer),
            Some(Asked::Fresh) => self.begun_fresh(answer),
            Some(Asked::SignedIn) => self.opened_signed_in(answer),
            Some(Asked::Steer) => self.steered(number, answer),
            Some(Asked::Start) => self.started_with(number, answer),
            Some(Asked::Carry) => self.carried(number, answer),
            Some(Asked::Set) => self.set_as_picked(number, answer),
            Some(Asked::Back) => self.gone_back(answer),
            Some(Asked::Other) => answer.err().map(failure).into_iter().collect(),
            // A list that did not come is a list not offered, and a conversation that was
            // not closed is one the agent ends with itself.
            Some(Asked::List | Asked::Close) | None => Vec::new(),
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
        self.ways = ways_of_signing_in(can);
        self.signs_out = has(SIGNS_OUT_AT);
        self.pictures = has("/agentCapabilities/promptCapabilities/image");
        if self.pictures {
            // What was said before the agent told of it had its pictures as links.
            for (_, message) in &mut self.queued {
                attach::with_pictures(&mut message["params"]["prompt"]);
            }
        }
        self.lists = has("/agentCapabilities/sessionCapabilities/list");
        self.closes = has("/agentCapabilities/sessionCapabilities/close");
        self.steers = has(STEERS_AT);
        if !self.starts_with.adds.is_empty() && !has(ADDS_AT) {
            return self.fail(&takes_no_folders());
        }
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

    /// What every conversation is opened with: the folder the agent works in, the app's own
    /// tools, and the folders it works in besides, for an agent told of any.
    fn opening(&self) -> Value {
        let mut params = json!({ "cwd": self.folder, "mcpServers": self.servers });
        if !self.starts_with.adds.is_empty() {
            params["additionalDirectories"] = json!(self.starts_with.adds);
        }
        params
    }

    fn open(&mut self, way: Asked) -> Out {
        let mut params = self.opening();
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
            Err(error) => return self.unopened(way, error),
        };
        let named = session_id(opened);
        self.session = named.map(str::to_owned).or(self.resumes.take());
        if self.session.is_none() {
            return self.fail(&missing_session());
        }
        self.holds = way != Asked::New;
        let mut outs = vec![Out::Report("activity=idle".to_owned())];
        outs.extend(match way {
            Asked::New => self.start_new(opened),
            _ => self.start_with(),
        });
        outs.extend(self.next_turn());
        outs.extend(self.list());
        outs
    }

    /// Sets each option the conversation starts with, in the conversation just opened. What
    /// the person says waits until the agent has answered them all (`next_turn`).
    fn start_with(&mut self) -> Vec<Out> {
        let sets = self.starts_with.sets.clone();
        let mut outs = Vec::new();
        if !sets.is_empty() {
            outs.extend(self.settling());
        }
        for (option, value) in sets {
            let params = json!({
                "sessionId": self.session,
                "configId": option,
                "value": value,
            });
            let set = self.request(Asked::Start, "session/set_config_option", params);
            if let Some(number) = wire::number(&set["id"]) {
                self.starting.insert(number, (option, value));
            }
            outs.push(Out::Send(set));
        }
        outs
    }

    /// The agent answered an option the conversation starts with. Set, what the person said
    /// meanwhile is said once the last is. Refused, the conversation has failed, as the
    /// agent's own program does not start with a flag it does not take: going on would be a
    /// conversation in another mode, or with another model, than the one asked for.
    fn started_with(&mut self, number: Option<u64>, answer: Result<&Value, &Value>) -> Vec<Out> {
        let set = number.and_then(|number| self.starting.remove(&number));
        match answer {
            Ok(said) => {
                self.says_it_is_set(said);
                let mut outs = self.carry_on();
                outs.extend(self.next_turn());
                outs
            }
            Err(error) => self.fail(&not_started_with(set, error)),
        }
    }

    /// What the agent says it is set to is about to change: the log says so, once until it is so
    /// no more (`carry_on`).
    fn settling(&mut self) -> Option<Out> {
        let begins = !std::mem::replace(&mut self.settles, true);
        begins.then(|| Out::Note(json!({ "settles": true })))
    }

    // MARK: What is carried from one conversation to the next (`next`)

    /// Sets what a new conversation starts with, in the one the agent `opened`: the options
    /// asked for it, then the model and effort the person last picked, but for one asked.
    fn start_new(&mut self, opened: &Value) -> Vec<Out> {
        let mut outs = self.start_with();
        self.opens = Some(opened.clone());
        let carried = next::CARRIED.into_iter().filter_map(|category| {
            let value = self.picked.get(category)?;
            Some((category.to_owned(), value.clone()))
        });
        self.carrying = carried.collect();
        outs.extend(self.carry_on());
        outs
    }

    /// The options asked for this conversation alone, by their ids.
    fn asked_for(&self) -> Vec<String> {
        let sets = self.starts_with.sets.iter();
        sets.map(|(option, _)| option.clone()).collect()
    }

    /// The agent `said` what its options are set to, while the conversation is being set to
    /// what it starts with.
    fn says_it_is_set(&mut self, said: &Value) {
        if let (Some(opens), Some(options)) = (&mut self.opens, said.get("configOptions")) {
            opens["configOptions"] = options.clone();
        }
    }

    /// Sets the next option that is carried, once those before it are set: one at a time,
    /// since the efforts there are depend on the model. One the agent has not, or that is so
    /// already, is passed over. After the last, what the conversation opened with is kept.
    fn carry_on(&mut self) -> Vec<Out> {
        if self.failed || !self.starting.is_empty() {
            return Vec::new();
        }
        let asked = self.asked_for();
        while let (Some(opens), Some((category, value))) = (&self.opens, self.carrying.pop_front())
        {
            let option = next::to_set(opens, &category, &value);
            let Some(option) = option.filter(|option| !asked.contains(option)) else {
                continue;
            };
            let params = json!({
                "sessionId": self.session,
                "configId": option,
                "value": value,
            });
            let set = self.request(Asked::Carry, "session/set_config_option", params);
            if let Some(number) = wire::number(&set["id"]) {
                self.starting.insert(number, (option, value));
            }
            return self
                .settling()
                .into_iter()
                .chain([Out::Send(set)])
                .collect();
        }
        let ended = std::mem::take(&mut self.settles);
        let note = ended.then(|| Out::Note(json!({ "settles": false })));
        let opens = self.opens.take();
        let change = opens.and_then(|opens| next::opened(&opens, &asked));
        note.into_iter().chain(change.map(Out::Next)).collect()
    }

    /// The agent answered an option that was carried. One it refuses is left as the agent has
    /// it: nobody asked for it in this conversation, so it is no reason to have none.
    fn carried(&mut self, number: Option<u64>, answer: Result<&Value, &Value>) -> Vec<Out> {
        number.and_then(|number| self.starting.remove(&number));
        if let Ok(said) = answer {
            self.says_it_is_set(said);
        }
        let mut outs = self.carry_on();
        outs.extend(self.next_turn());
        outs
    }

    /// The person picked `value` for `option`: what was still to be carried gives way to it.
    fn pick(&mut self, option: &str, value: &Value) -> Vec<Out> {
        self.carrying.clear();
        let params = set_to(option, value);
        let outs = self.set(Asked::Set, "session/set_config_option", params);
        if let [Out::Send(set)] = outs.as_slice() {
            if let Some(number) = wire::number(&set["id"]) {
                self.picking.insert(number, option.to_owned());
            }
        }
        outs
    }

    /// The agent answered what the person picked: refused, they are told why; set, the
    /// conversations begun after start with it, when it is one that is carried.
    fn set_as_picked(&mut self, number: Option<u64>, answer: Result<&Value, &Value>) -> Vec<Out> {
        let option = number.and_then(|number| self.picking.remove(&number));
        let said = match answer {
            Ok(said) => said,
            Err(error) => return vec![failure(error)],
        };
        let change = option.and_then(|option| next::picked(said, &option, &self.asked_for()));
        if let Some(change) = &change {
            self.picked.extend(change.picks().clone());
        }
        change.map(Out::Next).into_iter().collect()
    }

    /// The conversation did not open `way`. An agent that wants the person signed in first
    /// is signed in to and the conversation opened again after: at once when it has one way
    /// of that, which is tried once, and the way the person picks when it has several. One
    /// that could not be taken up again is begun anew; else it has failed.
    fn unopened(&mut self, way: Asked, error: &Value) -> Vec<Out> {
        if error.get("code").and_then(Value::as_i64) != Some(wire::NOT_SIGNED_IN) {
            return match way {
                Asked::New => self.fail(error),
                _ => self.anew(),
            };
        }
        let only = match self.ways.as_slice() {
            [_] if self.prepares => None,
            [only] if !self.tried_only_way => Some(only.clone()),
            // A missing sign-in says nothing about whether the old session exists.
            // Keep it available for the next start instead of opening a fresh one.
            [] | [_] => return self.fail(error),
            _ => None,
        };
        self.signs_in = Some(SignsIn::ToOpen(way));
        match only {
            Some(only) => {
                self.tried_only_way = true;
                self.authenticate(&only)
            }
            None => self.offer_ways(),
        }
    }

    /// Lists the agent's ways of signing in for the person to pick one (`Order::SignIn`): the
    /// session waits on them.
    fn offer_ways(&self) -> Vec<Out> {
        let ways: Vec<Value> = self
            .ways
            .iter()
            .map(|way| {
                json!({
                    "id": way.id,
                    "name": way.name,
                    "about": way.about,
                })
            })
            .collect();
        vec![
            Out::Note(json!({ "sign-in": { "ways": ways } })),
            Out::Report(format!("question={}", escaped(SIGN_IN))),
            Out::Report("activity=needs-you".to_owned()),
        ]
    }

    /// Signs the person in by `way`: the agent is asked to, or its own program is run when
    /// the way is that (`Out::SignIn`), as it would be in a terminal.
    ///
    /// The person may be on another device than the computer the agent runs on, and need not say
    /// so: either way, where they sign in is shown in the conversation, on every device it shows
    /// on, whichever agent it is. It is the page the agent sends them to (`asked`), or what its
    /// program says (`program_said`), or the agent beside the protocol (`said_aside`).
    fn authenticate(&mut self, way: &Way) -> Vec<Out> {
        let note = Out::Note(json!({ "signing-in": way.name }));
        if let Some(runs) = &way.runs {
            self.program = true;
            let mut runs = runs.clone();
            // The first run is at this computer, with nowhere to type.
            if !self.prepares {
                let (from, afar) = FROM_AFAR;
                runs.environment
                    .insert(0, (from.to_owned(), afar.to_owned()));
                runs.typed = true;
            }
            return vec![note, Out::SignIn(runs)];
        }
        self.shown = false;
        // An agent this means something to says where to sign in, besides opening a browser: Grok
        // does (1.0.122). To any other it means nothing, as the protocol has it of `_meta`.
        let params = json!({ "methodId": way.id, "_meta": { "headless": true } });
        let asks = self.request(Asked::SignIn, "authenticate", params);
        let looks = wire::number(&asks["id"]).map(Out::LookAgain);
        [note, Out::Send(asks)].into_iter().chain(looks).collect()
    }

    /// The program that is signing the person in said `words`: they are shown, and what it asks
    /// is asked of the person, in place of what it asked before.
    pub fn program_said(&mut self, words: &Words) -> Vec<Out> {
        if !self.program {
            return Vec::new();
        }
        let was_asked = self.program_asks.is_some();
        let mut outs = self.asks_no_more("cancel");
        if !words.told().is_empty() {
            outs.push(says(words.told()));
        }
        if let Some(asks) = words.asked() {
            let request = json!(format!("{PROGRAM_ASKS}{}", self.number()));
            outs.push(Out::Ask(asked_by_program(&request, asks)));
            outs.push(Out::Report(format!("question={}", on_a_line(asks))));
            outs.push(Out::Report("activity=needs-you".to_owned()));
            self.program_asks = Some(request);
        } else if was_asked {
            outs.push(Out::Report("activity=working".to_owned()));
        }
        outs
    }

    /// The person answered what the program asked with `content`, or passed it over: the
    /// program goes on waiting then, for the page alone may do.
    fn answer_program(&mut self, content: Option<&Value>) -> Vec<Out> {
        let answer = content.and_then(|content| content.get(ANSWER)?.as_str());
        let answer = answer.and_then(|answer| answer.trim().lines().next().map(str::trim));
        let mut outs = self.asks_no_more(if answer.is_some() { WENT } else { WILL_NOT_GO });
        outs.extend(answer.map(|answer| Out::Type(answer.to_owned())));
        outs.push(Out::Report("activity=working".to_owned()));
        outs
    }

    /// What the program asked is asked no longer, which the log keeps as `how` it was answered
    /// and no more.
    fn asks_no_more(&mut self, how: &str) -> Vec<Out> {
        let asked = self.program_asks.take();
        let answer = |request| Out::Keep(wire::result(&request, json!({ "action": how })));
        asked.map(answer).into_iter().collect()
    }

    /// The agent said `words` beside the protocol, where most of what is said is for whoever
    /// made it: while it signs the person in, they are shown what says where.
    pub fn said_aside(&mut self, words: &Words) -> Vec<Out> {
        let signs_in = self.waiting.values().any(|asked| *asked == Asked::SignIn);
        if !signs_in || !words.lines.iter().any(|line| line.contains(WEB)) {
            return Vec::new();
        }
        self.shown = true;
        vec![says(&words.lines)]
    }

    /// The sign-in asked for with this `number` was begun a while ago. Where the agent has not
    /// said where the person signs in, they are told where to look: it has opened a browser.
    pub fn look_again(&self, number: u64) -> Vec<Out> {
        if self.shown || self.waiting.get(&number) != Some(&Asked::SignIn) {
            return Vec::new();
        }
        vec![Out::Note(json!({ "signing-in-there": true }))]
    }

    /// Whether the person is being signed in: by the agent, by its program, or in the new
    /// conversation opened after its program. What they say meanwhile waits for it.
    fn signing_in(&self) -> bool {
        let asked = |asked: &Asked| matches!(asked, Asked::SignIn | Asked::SignedIn);
        self.program || self.waiting.values().any(asked)
    }

    /// The agent's program that signs the person in ended: well, or with what went `wrong`
    /// in its own last words. It is the agent's answer to a sign-in asked of it.
    pub fn ran(&mut self, wrong: Option<&str>) -> Vec<Out> {
        if !std::mem::take(&mut self.program) {
            return Vec::new();
        }
        let mut outs = self.asks_no_more("cancel");
        outs.extend(match wrong {
            None => self.signed_in(Ok(&Value::Null), true),
            Some(wrong) => self.signed_in(Err(&json!({ "message": wrong })), true),
        });
        outs
    }

    /// The agent is started again and begun with, as the protocol has it once its program has
    /// signed the person in: one that opened no conversation may go on as signed out.
    fn start_again(&mut self) -> Vec<Out> {
        self.waiting.clear();
        vec![Out::StartAgain, self.hello()]
    }

    /// The agent could not be started again, and `why`.
    pub fn not_started(&mut self, why: &str) -> Vec<Out> {
        self.fail(&json!({ "message": why }))
    }

    /// The agent would not take what the person said until they sign in, and has ways of
    /// that: what was said is kept to say again, before anything said since, and the ways are
    /// listed, with the refusal in the agent's words and no more. Nothing is said again until
    /// they have signed in, or say something more: said again now, it would be refused again.
    fn wants_sign_in(&mut self, error: &Value, said_as: u64) -> Vec<Out> {
        if let Some(mut again) = self.asking.take() {
            let number = self.number();
            again["id"] = json!(number);
            self.queued.push_front((number, again));
            self.said_as.insert(number, said_as);
        }
        // Refused while they are being signed in, it waits for that with the rest.
        if self.signing_in() {
            return Vec::new();
        }
        self.signs_in = Some(SignsIn::ToSay);
        let mut outs = vec![refused(error)];
        outs.extend(self.offer_ways());
        outs
    }

    /// The person signed in for what they said to be taken. A conversation nothing was said
    /// in is opened anew first, when the sign-in was the agent's program: a new one reads the
    /// sign-in as it opens, and the one open may go on as signed out for a while (Claude's
    /// did for half a minute, 2026-12-21). One that holds something is kept, and said in.
    fn say_again(&mut self, by_program: bool) -> Vec<Out> {
        if self.holds || !by_program {
            return self.next_turn();
        }
        let params = self.opening();
        vec![Out::Send(self.request(
            Asked::SignedIn,
            "session/new",
            params,
        ))]
    }

    /// The agent answered the conversation opened after a sign-in: it is the one open now,
    /// starting with what the first did, and the first is closed where the agent closes one.
    /// Not opened, the first stays. What the person said is said in whichever it is.
    fn opened_signed_in(&mut self, answer: Result<&Value, &Value>) -> Vec<Out> {
        let mut outs = Vec::new();
        if let Some(session) = answer.ok().and_then(session_id) {
            let left = self.session.replace(session.to_owned());
            outs.extend(self.start_new(answer.unwrap_or(&Value::Null)));
            outs.extend(self.close(left));
        }
        outs.extend(self.next_turn());
        outs
    }

    /// The person picked the way named `way` of those listed for them. Nothing while no
    /// sign-in is wanted, or one is under way.
    fn sign_in(&mut self, way: &str) -> Vec<Out> {
        if self.signs_in.is_none() || self.signing_in() {
            return Vec::new();
        }
        let Some(way) = self.ways.iter().find(|listed| listed.id == way).cloned() else {
            return Vec::new();
        };
        let mut outs = self.authenticate(&way);
        outs.push(Out::Report("activity=working".to_owned()));
        outs
    }

    /// The agent answered the sign-in, or its program that signs the person in ended
    /// (`by_program`). Signed in to, the conversation is opened as it was being opened, goes
    /// on where the person signed out, or is said in again what it would not take. Refused, run
    /// out (a code is good for minutes) or stopped (`stop`), the ways are listed for the person to
    /// try again, one way too.
    fn signed_in(&mut self, answer: Result<&Value, &Value>, by_program: bool) -> Vec<Out> {
        let was_for = self.signs_in.take();
        let stopped = answer.err().is_some_and(wire::is_cancelled);
        let said = json!({ "message": sign_in::STOPPED });
        let answer = answer.map_err(|error| if stopped { &said } else { error });
        match (answer, was_for) {
            (Ok(_), Some(SignsIn::Again)) => {
                // What they said while they were being signed in, if anything.
                let said = self.next_turn();
                let idle = || vec![Out::Report("activity=idle".to_owned())];
                if said.is_empty() {
                    idle()
                } else {
                    said
                }
            }
            (Ok(_), Some(SignsIn::ToSay)) => self.say_again(by_program),
            (Ok(_), Some(SignsIn::ToOpen(_))) if by_program => self.start_again(),
            (Ok(_), Some(SignsIn::ToOpen(way))) => vec![self.open(way)],
            (Ok(_), None) => vec![self.open(Asked::New)],
            (Err(error), None) => self.fail(error),
            (Err(error), Some(was_for)) => {
                self.signs_in = Some(was_for);
                let mut outs = vec![refused(error)];
                outs.extend(self.offer_ways());
                outs
            }
        }
    }

    /// Asks the agent to sign the person out of their account, between turns, when it does
    /// that.
    fn sign_out(&mut self) -> Vec<Out> {
        let (true, Some(_), None) = (self.signs_out, &self.session, self.turn) else {
            return Vec::new();
        };
        vec![Out::Send(self.request(Asked::SignOut, "logout", json!({})))]
    }

    /// The agent answered the sign-out. Signed out, its ways of signing in are listed, as an
    /// app shows its sign-in again; refused, the person is told why and stays signed in.
    fn signed_out(&mut self, answer: Result<&Value, &Value>) -> Vec<Out> {
        if let Err(error) = answer {
            return vec![failure(error)];
        }
        let mut outs = vec![Out::Note(json!({ "signed-out": true }))];
        if !self.ways.is_empty() {
            self.signs_in = Some(SignsIn::Again);
            outs.extend(self.offer_ways());
        }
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

    /// Gives the agent the next thing the person said, when it can take one: not while what
    /// was said into a turn may yet be its own turn, which goes first.
    fn next_turn(&mut self) -> Vec<Out> {
        let (Some(session), None, true) = (&self.session, self.turn, self.steering.is_empty())
        else {
            return Vec::new();
        };
        // Nothing is said while an option it starts with is not yet set, nor once one was
        // refused, which failed the conversation; nor while the agent is going back, since
        // what is said next is said from where it went back to.
        // Nor while they are being signed in: the agent would refuse it for want of that.
        let held = !self.starting.is_empty() || self.goes_back() || self.signing_in();
        if self.failed || held {
            return Vec::new();
        }
        let Some((number, mut message)) = self.queued.pop_front() else {
            return Vec::new();
        };
        message["params"]["sessionId"] = json!(session);
        // Kept to say again after a sign-in, for an agent that has ways of one.
        self.asking = (!self.ways.is_empty()).then(|| message.clone());
        self.turn = Some(number);
        self.waiting.insert(number, Asked::Prompt);
        self.said.clear();
        vec![
            Out::Deliver(message),
            Out::Report("activity=working".to_owned()),
        ]
    }

    /// Whether what the person says now goes into the turn in flight: the agent takes it at its
    /// next step, and nothing said before it waits for the turn to end.
    fn steerable(&self) -> bool {
        self.steers && self.turn.is_some() && self.queued.is_empty()
    }

    /// Gives the agent `blocks` into the turn in flight, logged as said now. Should the turn
    /// end first, the agent is to say so and leave them to the bridge (`promptRequired`), which
    /// then gives them as a turn of their own.
    fn steer(&mut self, blocks: Vec<Value>) -> Vec<Out> {
        let number = self.number();
        let params = json!({
            "sessionId": self.session,
            "prompt": blocks,
            "_meta": { "steering": { "idleBehavior": "promptRequired" } },
        });
        self.waiting.insert(number, Asked::Steer);
        self.steering.insert(number, blocks);
        // What it said before it was spoken to is not what it ends its turn with.
        self.said.clear();
        vec![Out::Send(wire::request(number, STEER, params))]
    }

    /// The agent answered what was said into its turn, request `number`: taken, or else it is
    /// given as a turn of its own, before anything said since.
    fn steered(&mut self, number: Option<u64>, answer: Result<&Value, &Value>) -> Vec<Out> {
        let Some(blocks) = number.and_then(|number| self.steering.remove(&number)) else {
            return Vec::new();
        };
        let outcome = answer.ok().and_then(|answer| answer.get("outcome"));
        let taken = outcome
            .and_then(Value::as_str)
            .is_some_and(|outcome| STEER_TAKEN.contains(&outcome));
        if !taken {
            let said = number.unwrap_or_default();
            let number = self.number();
            let params = json!({ "sessionId": self.session, "prompt": blocks });
            let prompt = wire::request(number, "session/prompt", params);
            // Replies can arrive in either order. A late turn still belongs where it was said.
            let at = self
                .queued
                .partition_point(|(id, _)| self.said_as.get(id).unwrap_or(id) < &said);
            self.queued.insert(at, (number, prompt));
            self.said_as.insert(number, said);
        }
        self.next_turn()
    }

    /// The turn ended. One that failed, but for being stopped, waits on the person with what
    /// failed as what it asks: a rate limit, a sign-in, an error the agent's service gave, which
    /// the agent will not get past by itself. A sign-in the agent has ways of is offered
    /// (`wants_sign_in`). A turn that ended well was said by someone signed in, however they
    /// did it, so none is wanted any more.
    fn turn_ended(&mut self, answer: Result<&Value, &Value>) -> Vec<Out> {
        let turn = self.turn.take();
        self.own = false;
        let said_as = turn.and_then(|turn| self.said_as.remove(&turn)).or(turn);
        if let (Err(error), Some(said_as), true) = (answer, said_as, self.signs_in_for(answer)) {
            self.said.clear();
            return self.wants_sign_in(error, said_as);
        }
        self.asking = None;
        if answer.is_ok() {
            self.holds = true;
            self.signs_in = self.signs_in.filter(|wanted| *wanted != SignsIn::ToSay);
        }
        let short = answer.ok().and_then(fell_short);
        let mut outs: Vec<Out> = answer
            .err()
            .or(short.as_ref())
            .map(failure)
            .into_iter()
            .collect();
        outs.extend(self.said_last());
        let failed = answer.err().filter(|error| !wire::is_cancelled(error));
        if let Some(error) = failed.or(short.as_ref()) {
            outs.extend(waits_on_failure(error));
        } else if !self.agents_busy() {
            // Agents it started may work on after its turn: the session works until they end.
            outs.push(Out::Report("activity=finished".to_owned()));
        }
        outs.extend(self.next_turn());
        outs
    }

    /// The report of what the agent said last in the work it ended, if it said anything.
    fn said_last(&mut self) -> Option<Out> {
        let said = shortened(&std::mem::take(&mut self.said), SAID_MOST_CHARS)?;
        Some(Out::Report(format!("said={}", escaped(&said))))
    }

    /// The conversation's agent, in its session `of`, says or does something. With no turn of
    /// the person's in flight it works by itself, and the session is at work until it says that
    /// is over (`work_over`). What comes of a conversation the person left is not this one's.
    fn goes_on(&mut self, of: Option<&str>) -> Vec<Out> {
        let ours = of.is_some() && of == self.session.as_deref();
        match ours && self.says_over {
            true => self.works_by_itself(),
            false => Vec::new(),
        }
    }

    /// The agent works though the person typed nothing it has not answered.
    fn works_by_itself(&mut self) -> Vec<Out> {
        if self.turn.is_some() || self.own {
            return Vec::new();
        }
        let was = self.busy();
        self.own = true;
        self.said.clear();
        match was || !self.asks.is_empty() {
            true => Vec::new(),
            false => vec![Out::Report("activity=working".to_owned())],
        }
    }

    /// The agent says a piece of its work is over: what it came to cost, which Claude's adapter
    /// says as each ends and at no other time (0.120.1). One the person's words began ends with
    /// the answer to them (`turn_ended`); one it began by itself ends here.
    fn work_over(&mut self) -> Vec<Out> {
        self.says_over = true;
        self.rests()
    }

    /// What the agent did by itself is over.
    fn rests(&mut self) -> Vec<Out> {
        if !std::mem::take(&mut self.own) || self.turn.is_some() {
            return Vec::new();
        }
        let mut outs: Vec<Out> = self.said_last().into_iter().collect();
        if !self.busy() {
            outs.push(Out::Report("activity=finished".to_owned()));
        }
        outs
    }

    /// Whether a turn that ended with `answer` was refused for want of a sign-in that the
    /// person can be offered: the agent has ways of one.
    fn signs_in_for(&self, answer: Result<&Value, &Value>) -> bool {
        let code = answer.err().and_then(|error| error.get("code"));
        let refused = code.and_then(Value::as_i64) == Some(wire::NOT_SIGNED_IN);
        refused && !self.ways.is_empty()
    }

    /// Whether an agent the agent started is at work, or waits on the person.
    fn agents_busy(&self) -> bool {
        self.agents.values().any(|agent| agent.busy)
    }

    /// Whether the session is at work: its agent's turn, what its agent does by itself, or an
    /// agent it started.
    fn busy(&self) -> bool {
        self.turn.is_some() || self.own || self.agents_busy()
    }

    // MARK: What the agent says and asks

    fn noticed(&mut self, method: &str, params: &Value) -> Vec<Out> {
        match method {
            "session/update" => self.updated(params),
            WITHDRAWN => self.withdrawn(params),
            _ => Vec::new(),
        }
    }

    /// Whether what the agent says or asks with `params` is of a conversation the person left.
    fn is_of_one_left(&self, params: &Value) -> bool {
        let of = params.get("sessionId").and_then(Value::as_str);
        of.is_some_and(|of| self.left.iter().any(|left| left == of))
    }

    fn updated(&mut self, params: &Value) -> Vec<Out> {
        if self.is_of_one_left(params) {
            return Vec::new();
        }
        let update = &params["update"];
        let text = |at: &str| update.pointer(at).and_then(Value::as_str);
        if text("/sessionUpdate") == Some("subagent_update") {
            return self.agent_updated(update);
        }
        // What an agent it started says and does is that agent's, not what it ends its turn with.
        let of = params.get("sessionId").and_then(Value::as_str);
        if of.is_some_and(|of| self.agents.contains_key(of)) {
            return Vec::new();
        }
        match text("/sessionUpdate") {
            // What the agent calls the conversation names the session, said again or not.
            Some("session_info_update") => {
                let title = text("/title").and_then(|title| shortened(title, LINE_MOST_CHARS));
                return title.map(Out::Title).into_iter().collect();
            }
            Some("agent_message_chunk") if !self.replaying => {
                let outs = self.goes_on(of);
                self.said.push_str(text("/content/text").unwrap_or(""));
                return outs;
            }
            Some("agent_thought_chunk") if !self.replaying => return self.goes_on(of),
            // What it said before it went on working is not what it ended its turn with.
            Some("tool_call") if !self.replaying => {
                self.said.clear();
                return self.goes_on(of);
            }
            Some("usage_update") if !self.replaying && update["cost"].is_object() => {
                return self.work_over();
            }
            Some("available_commands_update") => {
                let commands = update.get("availableCommands").filter(|all| all.is_array());
                return commands.cloned().map(Out::Commands).into_iter().collect();
            }
            Some(PLACE) if !self.replaying => return self.placed(update),
            _ => {}
        }
        Vec::new()
    }

    /// The agent named a place in the conversation. One it can go back to, named in a turn,
    /// is before what the person said in that turn: the log notes the place with the number
    /// of the request it holds those words by, for the app to offer going back to it.
    fn placed(&self, update: &Value) -> Vec<Out> {
        let goes_back = update.pointer("/capabilities/rewind");
        let place = update.get("cursorId").and_then(Value::as_str);
        let (Some(turn), Some(place), true) =
            (self.turn, place, goes_back.is_some_and(Value::is_object))
        else {
            return Vec::new();
        };
        let said = self.said_as.get(&turn).copied().unwrap_or(turn);
        vec![Out::Note(json!({ "back": { "to": place, "said": said } }))]
    }

    /// An agent the agent started was announced, or says how it stands now. Every field but its
    /// session is a patch: one left out is as it was. One said again while a conversation is
    /// taken up went with the agent that ran it.
    fn agent_updated(&mut self, update: &Value) -> Vec<Out> {
        let Some(session) = update.get("sessionId").and_then(Value::as_str) else {
            return Vec::new();
        };
        if self.replaying || self.agents.get(session).is_some_and(|agent| agent.left) {
            return Vec::new();
        }
        let was = self.busy();
        let agent = self.agents.entry(session.to_owned()).or_insert(Started {
            busy: true,
            ..Started::default()
        });
        if let Some(can) = update.get("capabilities") {
            agent.cancels = can.get("cancel").is_some_and(Value::is_object);
        }
        if let Some(state) = update.get("state") {
            let state = state.get("state").and_then(Value::as_str);
            agent.busy = matches!(state, Some("running" | "requires_action"));
        }
        match (was, self.busy()) {
            (true, false) if self.asks.is_empty() => {
                vec![Out::Report("activity=finished".to_owned())]
            }
            (false, true) if self.asks.is_empty() => {
                vec![Out::Report("activity=working".to_owned())]
            }
            _ => Vec::new(),
        }
    }

    /// The agent takes back a request for leave it made: the person has nothing to answer.
    fn withdrawn(&mut self, params: &Value) -> Vec<Out> {
        let before = self.asks.len();
        self.asks
            .retain(|(asked, _, _)| Some(asked) != params.get("requestId"));
        if self.asks.len() == before || !self.asks.is_empty() {
            return Vec::new();
        }
        // Between turns, the last one is over and may not have been looked at.
        let is = if self.busy() { "working" } else { "finished" };
        vec![Out::Report(format!("activity={is}"))]
    }

    /// The agent asks for leave, or asks questions: the person is to answer. Anything else it
    /// asks of the bridge is something the bridge does not offer.
    ///
    /// Leave to use the app's own tools is given at once: none changes a file, and what one does
    /// to the window is undone by a press (ADR-0030).
    fn asked(&mut self, id: &Value, method: &str, params: &Value) -> Vec<Out> {
        if let Some(once) = allows_own_tool(method, params) {
            return vec![Out::Deliver(wire::result(id, outcome(Some(once))))];
        }
        let (wants, what) = match method {
            "session/request_permission" => (Wants::Leave, params.pointer("/toolCall/title")),
            QUESTIONS if params.get("mode").and_then(Value::as_str) == Some("url") => {
                (Wants::Page, params.get("message"))
            }
            QUESTIONS => (Wants::Answers, params.get("message")),
            _ => return vec![Out::Send(wire::refusal(id))],
        };
        if self.is_of_one_left(params) {
            return vec![Out::Deliver(wire::result(id, unanswered(wants)))];
        }
        let mut outs = Vec::new();
        if wants == Wants::Page {
            let Some(page) = page(params) else {
                return vec![Out::Send(wire::not_taken(id))];
            };
            outs.push(Out::Note(json!({ "page": page })));
            // They picked the sign-in that sends them there, so they are not asked again whether
            // they go: the agent waits until they have signed in, or stop it.
            if self.is_for_sign_in(params) {
                self.shown = true;
                outs.push(Out::Send(wire::result(id, went(Some(WENT)))));
                return outs;
            }
        }
        let of = params.get("sessionId").and_then(Value::as_str);
        let of = of
            .filter(|of| self.agents.contains_key(*of))
            .map(str::to_owned);
        self.asks.push((id.clone(), wants, of));
        let what = on_a_line(what.and_then(Value::as_str).unwrap_or(""));
        let asks = match wants {
            Wants::Leave => format!("allow={what};"),
            Wants::Answers | Wants::Page => format!("question={what}"),
        };
        outs.push(Out::Report(asks));
        outs.push(Out::Report("activity=needs-you".to_owned()));
        outs
    }

    /// Whether what the agent asks with `params` is part of a sign-in it was asked for, which it
    /// names by the number of that request (`requestId`), as no conversation is open for it.
    fn is_for_sign_in(&self, params: &Value) -> bool {
        let of = params.get("requestId").and_then(wire::number);
        of.is_some_and(|of| self.waiting.get(&of) == Some(&Asked::SignIn))
    }

    /// Whether the agent's `request`, which the person has not answered, sends them to a page.
    fn sends_to_page(&self, request: &Value) -> bool {
        let page = |ask: &(Value, Wants, Option<String>)| ask.0 == *request && ask.1 == Wants::Page;
        self.asks.iter().any(page)
    }

    // MARK: What the app orders

    /// Answers the agent's `request` with `answer`, when it is one the person has not
    /// answered and waits for what the answer is.
    fn answer(&mut self, request: &Value, wants: Wants, answer: Value) -> Vec<Out> {
        let asked = |ask: &&(Value, Wants, Option<String>)| ask.0 == *request && ask.1 == wants;
        let Some(at) = self.asks.iter().position(|ask| asked(&ask)) else {
            return Vec::new();
        };
        self.asks.remove(at);
        let mut outs = vec![Out::Send(wire::result(request, answer))];
        if self.asks.is_empty() {
            // Between turns the agent asks too, for a tool's sign-in say: nothing else would say
            // that the person is no longer needed. They are here, so nothing is news to them.
            let is = if self.busy() { "working" } else { "idle" };
            outs.push(Out::Report(format!("activity={is}")));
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
        let mut outs = self.leave_work();
        self.before = self.session.take();
        // It may be one left before. The agent says it again from here on.
        self.left.retain(|left| left != session);
        self.resumes = Some(session.to_owned());
        let mut params = self.opening();
        params["sessionId"] = json!(session);
        outs.push(Out::Note(json!({ "earlier": { "session": session } })));
        outs.push(Out::Send(self.request(Asked::Earlier, method, params)));
        outs
    }

    /// Leaves what is at work in the conversation the person leaves: what the agent does by itself
    /// is stopped, and so is each agent it started that can be; what they asked is answered with no
    /// choice made, and none holds the session at work any more, whatever it says after.
    fn leave_work(&mut self) -> Vec<Out> {
        let was = self.own || self.agents_busy();
        let mut outs: Vec<Out> = self.stop_own().into_iter().collect();
        self.left.extend(self.session.clone());
        outs.extend(self.stop_agents());
        for agent in self.agents.values_mut() {
            *agent = Started {
                left: true,
                ..Started::default()
            };
        }
        if was {
            outs.push(Out::Report("activity=finished".to_owned()));
        }
        outs
    }

    /// The earlier conversation is the one open now; or it could not be taken up, which the
    /// log notes, and the one that was open still is.
    fn taken_up(&mut self, answer: Result<&Value, &Value>) -> Vec<Out> {
        let earlier = self.resumes.take();
        let before = self.before.take();
        let mut outs = Vec::new();
        match answer {
            Ok(_) => {
                self.session = earlier;
                // What was said in it before, which a sign-in must not open a new one over.
                self.holds = true;
                outs.extend(self.start_with());
                outs.extend(self.close(before));
            }
            Err(error) => {
                self.session = before;
                // One left before is still left: what its agent says there is not of this one.
                self.left.extend(earlier);
                outs.push(failure(error));
            }
        }
        self.is_back();
        // What it said again is not what it ends its next turn with.
        self.said.clear();
        outs.extend(self.next_turn());
        outs
    }

    /// Closes the conversation `left`, when the agent closes one, and with it what still runs
    /// there: the end of that would set the agent to work again, where nobody sees it.
    fn close(&mut self, left: Option<String>) -> Option<Out> {
        let left = left.filter(|left| self.closes && self.session.as_ref() != Some(left))?;
        let params = json!({ "sessionId": left });
        Some(Out::Send(self.request(
            Asked::Close,
            "session/close",
            params,
        )))
    }

    /// The conversation open now is one the person may have left before.
    fn is_back(&mut self) {
        let open = self.session.as_ref();
        self.left.retain(|left| Some(left) != open);
    }

    /// Begins a new conversation in place of the one open, between turns: the agent goes on
    /// with nothing of what was said. The log notes it first, so what follows reads as the
    /// new one. What the person says meanwhile waits for it.
    fn fresh(&mut self) -> Vec<Out> {
        let (Some(_), None) = (&self.session, self.turn) else {
            return Vec::new();
        };
        let mut outs = self.leave_work();
        self.before = self.session.take();
        let params = self.opening();
        outs.push(Out::Note(json!({ "fresh": true })));
        outs.push(Out::Send(self.request(Asked::Fresh, "session/new", params)));
        outs
    }

    /// The new conversation is the one open now; the one left is closed, when the agent
    /// closes one, and is among the earlier ones it lists. Or none was begun, which the log
    /// notes, and the one that was open still is.
    fn begun_fresh(&mut self, answer: Result<&Value, &Value>) -> Vec<Out> {
        let before = self.before.take();
        let named = answer.map(session_id);
        let mut outs = Vec::new();
        self.said.clear();
        match named {
            Ok(Some(session)) => {
                self.session = Some(session.to_owned());
                outs.extend(self.start_new(answer.unwrap_or(&Value::Null)));
                outs.extend(self.close(before));
                outs.extend(self.list());
            }
            Ok(None) => {
                self.session = before;
                outs.push(failure(&missing_session()));
            }
            Err(error) => {
                self.session = before;
                outs.push(failure(error));
            }
        }
        self.is_back();
        // What the person said meanwhile is said in the one open now, whichever that is.
        let mut turn = self.next_turn();
        turn.extend(outs);
        turn
    }

    /// Whether the agent has been asked to go back and has not answered.
    fn goes_back(&self) -> bool {
        self.waiting.values().any(|asked| *asked == Asked::Back)
    }

    /// Has the agent go back to `place`, one it named, between turns: it forgets what was
    /// said from there on. What the person says meanwhile waits for it, and is said from
    /// there. Nothing in a turn, while something said waits, or while it is going back. What it
    /// does by itself is stopped first: it comes after that place.
    fn back(&mut self, place: &str) -> Vec<Out> {
        let between = self.turn.is_none() && self.queued.is_empty() && self.steering.is_empty();
        let (Some(session), true, false) = (&self.session, between, self.goes_back()) else {
            return Vec::new();
        };
        let params = json!({ "sessionId": session, "cursorId": place });
        let mut outs: Vec<Out> = self.stop_own().into_iter().collect();
        outs.push(Out::Send(self.request(Asked::Back, GO_BACK, params)));
        outs
    }

    /// The agent answered going back: it did, or the log notes why not, in its words, and the
    /// conversation is as it was. What the person said meanwhile is said either way.
    fn gone_back(&mut self, answer: Result<&Value, &Value>) -> Vec<Out> {
        let mut outs: Vec<Out> = answer.err().map(failure).into_iter().collect();
        // What it said before the place it went back to is not what it ends its next turn with.
        self.said.clear();
        outs.extend(self.next_turn());
        outs
    }

    fn set(&mut self, asked: Asked, method: &str, mut params: Value) -> Vec<Out> {
        let Some(session) = &self.session else {
            return Vec::new();
        };
        params["sessionId"] = json!(session);
        vec![Out::Send(self.request(asked, method, params))]
    }

    /// Stops the turn, or what the agent does by itself, and every agent it started that is at
    /// work and can be stopped: each is told, and each thing asked is answered with no choice
    /// made, as the protocol has it. The agent then ends the turn itself, and says each agent
    /// stopped. No answer is owed for what it does by itself, so that is over as it is told.
    fn stop(&mut self) -> Vec<Out> {
        // A sign-in by the agent's program is what there is to stop while it runs: ended, its
        // ways are listed again (`ran`).
        if self.program {
            return vec![Out::EndSignIn];
        }
        // One the agent does itself is taken back: an agent that takes that answers the request
        // as stopped (`signed_in`), and any other goes on waiting for the person.
        let signs_in = self
            .waiting
            .iter()
            .find(|(_, asked)| **asked == Asked::SignIn);
        if let Some((number, _)) = signs_in {
            let params = json!({ "requestId": number });
            return vec![Out::Send(wire::notice(WITHDRAWN, params))];
        }
        let Some(session) = self.session.clone().filter(|_| self.busy()) else {
            return Vec::new();
        };
        let own = self.stop_own();
        let turn = self.turn.filter(|_| own.is_none());
        let does_by_itself = own.is_some();
        let mut outs: Vec<Out> = own.or(turn.map(|_| cancel(&session))).into_iter().collect();
        outs.extend(self.stop_agents());
        if does_by_itself && !self.busy() {
            outs.push(Out::Report("activity=finished".to_owned()));
        }
        outs
    }

    /// Stops what the agent does by itself, if it does something. No answer is owed for it, so it
    /// is over as the agent is told.
    fn stop_own(&mut self) -> Option<Out> {
        let session = self.session.as_deref()?;
        std::mem::take(&mut self.own).then(|| cancel(session))
    }

    /// Tells every agent the agent started that is at work and can be stopped to stop, and
    /// answers each thing asked with no choice made.
    fn stop_agents(&mut self) -> Vec<Out> {
        let stoppable = self
            .agents
            .iter()
            .filter(|(_, agent)| agent.busy && agent.cancels);
        let mut outs: Vec<Out> = stoppable.map(|(agent, _)| cancel(agent)).collect();
        for (asked, wants, _) in std::mem::take(&mut self.asks) {
            outs.push(Out::Send(wire::result(&asked, unanswered(wants))));
        }
        outs
    }

    /// Stops the agent the agent started that runs in `session`, when it is at work and can be
    /// stopped on its own: it is told, and what it asked is answered with no choice made.
    fn stop_agent(&mut self, session: &str) -> Vec<Out> {
        let stops = self
            .agents
            .get(session)
            .is_some_and(|agent| agent.busy && agent.cancels);
        if !stops {
            return Vec::new();
        }
        let mut outs = vec![Out::Send(wire::notice(
            "session/cancel",
            json!({ "sessionId": session }),
        ))];
        let (its, others) = std::mem::take(&mut self.asks)
            .into_iter()
            .partition(|(_, _, of)| of.as_deref() == Some(session));
        self.asks = others;
        for (asked, wants, _) in its {
            outs.push(Out::Send(wire::result(&asked, unanswered(wants))));
        }
        outs
    }
}

/// The answer to a request the person did not answer, as the protocol has it for one whose
/// turn was stopped.
fn unanswered(wants: Wants) -> Value {
    match wants {
        Wants::Leave => outcome(None),
        Wants::Answers => json!({ "action": "cancel" }),
        Wants::Page => went(None),
    }
}

/// The answer to an agent that sends the person to a page: whether they went, by the choice
/// picked, or none.
fn went(option: Option<&str>) -> Value {
    let action = match option {
        Some(WENT) => "accept",
        Some(_) => "decline",
        None => "cancel",
    };
    json!({ "action": action })
}

/// The `lines` an agent or its program says of a sign-in, as the log notes them for the app.
fn says(lines: &[String]) -> Out {
    Out::Note(json!({ "says": lines }))
}

/// What the program that signs the person in `asks`, as the form an agent would send for it.
fn asked_by_program(request: &Value, asks: &str) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": request,
        "method": QUESTIONS,
        "params": {
            "mode": "form",
            "message": asks,
            "requestedSchema": {
                "type": "object",
                "properties": { ANSWER: { "type": "string" } },
            },
        },
    })
}

/// The page the agent sends the person to with `params`, as the log notes it for the app to show:
/// its address, and what the agent says of it, such as a code to type there. `None` for an
/// address the app would not open: only the web's, over an encrypted line.
fn page(params: &Value) -> Option<Value> {
    let said = |name: &str| params.get(name).and_then(Value::as_str);
    let url = said("url")?;
    let plain = |letter: char| !letter.is_whitespace() && !letter.is_control();
    let safe = url.starts_with(WEB) && url.chars().all(plain);
    safe.then(|| json!({ "url": url, "about": said("message").unwrap_or("").trim() }))
}

/// What sets the agent's option `option` to `value`: one of the values it lists, or on or off,
/// which the protocol names as such.
fn set_to(option: &str, value: &Value) -> Value {
    match value {
        Value::Bool(_) => json!({ "configId": option, "type": "boolean", "value": value }),
        _ => json!({ "configId": option, "value": value }),
    }
}

/// A capability the agent names but says it has not.
fn is_off(flag: &Value) -> bool {
    matches!(flag, Value::Null | Value::Bool(false))
}

/// `what` is asked, as a report says it: a line, cut where it is long.
pub(crate) fn on_a_line(what: &str) -> String {
    let what = shortened(&what.replace(';', ","), LINE_MOST_CHARS);
    escaped(&what.unwrap_or_default())
}

/// The answer to a request for leave: the choice picked, or none.
fn outcome(option: Option<&str>) -> Value {
    match option {
        Some(option) => json!({ "outcome": { "outcome": "selected", "optionId": option } }),
        None => json!({ "outcome": { "outcome": "cancelled" } }),
    }
}

/// Whether `message` asks leave for one of the app's own tools, which nobody is asked for.
fn own_tool(message: &Value) -> bool {
    let method = message.get("method").and_then(Value::as_str);
    method.is_some_and(|method| allows_own_tool(method, &message["params"]).is_some())
}

/// The choice that allows this once a request for leave to use one of the app's own tools.
/// `None` for any other request. Claude's adapter names the server a tool is of and says it was
/// given with the conversation (`dynamic`), so a server the person set up under the same name
/// is not taken for the app's; Codex asks no leave for a tool that says it only reads or
/// destroys nothing (2026-12-22, adapters 0.119.2 and 2.17.0).
fn allows_own_tool<'a>(method: &str, params: &'a Value) -> Option<&'a str> {
    let of = params.pointer("/toolCall/_meta/claudeCode/mcpServer")?;
    if method != "session/request_permission"
        || of["name"] != crate::guide::NAME
        || of["source"] != "dynamic"
    {
        return None;
    }
    let choices = params.get("options")?.as_array()?;
    let once = choices
        .iter()
        .find(|choice| choice["kind"] == "allow_once")?;
    once.get("optionId")?.as_str()
}

/// The answer to questions: the form as the person filled it in, or declined when they
/// answered none.
fn filled(content: Option<&Value>) -> Value {
    match content {
        Some(content) => json!({ "action": "accept", "content": content }),
        None => json!({ "action": "decline" }),
    }
}

/// What a way of signing in has in its `_meta` when it is a program the agent names itself, as
/// before the protocol had `terminal`: GitHub Copilot's (1.0.129), which asked for it only says
/// that the person isn't signed in.
const NAMES_PROGRAM: &str = "/_meta/terminal-auth";
/// What a way of signing in has in its `_meta` when it is a key of the person's: Codex's adapter
/// (2.18.0) lists it before the ChatGPT account, and takes the key from its environment.
const KEY: &str = "/_meta/api-key";
/// The ways of signing in to an agent that says what it `can` do, in its order. One with no
/// name goes by its id. One that is its own program to run (`"type":"terminal"`, or
/// `NAMES_PROGRAM`) is run with the arguments and the environment it gives.
fn ways_of_signing_in(can: &Value) -> Vec<Way> {
    let ways = can.get("authMethods").and_then(Value::as_array);
    let way = |way: &Value| {
        let id = way.get("id")?.as_str()?;
        let said = |at: &str| way.get(at).and_then(Value::as_str);
        Some(Way {
            id: id.to_owned(),
            name: said("name").unwrap_or(id).to_owned(),
            about: said("description").unwrap_or("").trim().to_owned(),
            runs: match way.pointer(NAMES_PROGRAM) {
                Some(named) if said("type") != Some("terminal") => Some(runs(named)),
                _ => (said("type") == Some("terminal")).then(|| Runs {
                    program: None,
                    ..runs(way)
                }),
            },
            by_key: said("type") == Some("env_var") || way.pointer(KEY).is_some(),
        })
    };
    ways.into_iter().flatten().filter_map(way).collect()
}

/// How a program that signs the person in is run, as the `way` that is one describes it.
fn runs(way: &Value) -> Runs {
    let arguments = way.get("args").and_then(Value::as_array);
    let arguments = arguments.into_iter().flatten().filter_map(Value::as_str);
    let environment = way.get("env").and_then(Value::as_object);
    let set = |(name, value): (&String, &Value)| Some((name.clone(), value.as_str()?.to_owned()));
    Runs {
        program: way
            .get("command")
            .and_then(Value::as_str)
            .map(str::to_owned),
        arguments: arguments.map(str::to_owned).collect(),
        environment: environment.into_iter().flatten().filter_map(set).collect(),
        typed: false,
    }
}

fn session_id(opened: &Value) -> Option<&str> {
    opened
        .get("sessionId")?
        .as_str()
        .filter(|id| !id.trim().is_empty())
}

fn missing_session() -> Value {
    json!({ "message": "The agent opened no session. Try starting a new session." })
}

/// The reports that a turn which failed with `error` waits on the person, what failed, in the
/// agent's words, being what the session asks ("You've hit your limit · resets 5pm").
fn waits_on_failure(error: &Value) -> [Out; 2] {
    let text = error.get("message").and_then(Value::as_str);
    let line = shortened(text.unwrap_or(FAILED), LINE_MOST_CHARS).unwrap_or_default();
    [
        Out::Report("activity=needs-you".to_owned()),
        Out::Report(format!("notice={}", escaped(&line))),
    ]
}

/// Has the agent stop what it does in its `session`.
fn cancel(session: &str) -> Out {
    let params = json!({ "sessionId": session });
    Out::Send(wire::notice("session/cancel", params))
}

/// What is said of a turn that ended with `result` before what was asked was done, though nothing
/// failed: it waits on the person as one that failed does. `None` for one that ended well, or
/// was stopped.
fn fell_short(result: &Value) -> Option<Value> {
    let why = match result.get("stopReason").and_then(Value::as_str)? {
        "refusal" => "The agent declined to go on with this.",
        "max_tokens" => "The answer was cut off at the longest the agent can give.",
        "max_turn_requests" => "The agent stopped at the most steps it takes in one turn.",
        _ => return None,
    };
    Some(json!({ "message": why }))
}

/// The note that says the agent refused with `error`, in its own words and no more: what
/// the person does next is listed for them.
fn refused(error: &Value) -> Out {
    let text = error.get("message").and_then(Value::as_str);
    Out::Note(json!({ "error": {
        "text": text.unwrap_or(FAILED),
        "code": error.get("code"),
    } }))
}

/// The note that says the agent answered with `error`.
fn failure(error: &Value) -> Out {
    let text = error
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or(FAILED);
    let text = if error.get("code").and_then(Value::as_i64) == Some(wire::NOT_SIGNED_IN) {
        let reason = text.trim_end_matches(['.', ' ']);
        format!("{reason}. Sign in with the agent's own program in a terminal, then reopen the session.")
    } else {
        text.to_owned()
    };
    Out::Note(json!({ "error": {
        "text": text,
        "code": error.get("code"),
    } }))
}

/// What is said when folders were to be added for an agent that takes none: no conversation
/// opens, as the agent's own program does not start with a flag it does not take. Going on
/// would be a conversation that cannot see what the person said it should.
fn takes_no_folders() -> Value {
    json!({ "message": "The agent can't start with a folder added: it works in one folder only." })
}

/// The error that says the agent refused, with `error`, to start with the option `set`: what
/// was asked for first, then why in the agent's words.
fn not_started_with(set: Option<(String, String)>, error: &Value) -> Value {
    let why = error.get("message").and_then(Value::as_str);
    let why = why.unwrap_or(FAILED).trim_end_matches(['.', ' ']);
    let asked = match set {
        Some((option, value)) => format!("The agent can't start with {option} set to {value}"),
        None => "The agent can't start as asked".to_owned(),
    };
    json!({ "message": format!("{asked}: {why}."), "code": error.get("code") })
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
