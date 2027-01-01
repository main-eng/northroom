//! What was said in a session, read from the history its agent keeps (ADR-0016): what the
//! person asked, what the agent answered and what it did between, for a paired device to show
//! as a conversation where a terminal is hard to read.
//!
//! Each agent keeps its history its own way, in a file it does not document and may change. So
//! a history is only read, never written; a line that does not read as expected is passed
//! over; and a history that reads as nothing is none, which leaves the device showing the
//! terminal as before. Nothing read here is kept, and it goes only to the person's own devices.
//!
//! A session whose agent the app's bridge runs (ADR-0021) has a history of the app's own: the
//! log the bridge keeps of everything it and the agent said to each other (`bridged`). It
//! reads into the same parts, and besides them into what the agent offers and asks (`Live`).

mod bridged;
mod opened;

pub use opened::{offers, opens_with, starts_with};

use crate::terminal::agent::Agent;
use serde::Serialize;
use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// The most characters of one thing said that are kept.
const TEXT_MOST_CHARS: usize = 64 * 1024;
/// The most characters of one step.
const STEP_MOST_CHARS: usize = 160;
/// The most steps one part holds; the steps after them start another.
const STEPS_MOST: usize = 200;
/// The most characters kept of what a step was given, and of what came of it. A command is what
/// the person gives leave for, so the end of a long one is not to be missing from it.
const GIVEN_MOST_CHARS: usize = 16_000;
const CAME_MOST_CHARS: usize = 6000;
/// The most parts one answer carries, and the most bytes of them: well inside the link's
/// longest message.
pub const PARTS_MOST: usize = 100;
const ANSWER_MOST_BYTES: usize = 1024 * 1024;
/// The most of a history's end read. One longer than this keeps its newest part.
const READ_MOST_BYTES: u64 = 256 * 1024 * 1024;
/// The most of a history held in memory at once, but for a line longer than it: a history is
/// read a piece at a time, each ending with a whole line.
const PIECE_BYTES: u64 = 4 * 1024 * 1024;

/// One part of a conversation, in the order it happened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "part", rename_all = "kebab-case")]
pub enum Part {
    /// What the person asked: their words, and the names of the files they sent with them that
    /// are not pictures; and the pictures they sent. A device is sent the pictures apart, and
    /// their names among the words for one that draws none (`remote::protocol::SentPart`).
    You {
        text: String,
        #[serde(skip)]
        pictures: Vec<Picture>,
    },
    /// What the agent answered, as it wrote it (Markdown).
    Said { text: String },
    /// What the agent did between its words, a step a line.
    Did { steps: Vec<String> },
    /// Agents the agent started, each as it stands now, where it started them (ADR-0026).
    /// Those it started together, with nothing said or done between, share one part. An agent
    /// those agents start goes in the conversation's own log too, where it was started.
    Agents { agents: Vec<Sub> },
}

/// A picture the person sent: its path on the session's computer, and what its file was called.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Picture {
    pub path: String,
    pub name: String,
}

impl Part {
    /// The part with the pictures the person sent as their names among the words, for whoever
    /// shows words alone.
    pub fn in_words(self) -> Self {
        match self {
            Self::You { text, pictures } => Self::You {
                text: with_names(&text, pictures.iter().map(|picture| picture.name.as_str())),
                pictures: Vec::new(),
            },
            other => other,
        }
    }

    /// About how many bytes the part is as a message. A part that has grown weighs more.
    pub(crate) fn weight(&self) -> usize {
        match self {
            // With pictures a device is sent the words twice, and each picture's name and path
            // (`remote::protocol::SentPart`).
            Self::You { text, pictures } => {
                let each = pictures
                    .iter()
                    .map(|picture| picture.name.len() * 2 + picture.path.len() + 64);
                text.len() * (1 + usize::from(!pictures.is_empty())) + each.sum::<usize>()
            }
            Self::Said { text } => text.len(),
            Self::Did { steps } => steps.iter().map(|step| step.len() + 4).sum(),
            Self::Agents { agents } => agents.iter().map(Sub::weight).sum(),
        }
    }
}

/// One agent another started, as its row says: what it is called and what it is for, as the
/// one that started it said; how it stands; what it has done; and when it began and ended.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Sub {
    /// The agent's id for it: the session it runs in.
    pub id: String,
    pub title: String,
    /// What kind of agent it is, as the one that started it says (`general-purpose`).
    pub about: String,
    pub state: SubState,
    /// How many steps it took with its tools, and the last of them: in the words its agent
    /// gave for what the step is for when it gave some, else as the agent names the step.
    pub steps: usize,
    pub last: String,
    /// How many files it changed.
    pub files: usize,
    /// Its agent lets it be stopped on its own.
    pub stops: bool,
    /// When it last began to work, and when it ended since, in milliseconds since 1970 as the
    /// bridge's log says (ADR-0026). Not known from a log kept before the log said when, nor of
    /// an agent its agent tells of again as it takes up an earlier conversation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub began: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended: Option<u64>,
}

impl Sub {
    fn weight(&self) -> usize {
        self.id.len() + self.title.len() + self.about.len() + self.last.len() + 24
    }
}

/// How an agent another started stands, as its agent last said.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum SubState {
    Working,
    /// It waits on the person: something it asked.
    NeedsYou,
    /// It ended its work.
    Finished,
    /// It was stopped before it ended, or its agent went.
    Stopped,
    /// It ended on an error, or refused.
    Failed,
    /// Its agent can't say.
    Unknown,
}

impl SubState {
    /// Whether it is at work, or waits on the person to go on.
    pub fn busy(self) -> bool {
        matches!(self, Self::Working | Self::NeedsYou)
    }
}

/// Which parts a device asks for: `count` of them, the ones from part `from` on, else the ones
/// just before part `before`, else the newest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Which {
    pub before: Option<usize>,
    pub from: Option<usize>,
    pub count: usize,
}

/// The parts of `parts` that `window` asks for, and the number of the first. No more than one
/// answer holds: asked for from a part on, the later ones wait; else the earlier ones do.
pub fn windowed(parts: &[Part], window: Which) -> (usize, &[Part]) {
    let count = window.count.clamp(1, PARTS_MOST);
    if let Some(from) = window.from {
        let start = from.min(parts.len());
        let take = fitting(parts[start..].iter().take(count));
        return (start, &parts[start..start + take]);
    }
    let end = window
        .before
        .map_or(parts.len(), |before| before.min(parts.len()));
    let start = end - fitting(parts[..end].iter().rev().take(count));
    (start, &parts[start..end])
}

/// Count from the requested end, weighing each part at most once. Always return
/// the first available part so a device can advance past an oversized message.
fn fitting<'a>(parts: impl Iterator<Item = &'a Part>) -> usize {
    let mut bytes = 0;
    let mut count = 0;
    for part in parts {
        bytes += part.weight();
        if count > 0 && bytes > ANSWER_MOST_BYTES {
            break;
        }
        count += 1;
    }
    count
}

/// A command of the agent's own that the person calls by its name, as the agent lists it:
/// its name without the mark that begins one, and what the agent says it is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub name: String,
    /// Picking a command that takes words leaves it in the box to be completed.
    pub input: bool,
    pub about: String,
}

/// One value an option of the agent's can have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    /// What the agent calls it, and what the person reads.
    pub id: String,
    pub name: String,
    pub about: String,
}

/// An option of the agent's that the person sets to one of its values: its model, how hard it
/// thinks, the mode it works in, whether it is fast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setting {
    pub id: String,
    pub name: String,
    /// The value it has now.
    pub current: String,
    pub values: Vec<Value>,
    pub kind: Kind,
    pub role: Role,
}

/// What an option of the agent's chooses, of what the message box names
/// (`conversation::options`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// The model that answers.
    Model,
    /// How hard it thinks.
    Effort,
    /// The mode it works in: what it does without asking.
    Mode,
    /// Anything else, which the list over the box offers and the box does not name.
    Other,
}

/// A limit of the person's plan with the agent's maker (a week's use, five hours' use), as the
/// agent last said it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Limit {
    /// What the agent calls it.
    pub name: String,
    /// How much of it is used, of a hundred, where the agent says.
    pub used_percent: Option<u8>,
    /// When it starts over, as the agent writes it (a date and time, ISO 8601); nothing when
    /// the agent does not say.
    pub resets: String,
    pub stands: Stands,
}

/// How a limit stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stands {
    /// Far from used up.
    Free,
    /// Nearly used up: the agent says so, or `LIMIT_NEAR_PERCENT` of it is used.
    Near,
    /// Used up: the agent takes nothing more until it starts over.
    Reached,
}

/// How much of a limit is used, of a hundred, when it is nearly used up.
pub const LIMIT_NEAR_PERCENT: u8 = 80;

/// How an option of the agent's is set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// To one of the values the agent lists.
    Choice,
    /// On or off: its values are `SWITCHED_ON` and `SWITCHED_OFF`, which the agent is told as
    /// true and false.
    Switch,
    /// It is the agent's mode as the protocol first had modes, which is set another way.
    Mode,
}

/// The values of an option the agent turns on and off (`Kind::Switch`), as the person types
/// them: what Claude's adapter calls them in the list it gives an app that takes no switches.
pub const SWITCHED_ON: &str = "on";
pub const SWITCHED_OFF: &str = "off";

/// One choice the agent gives with something it asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub id: String,
    pub name: String,
    /// Whether picking it gives the leave asked for this once, and no more than that.
    pub allows_once: bool,
}

/// One answer the agent offers to a question: what it stands for in the answer, and its
/// words.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub value: serde_json::Value,
    pub name: String,
    pub about: String,
}

/// What a field that is answered in the person's own words takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Takes {
    Words,
    /// A number, whole or not.
    Number,
    /// A whole number.
    Whole,
}

/// Where the person's own words answer a question: the field they go in, and what it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    pub field: String,
    pub takes: Takes,
}

/// One question of those an agent asks together.
#[derive(Clone, Debug, PartialEq)]
pub struct Question {
    /// The name the agent gave the answer's field.
    pub field: String,
    /// What it asks.
    pub text: String,
    /// The answers it offers; none when it is answered in words only.
    pub picks: Vec<Pick>,
    /// Any number of them may be picked, not one.
    pub many: bool,
    /// Where the person's own words answer it, when they may.
    pub typed: Option<Typed>,
}

/// A way of signing in to the agent, as the agent names it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Way {
    pub id: String,
    pub name: String,
    /// What the agent says of it, when it says anything.
    pub about: String,
}

/// What the agent waits on the person for.
#[derive(Clone, Debug, PartialEq)]
pub enum Wants {
    /// Leave for something, by one of the choices it gives.
    Leave(Vec<Choice>),
    /// Answers to its questions.
    Answers(Vec<Question>),
    /// A sign-in, by one of the ways it has: the bridge asks for the agent, which opens no
    /// conversation without one.
    SignIn(Vec<Way>),
}

/// The account the person is signed in to the agent with, as the agent tells of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    /// What the agent calls it: the plan, or how it is signed in to ("Claude Max").
    pub label: String,
    /// Whose it is, where the agent says.
    pub email: String,
}

/// Something the agent asks and the person has not answered: which request of the agent's
/// it is, what it is about, and what it waits for.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub request: serde_json::Value,
    pub title: String,
    pub wants: Wants,
    /// The step it asks leave for, by its part and its place among the part's steps in the
    /// conversation's log. None for what an agent another started asks (`by`), whose steps
    /// only its row counts.
    pub step: Option<(usize, usize)>,
    /// The agent another started that asks it, by its id and its title; `None` for the
    /// conversation's own agent.
    pub by: Option<(String, String)>,
}

impl Ask {
    /// The choice that gives the leave asked for this once and no more, where the agent
    /// gives one: what a plain yes means. None for questions, which a yes does not answer.
    pub fn allowing_once(&self) -> Option<&Choice> {
        match &self.wants {
            Wants::Leave(choices) => choices.iter().find(|choice| choice.allows_once),
            Wants::Answers(_) | Wants::SignIn(_) => None,
        }
    }
}

/// What a step holds besides its line: what the agent gave the tool, and what came of it,
/// both as Markdown.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct HeldStep {
    given: String,
    came: String,
}

/// A conversation the agent had before in the same folder, which it can take up in place of
/// the one open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Earlier {
    /// The agent's id for it.
    pub id: String,
    /// What the agent calls it; nothing when it calls it nothing.
    pub title: String,
    /// When it was last added to, as the agent writes it (a date and time, ISO 8601); nothing
    /// when the agent does not say.
    pub updated: String,
}

/// What a conversation through the bridge holds besides what was said, as it stands now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Live {
    pub commands: Vec<Command>,
    pub settings: Vec<Setting>,
    pub asks: Vec<Ask>,
    /// The agent's earlier conversations as it listed them when this one opened, the newest
    /// first.
    pub earlier: Vec<Earlier>,
    /// The limits of the person's plan, as the agent last said they stand, in its order.
    pub limits: Vec<Limit>,
    /// The account the person is signed in to the agent with, while the agent tells of one.
    pub account: Option<Account>,
    /// The agent signs the person out when asked.
    pub signs_out: bool,
    /// What the command that began the conversation has it start with (`northroom_bridge::SETS`):
    /// options of the agent's, each by its id, and the value it asks for.
    pub asked: Vec<(String, String)>,
    /// The conversation just opened is being set to what was `asked` and what the person last
    /// picked (`northroom_bridge::next`): what the agent says it is set to is about to change.
    pub settles: bool,
    /// The agent's own voice.
    pub voice: Voice,
    /// Counts each change to these, so who keeps a copy knows when it is another.
    pub revision: u64,
}

/// The voice of a conversation's agent (`northroom_bridge::voice`), as a device is told of it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Voice {
    /// The person can call the agent.
    pub offers: bool,
    /// The last call.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub call: Option<Call>,
}

/// A call with an agent, by the id its caller gave it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Call {
    pub id: String,
    /// What the caller's device connects by, while the call is on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub answer: Option<String>,
    /// Why it is over, once it is: nothing when one of the two ended it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub over: Option<String>,
}

/// What the conversation's agent said and did.
#[derive(Default)]
pub struct Log {
    parts: Vec<Part>,
    /// Where the step of each thing the agent does is, by the agent's id for it: the part and
    /// the step in it. An agent says more of a step after it began it.
    steps: BTreeMap<String, (usize, usize)>,
    /// What the steps that hold more than their line hold, by part and step.
    holds: BTreeMap<(usize, usize), HeldStep>,
    /// The steps that failed, by part and step: each says so before what it is called.
    failed: std::collections::BTreeSet<(usize, usize)>,
    /// The parts changed after they were first read (a step named anew or given more to
    /// hold, a list of what is to do ticked off, a row of an agent it started), each with the
    /// number of the change that last did, of the `changes` there have been.
    changed: BTreeMap<usize, u64>,
    changes: u64,
    /// The step that is the agent thinking, while it still is.
    thinks: Option<(usize, usize)>,
    /// The parts that show what the agent plans in this turn, by the agent's id for each: what
    /// it lists as to do, or a plan it wrote out.
    plans: BTreeMap<String, usize>,
    /// Where the step of each compaction of its context is, by the agent's id for it.
    compactions: BTreeMap<String, (usize, usize)>,
    /// The agent's turn ended since it last said anything: what it says next is a part of its
    /// own, whether or not what the person said next is between.
    parted: bool,
    /// How full the agent's context was last said to be, of `bridged::FULL_TOLD`.
    full: u64,
    /// How full of a hundred the agent's context is while that is at least the first of
    /// `bridged::FULL_TOLD`, as last said: none under it, and none once the agent compacted it.
    filled: Option<u64>,
    /// The id the agent gave what it is saying in its last part, when it gave one: words with
    /// another id are another message, a part of their own.
    saying: Option<String>,
    /// The requests the bridge gave the agent what the person said by, each by its number
    /// with the part that holds those words (`bridged::back`).
    said_by: BTreeMap<u64, usize>,
    /// The parts that hold something the person said which the agent can go back to before,
    /// each with the agent's id for that place.
    backs: BTreeMap<usize, String>,
    /// The agent is asked to go back, and has not answered.
    going: Option<Going>,
    /// The parts that hold what is being said aloud in a call (`bridged::aloud`).
    aloud: Aloud,
    /// The log was too long to read from its beginning: its first part is not the first of
    /// the conversation.
    begins_later: bool,
}

/// The part that holds what the person is saying aloud, and the one that holds what the agent's
/// voice is, while they are. The two may speak at once.
#[derive(Default)]
struct Aloud {
    person: Option<usize>,
    voice: Option<usize>,
    /// The part the agent was writing as they began to speak, which it may go on with.
    writes: Option<usize>,
}

/// The agent is asked to go back: by which request of the bridge's, and the parts that go
/// once it says it did, from the one it goes back to before up to those there were then.
struct Going {
    request: serde_json::Value,
    from: usize,
    to: usize,
}

impl Log {
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// How full of a hundred the agent's context is, while it is nearly full: from when it
    /// passes the first of `bridged::FULL_TOLD` until it is under it again or compacted.
    pub fn context_full(&self) -> Option<u64> {
        self.filled
    }

    /// The agent's id for the place before what the person said in part `part`, when it can
    /// go back to it: the conversation is then as it was before those words, and every file
    /// as it is now.
    pub fn back_to(&self, part: usize) -> Option<&str> {
        self.backs.get(&part).map(String::as_str)
    }

    /// Whether the first thing the person said in the log is the first they said in the
    /// conversation: before it a new conversation is what there was.
    pub fn from_start(&self) -> bool {
        !self.begins_later
    }

    /// An empty log to follow this one, its changes counted on from this one's: who has taken
    /// in this one's changes misses none of the next one's.
    fn after(&self) -> Self {
        Self {
            changes: self.changes,
            ..Self::default()
        }
    }

    /// The first part that may have more words yet: the last one, or one before it while someone
    /// speaks aloud.
    pub fn grows_from(&self) -> usize {
        let last = self.parts.len().saturating_sub(1);
        let aloud = [self.aloud.person, self.aloud.voice, self.aloud.writes];
        aloud.into_iter().flatten().fold(last, usize::min)
    }

    /// The steps of part `part` that hold more than their line, by their places among the
    /// part's steps.
    pub fn holding(&self, part: usize) -> impl Iterator<Item = usize> + '_ {
        let steps = self.holds.range((part, 0)..(part + 1, 0));
        steps.map(|((_, step), _)| *step)
    }

    /// What step `step` of part `part` holds besides its line, as Markdown: what the agent
    /// gave the tool, then what came of it.
    pub fn held_by(&self, part: usize, step: usize) -> Option<String> {
        self.holds.get(&(part, step)).map(HeldStep::shown)
    }

    /// The parts changed after they were first read, since `seen` such changes were told:
    /// those, and how many changes there have been.
    pub fn changed_since(&self, seen: u64) -> (Vec<usize>, u64) {
        if self.changes == seen {
            return (Vec::new(), seen);
        }
        let since = self.changed.iter().filter(|(_, change)| **change > seen);
        (since.map(|(part, _)| *part).collect(), self.changes)
    }

    /// Part `part` is another than it was when first read.
    fn changed(&mut self, part: usize) {
        self.changes += 1;
        self.changed.insert(part, self.changes);
    }
}

/// An agent another started, as far as its own agent has said. Only what its row says is
/// kept of what it does: none of it shows but there (ADR-0026).
struct Child {
    /// Where its row is in the conversation's own log: the part, and the row in it.
    row: (usize, usize),
    title: String,
    about: String,
    state: SubState,
    /// Its agent lets it be stopped on its own.
    cancels: bool,
    /// Started in a conversation the person left: its row went with that conversation's log,
    /// and nothing it says after changes a row.
    left: bool,
    /// The messages it was told, by their ids: the first is what it is to do, and one after
    /// is the agent that started it writing to it again.
    told: Vec<String>,
    /// The steps it took with its tools, by their ids; the last in words, and whether those
    /// are what its agent said the step is for; and the files they changed.
    calls: Vec<String>,
    last: String,
    described: bool,
    files: std::collections::BTreeSet<String>,
    /// When it last began to work, and when it ended since (`Sub::began`).
    began: Option<u64>,
    ended: Option<u64>,
}

impl Child {
    fn sub(&self, id: &str) -> Sub {
        Sub {
            id: id.to_owned(),
            title: self.title.clone(),
            about: self.about.clone(),
            state: self.state,
            steps: self.calls.len(),
            last: self.last.clone(),
            files: self.files.len(),
            stops: self.cancels,
            began: self.began,
            ended: self.ended,
        }
    }
}

/// What is read of a history: what was said in it, and for a conversation through the bridge
/// what the agent offers and asks, and how each agent it started stands.
#[derive(Default)]
struct Held {
    /// The conversation's own agent's.
    log: Log,
    /// The agents started in it, at any depth, by their ids.
    agents: BTreeMap<String, Child>,
    /// When the line being read was written, when the log says (`northroom_bridge::log::AT`).
    now: Option<u64>,
    live: Live,
    /// The agent is saying an earlier conversation again, the person's side of it too: the
    /// number of the request it does so for, nothing (`Null`) until that request is sent.
    again: Option<serde_json::Value>,
    /// The name of the conversation's own agent: its own (`Claude Code`), else the registry's
    /// id for it, once the log says.
    agent: String,
    /// The conversation the person left for another, until the agent has opened that one.
    leaving: Option<Leaving>,
    /// Counts each time the conversation's own log was put in the place of the one shown: one
    /// left for another, and one shown again when the other could not be opened. Who shows the
    /// parts begins again when it changes.
    replaced: u64,
}

/// The conversation the person left for another, a new one or an earlier one taken up, kept
/// until the agent has opened the other: one it can't open leaves this one open, and showing.
struct Leaving {
    log: Log,
    /// The request the other is opened by, once it is sent; nothing (`Null`) until then.
    request: serde_json::Value,
    /// Opened by `session/new`, whose answer names the conversation it began.
    begun: bool,
    /// What the person said meanwhile: the bridge holds it until the other is opened, and
    /// gives it to this one when the other is not.
    said: Vec<Part>,
}

impl Held {
    /// The row of agent `id` says how it stands now.
    fn refresh(&mut self, id: &str) {
        let Some(child) = self.agents.get(id).filter(|child| !child.left) else {
            return;
        };
        let (sub, (part, row)) = (child.sub(id), child.row);
        let log = &mut self.log;
        let Some(Part::Agents { agents }) = log.parts.get_mut(part) else {
            return;
        };
        match agents.get_mut(row) {
            Some(shown) if *shown == sub => return,
            Some(shown) => *shown = sub,
            None => return,
        }
        log.changed(part);
    }
}

/// Reads one line of an agent's history into what is read so far.
type Reader = fn(&serde_json::Value, &mut Held);

/// A session's history as far as it has been read. The file only grows, so reading again
/// (`catch_up`) takes up where the last reading stopped.
pub struct Reading {
    path: PathBuf,
    reader: Reader,
    /// The bytes read so far, up to the end of the last whole line.
    read: u64,
    held: Held,
}

impl Reading {
    /// The history `agent` keeps of `conversation` under the person's `home`, nothing read
    /// yet. `None` for an agent whose history is not known here, or when it keeps none of this
    /// conversation.
    pub fn of(agent: Agent, home: &Path, conversation: &str) -> Option<Self> {
        let (path, reader): (PathBuf, Reader) = match agent {
            Agent::Claude => (claude_file(home, conversation)?, claude_line),
            // Their histories have no reader yet: a device shows their terminals.
            Agent::Codex
            | Agent::Cursor
            | Agent::Antigravity
            | Agent::OpenCode
            | Agent::Gemini
            | Agent::Grok
            | Agent::Copilot => return None,
        };
        Some(Self {
            path,
            reader,
            read: 0,
            held: Held::default(),
        })
    }

    /// The log the bridge keeps of `conversation` in the folder it `keeps_in`, nothing read
    /// yet. `None` when it keeps none of this conversation.
    pub fn bridged(keeps_in: &Path, conversation: &str) -> Option<Self> {
        if !crate::terminal::resume::is_conversation_id(conversation) {
            return None;
        }
        let path = northroom_bridge::log::file(keeps_in, conversation);
        path.is_file().then(|| Self {
            path,
            reader: bridged::line,
            read: 0,
            held: Held::default(),
        })
    }

    /// The history's file, and how far into it is read: whether there is more is asked of the
    /// disk with these, while the reading is anyone's to use.
    pub fn read_to(&self) -> (PathBuf, u64) {
        (self.path.clone(), self.read)
    }

    /// Reads what the agent has written since the last reading. A file that can't be read
    /// leaves the parts as they were; one shorter than what was read is read from its start.
    pub fn catch_up(&mut self) {
        let Ok(mut file) = fs::File::open(&self.path) else {
            return;
        };
        let Ok(details) = file.metadata() else {
            return;
        };
        let length = details.len();
        if length == self.read {
            return;
        }
        if length < self.read {
            self.read = 0;
            self.held = Held::default();
            self.held.live.revision = u64::MAX;
        }
        // A history too long to read is read from where its last part begins, the line cut at
        // that point left out.
        let skipped = (length - self.read).saturating_sub(READ_MOST_BYTES);
        if skipped > 0 {
            let from = self.read + skipped;
            let cut = whole_lines(&mut file, from, PIECE_BYTES);
            let Some(end) = cut.and_then(|cut| cut.iter().position(|byte| *byte == b'\n')) else {
                return;
            };
            self.read = from + end as u64 + 1;
            self.held.log.begins_later = true;
        }
        while let Some(lines) = whole_lines(&mut file, self.read, PIECE_BYTES) {
            self.read_lines(&lines);
        }
    }

    /// Reads `lines`, the whole lines that follow what was read, into the parts.
    fn read_lines(&mut self, lines: &[u8]) {
        for line in lines.split(|byte| *byte == b'\n') {
            if let Ok(line) = serde_json::from_slice::<serde_json::Value>(line) {
                (self.reader)(&line, &mut self.held);
            }
        }
        self.read += lines.len() as u64;
    }

    /// How far what is read of the history reaches: how many parts its log holds, and how much
    /// the last holds.
    pub fn extent(&self) -> (usize, usize) {
        let log = &self.held.log;
        (log.parts.len(), log.parts.last().map_or(0, Part::weight))
    }

    /// The parts of the conversation's own agent's log.
    pub fn parts(&self) -> &[Part] {
        &self.held.log.parts
    }

    /// What the agent offers and asks now, for a conversation through the bridge; nothing
    /// for another.
    pub fn live(&self) -> &Live {
        &self.held.live
    }

    /// The conversation's agent's log.
    pub fn log(&self) -> &Log {
        &self.held.log
    }

    /// The steps of part `part` that hold more than their line, by their places among the
    /// part's steps.
    pub fn holding(&self, part: usize) -> impl Iterator<Item = usize> + '_ {
        self.held.log.holding(part)
    }

    /// What step `step` of part `part` holds besides its line, as Markdown: what the agent
    /// gave the tool, then what came of it.
    pub fn held_by(&self, part: usize, step: usize) -> Option<String> {
        self.held.log.held_by(part, step)
    }

    /// The parts changed after they were first read, since `seen` such changes were told:
    /// those, and how many changes there have been.
    pub fn changed_since(&self, seen: u64) -> (Vec<usize>, u64) {
        self.held.log.changed_since(seen)
    }

    /// The agents started in the conversation that shows, at any depth, as their rows say, in
    /// the order they were started.
    pub fn agents(&self) -> Vec<Sub> {
        self.agents_that(|_, _| true)
    }

    /// Those of `agents` that `shows` for how they stand and when they ended. Only they are
    /// copied: a conversation may have started hundreds, and its tray asks many times a draw.
    pub fn agents_that(&self, shows: impl Fn(SubState, Option<u64>) -> bool) -> Vec<Sub> {
        let mut agents: Vec<(&String, &Child)> = self
            .held
            .agents
            .iter()
            .filter(|(_, child)| !child.left && shows(child.state, child.ended))
            .collect();
        agents.sort_by_key(|(_, child)| child.row);
        agents
            .into_iter()
            .map(|(id, child)| child.sub(id))
            .collect()
    }

    /// The name of the conversation's own agent.
    pub fn agent(&self) -> &str {
        &self.held.agent
    }

    /// How many times the conversation's own log was put in the place of the one shown: a
    /// conversation left for a new or an earlier one, or one shown again when the other could
    /// not be opened. The parts read before it changed are none of what shows now.
    pub fn replaced(&self) -> u64 {
        self.held.replaced
    }
}

impl HeldStep {
    /// A step that holds what came of it alone: what the agent told the person.
    fn holding(came: String) -> Self {
        Self {
            given: String::new(),
            came,
        }
    }

    fn shown(&self) -> String {
        let between = if self.given.is_empty() || self.came.is_empty() {
            ""
        } else {
            "\n\n"
        };
        format!("{}{between}{}", self.given, self.came)
    }
}

/// The whole lines of `file` from byte `from` on, the last one's end included: about `piece`
/// bytes of them, or one line however long when it is longer than that. `None` when no whole
/// line is there: at the file's end, where the last line may be half written and is read once
/// its end is, or when the file can't be read.
fn whole_lines(file: &mut fs::File, from: u64, piece: u64) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    let mut more = piece;
    loop {
        let had = bytes.len();
        let got = file.by_ref().take(more).read_to_end(&mut bytes).ok()? as u64;
        if let Some(end) = bytes[had..].iter().rposition(|byte| *byte == b'\n') {
            bytes.truncate(had + end + 1);
            return Some(bytes);
        }
        if got < more {
            return None;
        }
        // A line longer than what was read: twice as much is tried.
        more = bytes.len() as u64;
    }
}

/// `text` as one thing said: its ends trimmed, cut to what is kept. `None` for nothing.
fn said(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| crate::sessions::shortened(text, TEXT_MOST_CHARS))
}

/// `text` with `names` under it, as the names of files sent with words are written.
pub(crate) fn with_names<'a>(text: &str, names: impl Iterator<Item = &'a str>) -> String {
    let names = names.collect::<Vec<_>>().join(", ");
    match (text.is_empty(), names.is_empty()) {
        (_, true) => text.to_owned(),
        (true, false) => names,
        (false, false) => format!("{text}\n\n{names}"),
    }
}

/// Adds a step to what the agent is doing, after its last words.
fn did(parts: &mut Vec<Part>, step: String) {
    match parts.last_mut() {
        Some(Part::Did { steps }) if steps.len() < STEPS_MOST => steps.push(step),
        _ => parts.push(Part::Did { steps: vec![step] }),
    }
}

/// One step in words: what the agent said it was for when it said, else the tool and the file,
/// command or search it was used on, else the tool alone.
fn step(tool: &str, input: &serde_json::Value) -> String {
    let given = |key: &&str| {
        let words = input.get(*key)?.as_str()?;
        let line = words.split_whitespace().collect::<Vec<_>>().join(" ");
        (!line.is_empty()).then_some(line)
    };
    // A tool another program lends is named `mcp__<program>__<tool>`.
    let tool = tool.rsplit("__").next().unwrap_or(tool);
    let words = if let Some(purpose) = given(&"description") {
        purpose
    } else if let Some(path) = ["file_path", "path", "notebook_path"]
        .iter()
        .find_map(given)
    {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(&path);
        format!("{tool} {name}")
    } else if let Some(what) = ["command", "pattern", "query", "url", "skill", "prompt"]
        .iter()
        .find_map(given)
    {
        format!("{tool} {what}")
    } else {
        tool.to_owned()
    };
    crate::sessions::shortened(&words, STEP_MOST_CHARS)
}

// MARK: Claude Code

/// Where Claude Code keeps `conversation`: `~/.claude/projects/<a name for its folder>/<id>.jsonl`,
/// one JSON object a line. The folder's name is Claude Code's to choose, so each is looked in.
fn claude_file(home: &Path, conversation: &str) -> Option<PathBuf> {
    if !crate::terminal::resume::is_conversation_id(conversation) {
        return None;
    }
    let name = format!("{conversation}.jsonl");
    fs::read_dir(home.join(".claude").join("projects"))
        .ok()?
        .filter_map(Result::ok)
        .map(|folder| folder.path().join(&name))
        .find(|file| file.is_file())
}

/// Whether `line` says `flag` of itself.
fn flagged(line: &serde_json::Value, flag: &str) -> bool {
    line.get(flag).and_then(serde_json::Value::as_bool) == Some(true)
}

/// One line of Claude Code's history. A `user` line is what the person typed when its content
/// is text; the same kind of line carries what a tool answered and what Claude Code told the
/// agent itself, which are not the person's words, and a command of the agent's own the
/// person called with what it printed (`claude_called`). An `assistant` line holds blocks:
/// `text` is what the agent said, `tool_use` a step, and its thinking is left out.
fn claude_line(line: &serde_json::Value, held: &mut Held) {
    use serde_json::Value;
    // A command and what it printed, as some versions write them down.
    if kind_of(line) == Some("system") {
        let written = line.get("content").and_then(Value::as_str);
        return claude_called(written.unwrap_or(""), held);
    }
    // An agent another agent started, a note Claude Code wrote itself, and its summary of
    // earlier turns.
    if ["isSidechain", "isMeta", "isCompactSummary"]
        .iter()
        .any(|flag| flagged(line, flag))
    {
        return;
    }
    let Some(content) = line.pointer("/message/content") else {
        return;
    };
    match kind_of(line) {
        Some("user") => {
            if let Some(text) = typed(line, content) {
                held.log.parts.push(Part::You {
                    text,
                    pictures: Vec::new(),
                });
            } else if let Some(written) = content.as_str() {
                claude_called(written, held);
            }
        }
        Some("assistant") => {
            for block in content.as_array().into_iter().flatten() {
                agent_block(block, &mut held.log.parts);
            }
        }
        _ => {}
    }
}

/// How much of what a command printed is kept.
const PRINTED_MOST_CHARS: usize = 400;

/// What Claude Code `wrote` down of a command of its own the person called. The command, in
/// `command-name` tags with what it was given in `command-args`, is what the person said;
/// what it printed, in `local-command-stdout` or `-stderr` tags, is a step, written once the
/// command is done: a list it had the person pick from is closed by then. The command a
/// conversation begins with (`/clear`) is how it was begun, and nothing said in it.
fn claude_called(written: &str, held: &mut Held) {
    if let Some(name) = tagged(written, "command-name") {
        let given = tagged(written, "command-args").unwrap_or("");
        let text = said(&format!("{} {}", name.trim(), given.trim()));
        if let Some(text) = text.filter(|_| !held.log.parts.is_empty()) {
            held.log.parts.push(Part::You {
                text,
                pictures: Vec::new(),
            });
        }
        return;
    }
    let printed = ["local-command-stdout", "local-command-stderr"]
        .iter()
        .find_map(|tag| tagged(written, tag));
    let Some(printed) = printed else {
        return;
    };
    let printed = one_line(printed);
    if !printed.is_empty() {
        let printed = crate::sessions::shortened(&printed, PRINTED_MOST_CHARS);
        did(&mut held.log.parts, printed);
    }
}

/// What is between the opening and closing `tag` of `written`.
fn tagged<'a>(written: &'a str, tag: &str) -> Option<&'a str> {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let from = written.find(&open)? + open.len();
    let until = from + written[from..].find(&close)?;
    Some(&written[from..until])
}

/// `printed` for a terminal, as one line of words: without the escapes that colour it, its
/// line ends and runs of spaces each one space.
fn one_line(printed: &str) -> String {
    let mut plain = String::new();
    let mut letters = printed.chars();
    while let Some(letter) = letters.next() {
        if letter != '\u{1b}' {
            plain.push(letter);
            continue;
        }
        // An escape runs to its first letter (`ESC [ 1 ; 3 2 m`).
        for escaped in letters.by_ref() {
            if escaped.is_ascii_alphabetic() {
                break;
            }
        }
    }
    plain.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What kind of block of a line's content `block` is.
fn kind_of(block: &serde_json::Value) -> Option<&str> {
    block.get("type").and_then(serde_json::Value::as_str)
}

/// What the person typed, from a `user` line whose content is `content`: none when the line is
/// what a tool answered or what Claude Code wrote in the person's place.
fn typed(line: &serde_json::Value, content: &serde_json::Value) -> Option<String> {
    use serde_json::Value;
    let origin = line.pointer("/origin/kind").and_then(Value::as_str);
    if origin.is_some_and(|origin| origin != "human") {
        return None;
    }
    let text = match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|block| kind_of(block) == Some("text"))
            .filter_map(|block| block.get("text")?.as_str())
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => return None,
    };
    // What Claude Code wrote in the person's place is in tags or brackets of its own.
    let written = text.trim_start();
    if written.starts_with('<') || written.starts_with("[Request interrupted") {
        return None;
    }
    said(&text)
}

/// One block of an `assistant` line: `text` is what the agent said and `tool_use` a step.
fn agent_block(block: &serde_json::Value, parts: &mut Vec<Part>) {
    use serde_json::Value;
    match kind_of(block) {
        Some("text") => {
            let text = block.get("text").and_then(Value::as_str);
            if let Some(text) = text.and_then(said) {
                parts.push(Part::Said { text });
            }
        }
        Some("tool_use") => {
            let tool = block.get("name").and_then(Value::as_str).unwrap_or("");
            let input = block.get("input").unwrap_or(&Value::Null);
            if !tool.is_empty() {
                did(parts, step(tool, input));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const ID: &str = "0734a619-04ea-49e9-90f0-894b901ce8c8";

    /// A home whose Claude Code keeps conversation `ID` as `lines`.
    fn home(lines: &[&str]) -> (tempfile::TempDir, PathBuf) {
        let home = tempfile::tempdir().expect("home");
        let folder = home.path().join(".claude/projects/-Users-someone-Work");
        fs::create_dir_all(&folder).expect("folder");
        fs::create_dir_all(home.path().join(".claude/projects/-Users-someone-Other"))
            .expect("another folder");
        let file = folder.join(format!("{ID}.jsonl"));
        fs::write(
            &file,
            lines
                .iter()
                .map(|line| format!("{line}\n"))
                .collect::<String>(),
        )
        .expect("history");
        (home, file)
    }

    fn read(lines: &[&str]) -> Vec<Part> {
        let (home, _file) = home(lines);
        let mut reading = Reading::of(Agent::Claude, home.path(), ID).expect("a history");
        reading.catch_up();
        reading.parts().to_vec()
    }

    fn you(text: &str) -> Part {
        Part::You {
            text: text.to_owned(),
            pictures: Vec::new(),
        }
    }

    fn said_part(text: &str) -> Part {
        Part::Said {
            text: text.to_owned(),
        }
    }

    const ASKED: &str = r#"{"type":"user","origin":{"kind":"human"},"message":{"role":"user","content":"Sort the new transactions"}}"#;
    const ANSWERED: &str = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Sorted 41.\n\n- 38 matched"}]}}"#;

    #[test]
    fn a_conversation_reads_as_what_was_asked_done_and_said() {
        let parts = read(&[
            r#"{"type":"mode","mode":"default","sessionId":"x"}"#,
            ASKED,
            r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"hm"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"/Users/someone/Work/money.db"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"rows"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"python3 money.py sync","description":"Sync  the\nbank"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__massive__call_api","input":{"store_as":"t"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Grep","input":{"pattern":"fn main"}}]}}"#,
            ANSWERED,
        ]);
        assert_eq!(
            parts,
            [
                you("Sort the new transactions"),
                Part::Did {
                    steps: vec![
                        "Read money.db".to_owned(),
                        "Sync the bank".to_owned(),
                        "call_api".to_owned(),
                        "Grep fn main".to_owned(),
                    ]
                },
                said_part("Sorted 41.\n\n- 38 matched"),
            ]
        );
    }

    #[test]
    fn a_command_the_person_called_is_what_they_said_and_what_it_printed_a_step() {
        let (home, _file) = home(&[
            r#"{"type":"user","message":{"content":"<command-name>/clear</command-name>\n<command-message>clear</command-message>\n<command-args></command-args>"}}"#,
            r#"{"type":"system","subtype":"local_command","content":"<local-command-stdout></local-command-stdout>"}"#,
            r#"{"type":"user","message":{"content":"Sort the receipts"}}"#,
            r#"{"type":"user","isMeta":true,"message":{"content":"<local-command-caveat>Not for you.</local-command-caveat>"}}"#,
            r#"{"type":"user","message":{"content":"<command-name>/effort</command-name>\n<command-message>effort</command-message>\n<command-args>high</command-args>"}}"#,
            r#"{"type":"user","message":{"content":"<local-command-stdout>\u001b[1mSet effort level to high\u001b[0m:\n  Comprehensive</local-command-stdout>"}}"#,
            r#"{"type":"system","subtype":"local_command","content":"<command-name>/model</command-name>\n<command-args></command-args>"}"#,
            r#"{"type":"system","subtype":"local_command","content":"<local-command-stdout>Kept model as `Fable 5.2`</local-command-stdout>"}"#,
            r#"{"type":"system","subtype":"turn_duration","content":"took a while"}"#,
        ]);
        let mut reading = Reading::of(Agent::Claude, home.path(), ID).expect("a history");
        reading.catch_up();
        assert_eq!(
            reading.parts(),
            [
                you("Sort the receipts"),
                you("/effort high"),
                Part::Did {
                    steps: vec!["Set effort level to high: Comprehensive".to_owned()]
                },
                you("/model"),
                Part::Did {
                    steps: vec!["Kept model as `Fable 5.2`".to_owned()]
                },
            ]
        );
    }

    #[test]
    fn only_the_person_s_own_words_are_theirs() {
        let parts = read(&[
            r#"{"type":"user","isMeta":true,"message":{"content":"a note Claude Code wrote"}}"#,
            r#"{"type":"user","origin":{"kind":"task-notification"},"message":{"content":"a task ended"}}"#,
            r#"{"type":"user","message":{"content":"<command-name>/clear</command-name>"}}"#,
            r#"{"type":"user","message":{"content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#,
            r#"{"type":"user","isCompactSummary":true,"message":{"content":"Earlier, in short"}}"#,
            r#"{"type":"user","isSidechain":true,"message":{"content":"asked of another agent"}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"its answer"}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"image","source":{}},{"type":"text","text":" What is this? "}]}}"#,
        ]);
        assert_eq!(parts, [you("What is this?")]);
    }

    #[test]
    fn what_does_not_read_as_a_line_is_passed_over() {
        let parts = read(&[
            "not json",
            r#"{"type":"assistant"}"#,
            r#"{"type":"assistant","message":{"content":"words, not blocks"}}"#,
            r#"{"type":"user","message":{"content":7}}"#,
            r#"["a","list"]"#,
            ANSWERED,
        ]);
        assert_eq!(parts, [said_part("Sorted 41.\n\n- 38 matched")]);
    }

    #[test]
    fn reading_again_takes_up_where_it_stopped() {
        let (home, file) = home(&[ASKED]);
        let mut reading = Reading::of(Agent::Claude, home.path(), ID).expect("a history");
        reading.catch_up();
        assert_eq!(reading.parts().len(), 1);

        // Half a line is not read until its end is written.
        let (first, rest) = ANSWERED.split_at(40);
        let mut grown = fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .expect("open");
        grown.write_all(first.as_bytes()).expect("half a line");
        reading.catch_up();
        assert_eq!(reading.parts().len(), 1);
        grown
            .write_all(format!("{rest}\n").as_bytes())
            .expect("its end");
        reading.catch_up();
        reading.catch_up();
        assert_eq!(reading.parts().len(), 2);

        // Written anew and shorter, it is read from its start.
        fs::write(&file, format!("{ANSWERED}\n")).expect("anew");
        reading.catch_up();
        assert_eq!(reading.parts(), [said_part("Sorted 41.\n\n- 38 matched")]);
    }

    #[test]
    fn a_history_is_read_a_piece_at_a_time_each_ending_with_a_whole_line() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("lines");
        let lines = |text: &str, from, piece| {
            fs::write(&path, text).expect("lines");
            let mut file = fs::File::open(&path).expect("open");
            whole_lines(&mut file, from, piece).map(|bytes| String::from_utf8(bytes).expect("text"))
        };
        // A piece ends with the last whole line in it, and the next takes up after it.
        assert_eq!(lines("ab\ncd\nef", 0, 4).as_deref(), Some("ab\n"));
        assert_eq!(lines("ab\ncd\nef", 3, 4).as_deref(), Some("cd\n"));
        // A last line with no end yet is not read, and nothing is past the file's end.
        assert_eq!(lines("ab\ncd\nef", 6, 4), None);
        assert_eq!(lines("ab\ncd\nef", 8, 4), None);
        // A line longer than a piece is read whole, with the whole lines read along with it.
        assert_eq!(
            lines("abcdefgh\nij\nk", 0, 2).as_deref(),
            Some("abcdefgh\nij\n")
        );

        // So a history with such a line in it reads as it would have in one go.
        let long = format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","content":"{}"}}]}}}}"#,
            "x".repeat(PIECE_BYTES as usize + 1)
        );
        assert_eq!(read(&[ASKED, &long, ANSWERED]), read(&[ASKED, ANSWERED]));
        assert_eq!(read(&[ASKED, ANSWERED]).len(), 2);
    }

    #[test]
    fn a_history_is_found_by_its_conversation_only() {
        let (home, _file) = home(&[ASKED]);
        assert!(Reading::of(Agent::Claude, home.path(), ID).is_some());
        assert!(Reading::of(Agent::Claude, home.path(), "another-conversation").is_none());
        assert!(Reading::of(Agent::Claude, home.path(), "../../../etc/passwd").is_none());
        assert!(Reading::of(Agent::Codex, home.path(), ID).is_none());
        let empty = tempfile::tempdir().expect("home");
        assert!(Reading::of(Agent::Claude, empty.path(), ID).is_none());
    }

    #[test]
    fn many_steps_and_long_words_are_held_to_what_is_kept() {
        let tool = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{}}]}}"#;
        let long = format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{}"}}]}}}}"#,
            "word ".repeat(TEXT_MOST_CHARS)
        );
        let mut lines = vec![tool; STEPS_MOST + 1];
        lines.push(&long);
        let parts = read(&lines);
        let [Part::Did { steps: first }, Part::Did { steps: second }, Part::Said { text }] =
            parts.as_slice()
        else {
            panic!("two runs of steps and what was said: {}", parts.len());
        };
        assert_eq!((first.len(), second.len()), (STEPS_MOST, 1));
        assert!(text.chars().count() <= TEXT_MOST_CHARS);
        assert!(text.ends_with('…'));
    }

    #[test]
    fn a_window_is_the_newest_parts_the_ones_before_or_the_ones_from_a_part_on() {
        let parts: Vec<Part> = (0..10).map(|number| you(&number.to_string())).collect();
        let window = |before, from, count| {
            let (first, found) = windowed(
                &parts,
                Which {
                    before,
                    from,
                    count,
                },
            );
            (first, found.len())
        };
        assert_eq!(window(None, None, 4), (6, 4));
        assert_eq!(window(Some(6), None, 4), (2, 4));
        assert_eq!(window(Some(2), None, 4), (0, 2));
        assert_eq!(window(None, Some(9), 4), (9, 1));
        assert_eq!(window(None, Some(10), 4), (10, 0));
        assert_eq!(window(None, Some(99), 4), (10, 0));
        assert_eq!(window(Some(99), None, 0), (9, 1));
        assert_eq!(window(None, None, 5000), (0, 10));
    }

    #[test]
    fn a_window_fits_from_either_end_and_makes_progress_past_a_large_part() {
        let parts = [
            you("x"),
            said_part(&"a".repeat(ANSWER_MOST_BYTES - 1)),
            you("y"),
        ];
        let newest = Which {
            count: 3,
            ..Which::default()
        };
        let first = Which {
            from: Some(0),
            ..newest
        };
        assert_eq!(windowed(&parts, first), (0, &parts[..2]));
        assert_eq!(windowed(&parts, newest), (1, &parts[1..]));
        let large = [said_part(&"a".repeat(ANSWER_MOST_BYTES + 1)), you("x")];
        assert_eq!(windowed(&large, first), (0, &large[..1]));
        assert_eq!(windowed(&large, newest), (1, &large[1..]));
    }

    #[test]
    fn a_window_holds_no_more_than_one_answer_does() {
        let heavy = said_part(&"x".repeat(ANSWER_MOST_BYTES / 2 + 1));
        let parts = vec![heavy.clone(), heavy.clone(), heavy];
        let newest = Which {
            count: 3,
            ..Which::default()
        };
        assert_eq!(windowed(&parts, newest).0, 2);
        let from_first = Which {
            from: Some(0),
            count: 3,
            ..Which::default()
        };
        let (first, found) = windowed(&parts, from_first);
        assert_eq!((first, found.len()), (0, 1));
    }
}
