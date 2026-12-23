//! The line under a conversation's message box (ADR-0020): how a limit of the person's plan
//! stands once it is nearly used up, from `history::LIMIT_NEAR_PERCENT` of it: which limit, how
//! much of it is used, and when it starts over. The box makes room for the line only while there
//! is something to tell. What the agent is set to is in the box itself (`options`).

use super::commands;
use crate::board::card::{plain, Font, Mark, Measure, Words};
use crate::board::Frame;
use crate::list::{self, Local};
use crate::sessions::history::{Limit, Live, Stands};
use crate::strings;
use crate::theme::Token;

/// How tall the line is, the room between the box and it, and the room under it.
pub const LINE: f64 = 20.0;
pub const OVER: f64 = 4.0;
pub const UNDER: f64 = 8.0;
/// Its type's size and line, and how far in from the box's right side its words end: the
/// corners of the box.
const TYPE: (f64, f64) = (12.0, 16.0);
const IN: f64 = 14.0;
/// The days of the week as the line names them, from Sunday.
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
/// How many seconds a day has, and how many days ahead a day is still named by its name.
const DAY_SECONDS: i64 = 86_400;
const NAMED_DAYS_AHEAD: i64 = 6;

/// What tells a moment in the person's own time zone: seconds since 1970 as their calendar
/// and clock say it. A test has its own.
pub type Zone<'a> = &'a dyn Fn(i64) -> Option<Local>;

/// Whether the box makes room for the line at `now`, seconds since 1970: a limit of the agent of
/// `live` presses.
pub fn has_room(live: &Live, now: i64) -> bool {
    pressing(&live.limits, now).is_some()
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
pub(super) fn width_of(text: &str, font: Font, measure: &mut Measure) -> f64 {
    let words = Words {
        x: 0.0,
        top: 0.0,
        width: 10_000.0,
        wraps: false,
        line_height: font.size,
        line_font: font,
        tab_spaces: 0,
        clip: None,
        runs: plain(text, font, Token::Foreground),
    };
    measure(&words).widest.ceil()
}

/// The line at `line` for the agent of `live`, at `at`: the limit it tells of, at the right in
/// the colour of how it stands. `None` while it tells of none.
pub fn lay_out(
    live: &Live,
    line: Frame,
    at: (i64, Zone),
    language: &str,
    measure: &mut Measure,
) -> Option<(Mark, Frame)> {
    let limit = pressing(&live.limits, at.0)?;
    let (size, line_height) = TYPE;
    let font = Font::sans(size, Font::REGULAR);
    let text = told(limit, at, language);
    let width = width_of(&text, font, measure).min((line.width - IN * 2.0).max(0.0));
    let color = match limit.stands {
        Stands::Reached => Token::Destructive,
        Stands::Near | Stands::Free => Token::StatusWarning,
    };
    let within = Frame {
        x: line.x + line.width - IN - width,
        y: line.y + (LINE - line_height) / 2.0,
        width,
        height: line_height,
    };
    let mark = Mark::Line {
        text,
        font,
        color: color.into(),
        x: within.x,
        top: within.y,
        line_height,
        // A little room past the width measured, so the line is never cut for a rounding.
        max_width: width + 1.0,
    };
    Some((mark, within))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::typeset::measure;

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

    fn laid(live: &Live, line: Frame) -> Option<(String, Token, Frame)> {
        let (mark, within) = lay_out(live, line, (NOON, &zone), "en", &mut measure)?;
        assert!(has_room(live, NOON));
        let Mark::Line { text, color, .. } = mark else {
            panic!("a line of words");
        };
        let tokens = [Token::StatusWarning, Token::Destructive];
        let token = tokens.into_iter().find(|token| color == (*token).into());
        Some((text, token.expect("the colour of how it stands"), within))
    }

    #[test]
    fn a_limit_shows_at_the_right_once_it_is_nearly_used_up() {
        let week = "2026-12-22T22:00:00.000Z";
        let mut live = Live {
            limits: vec![limit("Weekly limit", Some(47), week, Stands::Free)],
            ..Live::default()
        };
        // Far from used up it says nothing and takes no room: the box is no higher for it.
        assert_eq!(laid(&live, LINE_AT), None);
        assert!(!has_room(&live, NOON) && !has_room(&Live::default(), NOON));

        // Near: which, how much, and when it starts over, in the person's own time.
        live.limits = vec![
            limit("Weekly limit", Some(81), week, Stands::Near),
            limit("Fable weekly", Some(38), week, Stands::Free),
        ];
        let (said, color, at) = laid(&live, LINE_AT).expect("a line");
        assert_eq!(said, "Weekly limit 81% used · resets Tue 4:00 PM");
        assert_eq!(color, Token::StatusWarning);
        assert!((at.x + at.width - (LINE_AT.x + LINE_AT.width - IN)).abs() < 0.01);

        // Used up comes before nearly used up, and says so in the colour of what failed.
        live.limits.push(limit(
            "5-hour limit",
            Some(100),
            "2026-12-20T20:04:00Z",
            Stands::Reached,
        ));
        let (reached, color, _) = laid(&live, LINE_AT).expect("a line");
        assert_eq!(reached, "5-hour limit reached · resets 2:04 PM");
        assert_eq!(color, Token::Destructive);

        // One that started over already says nothing: the next most pressing shows.
        live.limits[2].resets = "2026-12-20T17:00:00Z".to_owned();
        assert_eq!(laid(&live, LINE_AT).expect("a line").0, said);
        // In a narrow view it is cut to the line.
        let narrow = Frame {
            width: 120.0,
            ..LINE_AT
        };
        let (_, _, at) = laid(&live, narrow).expect("a line");
        assert!(at.x >= narrow.x + IN && at.width <= 120.0 - 2.0 * IN);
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
}
