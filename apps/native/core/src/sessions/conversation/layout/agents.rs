//! What the agents an agent starts draw (ADR-0026): where they were started, one line in the
//! conversation that says so, which a press opens to a line each; and while any is at work, the
//! tray over the message box, a row each, which says what each is doing now and how long it has
//! been at it. Nothing of them opens further: what an agent finds is its agent's to say.

use super::{step_line, Laid, STEP, UNDER_STEPS};
use crate::board::card::{plain, Font, Ink, Mark, Measure, Words};
use crate::board::Frame;
use crate::glyph::Glyph;
use crate::sessions::history::{Sub, SubState};
use crate::strings::{self, key};
use crate::theme::Token;

/// A row of the tray, and of the lines an opened line of agents shows: how tall, the room at
/// its left before the sign, and where its words begin.
const ROW: f64 = 24.0;
const IN: f64 = 12.0;
const WORDS_AT: f64 = 32.0;
/// The sign's sides: a glyph's, and a dot's.
const GLYPH: f64 = 13.0;
const DOT: f64 = 8.0;
/// How far in an opened line of agents its lines are.
const LISTED_IN: f64 = 16.0;
/// The tray: the room inside it over its first row and under its last, its corners, and the
/// room at its right for how long an agent has worked, or for the cross that stops it.
const TRAY_IN: f64 = 4.0;
const TRAY_CORNERS: f64 = 10.0;
const CLOCK: f64 = 56.0;
const STOP: f64 = 24.0;
const CROSS: f64 = 12.0;
/// The most of a row the agent's title takes; what it is doing has the rest.
const TITLE_SHARE: f64 = 0.4;
/// How many agents the tray shows a row each before the rest wait behind a line that shows
/// them; with more, one row fewer, to make room for that line.
const TRAY_FEW: usize = 4;
/// How long an agent that ended stays in the tray, in milliseconds: long enough to see it end.
pub const TRAY_LINGERS: u64 = 3_000;

// MARK: Where they were started

/// The agents `agents` started together, `width` wide: one line that says they were started
/// and, once they all ended, how long they took; `listed`, a line each under it, which says how
/// each stands or ended.
pub fn agents(
    agents: &[Sub],
    listed: bool,
    width: f64,
    language: &str,
    measure: &mut Measure,
) -> Laid {
    let mut marks = vec![step_line(summed(agents, language), (0.0, 0.0), width)];
    let mut top = STEP.1;
    if listed {
        let room = (width - LISTED_IN).max(0.0);
        for sub in agents {
            let said = (titled(sub, language), ended(sub, language));
            marks.extend(row(sub.state, said, (LISTED_IN, top), room, measure));
            top += ROW;
        }
    }
    Laid {
        marks,
        links: Vec::new(),
        steps: Vec::new(),
        codes: Vec::new(),
        answer: None,
        files: Vec::new(),
        verdict: None,
        waits: false,
        height: top + UNDER_STEPS,
    }
}

/// The line that stands for `agents`: that they were started, while any of them is at work or
/// waits on the person; once none is, that they ran, and for how long when that is known.
fn summed(agents: &[Sub], language: &str) -> String {
    let count = agents.len().to_string();
    let counted = |one, many| match agents.len() {
        1 => strings::text(language, one).to_owned(),
        _ => strings::format(language, many, &[("count", &count)]),
    };
    if agents.iter().any(|sub| sub.state.busy()) {
        return counted(
            key::SESSIONS_AGENTS_STARTED_ONE,
            key::SESSIONS_AGENTS_STARTED,
        );
    }
    let ran = counted(key::SESSIONS_AGENTS_RAN_ONE, key::SESSIONS_AGENTS_RAN);
    let began = agents.iter().map(|sub| sub.began).min().flatten();
    let ended = agents.iter().map(|sub| sub.ended).min().flatten();
    let last = agents.iter().filter_map(|sub| sub.ended).max();
    match (began, ended, last) {
        (Some(began), Some(_), Some(last)) => {
            // A wall clock set back may say one ended before the first began.
            format!("{ran} · {}", took(last.saturating_sub(began), language))
        }
        _ => ran,
    }
}

/// How an agent stands, or how it ended, in a listed line: what it is doing while at work, and
/// once it ended how many steps it took, how many files they changed and how long it took.
fn ended(sub: &Sub, language: &str) -> Words3 {
    let steps = match sub.steps {
        1 => strings::text(language, key::SESSIONS_AGENT_STEP).to_owned(),
        count => strings::format(
            language,
            key::SESSIONS_AGENT_STEPS,
            &[("count", &count.to_string())],
        ),
    };
    let files = match sub.files {
        0 => None,
        1 => Some(strings::text(language, key::SESSIONS_AGENT_FILE).to_owned()),
        count => Some(strings::format(
            language,
            key::SESSIONS_AGENT_FILES,
            &[("count", &count.to_string())],
        )),
    };
    let time = sub
        .began
        .zip(sub.ended)
        .map(|(began, ended)| took(ended.saturating_sub(began), language));
    let lead = match sub.state {
        SubState::Working | SubState::NeedsYou => return doing(sub, language),
        SubState::Stopped => Some(strings::text(language, key::SESSIONS_AGENT_STOPPED)),
        SubState::Failed => Some(strings::text(language, key::SESSIONS_AGENT_FAILED)),
        SubState::Finished | SubState::Unknown => None,
    };
    let words: Vec<String> = lead
        .map(str::to_owned)
        .into_iter()
        .chain([steps])
        .chain(files)
        .chain(time)
        .collect();
    let colour = match sub.state {
        SubState::Failed => Token::Destructive,
        _ => Token::MutedForeground,
    };
    (words.join(" · "), colour)
}

/// How long `millis` milliseconds are, as the line of agents that ran says: in seconds under a
/// minute, in minutes under an hour, else in hours and minutes.
fn took(millis: u64, language: &str) -> String {
    let seconds = millis / 1000;
    let count = |key, count: u64| strings::format(language, key, &[("count", &count.to_string())]);
    match seconds {
        0..60 => count(key::SESSIONS_TOOK_SECONDS, seconds.max(1)),
        60..3600 => count(key::SESSIONS_TOOK_MINUTES, seconds / 60),
        _ => strings::format(
            language,
            key::SESSIONS_TOOK_HOURS,
            &[
                ("hours", &(seconds / 3600).to_string()),
                ("minutes", &(seconds % 3600 / 60).to_string()),
            ],
        ),
    }
}

// MARK: The tray

/// What a press on the tray is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnTray {
    /// The cross on the row of an agent at work, by its id: a press stops that agent.
    Stop(String),
    /// The line under the rows: a press shows them all, or only the first again.
    More,
}

/// The tray over the message box, as it shows: its marks from its top left corner, where a
/// press acts, and how tall it is.
pub struct Tray {
    pub marks: Vec<(Mark, Frame)>,
    pub presses: Vec<(Frame, OnTray)>,
    pub height: f64,
}

/// Which of the agents in the tray, `agents`, have a row, and how many wait behind the line that
/// shows them: all of them while they are few or `open`; else one fewer than the few, those that
/// wait on the person first, then those at work, each kept in the order they were started.
pub fn tray_rows(agents: &[Sub], open: bool) -> (Vec<&Sub>, usize) {
    if open || agents.len() <= TRAY_FEW {
        return (agents.iter().collect(), 0);
    }
    let room = TRAY_FEW - 1;
    let mut kept: Vec<usize> = (0..agents.len()).collect();
    kept.sort_by_key(|at| match agents[*at].state {
        SubState::NeedsYou => 0,
        SubState::Working => 1,
        _ => 2,
    });
    kept.truncate(room);
    kept.sort_unstable();
    let rows = kept.into_iter().map(|at| &agents[at]).collect();
    (rows, agents.len() - room)
}

/// How many lines the tray takes for `agents`, `open` or not: a row each that shows, and the line
/// under them while any wait behind it or the tray is open with more than a few. None with none.
pub fn tray_lines(agents: &[Sub], open: bool) -> usize {
    let (rows, waiting) = tray_rows(agents, open);
    let more = waiting > 0 || (open && agents.len() > TRAY_FEW);
    rows.len() + usize::from(more)
}

/// How tall a tray of `lines` lines is.
pub fn tray_height(lines: usize) -> f64 {
    match lines {
        0 => 0.0,
        lines => lines as f64 * ROW + TRAY_IN * 2.0,
    }
}

/// The tray of `agents`, its top at `top` and `across` wide, `open` or not, at `now`
/// (milliseconds since 1970), with the pointer on the row of the agent `pointed`, by its id,
/// when it is on one: a row each,
/// which says how the agent stands, what it is doing, and how long it has been at it, where the
/// pointer turns that to a cross that stops the agent while it can be; under them, the line
/// that shows them all, or fewer again.
pub fn tray(
    agents: &[Sub],
    (open, pointed): (bool, Option<&str>),
    (top, across): (f64, f64),
    (now, language): (u64, &str),
    measure: &mut Measure,
) -> Tray {
    let lines = tray_lines(agents, open);
    let height = tray_height(lines);
    let outer = frame(0.0, top, across, height);
    let inner = frame(
        1.0,
        top + 1.0,
        (across - 2.0).max(0.0),
        (height - 2.0).max(0.0),
    );
    let mut marks = vec![
        fill(outer, TRAY_CORNERS, Token::Border),
        fill(inner, TRAY_CORNERS - 1.0, Token::Background),
    ];
    let mut presses = Vec::new();
    let (rows, waiting) = tray_rows(agents, open);
    let room = (across - IN - CLOCK).max(0.0);
    for (at, sub) in rows.iter().enumerate() {
        let top = top + TRAY_IN + at as f64 * ROW;
        let said = (titled(sub, language), doing(sub, language));
        marks.extend(row(sub.state, said, (IN, top), room, measure));
        let right = across - IN;
        let stops = sub.stops && sub.state.busy();
        if pointed == Some(sub.id.as_str()) && stops {
            let square = frame(right - STOP, top, STOP, ROW);
            let cross = centred(square, CROSS);
            let mark = Mark::Glyph {
                frame: cross,
                icon: Glyph::Close,
                color: Token::MutedForeground.into(),
            };
            marks.push((mark, cross));
            presses.push((square, OnTray::Stop(sub.id.clone())));
        } else if let Some(began) = sub.began {
            let time = clock(sub.ended.unwrap_or(now).saturating_sub(began));
            let wide = widest(&time, measure);
            marks.push(line(
                time,
                Token::MutedForeground,
                (right - wide, top + 2.0),
                wide,
            ));
        }
    }
    if lines > rows.len() {
        let top = top + TRAY_IN + rows.len() as f64 * ROW;
        let words = match waiting {
            0 => strings::text(language, key::SESSIONS_AGENT_SHOW_LESS).to_owned(),
            count => strings::format(
                language,
                key::SESSIONS_AGENTS_MORE,
                &[("count", &count.to_string())],
            ),
        };
        let wide = widest(&words, measure);
        // Under the titles.
        marks.push(line(
            words,
            Token::MutedForeground,
            (WORDS_AT, top + 2.0),
            wide,
        ));
        presses.push((frame(0.0, top, across, ROW), OnTray::More));
    }
    Tray {
        marks,
        presses,
        height,
    }
}

/// The id of the agent whose row the point `y` down the tray of `agents`, `open` or not, is on.
/// By id, not by its place among the rows: past a few, which agents have a row changes as they
/// stand, and a cross kept by place would come to stop another under a pointer that did not move.
pub fn tray_agent_at(agents: &[Sub], open: bool, y: f64) -> Option<&str> {
    let (rows, _) = tray_rows(agents, open);
    let at = (y - TRAY_IN) / ROW;
    let row = (at >= 0.0).then_some(at as usize);
    row.and_then(|row| rows.get(row)).map(|sub| sub.id.as_str())
}

/// How long `millis` milliseconds are on a clock: minutes and seconds, with hours before them
/// past an hour.
fn clock(millis: u64) -> String {
    let seconds = millis / 1000;
    let (hours, minutes, seconds) = (seconds / 3600, seconds % 3600 / 60, seconds % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

/// What an agent's row in the tray says it is doing, and in what colour: the last step it
/// took, in its agent's words, while it works; that it needs the person; and once it ended,
/// how.
fn doing(sub: &Sub, language: &str) -> Words3 {
    let said = |key| strings::text(language, key).to_owned();
    match sub.state {
        SubState::Working if sub.last.is_empty() => {
            (said(key::TERMINAL_ACTIVITY_WORKING), Token::MutedForeground)
        }
        SubState::Working => (sub.last.clone(), Token::MutedForeground),
        SubState::NeedsYou => (said(key::TERMINAL_ACTIVITY_NEEDS_YOU), Token::StatusWarning),
        SubState::Finished | SubState::Unknown => (
            said(key::TERMINAL_ACTIVITY_FINISHED),
            Token::MutedForeground,
        ),
        SubState::Stopped => (said(key::SESSIONS_AGENT_STOPPED), Token::MutedForeground),
        SubState::Failed => (said(key::SESSIONS_AGENT_FAILED), Token::Destructive),
    }
}

/// What a line says and its colour.
type Words3 = (String, Token);

// MARK: Drawn

/// The line of an agent that stands as `state`, its corner at (`x`, `top`), `room` wide: its
/// sign, its `title`, and `words` after them in their colour.
fn row(
    state: SubState,
    (title, (words, colour)): (String, Words3),
    (x, top): (f64, f64),
    room: f64,
    measure: &mut Measure,
) -> Vec<(Mark, Frame)> {
    let mut marks = vec![sign(state, (x, top))];
    let at = x + WORDS_AT - IN;
    let room = (room - (at - x)).max(0.0);
    let wide = widest(&title, measure).min(room * TITLE_SHARE);
    marks.push(line(title, Token::Foreground, (at, top + 2.0), wide));
    let after = at + wide + 8.0;
    let rest = (room - wide - 8.0).max(0.0);
    marks.push(line(words, colour, (after, top + 2.0), rest));
    marks
}

/// What an agent is called on its row: its title, else what kind of agent it is, else "Agent".
pub fn titled(sub: &Sub, language: &str) -> String {
    [&sub.title, &sub.about]
        .into_iter()
        .find(|words| !words.is_empty())
        .cloned()
        .unwrap_or_else(|| strings::text(language, key::SESSIONS_AGENT_UNTITLED).to_owned())
}

/// The sign of an agent that stands as `state`, in a row whose corner is at (`x`, `top`), in the
/// colours a session's dot takes for the same: a turning ring at work, a dot that needs the
/// person, a tick once done, a square once stopped, a cross once failed.
fn sign(state: SubState, (x, top): (f64, f64)) -> (Mark, Frame) {
    let middle = (x + GLYPH / 2.0, top + ROW / 2.0);
    let square = |side: f64| frame(middle.0 - side / 2.0, middle.1 - side / 2.0, side, side);
    let glyph = |icon: Glyph, token: Token| {
        let at = square(GLYPH);
        let mark = Mark::Glyph {
            frame: at,
            icon,
            color: token.into(),
        };
        (mark, at)
    };
    match state {
        SubState::Working => glyph(Glyph::CircleNotch, Token::StatusInfo),
        SubState::Finished => glyph(Glyph::Check, Token::StatusSuccess),
        SubState::Failed => glyph(Glyph::Close, Token::Destructive),
        SubState::NeedsYou | SubState::Unknown => {
            let at = square(DOT);
            let token = match state {
                SubState::NeedsYou => Token::StatusWarning,
                _ => Token::MutedForeground,
            };
            let mark = Mark::Oval {
                frame: at,
                ink: Ink::of(token),
            };
            (mark, at)
        }
        SubState::Stopped => fill(square(DOT - 1.0), 1.5, Token::MutedForeground),
    }
}

/// One line of `text` in the step type and `colour`, its corner at (`x`, `top`), cut past `wide`.
fn line(text: String, colour: Token, (x, top): (f64, f64), wide: f64) -> (Mark, Frame) {
    let (size, height) = STEP;
    let mark = Mark::Line {
        text,
        font: Font::sans(size, Font::REGULAR),
        color: colour.into(),
        x,
        top,
        line_height: height,
        max_width: wide.max(0.0),
    };
    (mark, frame(x, top, wide.max(0.0), height))
}

/// A filled rectangle of `token`, its corners rounded by `radius`.
fn fill(within: Frame, radius: f64, token: Token) -> (Mark, Frame) {
    let mark = Mark::Fill {
        frame: within,
        radius,
        ink: Ink::of(token),
    };
    (mark, within)
}

/// How wide `text` is on one line in the step type.
fn widest(text: &str, measure: &mut Measure) -> f64 {
    let (size, height) = STEP;
    let font = Font::sans(size, Font::REGULAR);
    let words = Words {
        x: 0.0,
        top: 0.0,
        width: f64::MAX / 4.0,
        wraps: false,
        line_height: height,
        line_font: font,
        tab_spaces: 0,
        clip: None,
        runs: plain(text, font, Token::Foreground),
    };
    measure(&words).widest.ceil()
}

fn frame(x: f64, y: f64, width: f64, height: f64) -> Frame {
    Frame {
        x,
        y,
        width,
        height,
    }
}

/// A square of `side` in the middle of `square`.
fn centred(square: Frame, side: f64) -> Frame {
    frame(
        square.x + (square.width - side) / 2.0,
        square.y + (square.height - side) / 2.0,
        side,
        side,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::typeset::measure;

    fn sub(id: &str, state: SubState, steps: usize) -> Sub {
        Sub {
            id: id.to_owned(),
            title: format!("Agent {id}"),
            about: "general-purpose".to_owned(),
            state,
            steps,
            last: "Show commands.rs diff".to_owned(),
            files: 0,
            stops: true,
            began: Some(1_000_000),
            ended: (!state.busy()).then_some(1_000_000 + 125_000),
        }
    }

    fn lines(marks: &[(Mark, Frame)]) -> Vec<String> {
        let line = |(mark, _): &(Mark, Frame)| match mark {
            Mark::Line { text, .. } => Some(text.clone()),
            _ => None,
        };
        marks.iter().filter_map(line).collect()
    }

    #[test]
    fn agents_where_they_were_started_are_one_line_that_opens_to_a_line_each() {
        let working = [
            sub("a", SubState::Working, 48),
            sub("b", SubState::Finished, 1),
            sub("c", SubState::NeedsYou, 3),
        ];
        let laid = agents(&working, false, 600.0, "en", &mut measure);
        assert_eq!(lines(&laid.marks), ["Started 3 agents"]);
        assert_eq!(laid.height, STEP.1 + UNDER_STEPS);
        let listed = agents(&working, true, 600.0, "en", &mut measure);
        assert_eq!(
            lines(&listed.marks),
            [
                "Started 3 agents",
                "Agent a",
                "Show commands.rs diff",
                "Agent b",
                "1 step · 2 min",
                "Agent c",
                "Needs you",
            ]
        );
        assert_eq!(listed.height, STEP.1 + ROW * 3.0 + UNDER_STEPS);
        // Once all of them ended, the line says how long they took, from the first beginning to
        // the last end.
        let mut done = [
            sub("a", SubState::Finished, 52),
            sub("b", SubState::Stopped, 12),
            sub("c", SubState::Failed, 3),
        ];
        done[0].ended = Some(1_000_000 + 222_000);
        done[0].files = 2;
        let laid = agents(&done, true, 600.0, "en", &mut measure);
        assert_eq!(
            lines(&laid.marks),
            [
                "Ran 3 agents · 3 min",
                "Agent a",
                "52 steps · 2 files changed · 3 min",
                "Agent b",
                "Stopped · 12 steps · 2 min",
                "Agent c",
                "Failed · 3 steps · 2 min",
            ]
        );
        // One alone, and one whose times a log kept before they were said does not know.
        let mut alone = sub("a", SubState::Finished, 1);
        assert_eq!(
            summed(std::slice::from_ref(&alone), "en"),
            "Ran 1 agent · 2 min"
        );
        (alone.began, alone.ended) = (None, None);
        assert_eq!(summed(std::slice::from_ref(&alone), "en"), "Ran 1 agent");
        alone.state = SubState::Working;
        assert_eq!(
            summed(std::slice::from_ref(&alone), "en"),
            "Started 1 agent"
        );
        // A wall clock set back while it worked says it ended before it began: it took no
        // time, not the most a clock can count.
        (alone.state, alone.began, alone.ended) = (SubState::Finished, Some(9_000), Some(7_000));
        assert_eq!(
            summed(std::slice::from_ref(&alone), "en"),
            "Ran 1 agent · 1 s"
        );
    }

    #[test]
    fn the_tray_says_what_each_agent_does_and_for_how_long_and_the_pointer_stops_one() {
        let now = 1_000_000 + 102_000;
        let agents = [
            sub("a", SubState::Working, 48),
            sub("b", SubState::NeedsYou, 3),
            sub("c", SubState::Finished, 9),
        ];
        let laid = tray(
            &agents,
            (false, None),
            (0.0, 600.0),
            (now, "en"),
            &mut measure,
        );
        assert_eq!(
            lines(&laid.marks),
            [
                "Agent a",
                "Show commands.rs diff",
                "1:42",
                "Agent b",
                "Needs you",
                "1:42",
                "Agent c",
                "Finished",
                "2:05",
            ]
        );
        assert_eq!(laid.height, ROW * 3.0 + TRAY_IN * 2.0);
        assert!(laid.presses.is_empty());
        // The pointer on a row of an agent at work shows the cross that stops it, in place of
        // its clock; on one that ended, its clock still.
        let pointed = tray(
            &agents,
            (false, Some("a")),
            (0.0, 600.0),
            (now, "en"),
            &mut measure,
        );
        let clocks: Vec<String> = lines(&pointed.marks)
            .into_iter()
            .filter(|line| line.contains(':'))
            .collect();
        assert_eq!(clocks, ["1:42", "2:05"]);
        let [(square, OnTray::Stop(id))] = pointed.presses.as_slice() else {
            panic!("one cross: {:?}", pointed.presses);
        };
        assert_eq!(id, "a");
        assert_eq!(square.x + square.width, 600.0 - IN);
        assert_eq!(
            tray_agent_at(&agents, false, TRAY_IN + ROW * 2.5),
            Some("c")
        );
        assert_eq!(tray_agent_at(&agents, false, TRAY_IN + ROW * 3.5), None);
        assert_eq!(tray_agent_at(&agents, false, TRAY_IN - 1.0), None);
        let ended = tray(
            &agents,
            (false, Some("c")),
            (0.0, 600.0),
            (now, "en"),
            &mut measure,
        );
        assert!(ended.presses.is_empty());
        // An hour on, the clock says the hours too.
        assert_eq!(clock(3_725_000), "1:02:05");
    }

    #[test]
    fn past_a_few_the_tray_keeps_those_that_need_the_person_and_a_line_shows_the_rest() {
        let mut agents: Vec<Sub> = (0..7)
            .map(|n| sub(&n.to_string(), SubState::Working, 1))
            .collect();
        agents[5].state = SubState::NeedsYou;
        let (rows, waiting) = tray_rows(&agents, false);
        let ids: Vec<&str> = rows.iter().map(|sub| sub.id.as_str()).collect();
        assert_eq!(ids, ["0", "1", "5"]);
        assert_eq!(waiting, 4);
        assert_eq!(tray_lines(&agents, false), 4);
        let laid = tray(
            &agents,
            (false, None),
            (40.0, 600.0),
            (1_000_000, "en"),
            &mut measure,
        );
        assert_eq!(
            lines(&laid.marks).last().map(String::as_str),
            Some("+4 more")
        );
        let [(more, OnTray::More)] = laid.presses.as_slice() else {
            panic!("the line that shows the rest: {:?}", laid.presses);
        };
        assert_eq!(more.y, 40.0 + TRAY_IN + ROW * 3.0);
        // Open, all of them show, over the line that shows fewer again.
        assert_eq!(tray_lines(&agents, true), 8);
        let open = tray(
            &agents,
            (true, None),
            (0.0, 600.0),
            (1_000_000, "en"),
            &mut measure,
        );
        assert_eq!(
            lines(&open.marks).last().map(String::as_str),
            Some("Show less")
        );
        // A few show alone, with no line under them.
        assert_eq!(tray_lines(&agents[..4], false), 4);
        assert_eq!(tray_lines(&agents[..4], true), 4);
        assert_eq!(tray_lines(&[], false), 0);
        assert_eq!(tray_height(0), 0.0);
    }
}
