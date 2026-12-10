//! The commands of the agent's own that a person calls from a conversation's message box: a
//! word after `/`. While one is typed, those it could be are listed over the box (ADR-0020).
//!
//! The list is the agent's: the skills it lists in its own history (`history::Command`), and
//! before them the commands built into it, which it lists nowhere that can be read, so the
//! few most used are named here (`BUILT_IN`). A command not listed is still said as typed.
//!
//! A built-in command is mostly answered in the agent's terminal, with a list to pick from or
//! a page of its own, and writes nothing to the history; so the session shows its terminal
//! for it (`Answers::Terminal`). A skill is something said to the agent, answered in the
//! conversation.

use crate::board::card::{Font, Ink, Mark};
use crate::board::Frame;
use crate::sessions::history::Command;
use crate::strings::{self, key, Key};
use crate::terminal::agent::Agent;
use crate::theme::Token;

/// What begins a command in what the person types.
pub const BEGINS: char = '/';

/// Where the agent answers a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answers {
    Conversation,
    Terminal,
}

/// A command built into an agent: its name, what says what it is for, where it is answered
/// when it is given nothing, and what it can be given, each with what says what that is. One
/// that can be given something is answered in the conversation when it is: the agent takes
/// what it is given without asking.
struct BuiltIn {
    name: &'static str,
    about: Key,
    answers: Answers,
    given: &'static [(&'static str, Key)],
}

const fn in_terminal(name: &'static str, about: Key) -> BuiltIn {
    BuiltIn {
        name,
        about,
        answers: Answers::Terminal,
        given: &[],
    }
}

const fn in_conversation(name: &'static str, about: Key) -> BuiltIn {
    BuiltIn {
        name,
        about,
        answers: Answers::Conversation,
        given: &[],
    }
}

const fn given(name: &'static str, about: Key, given: &'static [(&'static str, Key)]) -> BuiltIn {
    BuiltIn {
        name,
        about,
        answers: Answers::Terminal,
        given,
    }
}

/// The models Claude Code takes by a short name that stays the same as its models change.
const MODELS: [(&str, Key); 5] = [
    ("default", key::SESSIONS_MODEL_DEFAULT),
    ("fable", key::SESSIONS_MODEL_FABLE),
    ("opus", key::SESSIONS_MODEL_OPUS),
    ("sonnet", key::SESSIONS_MODEL_SONNET),
    ("haiku", key::SESSIONS_MODEL_HAIKU),
];

/// How hard Claude Code's model thinks, from least.
const EFFORTS: [(&str, Key); 5] = [
    ("low", key::SESSIONS_EFFORT_LOW),
    ("medium", key::SESSIONS_EFFORT_MEDIUM),
    ("high", key::SESSIONS_EFFORT_HIGH),
    ("xhigh", key::SESSIONS_EFFORT_XHIGH),
    ("max", key::SESSIONS_EFFORT_MAX),
];

/// The commands built into Claude Code that are listed, most used first.
const BUILT_IN: [BuiltIn; 20] = [
    in_conversation("clear", key::SESSIONS_COMMAND_CLEAR),
    in_terminal("resume", key::SESSIONS_COMMAND_RESUME),
    given("model", key::SESSIONS_COMMAND_MODEL, &MODELS),
    in_conversation("compact", key::SESSIONS_COMMAND_COMPACT),
    in_terminal("mcp", key::SESSIONS_COMMAND_MCP),
    given("effort", key::SESSIONS_COMMAND_EFFORT, &EFFORTS),
    in_terminal("usage", key::SESSIONS_COMMAND_USAGE),
    in_terminal("context", key::SESSIONS_COMMAND_CONTEXT),
    in_terminal("config", key::SESSIONS_COMMAND_CONFIG),
    in_terminal("permissions", key::SESSIONS_COMMAND_PERMISSIONS),
    in_terminal("memory", key::SESSIONS_COMMAND_MEMORY),
    in_terminal("agents", key::SESSIONS_COMMAND_AGENTS),
    in_terminal("plugin", key::SESSIONS_COMMAND_PLUGIN),
    in_terminal("skills", key::SESSIONS_COMMAND_SKILLS),
    in_terminal("rewind", key::SESSIONS_COMMAND_REWIND),
    in_terminal("export", key::SESSIONS_COMMAND_EXPORT),
    in_terminal("status", key::SESSIONS_COMMAND_STATUS),
    in_terminal("doctor", key::SESSIONS_COMMAND_DOCTOR),
    in_terminal("login", key::SESSIONS_COMMAND_LOGIN),
    in_terminal("help", key::SESSIONS_COMMAND_HELP),
];

/// The commands built into `agent` that are listed.
fn built_in(agent: Agent) -> &'static [BuiltIn] {
    match agent {
        Agent::Claude => &BUILT_IN,
        _ => &[],
    }
}

/// A command as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    /// What calls it, after the mark that begins a command: its name, and what it is given
    /// when the list is of that.
    pub name: String,
    pub about: String,
    pub answers: Answers,
    /// It can be given something the app can list, and is given nothing yet: picking it
    /// lists that, where calling it would have the agent ask in its terminal.
    pub asks: bool,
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
    let more = given.unwrap_or(name).contains(char::is_whitespace);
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

/// Every command `agent` takes that is known: those built into it, then those it `listed`
/// that are no built-in command by another description.
fn known(agent: Agent, listed: &[Command], language: &str) -> Vec<Listed> {
    let named = |name: &str| listed.iter().any(|command| command.name == name);
    let built_in = built_in(agent)
        .iter()
        .filter(|command| !named(command.name))
        .map(|command| Listed {
            name: command.name.to_owned(),
            about: strings::text(language, command.about).to_owned(),
            answers: command.answers,
            asks: !command.given.is_empty(),
        });
    let listed = listed.iter().map(|command| Listed {
        name: command.name.clone(),
        about: command.about.clone(),
        answers: Answers::Conversation,
        asks: false,
    });
    built_in.chain(listed).collect()
}

/// What the command `name` built into `agent` can be given, each as the command given it.
/// None when the agent `listed` a command of its own by that name.
fn givable(agent: Agent, listed: &[Command], name: &str, language: &str) -> Vec<Listed> {
    let own = listed.iter().any(|command| command.name == name);
    let built = built_in(agent).iter().find(|command| command.name == name);
    let given = built.filter(|_| !own).map_or(&[][..], |built| built.given);
    given
        .iter()
        .map(|(word, about)| Listed {
            name: format!("{name} {word}"),
            about: strings::text(language, *about).to_owned(),
            answers: Answers::Conversation,
            asks: false,
        })
        .collect()
}

/// The commands `agent` takes that what is being typed in `typed` could be: those whose name
/// has it in it, or once a name is typed whole, what that command can be given. Those that
/// begin as typed come first, each group in the order they are known. None when no command
/// is being typed.
pub fn matching(agent: Agent, listed: &[Command], typed: &str, language: &str) -> Vec<Listed> {
    let Some((name, given)) = being_typed(typed) else {
        return Vec::new();
    };
    // What is given is looked for after the name and the space that every one begins with.
    let (among, typed, after) = match given {
        Some(given) => (
            givable(agent, listed, name, language),
            given,
            name.len() + 1,
        ),
        None => (known(agent, listed, language), name, 0),
    };
    let typed = typed.to_lowercase();
    let (mut begin, mut hold) = (Vec::new(), Vec::new());
    for command in among {
        let lower = command.name[after..].to_lowercase();
        if lower.starts_with(&typed) {
            begin.push(command);
        } else if lower.contains(&typed) {
            hold.push(command);
        }
    }
    begin.append(&mut hold);
    begin
}

/// Where `agent` answers what is `said` to it, when that calls a command. A command that is
/// not known is answered in the terminal, where the agent says what it makes of it; one that
/// is given what it would otherwise ask for is answered in the conversation.
pub fn answers(agent: Agent, listed: &[Command], said: &str) -> Option<Answers> {
    let (name, given) = said_command(said)?;
    let found = known(agent, listed, "en")
        .into_iter()
        .find(|command| command.name == name);
    Some(match found {
        Some(command) if command.asks && !given.is_empty() => Answers::Conversation,
        Some(command) => command.answers,
        None => Answers::Terminal,
    })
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
const NAME_GAP: f64 = 12.0;
const CORNERS: f64 = 10.0;

/// The list of commands as it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Menu {
    /// What it draws, in order, from the column's left edge and the view's top.
    pub marks: Vec<(Mark, Frame)>,
    pub frame: Frame,
    /// The rows in view, from the first of them.
    pub rows: Vec<Frame>,
    /// The first command in view, and the one lit.
    pub first: usize,
    pub lit: usize,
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

/// The list of `found` in a column `across` wide, its bottom edge `over` a message box whose
/// top is at `bottom`: at most `ROWS_MOST` rows, the one `lit` among them (the last when past
/// it), scrolled from `first` only as far as brings it in view. `None` for no commands.
pub fn lay_out(
    found: &[Listed],
    lit: usize,
    first: usize,
    across: f64,
    bottom: f64,
) -> Option<Menu> {
    let lit = lit.min(found.len().checked_sub(1)?);
    let shown = found.len().min(ROWS_MOST);
    let first = first
        .min(lit)
        .max(lit + 1 - shown.min(lit + 1))
        .min(found.len() - shown);
    let height = shown as f64 * ROW + AROUND * 2.0;
    let frame = Frame {
        x: 0.0,
        y: (bottom - UNDER - height).max(0.0),
        width: across,
        height,
    };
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
    let name_wide = (across * NAME_SHARE).min(NAME_MOST);
    let about_x = WORDS_IN + AROUND + name_wide + NAME_GAP;
    let mut rows = Vec::new();
    for (at, command) in found.iter().enumerate().skip(first).take(shown) {
        let row = Frame {
            x: AROUND,
            y: frame.y + AROUND + (at - first) as f64 * ROW,
            width: (across - AROUND * 2.0).max(0.0),
            height: ROW,
        };
        if at == lit {
            marks.push(fill(row, CORNERS - AROUND, Token::Foreground, 0.08));
        }
        let top = row.y + (ROW - TYPE.1) / 2.0;
        let name = format!("{BEGINS}{}", command.name);
        marks.push(line(
            &name,
            Font::MEDIUM,
            Token::Foreground,
            row.x + WORDS_IN,
            top,
            name_wide,
        ));
        let about_wide = (across - about_x - WORDS_IN - AROUND).max(0.0);
        marks.push(line(
            &command.about,
            Font::REGULAR,
            Token::MutedForeground,
            about_x,
            top,
            about_wide,
        ));
        rows.push(row);
    }
    Some(Menu {
        marks,
        frame,
        rows,
        first,
        lit,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listed() -> Vec<Command> {
        ["code-review", "deploy", "model-card"]
            .into_iter()
            .map(|name| Command {
                name: name.to_owned(),
                about: format!("What {name} is for"),
            })
            .collect()
    }

    fn names(found: &[Listed]) -> Vec<&str> {
        found.iter().map(|command| command.name.as_str()).collect()
    }

    #[test]
    fn a_command_is_being_typed_from_its_mark_and_then_the_one_thing_it_is_given() {
        assert_eq!(being_typed("/"), Some(("", None)));
        assert_eq!(being_typed("/mod"), Some(("mod", None)));
        assert_eq!(being_typed("/model "), Some(("model", Some(""))));
        assert_eq!(being_typed("/model son"), Some(("model", Some("son"))));
        assert_eq!(being_typed("/model sonnet "), None);
        assert_eq!(being_typed("/ model"), None);
        assert_eq!(being_typed("see /model"), None);
        assert_eq!(being_typed(""), None);
    }

    #[test]
    fn a_command_that_would_ask_lists_what_it_can_be_given() {
        let listed = listed();
        let found = matching(Agent::Claude, &listed, "/effort ", "en");
        assert_eq!(
            names(&found),
            [
                "effort low",
                "effort medium",
                "effort high",
                "effort xhigh",
                "effort max"
            ]
        );
        assert!(found.iter().all(|given| !given.asks));
        let found = matching(Agent::Claude, &listed, "/effort hi", "en");
        assert_eq!(names(&found), ["effort high", "effort xhigh"]);
        let found = matching(Agent::Claude, &listed, "/model so", "en");
        assert_eq!(names(&found), ["model sonnet"]);
        // The command itself says it would ask, so picking it lists these.
        let effort = matching(Agent::Claude, &listed, "/effort", "en");
        assert!(effort[0].asks);
        // A command that takes nothing the app can list, and a skill, list nothing more.
        assert!(matching(Agent::Claude, &listed, "/resume ", "en").is_empty());
        assert!(matching(Agent::Claude, &listed, "/deploy ", "en").is_empty());
    }

    #[test]
    fn the_commands_listed_are_the_agent_s_own_built_in_first_and_those_that_begin_as_typed() {
        let listed = listed();
        let all = matching(Agent::Claude, &listed, "/", "en");
        assert_eq!(all.len(), BUILT_IN.len() + 3);
        assert_eq!(names(&all)[..3], ["clear", "resume", "model"]);
        assert_eq!(all[0].about, "Start a new conversation");
        // Those that begin with what is typed, then those that hold it.
        let found = matching(Agent::Claude, &listed, "/Mod", "en");
        assert_eq!(names(&found), ["model", "model-card"]);
        let found = matching(Agent::Claude, &listed, "/re", "en");
        assert_eq!(names(&found), ["resume", "rewind", "code-review"]);
        // An agent with no commands known lists what it lists itself.
        let found = matching(Agent::Codex, &listed, "/", "en");
        assert_eq!(names(&found), ["code-review", "deploy", "model-card"]);
        // More than a command and the one thing it is given: no command is being typed.
        assert!(matching(Agent::Claude, &listed, "/model opus now", "en").is_empty());
    }

    #[test]
    fn a_command_the_agent_lists_under_a_built_in_name_is_listed_once_as_the_agent_s() {
        let listed = vec![Command {
            name: "help".to_owned(),
            about: "The agent's own words".to_owned(),
        }];
        let found = matching(Agent::Claude, &listed, "/help", "en");
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].about, "The agent's own words");
    }

    #[test]
    fn a_built_in_command_is_answered_in_the_terminal_and_a_skill_in_the_conversation() {
        let listed = listed();
        let answers = |said: &str| answers(Agent::Claude, &listed, said);
        assert_eq!(answers("/model"), Some(Answers::Terminal));
        // Given what it would ask for, it asks nothing.
        assert_eq!(answers("/model sonnet"), Some(Answers::Conversation));
        assert_eq!(answers("/effort max"), Some(Answers::Conversation));
        assert_eq!(answers("/resume last week"), Some(Answers::Terminal));
        assert_eq!(answers("/clear"), Some(Answers::Conversation));
        assert_eq!(answers("/deploy to staging"), Some(Answers::Conversation));
        // One that is not known shows what the agent makes of it.
        assert_eq!(answers("/nothing-known"), Some(Answers::Terminal));
        assert_eq!(answers("Why /model?"), None);
        // A path to a file is something said.
        assert_eq!(answers("/Users/me/shot.png what is this"), None);
        assert_eq!(answers("/"), None);
    }

    #[test]
    fn the_list_sits_over_the_message_box_and_keeps_the_lit_row_in_view() {
        let found = matching(Agent::Claude, &listed(), "/", "en");
        let menu = lay_out(&found, 0, 0, 600.0, 500.0).expect("a list");
        assert_eq!(menu.rows.len(), ROWS_MOST);
        assert_eq!(menu.frame.y + menu.frame.height, 500.0 - UNDER);
        assert_eq!((menu.first, menu.lit), (0, 0));
        // Down past the last row in view scrolls by one; back up scrolls only at the top.
        let down = lay_out(&found, ROWS_MOST, 0, 600.0, 500.0).expect("a list");
        assert_eq!((down.first, down.lit), (1, ROWS_MOST));
        let up = lay_out(&found, ROWS_MOST - 1, 1, 600.0, 500.0).expect("a list");
        assert_eq!(up.first, 1);
        let top = lay_out(&found, 0, 1, 600.0, 500.0).expect("a list");
        assert_eq!(top.first, 0);
        // Past the end is the last, and a short list is as tall as its rows.
        let last = lay_out(&found, 999, 0, 600.0, 500.0).expect("a list");
        assert_eq!(last.lit, found.len() - 1);
        assert_eq!(last.first, found.len() - ROWS_MOST);
        let two = matching(Agent::Claude, &listed(), "/mod", "en");
        let short = lay_out(&two, 0, 5, 600.0, 500.0).expect("a list");
        assert_eq!((short.rows.len(), short.first), (2, 0));
        assert_eq!(lay_out(&[], 0, 0, 600.0, 500.0), None);
    }
}
