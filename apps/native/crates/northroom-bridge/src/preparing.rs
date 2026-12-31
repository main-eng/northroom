//! The bridge getting an agent ready (`prepare`): what the agent needs is fetched, the agent is
//! started and a conversation opened, which shows whether it wants the person signed in, and they
//! are signed in when they ask. It is the start of a session's own conversation (`run`), by the
//! same client, with nothing said in it and no log: the first session begins where this ended.

use crate::client::{Client, Out, StartsWith};
use crate::order::Order;
use crate::prepare::{Stands, SIGN_IN};
use crate::programs::{self, end};
use crate::registry::Listed;
use crate::sign_in::Program;
use crate::{next, ready, start};
use serde_json::Value;
use std::fs;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

/// The folder, in the one the bridge keeps its files in, the agent's conversation is opened in:
/// the person has not said yet where they work, and there is nothing in it for an agent to read.
const FOLDER: &str = "preparing";
/// How often a download is looked at for how much of it has come.
const LOOKS_EVERY: Duration = Duration::from_millis(200);

/// One thing that happened. What an agent said, and that it has gone, are of the agent as it was
/// started that many times.
enum Event {
    Heard(usize, Value),
    /// The person asked to be signed in.
    SignIn,
    /// The agent's program that signs them in said something, or ended: well, or with what went
    /// wrong.
    Said(String),
    SignedIn(Option<String>),
    AgentGone(usize),
    AppGone,
}

/// Gets `agent` ready, its files kept in `keeps_in`, and says on the standard output how it
/// stands until it is ready or can't be. The status is the program's: 0 when it is ready.
pub fn prepare(agent: &str, keeps_in: &Path) -> i32 {
    // What this starts, and what that starts (a runner, a download), goes with it (`end`).
    programs::begin();
    let mut says = Says::default();
    let last = prepared(agent, keeps_in, &mut says).unwrap_or_else(Stands::Failed);
    let status = i32::from(last != Stands::Ready);
    says.say(last);
    status
}

/// What was said last, so that only a change is said.
#[derive(Default)]
struct Says(Option<Stands>);

impl Says {
    fn say(&mut self, stands: Stands) {
        if self.0.as_ref() == Some(&stands) {
            return;
        }
        let mut out = std::io::stdout();
        let said = out.write_all(stands.line().as_bytes());
        if said.and_then(|()| out.flush()).is_err() {
            // The app has gone, and nobody is waiting for the agent.
            end();
        }
        self.0 = Some(stands);
    }
}

/// `agent` got ready: the last thing to say of it, or why it can't be.
fn prepared(agent: &str, keeps_in: &Path, says: &mut Says) -> Result<Stands, String> {
    let (events, happened) = mpsc::channel();
    listen(std::io::stdin(), events.clone(), Event::AppGone, |line| {
        (line.trim() == SIGN_IN).then_some(Event::SignIn)
    });
    let listed = got(agent, keeps_in, &happened, says)?;
    says.say(Stands::Getting(None));
    let folder = keeps_in.join(FOLDER);
    fs::create_dir_all(&folder).map_err(|error| error.to_string())?;
    let mut preparing = Preparing {
        client: Client::begin(&folder.to_string_lossy(), None, StartsWith::default()).0,
        signs_in: Program::of(&listed, keeps_in, &folder),
        listed,
        keeps_in: keeps_in.to_owned(),
        folder,
        agent: None,
        starts: 0,
        events,
        why: None,
    };
    preparing.start(says)?;
    let last = preparing.until_ready(&happened, says);
    preparing.close();
    last
}

/// The agent as it is started, once everything it needs is here. How much has come is said
/// meanwhile, and the app going ends it.
fn got(
    agent: &str,
    keeps_in: &Path,
    happened: &Receiver<Event>,
    says: &mut Says,
) -> Result<Listed, String> {
    says.say(Stands::Getting(None));
    let (fetches, fetched) = mpsc::channel();
    let (named, kept_in) = (agent.to_owned(), keeps_in.to_owned());
    let getting = thread::spawn(move || {
        ready::ready(&named, &kept_in, |note| {
            if note.get("fetching").is_some() {
                let _ = fetches.send(());
            }
        })
    });
    let mut coming: Option<Listed> = None;
    while !getting.is_finished() {
        match happened.recv_timeout(LOOKS_EVERY) {
            Ok(Event::AppGone) | Err(RecvTimeoutError::Disconnected) => end(),
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
        }
        if fetched.try_recv().is_ok() {
            coming = ready::to_come(agent, keeps_in);
        }
        if let Some(part) = coming
            .as_ref()
            .and_then(|program| start::has_come(program, keeps_in))
        {
            says.say(Stands::Getting(Some((part * 100.0) as u8)));
        }
    }
    let failed = |_| Err("The agent could not be got ready.".to_owned());
    getting.join().unwrap_or_else(failed)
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
        for line in BufReader::new(from).lines().map_while(Result::ok) {
            if read(&line).is_some_and(|event| events.send(event).is_err()) {
                return;
            }
        }
        let _ = events.send(gone);
    });
}

/// The agent and what passes between it and the app.
struct Preparing {
    client: Client,
    listed: Listed,
    keeps_in: PathBuf,
    folder: PathBuf,
    /// The agent running, and what it is told by.
    agent: Option<(Child, ChildStdin)>,
    /// How many times it was started: what an earlier start still says is not listened to.
    starts: usize,
    signs_in: Program,
    events: Sender<Event>,
    /// What the agent last said went wrong.
    why: Option<String>,
}

impl Preparing {
    /// Starts the agent, in place of the one running when there is one, and begins with it.
    fn start(&mut self, says: &mut Says) -> Result<(), String> {
        self.close();
        self.starts += 1;
        let (listed, errors) = (&self.listed, Stdio::inherit());
        let mut child = start::start(listed, &self.keeps_in, &self.folder, None, errors)?;
        let (Some(to_agent), Some(from_agent)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(format!("{} could not be started.", self.listed.name));
        };
        let start = self.starts;
        let gone = Event::AgentGone(start);
        listen(from_agent, self.events.clone(), gone, move |line| {
            let message = serde_json::from_str(line).ok()?;
            Some(Event::Heard(start, message))
        });
        self.agent = Some((child, to_agent));
        let folder = self.folder.to_string_lossy();
        let (mut client, first) = Client::begin(&folder, None, StartsWith::default());
        client.prepares();
        self.client = client;
        self.done(first, says)
    }

    /// Ends the agent, when it is running.
    fn close(&mut self) {
        if let Some((child, to_agent)) = self.agent.take() {
            start::close(child, to_agent);
        }
    }

    /// Passes things on until a conversation is open with someone signed in, or can't be.
    fn until_ready(
        &mut self,
        happened: &Receiver<Event>,
        says: &mut Says,
    ) -> Result<Stands, String> {
        for event in happened {
            let outs = match event {
                Event::Heard(start, _) | Event::AgentGone(start) if start != self.starts => {
                    continue;
                }
                Event::Heard(_, message) => self.client.heard(&message),
                Event::SignIn => self.sign_in(says),
                Event::Said(said) => {
                    says.say(Stands::SigningIn { said: Some(said) });
                    Vec::new()
                }
                // The protocol has an agent started anew once its program signed the person in:
                // the one running may go on as signed out.
                Event::SignedIn(None) => {
                    self.start(says)?;
                    continue;
                }
                Event::SignedIn(wrong) => self.client.ran(wrong.as_deref()),
                Event::AgentGone(_) => return Err(self.failure()),
                Event::AppGone => end(),
            };
            self.done(outs, says)?;
            if !self.client.is_open() {
                continue;
            }
            if self.is_signed_in() {
                let _ = next::spare(&self.keeps_in, &self.listed.id);
                return Ok(Stands::Ready);
            }
            let outs = self.client.found_signed_out();
            self.done(outs, says)?;
        }
        Err(self.failure())
    }

    /// `perform`s `outs`, and says what went wrong where the client can go no further.
    fn done(&mut self, outs: Vec<Out>, says: &mut Says) -> Result<(), String> {
        self.perform(outs, says);
        if self.client.failed() {
            return Err(self.failure());
        }
        Ok(())
    }

    fn failure(&mut self) -> String {
        let ended = || format!("{} ended before it was ready.", self.listed.name);
        self.why.take().unwrap_or_else(ended)
    }

    /// Whether the person is signed in, now that a conversation is open.
    fn is_signed_in(&self) -> bool {
        start::is_signed_in(&self.listed, &self.keeps_in, &self.folder).unwrap_or(true)
    }

    /// The person asked to be signed in. Asked again while they are, nothing more is done: the app
    /// starts over with another bridge for a person who closed the browser's page, since an agent
    /// that signs them in itself goes on waiting for that one.
    fn sign_in(&mut self, says: &mut Says) -> Vec<Out> {
        let Some(way) = self.client.first_way().map(str::to_owned) else {
            let why = format!(
                "{} takes only a key of yours, set where it starts.",
                self.listed.name
            );
            says.say(Stands::SignedOut { why: Some(why) });
            return Vec::new();
        };
        says.say(Stands::SigningIn { said: None });
        self.why = None;
        self.client.told(&Order::SignIn(way))
    }

    fn perform(&mut self, outs: Vec<Out>, says: &mut Says) {
        for out in outs {
            match out {
                Out::Send(message) | Out::Deliver(message) => self.give(&message),
                Out::Note(note) => self.noted(&note, says),
                Out::SignIn(runs) => {
                    let (said, ended) = (self.events.clone(), self.events.clone());
                    self.signs_in.start(
                        &runs,
                        // There is no room for more than the last of it, and nowhere to answer.
                        move |words| {
                            if let Some(last) = words.told().last() {
                                let _ = said.send(Event::Said(last.clone()));
                            }
                        },
                        move |wrong| {
                            let _ = ended.send(Event::SignedIn(wrong));
                        },
                    );
                }
                Out::EndSignIn => self.signs_in.end(),
                // What the first session starts with is known before it is begun, as it is after
                // any other: the model and effort the box names, and the agent's commands.
                Out::Next(change) => {
                    let _ = next::keep(&self.keeps_in, &self.listed.id, &change);
                }
                Out::Commands(commands) => {
                    let _ = next::keep_commands(&self.keeps_in, &self.listed.id, &commands);
                }
                // The agent is started again whichever way it was signed in to by its program
                // (`until_ready`), and what follows is for a conversation, which this is not.
                Out::StartAgain
                | Out::Keep(_)
                | Out::Report(_)
                | Out::Title(_)
                | Out::Ask(_)
                | Out::Type(_)
                | Out::LookAgain(_) => {}
            }
        }
    }

    /// Takes a `note` of the client's: what went wrong, that it waits on a sign-in, or the page
    /// the person signs in at, for an agent that opens no browser itself.
    fn noted(&mut self, note: &Value, says: &mut Says) {
        if let Some(page) = note.get("page") {
            let of_page = |name: &str| page[name].as_str().unwrap_or_default();
            let said = format!("{} {}", of_page("about"), of_page("url"));
            says.say(Stands::SigningIn { said: Some(said) });
        }
        if let Some(text) = note.pointer("/error/text").and_then(Value::as_str) {
            self.why = Some(text.to_owned());
        }
        if note.get("sign-in").is_some() {
            let why = self.why.take();
            says.say(Stands::SignedOut { why });
        }
    }

    /// Writes `message` to the agent. One that can't be written is lost: the agent has gone,
    /// which is learned as its output ends.
    fn give(&mut self, message: &Value) {
        if let Some((_, to_agent)) = &mut self.agent {
            let _ = writeln!(to_agent, "{message}").and_then(|()| to_agent.flush());
        }
    }
}
