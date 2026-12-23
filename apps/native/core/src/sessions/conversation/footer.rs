//! The line under a conversation's message box (ADR-0020): what the agent is set to, and how a
//! limit of the person's plan stands once it is nearly used up.
//!
//! At its left are the agent's model, how hard it thinks and its mode, each as the agent names
//! the value it has now. A press on one lists the values it can be set to, in the list over
//! the box, as typing its name after the mark that begins a command does; Shift-Tab sets the
//! mode to the next of its values. At its right, from `history::LIMIT_NEAR_PERCENT` of a
//! limit used: which limit, how much of it is used, and when it starts over. The box keeps the
//! line's room from when a session begins, so it does not move as its agent opens; an agent
//! that then says none of this has no line. Until it is open, and set to
//! what the person last picked, the line names what the agent's next conversation opens with
//! (`history::opens_with`), which no press acts on yet.

use super::commands;
use crate::board::card::{plain, Font, Mark, Measure, Words};
use crate::board::Frame;
use crate::list::{self, Local};
use crate::sessions::history::{Limit, Live, Role, Setting, Stands};
use crate::strings;
use crate::theme::Token;

/// How tall the line is, the room between the box and it, and the room under it.
pub const LINE: f64 = 20.0;
pub const OVER: f64 = 4.0;
pub const UNDER: f64 = 8.0;
/// Its type's size and line, and how far in from the box's sides its words begin and end: the
/// corners of the box.
const TYPE: (f64, f64) = (12.0, 16.0);
const IN: f64 = 14.0;
/// The room either side of a word that a press on it takes in, and between a word and the dot
/// that parts it from the next.
const PRESS_IN: f64 = 6.0;
const APART: f64 = 10.0;
/// What parts two words.
const DOT: &str = "·";
/// The least room left between the words and the limit.
const BETWEEN: f64 = 16.0;
/// The roles the line names, in its order.
const NAMED: [Role; 3] = [Role::Model, Role::Effort, Role::Mode];
/// The days of the week as the line names them, from Sunday.
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
/// How many seconds a day has, and how many days ahead a day is still named by its name.
const DAY_SECONDS: i64 = 86_400;
const NAMED_DAYS_AHEAD: i64 = 6;

/// What tells a moment in the person's own time zone: seconds since 1970 as their calendar
/// and clock say it. A test has its own.
pub type Zone<'a> = &'a dyn Fn(i64) -> Option<Local>;

/// One word of the line that a press acts on.
#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    /// Where a press on it lands, as the line's frame is given.
    pub square: Frame,
    /// The option it is the value of, by the agent's id for it.
    pub option: String,
    pub role: Role,
}

/// The line as it is drawn.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Footer {
    pub marks: Vec<(Mark, Frame)>,
    pub words: Vec<Word>,
}

/// Whether the box makes room for the line at `now`, seconds since 1970: the agent of `live`
/// says something the line shows, or has not opened yet and may.
pub fn has_room(live: &Live, now: i64) -> bool {
    opens(live) || !named(&live.settings).is_empty() || pressing(&live.limits, now).is_some()
}

/// Whether the agent of `live` is still opening: an open one says what it is set to, what it
/// takes or which conversations it had. Which account it is signed in to it says before. One
/// open is still being set to what the person last picked for a moment (`Live::settles`).
pub fn opens(live: &Live) -> bool {
    let says_nothing =
        live.settings.is_empty() && live.commands.is_empty() && live.earlier.is_empty();
    says_nothing || live.settles
}

/// The options of `settings` the line names, each with the name of the value it has now: the first of each
/// role, in the line's order. One whose value the agent does not list is left out.
fn named(settings: &[Setting]) -> Vec<(&Setting, &str)> {
    let of = |role: Role| settings.iter().find(|setting| setting.role == role);
    NAMED
        .into_iter()
        .filter_map(of)
        .filter_map(|setting| Some((setting, current(setting)?)))
        .collect()
}

/// What the agent calls the value `setting` has now.
fn current(setting: &Setting) -> Option<&str> {
    let value = setting
        .values
        .iter()
        .find(|value| value.id == setting.current)?;
    let name = match value.name.as_str() {
        "" => value.id.as_str(),
        name => name,
    };
    Some(name)
}

/// The limit the line tells of at `now`: one used up before one nearly so, then the one more
/// used. None while every limit is far from used up, and none that started over already: how
/// it stands since then is not known.
fn pressing(limits: &[Limit], now: i64) -> Option<&Limit> {
    let stale = |limit: &&Limit| starts_over(limit).is_some_and(|at| at <= now);
    limits
        .iter()
        .filter(|limit| limit.stands != Stands::Free && !stale(limit))
        .max_by_key(|limit| (limit.stands, limit.used_percent))
}

/// When `limit` starts over, in seconds since 1970, where the agent says.
fn starts_over(limit: &Limit) -> Option<i64> {
    commands::seconds(&limit.resets).and_then(|seconds| i64::try_from(seconds).ok())
}

/// The value after the one `setting` has, around to its first: what Shift-Tab sets the mode
/// to. `None` for an option with one value, or whose value is not one it lists.
pub fn next_value(setting: &Setting) -> Option<&str> {
    let at = setting
        .values
        .iter()
        .position(|value| value.id == setting.current)?;
    let next = &setting.values[(at + 1) % setting.values.len()];
    (next.id != setting.current).then_some(next.id.as_str())
}

/// The agent's mode, when it has one: what Shift-Tab changes.
pub fn mode(live: &Live) -> Option<&Setting> {
    live.settings
        .iter()
        .find(|setting| setting.role == Role::Mode)
}

/// What the line says of `limit` at `now` in `zone`: which, how it stands, and when it starts
/// over where the agent says.
fn told(limit: &Limit, (now, zone): (i64, Zone), language: &str) -> String {
    let used = limit.used_percent.map(|used| used.to_string());
    let stands = match (limit.stands, &used) {
        (Stands::Reached, _) => strings::format(
            language,
            strings::key::SESSIONS_LIMIT_REACHED,
            &[("name", &limit.name)],
        ),
        (Stands::Near | Stands::Free, Some(used)) => strings::format(
            language,
            strings::key::SESSIONS_LIMIT_USED,
            &[("name", &limit.name), ("percent", used)],
        ),
        (Stands::Near | Stands::Free, None) => strings::format(
            language,
            strings::key::SESSIONS_LIMIT_NEAR,
            &[("name", &limit.name)],
        ),
    };
    let when = starts_over(limit).and_then(|at| moment(at, now, zone));
    match when {
        Some(when) => strings::format(
            language,
            strings::key::SESSIONS_LIMIT_RESETS,
            &[("limit", &stands), ("when", &when)],
        ),
        None => stands,
    }
}

/// The moment `at` as a person reads it at `now`, both seconds since 1970, in `zone`: the
/// time alone on the same day ("2:04 PM"), the day's name before it in the days after ("Tue
/// 4:00 PM"), and the date alone further off ("Jan 5").
fn moment(at: i64, now: i64, zone: Zone) -> Option<String> {
    let (then, today) = (zone(at)?, zone(now)?);
    let clock = list::clock_of(then.hour.max(0) as u32, then.minute.max(0) as u32);
    let day = |local: &Local| (local.year, local.month, local.day);
    if day(&then) == day(&today) {
        return Some(clock);
    }
    if at - now <= NAMED_DAYS_AHEAD * DAY_SECONDS {
        return Some(format!("{} {clock}", weekday(&then)));
    }
    Some(list::month_day(then.month, then.day.max(0) as u32))
}

/// The name of the day of the week `local` is on.
fn weekday(local: &Local) -> &'static str {
    let year = u64::try_from(local.year).unwrap_or(1970);
    let days = commands::days(year, local.month as u64 + 1, local.day.max(1) as u64);
    // The first day of 1970 was a Thursday.
    DAYS[((days + 4) % 7) as usize]
}

/// How wide `text` is set in `font`.
fn width_of(text: &str, font: Font, measure: &mut Measure) -> f64 {
    let words = Words {
        x: 0.0,
        top: 0.0,
        width: 10_000.0,
        wraps: false,
        line_height: TYPE.1,
        line_font: font,
        tab_spaces: 0,
        clip: None,
        runs: plain(text, font, Token::Foreground),
    };
    measure(&words).widest.ceil()
}

/// One line of `text` in `color`, its corner at (`x`, `top`), `wide` across.
fn words(text: &str, color: Token, (x, top): (f64, f64), wide: f64) -> (Mark, Frame) {
    let (size, line_height) = TYPE;
    let mark = Mark::Line {
        text: text.to_owned(),
        font: Font::sans(size, Font::REGULAR),
        color: color.into(),
        x,
        top,
        line_height,
        // A little room past the width measured, so the line is never cut for a rounding.
        max_width: wide + 1.0,
    };
    let within = Frame {
        x,
        y: top,
        width: wide,
        height: line_height,
    };
    (mark, within)
}

/// Where the line's words are set: the top of its type, and its face.
fn set_at(line: Frame) -> (f64, Font) {
    let top = line.y + (LINE - TYPE.1) / 2.0;
    (top, Font::sans(TYPE.0, Font::REGULAR))
}

/// The limit the line at `line` tells of at `at`, at its right in the colour of how it stands,
/// and where the room for the options' words ends before it. `None` while it tells of none.
fn lay_limit(
    live: &Live,
    line: Frame,
    at: (i64, Zone),
    language: &str,
    measure: &mut Measure,
) -> Option<((Mark, Frame), f64)> {
    let limit = pressing(&live.limits, at.0)?;
    let (top, font) = set_at(line);
    let right = line.x + line.width - IN;
    let text = told(limit, at, language);
    let wide = width_of(&text, font, measure).min((line.width - IN * 2.0).max(0.0));
    let color = match limit.stands {
        Stands::Reached => Token::Destructive,
        Stands::Near | Stands::Free => Token::StatusWarning,
    };
    let mark = words(&text, color, (right - wide, top), wide);
    Some((mark, right - wide - BETWEEN))
}

/// Adds to `footer` the values of the options `settings` from the left of the line at `line`,
/// each a word a press acts on, with a dot between two, and one before the first when they
/// come `after` a word that ends there. A word that would pass `end` is left out with those
/// after it.
fn lay_options(
    footer: &mut Footer,
    settings: &[Setting],
    line: Frame,
    (after, end): (Option<f64>, f64),
    measure: &mut Measure,
) {
    let (top, font) = set_at(line);
    let dot = width_of(DOT, font, measure);
    let mut x = after.unwrap_or(line.x + IN);
    for (setting, name) in named(settings) {
        let parted = match footer.words.is_empty() && after.is_none() {
            true => 0.0,
            false => APART * 2.0 + dot,
        };
        let wide = width_of(name, font, measure);
        if x + parted + wide > end {
            return;
        }
        if parted > 0.0 {
            let dot_at = (x + APART, top);
            let dot = words(DOT, Token::MutedForeground, dot_at, dot);
            footer.marks.push(dot);
        }
        x += parted;
        let word = words(name, Token::MutedForeground, (x, top), wide);
        footer.marks.push(word);
        footer.words.push(Word {
            square: Frame {
                x: x - PRESS_IN,
                y: line.y,
                width: wide + PRESS_IN * 2.0,
                height: LINE,
            },
            option: setting.id.clone(),
            role: setting.role,
        });
        x += wide;
    }
}

/// The line at `line` before a session, where there is no agent yet (`sessions::begin`): the
/// `name` of the one it would be, cut to its room, then what its next conversation starts with
/// of `settings`. With it, the square a press on the name lands in.
pub fn lay_to_begin(
    name: &str,
    settings: &[Setting],
    line: Frame,
    measure: &mut Measure,
) -> (Footer, Frame) {
    let (top, font) = set_at(line);
    let wide = width_of(name, font, measure).min((line.width - IN * 2.0).max(0.0));
    let x = line.x + IN;
    let square = Frame {
        x: x - PRESS_IN,
        y: line.y,
        width: wide + PRESS_IN * 2.0,
        height: LINE,
    };
    let mut footer = Footer {
        marks: vec![words(name, Token::MutedForeground, (x, top), wide)],
        words: Vec::new(),
    };
    let room = (Some(x + wide), line.x + line.width - IN);
    lay_options(&mut footer, settings, line, room, measure);
    (footer, square)
}

/// The line at `line` for the agent of `live`, at `now` in `zone`: its options' values from
/// the left, each a word a press acts on, and the limit it tells of at the right, in the
/// colour of how it stands. Where the line is narrow the limit keeps its room, and a word
/// with no room left before it is left out with those after it. `None` when the agent says
/// nothing of either. While it opens, and asks nothing first (to be signed in to), the line
/// names the options `before` it, which are not its own yet: no press acts on them.
pub fn lay_out(
    live: &Live,
    before: &[Setting],
    line: Frame,
    at: (i64, Zone),
    language: &str,
    measure: &mut Measure,
) -> Option<Footer> {
    let mut footer = Footer::default();
    let mut end = line.x + line.width - IN;
    if let Some((mark, before)) = lay_limit(live, line, at, language, measure) {
        footer.marks.push(mark);
        end = before;
    }
    if !opens(live) {
        lay_options(&mut footer, &live.settings, line, (None, end), measure);
    } else if live.asks.is_empty() {
        lay_options(&mut footer, before, line, (None, end), measure);
        footer.words.clear();
    }
    (!footer.marks.is_empty()).then_some(footer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::history::{Kind, Value};
    use crate::text::typeset::measure;

    fn setting(id: &str, role: Role, current: &str, values: &[(&str, &str)]) -> Setting {
        Setting {
            id: id.to_owned(),
            name: String::new(),
            current: current.to_owned(),
            values: values
                .iter()
                .map(|(id, name)| Value {
                    id: (*id).to_owned(),
                    name: (*name).to_owned(),
                    about: String::new(),
                })
                .collect(),
            kind: Kind::Choice,
            role,
        }
    }

    /// An agent as Claude's adapter says it is set: its options in the adapter's order.
    fn live() -> Live {
        Live {
            settings: vec![
                setting(
                    "model",
                    Role::Model,
                    "fable",
                    &[("opus", "Opus 5.5"), ("fable", "Fable 5.2")],
                ),
                setting(
                    "effort",
                    Role::Effort,
                    "high",
                    &[("low", "Low"), ("high", "High")],
                ),
                setting("fast", Role::Other, "off", &[("off", "Off"), ("on", "On")]),
                setting(
                    "mode",
                    Role::Mode,
                    "auto",
                    &[("default", "Manual"), ("plan", "Plan"), ("auto", "Auto")],
                ),
            ],
            ..Live::default()
        }
    }

    fn limit(name: &str, used_percent: Option<u8>, resets: &str, stands: Stands) -> Limit {
        Limit {
            name: name.to_owned(),
            used_percent,
            resets: resets.to_owned(),
            stands,
        }
    }

    /// A zone six hours behind universal time, as the owner's is in winter.
    fn zone(seconds: i64) -> Option<Local> {
        let local = seconds - 6 * 3600;
        let (days, of_day) = (local.div_euclid(DAY_SECONDS), local.rem_euclid(DAY_SECONDS));
        // The days since 1970 as a date (Howard Hinnant's `civil_from_days`).
        let shifted = days + 719_468;
        let era = shifted.div_euclid(146_097);
        let of_era = shifted.rem_euclid(146_097);
        let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let shifted_month = (5 * of_year + 2) / 153;
        let day = of_year - (153 * shifted_month + 2) / 5 + 1;
        let month = if shifted_month < 10 {
            shifted_month + 3
        } else {
            shifted_month - 9
        };
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        Some(Local {
            year: year as i32,
            month: (month - 1) as usize,
            day: day as i32,
            hour: (of_day / 3600) as i32,
            minute: (of_day % 3600 / 60) as i32,
            second: (of_day % 60) as i32,
        })
    }

    /// Noon in that zone on Sunday 20 December 2026.
    const NOON: i64 = 1_797_789_600;
    const LINE_AT: Frame = Frame {
        x: 100.0,
        y: 700.0,
        width: 720.0,
        height: LINE,
    };

    fn texts(footer: &Footer) -> Vec<&str> {
        footer
            .marks
            .iter()
            .filter_map(|(mark, _)| match mark {
                Mark::Line { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect()
    }

    fn laid(live: &Live, line: Frame) -> Option<Footer> {
        lay_out(live, &[], line, (NOON, &zone), "en", &mut measure)
    }

    #[test]
    fn while_the_agent_opens_the_line_names_what_the_one_before_opened_with() {
        let before = live().settings;
        let laid = |live: &Live| {
            let at = (NOON, &zone as Zone);
            lay_out(live, &before, LINE_AT, at, "en", &mut measure)
        };
        let mut opening = Live::default();
        let expected = laid(&opening).expect("a line");
        assert_eq!(texts(&expected), ["Fable 5.2", "·", "High", "·", "Auto"]);
        // They are not this agent's yet: a press on one sets nothing.
        assert!(expected.words.is_empty());

        // Open with the same, nothing moves and each takes a press; with others, those show.
        let open = laid(&live()).expect("a line");
        assert_eq!(open.marks, expected.marks);
        assert_eq!(open.words.len(), 3);
        let mut other = live();
        other.settings[1].current = "low".to_owned();
        // Nor does what it says first show while it is being set to what was picked.
        let settling = Live {
            settles: true,
            ..other.clone()
        };
        assert_eq!(laid(&settling), Some(expected));
        let other = laid(&other).expect("a line");
        assert_eq!(texts(&other), ["Fable 5.2", "·", "Low", "·", "Auto"]);

        // An open agent that has no options is not said to have the other's.
        opening.commands.push(crate::sessions::history::Command {
            name: "review".to_owned(),
            input: false,
            about: String::new(),
        });
        assert_eq!(laid(&opening), None);
    }

    #[test]
    fn the_line_names_the_model_the_effort_and_the_mode_as_the_agent_names_them() {
        let live = live();
        assert!(has_room(&live, NOON));
        let footer = laid(&live, LINE_AT).expect("a line");
        assert_eq!(texts(&footer), ["Fable 5.2", "·", "High", "·", "Auto"]);
        // Each is a word a press acts on, in the line, in order, none over another.
        let options: Vec<(&str, Role)> = footer
            .words
            .iter()
            .map(|word| (word.option.as_str(), word.role))
            .collect();
        assert_eq!(
            options,
            [
                ("model", Role::Model),
                ("effort", Role::Effort),
                ("mode", Role::Mode)
            ]
        );
        assert!((footer.words[0].square.x - (LINE_AT.x + IN - PRESS_IN)).abs() < 0.01);
        for pair in footer.words.windows(2) {
            assert!(pair[0].square.x + pair[0].square.width <= pair[1].square.x);
        }
        assert!(footer
            .words
            .iter()
            .all(|word| word.square.y == LINE_AT.y && word.square.height == LINE));

        // An agent with a mode alone names it; one that says nothing has no line.
        let modes = Live {
            settings: vec![setting("mode", Role::Mode, "plan", &[("plan", "")])],
            ..Live::default()
        };
        assert_eq!(texts(&laid(&modes, LINE_AT).expect("a line")), ["plan"]);
        assert_eq!(laid(&Live::default(), LINE_AT), None);
        // Its room is there while the agent opens, which says who is signed in first, and goes
        // when an open agent names nothing for it: the box moves for no other.
        let mut opening = Live::default();
        assert!(has_room(&opening, NOON));
        opening.signs_out = true;
        assert!(has_room(&opening, NOON));
        opening.commands.push(crate::sessions::history::Command {
            name: "review".to_owned(),
            input: false,
            about: String::new(),
        });
        assert!(!has_room(&opening, NOON));
        // A value the agent does not list is not named.
        let mut unlisted = live.clone();
        unlisted.settings[1].current = "ultra".to_owned();
        let footer = laid(&unlisted, LINE_AT).expect("a line");
        assert_eq!(texts(&footer), ["Fable 5.2", "·", "Auto"]);
    }

    #[test]
    fn a_limit_shows_at_the_right_once_it_is_nearly_used_up() {
        let mut live = live();
        let week = "2026-12-22T22:00:00.000Z";
        live.limits = vec![limit("Weekly limit", Some(47), week, Stands::Free)];
        assert_eq!(texts(&laid(&live, LINE_AT).expect("a line")).len(), 5);

        // Near: which, how much, and when it starts over, in the person's own time.
        live.limits = vec![
            limit("Weekly limit", Some(81), week, Stands::Near),
            limit("Fable weekly", Some(38), week, Stands::Free),
        ];
        let footer = laid(&live, LINE_AT).expect("a line");
        let said = "Weekly limit 81% used · resets Tue 4:00 PM";
        assert_eq!(texts(&footer)[0], said);
        let (Mark::Line { color, .. }, at) = &footer.marks[0] else {
            panic!("a line of words");
        };
        assert_eq!(*color, Token::StatusWarning.into());
        assert!((at.x + at.width - (LINE_AT.x + LINE_AT.width - IN)).abs() < 0.01);
        // The words are still at the left, clear of it.
        let last = footer.words.last().expect("words").square;
        assert!(last.x + last.width < at.x);

        // Used up comes before nearly used up, and says so in the colour of what failed.
        live.limits.push(limit(
            "5-hour limit",
            Some(100),
            "2026-12-20T20:04:00Z",
            Stands::Reached,
        ));
        let footer = laid(&live, LINE_AT).expect("a line");
        assert_eq!(texts(&footer)[0], "5-hour limit reached · resets 2:04 PM");
        let (Mark::Line { color, .. }, _) = &footer.marks[0] else {
            panic!("a line of words");
        };
        assert_eq!(*color, Token::Destructive.into());

        // One that started over already says nothing: the next most pressing shows.
        live.limits[2].resets = "2026-12-20T17:00:00Z".to_owned();
        assert_eq!(texts(&laid(&live, LINE_AT).expect("a line"))[0], said);
        // An agent with no options still tells of its limit.
        let alone = Live {
            limits: live.limits.clone(),
            ..Live::default()
        };
        assert!(has_room(&alone, NOON));
        assert_eq!(texts(&laid(&alone, LINE_AT).expect("a line")), [said]);
    }

    #[test]
    fn a_limit_is_told_with_what_the_agent_says_of_it_and_no_more() {
        let at = (NOON, &zone as Zone);
        let said = |limit: Limit| told(&limit, at, "en");
        assert_eq!(
            said(limit("Weekly limit", None, "", Stands::Near)),
            "Weekly limit almost used"
        );
        assert_eq!(
            said(limit("Weekly limit", Some(92), "", Stands::Near)),
            "Weekly limit 92% used"
        );
        assert_eq!(
            said(limit("Weekly limit", None, "soon", Stands::Reached)),
            "Weekly limit reached"
        );
        // Later the same day, in the days after, and further off.
        let resets = |when: &str| said(limit("Limit", None, when, Stands::Reached));
        assert_eq!(
            resets("2026-12-21T05:59:00Z"),
            "Limit reached · resets 11:59 PM"
        );
        assert_eq!(
            resets("2026-12-21T06:00:00Z"),
            "Limit reached · resets Mon 12:00 AM"
        );
        assert_eq!(
            resets("2026-12-26T18:00:00Z"),
            "Limit reached · resets Sat 12:00 PM"
        );
        assert_eq!(
            resets("2027-01-05T22:00:00Z"),
            "Limit reached · resets Jan 5"
        );
    }

    #[test]
    fn before_a_session_the_line_names_its_agent_then_what_it_starts_with() {
        let begins =
            |line: Frame| lay_to_begin("Claude Code", &live().settings[..2], line, &mut measure);
        let (footer, name) = begins(LINE_AT);
        assert_eq!(
            texts(&footer),
            ["Claude Code", "·", "Fable 5.2", "·", "High"]
        );
        let options: Vec<&str> = footer.words.iter().map(|word| &*word.option).collect();
        assert_eq!(options, ["model", "effort"]);
        // No two presses are on the same place.
        assert!(name.x + name.width <= footer.words[0].square.x);
        let narrow = Frame {
            width: 130.0,
            ..LINE_AT
        };
        assert_eq!(texts(&begins(narrow).0), ["Claude Code"]);
    }

    #[test]
    fn a_narrow_line_keeps_the_limit_and_leaves_out_the_words_with_no_room() {
        let mut live = live();
        live.limits = vec![limit(
            "Weekly limit",
            Some(81),
            "2026-12-22T22:00:00.000Z",
            Stands::Near,
        )];
        let narrow = Frame {
            width: 380.0,
            ..LINE_AT
        };
        let footer = laid(&live, narrow).expect("a line");
        let shown = texts(&footer);
        assert_eq!(shown[0], "Weekly limit 81% used · resets Tue 4:00 PM");
        assert!(shown.len() < 6, "{shown:?}");
        assert_eq!(shown[1], "Fable 5.2");
        let (_, limit) = footer.marks[0];
        assert!(footer
            .words
            .iter()
            .all(|word| word.square.x + word.square.width <= limit.x));
    }

    #[test]
    fn shift_tab_sets_the_mode_to_the_next_of_its_values_and_around() {
        let mut live = live();
        let next = |live: &Live| mode(live).and_then(next_value).map(str::to_owned);
        assert_eq!(mode(&live).map(|mode| mode.id.as_str()), Some("mode"));
        // Auto is the last: around to the first.
        assert_eq!(next(&live).as_deref(), Some("default"));
        live.settings[3].current = "default".to_owned();
        assert_eq!(next(&live).as_deref(), Some("plan"));
        // One value, or a value it does not list, is set to nothing else.
        live.settings[3].current = "other".to_owned();
        assert_eq!(next(&live), None);
        live.settings[3] = setting("mode", Role::Mode, "plan", &[("plan", "Plan")]);
        assert_eq!(next(&live), None);
        live.settings.pop();
        assert_eq!(next(&live), None);
    }
}
