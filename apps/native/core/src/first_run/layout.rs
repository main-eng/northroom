//! Where the first run's words, answers and buttons stand in the window, in points from its top
//! left. The block is as far from the left as a theme's name is, and its middle is the window's.
//! The answers are as large as a title and set in the theme's heading face, whose widths the shell
//! measures; the rest is in the app's own.

use super::{Part, Row, Shown};
use crate::board::card::Font;
use crate::dialog::layout::{Line, Measure};
use crate::geometry::Rect;
use crate::theme::Token;

/// From the window's left edge, of its width, and no less than the points.
const LEFT: (f64, f64) = (0.035, 20.0);
const ASKS: (Font, f64) = (Font::sans(21.0, Font::REGULAR), 30.0);
const ABOUT: (Font, f64) = (Font::sans(17.0, Font::REGULAR), 25.0);
/// The question's words are this much further in, level with the round side of the answers' letters.
const ASKS_IN: f64 = 4.0;
const ABOUT_GAP: f64 = 7.0;
const ROWS_GAP: f64 = 20.0;
const NOTE_FONT: Font = Font::sans(17.0, Font::REGULAR);
const ALSO_FONT: Font = Font::sans(17.0, Font::SEMIBOLD);
const NOTE_GAP: f64 = 18.0;
const ALSO_GAP: f64 = 12.0;
/// The smallest an answer is set; past that its note is cut.
const SMALLEST: f64 = 24.0;
/// The ring before an answer, and the gap after it, of the answer's size.
const RING: (f64, f64) = (0.44, 0.36);
const RING_LEAST: f64 = 22.0;
const WARNS_GAP: f64 = 14.0;
const CONTROLS_GAP: f64 = 26.0;
/// The button is a pill.
const BUTTON: (f64, f64) = (50.0, 30.0);
const BUTTON_FONT: Font = Font::sans(16.0, Font::SEMIBOLD);
const QUIET_FONT: Font = Font::sans(16.0, Font::MEDIUM);
const QUIET_PADDING: f64 = 14.0;
/// The block never goes under the title bar's strip, and stays off the window's foot.
const HIGHEST: f64 = 48.0;
const LOWEST: f64 = 16.0;
/// From the window's foot to the round pictures of the themes, how tall their strip is, and from
/// it to the button over them.
const PICTURES: (f64, f64, f64) = (26.0, 68.0, 22.0);
const PICTURE_GAP: f64 = 8.0;

/// Words in the theme's heading face.
#[derive(Clone, Debug, PartialEq)]
pub struct Big {
    pub text: String,
    /// The line's box, whose height the words are centred in.
    pub frame: Rect,
    pub size: f64,
}

/// An answer.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// What takes a press, while it is `pressable`.
    pub frame: Rect,
    pub pressable: bool,
    /// Whether the pointer or the keys are on it.
    pub on: bool,
    /// The ring before it, and whether it is filled.
    pub ring: Option<(Rect, bool)>,
    pub words: Big,
    pub note: Option<Line>,
    pub also: Option<Line>,
}

/// Something small to press, and its words.
#[derive(Clone, Debug, PartialEq)]
pub struct Control {
    pub part: Part,
    pub frame: Rect,
    pub words: Line,
    /// Whether it is the filled button, not bare words.
    pub filled: bool,
    pub pressable: bool,
    /// The keys are on it.
    pub on: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// The question, the line about it and what is wrong, a line each.
    pub lines: Vec<Line>,
    pub answers: Vec<Answer>,
    pub controls: Vec<Control>,
}

/// How far in from the left everything stands, in a window this wide.
pub fn left(width: f64) -> f64 {
    (width * LEFT.0).max(LEFT.1).round()
}

/// `shown` in a `width` by `height` window. `measure` gives a line's width in the app's own faces,
/// and `big` that of an answer at 100 points.
pub fn layout(
    width: f64,
    height: f64,
    shown: &Shown,
    measure: &mut Measure,
    big: &mut dyn FnMut(&str) -> f64,
) -> Layout {
    let left = left(width);
    let room = width - 2.0 * left;
    if shown.rows.is_empty() {
        let (foot, strip, gap) = PICTURES;
        let top = height - foot - strip - gap - BUTTON.0;
        return Layout {
            controls: controls(shown, left, top, measure),
            ..Layout::default()
        };
    }
    let mut lines = Vec::new();
    let mut y = 0.0;
    let mut say = |words: &str, (font, tall): (Font, f64), opacity: f64, y: &mut f64| {
        let (x, room) = (left + ASKS_IN, room - ASKS_IN);
        for words in wrapped(words, room, font, measure) {
            let mut line = Line::new(&words, x, *y, room, tall, font, Token::Foreground);
            line.opacity = opacity;
            *y += tall;
            lines.push(line);
        }
        lines.len()
    };
    let mut asked = say(&shown.asks, ASKS, 0.86, &mut y);
    if !shown.about.is_empty() {
        y += ABOUT_GAP;
        asked = say(&shown.about, ABOUT, 0.84, &mut y);
    }
    y += ROWS_GAP;
    let rows_from = y;
    if !shown.warns.is_empty() {
        y += WARNS_GAP;
        say(&shown.warns, ABOUT, 1.0, &mut y);
    }
    y += CONTROLS_GAP;
    let rest = height - HIGHEST - LOWEST - y - BUTTON.0;
    let sizes = sizes(width, (room, rest), &shown.rows, measure, big);
    let rows_tall = sizes.line * shown.rows.len() as f64;
    for line in &mut lines[asked..] {
        line.frame.y += rows_tall;
    }
    y += rows_tall;
    let top = ((height - y - BUTTON.0) / 2.0).max(HIGHEST).floor();
    for line in &mut lines {
        line.frame.y += top;
    }
    let answers = shown.rows.iter().enumerate().map(|(at, row)| {
        let y = top + rows_from + sizes.line * at as f64;
        let mut answer = answer(row, (left, y, room), &sizes, measure, big);
        answer.on = shown.on == Some(at) && row.pressable;
        answer
    });
    Layout {
        lines,
        answers: answers.collect(),
        controls: controls(shown, left, top + y, measure),
    }
}

/// How large the answers are set, and how tall a row of them is.
struct Sizes {
    size: f64,
    line: f64,
}

/// As large as a window this wide has them, while the longest with its note fits in the `room`
/// across and all of them in that down.
fn sizes(
    width: f64,
    room: (f64, f64),
    rows: &[Row],
    measure: &mut Measure,
    big: &mut dyn FnMut(&str) -> f64,
) -> Sizes {
    let ringed = rows.iter().any(|row| row.ring.is_some());
    let (most, line) = if ringed {
        ((width * 0.05).min(80.0), 1.24)
    } else {
        ((width * 0.07).clamp(40.0, 104.0), 1.2)
    };
    let (room, down) = room;
    let most = most.min(down / rows.len() as f64 / line);
    let fits = |row: &Row| {
        let small = notes_width(row, measure);
        let ring = if ringed { RING.0 + RING.1 } else { 0.0 };
        (room - small) / (big(&row.words) / 100.0 + ring)
    };
    let size = rows.iter().map(fits).fold(most, f64::min).max(SMALLEST);
    Sizes {
        size,
        line: (size * line).round(),
    }
}

/// How wide what stands after an answer is, with the gaps before it.
fn notes_width(row: &Row, measure: &mut Measure) -> f64 {
    let mut wide = |words: &str, gap: f64, font: Font| {
        if words.is_empty() {
            0.0
        } else {
            gap + measure(words, font)
        }
    };
    wide(&row.note, NOTE_GAP, NOTE_FONT) + wide(&row.also, ALSO_GAP, ALSO_FONT)
}

fn answer(
    row: &Row,
    (left, y, room): (f64, f64, f64),
    sizes: &Sizes,
    measure: &mut Measure,
    big: &mut dyn FnMut(&str) -> f64,
) -> Answer {
    let mut x = left;
    let ring = row.ring.map(|filled| {
        let across = (sizes.size * RING.0).max(RING_LEAST).round();
        let ring = Rect::new(x, y + (sizes.line - across) / 2.0, across, across);
        x += across + sizes.size * RING.1;
        (ring, filled)
    });
    let wide = big(&row.words) * sizes.size / 100.0;
    let words = Big {
        text: row.words.clone(),
        frame: Rect::new(x, y, wide, sizes.line),
        size: sizes.size,
    };
    x += wide;
    let mut small = |words: &str, gap: f64, font: Font, opacity: f64, color: Token| {
        if words.is_empty() {
            return None;
        }
        x += gap;
        let wide = (measure(words, font) + 1.0).min(left + room - x).max(0.0);
        let mut line = Line::new(words, x, y, wide, sizes.line, font, color);
        line.opacity = opacity;
        x += wide;
        Some(line)
    };
    let note = small(&row.note, NOTE_GAP, NOTE_FONT, 0.82, Token::Foreground);
    let also = small(&row.also, ALSO_GAP, ALSO_FONT, 1.0, Token::Cta);
    Answer {
        frame: Rect::new(left, y, x - left, sizes.line),
        pressable: row.pressable,
        on: false,
        ring,
        words,
        note,
        also,
    }
}

/// What goes on, what comes after, and the way back, from the left.
fn controls(shown: &Shown, left: f64, top: f64, measure: &mut Measure) -> Vec<Control> {
    let mut controls = Vec::new();
    let mut x = left;
    if let Some((words, pressable)) = &shown.goes_on {
        let (tall, padding) = BUTTON;
        let wide = measure(words, BUTTON_FONT);
        let color = Token::Background;
        let words = Line::new(
            words,
            x + padding,
            top,
            wide + 1.0,
            tall,
            BUTTON_FONT,
            color,
        );
        let frame = Rect::new(x, top, (wide + 2.0 * padding).ceil(), tall);
        x += frame.width + QUIET_PADDING;
        controls.push(Control {
            part: Part::On,
            frame,
            words,
            filled: true,
            pressable: *pressable,
            on: shown.on_button,
        });
    } else {
        // Bare words stand level with the question's.
        x += ASKS_IN - QUIET_PADDING;
    }
    let quiet = [(Part::Later, &shown.later), (Part::Back, &shown.back)];
    for (part, words) in quiet {
        let Some(words) = words else { continue };
        let wide = measure(words, QUIET_FONT);
        let frame = Rect::new(x, top, (wide + 2.0 * QUIET_PADDING).ceil(), BUTTON.0);
        let mut words = Line::new(
            words,
            x + QUIET_PADDING,
            top,
            wide + 1.0,
            BUTTON.0,
            QUIET_FONT,
            Token::Foreground,
        );
        words.opacity = 0.74;
        x += frame.width;
        controls.push(Control {
            part,
            frame,
            words,
            filled: false,
            pressable: true,
            on: shown.on_button && part == Part::Later,
        });
    }
    controls
}

/// `words` over as many lines as they need in `width`.
fn wrapped(words: &str, width: f64, font: Font, measure: &mut Measure) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in words.split_whitespace() {
        let longer = lines.last().map(|line| format!("{line} {word}"));
        match longer.filter(|longer| measure(longer, font) <= width) {
            Some(longer) => *lines.last_mut().expect("a line") = longer,
            None => lines.push(word.to_owned()),
        }
    }
    lines
}

/// The pointer over the pictures: how far it is from the window's left, and how much they have
/// grown for it, 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Over {
    pub at: f64,
    pub grown: f64,
}

/// The round pictures of the themes: a row at the window's foot, each as large as they all have
/// room for. The one that is on is larger, `chosen` by how much of each (0 to 1), and so are
/// those near the pointer.
pub fn pictures(width: f64, height: f64, chosen: &[f64], over: Over) -> Vec<Rect> {
    let all = chosen.len() as f64;
    let base = ((width * 0.93 - all * PICTURE_GAP) / (all + 1.2)).clamp(16.0, 40.0);
    let (foot, strip, _) = PICTURES;
    let middle = height - foot - strip / 2.0;
    let mut rest = left(width);
    let mut x = rest;
    // How far the row goes to the left, so that what is under the pointer stays there as those
    // before it grow.
    let mut back = 0.0;
    let mut frames: Vec<Rect> = chosen
        .iter()
        .map(|chosen| {
            let resting = base * (1.0 + 0.4 * chosen);
            let away = (rest + resting / 2.0 - over.at) / 52.0;
            let grown = base + base * 0.7 * (-away * away).exp();
            let size = resting + (resting.max(grown) - resting) * over.grown;
            let (step, stepped) = (resting + PICTURE_GAP, size + PICTURE_GAP);
            if over.at >= rest {
                back = x - rest + (stepped - step) * ((over.at - rest) / step).min(1.0);
            }
            let frame = Rect::new(x, middle - size / 2.0, size, size);
            rest += step;
            x += stepped;
            frame
        })
        .collect();
    for frame in &mut frames {
        frame.x -= back;
    }
    frames
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Seven points a letter in the app's own face at any size, and 60 in the other at 100.
    fn placed(width: f64, height: f64, shown: &Shown) -> Layout {
        let mut small = |words: &str, _: Font| words.chars().count() as f64 * 7.0;
        let mut big = |words: &str| words.chars().count() as f64 * 60.0;
        layout(width, height, shown, &mut small, &mut big)
    }

    /// The fourth of 25 is on.
    fn the_fourth() -> [f64; 25] {
        std::array::from_fn(|at| if at == 3 { 1.0 } else { 0.0 })
    }

    fn asking(rows: &[(&str, &str)]) -> Shown {
        let row = |&(words, note): &(&str, &str)| Row {
            words: words.into(),
            note: note.into(),
            ring: Some(false),
            pressable: true,
            ..Row::default()
        };
        Shown {
            asks: "Which AIs do you use?".into(),
            rows: rows.iter().map(row).collect(),
            goes_on: Some(("Continue".into(), true)),
            back: Some("Back".into()),
            ..Shown::default()
        }
    }

    #[test]
    fn everything_fits_in_a_small_window_and_a_large_one() {
        let mut shown = asking(&[("GitHub Copilot", "free or paid"); 6]);
        shown.warns = "why ".repeat(60);
        shown.about = "Your AI works in this folder.".into();
        for (width, height) in [(760.0, 520.0), (1280.0, 800.0), (3840.0, 2160.0)] {
            let placed = placed(width, height, &shown);
            let lowest = placed.controls[0].frame;
            assert!(lowest.y + lowest.height <= height, "{width} by {height}");
            let mut last = 0.0;
            for line in &placed.lines[..2] {
                assert!(line.frame.y >= last);
                last = line.frame.y + line.frame.height;
            }
            for answer in &placed.answers {
                assert!(answer.frame.y >= last);
                assert!(answer.frame.x + answer.frame.width <= width - left(width) + 0.5);
                last = answer.frame.y + answer.frame.height;
            }
            assert!(lowest.y >= last);
        }
    }

    #[test]
    fn long_words_are_set_smaller_and_a_longer_note_is_cut() {
        let short = placed(1280.0, 800.0, &asking(&[("Claude", "paid plan")]));
        assert_eq!(short.answers[0].words.size, 64.0);
        let words = "Sign in to the longest name of all of them";
        let long = placed(1280.0, 800.0, &asking(&[(words, "")]));
        assert!(long.answers[0].words.size < 50.0);
        let cut = placed(760.0, 520.0, &asking(&[(words, words)]));
        assert_eq!(cut.answers[0].words.size, SMALLEST);
        let note = cut.answers[0].note.as_ref().expect("a note");
        assert!(note.frame.width < words.len() as f64 * 7.0);
        assert!(note.frame.x + note.frame.width <= 760.0 - left(760.0) + 0.5);
    }

    #[test]
    fn the_way_back_comes_after_the_button_and_stands_alone_without_one() {
        let mut shown = asking(&[("Claude", "")]);
        let parts = |placed: &Layout| -> Vec<Part> {
            placed.controls.iter().map(|control| control.part).collect()
        };
        let both = placed(1280.0, 800.0, &shown);
        assert_eq!(parts(&both), [Part::On, Part::Back]);
        assert!(both.controls[1].frame.x > both.controls[0].frame.x + both.controls[0].frame.width);
        shown.goes_on = None;
        shown.later = Some("Sign in later".into());
        let quiet = placed(1280.0, 800.0, &shown);
        assert_eq!(parts(&quiet), [Part::Later, Part::Back]);
        assert_eq!(quiet.controls[0].words.frame.x, quiet.lines[0].frame.x);
    }

    #[test]
    fn a_step_with_no_question_has_its_button_over_the_pictures() {
        let shown = Shown {
            goes_on: Some(("Use this theme".into(), true)),
            ..Shown::default()
        };
        let placed = placed(1280.0, 800.0, &shown);
        assert!(placed.lines.is_empty() && placed.answers.is_empty());
        let button = placed.controls[0].frame;
        let pictures = pictures(1280.0, 800.0, &the_fourth(), Over::default());
        let highest = pictures.iter().map(|one| one.y).fold(800.0, f64::min);
        assert!(button.y + button.height < highest);
    }

    #[test]
    fn the_pictures_fit_and_grow_under_the_pointer() {
        for width in [760.0, 1280.0, 2560.0] {
            let still = pictures(width, 800.0, &the_fourth(), Over::default());
            let last = still[24];
            assert!(last.x + last.width <= width, "{width}");
            assert!(still[3].width > still[4].width);
            let at = still[10].x + still[10].width / 2.0;
            let grown = pictures(width, 800.0, &the_fourth(), Over { at, grown: 1.0 });
            assert!(grown[10].width > still[10].width * 1.6);
            assert!(grown[10].x <= at && at <= grown[10].x + grown[10].width);
            assert!(grown[20].width < still[20].width * 1.05);
            assert!(grown[0].x > 0.0 && grown[24].x + grown[24].width <= width);
        }
    }
}
