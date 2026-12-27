//! What is selected in a conversation: from one place between its letters to another, across
//! parts. A place is found from a point in a laid out part, what is selected is marked under
//! the letters as they are set, and it is copied as words.
//!
//! A part's words are in the order they are read, whatever order they are drawn in: by rows
//! from the top, each row from the left, so a list's number comes before its item and a
//! table's cells go across (`rows`).
//!
//! A part selected whole is copied as it was written: what was asked as typed, what was said as
//! its Markdown, and steps a line each. A part selected in part is copied as the letters drawn,
//! a line for each row of them.

use super::layout::Laid;
use crate::board::card::{Ink, Mark, Run, Words};
use crate::board::Frame;
use crate::sessions::history::Part;
use crate::text::kept::Kept;
use crate::text::typeset::{self, Stretch};
use crate::theme::Token;
use std::cell::RefCell;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;

/// How strong the selection's colour is under the letters.
const TINT: f64 = 0.3;

/// A place between two letters: the part, which of its marks of words in the order they are
/// read, and the byte of that mark's words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct At {
    pub part: usize,
    pub mark: usize,
    pub byte: usize,
}

impl At {
    /// Before everything in `part`.
    pub fn start_of(part: usize) -> Self {
        Self {
            part,
            mark: 0,
            byte: 0,
        }
    }

    /// After everything in `part`.
    pub fn end_of(part: usize) -> Self {
        Self {
            part,
            mark: usize::MAX,
            byte: usize::MAX,
        }
    }
}

/// What is selected: from where the press began to where the pointer went, either way round.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selected {
    pub from: At,
    pub to: At,
}

impl Selected {
    /// Its two ends, the earlier first.
    pub fn ends(&self) -> (At, At) {
        (self.from.min(self.to), self.from.max(self.to))
    }

    pub fn is_empty(&self) -> bool {
        self.from == self.to
    }

    /// Whether any of part `part` may be selected.
    pub fn reaches(&self, part: usize) -> bool {
        let (first, last) = self.ends();
        !self.is_empty() && (first.part..=last.part).contains(&part)
    }

    /// The bytes selected of mark `mark` of part `part`, whose words are `length` long.
    fn of_mark(&self, part: usize, mark: usize, length: usize) -> Range<usize> {
        let (first, last) = self.ends();
        let start = At {
            part,
            mark,
            byte: 0,
        };
        let end = At {
            part,
            mark,
            byte: length,
        };
        let from = first.clamp(start, end).byte;
        let to = last.clamp(start, end).byte;
        from..to
    }
}

/// The places between the letters of each line of a text as it is set, each with how far across
/// the line it is.
type Stops = Vec<Vec<(f64, usize)>>;

/// How many places between letters are kept (`Kept::new`), a few megabytes at most.
const KEPT_STOPS: usize = 1 << 17;

thread_local! {
    /// The places in the texts last marked, by what decides how each is set: a mark that is
    /// drawn is asked for on every redraw.
    static STOPS: RefCell<Kept<Rc<Stops>>> = RefCell::new(Kept::new(KEPT_STOPS));
}

/// A mark's words as they are set: where they start, and the places between their letters.
struct Set {
    x: f64,
    top: f64,
    line_height: f64,
    lines: Rc<Stops>,
    text: String,
}

/// The places between the letters of `stretches` set so, as they were when last asked for.
fn set_lines(stretches: &[Stretch], width: f64, wraps: bool, tabs: u32) -> Rc<Stops> {
    let key = typeset::setting(stretches, width, wraps, tabs);
    let count = |stops: &Rc<Stops>| stops.iter().map(|line| line.len() + 1).sum();
    let made = || Rc::new(stops_of(stretches, width, wraps, tabs));
    STOPS.with_borrow_mut(|kept| kept.of(key, count, made))
}

fn stops_of(stretches: &[Stretch], width: f64, wraps: bool, tabs: u32) -> Stops {
    #[cfg(test)]
    tests::SHAPED.set(tests::SHAPED.get() + 1);
    let mut before = Vec::with_capacity(stretches.len());
    let mut sum = 0;
    for stretch in stretches {
        before.push(sum);
        sum += stretch.text.len();
    }
    typeset::set(stretches, width, wraps, tabs)
        .into_iter()
        .map(|line| {
            let mut stops: Vec<(f64, usize)> = Vec::new();
            for piece in &line.pieces {
                let base = before[piece.stretch];
                for glyph in &piece.glyphs {
                    stops.push((piece.x + glyph.x, base + glyph.start));
                }
                stops.push((piece.x + piece.width, base + piece.end));
            }
            stops.dedup_by_key(|stop| stop.1);
            stops
        })
        .collect()
}

fn set_words(words: &Words, text: String) -> Set {
    Set {
        x: words.x,
        top: words.top,
        line_height: words.line_height,
        lines: set_lines(
            &typeset::stretches(&words.runs),
            words.width,
            words.wraps,
            words.tab_spaces,
        ),
        text,
    }
}

/// What `mark` says, when it is words. Asks nothing of how they are set.
fn text_of(mark: &Mark) -> Option<String> {
    let said = |run: &'_ Run| match run {
        Run::Words { text, .. } => text.clone(),
        Run::Space { .. } => String::new(),
    };
    match mark {
        Mark::Words(words) | Mark::PageWords(words) => Some(words.runs.iter().map(said).collect()),
        Mark::Line { text, .. } => Some(text.clone()),
        _ => None,
    }
}

/// Whether `mark` is words.
fn has_words(mark: &Mark) -> bool {
    matches!(
        mark,
        Mark::Words(_) | Mark::PageWords(_) | Mark::Line { .. }
    )
}

/// The words of `mark` as they are set, when it is words.
fn set_of(mark: &Mark) -> Option<Set> {
    let said = text_of(mark)?;
    match mark {
        Mark::Words(words) | Mark::PageWords(words) => Some(set_words(words, said)),
        Mark::Line {
            text,
            font,
            x,
            top,
            line_height,
            ..
        } => {
            let stretch = Stretch {
                text,
                font: *font,
                space: 0.0,
                tracking: 0.0,
            };
            Some(Set {
                x: *x,
                top: *top,
                line_height: *line_height,
                lines: set_lines(&[stretch], f64::INFINITY, false, 0),
                text: said,
            })
        }
        _ => None,
    }
}

impl Set {
    /// The place nearest (`x`, `y`): on the line at `y`, or the first or last line past them.
    fn byte_at(&self, x: f64, y: f64) -> usize {
        let row = ((y - self.top) / self.line_height).floor();
        if row < 0.0 {
            return 0;
        }
        let Some(line) = self.lines.get(row as usize) else {
            return self.text.len();
        };
        let across = x - self.x;
        line.iter()
            .min_by(|one, other| (one.0 - across).abs().total_cmp(&(other.0 - across).abs()))
            .map_or(0, |stop| stop.1)
    }

    /// The room `bytes` take on each line, as frames.
    fn frames(&self, bytes: &Range<usize>) -> Vec<Frame> {
        let mut frames = Vec::new();
        for (row, line) in self.lines.iter().enumerate() {
            let inside = |stop: &&(f64, usize)| bytes.start <= stop.1 && stop.1 <= bytes.end;
            let first = line.iter().find(inside);
            let last = line.iter().rev().find(inside);
            if let (Some(first), Some(last)) = (first, last) {
                if last.0 > first.0 {
                    frames.push(Frame {
                        x: self.x + first.0,
                        y: self.top + row as f64 * self.line_height,
                        width: last.0 - first.0,
                        height: self.line_height,
                    });
                }
            }
        }
        frames
    }

    /// The word around `byte`: the letters either side that are not spaces.
    fn word(&self, byte: usize) -> Range<usize> {
        let byte = byte.min(self.text.len());
        let start = self.text[..byte]
            .rfind(char::is_whitespace)
            .map_or(0, |at| {
                at + self.text[at..].chars().next().map_or(1, char::len_utf8)
            });
        let end = self.text[byte..]
            .find(char::is_whitespace)
            .map_or(self.text.len(), |at| byte + at);
        start..end.max(start)
    }
}

/// The marks of `laid` that are words, in the order they are read: in rows from the top, each
/// from the left. A mark is in a row when it starts level with the top half of the row's first.
fn rows(laid: &Laid) -> Vec<Vec<usize>> {
    let mut words: Vec<(usize, &Frame)> = laid
        .marks
        .iter()
        .enumerate()
        .filter(|(_, (mark, _))| has_words(mark))
        .map(|(at, (_, frame))| (at, frame))
        .collect();
    words.sort_by(|one, other| one.1.y.total_cmp(&other.1.y));
    let mut rows: Vec<Vec<(usize, &Frame)>> = Vec::new();
    for word in words {
        match rows.last_mut() {
            Some(row) if word.1.y < row[0].1.y + row[0].1.height / 2.0 => row.push(word),
            _ => rows.push(vec![word]),
        }
    }
    rows.into_iter()
        .map(|mut row| {
            row.sort_by(|one, other| one.1.x.total_cmp(&other.1.x));
            row.into_iter().map(|word| word.0).collect()
        })
        .collect()
}

/// Whether (`x`, `y`) is level with `frame`, and how far to its side it is.
fn level(frame: &Frame, x: f64, y: f64) -> Option<f64> {
    let inside = frame.y <= y && y < frame.y + frame.height;
    inside.then(|| (frame.x - x).max(x - (frame.x + frame.width)).max(0.0))
}

/// The mark of `laid` whose words a point at (`x`, `y`) of the part is on or nearest to: one
/// level with it, the nearest sideways, or else the lowest that starts above it, or the
/// highest of all.
fn mark_at(laid: &Laid, x: f64, y: f64) -> Option<usize> {
    let words = || {
        laid.marks
            .iter()
            .enumerate()
            .filter(|(_, (mark, _))| has_words(mark))
            .map(|(at, (_, frame))| (at, frame))
    };
    let beside = words()
        .filter_map(|(at, frame)| Some((at, level(frame, x, y)?)))
        .min_by(|one, other| one.1.total_cmp(&other.1))
        .map(|found| found.0);
    let above = || {
        words()
            .filter(|(_, frame)| frame.y <= y)
            .max_by(|one, other| one.1.y.total_cmp(&other.1.y))
    };
    let highest = || words().min_by(|one, other| one.1.y.total_cmp(&other.1.y));
    beside.or_else(|| above().or_else(highest).map(|found| found.0))
}

/// The place nearest (`x`, `y`) of `laid`, which is part `part`, from the part's own corner.
/// `None` when it has no words.
pub fn place_at(part: usize, laid: &Laid, x: f64, y: f64) -> Option<At> {
    let drawn = mark_at(laid, x, y)?;
    let set = set_of(&laid.marks[drawn].0)?;
    let mark = rows(laid).concat().iter().position(|at| *at == drawn)?;
    Some(At {
        part,
        mark,
        byte: set.byte_at(x, y),
    })
}

/// The word at `at` of `laid`, or with `block` all the words of the mark it is in.
pub fn around(at: At, laid: &Laid, block: bool) -> Option<Selected> {
    let drawn = *rows(laid).concat().get(at.mark)?;
    let set = set_of(&laid.marks[drawn].0)?;
    let bytes = match block {
        true => 0..set.text.len(),
        false => set.word(at.byte),
    };
    Some(Selected {
        from: At {
            byte: bytes.start,
            ..at
        },
        to: At {
            byte: bytes.end,
            ..at
        },
    })
}

/// Whether (`x`, `y`) of part `part`, laid out as `laid`, is on what is `selected`: on the
/// ground marked under its letters.
pub fn is_on(part: usize, laid: &Laid, selected: &Selected, (x, y): (f64, f64)) -> bool {
    let marked = [(*selected, selected_ink())];
    let read = rows(laid).concat().into_iter().enumerate();
    read.flat_map(|(at, drawn)| fills_of(&laid.marks[drawn].0, (part, at), &marked))
        .any(|(_, frame)| level(&frame, x, y) == Some(0.0))
}

/// The ink what is selected is marked with under its letters.
pub fn selected_ink() -> Ink {
    Ink {
        paint: Token::Primary.into(),
        opacity: TINT,
    }
}

/// The marks of part `part`, laid out as `laid`, with what is `selected` of it marked under
/// its letters.
pub fn marked(part: usize, laid: &Laid, selected: &Selected) -> Vec<(Mark, Frame)> {
    marked_with(part, laid, &[(*selected, selected_ink())])
}

/// The marks of part `part`, laid out as `laid`, with each of `marked` marked under its
/// letters in its ink, the first under the rest.
pub fn marked_with(part: usize, laid: &Laid, marked: &[(Selected, Ink)]) -> Vec<(Mark, Frame)> {
    let read = rows(laid).concat().into_iter().enumerate();
    let read: HashMap<usize, usize> = read.map(|(at, drawn)| (drawn, at)).collect();
    let mut marks = Vec::with_capacity(laid.marks.len());
    for (drawn, (mark, frame)) in laid.marks.iter().enumerate() {
        if let Some(at) = read.get(&drawn) {
            marks.extend(fills_of(mark, (part, *at), marked));
        }
        marks.push((mark.clone(), *frame));
    }
    marks
}

/// What is drawn under the letters of `mark`, which is mark `at` of part `part`, for what is
/// `marked` of it. This is asked for every mark on every redraw, so only one with something
/// marked is set.
fn fills_of(
    mark: &Mark,
    (part, at): (usize, usize),
    marked: &[(Selected, Ink)],
) -> Vec<(Mark, Frame)> {
    let length = text_of(mark).map_or(0, |text| text.len());
    let of_mark = |(selected, ink): &(Selected, Ink)| (selected.of_mark(part, at, length), *ink);
    let mut some = marked
        .iter()
        .map(of_mark)
        .filter(|(bytes, _)| !bytes.is_empty());
    let Some(first) = some.next() else {
        return Vec::new();
    };
    let Some(set) = set_of(mark) else {
        return Vec::new();
    };
    let clip = clip_of(mark);
    let mut fills = Vec::new();
    for (bytes, ink) in std::iter::once(first).chain(some) {
        let frames = set.frames(&bytes).into_iter();
        for frame in frames.filter_map(|frame| clipped(frame, clip)) {
            let radius = 0.0;
            fills.push((Mark::Fill { frame, radius, ink }, frame));
        }
    }
    fills
}

/// Where `mark`'s letters are drawn at all: letters scrolled out of a code block are marked no
/// more than they are drawn.
pub(super) fn clip_of(mark: &Mark) -> Option<Frame> {
    match mark {
        Mark::Words(words) | Mark::PageWords(words) => words.clip,
        _ => None,
    }
}

/// The part of `frame` inside `clip`, or all of it with none; nothing when none of it is.
fn clipped(frame: Frame, clip: Option<Frame>) -> Option<Frame> {
    let Some(clip) = clip else {
        return Some(frame);
    };
    let left = frame.x.max(clip.x);
    let right = (frame.x + frame.width).min(clip.x + clip.width);
    let top = frame.y.max(clip.y);
    let bottom = (frame.y + frame.height).min(clip.y + clip.height);
    (left < right && top < bottom).then_some(Frame {
        x: left,
        y: top,
        width: right - left,
        height: bottom - top,
    })
}

/// The words of each of `laid`'s marks of words, in the order they are read: a place's `mark`
/// is its place in this list, and its `byte` a byte of these words.
pub fn read_words(laid: &Laid) -> Vec<String> {
    rows(laid)
        .concat()
        .into_iter()
        .filter_map(|drawn| text_of(&laid.marks[drawn].0))
        .collect()
}

/// Where the first letters `selected` of part `part`, laid out as `laid`, are drawn, from the
/// part's corner: the room they take on their first line.
pub fn frame_of(part: usize, laid: &Laid, selected: &Selected) -> Option<Frame> {
    let read = rows(laid).concat();
    read.iter().enumerate().find_map(|(at, drawn)| {
        let mark = &laid.marks[*drawn].0;
        let bytes = selected.of_mark(part, at, text_of(mark)?.len());
        if bytes.is_empty() {
            return None;
        }
        set_of(mark)?.frames(&bytes).into_iter().next()
    })
}

/// `part` as it was written.
pub(super) fn written(part: &Part) -> String {
    match part {
        Part::You { text, .. } | Part::Said { text } => text.clone(),
        Part::Did { steps } => steps.join("\n"),
        Part::Agents { agents } => agents
            .iter()
            .map(|sub| sub.title.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

/// The letters `selected` of part `at` laid out as `laid`, a line for each row of them with a
/// space between the row's marks, and whether they are every letter of the part.
fn taken(at: usize, laid: &Laid, selected: &Selected) -> (Vec<String>, bool) {
    let (mut mark, mut whole) = (0, true);
    let mut lines = Vec::new();
    for row in rows(laid) {
        let line: Vec<String> = row
            .iter()
            .filter_map(|drawn| {
                let text = text_of(&laid.marks[*drawn].0)?;
                // The places are those of the layout the selection was made in: where the
                // words have changed since and one falls inside a letter, none are taken.
                let selected = selected.of_mark(at, mark, text.len());
                let words = text.get(selected).unwrap_or_default();
                whole &= words.len() == text.len();
                mark += 1;
                (!words.is_empty()).then(|| words.to_owned())
            })
            .collect();
        if !line.is_empty() {
            lines.push(line.join(" "));
        }
    }
    (lines, whole && mark > 0)
}

/// What is `selected` of part `at`, which is `part` and is laid out by `lay` if it has to be:
/// as written when all of it is selected, else the letters selected, a line a row.
fn copied_of(at: usize, part: &Part, selected: &Selected, lay: &mut dyn FnMut() -> Laid) -> String {
    let (first, last) = selected.ends();
    if first <= At::start_of(at) && At::end_of(at) <= last {
        return written(part);
    }
    match taken(at, &lay(), selected) {
        (_, true) => written(part),
        (lines, false) => lines.join("\n"),
    }
}

/// The answer the agent gave in the turn that part `at` of `parts` ends: what it said since the
/// person last said something, as written, one blank line between, without its steps.
pub fn answer(parts: &[Part], at: usize) -> String {
    let end = (at + 1).min(parts.len());
    let begins = parts[..end]
        .iter()
        .rposition(|part| matches!(part, Part::You { .. }))
        .map_or(0, |you| you + 1);
    let said: Vec<&str> = parts[begins..end]
        .iter()
        .filter_map(|part| match part {
            Part::Said { text } => Some(text.trim_matches(['\n', '\r'])),
            _ => None,
        })
        .collect();
    said.join("\n\n")
}

/// What is `selected` of `parts`, as words: the parts a blank line apart. `lay` lays out the
/// part it is asked for, which is one the selection begins or ends in.
pub fn copied(parts: &[Part], selected: &Selected, lay: &mut dyn FnMut(usize) -> Laid) -> String {
    let (first, last) = selected.ends();
    let through = last.part.min(parts.len().saturating_sub(1));
    let mut copied: Vec<String> = Vec::new();
    for at in first.part..=through {
        let Some(part) = parts.get(at) else { break };
        let words = copied_of(at, part, selected, &mut || lay(at));
        if !words.is_empty() {
            copied.push(words);
        }
    }
    copied.join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::conversation::layout::{lay_out, Opened};
    use crate::text::typeset::measure;
    use crate::Relock;
    use std::cell::Cell;

    thread_local! {
        /// How many texts this thread set to find the places between their letters.
        pub(super) static SHAPED: Cell<usize> = const { Cell::new(0) };
    }

    fn laid(part: &Part) -> Laid {
        lay_out(part, &Opened::plainly(true), 600.0, "en", &mut measure)
    }

    fn said(text: &str) -> Part {
        Part::Said {
            text: text.to_owned(),
        }
    }

    /// The place at the start of `word` in `part`.
    fn place_of(at: usize, part: &Part, word: &str) -> At {
        let laid = laid(part);
        for (mark, drawn) in rows(&laid).concat().into_iter().enumerate() {
            let set = set_of(&laid.marks[drawn].0).expect("words");
            if let Some(byte) = set.text.find(word) {
                return At {
                    part: at,
                    mark,
                    byte,
                };
            }
        }
        panic!("no {word} in the part");
    }

    #[test]
    fn a_selection_made_before_the_words_changed_is_not_cut_inside_a_letter() {
        // Made in "abcdef", from its second letter to its fourth; the part now says other
        // words, where those places fall inside letters of more than one byte.
        let selected = Selected {
            from: At {
                part: 0,
                mark: 0,
                byte: 1,
            },
            to: At {
                part: 0,
                mark: 0,
                byte: 3,
            },
        };
        let parts = [said("ééé")];
        let mut lay = |at: usize| laid(&parts[at]);
        assert_eq!(copied(&parts, &selected, &mut lay), "");
        // On the places between its letters, they are taken as ever.
        let parts = [said("abcdef")];
        let mut lay = |at: usize| laid(&parts[at]);
        assert_eq!(copied(&parts, &selected, &mut lay), "bc");
    }

    #[test]
    fn words_are_in_the_order_they_are_read_not_the_order_they_are_drawn() {
        let parts = [said(
            "1. Open the file\n2. Change it\n\n| File | Holds |\n|---|---|\n| main.rs | The loop |",
        )];
        let mut lay = |at: usize| laid(&parts[at]);
        // From inside the first item to the table's last cell: each number before its item,
        // and a table's row across.
        let selected = Selected {
            from: place_of(0, &parts[0], "the file"),
            to: At::end_of(0),
        };
        assert_eq!(
            copied(&parts, &selected, &mut lay),
            "the file\n2. Change it\nFile Holds\nmain.rs The loop"
        );
        // The first item's number is before where the selection begins, so it is not marked.
        let laid = laid(&parts[0]);
        let fills = marked(0, &laid, &selected)
            .iter()
            .filter(|(mark, _)| matches!(mark, Mark::Fill { ink, .. } if ink.opacity == TINT))
            .count();
        let words = rows(&laid).concat().len();
        assert_eq!(fills, words - 1);
    }

    #[test]
    fn a_point_is_on_the_place_between_the_letters_nearest_it() {
        let part = said("Sort the receipts\n\nThen file them");
        let laid = laid(&part);
        let then = place_of(0, &part, "Then");
        let (_, frame) = &laid.marks[rows(&laid).concat()[then.mark]];
        // Left of the second paragraph, level with it: its start. Right of it: its end.
        let left = place_at(0, &laid, frame.x - 50.0, frame.y + 2.0).expect("a place");
        assert_eq!(left, then);
        let right = place_at(0, &laid, frame.x + 5000.0, frame.y + 2.0).expect("a place");
        assert_eq!(right.mark, then.mark);
        assert_eq!(right.byte, "Then file them".len());
        // Above everything is the first place, under everything the last.
        assert_eq!(place_at(0, &laid, 300.0, -40.0).map(|at| at.byte), Some(0));
        let under = place_at(0, &laid, 0.0, 4000.0).expect("a place");
        assert_eq!(under, right);
        // A part with no words has no place.
        let none = Laid {
            marks: Vec::new(),
            links: Vec::new(),
            steps: Vec::new(),
            codes: Vec::new(),
            answer: None,
            files: Vec::new(),
            verdict: None,
            waits: false,
            height: 0.0,
        };
        assert_eq!(place_at(0, &none, 0.0, 0.0), None);
    }

    #[test]
    fn what_is_selected_is_marked_under_its_letters_line_by_line() {
        let part = said("Sort the receipts\n\nThen file them");
        let laid = laid(&part);
        let selected = Selected {
            from: place_of(0, &part, "the receipts"),
            to: place_of(0, &part, "file"),
        };
        let marks = marked(0, &laid, &selected);
        let fills: Vec<(usize, &Frame)> = marks
            .iter()
            .enumerate()
            .filter_map(|(at, (mark, frame))| {
                matches!(mark, Mark::Fill { .. }).then_some((at, frame))
            })
            .collect();
        // A fill for each paragraph, each just before the words it is under.
        assert_eq!(fills.len(), 2);
        for (at, frame) in &fills {
            assert!(matches!(marks[at + 1].0, Mark::PageWords(_)));
            assert_eq!(frame.height, 24.0);
            assert!(frame.width > 0.0);
        }
        // The first starts inside its line, the second at its line's start.
        assert!(fills[0].1.x > fills[1].1.x);
        // Selected the other way round, it is the same; nothing selected marks nothing.
        let back = Selected {
            from: selected.to,
            to: selected.from,
        };
        assert_eq!(marked(0, &laid, &back), marks);
        let nothing = Selected {
            from: selected.from,
            to: selected.from,
        };
        assert_eq!(marked(0, &laid, &nothing), laid.marks);
    }

    #[test]
    fn what_is_found_or_selected_sets_only_the_words_it_marks_and_once() {
        let _alone = crate::text::typeface::ALONE.relock();
        let paragraphs: Vec<String> = (0..60).map(|at| format!("Paragraph {at} of it")).collect();
        let part = said(&paragraphs.join("\n\n"));
        let laid = laid(&part);
        let shaped = |work: &dyn Fn()| {
            SHAPED.set(0);
            work();
            SHAPED.get()
        };
        assert_eq!(
            shaped(&|| drop(read_words(&laid))),
            0,
            "the words to look in"
        );
        let from = place_of(0, &part, "Paragraph 30");
        let byte = "Paragraph".len();
        let found = Selected {
            from,
            to: At { byte, ..from },
        };
        STOPS.with_borrow_mut(|kept| *kept = Kept::new(KEPT_STOPS));
        let draw = || drop(marked(0, &laid, &found));
        assert_eq!(shaped(&draw), 1, "the one paragraph that has the match");
        assert_eq!(shaped(&draw), 0, "drawn again as it was");
        let seek = || assert!(frame_of(0, &laid, &found).is_some());
        assert_eq!(shaped(&seek), 0, "where it is, to scroll to it");
    }

    #[test]
    fn a_double_press_takes_the_word_and_a_triple_one_its_block() {
        let part = said("Sort the receipts\n\nThen file them");
        let laid = laid(&part);
        let inside = At {
            byte: 6,
            ..place_of(0, &part, "Sort")
        };
        let word = around(inside, &laid, false).expect("a word");
        assert_eq!((word.from.byte, word.to.byte), (5, 8));
        let block = around(inside, &laid, true).expect("a block");
        assert_eq!(
            (block.from.byte, block.to.byte),
            (0, "Sort the receipts".len())
        );
    }

    #[test]
    fn an_answer_is_what_the_agent_said_in_its_turn_without_its_steps() {
        let parts = [
            Part::You {
                text: "Fix it".to_owned(),
                pictures: Vec::new(),
            },
            said("Looking.\n\n"),
            Part::Did {
                steps: vec!["Read main.rs".to_owned()],
            },
            said("Fixed **it**."),
            Part::You {
                text: "Thanks".to_owned(),
                pictures: Vec::new(),
            },
            said("Any time."),
        ];
        assert_eq!(answer(&parts, 3), "Looking.\n\nFixed **it**.");
        assert_eq!(answer(&parts, 5), "Any time.");
    }

    #[test]
    fn a_part_is_copied_as_written_when_whole_and_as_drawn_in_part() {
        let parts = [
            Part::You {
                text: "Why three times?".to_owned(),
                pictures: Vec::new(),
            },
            Part::Did {
                steps: vec!["Read main.rs".to_owned(), "Run the program".to_owned()],
            },
            said("It **loops** three times.\n\n- one\n- two"),
        ];
        let mut lay = |at: usize| laid(&parts[at]);
        // From inside what was asked to inside what was said: the ends as drawn, the part
        // between as written.
        let selected = Selected {
            from: place_of(0, &parts[0], "three"),
            to: place_of(2, &parts[2], "three"),
        };
        assert_eq!(
            copied(&parts, &selected, &mut lay),
            "three times?\n\nRead main.rs\nRun the program\n\nIt loops "
        );
        // All of it: every part as written, Markdown and all.
        let all = Selected {
            from: At::start_of(0),
            to: At::end_of(2),
        };
        assert_eq!(
            copied(&parts, &all, &mut lay),
            "Why three times?\n\nRead main.rs\nRun the program\n\nIt **loops** three times.\n\n- one\n- two"
        );
        // Every letter of a part selected by hand is the part whole.
        let by_hand = Selected {
            from: place_of(0, &parts[0], "Why"),
            to: At {
                byte: "Why three times?".len(),
                ..place_of(0, &parts[0], "Why")
            },
        };
        assert_eq!(copied(&parts, &by_hand, &mut lay), "Why three times?");
        // Nothing selected copies nothing.
        let nothing = Selected {
            from: selected.from,
            to: selected.from,
        };
        assert_eq!(copied(&parts, &nothing, &mut lay), "");
    }
}
