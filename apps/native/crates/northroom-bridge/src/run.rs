//! The bridge as it runs: it starts the agent, then passes on what the agent says and what
//! the app orders, one thing at a time, until either is gone.

use crate::client::{self, Client, Out, StartsWith};
use crate::desk::Desk;
use crate::log::{self, Log};
use crate::order::Order;
use crate::registry::Listed;
use crate::sign_in::Program;
use crate::tools::{Call, Tools};
use crate::voice::{self, Does, Voice};
use crate::words::{self, Words};
use crate::{attach, next, programs, ready, start, trust, tty};
use serde_json::{json, Map, Value};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

/// What the bridge was started to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asked {
    /// The folder it keeps its files in.
    pub keeps_in: PathBuf,
    pub what: What,
    /// What the conversation starts with: the agent's options that are set, and the folders
    /// besides the session's that the agent works in.
    pub starts_with: StartsWith,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum What {
    /// A new conversation with this agent of the registry's.
    Begin(String),
    /// The conversation with this id, taken up again.
    Resume(String),
}

/// What `arguments` ask for: `<agent> --keeps-in <folder>` for a new conversation with an
/// agent, `--resumes <id> --keeps-in <folder>` for one taken up again, each with a
/// `--sets <option>=<value>` for every option of the agent's it starts with and an
/// `--adds <folder>` for every folder the agent works in besides the session's. `None` when
/// they ask for neither, for an option to be set without saying which or to what, or for a
/// folder not named by its whole path: a conversation that could not start as asked does not
/// start as something else.
pub fn asked(arguments: &[String]) -> Option<Asked> {
    let after = |flag: &str| {
        let at = arguments.iter().position(|argument| argument == flag)?;
        arguments.get(at + 1).cloned()
    };
    let keeps_in = PathBuf::from(after(crate::KEEPS_IN)?);
    let what = match after(crate::RESUMES) {
        Some(id) => What::Resume(id),
        None => What::Begin(
            arguments
                .first()
                .filter(|agent| !agent.starts_with('-'))?
                .clone(),
        ),
    };
    Some(Asked {
        keeps_in,
        what,
        starts_with: StartsWith {
            sets: sets(arguments)?,
            adds: adds(arguments)?,
        },
    })
}

/// What follows each `flag` in `arguments`; `None` in the place of one nothing follows.
fn each_after<'a>(
    arguments: &'a [String],
    flag: &'a str,
) -> impl Iterator<Item = Option<&'a String>> {
    let said = arguments.iter().enumerate();
    said.filter(move |(_, argument)| *argument == flag)
        .map(|(at, _)| arguments.get(at + 1))
}

/// The folders `arguments` have the agent work in besides the session's: what follows each
/// `--adds`. `None` when one is not a whole path, from the root: the agent is told folders by
/// nothing else, and the bridge does not guess what a part of one was meant from.
fn adds(arguments: &[String]) -> Option<Vec<String>> {
    each_after(arguments, crate::ADDS)
        .map(|folder| {
            folder
                .filter(|folder| Path::new(folder).is_absolute())
                .cloned()
        })
        .collect()
}

/// The options `arguments` have the conversation start with: what follows each `--sets`, as
/// an option's id and its value either side of the first `=`. `None` when one names no option
/// or no value.
fn sets(arguments: &[String]) -> Option<Vec<(String, String)>> {
    each_after(arguments, crate::SETS)
        .map(|set| {
            let (option, value) = set?.split_once('=')?;
            (!option.is_empty() && !value.is_empty()).then(|| (option.to_owned(), value.to_owned()))
        })
        .collect()
}

/// One thing that happened.
enum Event {
    /// The agent said this, as it was started that many times, in its protocol or beside it.
    Heard(usize, Value),
    Aside(Words),
    Told(Order),
    /// The agent called one of the app's own tools.
    Called(Call),
    /// The agent's program that signs the person in said something, or ended: well, or with what
    /// went wrong.
    ProgramSaid(Words),
    SignedIn(Option<String>),
    /// The sign-in the agent was asked for by this number was begun a while ago.
    LookAgain(u64),
    /// Something of the agent's voice.
    Voice(voice::Line),
    /// Something for the log to say.
    Noted(Value),
    AgentGone(usize),
    AppGone,
}

/// A conversation the bridge is to run: its id and log, and what it is with.
struct Conversation {
    id: String,
    log: Log,
    agent: String,
    folder: PathBuf,
    /// The agent's id for it, when it is taken up again.
    theirs: Option<String>,
}

/// Runs the bridge to its end. The status is the program's: 0 when the agent ended by itself.
pub fn run(asked: &Asked) -> i32 {
    let mut conversation = match conversation(asked) {
        Ok(conversation) => conversation,
        Err(why) => {
            eprintln!("{why}");
            return 2;
        }
    };
    let _quiet = tty::quiet();
    tty::report(&format!("session={}", conversation.id));
    let mut opened = json!({ "agent": conversation.agent, "folder": conversation.folder });
    let sets = asked.starts_with.sets.iter();
    let sets: Map<String, Value> = sets.map(|(id, value)| (id.clone(), json!(value))).collect();
    if !sets.is_empty() {
        opened["sets"] = Value::Object(sets);
    }
    conversation.log.note(&json!({ "opened": opened }));
    match converse(&mut conversation, asked) {
        Ok(status) => status,
        Err(why) => {
            conversation.log.note(&json!({ "error": { "text": why } }));
            tty::report("activity=finished");
            eprintln!("{why}");
            1
        }
    }
}

/// The conversation `asked` for: a new one in the folder the bridge was started in, or the
/// one its log tells of.
fn conversation(asked: &Asked) -> Result<Conversation, String> {
    let unreadable = |error: std::io::Error| format!("The conversation can't be kept: {error}.");
    match &asked.what {
        What::Begin(agent) => {
            let id = new_id().map_err(unreadable)?;
            Ok(Conversation {
                log: Log::open(&log::file(&asked.keeps_in, &id)).map_err(unreadable)?,
                id,
                agent: agent.clone(),
                folder: std::env::current_dir().map_err(unreadable)?,
                theirs: None,
            })
        }
        What::Resume(id) => {
            let file = log::file(&asked.keeps_in, id);
            let begun = is_id(id).then(|| log::begun(&file)).flatten();
            let begun = begun.ok_or("There is no such conversation to take up again.")?;
            Ok(Conversation {
                log: Log::open(&file).map_err(unreadable)?,
                id: id.clone(),
                agent: begun.agent,
                folder: PathBuf::from(begun.folder),
                theirs: begun.session,
            })
        }
    }
}

/// Whether `id` can name a conversation's log: letters, digits and `-`.
pub(crate) fn is_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|letter| letter.is_ascii_alphanumeric() || letter == '-')
}

/// A new conversation's id, at random (a version 4 UUID).
fn new_id() -> std::io::Result<String> {
    let mut bytes = [0u8; 16];
    programs::random(&mut bytes)?;
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

/// Starts the conversation's agent and passes things on until one side is gone.
fn converse(conversation: &mut Conversation, asked: &Asked) -> Result<i32, String> {
    let keeps_in = asked.keeps_in.as_path();
    let (events, happened) = mpsc::channel();
    // Read from the start: what the person says while the agent's first program is fetched is
    // more than a terminal holds unread.
    listen(tty::orders(), events.clone(), Event::AppGone, |line| {
        Order::read(line).map(Event::Told)
    });
    let Some(meanwhile) = trusted(conversation, keeps_in, &happened)? else {
        return Ok(0);
    };
    let log = &mut conversation.log;
    let listed = ready::ready(&conversation.agent, keeps_in, |note| log.note(&note))?;
    let voices = events.clone();
    let listens = new_id().and_then(|name| {
        voice::Listening::to(&listed.id, (keeps_in, &name), move |line| {
            let _ = voices.send(Event::Voice(line));
        })
    });
    // It goes on without a voice, and the log says why.
    let listens = listens.unwrap_or_else(|why| {
        log.note(&json!({ "no-voice": why.to_string() }));
        None
    });
    let mut agent = Agent {
        listed: &listed,
        keeps_in,
        folder: &conversation.folder,
        voice: listens,
        events: events.clone(),
        starts: 0,
        running: None,
        errors: None,
    };
    agent.start()?;
    update(&listed.id, keeps_in, events.clone());

    let folder = conversation.folder.to_string_lossy().into_owned();
    let (mut client, first) = Client::begin(
        &folder,
        conversation.theirs.take(),
        asked.starts_with.clone(),
    );
    // The bridge's own name for the socket: the conversation's is another bridge's too, when it
    // is taken up again before that one is gone.
    let calls = events.clone();
    let tools = new_id().and_then(|name| {
        let tools = Tools::listen(keeps_in, &name, move |call| {
            let _ = calls.send(Event::Called(call));
        })?;
        Ok((tools.server()?, tools))
    });
    // It goes on without the tools, and the log says why.
    let _tools = match tools {
        Ok((server, tools)) => {
            client.serve(server);
            Some(tools)
        }
        Err(why) => {
            let note = json!({ "no-tools": why.to_string() });
            conversation.log.note(&note);
            None
        }
    };
    client.carry(next::read(keeps_in, &conversation.agent).picked);
    let mut passing = Passing {
        client,
        next: (keeps_in, &conversation.agent),
        desk: Desk::new(&conversation.folder),
        log: &mut conversation.log,
        agent,
        failed: None,
        signs_in: Program::of(&listed, keeps_in, &conversation.folder),
        voice: Voice::default(),
        to_voice: None,
        events,
    };
    passing.perform(first);
    let agent_gone = passing.pass_on(meanwhile.into_iter().chain(happened));
    let failed = passing.failed.take();
    let child = passing.agent.over(agent_gone);
    Ok(ended(
        child,
        agent_gone,
        failed,
        &listed.name,
        &mut conversation.log,
    ))
}

/// The conversation's agent, which is started again once its own program has signed the person in.
struct Agent<'a> {
    listed: &'a Listed,
    keeps_in: &'a Path,
    folder: &'a Path,
    /// Where its voice is listened for, for one that has a voice.
    voice: Option<voice::Listening>,
    events: Sender<Event>,
    /// How many times it was started: what an earlier start still says is not listened to.
    starts: usize,
    /// The one running, and what it is told by.
    running: Option<(Child, ChildStdin)>,
    /// Ends once all it said beside the protocol was passed on.
    errors: Option<Receiver<()>>,
}

impl Agent<'_> {
    /// Starts it, in place of the one running when there is one.
    fn start(&mut self) -> Result<(), String> {
        if let Some((child, to_agent)) = self.running.take() {
            start::close(child, to_agent);
        }
        self.starts += 1;
        let (voice, errors) = (self.voice.as_ref(), Stdio::piped());
        let mut child = start::start(self.listed, self.keeps_in, self.folder, voice, errors)?;
        let piped = (child.stdin.take(), child.stdout.take(), child.stderr.take());
        let (Some(to_agent), Some(from_agent), Some(errors)) = piped else {
            return Err(format!("{} could not be started.", self.listed.name));
        };
        let start = self.starts;
        let gone = Event::AgentGone(start);
        listen(from_agent, self.events.clone(), gone, move |line| {
            let message = serde_json::from_str(line).ok()?;
            Some(Event::Heard(start, message))
        });
        let events = self.events.clone();
        let (passed_on, all) = mpsc::channel::<()>();
        words::hear(
            errors,
            move |said| {
                // Where it went before it was listened to: into the session's terminal. The end of
                // it all is heard as this goes.
                let _still = &passed_on;
                let _ = std::io::stderr().write_all(said);
            },
            move |words| {
                let _ = events.send(Event::Aside(words));
            },
        );
        self.errors = Some(all);
        self.running = Some((child, to_agent));
        Ok(())
    }

    /// Writes `message` to it, on a line of its own. One that can't be written is lost: the agent
    /// has gone, which the bridge learns as its output ends.
    fn give(&mut self, message: &Value) {
        if let Some((_, to_agent)) = &mut self.running {
            let _ = writeln!(to_agent, "{message}").and_then(|()| to_agent.flush());
        }
    }

    /// It is told no more. One that went `by_itself` has its last words passed on first, which say
    /// why.
    fn over(&mut self, by_itself: bool) -> Option<Child> {
        if let Some(all) = self.errors.take().filter(|_| by_itself) {
            let _ = all.recv_timeout(LAST_WORDS);
        }
        self.running.take().map(|(child, _)| child)
    }
}

/// How often what is trusted is looked at while a conversation asks about its folder. It is
/// looked at, not watched, since nothing else in the bridge watches a file: it is the time of
/// two files, and only while the question stands.
const LOOKS_AGAIN: Duration = Duration::from_secs(1);

/// Asks the person whether they trust the conversation's folder, when it has settings that an
/// agent would take up and nobody has trusted them (`trust`), and waits for the answer: nothing
/// is started in it before. One given in another conversation in the folder answers it too, and
/// settings that changed while the question stood are asked about in turn. What the person orders
/// meanwhile, which is for the agent. `None` when the app has gone; an error when the folder is
/// not trusted.
fn trusted(
    conversation: &mut Conversation,
    keeps_in: &Path,
    happened: &Receiver<Event>,
) -> Result<Option<Vec<Event>>, String> {
    let home = std::env::home_dir();
    let kept = trust::Kept::new(keeps_in, home.as_deref());
    let mut meanwhile = Vec::new();
    loop {
        let seen = kept.changed();
        let Some(asked) = kept.untrusted(&conversation.folder) else {
            return Ok(Some(meanwhile));
        };
        let log = &mut conversation.log;
        log.got(&asked.request());
        tty::report(&format!("allow={};", client::on_a_line(&asked.title())));
        tty::report("activity=needs-you");
        let folder = &conversation.folder;
        let Some(answer) = whether_trusted(&kept, (folder, seen), happened, &mut meanwhile) else {
            return Ok(None);
        };
        log.sent(&trust::answer(answer != Trusted::Not));
        if answer == Trusted::Not {
            return Err(NOT_TRUSTED.to_owned());
        }
        tty::report("activity=idle");
        if let Err(why) = (answer == Trusted::Here)
            .then(|| kept.trust(&asked))
            .transpose()
        {
            log.note(&json!({ "not-carried": why.to_string() }));
            return Ok(Some(meanwhile));
        }
    }
}

const NOT_TRUSTED: &str = "The agent was not started: this folder is not trusted.";

/// How a conversation that asked about its folder was answered: in it, or in another in the
/// folder.
#[derive(PartialEq)]
enum Trusted {
    Here,
    Elsewhere,
    Not,
}

/// Whether `folder` was trusted since what is trusted was `seen`, which is kept as it is now.
fn trusted_since(kept: &trust::Kept, folder: &Path, seen: &mut trust::Changed) -> bool {
    let was = std::mem::replace(seen, kept.changed());
    was != *seen && kept.untrusted(folder).is_none()
}

/// Waits for the answer about `folder`, which what is trusted was last `seen` without, and keeps
/// what else happened `meanwhile`. `None` when the app has gone.
fn whether_trusted(
    kept: &trust::Kept,
    (folder, mut seen): (&Path, trust::Changed),
    happened: &Receiver<Event>,
    meanwhile: &mut Vec<Event>,
) -> Option<Trusted> {
    loop {
        let event = match happened.recv_timeout(LOOKS_AGAIN) {
            Ok(event) => event,
            Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) if trusted_since(kept, folder, &mut seen) => {
                return Some(Trusted::Elsewhere)
            }
            Err(RecvTimeoutError::Timeout) => continue,
        };
        let answer = match &event {
            Event::Told(order) => trust::answered(order),
            Event::AppGone => return None,
            _ => None,
        };
        match answer {
            Some(true) => return Some(Trusted::Here),
            Some(false) => return Some(Trusted::Not),
            None => meanwhile.push(event),
        }
    }
}

/// Brings `agent` up to date on a thread of its own, for the sessions begun after this one
/// (`ready::bring_up_to_date`). It goes with the bridge, wherever it has got to.
fn update(agent: &str, keeps_in: &Path, events: Sender<Event>) {
    let (agent, keeps_in) = (agent.to_owned(), keeps_in.to_owned());
    thread::spawn(move || {
        ready::bring_up_to_date(&agent, &keeps_in, |note| {
            let _ = events.send(Event::Noted(note));
        });
    });
}

/// Reads `from` a line at a time on a thread of its own, sending what `read` makes of each
/// line, and `gone` when there is no more.
fn listen<R: Read + Send + 'static>(
    from: R,
    events: Sender<Event>,
    gone: Event,
    read: impl Fn(&str) -> Option<Event> + Send + 'static,
) {
    thread::spawn(move || {
        for line in BufReader::new(from).lines() {
            let Ok(line) = line else {
                break;
            };
            if let Some(event) = read(&line) {
                if events.send(event).is_err() {
                    return;
                }
            }
        }
        let _ = events.send(gone);
    });
}

/// How long after a sign-in was asked for it is looked at again, for an agent that has not said
/// where (`Client::look_again`), and how long the last words of one that went are waited for.
const LOOKS_AGAIN_AFTER: Duration = Duration::from_secs(5);
const LAST_WORDS: Duration = Duration::from_millis(500);

/// The two sides, and what passes between them.
struct Passing<'a> {
    client: Client,
    /// Where what the agent's next conversation opens with is kept, and the agent.
    next: (&'a Path, &'a str),
    /// What the agent calls the app's own tools for.
    desk: Desk,
    log: &'a mut Log,
    agent: Agent<'a>,
    /// What the agent last said went wrong.
    failed: Option<String>,
    /// The agent's own program, as it is run to sign the person in.
    signs_in: Program,
    /// The agent's own voice, and the way to what gives it.
    voice: Voice,
    to_voice: Option<voice::Stream>,
    /// Where what happens is sent: how that program ended is sent there too.
    events: Sender<Event>,
}

impl Passing<'_> {
    /// Passes things on until a side is gone or the conversation has failed. True when it
    /// was the agent that went.
    fn pass_on(&mut self, happened: impl Iterator<Item = Event>) -> bool {
        for event in happened {
            let outs = match event {
                Event::Heard(start, _) | Event::AgentGone(start) if start != self.agent.starts => {
                    continue;
                }
                Event::Heard(_, message) => {
                    if self.client.keeps(&message) {
                        self.log.got(&message);
                    }
                    self.client.heard(&message)
                }
                Event::Called(call) => {
                    self.ask_app(call);
                    Vec::new()
                }
                Event::Told(Order::Done { request, done }) => {
                    tty::report(&self.desk.done(request, done));
                    Vec::new()
                }
                Event::Told(Order::Say { text, files }) => {
                    let pictures = self.client.takes_pictures();
                    self.client.say(attach::blocks(&text, &files, pictures))
                }
                Event::Told(Order::Call { id, offer }) => {
                    let does = self.voice.call(&id, &offer);
                    self.speak(does)
                }
                Event::Told(Order::HangUp(id)) => {
                    let does = self.voice.hang_up(&id);
                    self.speak(does)
                }
                Event::Told(order) => {
                    let stops = (order == Order::Stop).then(|| self.voice.interrupt());
                    let mut outs = self.speak(stops.flatten().into_iter().collect());
                    outs.extend(self.client.told(&order));
                    outs
                }
                Event::Voice(line) => self.voiced(line),
                Event::Aside(words) => self.client.said_aside(&words),
                Event::ProgramSaid(words) => self.client.program_said(&words),
                Event::SignedIn(wrong) => self.client.ran(wrong.as_deref()),
                Event::LookAgain(number) => self.client.look_again(number),
                Event::Noted(note) => {
                    self.log.note(&note);
                    Vec::new()
                }
                Event::AgentGone(_) => return true,
                Event::AppGone => return false,
            };
            self.perform(outs);
            self.offer_voice();
            if self.client.failed() {
                return false;
            }
        }
        false
    }

    /// Something came of the agent's voice.
    fn voiced(&mut self, line: voice::Line) -> Vec<Out> {
        let does = match line {
            voice::Line::Open(stream) => {
                self.to_voice = Some(stream);
                Vec::new()
            }
            voice::Line::Said(message) => self.voice.heard(&message, self.client.answers()),
            voice::Line::Gone => {
                self.to_voice = None;
                self.voice.gone()
            }
        };
        self.speak(does)
    }

    /// Asks whether there is a voice for the conversation that is open, once for each that opens.
    fn offer_voice(&mut self) {
        let open = self.client.session().filter(|_| self.to_voice.is_some());
        if let Some(open) = open.filter(|open| !self.voice.is_of(open)) {
            let does = self.voice.opened(open);
            let outs = self.speak(does);
            self.perform(outs);
        }
    }

    /// Does what the agent's voice has the bridge do, and what is left of it for the session.
    fn speak(&mut self, does: Vec<Does>) -> Vec<Out> {
        let mut outs = Vec::new();
        for does in does {
            match does {
                Does::Tell(message) => {
                    // One that can't be told has gone, which its other way says.
                    let _ = self.to_voice.as_ref().map(|way| voice::tell(way, &message));
                }
                Does::Note(note) => self.log.note(&note),
                Does::Works => outs.extend(self.client.asked_aloud()),
                Does::Rests => outs.extend(self.client.answered_aloud()),
            }
        }
        outs
    }

    /// Asks the app for what one of its own tools was called for, if it is for the app to do.
    fn ask_app(&mut self, call: Call) {
        if let Some(asks) = self.desk.called(call, log::now()) {
            tty::report(&asks);
        }
    }

    fn perform(&mut self, outs: Vec<Out>) {
        for out in outs {
            match out {
                Out::Send(message) => {
                    self.log.sent(&message);
                    self.agent.give(&message);
                }
                Out::Keep(message) => self.log.sent(&message),
                Out::Deliver(message) => self.agent.give(&message),
                Out::Ask(request) => self.log.got(&request),
                Out::Note(note) => {
                    let text = note.pointer("/error/text").and_then(Value::as_str);
                    self.failed = text.map(str::to_owned).or(self.failed.take());
                    self.log.note(&note);
                }
                Out::Report(report) => tty::report(&report),
                Out::Title(title) => tty::title(&title),
                Out::SignIn(runs) => {
                    let (said, ended) = (self.events.clone(), self.events.clone());
                    self.signs_in.start(
                        &runs,
                        move |words| {
                            let _ = said.send(Event::ProgramSaid(words));
                        },
                        move |wrong| {
                            let _ = ended.send(Event::SignedIn(wrong));
                        },
                    );
                }
                Out::Type(answer) => self.signs_in.answer(&answer),
                Out::EndSignIn => self.signs_in.end(),
                Out::LookAgain(number) => {
                    let events = self.events.clone();
                    thread::spawn(move || {
                        thread::sleep(LOOKS_AGAIN_AFTER);
                        let _ = events.send(Event::LookAgain(number));
                    });
                }
                Out::StartAgain => {
                    if let Err(why) = self.agent.start() {
                        let outs = self.client.not_started(&why);
                        // What follows was for the agent that did not start.
                        return self.perform(outs);
                    }
                }
                Out::Next(change) => {
                    let (keeps_in, agent) = self.next;
                    self.note_uncarried(next::keep(keeps_in, agent, &change));
                }
                Out::Commands(commands) => {
                    let (keeps_in, agent) = self.next;
                    self.note_uncarried(next::keep_commands(keeps_in, agent, &commands));
                }
            }
        }
    }

    /// Notes why something was not kept for the agent's next conversation. This one is none the
    /// worse for it: the next starts as this did.
    fn note_uncarried(&mut self, kept: std::io::Result<()>) {
        if let Err(why) = kept {
            self.log.note(&json!({ "not-carried": why.to_string() }));
        }
    }
}

/// Ends the agent's program when it has not ended itself, notes how it ended, and says on
/// the terminal that it ended by itself or what went wrong when the conversation failed. The
/// bridge's status.
fn ended(
    child: Option<Child>,
    by_itself: bool,
    failed: Option<String>,
    name: &str,
    log: &mut Log,
) -> i32 {
    let status = child.and_then(|mut child| {
        if !by_itself {
            let _ = child.kill();
        }
        child.wait().ok()?.code()
    });
    log.note(&json!({ "ended": status }));
    tty::report("activity=finished");
    match (by_itself, failed) {
        // An agent that goes while the conversation is open leaves a shell's prompt in its
        // place: the terminal says why.
        (true, _) => {
            eprintln!("{name} ended{}.", how(status));
            status.unwrap_or(1)
        }
        (false, Some(why)) => {
            eprintln!("{name}: {why}");
            1
        }
        (false, None) => 0,
    }
}

/// How a program that ended with `status` did, as the words after "ended".
fn how(status: Option<i32>) -> String {
    match status {
        Some(0) => String::new(),
        Some(code) => format!(" with status {code}"),
        None => " before it was done".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arguments(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| (*word).to_owned()).collect()
    }

    #[test]
    fn the_arguments_say_which_conversation_and_where_it_is_kept() {
        let begin = asked(&arguments(&["claude-acp", "--keeps-in", "/keeps"])).expect("begin");
        assert_eq!(begin.keeps_in, PathBuf::from("/keeps"));
        assert_eq!(begin.what, What::Begin("claude-acp".to_owned()));
        assert_eq!(begin.starts_with, StartsWith::default());
        let resume = asked(&arguments(&["--resumes", "3f2a", "--keeps-in", "/keeps"]));
        assert_eq!(
            resume.expect("resume").what,
            What::Resume("3f2a".to_owned())
        );
        for wrong in [
            &[][..],
            &["claude-acp"],
            &["--keeps-in", "/keeps"],
            &["--keeps-in"],
        ] {
            assert_eq!(asked(&arguments(wrong)), None, "{wrong:?}");
        }
    }

    #[test]
    fn the_arguments_say_which_of_the_agent_s_options_the_conversation_starts_with() {
        let set = |option: &str, value: &str| (option.to_owned(), value.to_owned());
        let begin = ["claude-acp", "--keeps-in", "/keeps"];
        let with = |more: &[&str]| asked(&arguments(&[&begin[..], more].concat()));
        let both = with(&["--sets", "mode=plan", "--sets", "model=a=b"]).expect("both");
        // In the order asked, and a value keeps an `=` of its own.
        assert_eq!(
            both.starts_with.sets,
            [set("mode", "plan"), set("model", "a=b")]
        );
        assert_eq!(both.what, What::Begin("claude-acp".to_owned()));
        // One taken up again starts with them too.
        let resume = [
            "--resumes",
            "3f2a",
            "--keeps-in",
            "/keeps",
            "--sets",
            "mode=plan",
        ];
        let resume = asked(&arguments(&resume)).expect("resume");
        assert_eq!(resume.what, What::Resume("3f2a".to_owned()));
        assert_eq!(resume.starts_with.sets, [set("mode", "plan")]);
        // An option that is not named, or is set to nothing, starts no conversation.
        for wrong in [
            &["--sets"][..],
            &["--sets", "mode"],
            &["--sets", "=plan"],
            &["--sets", "mode="],
        ] {
            assert_eq!(with(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn the_arguments_say_which_folders_the_agent_works_in_besides_the_session_s() {
        let begin = ["codex-acp", "--keeps-in", "/keeps"];
        let with = |more: &[&str]| asked(&arguments(&[&begin[..], more].concat()));
        let [notes, other] = match cfg!(windows) {
            true => [r"C:\Users\me\My notes", r"D:\b"],
            false => ["/Users/me/My notes", "/b"],
        };
        let two = with(&["--adds", notes, "--sets", "mode=plan", "--adds", other]);
        let two = two.expect("two folders");
        // In the order asked, beside the options, a space in a name and all.
        assert_eq!(two.starts_with.adds, [notes, other]);
        assert_eq!(two.starts_with.sets.len(), 1);
        // One taken up again works in them too.
        let resume = ["--resumes", "3f2a", "--keeps-in", "/keeps", "--adds", other];
        let resume = asked(&arguments(&resume)).expect("resume");
        assert_eq!(resume.starts_with.adds, [other]);
        // A folder not named, or not by its whole path, starts no conversation.
        for wrong in [
            &["--adds"][..],
            &["--adds", "notes"],
            &["--adds", "~/notes"],
        ] {
            assert_eq!(with(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn a_new_conversation_has_an_id_of_its_own() {
        let (one, other) = (new_id().expect("id"), new_id().expect("id"));
        assert_ne!(one, other);
        assert_eq!(one.len(), 36);
        assert!(is_id(&one));
        assert_eq!(one.as_bytes()[14], b'4');
        assert!(!is_id("../etc") && !is_id(""));
    }
}
