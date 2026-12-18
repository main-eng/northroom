//! What the agents an agent starts draw: the part that lists them, a row each, where they were
//! started; in an agent's own log, what it was told and what it sent back; over that log, the
//! bar that names it, goes back and stops it; and the line over the message box that names
//! those still at work.

use super::{asked, frame, markdown, Laid, STEP, UNDER, UNDER_STEPS};
use crate::board::card::{plain, Font, Ink, Mark, Measure, Words};
use crate::board::Frame;
use crate::glyph::Glyph;
use crate::sessions::history::{Started, Sub, SubState};
use crate::strings::{self, key};
use crate::theme::Token;

/// A row of the part that lists agents, and its top line, which counts them: how tall, the
/// room at its left before the words, the sign's side, and the part's corners.
const ROW: f64 = 26.0;
const IN: f64 = 10.0;
const SIGN: f64 = 8.0;
const GLYPH: f64 = 13.0;
const WORDS_AT: f64 = 28.0;
const CORNERS: f64 = 10.0;
/// The most of a row the agent's title takes; what it is doing has the rest.
const TITLE_SHARE: f64 = 0.6;
/// The room for "Stop all" at the right of the top line.
const STOPS: f64 = 72.0;
/// How many agents started together have their rows show before the rest wait behind a line
/// that shows them all.
const SHOWN: usize = 8;
/// What an agent another sent back is set off by: a rule at its left this wide, and the room
/// between the rule and its words.
const RULE: f64 = 2.0;
const RULE_IN: f64 = 12.0;
/// The bar over an agent's log: its two lines, the room above and under them, and the stop
/// button's room around its word.
const BAR_LINE: f64 = 24.0;
const BAR_IN: f64 = 8.0;
/// How tall the bar is.
pub const BAR: f64 = BAR_IN + BAR_LINE * 2.0 + BAR_IN;
const BUTTON_IN: f64 = 10.0;
/// The room the bar gives each arrow that goes to another agent started with it.
const ARROW: f64 = 22.0;

/// What a press on the part that lists agents is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OnAgents {
    /// "Stop all" on the top line.
    StopAll,
    /// The line under the rows: a press shows them all, or only the first again.
    More,
    /// An agent's row, by its place.
    Row(usize),
}

/// How the part that lists agents stands.
struct Rows {
    /// It has the top line that counts them: there is more than one.
    topped: bool,
    /// How many rows show under it.
    rows: usize,
    /// The line that shows them all, or only the first again, is under the rows: there are
    /// more than `SHOWN`.
    more: bool,
    height: f64,
}

/// How the part that lists `agents` stands, `all` of them showing or only the first.
fn rows_of(agents: &[Sub], all: bool) -> Rows {
    let topped = agents.len() > 1;
    let more = agents.len() > SHOWN;
    let rows = if more && !all { SHOWN } else { agents.len() };
    let lines = usize::from(topped) + rows + usize::from(more);
    Rows {
        topped,
        rows,
        more,
        height: lines as f64 * ROW,
    }
}

/// Whether "Stop all" shows over `agents`: one of them is at work and can be stopped.
fn stoppable(agents: &[Sub]) -> bool {
    agents.iter().any(|sub| sub.state.busy() && sub.stops)
}

/// The agents `agents` started together, `width` wide: a top line that counts them, when there
/// is more than one, over a row each. Past `SHOWN`, the first have rows unless `all` show, over
/// a line that shows them all or only the first again.
pub fn agents(
    agents: &[Sub],
    all: bool,
    width: f64,
    language: &str,
    measure: &mut Measure,
) -> Laid {
    let Rows {
        topped,
        rows,
        more,
        height,
    } = rows_of(agents, all);
    let outer = frame(0.0, 0.0, width, height);
    let inner = frame(1.0, 1.0, (width - 2.0).max(0.0), (height - 2.0).max(0.0));
    let mut marks = vec![
        fill(outer, CORNERS, Token::Border),
        fill(inner, CORNERS - 1.0, Token::Background),
    ];
    if topped {
        marks.extend(top_line(agents, width, language));
    }
    let first = if topped { ROW } else { 0.0 };
    for (at, sub) in agents.iter().take(rows).enumerate() {
        let top = first + at as f64 * ROW;
        marks.extend(row(sub, (top, width), language, measure));
    }
    if more {
        let top = first + rows as f64 * ROW;
        marks.extend(more_line(agents.len(), all, (top, width), language));
    }
    Laid {
        marks,
        links: Vec::new(),
        steps: Vec::new(),
        codes: Vec::new(),
        answer: None,
        height: height + UNDER_STEPS + 4.0,
    }
}

/// The line over agents started together, `width` wide: how many and how they stand, and
/// "Stop all" at its right while one can be.
fn top_line(agents: &[Sub], width: f64, language: &str) -> Vec<(Mark, Frame)> {
    let stops = stoppable(agents);
    let room = width - IN * 2.0 - if stops { STOPS } else { 0.0 };
    let mut marks = vec![line(
        counted(agents, language),
        Token::MutedForeground,
        (IN, 3.0),
        room,
    )];
    if stops {
        let words = strings::text(language, key::SESSIONS_AGENTS_STOP).to_owned();
        marks.push(line(
            words,
            Token::MutedForeground,
            (width - STOPS, 3.0),
            STOPS - IN,
        ));
    }
    marks
}

/// The row of agent `sub`, its top at `top` in a part `width` wide: a rule over it, its sign,
/// its title, and what it is doing or did.
fn row(
    sub: &Sub,
    (top, width): (f64, f64),
    language: &str,
    measure: &mut Measure,
) -> Vec<(Mark, Frame)> {
    let mut marks = Vec::new();
    if top > 0.0 {
        marks.push(fill(
            frame(1.0, top, (width - 2.0).max(0.0), 1.0),
            0.0,
            Token::Border,
        ));
    }
    marks.push(sign(sub.state, (IN, top)));
    let room = (width - WORDS_AT - IN).max(0.0);
    let title = titled(sub, language);
    let wide = widest(&title, measure).min(room * TITLE_SHARE);
    marks.push(line(title, Token::Foreground, (WORDS_AT, top + 3.0), wide));
    let (doing, colour) = doing(sub, language);
    let after = WORDS_AT + wide + 6.0;
    let rest = (room - wide - 6.0).max(0.0);
    marks.push(line(format!("· {doing}"), colour, (after, top + 3.0), rest));
    marks
}

/// The line under the first rows of `count` agents, its top at `top` in a part `width` wide:
/// it shows them all, or, `all` showing, only the first again.
fn more_line(
    count: usize,
    all: bool,
    (top, width): (f64, f64),
    language: &str,
) -> Vec<(Mark, Frame)> {
    let words = match all {
        true => strings::text(language, key::SESSIONS_AGENT_SHOW_LESS).to_owned(),
        false => strings::format(
            language,
            key::SESSIONS_AGENTS_SHOW_ALL,
            &[("count", &count.to_string())],
        ),
    };
    vec![
        fill(
            frame(1.0, top, (width - 2.0).max(0.0), 1.0),
            0.0,
            Token::Border,
        ),
        line(
            words,
            Token::MutedForeground,
            (WORDS_AT, top + 3.0),
            (width - WORDS_AT - IN).max(0.0),
        ),
    ]
}

/// What a press at (`x`, `y`) of the agents `agents` laid out as `laid` is on, `all` of them
/// showing or only the first.
pub fn on_agents(agents: &[Sub], all: bool, laid: &Laid, x: f64, y: f64) -> Option<OnAgents> {
    let width = laid.marks.first().map_or(0.0, |(_, outer)| outer.width);
    let Rows {
        topped,
        rows,
        more,
        height,
    } = rows_of(agents, all);
    if !(0.0..width).contains(&x) || !(0.0..height).contains(&y) {
        return None;
    }
    if topped && y < ROW {
        return (stoppable(agents) && x >= width - STOPS).then_some(OnAgents::StopAll);
    }
    let row = ((y - f64::from(u8::from(topped)) * ROW) / ROW) as usize;
    match row < rows {
        true => Some(OnAgents::Row(row)),
        false => more.then_some(OnAgents::More),
    }
}

/// What the agent that started an agent `told` it, `by` its name, at the right as what the
/// person says is in a conversation, under that name. Said at length, it is how it begins
/// unless it shows `whole`.
pub fn told(
    told: &str,
    by: &str,
    whole: bool,
    (width, language): (f64, &str),
    measure: &mut Measure,
) -> Laid {
    let mut laid = asked(told, whole, (width, language), measure);
    let label = STEP.1 + 2.0;
    for (mark, bounds) in &mut laid.marks {
        lowered(mark, label);
        bounds.y += label;
    }
    let right = laid
        .marks
        .first()
        .map_or(width, |(_, bubble)| bubble.x + bubble.width);
    let wide = widest(by, measure).min(width);
    laid.marks.insert(
        0,
        line(
            by.to_owned(),
            Token::MutedForeground,
            (right - wide, 0.0),
            wide,
        ),
    );
    laid.height += label;
    laid
}

/// What an agent `sent` back `to` the one that started it: its words, set off by a rule, under
/// a line that says the one that started it sees this and nothing else of the log.
pub fn reported(
    sent: &str,
    to: &str,
    (width, language): (f64, &str),
    measure: &mut Measure,
) -> Laid {
    let says = strings::format(language, key::SESSIONS_AGENT_SENT, &[("name", to)]);
    let label = STEP.1 + 2.0;
    let drawn = markdown(sent, (RULE + RULE_IN, label), width, language, measure);
    let bottom = drawn.end;
    let mut marks = drawn.marks;
    // The line and the rule go first, so the places of the links and code blocks move on.
    let offset = 2;
    marks.insert(0, line(says, Token::StatusSuccess, (0.0, 0.0), width));
    marks.insert(
        1,
        fill(
            frame(0.0, label, RULE, (bottom - label).max(0.0)),
            1.0,
            Token::StatusSuccess,
        ),
    );
    let links = drawn
        .links
        .into_iter()
        .map(|link| crate::page::layout::Linked {
            mark: link.mark + offset,
            ..link
        })
        .collect();
    let codes = drawn
        .codes
        .into_iter()
        .map(|code| super::Code {
            words: code.words + offset,
            knob: code.knob.map(|knob| knob + offset),
            ..code
        })
        .collect();
    Laid {
        marks,
        links,
        steps: Vec::new(),
        codes,
        answer: None,
        height: bottom + UNDER,
    }
}

/// The bar over the log of an agent another started, as it shows: its marks, and where its
/// buttons are, from the column's left edge and the view's top.
pub struct Bar {
    pub marks: Vec<(Mark, Frame)>,
    pub back: Frame,
    pub previous: Option<Frame>,
    pub next: Option<Frame>,
    pub stop: Option<Frame>,
    pub height: f64,
}

/// The bar over the log of the agent `started`, `across` wide: the way back to the agent above
/// it (`back`, its name), its title, the arrows to the agents started with it, and the button
/// that stops it; and under them how it stands, what it has done and who started it (`by`),
/// and that it did not say what it told it, unless it was `told`.
pub fn bar(
    started: &Started,
    (back, by, told): (&str, &str, bool),
    across: f64,
    language: &str,
    measure: &mut Measure,
) -> Bar {
    let height = BAR;
    let mut marks = vec![
        fill(frame(0.0, 0.0, across, height), 0.0, Token::Background),
        fill(frame(0.0, height - 1.0, across, 1.0), 0.0, Token::Border),
    ];
    let top = BAR_IN + 2.0;
    // At the right: the stop button, and the arrows.
    let mut right = across;
    let stop = (started.cancels && started.sub.state.busy()).then(|| {
        let words = strings::text(language, key::SESSIONS_MESSAGE_STOPS).to_owned();
        let wide = widest(&words, measure) + BUTTON_IN * 2.0;
        let button = frame(right - wide, BAR_IN, wide, BAR_LINE);
        marks.push(fill(button, 6.0, Token::Border));
        let inside = frame(
            button.x + 1.0,
            button.y + 1.0,
            button.width - 2.0,
            button.height - 2.0,
        );
        marks.push(fill(inside, 5.0, Token::Background));
        marks.push(line(
            words,
            Token::Foreground,
            (button.x + BUTTON_IN, top),
            wide,
        ));
        right = button.x - 12.0;
        button
    });
    let mut previous = None;
    let mut next = None;
    let count = started.siblings.len();
    if count > 1 {
        let at = started
            .siblings
            .iter()
            .position(|id| *id == started.id)
            .unwrap_or(0);
        let of = strings::format(
            language,
            key::SESSIONS_AGENT_OF,
            &[("at", &(at + 1).to_string()), ("count", &count.to_string())],
        );
        let wide = widest(&of, measure);
        let later = frame(right - ARROW, BAR_IN, ARROW, BAR_LINE);
        let words_x = later.x - wide;
        let earlier = frame(words_x - ARROW, BAR_IN, ARROW, BAR_LINE);
        marks.push(line(
            "‹".to_owned(),
            Token::MutedForeground,
            (earlier.x + 8.0, top),
            ARROW,
        ));
        marks.push(line(of, Token::MutedForeground, (words_x, top), wide));
        marks.push(line(
            "›".to_owned(),
            Token::MutedForeground,
            (later.x + 8.0, top),
            ARROW,
        ));
        (previous, next) = (Some(earlier), Some(later));
        right = earlier.x - 12.0;
    }
    // At the left: back, and the agent's title.
    let back_words = format!("‹ {back}");
    let back_wide = widest(&back_words, measure).min(right * 0.4);
    marks.push(line(
        back_words,
        Token::MutedForeground,
        (0.0, top),
        back_wide,
    ));
    let back_frame = frame(0.0, BAR_IN, back_wide, BAR_LINE);
    let title_at = back_wide + 8.0;
    marks.push(line(
        "›".to_owned(),
        Token::MutedForeground,
        (title_at, top),
        12.0,
    ));
    let title = titled(&started.sub, language);
    let title_room = (right - title_at - 18.0).max(0.0);
    marks.push((
        Mark::Line {
            text: title,
            font: Font::sans(STEP.0, Font::SEMIBOLD),
            color: Token::Foreground.into(),
            x: title_at + 18.0,
            top,
            line_height: STEP.1,
            max_width: title_room,
        },
        frame(title_at + 18.0, top, title_room, STEP.1),
    ));
    // Under them: how it stands, what it has done, what it is, and who started it.
    let under = BAR_IN + BAR_LINE;
    marks.push(sign(started.sub.state, (0.0, under - 1.0)));
    let (doing, _) = doing(&started.sub, language);
    // What a stopped or failed agent did begins with how it stands already.
    let said = matches!(started.sub.state, SubState::Stopped | SubState::Failed);
    let state = (!said).then(|| state_word(started.sub.state, language).to_owned());
    let mut about: Vec<String> = state.into_iter().chain([doing]).collect();
    about.retain(|words| !words.is_empty());
    about.dedup();
    if !started.sub.about.is_empty() {
        about.push(started.sub.about.clone());
    }
    about.push(strings::format(
        language,
        key::SESSIONS_AGENT_STARTED_BY,
        &[("name", by)],
    ));
    if !told {
        about.push(untold(by, language));
    }
    marks.push(line(
        about.join(" · "),
        Token::MutedForeground,
        (18.0, under + 3.0),
        across - 18.0,
    ));
    Bar {
        marks,
        back: back_frame,
        previous,
        next,
        stop,
        height,
    }
}

/// The words over the message box, while agents started in the conversation are at work and
/// none of their rows is in view: how many, and their titles.
pub fn busy_line(titles: &[String], language: &str) -> String {
    match titles {
        [one] => strings::format(
            language,
            key::SESSIONS_AGENTS_WORKING_LINE_ONE,
            &[("name", one)],
        ),
        many => strings::format(
            language,
            key::SESSIONS_AGENTS_WORKING_LINE,
            &[
                ("count", &many.len().to_string()),
                ("names", &many.join(", ")),
            ],
        ),
    }
}

/// What stands at the top of an agent's log when the one that started it did not say what it
/// told it, `by` its name.
pub fn untold(by: &str, language: &str) -> String {
    strings::format(language, key::SESSIONS_AGENT_UNTOLD, &[("name", by)])
}

/// What an agent is called on its row: its title, else what kind of agent it is, else "Agent".
pub fn titled(sub: &Sub, language: &str) -> String {
    [&sub.title, &sub.about]
        .into_iter()
        .find(|words| !words.is_empty())
        .cloned()
        .unwrap_or_else(|| strings::text(language, key::SESSIONS_AGENT_UNTITLED).to_owned())
}

/// What an agent's row says it is doing, or what it did, and in what colour.
fn doing(sub: &Sub, language: &str) -> (String, Token) {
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
    let done = |lead: Option<&str>| {
        let mut words: Vec<String> = lead.map(str::to_owned).into_iter().collect();
        words.push(steps.clone());
        words.extend(files.clone());
        words.join(" · ")
    };
    match sub.state {
        SubState::Working if sub.last.is_empty() => (
            strings::text(language, key::TERMINAL_ACTIVITY_WORKING).to_owned(),
            Token::MutedForeground,
        ),
        SubState::Working => (format!("{steps} · {}", sub.last), Token::MutedForeground),
        SubState::NeedsYou => (
            strings::text(language, key::TERMINAL_ACTIVITY_NEEDS_YOU).to_owned(),
            Token::StatusWarning,
        ),
        SubState::Finished | SubState::Unknown => (done(None), Token::MutedForeground),
        SubState::Stopped => (
            done(Some(strings::text(language, key::SESSIONS_AGENT_STOPPED))),
            Token::MutedForeground,
        ),
        SubState::Failed => (
            done(Some(strings::text(language, key::SESSIONS_AGENT_FAILED))),
            Token::Destructive,
        ),
    }
}

/// The word for how an agent stands, as the bar over its log says it.
fn state_word(state: SubState, language: &str) -> &'static str {
    match state {
        SubState::Working => strings::text(language, key::TERMINAL_ACTIVITY_WORKING),
        SubState::NeedsYou => strings::text(language, key::TERMINAL_ACTIVITY_NEEDS_YOU),
        SubState::Finished => strings::text(language, key::TERMINAL_ACTIVITY_FINISHED),
        SubState::Stopped => strings::text(language, key::SESSIONS_AGENT_STOPPED),
        SubState::Failed => strings::text(language, key::SESSIONS_AGENT_FAILED),
        SubState::Unknown => "",
    }
}

/// The top line of agents started together: how many, and how many stand each way.
fn counted(agents: &[Sub], language: &str) -> String {
    let count = |state: SubState| agents.iter().filter(|sub| sub.state == state).count();
    let mut words = vec![strings::format(
        language,
        key::SESSIONS_AGENTS,
        &[("count", &agents.len().to_string())],
    )];
    let needs = count(SubState::NeedsYou);
    if needs == 1 {
        words.push(strings::text(language, key::SESSIONS_AGENTS_NEEDS_YOU_ONE).to_owned());
    } else if needs > 1 {
        let needs = needs.to_string();
        words.push(strings::format(
            language,
            key::SESSIONS_AGENTS_NEEDS_YOU,
            &[("count", &needs)],
        ));
    }
    for (state, said) in [
        (SubState::Working, key::SESSIONS_AGENTS_WORKING),
        (SubState::Finished, key::SESSIONS_AGENTS_FINISHED),
        (SubState::Stopped, key::SESSIONS_AGENTS_STOPPED),
        (SubState::Failed, key::SESSIONS_AGENTS_FAILED),
    ] {
        let many = count(state);
        if many > 0 {
            words.push(strings::format(
                language,
                said,
                &[("count", &many.to_string())],
            ));
        }
    }
    words.join(" · ")
}

/// The sign of an agent that stands as `state`, in a row whose corner is at (`x`, `top`), in the
/// colours a session's dot takes for the same: a turning ring at work, a dot that needs the
/// person, a tick once done, a square once stopped, a cross once failed.
fn sign(state: SubState, (x, top): (f64, f64)) -> (Mark, Frame) {
    let middle = (x + (WORDS_AT - IN) / 2.0 - 2.0, top + ROW / 2.0);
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
            let at = square(SIGN);
            let token = match state {
                SubState::NeedsYou => Token::StatusWarning,
                _ => Token::MutedForeground,
            };
            (
                Mark::Oval {
                    frame: at,
                    ink: Ink::of(token),
                },
                at,
            )
        }
        SubState::Stopped => fill(square(SIGN - 1.0), 1.5, Token::MutedForeground),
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

/// `mark` drawn `by` lower.
fn lowered(mark: &mut Mark, by: f64) {
    match mark {
        Mark::Line { top, .. } => *top += by,
        Mark::Words(words) | Mark::PageWords(words) => {
            words.top += by;
            if let Some(clip) = &mut words.clip {
                clip.y += by;
            }
        }
        Mark::Fill { frame, .. }
        | Mark::Glyph { frame, .. }
        | Mark::Oval { frame, .. }
        | Mark::Sign { frame, .. }
        | Mark::Fade { frame, .. } => frame.y += by,
        _ => {}
    }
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
            last: "Fetch ftc.gov".to_owned(),
            files: 0,
            stops: true,
        }
    }

    fn lines(laid: &Laid) -> Vec<String> {
        let line = |(mark, _): &(Mark, Frame)| match mark {
            Mark::Line { text, .. } => Some(text.clone()),
            _ => None,
        };
        laid.marks.iter().filter_map(line).collect()
    }

    #[test]
    fn agents_started_together_are_counted_over_a_row_each_and_past_eight_the_rest_wait() {
        let agents = [
            sub("a", SubState::Working, 48),
            sub("b", SubState::Finished, 1),
            sub("c", SubState::NeedsYou, 3),
        ];
        let laid = super::agents(&agents, false, 600.0, "en", &mut measure);
        assert_eq!(
            lines(&laid),
            [
                "3 agents · 1 needs you · 1 working · 1 finished",
                "Stop all",
                "Agent a",
                "· 48 steps · Fetch ftc.gov",
                "Agent b",
                "· 1 step",
                "Agent c",
                "· Needs you",
            ]
        );
        // "Stop all" stops them, a row is its agent, and the rest of the top line is nothing.
        let on = |x: f64, y: f64| on_agents(&agents, false, &laid, x, y);
        assert_eq!(on(20.0, 10.0), None);
        assert_eq!(on(590.0, 10.0), Some(OnAgents::StopAll));
        assert_eq!(on(20.0, ROW + 4.0), Some(OnAgents::Row(0)));
        assert_eq!(on(20.0, ROW * 3.0 + 4.0), Some(OnAgents::Row(2)));
        assert_eq!(on(20.0, ROW * 4.0 + 4.0), None);
        // Past eight, the first eight have rows over a line that shows them all, and then
        // shows only the first again.
        let many: Vec<Sub> = (0..11)
            .map(|n| sub(&n.to_string(), SubState::Finished, 1))
            .collect();
        let first = super::agents(&many, false, 600.0, "en", &mut measure);
        assert_eq!(lines(&first).len(), 1 + 8 * 2 + 1);
        assert_eq!(
            lines(&first).last().map(String::as_str),
            Some("Show all 11")
        );
        let more = ROW * 9.0 + 4.0;
        assert_eq!(
            on_agents(&many, false, &first, 40.0, more),
            Some(OnAgents::More)
        );
        let all = super::agents(&many, true, 600.0, "en", &mut measure);
        assert_eq!(lines(&all).len(), 1 + 11 * 2 + 1);
        assert_eq!(lines(&all).last().map(String::as_str), Some("Show less"));
        assert_eq!(
            on_agents(&many, true, &all, 40.0, more),
            Some(OnAgents::Row(8))
        );
        assert_eq!(
            on_agents(&many, true, &all, 40.0, ROW * 12.0 + 4.0),
            Some(OnAgents::More)
        );
        assert_eq!(on_agents(&many, true, &all, 40.0, ROW * 13.0 + 4.0), None);
        // One agent alone is its row, with nothing to count.
        let alone = super::agents(&agents[1..2], false, 600.0, "en", &mut measure);
        assert_eq!(lines(&alone), ["Agent b", "· 1 step"]);
        assert_eq!(
            on_agents(&agents[1..2], false, &alone, 20.0, 4.0),
            Some(OnAgents::Row(0))
        );
    }

    #[test]
    fn the_bar_over_an_agent_s_log_says_how_it_stands_once_and_stops_it_while_it_works() {
        let started = |state: SubState| Started {
            id: "b".to_owned(),
            sub: sub("b", state, 1),
            cancels: true,
            above: Vec::new(),
            siblings: vec!["a".to_owned(), "b".to_owned()],
        };
        let laid = bar(
            &started(SubState::Stopped),
            ("Claude Code", "Claude Code", true),
            700.0,
            "en",
            &mut measure,
        );
        let words: Vec<String> = laid
            .marks
            .iter()
            .filter_map(|(mark, _)| match mark {
                Mark::Line { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(
            words,
            [
                "‹",
                "2 of 2",
                "›",
                "‹ Claude Code",
                "›",
                "Agent b",
                "Stopped · 1 step · general-purpose · started by Claude Code"
            ]
        );
        assert!(laid.stop.is_none() && laid.previous.is_some() && laid.next.is_some());
        let working = bar(
            &started(SubState::Working),
            ("Claude Code", "Claude Code", false),
            700.0,
            "en",
            &mut measure,
        );
        assert!(working.stop.is_some());
        let about = working.marks.iter().rev().find_map(|(mark, _)| match mark {
            Mark::Line { text, .. } => Some(text.clone()),
            _ => None,
        });
        assert_eq!(
            about.as_deref(),
            Some("Working · 1 step · Fetch ftc.gov · general-purpose · started by Claude Code · Claude Code did not share what it told this agent")
        );
    }

    #[test]
    fn what_an_agent_sent_back_says_who_sees_it_and_what_it_was_told_names_who_told_it() {
        let sent = reported("Two errors.", "Claude Code", (600.0, "en"), &mut measure);
        assert_eq!(
            lines(&sent)[0],
            "Sent to Claude Code · the only part Claude Code sees"
        );
        let told = told(
            "Read the log.",
            "Claude Code",
            false,
            (600.0, "en"),
            &mut measure,
        );
        assert_eq!(lines(&told), ["Claude Code"]);
        // The name is over the bubble, which is lowered under it.
        let bubble = told.marks[1].1;
        assert!(bubble.y >= STEP.1, "{bubble:?}");
    }
}
