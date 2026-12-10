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

/// The commands built into Claude Code that are listed, most used first, each with what says
/// what it is for and where it is answered.
const BUILT_IN: [(&str, Key, Answers); 20] = [
    ("clear", key::SESSIONS_COMMAND_CLEAR, Answers::Conversation),
    ("resume", key::SESSIONS_COMMAND_RESUME, Answers::Terminal),
    ("model", key::SESSIONS_COMMAND_MODEL, Answers::Terminal),
    (
        "compact",
        key::SESSIONS_COMMAND_COMPACT,
        Answers::Conversation,
    ),
    ("mcp", key::SESSIONS_COMMAND_MCP, Answers::Terminal),
    ("effort", key::SESSIONS_COMMAND_EFFORT, Answers::Terminal),
    ("usage", key::SESSIONS_COMMAND_USAGE, Answers::Terminal),
    ("context", key::SESSIONS_COMMAND_CONTEXT, Answers::Terminal),
    ("config", key::SESSIONS_COMMAND_CONFIG, Answers::Terminal),
    (
        "permissions",
        key::SESSIONS_COMMAND_PERMISSIONS,
        Answers::Terminal,
    ),
    ("memory", key::SESSIONS_COMMAND_MEMORY, Answers::Terminal),
    ("agents", key::SESSIONS_COMMAND_AGENTS, Answers::Terminal),
    ("plugin", key::SESSIONS_COMMAND_PLUGIN, Answers::Terminal),
    ("skills", key::SESSIONS_COMMAND_SKILLS, Answers::Terminal),
    ("rewind", key::SESSIONS_COMMAND_REWIND, Answers::Terminal),
    ("export", key::SESSIONS_COMMAND_EXPORT, Answers::Terminal),
    ("status", key::SESSIONS_COMMAND_STATUS, Answers::Terminal),
    ("doctor", key::SESSIONS_COMMAND_DOCTOR, Answers::Terminal),
    ("login", key::SESSIONS_COMMAND_LOGIN, Answers::Terminal),
    ("help", key::SESSIONS_COMMAND_HELP, Answers::Terminal),
];

/// The commands built into `agent` that are listed.
fn built_in(agent: Agent) -> &'static [(&'static str, Key, Answers)] {
    match agent {
        Agent::Claude => &BUILT_IN,
        _ => &[],
    }
}

/// A command as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub about: String,
    pub answers: Answers,
}

/// The name of the command being typed in `typed`: what follows the mark that begins one,
/// while nothing follows the name. `None` when no command is being typed.
pub fn typed_name(typed: &str) -> Option<&str> {
    let name = typed.strip_prefix(BEGINS)?;
    (!name.contains(char::is_whitespace)).then_some(name)
}

/// The name of the command `said` calls, with or without words after it. `None` when what is
/// said is no command: a path to a file begins as one does, and no command has the mark
/// again in its name.
fn said_name(said: &str) -> Option<&str> {
    let name = said.trim_start().strip_prefix(BEGINS)?;
    let name = name.split_whitespace().next()?;
    (!name.contains(BEGINS)).then_some(name)
}

/// Every command `agent` takes that is known: those built into it, then those it `listed`
/// that are no built-in command by another description.
fn known(agent: Agent, listed: &[Command], language: &str) -> Vec<Listed> {
    let built = built_in(agent);
    let named = |name: &str| listed.iter().any(|command| command.name == name);
    let built_in =
        built
            .iter()
            .filter(|(name, _, _)| !named(name))
            .map(|(name, about, answers)| Listed {
                name: (*name).to_owned(),
                about: strings::text(language, *about).to_owned(),
                answers: *answers,
            });
    let listed = listed.iter().map(|command| Listed {
        name: command.name.clone(),
        about: command.about.clone(),
        answers: Answers::Conversation,
    });
    built_in.chain(listed).collect()
}

/// The commands `agent` takes whose name has what is being typed in `typed` in it, those that
/// begin with it first, each group in the order they are known. None when no command is being
/// typed.
pub fn matching(agent: Agent, listed: &[Command], typed: &str, language: &str) -> Vec<Listed> {
    let Some(name) = typed_name(typed) else {
        return Vec::new();
    };
    let name = name.to_lowercase();
    let (mut begin, mut hold) = (Vec::new(), Vec::new());
    for command in known(agent, listed, language) {
        let lower = command.name.to_lowercase();
        if lower.starts_with(&name) {
            begin.push(command);
        } else if lower.contains(&name) {
            hold.push(command);
        }
    }
    begin.append(&mut hold);
    begin
}

/// Where `agent` answers what is `said` to it, when that calls a command. A command that is
/// not known is answered in the terminal, where the agent says what it makes of it.
pub fn answers(agent: Agent, listed: &[Command], said: &str) -> Option<Answers> {
    let name = said_name(said)?;
    let found = known(agent, listed, "en")
        .into_iter()
        .find(|command| command.name == name);
    Some(found.map_or(Answers::Terminal, |command| command.answers))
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
    fn a_command_is_being_typed_from_its_mark_until_a_space() {
        assert_eq!(typed_name("/"), Some(""));
        assert_eq!(typed_name("/mod"), Some("mod"));
        assert_eq!(typed_name("/model "), None);
        assert_eq!(typed_name("see /model"), None);
        assert_eq!(typed_name(""), None);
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
        // Words after the name: no command is being typed any more.
        assert!(matching(Agent::Claude, &listed, "/model opus", "en").is_empty());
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
