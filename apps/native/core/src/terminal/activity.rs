//! What a terminal's session is doing, for its card and row (ADR-0005): starting, working,
//! needing the person, finished, idle or ended. A program reports this through the title it
//! sets and the notifications it sends or, when Northroom's hooks are installed, through a
//! private escape sequence.

use crate::strings::{self, key};
use crate::theme::Token;

/// Each discriminant is the activity's FFI number (`number`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Activity {
    Starting = 2,
    Working = 3,
    NeedsYou = 4,
    Finished = 5,
    Idle = 1,
    Ended = 6,
}

impl Activity {
    /// Every activity, in number order.
    const ALL: [Self; 6] = [
        Self::Idle,
        Self::Starting,
        Self::Working,
        Self::NeedsYou,
        Self::Finished,
        Self::Ended,
    ];

    /// The activity a device reads as `name` (`remote::protocol::Session`).
    pub(crate) fn named(name: &str) -> Option<Self> {
        Some(match name {
            "starting" => Self::Starting,
            "working" => Self::Working,
            "needs-you" => Self::NeedsYou,
            "finished" => Self::Finished,
            "idle" => Self::Idle,
            "ended" => Self::Ended,
            _ => return None,
        })
    }

    /// The activity's FFI number: 1 idle, 2 starting, 3 working, 4 needs you, 5 finished, 6
    /// ended. 0 means no session is running.
    pub fn number(self) -> u32 {
        self as u32
    }

    /// The activity with `number`; `None` for 0 (no session) or any unknown number.
    pub fn numbered(number: u32) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|activity| activity.number() == number)
    }

    /// Whether files dropped on the terminal are passed to its program as references, which needs
    /// a running program that reads pastes. A starting or ended program reads nothing.
    pub fn takes_references(self) -> bool {
        !matches!(self, Self::Starting | Self::Ended)
    }

    /// The word under a card's name, in `language`.
    pub fn label(self, language: &str) -> &'static str {
        let word = match self {
            Self::Starting => key::TERMINAL_ACTIVITY_STARTING,
            Self::Working => key::TERMINAL_ACTIVITY_WORKING,
            Self::NeedsYou => key::TERMINAL_ACTIVITY_NEEDS_YOU,
            Self::Finished => key::TERMINAL_ACTIVITY_FINISHED,
            Self::Idle => key::TERMINAL_ACTIVITY_IDLE,
            Self::Ended => key::TERMINAL_ACTIVITY_ENDED,
        };
        strings::text(language, word)
    }
}

/// The word under a terminal card's name for `activity`, or for no running session, in
/// `language`.
pub fn label_of(activity: Option<Activity>, language: &str) -> &'static str {
    activity.map_or_else(
        || strings::text(language, key::TERMINAL_NOT_RUNNING),
        |activity| activity.label(language),
    )
}

/// How a terminal's activity looks: the corner dot and the word under a card's name, as theme
/// colour tokens. States worth returning to (working, needs you, finished) use their status
/// colour; the rest stay as muted as the card. The tile has no ring of the state's colour: the
/// dot says it, and in the sessions list the heading over the row says it again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// The dot's colour, with its opacity multiplied by `dot_fade`; `None` for no dot.
    pub dot: Option<Token>,
    pub dot_fade: f64,
    /// The shape the dot takes.
    pub sign: Sign,
    pub label: Token,
}

/// The shape of a session's dot, so each state reads by shape as well as colour. Only states
/// that want attention animate: working spins and needs-you hops. Finished shows a still check
/// and idle a still empty ring.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sign {
    /// A plain dot.
    #[default]
    Dot,
    /// A ring with a fading tail, turning.
    Comet,
    /// A dot that hops up and back.
    Nudge,
    /// A check mark.
    Check,
    /// An empty ring.
    Ring,
}

impl Sign {
    /// Its FFI name.
    pub fn name(self) -> &'static str {
        match self {
            Self::Dot => "dot",
            Self::Comet => "comet",
            Self::Nudge => "nudge",
            Self::Check => "check",
            Self::Ring => "ring",
        }
    }

    /// The sign named `name`; a plain dot for any other.
    pub fn named(name: &str) -> Self {
        [Self::Comet, Self::Nudge, Self::Check, Self::Ring]
            .into_iter()
            .find(|sign| sign.name() == name)
            .unwrap_or(Self::Dot)
    }

    /// Scale factor applied around the dot's centre, so a ring or check reads as clearly as a solid
    /// dot. Any ring around it scales too.
    pub fn growth(self) -> f64 {
        match self {
            Self::Comet | Self::Check => 1.5,
            Self::Ring => 1.2,
            Self::Dot | Self::Nudge => 1.0,
        }
    }
}

/// The look of a terminal doing `activity`, or with no session running.
pub fn look(activity: Option<Activity>) -> Look {
    let quiet = |dot: Option<Token>, dot_fade: f64, sign: Sign| Look {
        dot,
        dot_fade,
        sign,
        label: Token::MutedForeground,
    };
    let status = |colour: Token, label: Token, sign: Sign| Look {
        dot: Some(colour),
        dot_fade: 1.0,
        sign,
        label,
    };
    match activity {
        None => quiet(None, 1.0, Sign::Dot),
        Some(Activity::Idle) => quiet(Some(Token::StatusIdle), 1.0, Sign::Ring),
        Some(Activity::Starting) => quiet(Some(Token::MutedForeground), 1.0, Sign::Dot),
        Some(Activity::Ended) => quiet(Some(Token::MutedForeground), 0.6, Sign::Dot),
        Some(Activity::Working) => status(Token::StatusInfo, Token::Foreground, Sign::Comet),
        Some(Activity::NeedsYou) => status(Token::StatusWarning, Token::StatusWarning, Sign::Nudge),
        Some(Activity::Finished) => status(Token::StatusSuccess, Token::StatusSuccess, Sign::Check),
    }
}

/// What starts Claude Code's title while it waits for the person's next prompt.
const RESTING_MARK: char = '✳';

/// What a title says the program is doing, or `None` if nothing. A leading braille spinner frame
/// is the default in Codex and many other programs, a turning half circle is Claude Code's, and
/// the other marks are Gemini CLI's.
pub fn read_title_activity(title: &str) -> Option<Activity> {
    let first = title.trim_start().chars().next()?;
    match first {
        '\u{2800}'..='\u{28ff}' | '◐'..='◓' => Some(Activity::Working),
        '✦' => Some(Activity::Working),
        '✋' => Some(Activity::NeedsYou),
        '◇' => Some(Activity::Idle),
        _ => None,
    }
}

/// A notification either asks for the person or reports that the turn is done.
pub fn read_notification_activity(text: &str) -> Activity {
    let lowered = text.to_lowercase();
    let asks = [
        "approv",
        "permission",
        "wants to",
        "need your",
        "needs your",
        "waiting for your",
        "question",
    ]
    .iter()
    .any(|needle| lowered.contains(needle));
    if asks {
        Activity::NeedsYou
    } else {
        Activity::Finished
    }
}

/// What one chunk of output reported.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    /// The title set last, if any.
    pub title: Option<String>,
    /// What the app's bridge calls the conversation, last (`Session::called`).
    pub name: Option<String>,
    /// The text of the last notification, if any.
    pub notification: Option<String>,
    /// The activity a launch hook reported last, if any.
    pub activity: Option<Activity>,
    /// The agent's conversation id the hook reported last, checked (`resume::is_conversation_id`).
    pub conversation: Option<String>,
    /// The folder the agent runs in, as the hook reported it last: an absolute path.
    pub conversation_folder: Option<String>,
    /// The conversation the hook said the agent has just opened: as it starts, resumes one
    /// (`/resume`) or starts another (`/clear`).
    pub opened: Option<String>,
    /// What the hook said the agent asks the person, last.
    pub asked: Option<Asked>,
    /// What the hook said the agent said as its turn ended, last (`hook_text`).
    pub said: Option<String>,
    /// What the hook said the agent left running in the background as its turn ended, each in
    /// a line of words; empty when it left nothing (`read_jobs`).
    pub jobs: Option<Vec<String>>,
    /// What the app's bridge asked the app to do for the agent, each as it came: several can
    /// come in one chunk, and none stands for another. One it says was answered is not here.
    pub tools: Vec<String>,
}

impl Changes {
    /// What the chunk reported apart from a title, and `None` when that is nothing. The
    /// emulator supplies titles whole, where a chunk may end in the middle of one. Each other
    /// report counts by itself: what an agent asks or said can come in a chunk of its own.
    pub fn but_the_title(mut self) -> Option<Self> {
        self.title = None;
        (self != Self::default()).then_some(self)
    }
}

/// What a session that needs the person asks them, as its program reported it. Every text is
/// one line without control characters, at most `ASKED_MAX_CHARS` long, and not empty unless
/// said otherwise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Leave to use `tool` on `what`: a command, a file or an address, empty when it named none.
    Permission { tool: String, what: String },
    /// The agent's own question.
    Question(String),
    /// A notice that the agent waits, which says less than a permission or question already
    /// known and so never replaces one.
    Notice(String),
    /// The program in the terminal's foreground waits for a password: it turned the
    /// terminal's echo off and reads a line (`Session::asks_password`).
    Password,
}

impl Asked {
    /// The question as a session's row and notification show it, in `language`.
    pub fn words(&self, language: &str) -> String {
        let words = match self {
            Self::Permission { tool, what } if what.is_empty() => strings::format(
                language,
                key::SESSIONS_ASKS_TOOL,
                &[("tool", tool.as_str())],
            ),
            Self::Permission { tool, what } => strings::format(
                language,
                key::SESSIONS_ASKS_TOOL_WHAT,
                &[("tool", tool.as_str()), ("what", what.as_str())],
            ),
            Self::Question(words) | Self::Notice(words) => words.clone(),
            Self::Password => strings::text(language, key::SESSIONS_ASKS_PASSWORD).to_owned(),
        };
        crate::sessions::shortened(&words, ASKED_MAX_CHARS)
    }
}

/// The longest a question is shown, and the longest any part of one is kept.
const ASKED_MAX_CHARS: usize = 160;

/// `text` from a terminal as one line to show: control characters and line ends become spaces,
/// runs of spaces become one, and it is cut to `ASKED_MAX_CHARS`. `None` when nothing is left.
fn one_line(text: &str) -> Option<String> {
    let spaced: String = text
        .chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect();
    let line = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    // A text cut between the bytes of a character ends in the replacement character.
    let line = line.trim_end_matches('\u{fffd}').trim_end();
    (!line.is_empty()).then(|| crate::sessions::shortened(line, ASKED_MAX_CHARS))
}

/// `text` as the JSON string it was cut from reads: each escape as the character it stands
/// for, a line end as `line_end`, a tab as a space, and an escape that is cut short left out.
fn unescaped(text: &str, line_end: char) -> String {
    let mut read = String::with_capacity(text.len());
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        if letter != '\\' {
            read.push(letter);
            continue;
        }
        match letters.next() {
            Some('n') => read.push(line_end),
            Some('t' | 'r' | 'b' | 'f') => read.push(' '),
            Some('u') => {
                let code: String = letters.by_ref().take(4).collect();
                read.extend(u32::from_str_radix(&code, 16).ok().and_then(char::from_u32));
            }
            Some(other) => read.push(other),
            None => {}
        }
    }
    read
}

/// A hook's text, read out of the JSON it was given, as one line to show.
fn hook_line(text: &str) -> Option<String> {
    one_line(&unescaped(text, ' '))
}

/// The most of what an agent said that is kept.
const SAID_MAX_CHARS: usize = 1200;

/// A hook's text, read out of the JSON it was given, as the lines it was written in: each line
/// without control characters, with runs of spaces as one, and the empty ones left out. `None`
/// when nothing is left.
fn hook_text(text: &str) -> Option<String> {
    let read = unescaped(text, '\n');
    // A text cut between the bytes of a character ends in the replacement character.
    let read: String = read
        .trim_end_matches('\u{fffd}')
        .chars()
        .take(SAID_MAX_CHARS)
        .collect();
    let lines: Vec<String> = read
        .lines()
        .map(|line| {
            let spaced: String = line
                .chars()
                .map(|letter| if letter.is_control() { ' ' } else { letter })
                .collect();
            spaced.split_whitespace().collect::<Vec<_>>().join(" ")
        })
        .filter(|line| !line.is_empty())
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// An OSC longer than this is not a title or notification, so the rest is skipped.
const OSC_MAX_CHARS: usize = 4096;
const TITLE_MAX_CHARS: usize = 512;
const ACTIVITY_OSC: &str = "6973";
const ACTIVITY_PREFIX: &str = "northroom;activity=";
const SESSION_PREFIX: &str = "northroom;session=";
const SESSION_FOLDER_PREFIX: &str = "northroom;session-dir=";
const OPENED_PREFIX: &str = "northroom;opened=";
const NAME_PREFIX: &str = "northroom;name=";
/// A permission the agent asks for: the tool, a semicolon, then what it would run or touch.
const ALLOW_PREFIX: &str = "northroom;allow=";
const QUESTION_PREFIX: &str = "northroom;question=";
const NOTICE_PREFIX: &str = "northroom;notice=";
/// The start of what the agent said as its turn ended.
const SAID_PREFIX: &str = "northroom;said=";
/// What the agent left running in the background as its turn ended: the JSON list Claude Code
/// gives its hooks, after its opening bracket.
const JOBS_PREFIX: &str = "northroom;jobs=";
/// Something the app's bridge asks the app to do for the agent (`sessions::tools`).
const TOOL_PREFIX: &str = "northroom;tool=";
/// The number of one of those that the app has answered.
const TOOL_ANSWERED_PREFIX: &str = "northroom;tool-answered=";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Parser {
    Ground,
    Escape,
    Osc,
    OscEscape,
}

/// Reads what a program reports about itself through escape sequences in its streaming output:
/// the title (OSC 0/2), notifications (OSC 9, OSC 777 notify) and the activity a launch hook
/// reports (OSC 6973). A bare bell means nothing, since shells ring it on a failed completion.
/// State carries across chunks.
pub struct Signals {
    state: Parser,
    osc: String,
    overflowed: bool,
    /// The last report of each kind, oldest first (`again`).
    reported: Vec<(&'static str, String)>,
}

impl Default for Signals {
    fn default() -> Self {
        Self {
            state: Parser::Ground,
            osc: String::new(),
            overflowed: false,
            reported: Vec::new(),
        }
    }
}

/// Which kind of report an OSC is, for keeping the last of each (`Signals::again`). `None`
/// for one that reports nothing read here.
fn report_kind(osc: &str) -> Option<&'static str> {
    let (code, text) = osc.split_once(';').unwrap_or((osc, ""));
    match code {
        "0" | "2" => Some("title"),
        "9" if !text.starts_with("4;") => Some("notification"),
        "777" if text.starts_with("notify;") => Some("notification"),
        // What was asked for once is not asked again.
        ACTIVITY_OSC if text.starts_with(TOOL_PREFIX) => None,
        ACTIVITY_OSC if text.starts_with(TOOL_ANSWERED_PREFIX) => None,
        ACTIVITY_OSC => Some(hook_kind(text)),
        _ => None,
    }
}

/// Which kind of report the hook's `text` is. The three ways of asking are one kind, since
/// each replaces the others.
fn hook_kind(text: &str) -> &'static str {
    [
        (ACTIVITY_PREFIX, "activity"),
        (SAID_PREFIX, "said"),
        (JOBS_PREFIX, "jobs"),
        (SESSION_PREFIX, "session"),
        (SESSION_FOLDER_PREFIX, "session-dir"),
        (OPENED_PREFIX, "opened"),
        (NAME_PREFIX, "name"),
        (ALLOW_PREFIX, "asked"),
        (QUESTION_PREFIX, "asked"),
        (NOTICE_PREFIX, "asked"),
    ]
    .into_iter()
    .find(|(prefix, _)| text.starts_with(prefix))
    .map_or("hook", |(_, kind)| kind)
}

impl Signals {
    /// The program's last report of each kind, as the escape sequences that say them again
    /// in the order they were last said. A terminal shown these after its screen
    /// (`engine::replay`) knows what the session is doing, asks and is called as well as one
    /// that read every byte.
    pub fn again(&self) -> String {
        self.reported
            .iter()
            .map(|(_, osc)| format!("\u{1b}]{osc}\u{7}"))
            .collect()
    }

    /// Keeps `osc` as the last report of its kind.
    fn keep(&mut self, osc: &str) {
        let Some(kind) = report_kind(osc) else {
            return;
        };
        self.reported.retain(|(kept, _)| *kept != kind);
        self.reported.push((kind, osc.to_owned()));
    }

    pub fn observe(&mut self, piece: &str) -> Changes {
        let mut changes = Changes::default();
        for character in piece.chars() {
            self.take(character, &mut changes);
        }
        changes
    }

    /// Feeds one character of output through the escape parser.
    fn take(&mut self, character: char, changes: &mut Changes) {
        match self.state {
            Parser::Ground => {
                if character == '\u{1b}' {
                    self.state = Parser::Escape;
                }
            }
            Parser::Escape => match character {
                ']' => self.reset_osc(Parser::Osc),
                // A second ESC still waits for the character after it.
                '\u{1b}' => {}
                _ => self.state = Parser::Ground,
            },
            Parser::Osc => match character {
                '\u{7}' => self.finish(changes),
                '\u{1b}' => self.state = Parser::OscEscape,
                _ if self.overflowed => {}
                _ if self.osc.chars().count() >= OSC_MAX_CHARS => {
                    self.overflowed = true;
                    self.osc.clear();
                }
                _ => self.osc.push(character),
            },
            Parser::OscEscape if character == '\\' => self.finish(changes),
            // An ESC inside an OSC that does not terminate it abandons the OSC.
            Parser::OscEscape if character == ']' => self.reset_osc(Parser::Osc),
            Parser::OscEscape => self.reset_osc(Parser::Ground),
        }
    }

    /// Moves to `state` with an empty OSC buffer, to start a new OSC or abandon one.
    fn reset_osc(&mut self, state: Parser) {
        self.state = state;
        self.osc.clear();
        self.overflowed = false;
    }

    fn finish(&mut self, changes: &mut Changes) {
        self.state = Parser::Ground;
        if self.overflowed {
            return;
        }
        let osc = std::mem::take(&mut self.osc);
        self.keep(&osc);
        let (code, text) = osc.split_once(';').unwrap_or((&osc, ""));
        match code {
            "0" | "2" => changes.title = Some(text.chars().take(TITLE_MAX_CHARS).collect()),
            // ConEmu's OSC 9;4 is a progress bar, not a notification.
            "9" if !text.starts_with("4;") => changes.notification = Some(text.to_owned()),
            "777" => {
                if let Some(said) = text.strip_prefix("notify;") {
                    changes.notification = Some(said.to_owned());
                }
            }
            ACTIVITY_OSC => read_hook(text, changes),
            _ => {}
        }
    }
}

/// What Northroom's hook reported in one OSC 6973: an activity, what the agent asks, what it
/// said as its turn ended, or its conversation and its folder. An id or folder that is not one
/// is left out, and so is a question or a saying with nothing to show.
fn read_hook(text: &str, changes: &mut Changes) {
    if let Some(activity) = text.strip_prefix(ACTIVITY_PREFIX).and_then(Activity::named) {
        changes.activity = Some(activity);
    } else if let Some(asked) = read_asked(text) {
        changes.asked = Some(asked);
    } else if let Some(said) = text.strip_prefix(SAID_PREFIX) {
        changes.said = hook_text(said);
    } else if let Some(jobs) = text.strip_prefix(JOBS_PREFIX) {
        changes.jobs = Some(read_jobs(jobs));
    } else if let Some(asks) = text.strip_prefix(TOOL_PREFIX) {
        changes.tools.push(asks.to_owned());
    } else if let Some(answered) = text.strip_prefix(TOOL_ANSWERED_PREFIX) {
        changes
            .tools
            .retain(|asks| crate::sessions::tools::request_of(asks).as_deref() != Some(answered));
    } else {
        read_conversation(text, changes);
    }
}

/// What the hook reported of the agent's conversation: what it is called, its id, whether it was
/// just opened, or its folder.
fn read_conversation(text: &str, changes: &mut Changes) {
    if let Some(name) = text.strip_prefix(NAME_PREFIX) {
        changes.name = Some(name.chars().take(TITLE_MAX_CHARS).collect());
    } else if let Some(id) = text
        .strip_prefix(SESSION_PREFIX)
        .filter(|id| crate::terminal::resume::is_conversation_id(id))
    {
        changes.conversation = Some(id.to_owned());
    } else if let Some(id) = text
        .strip_prefix(OPENED_PREFIX)
        .filter(|id| crate::terminal::resume::is_conversation_id(id))
    {
        changes.opened = Some(id.to_owned());
    } else if let Some(folder) = text
        .strip_prefix(SESSION_FOLDER_PREFIX)
        .filter(|folder| folder.starts_with('/') && !folder.chars().any(char::is_control))
    {
        changes.conversation_folder = Some(folder.to_owned());
    }
}

/// What the agent left running, from `list`: the JSON objects of Claude Code's
/// `background_tasks` after its opening bracket, which may be cut short, so one not whole and
/// all after it are left out. Each is called by its description, else its command. The agents
/// it started are left out: a session works while they do.
fn read_jobs(list: &str) -> Vec<String> {
    let mut jobs = Vec::new();
    let mut rest = list.trim_start();
    while rest.starts_with('{') {
        let mut objects = serde_json::Deserializer::from_str(rest).into_iter::<serde_json::Value>();
        let Some(Ok(job)) = objects.next() else {
            break;
        };
        let after = objects.byte_offset();
        let text = |field: &str| job.get(field).and_then(serde_json::Value::as_str);
        if text("type") != Some("subagent") {
            let words = ["description", "command", "name"].into_iter();
            jobs.extend(words.filter_map(text).find_map(one_line));
        }
        rest = rest[after..].trim_start_matches([',', ' ']);
    }
    jobs
}

/// What the hook said the agent asks, if `text` is one of its three ways of saying so.
fn read_asked(text: &str) -> Option<Asked> {
    if let Some(said) = text.strip_prefix(ALLOW_PREFIX) {
        let (tool, what) = said.split_once(';').unwrap_or((said, ""));
        return Some(Asked::Permission {
            tool: hook_line(tool)?,
            what: hook_line(what).unwrap_or_default(),
        });
    }
    if let Some(said) = text.strip_prefix(QUESTION_PREFIX) {
        return hook_line(said).map(Asked::Question);
    }
    hook_line(text.strip_prefix(NOTICE_PREFIX)?).map(Asked::Notice)
}

/// How the foreground agent was started: its arguments, and the folder it works in when it
/// could be read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Launched {
    pub arguments: Vec<String>,
    pub folder: Option<String>,
}

/// One session's changing activity.
pub struct Session {
    pub activity: Activity,
    title: String,
    /// What the app's bridge calls the conversation it is in, once it has said.
    name: Option<String>,
    /// The agent in the terminal's foreground, when one is (`terminal::agent`).
    pub agent: Option<crate::terminal::agent::Agent>,
    /// Something the person started, an agent or any other program, holds the foreground, so the
    /// shell is not at its prompt.
    pub busy: bool,
    /// The program reports through hooks, so its title and notifications are ignored.
    hooked: bool,
    /// The title last showed a working spinner, so a title without one means the turn ended.
    title_working: bool,
    /// Its hooks said the turn ended while the title still turned, so it is finished once the
    /// title rests (`read_reported`).
    ending: bool,
    /// The program has ended. The session keeps waiting for the person until they have seen it.
    ended: bool,
    /// The agent's conversation and the folder it runs in, as its hook reported them, and how
    /// it was started: what resumes it after a relaunch (`resume_command`).
    conversation: Option<String>,
    conversation_folder: Option<String>,
    launched: Launched,
    /// The conversation the agent has just opened, until it is asked for (`take_opened`).
    opened: Option<String>,
    /// What the program asks the person. Kept only while the session needs them.
    asked: Option<Asked>,
    /// What the agent said as its last turn ended. Kept until another turn ends or it leaves.
    said: Option<String>,
    /// What the agent left running in the background as its last turn ended (`jobs`).
    jobs: Vec<String>,
    /// What the session was doing when the program in its foreground began to wait for a
    /// password, while it waits (`asks_password`).
    before_password: Option<Activity>,
}

impl Default for Session {
    fn default() -> Self {
        Self {
            activity: Activity::Starting,
            title: String::new(),
            name: None,
            agent: None,
            busy: false,
            hooked: false,
            title_working: false,
            ending: false,
            ended: false,
            conversation: None,
            conversation_folder: None,
            launched: Launched::default(),
            opened: None,
            asked: None,
            said: None,
            jobs: Vec::new(),
            before_password: None,
        }
    }
}

impl Session {
    /// Applies what a chunk of output reported. `watched` says whether the session is on screen;
    /// a turn that ends while watched counts as seen. Returns whether anything a row, a tab or
    /// the session's screen shows changed: the activity, what the session asks, what its agent
    /// left running, the words of its title, or the conversation its agent is in, which its screen may show
    /// (`sessions::conversation`). A spinner turning at the title's start changes no words
    /// (`sessions::doing_of`), so it redraws nothing.
    pub fn observe(&mut self, changes: &Changes, watched: bool) -> bool {
        let shown = |session: &Self| {
            (
                session.activity,
                session.asked.clone(),
                session.jobs().to_vec(),
                crate::sessions::doing_of(session.called()),
                session.conversation.clone(),
            )
        };
        let before = shown(self);
        self.observe_activity(changes, watched);
        self.hear_asked(changes);
        self.hear_said(changes);
        if let Some(jobs) = &changes.jobs {
            self.jobs.clone_from(jobs);
        }
        before != shown(self)
    }

    /// Keeps what `changes` says the agent said as its turn ended. A turn the person interrupts
    /// says nothing as it ends, so the turn before it is the last that did.
    fn hear_said(&mut self, changes: &Changes) {
        if let Some(said) = &changes.said {
            self.said = Some(said.clone());
        }
    }

    /// What the agent said as its last turn ended, one line of it per line; `None` while it
    /// works or asks, when its terminal shows more, and for a program that reports none.
    pub fn said(&self) -> Option<&str> {
        if matches!(self.activity, Activity::Working | Activity::NeedsYou) {
            return None;
        }
        self.said.as_deref()
    }

    /// What the agent left running in the background as its last turn ended, each in a line of
    /// words; none while it works or asks, or once it has ended. The agent hears when one ends
    /// and starts a turn, which says anew what still runs.
    pub fn jobs(&self) -> &[String] {
        match self.activity {
            Activity::Idle | Activity::Finished => &self.jobs,
            Activity::Starting | Activity::Working | Activity::NeedsYou | Activity::Ended => &[],
        }
    }

    /// Keeps the conversation `changes` says the agent is in. Another one than it was in
    /// (`/clear`, `/resume`) leaves behind what it said last in the one it left.
    fn hear_conversation(&mut self, changes: &Changes) {
        let Some(id) = &changes.conversation else {
            return;
        };
        if self.conversation.as_ref().is_some_and(|held| held != id) {
            self.said = None;
            self.name = None;
        }
        self.conversation = Some(id.clone());
    }

    /// Applies the conversation, title and activity `changes` reports.
    fn observe_activity(&mut self, changes: &Changes, watched: bool) {
        self.hear_conversation(changes);
        if let Some(folder) = &changes.conversation_folder {
            self.conversation_folder = Some(folder.clone());
        }
        if let Some(id) = &changes.opened {
            self.opened = Some(id.clone());
        }
        let read = self.read(changes);
        if let Some(title) = &changes.title {
            self.title.clone_from(title);
        }
        if changes.name.is_some() {
            self.name.clone_from(&changes.name);
        }
        let Some(mut next) = read else {
            return;
        };
        if next == Activity::Finished && watched {
            next = Activity::Idle;
        }
        self.activity = next;
    }

    /// Keeps what `changes` says the program asks while the session needs the person, and
    /// forgets it otherwise. A program without hooks asks in the notification that made it
    /// wait.
    fn hear_asked(&mut self, changes: &Changes) {
        if self.activity != Activity::NeedsYou {
            self.asked = None;
            return;
        }
        let notified = || {
            let said = changes.notification.as_deref().filter(|_| !self.hooked)?;
            (read_notification_activity(said) == Activity::NeedsYou)
                .then(|| one_line(said))?
                .map(Asked::Question)
        };
        match changes.asked.clone().or_else(notified) {
            Some(Asked::Notice(_)) if self.asked.is_some() => {}
            Some(asked) => self.asked = Some(asked),
            None => {}
        }
    }

    /// What the program asks the person, known only while the session needs them.
    pub fn asked(&self) -> Option<&Asked> {
        self.asked.as_ref()
    }

    fn read(&mut self, changes: &Changes) -> Option<Activity> {
        let was_working = self.title_working;
        let titled = changes.title.as_deref().map(read_title_activity);
        if let Some(titled) = titled {
            self.title_working = titled == Some(Activity::Working);
        }
        let read = if let Some(reported) = changes.activity {
            Some(self.read_reported(reported))
        } else if self.hooked {
            titled.and_then(|_| self.read_hooked_title(changes, was_working))
        } else {
            self.read_unhooked(changes, titled.flatten(), was_working)
        };
        read.or_else(|| (self.activity == Activity::Starting).then_some(Activity::Idle))
    }

    /// What a hook reported. Claude Code ends its turn while agents it started in the background
    /// still work, and each of their tools reports working again; its title turns until the last
    /// of them is done. So a turn that ends under a turning title is still working, and is
    /// finished when the title rests.
    fn read_reported(&mut self, reported: Activity) -> Activity {
        self.hooked = true;
        if reported == Activity::Finished && self.title_working {
            self.ending = true;
            return Activity::Working;
        }
        if reported != Activity::Working {
            self.ending = false;
        }
        reported
    }

    /// What the title of a program with hooks says that its hooks do not. A turn woken by its
    /// own background work runs no hook until its first tool, so a turning title is working. A
    /// title back at the mark it rests under ends a turn: finished if a hook said so while it
    /// still turned, idle if no hook did, since Claude Code runs none for a turn the person
    /// interrupts. A session that asks keeps asking while its title rests, as it does under
    /// the question; a title that turns again (`was_working` says it did not before) was
    /// answered, and no hook runs until the tool the person allowed is done.
    fn read_hooked_title(&mut self, changes: &Changes, was_working: bool) -> Option<Activity> {
        if self.title_working {
            let rested = matches!(self.activity, Activity::Idle | Activity::Finished);
            let answered = self.activity == Activity::NeedsYou && !was_working;
            return (rested || answered).then_some(Activity::Working);
        }
        let rests = changes
            .title
            .as_ref()?
            .trim_start()
            .starts_with(RESTING_MARK);
        if !rests || self.activity != Activity::Working {
            return None;
        }
        Some(if std::mem::take(&mut self.ending) {
            Activity::Finished
        } else {
            Activity::Idle
        })
    }

    /// The activity of a program without hooks, read from its notifications and title. A title that
    /// drops its working spinner ends the turn.
    fn read_unhooked(
        &self,
        changes: &Changes,
        titled: Option<Activity>,
        was_working: bool,
    ) -> Option<Activity> {
        if let Some(notification) = &changes.notification {
            return Some(read_notification_activity(notification));
        }
        changes.title.as_ref()?;
        if titled == Some(Activity::Idle) || (titled.is_none() && was_working) {
            return Some(if was_working {
                Activity::Finished
            } else {
                Activity::Idle
            });
        }
        titled
    }

    /// Sets the foreground agent to `agent`: a different one, or none once the person is back at
    /// their shell. The previous agent's reported state is dropped. An agent that exits while
    /// working with nobody watching (a one-line run) counts as finished; any other exit leaves
    /// nothing to wait for. Returns whether it changed.
    pub fn runs(&mut self, agent: Option<crate::terminal::agent::Agent>, watched: bool) -> bool {
        if agent == self.agent {
            return false;
        }
        // Leaving an agent drops its conversation. One just found keeps what its hook reported
        // first, which can come before the foreground is looked at.
        if self.agent.is_some() {
            self.conversation = None;
            self.conversation_folder = None;
            self.launched = Launched::default();
        }
        self.agent = agent;
        self.asked = None;
        self.said = None;
        self.jobs.clear();
        self.hooked = false;
        self.title_working = false;
        self.ending = false;
        if agent.is_none() && !self.ended {
            self.activity = match self.activity {
                Activity::Working if !watched => Activity::Finished,
                Activity::Working | Activity::NeedsYou => Activity::Idle,
                kept => kept,
            };
        }
        true
    }

    /// Records how the foreground agent was started (`resume_command`).
    pub fn launched(&mut self, launched: Launched) {
        self.launched = launched;
    }

    /// Whether the agent here is run by the app's bridge (ADR-0021), which makes the session
    /// a conversation the app draws.
    pub fn bridged(&self) -> bool {
        !self.ended && crate::terminal::agent::Agent::runs_bridge(&self.launched.arguments)
    }

    /// What the program says it is or does: the title it set, or in a conversation the name the
    /// bridge gives it. On Windows any program in a terminal can set its title, and npm, which
    /// starts most agents, sets it to its own command. Elsewhere only the bridge writes to it, so
    /// the title names a conversation that a bridge from before it said so still runs.
    pub fn called(&self) -> &str {
        if !self.bridged() {
            return &self.title;
        }
        let title = if cfg!(windows) { "" } else { &self.title };
        self.name.as_deref().unwrap_or(title)
    }

    /// The conversation the app's bridge keeps a log of for this session, whether or not
    /// its agent still runs. `None` for a session the bridge does not run.
    pub fn logged(&self) -> Option<&str> {
        let bridged = crate::terminal::agent::Agent::runs_bridge(&self.launched.arguments);
        self.conversation.as_deref().filter(|_| bridged)
    }

    /// The conversation the agent opened since this was last asked, once: the moment to see
    /// whether another session already holds it (`sessions::ffi::merge_reopened`).
    pub fn take_opened(&mut self) -> Option<String> {
        self.opened.take()
    }

    /// Whether the agent running here is in `conversation`. A shell whose agent has gone is in none,
    /// though what the agent reported is heard again when the app returns to it.
    pub fn is_in(&self, conversation: &str) -> bool {
        self.conversation()
            .is_some_and(|(_, open)| open == conversation)
    }

    /// The agent running here and the conversation its hook says it is in, for reading that
    /// conversation's history (`sessions::history`). `None` with no agent in the foreground or
    /// none that reports.
    pub fn conversation(&self) -> Option<(crate::terminal::agent::Agent, &str)> {
        if self.ended {
            return None;
        }
        self.agent.zip(self.conversation.as_deref())
    }

    /// Says which conversation the agent is in before its hook next reports: the one it was
    /// in at the last quit, for a session that ran on while the app was away (ADR-0017).
    pub fn was_in(&mut self, conversation: &str) {
        if self.conversation.is_none() {
            self.conversation = Some(conversation.to_owned());
        }
    }

    /// What opens the agent's conversation again after a relaunch (`resume::command`): the one
    /// its hook reported, else its folder's latest. The folder the hook reported wins over the
    /// one it was started in. `None` with no agent in the foreground.
    pub fn resume_command(&self) -> Option<crate::terminal::resume::Resume> {
        let folder = self
            .conversation_folder
            .as_deref()
            .or(self.launched.folder.as_deref());
        crate::terminal::resume::command(
            self.agent?,
            self.conversation.as_deref(),
            folder,
            &self.launched.arguments,
        )
    }

    /// Records whether something the person started holds the foreground (`busy`). Returns whether
    /// that changed.
    pub fn holds(&mut self, busy: bool) -> bool {
        let changed = busy != self.busy;
        self.busy = busy;
        changed
    }

    /// Records whether the program in the terminal's foreground waits for a password
    /// (`asks`). As it starts to, the session needs the person and says what for; once it has
    /// its line, the session is doing what it did before, unless something it reported since
    /// changed that. Returns whether that changed what the session shows.
    pub fn asks_password(&mut self, asks: bool) -> bool {
        match (asks, self.before_password) {
            (true, None) if !self.ended => {
                self.before_password = Some(self.activity);
                self.activity = Activity::NeedsYou;
                self.asked = Some(Asked::Password);
                true
            }
            (false, Some(before)) => {
                self.before_password = None;
                let still_asking = self.asked == Some(Asked::Password);
                if still_asking {
                    self.activity = before;
                    self.asked = None;
                }
                still_asking
            }
            (true, _) | (false, None) => false,
        }
    }

    /// Takes the keys the person typed into the terminal. Escape or Control-C turns down what
    /// an agent asks, and the agent says nothing of it: no hook runs and its title already
    /// rests. So either one ends the asking, and the agent waits for a prompt. A password is
    /// asked for by the terminal, which says itself when the asking ends. Returns whether that
    /// changed the activity.
    pub fn typed(&mut self, keys: &[u8]) -> bool {
        let turned_down = matches!(keys, [0x1b] | [0x03])
            && self.activity == Activity::NeedsYou
            && self.asked != Some(Asked::Password)
            && self.agent.is_some()
            && !self.ended;
        if turned_down {
            self.activity = Activity::Idle;
            self.asked = None;
        }
        turned_down
    }

    /// Marks the session as seen, as when the terminal is opened or typed into: a finished turn
    /// becomes idle, and a program that ended unseen becomes ended.
    pub fn seen(&mut self) -> bool {
        let waits = matches!(self.activity, Activity::Finished | Activity::NeedsYou);
        if self.ended && waits {
            self.activity = Activity::Ended;
            self.asked = None;
            return true;
        }
        let changed = self.activity == Activity::Finished;
        if changed {
            self.activity = Activity::Idle;
        }
        changed
    }

    /// Records that the program ended with `exit`. With nobody watching, the session waits for the
    /// person to look instead of leaving the list unnoticed: it needs them if the run failed or
    /// was signalled, and is finished if it succeeded.
    pub fn ended(&mut self, exit: crate::terminal::exit::Exit, watched: bool) {
        self.ended = true;
        self.asked = None;
        self.before_password = None;
        self.activity = match (watched, exit.code) {
            (true, _) => Activity::Ended,
            (false, Some(0)) => Activity::Finished,
            (false, Some(_) | None) => Activity::NeedsYou,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_bridge_asks_is_read_each_time_and_never_said_again() {
        let mut signals = Signals::default();
        let two = "\u{1b}]6973;northroom;tool={1}\u{7}\u{1b}]6973;northroom;tool={2}\u{7}";
        let changes = signals.observe(two);
        assert_eq!(changes.tools, ["{1}", "{2}"]);
        assert_eq!(signals.again(), "");
        assert!(changes.but_the_title().is_some());
        // One that was answered is not asked again when all that was said is read once more.
        let asks = |request| format!("\u{1b}]6973;northroom;tool={{\"request\":{request}}}\u{7}");
        let answered = "\u{1b}]6973;northroom;tool-answered=1\u{7}";
        let changes = signals.observe(&format!("{}{answered}{}", asks(1), asks(11)));
        assert_eq!(changes.tools, [r#"{"request":11}"#]);
        assert_eq!(signals.again(), "");
    }

    #[test]
    fn the_last_report_of_each_kind_is_said_again_in_order() {
        let mut signals = Signals::default();
        let osc = |text: &str| format!("\u{1b}]{text}\u{7}");
        let said = [
            "2;first title",
            "6973;northroom;activity=working",
            "6973;northroom;question=Which one?",
            "9;4;1;50",
            "2;second title",
            "6973;northroom;notice=Look here",
            "6973;northroom;activity=needs-you",
            "52;c;copied",
        ];
        for text in said {
            signals.observe(&osc(text));
        }
        // A progress bar and a copy report nothing; each kind keeps only its last.
        let again = signals.again();
        assert_eq!(
            again,
            [
                "2;second title",
                "6973;northroom;notice=Look here",
                "6973;northroom;activity=needs-you",
            ]
            .map(osc)
            .concat()
        );
        // Said again to a fresh reader, they leave it where the first one is.
        let mut fresh = Signals::default();
        let changes = fresh.observe(&again);
        assert_eq!(changes.title.as_deref(), Some("second title"));
        assert_eq!(changes.asked, Some(Asked::Notice("Look here".to_owned())));
        assert_eq!(fresh.again(), again);
    }

    #[test]
    fn a_conversation_just_opened_is_told_once_and_held_until_the_program_ends() {
        let mut signals = Signals::default();
        let runs = || {
            let mut session = Session::default();
            session.runs(Some(crate::terminal::agent::Agent::Claude), true);
            session
        };
        let (mut first, mut second) = (runs(), runs());
        // A turn in a conversation reports it, and opens nothing.
        first.observe(
            &signals.observe("\u{1b}]6973;northroom;session=3f2a\u{7}"),
            true,
        );
        assert_eq!((first.take_opened(), first.is_in("3f2a")), (None, true));
        // Another session's agent resumes it: told once, to show the first in its place.
        let resumed = signals.observe(
            "\u{1b}]6973;northroom;session=3f2a\u{7}\u{1b}]6973;northroom;opened=3f2a\u{7}",
        );
        second.observe(&resumed, true);
        assert_eq!(second.take_opened().as_deref(), Some("3f2a"));
        assert_eq!(second.take_opened(), None);
        // An id that is not one opens nothing.
        let bad = signals.observe("\u{1b}]6973;northroom;opened=a;rm -rf ~\u{7}");
        assert_eq!(bad.opened, None);
        // A session that ran on while the app was away holds what it was in at the quit,
        // until its hook says otherwise.
        let mut kept = runs();
        kept.was_in("77b0");
        assert!(kept.is_in("77b0") && !kept.is_in("3f2a"));
        first.was_in("77b0");
        assert!(first.is_in("3f2a"), "what the hook reported stays");
    }

    #[test]
    fn the_hook_s_conversation_resumes_the_agent_until_it_leaves() {
        use crate::terminal::agent::Agent;
        use crate::terminal::launch::HOST_SHELL;
        let mut signals = Signals::default();
        let mut session = Session::default();
        // An id that is not one, or a folder that is not a path, is left out.
        let bad = signals.observe(
            "\u{1b}]6973;northroom;session=a;rm -rf ~\u{7}\u{1b}]6973;northroom;session-dir=p\u{7}",
        );
        assert_eq!((bad.conversation, bad.conversation_folder), (None, None));
        // The hook can report before the foreground is looked at; the agent keeps it.
        let heard = signals.observe(
            "\u{1b}]6973;northroom;session=3f2a-c91\u{7}\u{1b}]6973;northroom;session-dir=/p/My Work\u{7}",
        );
        session.observe(&heard, true);
        let command = |session: &Session| session.resume_command().map(|resume| resume.command);
        assert_eq!(command(&session), None, "no agent in the foreground yet");
        session.runs(Some(Agent::Claude), true);
        session.launched(Launched {
            arguments: vec![
                "claude".to_owned(),
                "--dangerously-skip-permissions".to_owned(),
            ],
            folder: Some("/p".to_owned()),
        });
        assert_eq!(
            command(&session),
            Some(HOST_SHELL.running_in(
                "/p/My Work",
                "claude --resume 3f2a-c91 --dangerously-skip-permissions"
            ))
        );
        // The agent starting another conversation (/clear) resumes that one.
        session.observe(
            &signals.observe("\u{1b}]6973;northroom;session=77b0\u{7}"),
            true,
        );
        assert_eq!(
            command(&session),
            Some(HOST_SHELL.running_in(
                "/p/My Work",
                "claude --resume 77b0 --dangerously-skip-permissions"
            ))
        );
        // Back at the shell (/exit), there is nothing to resume.
        session.runs(None, true);
        assert_eq!(command(&session), None);
        // An agent without a hook resumes its folder's latest, from the folder it started in.
        session.runs(Some(Agent::Codex), true);
        session.launched(Launched {
            arguments: vec!["codex".to_owned()],
            folder: Some("/p/Codex Work".to_owned()),
        });
        assert_eq!(
            command(&session),
            Some(HOST_SHELL.running_in("/p/Codex Work", "codex resume --last"))
        );
    }

    #[test]
    fn activities_are_numbered_and_running_ones_take_references() {
        for number in 1..=6 {
            assert_eq!(
                Activity::numbered(number).map(Activity::number),
                Some(number)
            );
        }
        assert_eq!(Activity::numbered(0), None);
        let taking: Vec<u32> = (1..=6)
            .filter(|number| Activity::numbered(*number).is_some_and(Activity::takes_references))
            .collect();
        assert_eq!(
            taking,
            [1, 3, 4, 5],
            "idle, working, needs you and finished read what is pasted"
        );
        assert_eq!(label_of(None, "en"), "Not running");
        assert_eq!(label_of(Some(Activity::NeedsYou), "en"), "Needs you");
        assert_eq!(
            [
                Activity::Starting,
                Activity::Working,
                Activity::Finished,
                Activity::Idle,
                Activity::Ended
            ]
            .map(|activity| activity.label("en")),
            ["Starting", "Working", "Finished", "Idle", "Ended"]
        );
        assert_eq!(
            label_of(None, "en"),
            strings::text("en", key::TERMINAL_NOT_RUNNING)
        );
    }

    #[test]
    fn each_state_has_its_own_shape_and_only_what_wants_the_person_moves() {
        assert_eq!(look(Some(Activity::Working)).sign, Sign::Comet);
        assert_eq!(look(Some(Activity::NeedsYou)).sign, Sign::Nudge);
        assert_eq!(look(Some(Activity::Finished)).sign, Sign::Check);
        assert_eq!(look(Some(Activity::Idle)).sign, Sign::Ring);
        assert_eq!(look(Some(Activity::Starting)).sign, Sign::Dot);
        assert_eq!(look(Some(Activity::Ended)).sign, Sign::Dot);
    }

    #[test]
    fn a_status_worth_going_back_to_takes_its_colour() {
        assert_eq!(
            look(Some(Activity::Working)),
            Look {
                dot: Some(Token::StatusInfo),
                dot_fade: 1.0,
                sign: Sign::Comet,
                label: Token::Foreground
            }
        );
        assert_eq!(look(Some(Activity::NeedsYou)).label, Token::StatusWarning);
        assert_eq!(
            look(Some(Activity::Finished)).dot,
            Some(Token::StatusSuccess)
        );
        assert_eq!(look(Some(Activity::Ended)).dot_fade, 0.6);
        assert_eq!(look(None).dot, None, "no session, no dot");
        assert_eq!(look(Some(Activity::Idle)).dot, Some(Token::StatusIdle));
    }

    #[test]
    fn titles_and_notifications_are_read_across_pieces() {
        let mut signals = Signals::default();
        assert_eq!(
            signals.observe("plain \u{7} text"),
            Changes::default(),
            "a bell alone says nothing"
        );
        let first = signals.observe("\u{1b}]0;⠋ Think");
        assert_eq!(first.title, None, "the title is not finished yet");
        assert_eq!(
            signals.observe("ing\u{7}").title.as_deref(),
            Some("⠋ Thinking")
        );
        assert_eq!(
            signals.observe("\u{1b}]2;done\u{1b}\\").title.as_deref(),
            Some("done")
        );
        assert_eq!(
            signals.observe("\u{1b}]9;4;1;50\u{7}").notification,
            None,
            "a progress bar is no notification"
        );
        assert_eq!(
            signals
                .observe("\u{1b}]9;Turn complete\u{7}")
                .notification
                .as_deref(),
            Some("Turn complete")
        );
        assert_eq!(
            signals
                .observe("\u{1b}]777;notify;Codex;Approve?\u{7}")
                .notification
                .as_deref(),
            Some("Codex;Approve?")
        );
        assert_eq!(
            signals
                .observe("\u{1b}]6973;northroom;activity=needs-you\u{7}")
                .activity,
            Some(Activity::NeedsYou)
        );
        assert_eq!(
            signals
                .observe("\u{1b}]6973;northroom;activity=dancing\u{7}")
                .activity,
            None
        );
        // A sequence split across chunks is read once it ends.
        assert_eq!(signals.observe("\u{1b}]6973;north").activity, None);
        assert_eq!(
            signals.observe("room;activity=working\u{7}").activity,
            Some(Activity::Working)
        );
        let long = format!("\u{1b}]0;{}\u{7}", "x".repeat(5000));
        assert_eq!(
            signals.observe(&long).title,
            None,
            "an over-long sequence is skipped"
        );
    }

    fn titled(title: &str) -> Changes {
        Changes {
            title: Some(title.to_owned()),
            ..Changes::default()
        }
    }

    #[test]
    fn a_conversation_is_called_what_its_bridge_says_and_nothing_else_names_it() {
        let mut session = Session::default();
        let mut signals = Signals::default();
        session.observe(&titled("PowerShell"), false);
        assert_eq!(session.called(), "PowerShell");
        session.launched(Launched {
            arguments: vec![northroom_bridge::PROGRAM.to_owned()],
            folder: None,
        });
        // As npm titles the terminal it starts an agent in, which it only can on Windows.
        let npm = titled("npm exec @agentclientprotocol/claude-agent-acp@0.116.0");
        session.observe(&npm, false);
        let unnamed = if cfg!(windows) {
            ""
        } else {
            session.title.as_str()
        };
        assert_eq!(session.called(), unnamed);
        let named = signals.observe("\u{1b}]6973;northroom;name=Plan the week\u{7}");
        assert!(session.observe(&named, false), "its row is called so");
        assert_eq!(session.called(), "Plan the week");
        assert!(!session.observe(&npm, false), "its row stays as it is");
        assert_eq!(session.called(), "Plan the week");
        // It is said again to an app that comes back, and another conversation has its own.
        assert!(signals.again().contains("name=Plan the week"));
        session.observe(
            &signals.observe("\u{1b}]6973;northroom;session=1a2b\u{7}"),
            false,
        );
        assert_eq!(session.called(), "Plan the week");
        session.observe(
            &signals.observe("\u{1b}]6973;northroom;session=3c4d\u{7}"),
            false,
        );
        assert_ne!(session.called(), "Plan the week");
    }

    #[test]
    fn a_new_task_in_the_title_is_a_change_and_a_turning_spinner_is_not() {
        let mut session = Session::default();
        session.observe(&Changes::default(), false);
        session.observe(&titled("Claude Code"), false);
        assert!(
            session.observe(&titled("Trading profit withdrawal"), false),
            "the task the program reports is new words for the row and the tab"
        );
        session.observe(&titled("⠙ Trading profit withdrawal"), false);
        assert!(
            !session.observe(&titled("⠹ Trading profit withdrawal"), false),
            "only the spinner turned"
        );
        assert!(!session.observe(&titled("⠹ Trading profit withdrawal"), false));
    }

    #[test]
    fn a_spinner_title_is_working_and_its_end_is_a_finished_turn() {
        let mut session = Session::default();
        assert!(
            session.observe(&Changes::default(), false),
            "first output: starting becomes idle"
        );
        assert_eq!(session.activity, Activity::Idle);
        assert!(session.observe(&titled("⠙ Editing"), false));
        assert_eq!(session.activity, Activity::Working);
        assert!(session.observe(&titled("codex"), false));
        assert_eq!(session.activity, Activity::Finished);
        assert!(session.seen());
        assert_eq!(session.activity, Activity::Idle);

        // A turn that ends while its terminal is on screen is already seen.
        session.observe(&titled("⠙ Editing"), true);
        session.observe(&titled("codex"), true);
        assert_eq!(session.activity, Activity::Idle);
    }

    #[test]
    fn a_password_asked_for_needs_the_person_until_the_program_has_its_line() {
        let mut session = Session::default();
        session.observe(&Changes::default(), false);
        session.holds(true);
        assert_eq!(session.activity, Activity::Idle);
        assert!(session.asks_password(true));
        assert_eq!(session.activity, Activity::NeedsYou);
        assert_eq!(session.asked(), Some(&Asked::Password));
        assert_eq!(
            session.asked().map(|asked| asked.words("en")).as_deref(),
            Some("Asks for a password")
        );
        // Asked again while it still asks: nothing new.
        assert!(!session.asks_password(true));
        // Once it has its line, the session is doing what it did before.
        assert!(session.asks_password(false));
        assert_eq!(session.activity, Activity::Idle);
        assert_eq!(session.asked(), None);
        assert!(!session.asks_password(false));
        // Under an agent too, Escape is a letter of the password, not a no.
        let mut agent = Session::default();
        agent.runs(Some(crate::terminal::agent::Agent::Claude), false);
        agent.asks_password(true);
        assert!(!agent.typed(&[0x1b]));
        assert_eq!(agent.activity, Activity::NeedsYou);
    }

    #[test]
    fn what_a_program_reports_while_a_password_is_asked_for_stands() {
        let mut session = Session::default();
        session.observe(&titled("⠋ Building"), false);
        assert_eq!(session.activity, Activity::Working);
        session.asks_password(true);
        session.observe(&titled("✳ Built"), false);
        assert_eq!(session.activity, Activity::Finished);
        // The asking ended with what the program said since, which is kept.
        assert!(!session.asks_password(false));
        assert_eq!(session.activity, Activity::Finished);
        // A program that has ended asks for nothing.
        session.ended(crate::terminal::exit::Exit { code: Some(0) }, true);
        assert!(!session.asks_password(true));
        assert_eq!(session.activity, Activity::Ended);
    }

    #[test]
    fn a_notification_asks_or_finishes_and_hooks_are_trusted_over_both() {
        let mut session = Session::default();
        let notified = |text: &str| Changes {
            notification: Some(text.to_owned()),
            ..Changes::default()
        };
        session.observe(
            &notified("Claude needs your permission to run a command"),
            false,
        );
        assert_eq!(session.activity, Activity::NeedsYou);
        session.observe(&notified("Turn complete"), false);
        assert_eq!(session.activity, Activity::Finished);

        let hooked = Changes {
            activity: Some(Activity::Working),
            ..Changes::default()
        };
        session.observe(&hooked, false);
        assert_eq!(session.activity, Activity::Working);
        // Once a program reports through hooks, its title and notifications say nothing of its
        // activity. Its title's words are still what its row and tab show.
        assert!(!session.observe(&notified("Turn complete"), false));
        assert!(session.observe(&titled("◇ ready"), false), "new words");
        assert_eq!(session.activity, Activity::Working);
        session.ended(crate::terminal::exit::Exit { code: Some(0) }, true);
        assert_eq!(session.activity.label("en"), "Ended");
    }

    #[test]
    fn the_hook_s_question_is_read_as_one_bounded_line_of_plain_text() {
        let mut signals = Signals::default();
        let asked = |signals: &mut Signals, said: &str| {
            signals
                .observe(&format!("\u{1b}]6973;northroom;{said}\u{7}"))
                .asked
        };
        let words = |asked: Option<Asked>| asked.map(|asked| asked.words("en"));
        assert_eq!(
            words(asked(&mut signals, "allow=Bash;rm -rf build/")).as_deref(),
            Some("Allow Bash: rm -rf build/?")
        );
        // A tool that names nothing to run or touch.
        assert_eq!(
            words(asked(&mut signals, "allow=ExitPlanMode;")).as_deref(),
            Some("Allow ExitPlanMode?")
        );
        // The JSON's escapes are read, and a line end is a space.
        assert_eq!(
            asked(&mut signals, r#"allow=Bash;echo \"a\\b\"\n  ls \u00e9\"#),
            Some(Asked::Permission {
                tool: "Bash".to_owned(),
                what: r#"echo "a\b" ls é"#.to_owned(),
            })
        );
        assert_eq!(
            asked(&mut signals, "question=Which  one?\u{9}\u{1}This\u{fffd}"),
            Some(Asked::Question("Which one? This".to_owned()))
        );
        assert_eq!(
            asked(&mut signals, "notice=Claude needs your permission"),
            Some(Asked::Notice("Claude needs your permission".to_owned()))
        );
        // Nothing to show is no question.
        assert_eq!(asked(&mut signals, "question= \\n "), None);
        assert_eq!(asked(&mut signals, "allow=;ls"), None);
        // A long one is cut, whole and in each part.
        let long = words(asked(
            &mut signals,
            &format!("allow=Bash;{}", "x".repeat(900)),
        ))
        .expect("a question");
        assert_eq!(long.chars().count(), 160);
        assert!(long.starts_with("Allow Bash: xxx") && long.ends_with('…'));
    }

    #[test]
    fn a_session_keeps_what_it_asks_only_while_it_needs_the_person() {
        use crate::terminal::agent::Agent;
        let said = |activity: Option<Activity>, asked: Option<Asked>| Changes {
            activity,
            asked,
            ..Changes::default()
        };
        let permission = Asked::Permission {
            tool: "Bash".to_owned(),
            what: "ls".to_owned(),
        };
        let mut session = Session::default();
        session.runs(Some(Agent::Claude), false);
        session.observe(&said(Some(Activity::Working), None), false);
        // A question from a session that is not waiting is not kept.
        assert!(!session.observe(&said(None, Some(permission.clone())), false));
        assert_eq!(session.asked(), None);
        // The activity and the question can come in separate pieces of output.
        assert!(session.observe(&said(Some(Activity::NeedsYou), None), false));
        assert!(session.observe(&said(None, Some(permission.clone())), false));
        assert_eq!(session.asked(), Some(&permission));
        // A later notice says less, and does not replace it; a new question does.
        let notice = Asked::Notice("Claude needs your permission".to_owned());
        assert!(!session.observe(&said(Some(Activity::NeedsYou), Some(notice.clone())), false));
        assert_eq!(session.asked(), Some(&permission));
        let question = Asked::Question("Which one?".to_owned());
        assert!(session.observe(&said(None, Some(question.clone())), false));
        assert_eq!(session.asked(), Some(&question));
        // Answered: it works again and asks nothing.
        session.observe(&said(Some(Activity::Working), None), false);
        assert_eq!(session.asked(), None);
        // With nothing else known, the notice is the question.
        session.observe(&said(Some(Activity::NeedsYou), Some(notice.clone())), false);
        assert_eq!(session.asked(), Some(&notice));
        // The agent leaving, or the program ending, takes the question with it.
        session.runs(None, false);
        assert_eq!((session.activity, session.asked()), (Activity::Idle, None));
        session.runs(Some(Agent::Claude), false);
        session.observe(
            &said(Some(Activity::NeedsYou), Some(question.clone())),
            false,
        );
        session.ended(crate::terminal::exit::Exit { code: Some(1) }, false);
        assert_eq!(
            (session.activity, session.asked()),
            (Activity::NeedsYou, None)
        );
    }

    #[test]
    fn what_an_agent_said_is_kept_from_one_turn_s_end_to_the_next() {
        use crate::terminal::agent::Agent;
        let mut signals = Signals::default();
        let mut hear = |session: &mut Session, said: &str| {
            let changes = signals.observe(&format!("\u{1b}]6973;northroom;{said}\u{7}"));
            session.observe(&changes, false);
        };
        let mut session = Session::default();
        session.runs(Some(Agent::Claude), true);
        hear(&mut session, "activity=working");
        assert_eq!(session.said(), None);
        // The JSON's escapes are read; each line is tidied and an empty one is left out.
        hear(&mut session, "activity=finished");
        hear(
            &mut session,
            r#"said=## Done\n\n  The \"login\"\tform   is fixed.\n- 2 tests\u00e9\"#,
        );
        assert_eq!(
            session.said(),
            Some("## Done\nThe \"login\" form is fixed.\n- 2 testsé")
        );
        // Looking at the session keeps it.
        session.seen();
        assert_eq!(
            (session.activity, session.said().is_some()),
            (Activity::Idle, true)
        );
        // Nothing to show changes nothing, and a long one is cut.
        hear(&mut session, r"said= \n ");
        assert!(session
            .said()
            .is_some_and(|said| said.starts_with("## Done")));
        hear(&mut session, &format!("said={}", "x".repeat(2000)));
        assert_eq!(session.said().map(|said| said.chars().count()), Some(1200));
        // While the next turn runs or asks, the terminal shows more than the last one's end.
        hear(&mut session, "activity=working");
        assert_eq!(session.said(), None);
        hear(&mut session, "activity=needs-you");
        assert_eq!(session.said(), None);
        // A turn that ends saying nothing leaves what the one before it said.
        hear(&mut session, "activity=finished");
        assert!(session.said().is_some_and(|said| said.starts_with('x')));
        hear(&mut session, "said=Done");
        assert_eq!(session.said(), Some("Done"));
        // It is kept while the agent stays in its conversation, and left behind in the one it
        // leaves for another (/clear).
        hear(&mut session, "session=3f2a-c91");
        hear(&mut session, "session=3f2a-c91");
        assert_eq!(session.said(), Some("Done"));
        hear(&mut session, "session=77b0");
        assert_eq!(session.said(), None);
        hear(&mut session, "said=Done again");
        // Another agent starts without it.
        session.runs(None, false);
        assert_eq!(session.said(), None);
    }

    #[test]
    fn a_new_conversation_is_a_change_the_session_s_screen_draws_again_for() {
        let mut session = Session::default();
        let opened = |id: &str| Changes {
            conversation: Some(id.to_owned()),
            ..Changes::default()
        };
        assert!(session.observe(&opened("one"), true));
        assert!(!session.observe(&opened("one"), true));
        // `/clear` begins another.
        assert!(session.observe(&opened("two"), true));
    }

    #[test]
    fn every_report_but_a_title_is_heard_by_itself() {
        let question = Asked::Question("Which one?".to_owned());
        let asked = Changes {
            asked: Some(question.clone()),
            ..Changes::default()
        };
        assert_eq!(
            asked.but_the_title().and_then(|kept| kept.asked),
            Some(question)
        );
        let said = Changes {
            said: Some("Done".to_owned()),
            ..Changes::default()
        };
        assert!(said.but_the_title().is_some());
        // A title is the emulator's to supply, so one alone is nothing and one with a report
        // is the report.
        assert_eq!(titled("building").but_the_title(), None);
        let both = Changes {
            activity: Some(Activity::Working),
            ..titled("building")
        };
        assert_eq!(
            both.but_the_title(),
            Some(Changes {
                activity: Some(Activity::Working),
                ..Changes::default()
            })
        );
    }

    #[test]
    fn a_turn_the_person_interrupts_ends_when_the_title_rests() {
        use crate::terminal::agent::Agent;
        let mut signals = Signals::default();
        let mut hear = |session: &mut Session, heard: &str| {
            let changes = signals.observe(&format!("\u{1b}]{heard}\u{7}"));
            session.observe(&changes, true)
        };
        let mut session = Session::default();
        session.runs(Some(Agent::Claude), true);
        // Claude Code's own order, with and without an interruption (2.1.334).
        hear(&mut session, "0;✳ Claude Code");
        hear(&mut session, "6973;northroom;activity=idle");
        hear(&mut session, "0;◐ Claude Code");
        hear(&mut session, "6973;northroom;activity=working");
        hear(&mut session, "0;◑ Essay about rivers");
        hear(&mut session, "6973;northroom;activity=finished");
        hear(&mut session, "6973;northroom;said=Rivers are patient.");
        hear(&mut session, "0;✳ Essay about rivers");
        assert_eq!(session.activity, Activity::Idle);
        // The next turn is interrupted: no hook says it ended, and the title rests.
        hear(&mut session, "0;◐ Essay about rivers");
        hear(&mut session, "6973;northroom;activity=working");
        assert_eq!(
            (session.activity, session.said()),
            (Activity::Working, None)
        );
        assert!(hear(&mut session, "0;✳ Essay about rivers"));
        assert_eq!(
            (session.activity, session.said()),
            (Activity::Idle, Some("Rivers are patient."))
        );
        // A resting title ends nothing else: a session that asks keeps asking, and a program
        // without hooks is read as before.
        hear(&mut session, "6973;northroom;activity=needs-you");
        hear(&mut session, "0;✳ Essay about rivers");
        assert_eq!(session.activity, Activity::NeedsYou);
        let mut unhooked = Session::default();
        unhooked.runs(Some(Agent::Claude), true);
        hear(&mut unhooked, "9;Claude needs your permission");
        hear(&mut unhooked, "0;✳ Claude Code");
        assert_eq!(unhooked.activity, Activity::NeedsYou);
    }

    #[test]
    fn a_session_stops_asking_once_the_person_answers() {
        use crate::terminal::agent::Agent;
        let signals = std::cell::RefCell::new(Signals::default());
        let hear = |session: &mut Session, heard: &str| {
            let changes = signals
                .borrow_mut()
                .observe(&format!("\u{1b}]{heard}\u{7}"));
            session.observe(&changes, false)
        };
        let mut session = Session::default();
        session.runs(Some(Agent::Claude), false);
        // Claude Code's own order around a tool it asks leave for (2.1.337): the title rests
        // as the question shows, and turns again when the person allows the tool. No hook
        // runs until the tool is done, however long it takes.
        let ask = |session: &mut Session| {
            hear(session, "0;◐ Build the app");
            hear(session, "6973;northroom;activity=working");
            hear(session, "0;✳ Build the app");
            hear(session, "6973;northroom;activity=needs-you");
            hear(session, "6973;northroom;allow=Bash;make");
            assert_eq!(session.activity, Activity::NeedsYou);
            assert!(session.asked().is_some());
        };
        ask(&mut session);
        // Typing that answers nothing yet leaves it asking.
        assert!(!session.typed(b"2"));
        assert!(hear(&mut session, "0;◑ Build the app"));
        assert_eq!(
            (session.activity, session.asked()),
            (Activity::Working, None)
        );
        hear(&mut session, "6973;northroom;activity=finished");
        hear(&mut session, "0;✳ Build the app");
        assert_eq!(session.activity, Activity::Finished);
        // Turned down with Escape or Control-C, the agent reports nothing at all.
        for key in [&[0x1b_u8][..], &[0x03][..]] {
            ask(&mut session);
            assert!(session.typed(key));
            assert_eq!((session.activity, session.asked()), (Activity::Idle, None));
            assert!(!session.typed(key), "nothing is asked any more");
        }
        // A title still turning as the question came says nothing new of it.
        hear(&mut session, "0;◐ Build the app");
        hear(&mut session, "6973;northroom;activity=needs-you");
        hear(&mut session, "0;◑ Build the app");
        assert_eq!(session.activity, Activity::NeedsYou);
        // A shell's failed run waits to be seen, which no key turns down.
        let mut shell = Session::default();
        shell.ended(crate::terminal::exit::Exit { code: Some(1) }, false);
        assert!(!shell.typed(&[0x1b]));
        assert_eq!(shell.activity, Activity::NeedsYou);
    }

    #[test]
    fn a_turn_that_ends_with_its_own_agents_still_at_work_is_working_until_the_title_rests() {
        use crate::terminal::agent::Agent;
        let mut signals = Signals::default();
        let mut hear = |session: &mut Session, heard: &str| {
            let changes = signals.observe(&format!("\u{1b}]{heard}\u{7}"));
            session.observe(&changes, false);
            session.activity
        };
        let mut session = Session::default();
        session.runs(Some(Agent::Claude), false);
        // Claude Code's own order with an agent in the background (2.1.337).
        hear(&mut session, "0;◐ Claude Code");
        hear(&mut session, "6973;northroom;activity=working");
        hear(&mut session, "0;◑ Rivers");
        // The turn ends, the title turns on, and the agent's tools report.
        assert_eq!(
            hear(&mut session, "6973;northroom;activity=finished"),
            Activity::Working
        );
        hear(&mut session, "6973;northroom;said=Still running.");
        assert_eq!(
            hear(&mut session, "6973;northroom;activity=working"),
            Activity::Working
        );
        assert_eq!(hear(&mut session, "0;◐ Rivers"), Activity::Working);
        // The agent is done: the turn that follows ends, and the title rests.
        hear(&mut session, "6973;northroom;activity=finished");
        assert_eq!(hear(&mut session, "0;✳ Rivers"), Activity::Finished);
        assert_eq!(session.said(), Some("Still running."));
        // A background command wakes it: the title turns before any hook says so.
        assert_eq!(hear(&mut session, "0;◑ Rivers"), Activity::Working);
        hear(&mut session, "6973;northroom;activity=finished");
        assert_eq!(hear(&mut session, "0;✳ Rivers"), Activity::Finished);
        // A program whose title never turns ends its turn when its hook says so.
        let mut untitled = Session::default();
        untitled.runs(Some(Agent::Claude), false);
        hear(&mut untitled, "6973;northroom;activity=working");
        assert_eq!(
            hear(&mut untitled, "6973;northroom;activity=finished"),
            Activity::Finished
        );
    }

    #[test]
    fn a_program_without_hooks_asks_in_the_notification_that_makes_it_wait() {
        let mut signals = Signals::default();
        let mut session = Session::default();
        let heard = signals.observe("\u{1b}]9;Codex wants to\u{1}run:\n  rm -rf build\u{7}");
        assert!(session.observe(&heard, false));
        assert_eq!(session.activity, Activity::NeedsYou);
        assert_eq!(
            session.asked().map(|asked| asked.words("en")).as_deref(),
            Some("Codex wants to run: rm -rf build")
        );
        // A notification that the turn is done is no question.
        session.observe(
            &signals.observe("\u{1b}]777;notify;Turn complete\u{7}"),
            false,
        );
        assert_eq!(
            (session.activity, session.asked()),
            (Activity::Finished, None)
        );
    }

    #[test]
    fn what_an_agent_left_running_is_known_until_it_works_again_or_leaves() {
        use crate::terminal::agent::Agent;
        let left = r#"6973;northroom;jobs={"type":"shell","description":"Release build"},{"type":"shell","descr"#;
        let hear = |session: &mut Session, osc: &str| {
            let said = Signals::default().observe(&format!("\u{1b}]{osc}\u{7}"));
            session.observe(&said, false);
            session.activity
        };
        let mut session = Session::default();
        session.runs(Some(Agent::Claude), false);
        hear(&mut session, "6973;northroom;activity=working");
        // Said before the turn ends, and a list cut short keeps what is whole.
        hear(&mut session, left);
        assert!(session.jobs().is_empty(), "it is at work");
        assert_eq!(
            hear(&mut session, "6973;northroom;activity=finished"),
            Activity::Finished
        );
        assert_eq!(session.jobs(), ["Release build"]);
        // Said after it ends, as the bridge may: a row has something new to show.
        let mut signals = Signals::default();
        let none = signals.observe("\u{1b}]6973;northroom;jobs=\u{7}");
        assert!(session.observe(&none, false) && session.jobs().is_empty());
        assert!(!session.observe(&none, false));
        let again = signals.observe(&format!("\u{1b}]{left}\u{7}"));
        assert!(session.observe(&again, false));
        // A terminal shown its reports again knows it too.
        assert!(signals.again().contains("Release build"));
        // The job ended, which woke the agent.
        hear(&mut session, "6973;northroom;activity=working");
        assert!(session.jobs().is_empty());
        hear(&mut session, "6973;northroom;activity=finished");
        session.runs(None, false);
        assert!(session.jobs().is_empty(), "the agent left");
    }

    #[test]
    fn an_agent_that_leaves_takes_what_it_said_with_it() {
        use crate::terminal::agent::Agent;
        let reported = |activity| Changes {
            activity: Some(activity),
            ..Changes::default()
        };
        let mut session = Session::default();
        assert!(session.runs(Some(Agent::Claude), true));
        assert!(!session.runs(Some(Agent::Claude), true));
        session.observe(&reported(Activity::Working), true);
        // Back at the shell while someone watches: nothing to wait for.
        assert!(session.runs(None, true));
        assert_eq!((session.agent, session.activity), (None, Activity::Idle));
        // The next program is read by its title again, not bound to the last one's hooks.
        session.observe(
            &Changes {
                title: Some("\u{2819} building".to_owned()),
                ..Changes::default()
            },
            true,
        );
        assert_eq!(session.activity, Activity::Working);

        // A run that ends with nobody watching has finished, until it is looked at.
        let mut unseen = Session::default();
        unseen.runs(Some(Agent::Codex), false);
        unseen.observe(&reported(Activity::Working), false);
        unseen.runs(None, false);
        assert_eq!(unseen.activity, Activity::Finished);
        // An agent that was asking and is gone asks nothing; a finished turn stays finished.
        let mut asking = Session::default();
        asking.runs(Some(Agent::Claude), false);
        asking.observe(&reported(Activity::NeedsYou), false);
        asking.runs(None, false);
        assert_eq!(asking.activity, Activity::Idle);
        let mut done = Session::default();
        done.runs(Some(Agent::Claude), false);
        done.observe(&reported(Activity::Finished), false);
        done.runs(None, false);
        assert_eq!(done.activity, Activity::Finished);
    }

    #[test]
    fn a_program_that_ends_unseen_waits_until_it_is_looked_at() {
        use crate::terminal::exit::Exit;
        // Succeeded with nobody watching: finished until the terminal is looked at.
        let mut session = Session::default();
        session.ended(Exit { code: Some(0) }, false);
        assert_eq!(session.activity, Activity::Finished);
        assert!(session.seen());
        assert_eq!(session.activity, Activity::Ended);
        assert!(!session.seen());
        // Failed, or stopped by a signal: it needs the person, until they look.
        for code in [Some(1), None] {
            let mut session = Session::default();
            session.ended(Exit { code }, false);
            assert_eq!(session.activity, Activity::NeedsYou);
            assert!(session.seen());
            assert_eq!(session.activity, Activity::Ended);
        }
        // A session still running that needs the person is not answered by looking at it.
        let mut asking = Session::default();
        asking.observe(
            &Changes {
                activity: Some(Activity::NeedsYou),
                ..Changes::default()
            },
            false,
        );
        assert!(!asking.seen());
        assert_eq!(asking.activity, Activity::NeedsYou);
    }
}
