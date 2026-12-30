//! Where the first run's words, answers and buttons stand in the window, in points from its top
//! left. The block is as far from the left as a theme's name is, and its middle is the window's.
//! The answers are as large as a title and set in the theme's heading face, whose widths the shell
//! measures; the rest is in the app's own.

use super::themes::EACH;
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
/// From the window's foot to the pictures of the themes, and from them to the line over them.
const PICTURES: (f64, f64) = (28.0, 14.0);
const PICTURE_GAP: f64 = 10.0;
/// How tall a picture is, of its width, and at most of the window's height.
const PICTURE: (f64, f64) = (0.6, 0.18);
/// The mood that is on is in bold, and no other moves for it.
const MOOD_FONT: Font = Font::sans(17.0, Font::MEDIUM);
const MOOD_ON_FONT: Font = Font::sans(17.0, Font::BOLD);
const MOOD_PADDING: f64 = 14.0;
/// How far over that line the ground behind it begins.
const FOOT: f64 = 90.0;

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
    /// The keys are on it, or it is the mood that is on.
    pub on: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// The question, the line about it and what is wrong, a line each.
    pub lines: Vec<Line>,
    pub answers: Vec<Answer>,
    pub controls: Vec<Control>,
    /// The themes of the mood that is on, across the window.
    pub pictures: Vec<Rect>,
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
        return themes(width, height, shown, measure);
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
        ..Layout::default()
    }
}

/// The step that asks for a theme: the moods with the button at their right, and the pictures of
/// the mood that is on under them, at the window's foot.
fn themes(width: f64, height: f64, shown: &Shown, measure: &mut Measure) -> Layout {
    let (left, line) = (left(width), line_over(width, height));
    let mut goes_on = controls(shown, 0.0, line, measure);
    let mut right = width - left;
    for control in goes_on.iter_mut().rev() {
        let by = right - control.frame.x - control.frame.width;
        control.frame.x += by;
        control.words.frame.x += by;
        right = control.frame.x - QUIET_PADDING;
    }
    let mut controls = moods(&shown.moods, left, line, right - left, measure);
    controls.extend(goes_on);
    let (wide, tall) = picture(width, height);
    let top = line + BUTTON.0 + PICTURES.1;
    let pictures = (0..shown.pictures).map(|at| {
        let x = left + (wide + PICTURE_GAP) * at as f64;
        Rect::new(x, top, wide, tall)
    });
    Layout {
        controls,
        pictures: pictures.collect(),
        ..Layout::default()
    }
}

/// How wide and how tall a theme's picture is: a mood of them goes from side to side.
fn picture(width: f64, height: f64) -> (f64, f64) {
    let gaps = PICTURE_GAP * (EACH - 1) as f64;
    let wide = (width - 2.0 * left(width) - gaps) / EACH as f64;
    (wide, (wide * PICTURE.0).min(height * PICTURE.1).round())
}

/// The top of the line over the pictures.
fn line_over(width: f64, height: f64) -> f64 {
    let (foot, gap) = PICTURES;
    height - foot - picture(width, height).1 - gap - BUTTON.0
}

/// Where the theme's ground comes up behind the moods and the pictures.
pub fn foot(width: f64, height: f64) -> Rect {
    let top = (line_over(width, height) - FOOT).max(0.0);
    Rect::new(0.0, top, width, height - top)
}

/// The moods by name, the first of them level with a theme's name, closer together where they
/// have less than the `room`.
fn moods(
    named: &[(String, bool)],
    left: f64,
    top: f64,
    room: f64,
    measure: &mut Measure,
) -> Vec<Control> {
    let wide = |(words, _): &(String, bool)| measure(words, MOOD_ON_FONT).ceil() + 1.0;
    let wide: Vec<f64> = named.iter().map(wide).collect();
    let spare = room - wide.iter().sum::<f64>();
    let padding = (spare / (2 * named.len()).max(1) as f64).clamp(0.0, MOOD_PADDING);
    let mut x = left - padding;
    let named = named.iter().zip(wide).enumerate();
    named
        .map(|(at, ((words, on), wide))| {
            let font = if *on { MOOD_ON_FONT } else { MOOD_FONT };
            let (tall, color) = (BUTTON.0, Token::Foreground);
            let mut words = Line::new(words, x + padding, top, wide, tall, font, color);
            words.opacity = if *on { 1.0 } else { 0.86 };
            let frame = Rect::new(x, top, wide + 2.0 * padding, tall);
            x += frame.width;
            Control {
                part: Part::Mood(at),
                frame,
                words,
                filled: false,
                pressable: true,
                on: *on,
            }
        })
        .collect()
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Seven points a letter in the app's own face at any size, and 60 in the other at 100.
    fn placed(width: f64, height: f64, shown: &Shown) -> Layout {
        let mut small = |words: &str, _: Font| words.chars().count() as f64 * 7.0;
        let mut big = |words: &str| words.chars().count() as f64 * 60.0;
        layout(width, height, shown, &mut small, &mut big)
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

    fn picking(on: usize) -> Shown {
        let moods = [
            "Cozy", "Nature", "Fantasy", "Heroes", "Games", "Future", "Quiet",
        ];
        let moods = moods.into_iter().enumerate();
        Shown {
            goes_on: Some(("Use this theme".into(), true)),
            moods: moods.map(|(at, mood)| (mood.into(), at == on)).collect(),
            pictures: EACH,
            ..Shown::default()
        }
    }

    #[test]
    fn a_mood_of_themes_goes_across_the_window_under_the_moods_and_the_button() {
        let sizes = [
            (760.0, 520.0),
            (1024.0, 700.0),
            (1280.0, 800.0),
            (2560.0, 700.0),
            (3840.0, 2160.0),
        ];
        for (width, height) in sizes {
            let placed = placed(width, height, &picking(2));
            assert!(placed.lines.is_empty() && placed.answers.is_empty());
            let (side, end) = (left(width), width - left(width));
            let mut last = f64::MIN;
            for control in &placed.controls {
                assert!(control.frame.x >= last, "{width}: {:?}", control.part);
                last = control.frame.x + control.frame.width;
            }
            assert!((last - end).abs() < 0.01, "the button is at the right");
            assert!((placed.controls[0].words.frame.x - side).abs() < 0.01);
            let under = placed.controls[0].frame.y + placed.controls[0].frame.height;
            assert_eq!(placed.pictures.len(), EACH);
            let mut last = 0.0;
            for picture in &placed.pictures {
                assert!(picture.x > last && picture.y > under);
                assert!(picture.y + picture.height < height);
                last = picture.x + picture.width;
            }
            assert!((placed.pictures[0].x - side).abs() < 0.01);
            assert!((last - end).abs() < 0.01, "they go from side to side");
            // Most of the window is the painting's.
            assert!(foot(width, height).y > height * 0.4, "{width} by {height}");
        }
    }

    #[test]
    fn no_mood_moves_as_another_comes_on() {
        let frames = |on| -> Vec<Rect> {
            let placed = placed(1280.0, 800.0, &picking(on));
            placed
                .controls
                .iter()
                .map(|control| control.frame)
                .collect()
        };
        assert_eq!(frames(0), frames(5));
    }
}
