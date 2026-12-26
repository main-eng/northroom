//! The list over a conversation's message box (ADR-0021): as the person types the mark that
//! begins a command, the agent's own commands and options to pick from; and while the agent
//! asks leave for something, the choices it gives.
//!
//! The commands are those the agent says it takes, the
//! options (its model, how hard it thinks, its mode) those it says it has with the values
//! each can be set to, and the choices those it gives with its question. A command is said
//! to the agent as it is typed; an option is set through the bridge.
//!
//! One row has a name the app gives it, `resume`, for something the agent offers with no
//! name: its earlier conversations in the same folder. Picking it lists them, the newest
//! first, and picking one has the agent take it up in place of the one open.
//!
//! And one row is the app's when the agent has no command by its name: `clear`, which every
//! agent's own terminal has and none offers here. It has the bridge begin a new conversation
//! of the agent's in place of the one open.
//!
//! And `export`, which saves the conversation as a Markdown file in its session's folder
//! (`export`), which the agent is not told of.
//!
//! The first row is the message box's own, `attach`: it has the app ask which files go with
//! the next thing said. The button at the box's left end lists the same rows, for a person
//! who would rather not type the mark. An agent with a command by that name keeps its own.
//!
//! What an agent names with a mark of its own is not listed here: a skill is called by that
//! mark, wherever it is typed (`skills`).

use super::skills;
use crate::board::card::{plain, Font, Ink, Mark, Measure, Words};
use crate::board::Frame;
use crate::sessions::history::{Account, Choice, Earlier, Live, Role, Setting, Value, Way};
use crate::strings;
use crate::theme::Token;
use std::time::{SystemTime, UNIX_EPOCH};

/// What a command begins with.
pub const BEGINS: char = '/';
/// What has the app ask which files go with the next thing said.
const ATTACH: &str = "attach";
/// What calls the list of the agent's earlier conversations.
const RESUME: &str = "resume";
/// What begins a new conversation in place of the one open.
const CLEAR: &str = "clear";
/// What saves the conversation as a Markdown file, the name Claude Code's own program gives it.
const EXPORT: &str = "export";
/// What tells of the account the person is signed in to the agent with, and what it is given
/// to sign them out of it.
const ACCOUNT: &str = "account";
const SIGN_OUT: &str = "sign-out";

/// What the list over the box offers for what is typed in the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Offers {
    /// What the agent takes by name, or the files, that it could be.
    Listed,
    /// Nothing: Escape put that away until something more is typed. What the agent asks still
    /// shows.
    PutAway,
}

/// One row of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// A command or option: what calls it, after the mark that begins a command, with what
    /// it is given when the list is of that. A choice: its words.
    pub name: String,
    pub about: String,
    /// It is an option, given no value yet: picking it lists its values.
    pub asks: bool,
    /// What picking it says, after the mark that begins a command, when that is not its
    /// name: an earlier conversation is named by its title and called by the agent's id.
    pub calls: Option<String>,
}

/// What is being typed of a command in `typed`: the start of its name after the mark that
/// begins one, or its name whole and the start of the one thing it is given. `None` when no
/// command is being typed, or more follows.
pub fn being_typed(typed: &str) -> Option<(&str, Option<&str>)> {
    let typed = typed.strip_prefix(BEGINS)?;
    let (name, given) = match typed.split_once(' ') {
        Some((name, given)) => (name, Some(given)),
        None => (typed, None),
    };
    // A title, which an earlier conversation is looked for by, has spaces in it.
    let more = given.unwrap_or(name).contains(char::is_whitespace) && name != RESUME;
    let named = given.is_none() || !name.is_empty();
    (named && !more).then_some((name, given))
}

/// The name of the command `said` calls and what it is given. `None` when what is said is no
/// command: a path to a file begins as one does, and no command has the mark again in its
/// name.
fn said_command(said: &str) -> Option<(&str, &str)> {
    let said = said.trim().strip_prefix(BEGINS)?;
    let (name, given) = said.split_once(char::is_whitespace).unwrap_or((said, ""));
    (!name.is_empty() && !name.contains(BEGINS)).then_some((name, given.trim()))
}

/// Everything the agent takes by name after the mark that begins a command: its options, each
/// with the value it has, then its commands, but for one named as an option is and for its
/// skills, which their own mark calls (`skills`).
fn known(live: &Live) -> Vec<Listed> {
    let options = live.settings.iter().map(|setting| {
        let current = setting
            .values
            .iter()
            .find(|value| value.id == setting.current);
        let current = current.map_or(setting.current.as_str(), |value| value.name.as_str());
        let about = match setting.name.as_str() {
            "" => current.to_owned(),
            name => format!("{name}: {current}"),
        };
        Listed {
            name: setting.id.clone(),
            about,
            asks: true,
            calls: None,
        }
    });
    let resume = (!live.earlier.is_empty()).then(|| Listed {
        name: RESUME.to_owned(),
        about: words(strings::key::SESSIONS_AGENT_EARLIER_PICK),
        asks: true,
        calls: None,
    });
    let clear = app_clears(live).then(|| Listed {
        name: CLEAR.to_owned(),
        about: words(strings::key::SESSIONS_AGENT_CLEAR),
        asks: false,
        calls: None,
    });
    let export = app_exports(live).then(|| Listed {
        name: EXPORT.to_owned(),
        about: words(strings::key::SESSIONS_AGENT_EXPORT),
        asks: false,
        calls: None,
    });
    let account = signed_in(live).map(|account| Listed {
        name: ACCOUNT.to_owned(),
        about: whose(account),
        asks: true,
        calls: None,
    });
    let is_option = |name: &str| {
        live.settings.iter().any(|setting| setting.id == name)
            || (name == RESUME && !live.earlier.is_empty())
    };
    let commands = live
        .commands
        .iter()
        .filter(|command| !is_option(&command.name) && !skills::is_one(command));
    let commands = commands.map(|command| Listed {
        name: command.name.clone(),
        about: command.about.clone(),
        asks: false,
        calls: None,
    });
    let own = resume.into_iter().chain(clear).chain(export).chain(account);
    options.chain(own).chain(commands).collect()
}

/// The account the person is signed in to the agent with, when signing out of it is the
/// app's to offer: the agent tells of one, signs the person out when asked, and has no
/// command of its own by the name.
fn signed_in(live: &Live) -> Option<&Account> {
    let own = live.commands.iter().any(|command| command.name == ACCOUNT);
    live.account.as_ref().filter(|_| live.signs_out && !own)
}

/// Whose `account` is, as its row says: what the agent calls it, and whose it is.
fn whose(account: &Account) -> String {
    let said = [account.label.as_str(), account.email.as_str()];
    let said: Vec<&str> = said.into_iter().filter(|said| !said.is_empty()).collect();
    said.join(" · ")
}

/// What the account's name can be given, as rows: the one thing, signing out of it.
fn account_given(live: &Live) -> Vec<Listed> {
    let row = |account: &Account| Listed {
        name: format!("{ACCOUNT} {SIGN_OUT}"),
        about: match whose(account).as_str() {
            "" => words(strings::key::SESSIONS_AGENT_SIGN_OUT),
            whose => strings::format(
                crate::ffi::interface_language(),
                strings::key::SESSIONS_AGENT_SIGN_OUT_OF,
                &[("name", whose)],
            ),
        },
        asks: false,
        calls: None,
    };
    signed_in(live).map(row).into_iter().collect()
}

/// Clearing the conversation is the app's to do: the agent has no command of its own by
/// that name.
fn app_clears(live: &Live) -> bool {
    !live.commands.iter().any(|command| command.name == CLEAR)
}

fn words(key: strings::Key) -> String {
    strings::text(crate::ffi::interface_language(), key).to_owned()
}

/// The agent's earlier conversations as rows, each by its title with how long ago it was
/// last added to. Picking one says the list's name and the agent's id for it.
fn earlier(live: &Live, now: SystemTime) -> Vec<Listed> {
    let row = |earlier: &Earlier| Listed {
        name: match earlier.title.as_str() {
            "" => words(strings::key::SESSIONS_AGENT_EARLIER_UNTITLED),
            title => title.to_owned(),
        },
        about: ago(&earlier.updated, now),
        asks: false,
        calls: Some(format!("{RESUME} {}", earlier.id)),
    };
    live.earlier.iter().map(row).collect()
}

/// How long before `now` the time `written` was (a date and time in universal time, as
/// `2026-12-09T15:00:00Z`), in words. Nothing for a time that can't be read or is to come.
fn ago(written: &str, now: SystemTime) -> String {
    let now = now
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    let Some(minutes) = seconds(written)
        .and_then(|then| now.checked_sub(then))
        .map(|s| s / 60)
    else {
        return String::new();
    };
    minutes_ago(minutes)
}

/// That something was so many `minutes` ago, in words.
pub(crate) fn minutes_ago(minutes: u64) -> String {
    let (key, count) = match minutes {
        0 => return words(strings::key::SESSIONS_AGENT_EARLIER_NOW),
        1..=59 => (strings::key::SESSIONS_AGENT_EARLIER_MINUTES, minutes),
        60..=1439 => (strings::key::SESSIONS_AGENT_EARLIER_HOURS, minutes / 60),
        _ => (strings::key::SESSIONS_AGENT_EARLIER_DAYS, minutes / 1440),
    };
    let language = crate::ffi::interface_language();
    strings::format(language, key, &[("count", &count.to_string())])
}

/// The seconds from the start of 1970 to the time `written`, a date and time in universal
/// time (`2026-12-09T15:00:00Z`, with or without parts of a second). `None` for anything else.
pub(super) fn seconds(written: &str) -> Option<u64> {
    let digits = |range: std::ops::Range<usize>| written.get(range)?.parse::<u64>().ok();
    let marks = written.as_bytes();
    let shaped = marks.get(4) == Some(&b'-')
        && marks.get(7) == Some(&b'-')
        && marks.get(10) == Some(&b'T')
        && written.ends_with('Z');
    if !shaped {
        return None;
    }
    let (year, month, day) = (digits(0..4)?, digits(5..7)?, digits(8..10)?);
    let (hour, minute, second) = (digits(11..13)?, digits(14..16)?, digits(17..19)?);
    let in_range = (1970..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60
        && second < 61;
    in_range.then(|| (days(year, month, day) * 24 + hour) * 3600 + minute * 60 + second)
}

/// The days from the start of 1970 to the day `day` of `month` in `year`.
pub(super) fn days(year: u64, month: u64, day: u64) -> u64 {
    // Counted in years that begin in March, so a leap day is the last of its year.
    let year = if month < 3 { year - 1 } else { year };
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let of_era = (year % 400) * 365 + (year % 400) / 4 - (year % 400) / 100 + of_year;
    (year / 400) * 146_097 + of_era - 719_468
}

/// The values the option `name` can be set to, each as the option given it.
fn givable(live: &Live, name: &str) -> Vec<Listed> {
    let setting = live.settings.iter().find(|setting| setting.id == name);
    let values = setting.map_or(&[][..], |setting| &setting.values);
    let language = crate::ffi::interface_language();
    let this_only = crate::strings::text(language, crate::strings::key::SESSIONS_THIS_ONLY);
    // The one effort that new sessions do not start with once it is picked.
    let ends_with_it = |value: &Value| {
        setting.is_some_and(|setting| setting.role == Role::Effort)
            && value.id == northroom_bridge::next::MOST
    };
    values
        .iter()
        .map(|value| Listed {
            name: format!("{name} {}", value.id),
            about: match (value.about.as_str(), ends_with_it(value)) {
                (_, true) => format!("{} · {this_only}", value.name),
                ("", _) => value.name.clone(),
                (about, _) => format!("{} · {about}", value.name),
            },
            asks: false,
            calls: None,
        })
        .collect()
}

/// What the agent takes by name that what is being typed in `typed` could be: the commands
/// and options whose name has it in it, or once an option's name is typed whole, the values
/// it can be set to. Those that begin as typed come first, each group in the agent's order.
/// None when no command is being typed.
pub fn matching(live: &Live, typed: &str) -> Vec<Listed> {
    let Some((name, given)) = being_typed(typed) else {
        return Vec::new();
    };
    // What is given is looked for after the name and the space that every one begins with;
    // an earlier conversation is looked for by its title.
    let (among, typed, after) = match given {
        Some(given) if name == RESUME && !live.earlier.is_empty() => {
            (earlier(live, SystemTime::now()), given, 0)
        }
        Some(given) if name == ACCOUNT && signed_in(live).is_some() => {
            (account_given(live), given, name.len() + 1)
        }
        Some(given) => (givable(live, name), given, name.len() + 1),
        None => (known(live), name, 0),
    };
    let typed = typed.to_lowercase();
    let (mut exact, mut begin, mut hold) = (Vec::new(), Vec::new(), Vec::new());
    for listed in among {
        let lower = listed.name[after..].to_lowercase();
        if lower == typed {
            exact.push(listed);
        } else if lower.starts_with(&typed) {
            begin.push(listed);
        } else if lower.contains(&typed) {
            hold.push(listed);
        }
    }
    exact.append(&mut begin);
    exact.append(&mut hold);
    exact
}

/// The rows the list shows while a command is being typed in `typed`: the message box's own
/// row for attaching files, while its name could be what is typed, then what the agent takes
/// (`matching`).
pub fn listed(live: &Live, typed: &str) -> Vec<Listed> {
    let attach = match being_typed(typed) {
        Some((name, None)) if app_attaches(live) => {
            ATTACH.starts_with(&name.to_lowercase()).then(|| Listed {
                name: ATTACH.to_owned(),
                about: words(strings::key::SESSIONS_AGENT_ATTACH),
                asks: false,
                calls: None,
            })
        }
        _ => None,
    };
    let mut rows = matching(live, typed);
    if let Some(attach) = attach {
        let exact = rows
            .first()
            .is_some_and(|row| row.name.eq_ignore_ascii_case(&typed[1..]));
        rows.insert(usize::from(exact), attach);
    }
    rows
}

/// The rows the list shows over the box a session begins in (`sessions::begin`) while a command
/// is being typed in `typed`: those of `listed`, but for the app's own that act on a
/// conversation, since there is none yet.
pub fn listed_to_begin(live: &Live, typed: &str) -> Vec<Listed> {
    let mut rows = listed(live, typed);
    rows.retain(|row| match row.name.as_str() {
        CLEAR => !app_clears(live),
        EXPORT => !app_exports(live),
        _ => true,
    });
    rows
}

/// Saving the conversation is the app's to do: the agent has no command of its own by that
/// name.
fn app_exports(live: &Live) -> bool {
    !live.commands.iter().any(|command| command.name == EXPORT)
}

/// Whether saying `said` saves the conversation as a Markdown file: the app's command for that
/// and nothing after it, with an agent that has none of its own, to which it is said otherwise.
pub fn exports(live: &Live, said: &str) -> bool {
    said_command(said) == Some((EXPORT, "")) && app_exports(live)
}

/// Attaching files is the message box's to offer: the agent has no command of its own by
/// that name.
fn app_attaches(live: &Live) -> bool {
    !live.commands.iter().any(|command| command.name == ATTACH)
}

/// Whether saying `said` asks for files to attach: the box's command for that and nothing
/// after it, with an agent that has none of its own, to which it is said otherwise.
pub fn attaches(live: &Live, said: &str) -> bool {
    said_command(said) == Some((ATTACH, "")) && app_attaches(live)
}

/// The option that saying `said` sets, and the value it sets it to: an option's name after
/// the mark that begins a command, then one of its values by what the agent calls it or by
/// its name. `None` when what is said sets nothing, which is then said to the agent.
pub fn sets<'a>(live: &'a Live, said: &str) -> Option<(&'a Setting, &'a str)> {
    let (name, given) = said_command(said)?;
    let setting = live.settings.iter().find(|setting| setting.id == name)?;
    let value = setting.values.iter().find(|value| {
        value.id.eq_ignore_ascii_case(given) || value.name.eq_ignore_ascii_case(given)
    })?;
    Some((setting, &value.id))
}

/// The earlier conversation of the agent's that saying `said` takes up, by the agent's id
/// for it: the list's name after the mark that begins a command, then the id of one listed.
/// `None` when what is said takes none up, which is then said to the agent.
pub fn takes_up<'a>(live: &'a Live, said: &str) -> Option<&'a str> {
    let (name, given) = said_command(said)?;
    let earlier = live.earlier.iter().find(|earlier| earlier.id == given)?;
    (name == RESUME).then_some(earlier.id.as_str())
}

/// Whether saying `said` clears the conversation: the app's command for that and nothing
/// after it, with an agent that has none of its own, to which it is said otherwise.
pub fn clears(live: &Live, said: &str) -> bool {
    said_command(said) == Some((CLEAR, "")) && app_clears(live)
}

/// Whether saying `said` signs the person out of the agent: the account's name after the
/// mark that begins a command, then what signs out, while that is the app's to offer
/// (`signed_in`); said to the agent otherwise.
pub fn signs_out(live: &Live, said: &str) -> bool {
    said_command(said) == Some((ACCOUNT, SIGN_OUT)) && signed_in(live).is_some()
}

/// The `ways` of signing in to the agent, as rows: each by its name, with what the agent
/// says of it.
pub fn ways(ways: &[Way]) -> Vec<Listed> {
    let row = |way: &Way| Listed {
        name: way.name.clone(),
        about: way.about.clone(),
        asks: false,
        calls: None,
    };
    ways.iter().map(row).collect()
}

/// If no one-time grant is offered, Return must not select a permanent grant.
/// The bridge can always cancel a request, even one with no options.
pub fn needs_cancel(choices: &[Choice]) -> bool {
    !choices.first().is_some_and(|choice| choice.allows_once)
}

/// The `choices` the agent gives with what it asks leave for, as rows.
pub fn choices(choices: &[Choice]) -> Vec<Listed> {
    let rows = choices.iter().map(|choice| Listed {
        name: choice.name.clone(),
        about: String::new(),
        asks: false,
        calls: None,
    });
    let cancel = needs_cancel(choices).then(|| Listed {
        name: words(strings::key::ACCOUNT_CANCEL),
        about: String::new(),
        asks: false,
        calls: None,
    });
    cancel.into_iter().chain(rows).collect()
}

// MARK: The list over the message box

/// The most rows in view, a row's height, the room inside the list around its rows and
/// inside a row before its words, and the room between the list and the message box.
const ROWS_MOST: usize = 8;
const ROW: f64 = 30.0;
const AROUND: f64 = 4.0;
const WORDS_IN: f64 = 10.0;
const UNDER: f64 = 6.0;
/// The type of a row, its line, and the most of the list a name takes before what it is for.
const TYPE: (f64, f64) = (13.0, 20.0);
const NAME_SHARE: f64 = 0.4;
const NAME_MOST: f64 = 260.0;
/// The most of the list a title takes: an earlier conversation's row is mostly its title.
const TITLE_SHARE: f64 = 0.72;
const NAME_GAP: f64 = 12.0;
const CORNERS: f64 = 10.0;

/// What the list's rows are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lists<'a> {
    /// What the agent takes by name, each with the mark that begins a command and what it
    /// is for.
    Commands,
    /// The answers to something the agent asks, each in its own words with what it says of
    /// itself, under what is asked when that is said.
    Answers(Option<&'a str>),
}

/// What moved the list last, which decides the row lit and how far its rows are scrolled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lead {
    /// The keys, or what is typed, just now: the row lit is scrolled into view.
    Keys,
    /// The pointer, at (`x`, `y`) from the column's left edge and the view's top: the row under
    /// it, where the rows are scrolled to, is lit, and they stay scrolled as they are. On no
    /// row, the row lit stays lit.
    Pointer { x: f64, y: f64 },
    /// Nothing since: the row lit stays lit, and the rows stay scrolled as they are, though
    /// that leaves it out of view.
    Still,
}

/// How the list stands: the row lit, whether the person went to it themself, how far its rows
/// are scrolled in points, and what moved it last. The shell keeps it and says it again at each
/// draw. No row is lit while Return would pick none, but one the pointer is on: a press picks it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub lit: Option<usize>,
    pub chosen: bool,
    pub scrolled: f64,
    pub lead: Lead,
}

impl Place {
    /// A list from its first row, unscrolled, as it opens.
    pub const TOP: Self = Self {
        lit: Some(0),
        chosen: false,
        scrolled: 0.0,
        lead: Lead::Keys,
    };
}

/// The list of commands as it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    /// Its ground and what is asked over its rows, in order, from the column's left edge and
    /// the view's top.
    pub marks: Vec<(Mark, Frame)>,
    /// What its rows that show draw, the same way, to be cut to `view`.
    pub row_marks: Vec<(Mark, Frame)>,
    pub frame: Frame,
    /// Where the rows show: what they are cut to as they scroll, and what the scrollbar runs
    /// along. It is never taller than all the rows, `length`.
    pub view: Frame,
    pub length: f64,
    /// The rows that show, wholly or in part, from the first of them, each cut to `view`.
    pub rows: Vec<Frame>,
    /// The first row that shows, the one lit, if any, and how far the rows are scrolled.
    pub first: usize,
    pub lit: Option<usize>,
    pub scrolled: f64,
}

fn fill(frame: Frame, radius: f64, token: Token, opacity: f64) -> (Mark, Frame) {
    let ink = Ink {
        opacity,
        ..Ink::of(token)
    };
    (Mark::Fill { frame, radius, ink }, frame)
}

fn line(text: &str, weight: f64, color: Token, x: f64, top: f64, width: f64) -> (Mark, Frame) {
    let (size, line_height) = TYPE;
    let mark = Mark::Line {
        text: text.to_owned(),
        font: Font::sans(size, weight),
        color: color.into(),
        x,
        top,
        line_height,
        max_width: width,
    };
    let frame = Frame {
        x,
        y: top,
        width,
        height: line_height,
    };
    (mark, frame)
}

/// The list of `found` in a column `across` wide, its bottom edge over a message box whose
/// top is at `bottom`: at most `ROWS_MOST` rows tall, the rest scrolled to, and one lit (the
/// last when `place` has one past it), as `place` has them (`scrolled_to`). Its rows are what
/// it `lists`. `None` for nothing to list.
pub fn lay_out(
    found: &[Listed],
    lists: Lists,
    place: Place,
    (across, bottom): (f64, f64),
    measure: &mut Measure,
) -> Option<Menu> {
    let last = found.len().checked_sub(1)?;
    let lit = place.lit.map(|lit| lit.min(last));
    let wide = (across - (AROUND + WORDS_IN) * 2.0).max(0.0);
    let heading = match lists {
        Lists::Commands => None,
        Lists::Answers(asked) => asked.map(|asked| heading(asked, wide, measure)),
    };
    // What is asked has the room a row has around its line.
    let headed = heading
        .as_ref()
        .map_or(0.0, |(_, tall)| tall + ROW - TYPE.1);
    let room = (bottom - UNDER - headed - AROUND * 2.0).max(0.0);
    let fit = (room / ROW) as usize;
    let shown = found.len().min(ROWS_MOST).min(fit.max(1));
    let height = shown as f64 * ROW + headed + AROUND * 2.0;
    let frame = Frame {
        x: 0.0,
        y: (bottom - UNDER - height).max(0.0),
        width: across,
        height,
    };
    let view = Frame {
        x: AROUND,
        y: frame.y + AROUND + headed,
        width: (across - AROUND * 2.0).max(0.0),
        height: shown as f64 * ROW,
    };
    let (lit, scrolled) = scrolled_to(place, lit, found.len(), view);
    let inner = Frame {
        x: frame.x + 1.0,
        y: frame.y + 1.0,
        width: (frame.width - 2.0).max(0.0),
        height: (frame.height - 2.0).max(0.0),
    };
    let mut marks = vec![
        fill(frame, CORNERS, Token::Border, 1.0),
        fill(inner, CORNERS - 1.0, Token::Popover, 1.0),
    ];
    if let Some((mut words, tall)) = heading {
        words.top = frame.y + AROUND + (ROW - TYPE.1) / 2.0;
        let within = Frame {
            x: words.x,
            y: words.top,
            width: wide,
            height: tall,
        };
        marks.push((Mark::PageWords(words), within));
    }
    // The rows from the first that shows, in part or whole, to the last.
    let first = (scrolled / ROW) as usize;
    let mut row_marks = Vec::new();
    let mut rows = Vec::new();
    for (at, listed) in found.iter().enumerate().skip(first) {
        let row = Frame {
            x: view.x,
            y: view.y + at as f64 * ROW - scrolled,
            width: view.width,
            height: ROW,
        };
        if row.y >= view.y + view.height {
            break;
        }
        if lit == Some(at) {
            row_marks.push(fill(row, CORNERS - AROUND, Token::Foreground, 0.08));
        }
        if lists != Lists::Commands {
            row_marks.extend(answer_row(listed, row, wide));
        } else {
            row_marks.extend(command_row(listed, row, across));
        }
        rows.push(cut(row, view));
    }
    Some(Menu {
        marks,
        row_marks,
        frame,
        view,
        length: found.len() as f64 * ROW,
        rows,
        first,
        lit,
        scrolled,
    })
}

/// The row lit and how far the rows are scrolled, of `count` rows in a `view` that shows
/// some, as `place` has them with `lit` lit: never past either end, and as what moved the
/// list last has them (`Lead`). The keys scroll only as far as brings the row lit into view,
/// as a list scrolls to its selection; the pointer lights the row under it.
fn scrolled_to(
    place: Place,
    lit: Option<usize>,
    count: usize,
    view: Frame,
) -> (Option<usize>, f64) {
    let most = (count as f64 * ROW - view.height).max(0.0);
    let scrolled = place.scrolled.clamp(0.0, most);
    match place.lead {
        Lead::Keys => {
            let top = lit.unwrap_or(0) as f64 * ROW;
            (lit, scrolled.min(top).max(top + ROW - view.height))
        }
        Lead::Pointer { x, y } => {
            let across = x >= view.x && x < view.x + view.width;
            let down = y >= view.y && y < view.y + view.height;
            let under = ((y - view.y + scrolled) / ROW) as usize;
            match across && down && under < count {
                true => (Some(under), scrolled),
                false => (lit, scrolled),
            }
        }
        Lead::Still => (lit, scrolled),
    }
}

/// What of `row` shows in `view`: the rows scroll under its top and bottom edges.
fn cut(row: Frame, view: Frame) -> Frame {
    let top = row.y.max(view.y);
    let bottom = (row.y + row.height).min(view.y + view.height);
    Frame {
        y: top,
        height: (bottom - top).max(0.0),
        ..row
    }
}

/// What is `asked`, over the answers: its words set `wide` across in as many lines as they
/// take, their top still to be placed, and how tall they are.
fn heading(asked: &str, wide: f64, measure: &mut Measure) -> (Words, f64) {
    let (size, line_height) = TYPE;
    let font = Font::sans(size, Font::MEDIUM);
    let words = Words {
        x: AROUND + WORDS_IN,
        top: 0.0,
        width: wide,
        wraps: true,
        line_height,
        line_font: font,
        tab_spaces: 0,
        clip: None,
        runs: plain(asked, font, Token::Foreground),
    };
    let lines = measure(&words).lines.max(1);
    (words, lines as f64 * line_height)
}

/// An answer's row: its words, then what it says of itself, in the `wide` room a row has
/// for words.
fn answer_row(answer: &Listed, row: Frame, wide: f64) -> Vec<(Mark, Frame)> {
    let top = row.y + (ROW - TYPE.1) / 2.0;
    let x = row.x + WORDS_IN;
    if answer.about.is_empty() {
        let name = line(&answer.name, Font::REGULAR, Token::Foreground, x, top, wide);
        return vec![name];
    }
    let name_wide = (wide * NAME_SHARE).min(NAME_MOST);
    let about_x = x + name_wide + NAME_GAP;
    let about_wide = (wide - name_wide - NAME_GAP).max(0.0);
    vec![
        line(
            &answer.name,
            Font::REGULAR,
            Token::Foreground,
            x,
            top,
            name_wide,
        ),
        line(
            &answer.about,
            Font::REGULAR,
            Token::MutedForeground,
            about_x,
            top,
            about_wide,
        ),
    ]
}

/// A command's row: its name with the mark that begins one, then what it is for. A row
/// called by something other than its name (an earlier conversation, a file) is its name
/// alone, with more of the row; and one called by its name as it stands (a skill, which has a
/// mark of its own) is that name, in the room a command's has.
fn command_row(command: &Listed, row: Frame, across: f64) -> [(Mark, Frame); 2] {
    let as_command = (across * NAME_SHARE).min(NAME_MOST);
    let (name, name_wide) = match &command.calls {
        Some(calls) if *calls == command.name => (command.name.clone(), as_command),
        Some(_) => (command.name.clone(), across * TITLE_SHARE),
        None => (format!("{BEGINS}{}", command.name), as_command),
    };
    let about_x = WORDS_IN + AROUND + name_wide + NAME_GAP;
    let about_wide = (across - about_x - WORDS_IN - AROUND).max(0.0);
    let top = row.y + (ROW - TYPE.1) / 2.0;
    [
        line(
            &name,
            Font::MEDIUM,
            Token::Foreground,
            row.x + WORDS_IN,
            top,
            name_wide,
        ),
        line(
            &command.about,
            Font::REGULAR,
            Token::MutedForeground,
            about_x,
            top,
            about_wide,
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::history::{Command, Kind};
    use crate::text::typeset::measure;

    #[test]
    fn the_effort_new_sessions_do_not_start_with_says_so() {
        let effort = |role: Role| Live {
            settings: vec![Setting {
                id: "effort".to_owned(),
                name: String::new(),
                current: "high".to_owned(),
                values: vec![value("high", "High", ""), value("max", "Max", "Slowest")],
                kind: Kind::Choice,
                role,
            }],
            ..Live::default()
        };
        let abouts = |live: &Live| -> Vec<String> {
            let listed = matching(live, "/effort ");
            listed.into_iter().map(|one| one.about).collect()
        };
        assert_eq!(
            abouts(&effort(Role::Effort)),
            ["High", "Max · This session only"]
        );
        assert_eq!(abouts(&effort(Role::Other)), ["High", "Max · Slowest"]);
    }

    #[test]
    fn the_box_a_session_begins_in_lists_nothing_that_acts_on_a_conversation() {
        let command = |name: &str| Command {
            name: name.to_owned(),
            input: false,
            about: String::new(),
        };
        let mut live = Live {
            commands: vec![command("review")],
            ..Live::default()
        };
        let names = |live: &Live| -> Vec<String> {
            let rows = listed_to_begin(live, "/");
            rows.into_iter().map(|row| row.name).collect()
        };
        assert_eq!(names(&live), ["attach", "review"]);
        // One the agent has by the name is the agent's.
        live.commands.push(command("clear"));
        assert_eq!(names(&live), ["attach", "review", "clear"]);
    }

    fn value(id: &str, name: &str, about: &str) -> Value {
        Value {
            id: id.to_owned(),
            name: name.to_owned(),
            about: about.to_owned(),
        }
    }

    /// An agent with a model and an effort to set, and three commands, one of them named as
    /// an option is.
    fn live() -> Live {
        let command = |name: &str, about: &str| Command {
            input: false,
            name: name.to_owned(),
            about: about.to_owned(),
        };
        Live {
            commands: vec![
                command("review", "Review the changes"),
                command("model", "Pick a model"),
                command("remodel", "Plan a rebuild"),
            ],
            settings: vec![
                Setting {
                    id: "model".to_owned(),
                    name: "Model".to_owned(),
                    current: "smart".to_owned(),
                    values: vec![
                        value("fast", "Fast", "Quick answers"),
                        value("smart", "Smart", ""),
                    ],
                    kind: Kind::Choice,
                    role: Role::Other,
                },
                Setting {
                    id: "effort".to_owned(),
                    name: String::new(),
                    current: "high".to_owned(),
                    values: vec![value("low", "Low", ""), value("high", "High", "")],
                    kind: Kind::Choice,
                    role: Role::Other,
                },
            ],
            asks: Vec::new(),
            earlier: Vec::new(),
            limits: Vec::new(),
            account: None,
            signs_out: false,
            settles: false,
            revision: 1,
        }
    }

    fn names(found: &[Listed]) -> Vec<&str> {
        found.iter().map(|listed| listed.name.as_str()).collect()
    }

    #[test]
    fn a_command_is_being_typed_from_its_mark_until_more_follows() {
        assert_eq!(being_typed("/"), Some(("", None)));
        assert_eq!(being_typed("/mo"), Some(("mo", None)));
        assert_eq!(being_typed("/model "), Some(("model", Some(""))));
        assert_eq!(being_typed("/model sm"), Some(("model", Some("sm"))));
        for none in ["", "model", " /model", "/model smart now", "/ x"] {
            assert_eq!(being_typed(none), None, "{none}");
        }
    }

    #[test]
    fn the_list_is_the_agent_s_options_then_its_commands() {
        let live = live();
        let all = matching(&live, "/");
        // The command named as an option is listed once, as the option; the app's own rows
        // come between the two.
        assert_eq!(
            names(&all),
            ["model", "effort", "clear", "export", "review", "remodel"]
        );
        assert_eq!(all[0].about, "Model: Smart");
        assert_eq!(all[1].about, "High");
        assert!(all[0].asks && !all[4].asks);
        assert_eq!(all[4].about, "Review the changes");
        // Those that begin as typed come before those that hold it.
        assert_eq!(names(&matching(&live, "/mo")), ["model", "remodel"]);
        assert_eq!(names(&matching(&live, "/RE")), ["review", "remodel"]);
        assert!(matching(&live, "/zzz").is_empty());
        assert!(matching(&live, "review").is_empty());
    }

    #[test]
    fn a_skill_is_not_listed_as_a_command_and_its_row_is_its_name_with_its_own_mark() {
        let mut live = live();
        live.commands.push(Command {
            name: "$tidy-notes".to_owned(),
            about: "Tidy the notes in a folder".to_owned(),
            input: false,
        });
        assert_eq!(
            names(&matching(&live, "/")),
            ["model", "effort", "clear", "export", "review", "remodel"]
        );
        assert!(matching(&live, "/$").is_empty());
        assert!(matching(&live, "/tidy").is_empty());
        // Its row, as `skills` lists it: its name as it stands, in the room a command's has.
        let skill = Listed {
            name: "$tidy-notes".to_owned(),
            about: "Tidy the notes in a folder".to_owned(),
            asks: false,
            calls: Some("$tidy-notes".to_owned()),
        };
        let row = Frame {
            x: AROUND,
            y: 0.0,
            width: 600.0 - AROUND * 2.0,
            height: ROW,
        };
        let [(name, _), (about, _)] = command_row(&skill, row, 600.0);
        let [(command, _), _] = command_row(&matching(&live, "/rev")[0], row, 600.0);
        let (
            Mark::Line {
                text, max_width, ..
            },
            Mark::Line { x, .. },
        ) = (name, about)
        else {
            panic!("a row is two lines");
        };
        let Mark::Line {
            max_width: as_command,
            ..
        } = command
        else {
            panic!("a row is two lines");
        };
        assert_eq!(text, "$tidy-notes");
        assert!((max_width - as_command).abs() < 0.01);
        assert!(x < 600.0 * TITLE_SHARE);
    }

    #[test]
    fn attaching_files_is_the_box_s_own_first_row_unless_the_agent_has_its_own() {
        let live = live();
        let all = listed(&live, "/");
        assert_eq!(all[0].name, "attach");
        assert_eq!(all[0].about, "Attach files…");
        assert!(!all[0].asks);
        assert_eq!(all[1..], matching(&live, "/")[..]);
        // While its name could be what is typed, and not once something is given.
        assert_eq!(names(&listed(&live, "/AT")), ["attach"]);
        assert_eq!(listed(&live, "/mo"), matching(&live, "/mo"));
        assert_eq!(listed(&live, "/model "), matching(&live, "/model "));
        assert!(listed(&live, "attach").is_empty());
        assert!(attaches(&live, "/attach"));
        assert!(attaches(&live, " /attach "));
        assert!(!attaches(&live, "/attach the lamp"));
        assert!(!attaches(&live, "attach"));

        let mut own = live.clone();
        own.commands.push(Command {
            name: "attach".to_owned(),
            about: "Join the call".to_owned(),
            input: false,
        });
        assert_eq!(listed(&own, "/att"), matching(&own, "/att"));
        assert_eq!(listed(&own, "/att")[0].about, "Join the call");
        assert!(!attaches(&own, "/attach"));
    }

    #[test]
    fn a_complete_command_or_value_beats_a_longer_prefix() {
        let mut live = live();
        live.commands.push(Command {
            name: "at".into(),
            about: String::new(),
            input: false,
        });
        live.commands.push(Command {
            name: "re".into(),
            about: String::new(),
            input: false,
        });
        live.settings[0].values.push(value("fa", "Fa", ""));
        assert_eq!(listed(&live, "/at")[0].name, "at");
        assert_eq!(listed(&live, "/re")[0].name, "re");
        assert_eq!(listed(&live, "/model fa")[0].name, "model fa");
    }

    #[test]
    fn an_option_typed_whole_lists_the_values_it_can_be_set_to() {
        let live = live();
        let values = matching(&live, "/model ");
        assert_eq!(names(&values), ["model fast", "model smart"]);
        assert_eq!(values[0].about, "Fast · Quick answers");
        assert_eq!(values[1].about, "Smart");
        assert_eq!(names(&matching(&live, "/model sm")), ["model smart"]);
        // A command is given whatever the person types: nothing is listed for it.
        assert!(matching(&live, "/review ").is_empty());
    }

    #[test]
    fn saying_an_option_and_a_value_sets_it() {
        let live = live();
        let (setting, value) = sets(&live, "/model fast").expect("set");
        assert_eq!((setting.id.as_str(), value), ("model", "fast"));
        // By the value's name, however it is cased.
        assert_eq!(
            sets(&live, " /effort HIGH ").map(|(_, value)| value),
            Some("high")
        );
        // Anything else is said to the agent.
        for said in [
            "/model",
            "/model fastest",
            "/review fast",
            "model fast",
            "/Users/a/model fast",
        ] {
            assert!(sets(&live, said).is_none(), "{said}");
        }
    }

    /// The list's place with row `lit` lit by the keys, scrolled `scrolled` points.
    fn keys(lit: usize, scrolled: f64) -> Place {
        Place {
            lit: Some(lit),
            chosen: true,
            scrolled,
            lead: Lead::Keys,
        }
    }

    /// The words the rows of `menu` that show say, in order.
    fn row_texts(menu: &Menu) -> Vec<&str> {
        menu.row_marks
            .iter()
            .filter_map(|(mark, _)| match mark {
                Mark::Line { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    /// Twelve commands, more than the list shows at once.
    fn many() -> Vec<Listed> {
        (0..12)
            .map(|number| Listed {
                name: format!("c{number}"),
                about: String::new(),
                asks: false,
                calls: None,
            })
            .collect()
    }

    #[test]
    fn the_list_is_over_the_message_box_with_the_lit_row_in_view() {
        let found = matching(&live(), "/");
        let room = (600.0, 500.0);
        let menu =
            lay_out(&found, Lists::Commands, keys(1, 0.0), room, &mut measure).expect("a list");
        assert_eq!(menu.rows.len(), 6);
        assert_eq!((menu.first, menu.lit), (0, Some(1)));
        let bottom = menu.frame.y + menu.frame.height;
        assert!((bottom - (500.0 - UNDER)).abs() < 0.01);
        assert!(menu
            .rows
            .iter()
            .all(|row| row.y >= menu.frame.y && row.y + row.height <= bottom));
        // All of them fit: the view is as tall as they are, and nothing scrolls.
        assert!((menu.view.height - menu.length).abs() < 0.01);
        assert_eq!(menu.scrolled, 0.0);
        assert_eq!(&row_texts(&menu)[..2], ["/model", "Model: Smart"]);
        // Lit past the end is the last; nothing to list is no list.
        let past = lay_out(&found, Lists::Commands, keys(9, 0.0), room, &mut measure);
        assert_eq!(past.expect("a list").lit, Some(5));
        assert_eq!(
            lay_out(&[], Lists::Commands, keys(0, 0.0), room, &mut measure),
            None
        );

        // More than fit: scrolled only as far as brings the lit one in view.
        let many = many();
        let menu = lay_out(&many, Lists::Commands, keys(9, 0.0), room, &mut measure).unwrap();
        assert_eq!(
            (menu.rows.len(), menu.first, menu.lit),
            (ROWS_MOST, 2, Some(9))
        );
        assert!((menu.scrolled - 2.0 * ROW).abs() < 0.01);
        assert!((menu.length - 12.0 * ROW).abs() < 0.01);
        assert!((menu.view.height - ROWS_MOST as f64 * ROW).abs() < 0.01);
        let menu = lay_out(
            &many,
            Lists::Commands,
            keys(3, 2.0 * ROW),
            room,
            &mut measure,
        );
        assert_eq!(menu.expect("a list").first, 2);
        let small = lay_out(
            &many,
            Lists::Commands,
            keys(9, 0.0),
            (320.0, 120.0),
            &mut measure,
        );
        let small = small.expect("a list");
        assert_eq!(small.rows.len(), 3);
        assert_eq!(small.first, 7);
        assert!(small.frame.y + small.frame.height <= 120.0 - UNDER);
    }

    #[test]
    fn the_rows_scroll_by_points_under_the_edges_of_the_list() {
        let many = many();
        let room = (600.0, 500.0);
        // Scrolled part of a row: the first shows in part, cut at the top, and so does the
        // one under the last whole row, cut at the bottom.
        let menu = lay_out(&many, Lists::Commands, keys(3, 45.0), room, &mut measure).unwrap();
        assert_eq!((menu.first, menu.lit), (1, Some(3)));
        assert!((menu.scrolled - 45.0).abs() < 0.01);
        assert_eq!(menu.rows.len(), ROWS_MOST + 1);
        let (top, last) = (menu.rows[0], menu.rows[ROWS_MOST]);
        assert!((top.y - menu.view.y).abs() < 0.01);
        assert!((top.height - (2.0 * ROW - 45.0)).abs() < 0.01);
        let view_bottom = menu.view.y + menu.view.height;
        assert!((last.y + last.height - view_bottom).abs() < 0.01);
        assert!((last.height - (45.0 - ROW)).abs() < 0.01);
        // Row c1's words are drawn where it is, above the view's top, to be cut there.
        let (_, words) = menu.row_marks[1];
        assert!(words.y < menu.view.y);
        assert_eq!(row_texts(&menu)[0], "/c1");
        // The ends hold: no more than the rows that are past the view, and never before
        // the first.
        let end = lay_out(&many, Lists::Commands, keys(11, 1e6), room, &mut measure).unwrap();
        assert!((end.scrolled - 4.0 * ROW).abs() < 0.01);
        assert_eq!(end.rows.len(), ROWS_MOST);
        let start = lay_out(&many, Lists::Commands, keys(0, -50.0), room, &mut measure).unwrap();
        assert_eq!((start.scrolled, start.first), (0.0, 0));
    }

    #[test]
    fn the_pointer_lights_the_row_under_it_and_leaves_the_list_scrolled() {
        let many = many();
        let room = (600.0, 500.0);
        let view = lay_out(&many, Lists::Commands, keys(0, 0.0), room, &mut measure)
            .unwrap()
            .view;
        let pointer = |lit: usize, scrolled: f64, x: f64, y: f64| Place {
            lit: Some(lit),
            chosen: false,
            scrolled,
            lead: Lead::Pointer { x, y },
        };
        // Scrolled 75 points: 10 points down the view is 85 points down the rows, the third.
        let place = pointer(0, 75.0, view.x + 20.0, view.y + 10.0);
        let menu = lay_out(&many, Lists::Commands, place, room, &mut measure).unwrap();
        assert_eq!(menu.lit, Some(2));
        // The lit row was scrolled away, and is not scrolled back.
        assert!((menu.scrolled - 75.0).abs() < 0.01);
        // Nothing leading, the lit row stays lit and out of view.
        let still = Place {
            lit: Some(0),
            chosen: false,
            scrolled: 75.0,
            lead: Lead::Still,
        };
        let menu = lay_out(&many, Lists::Commands, still, room, &mut measure).unwrap();
        assert_eq!((menu.lit, menu.scrolled, menu.first), (Some(0), 75.0, 2));
        // Off the rows, or past the last, the row lit stays lit.
        for (x, y) in [
            (view.x + 20.0, view.y - 2.0),
            (view.x - 1.0, view.y + 10.0),
            (view.x + view.width, view.y + 10.0),
            (view.x + 20.0, view.y + view.height),
        ] {
            let menu = lay_out(
                &many,
                Lists::Commands,
                pointer(4, 75.0, x, y),
                room,
                &mut measure,
            );
            let menu = menu.expect("a list");
            assert_eq!((menu.lit, menu.scrolled), (Some(4), 75.0), "({x}, {y})");
        }
        // A list that is not scrolled lights the row under the pointer as it is drawn.
        let few = &many[..3];
        let view = lay_out(few, Lists::Commands, keys(0, 0.0), room, &mut measure)
            .unwrap()
            .view;
        let place = pointer(0, 0.0, view.x + 20.0, view.y + ROW * 2.5);
        let menu = lay_out(few, Lists::Commands, place, room, &mut measure).unwrap();
        assert_eq!((menu.lit, menu.scrolled), (Some(2), 0.0));
    }

    #[test]
    fn what_the_agent_asks_heads_the_choices_it_gives() {
        let given = [
            Choice {
                id: "allow-once".to_owned(),
                name: "Yes".to_owned(),
                allows_once: true,
            },
            Choice {
                id: "reject".to_owned(),
                name: "No, keep them".to_owned(),
                allows_once: false,
            },
        ];
        let found = choices(&given);
        let asks = Lists::Answers(Some("rm -rf old"));
        let menu = lay_out(&found, asks, Place::TOP, (600.0, 500.0), &mut measure).expect("a list");
        // A row for each choice, under the row that says what is asked.
        assert_eq!(menu.rows.len(), 2);
        assert!((menu.frame.height - (3.0 * ROW + AROUND * 2.0)).abs() < 0.01);
        assert!((menu.rows[0].y - (menu.frame.y + AROUND + ROW)).abs() < 0.01);
        let texts = row_texts(&menu);
        assert_eq!(texts, ["Yes", "No, keep them"]);
        assert_eq!(asked(&menu), ["rm -rf old"]);

        // Something asked at length is set in the lines it takes, and the rows are under
        // them.
        let long = "Which of the two colours would you like on the wall? ".repeat(4);
        let wrapped = lay_out(
            &found,
            Lists::Answers(Some(&long)),
            Place::TOP,
            (600.0, 500.0),
            &mut measure,
        );
        let wrapped = wrapped.expect("a list");
        let lines = ((wrapped.frame.height - menu.frame.height) / TYPE.1).round();
        assert!(lines >= 1.0, "{lines} more lines");
        assert_eq!(asked(&wrapped), [long.as_str()]);
        let (_, heading) = wrapped.marks[2];
        assert!(wrapped.rows[0].y >= heading.y + heading.height);
        assert!(
            (wrapped.frame.y + wrapped.frame.height - (menu.frame.y + menu.frame.height)).abs()
                < 0.01
        );

        // An answer that says something of itself has that beside it; and what is asked
        // may go unsaid, which leaves the rows alone.
        let answers = [Listed {
            name: "Ochre".to_owned(),
            about: "Warm in any light".to_owned(),
            asks: false,
            calls: None,
        }];
        let menu = lay_out(
            &answers,
            Lists::Answers(None),
            Place::TOP,
            (600.0, 500.0),
            &mut measure,
        )
        .expect("a list");
        assert!((menu.frame.height - (ROW + AROUND * 2.0)).abs() < 0.01);
        let texts = row_texts(&menu);
        assert_eq!(texts, ["Ochre", "Warm in any light"]);
    }

    /// What `menu` says is asked, as it is set.
    fn asked(menu: &Menu) -> Vec<&str> {
        use crate::board::card::Run;
        let mut asked = Vec::new();
        for (mark, _) in &menu.marks {
            let Mark::PageWords(words) = mark else {
                continue;
            };
            asked.extend(words.runs.iter().filter_map(|run| match run {
                Run::Words { text, .. } => Some(text.as_str()),
                Run::Space { .. } => None,
            }));
        }
        asked
    }

    /// The agent of `live` with two earlier conversations, the newer first.
    fn with_earlier() -> Live {
        let earlier = |id: &str, title: &str, updated: &str| Earlier {
            id: id.to_owned(),
            title: title.to_owned(),
            updated: updated.to_owned(),
        };
        Live {
            earlier: vec![
                earlier("e-2", "Sorting the receipts", "2026-12-09T15:00:00.000Z"),
                earlier("e-1", "", ""),
            ],
            ..live()
        }
    }

    /// The agent of `live()` with an account it tells of, which it signs the person out of.
    fn signed_in_live() -> Live {
        Live {
            account: Some(Account {
                label: "Claude Max".to_owned(),
                email: "someone@example.com".to_owned(),
            }),
            signs_out: true,
            ..live()
        }
    }

    #[test]
    fn the_account_is_listed_with_what_signs_out_of_it() {
        let live = signed_in_live();
        // Its row says whose it is, and picking it lists the one thing it is given.
        let found = matching(&live, "/acc");
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].asks), ("account", true));
        assert_eq!(found[0].about, "Claude Max · someone@example.com");
        let given = matching(&live, "/account ");
        assert_eq!(given.len(), 1);
        assert_eq!(given[0].name, "account sign-out");
        assert_eq!(
            given[0].about,
            "Sign out of Claude Max · someone@example.com"
        );
        assert_eq!(matching(&live, "/account si").len(), 1);
        assert!(matching(&live, "/account x").is_empty());
        assert!(signs_out(&live, "/account sign-out"));
        // Anything else is something said to the agent.
        assert!(!signs_out(&live, "/account"));
        assert!(!signs_out(&live, "/account sign-out now"));

        // An account the agent calls nothing is still signed out of.
        let mut unnamed = live.clone();
        unnamed.account = Some(Account {
            label: String::new(),
            email: String::new(),
        });
        assert_eq!(matching(&unnamed, "/account ")[0].about, "Sign out");

        // No row while the agent tells of no account, does not sign out, or has a command of
        // its own by the name, which is then what is said.
        let mut none = live.clone();
        none.account = None;
        let mut stays = live.clone();
        stays.signs_out = false;
        for live in [none, stays] {
            assert!(matching(&live, "/acc").is_empty());
            assert!(!signs_out(&live, "/account sign-out"));
        }
        let mut own = live.clone();
        own.commands.push(Command {
            input: false,
            name: "account".to_owned(),
            about: "Your account".to_owned(),
        });
        let found = matching(&own, "/acc");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].about, "Your account");
        assert!(!signs_out(&own, "/account sign-out"));
    }

    #[test]
    fn clearing_is_the_app_s_to_offer_unless_the_agent_has_its_own() {
        let live = live();
        let found = matching(&live, "/cle");
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].asks), ("clear", false));
        assert_eq!(found[0].about, "Start a new conversation");
        assert!(clears(&live, "/clear"));
        assert!(clears(&live, " /clear "));
        // Anything after it is something said to the agent.
        assert!(!clears(&live, "/clear the table"));
        assert!(!clears(&live, "clear"));

        let mut own = live.clone();
        own.commands.push(Command {
            name: "clear".to_owned(),
            about: "Forget it all".to_owned(),
            input: false,
        });
        let found = matching(&own, "/cle");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].about, "Forget it all");
        assert!(!clears(&own, "/clear"));
    }

    #[test]
    fn saving_the_conversation_is_the_app_s_to_offer_unless_the_agent_has_its_own() {
        let live = live();
        let found = matching(&live, "/exp");
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].asks), ("export", false));
        assert_eq!(found[0].about, "Save the conversation as Markdown");
        assert!(exports(&live, "/export"));
        assert!(!exports(&live, "/export notes.md"));
        let mut own = live.clone();
        own.commands.push(Command {
            name: "export".to_owned(),
            about: "Its own".to_owned(),
            input: false,
        });
        assert!(!exports(&own, "/export"));
        assert_eq!(matching(&own, "/exp")[0].about, "Its own");
    }

    #[test]
    fn earlier_conversations_are_listed_by_title_and_taken_up_by_id() {
        // An agent that lists none has no such row.
        assert!(matching(&live(), "/res").is_empty());
        let live = with_earlier();
        let found = matching(&live, "/res");
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].asks), ("resume", true));

        let rows = matching(&live, "/resume ");
        let names: Vec<&str> = rows.iter().map(|row| row.name.as_str()).collect();
        assert_eq!(names, ["Sorting the receipts", "Untitled"]);
        assert_eq!(rows[0].calls.as_deref(), Some("resume e-2"));
        // Looked for by title, spaces and all.
        let rows = matching(&live, "/resume the rec");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].calls.as_deref(), Some("resume e-2"));

        assert_eq!(takes_up(&live, "/resume e-2"), Some("e-2"));
        assert_eq!(takes_up(&live, "/resume nothing"), None);
        assert_eq!(takes_up(&live, "/model e-2"), None);
        assert_eq!(takes_up(&Live::default(), "/resume e-2"), None);
        // Its row is its title alone, not a command's name.
        let menu = lay_out(
            &rows,
            Lists::Commands,
            Place::TOP,
            (600.0, 500.0),
            &mut measure,
        )
        .expect("a list");
        let texts = row_texts(&menu);
        assert!(texts.contains(&"Sorting the receipts"), "{texts:?}");
    }

    #[test]
    fn how_long_ago_is_counted_from_a_time_as_agents_write_it() {
        assert_eq!(seconds("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(seconds("2026-12-09T15:00:00.000Z"), Some(1_796_828_400));
        assert_eq!(seconds("2024-02-29T12:30:15Z"), Some(1_709_209_815));
        for unread in ["", "yesterday", "2026-12-09", "2026-12-09T15:00:00+01:00"] {
            assert_eq!(seconds(unread), None, "{unread}");
        }
        let at = |after: u64| UNIX_EPOCH + std::time::Duration::from_secs(1_796_828_400 + after);
        let written = "2026-12-09T15:00:00.000Z";
        assert_eq!(ago(written, at(20)), "Just now");
        assert_eq!(ago(written, at(5 * 60)), "5 min ago");
        assert_eq!(ago(written, at(3 * 3600 + 59)), "3 h ago");
        assert_eq!(ago(written, at(2 * 86_400)), "2 d ago");
        // A time to come, or none, says nothing.
        assert_eq!(ago(written, UNIX_EPOCH), "");
        assert_eq!(ago("", at(0)), "");
    }
}
