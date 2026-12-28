//! A text file that is not a page or a table, shown as is. Monospace 12 px on 16 px lines,
//! inset 16 px, on the panel background. A source file's lines don't wrap and the view scrolls
//! both ways. A file of writing (`source_wraps`: `.txt`) wraps its long lines to the view: the
//! core says where each row ends (`row_spans`), and a row is a line to everything here. The
//! text can be selected and copied.
//!
//! Where the core says the file can be typed in (`source_takes_changes`, ADR-0015), a press
//! places a caret and the view is a plain text editor: typing, Return (which keeps the line's
//! indentation), Tab, Delete, the arrow keys alone or with ⇧, ⌥ and ⌘, cut, copy and paste, and
//! ⌘Z and ⇧⌘Z. Each change replaces only its own bytes of the file and is written at once by
//! the core, so tabs and line breaks stay as the file has them. The line typed in keeps its
//! colours where its text did not change, until the highlighter has coloured the file again.
//!
//! Syntax colouring comes from the core's highlighter (`highlight::colour`), run on a thread of
//! its own so a long file never holds the window still, in the theme's look and each colour moved
//! to read on the view's ground, as a code block's are (`highlight::Palette`); the text is plain
//! until it is coloured, and coloured again in another theme. The core shapes each line and
//! `kit::text` draws it; hit testing and selection use the same shaped lines.

use super::drag_edge::{DragEdge, DragSelects, Room, drag};
use super::kept_scroll::KeptScroll;
use super::{Ask, Screen, on_bubble, on_bubble_over};
use crate::script::probe::Probe;
use gpui::{
    App, Bounds, Context, CursorStyle, EventEmitter, FocusHandle, Hitbox, HitboxBehavior, Hsla,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, Rgba, ScrollDelta, ScrollEvent, Styled,
    Task, Window, canvas, point, px,
};
use kit::controls::edit::{TAKES_WORD, next_grapheme, next_word, previous_grapheme, previous_word};
use kit::controls::input;
use kit::controls::placed;
use kit::core::{contains, frame, text};
use kit::draw::fill;
use kit::lists::scroll::Scroller;
use kit::motion::now;
use kit::nr::*;
use kit::platform::{read_clipboard, write_clipboard};
use kit::text::{Run, SetLine, Setting, draw_set_lines, set};
use kit::text_menu::{self, Takes};
use kit::theme::{Face, Token, color, mixed, stated};
use northroom_core::highlight::{self, Look, Palette};
use northroom_core::source::{
    expand_tabs, file_at, indent_at, line_of, line_spans, row_spans, shown_at, tab_at,
    with_line_breaks_of,
};
use northroom_core::splice::Splice;
use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;
use std::time::Duration;

/// Monospace 12 px on 16 px lines, inset 16 px.
const SIZE: f32 = 12.0;
pub(super) const LINE: f32 = 16.0;
pub(super) const INSET: f32 = 16.0;

/// The caret's width, and how long it shows and hides, as a text field's.
const CARET: f32 = 1.5;
const BLINK: Duration = Duration::from_millis(530);

/// The fewest columns a wrapped row holds, however narrow the view.
pub(super) const COLUMNS_MIN: usize = 20;

pub(super) fn face() -> Face {
    Face::mono(SIZE)
}

fn tab_spaces() -> usize {
    nr_source_tab_spaces() as usize
}

/// A run of one line in one colour and style; `color` of `None` is the theme foreground.
#[derive(Clone)]
struct Piece {
    text: String,
    color: Option<Hsla>,
    bold: bool,
    underline: bool,
    strike: bool,
}

impl Piece {
    /// This piece saying `text` instead. Not a clone given another text: a file that is not
    /// coloured is one piece, whose every line would copy the whole file.
    fn saying(&self, text: String) -> Self {
        Self {
            text,
            color: self.color,
            bold: self.bold,
            underline: self.underline,
            strike: self.strike,
        }
    }
}

/// A source line: its text with tabs expanded, and its pieces.
#[derive(Clone, Default)]
pub(super) struct Line {
    text: String,
    pieces: Vec<Piece>,
    /// The last shaped line and the foreground it used. A line's text never changes (new text
    /// makes new lines), so it is shaped again only when the theme foreground changes.
    setting: RefCell<Option<(Hsla, Rc<Set>)>>,
}

/// A line's runs and the shaped line; `None` when the line is empty.
pub(super) type Set = (Vec<Run>, Option<SetLine>);

impl Line {
    /// A line of `text` in the theme foreground.
    pub(super) fn plain(text: String) -> Self {
        let pieces = if text.is_empty() {
            Vec::new()
        } else {
            Source::plain(&text)
        };
        Self {
            text,
            pieces,
            setting: RefCell::default(),
        }
    }

    /// This line saying `text` instead, after a change inside it: the pieces before and after
    /// what changed keep their colours, and what is new takes the colour of the piece before it.
    fn restyled(&self, text: String) -> Self {
        let old = &self.text;
        let prefix: usize = old
            .chars()
            .zip(text.chars())
            .take_while(|(was, now)| was == now)
            .map(|(was, _)| was.len_utf8())
            .sum();
        let suffix: usize = old[prefix..]
            .chars()
            .rev()
            .zip(text[prefix..].chars().rev())
            .take_while(|(was, now)| was == now)
            .map(|(was, _)| was.len_utf8())
            .sum();
        let (tail_from, new) = (old.len() - suffix, &text[prefix..text.len() - suffix]);
        let (mut pieces, mut tail) = (Vec::new(), Vec::new());
        let mut start = 0;
        for piece in &self.pieces {
            let end = start + piece.text.len();
            let part = |from: usize, to: usize| {
                piece.saying(piece.text[from - start..to - start].to_owned())
            };
            if start < prefix {
                pieces.push(part(start, end.min(prefix)));
            }
            if end > tail_from {
                tail.push(part(start.max(tail_from), end));
            }
            start = end;
        }
        match pieces.last_mut() {
            Some(last) => last.text.push_str(new),
            None if !new.is_empty() => pieces.extend(Source::plain(new)),
            None => {}
        }
        pieces.extend(tail);
        Self {
            text,
            pieces,
            setting: RefCell::default(),
        }
    }

    /// The pieces as kit runs, each in its colour (the theme foreground if it has none) and
    /// style.
    fn runs(&self, foreground: Hsla) -> Vec<Run> {
        self.pieces
            .iter()
            .map(|piece| {
                let ink = piece.color.unwrap_or(foreground);
                Run {
                    text: piece.text.clone(),
                    face: face_of(piece),
                    color: ink,
                    underline: piece.underline.then_some(ink),
                    strike: piece.strike,
                    code: false,
                    space: 0.0,
                    tracking: 0.0,
                }
            })
            .collect()
    }

    /// The line shaped by the core on one line; `None` when empty. Cached per foreground.
    pub(super) fn set(&self, foreground: Hsla) -> Rc<Set> {
        let mut setting = self.setting.borrow_mut();
        if let Some((ink, kept)) = setting.as_ref()
            && *ink == foreground
        {
            return Rc::clone(kept);
        }
        let runs = self.runs(foreground);
        let line = set(&runs, f32::INFINITY, false).into_iter().next();
        let kept = Rc::new((runs, line));
        *setting = Some((foreground, Rc::clone(&kept)));
        kept
    }
}

/// The caret stops on a shaped line: each byte offset where a glyph starts, plus the end, with
/// its x offset from the line start.
pub(super) fn places(line: &Line, set: Option<&SetLine>) -> Vec<(usize, f32)> {
    let Some(set) = set else {
        return vec![(0, 0.0)];
    };
    let mut starts = Vec::with_capacity(line.pieces.len());
    let mut at = 0;
    for piece in &line.pieces {
        starts.push(at);
        at += piece.text.len();
    }
    set.pieces
        .iter()
        .flat_map(|piece| {
            piece
                .glyphs
                .iter()
                .map(|glyph| (starts[piece.run] + glyph.start, piece.x + glyph.x as f32))
        })
        .chain([(line.text.len(), set.width)])
        .collect()
}

/// The x of the caret before byte `at`: before the first glyph at or after it.
pub(super) fn x_of(places: &[(usize, f32)], at: usize) -> f32 {
    places
        .iter()
        .find(|(start, _)| *start >= at)
        .map_or(0.0, |(_, x)| *x)
}

/// The x span the selection `start..end` covers on line `index` (shaped as `set`), if any. A
/// line the selection runs past is covered one space beyond its end.
fn selected_span(
    line: &Line,
    index: usize,
    set: Option<&SetLine>,
    (start, end): (Spot, Spot),
    space: f32,
) -> Option<(f32, f32)> {
    if start == end || !(start.line..=end.line).contains(&index) {
        return None;
    }
    let places = places(line, set);
    let from = if index == start.line {
        x_of(&places, start.at)
    } else {
        0.0
    };
    let to = if index == end.line {
        x_of(&places, end.at)
    } else {
        x_of(&places, line.text.len()) + space
    };
    Some((from, to))
}

/// The word around byte `at` of `words`: the letters, digits and underscores on either side of
/// it.
pub(super) fn word_around(words: &str, at: usize) -> Range<usize> {
    let word = |character: char| character.is_alphanumeric() || character == '_';
    let start = words[..at]
        .char_indices()
        .rev()
        .take_while(|(_, character)| word(*character))
        .last()
        .map_or(at, |(index, _)| index);
    let end = words[at..]
        .char_indices()
        .find(|(_, character)| !word(*character))
        .map_or(words.len(), |(index, _)| at + index);
    start..end
}

/// The word of a line's `words` that x `at` is on, with the line's caret stops as `places`:
/// `None` beside the words, and on a sign or a blank.
pub(super) fn word_under(places: &[(usize, f32)], words: &str, at: f32) -> Option<Range<usize>> {
    let (last, _) = places.split_last()?;
    let after = places.iter().position(|(_, x)| *x > at)?;
    let (letter, _) = places[after.checked_sub(1)?];
    let on_word = word_around(words, letter);
    (at < last.1 && on_word.contains(&letter)).then_some(on_word)
}

/// A step of the caret.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Go {
    Left,
    Right,
    WordLeft,
    WordRight,
    LineStart,
    LineEnd,
    Start,
    End,
    Up,
    Down,
}

/// A position in the text: a line and a byte offset in it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
struct Spot {
    line: usize,
    at: usize,
}

pub struct Source {
    frame: Bounds<Pixels>,
    focus: FocusHandle,
    /// The text as the core last gave it.
    shown: Option<String>,
    lines: Vec<Line>,
    /// The width of the widest shaped line.
    widest: f32,
    down: Scroller,
    /// Where the tab left the text, and where it is now (`kept_scroll`).
    kept: KeptScroll,
    across: Scroller,
    /// Where the selection started and where it ends now.
    anchor: Spot,
    head: Spot,
    selecting: bool,
    edge: DragEdge,
    /// The pending colouring for the shown text.
    _colouring: Option<Task<()>>,
    /// What the text was last coloured in, which another theme changes.
    coloured_in: Option<Palette>,
    /// Each line's bytes in the shown text, without its line break; each row's when long lines
    /// wrap.
    spans: Vec<Range<usize>>,
    /// Whether long lines wrap to the view, and the columns a row then holds.
    wraps: bool,
    columns: usize,
    /// Whether the core lets the text be typed in.
    takes_changes: bool,
    /// The column the caret keeps to while it moves up and down.
    column: Option<usize>,
    caret_shown: bool,
    blink_epoch: usize,
}

impl Source {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut source = Self {
            frame: Bounds::default(),
            focus: cx.focus_handle(),
            shown: None,
            lines: Vec::new(),
            widest: 0.0,
            down: Scroller::default(),
            kept: KeptScroll::opened(),
            across: Scroller::default(),
            anchor: Spot::default(),
            head: Spot::default(),
            selecting: false,
            edge: DragEdge::default(),
            _colouring: None,
            coloured_in: None,
            spans: std::iter::once(0..0).collect(),
            wraps: false,
            columns: usize::MAX,
            takes_changes: false,
            column: None,
            caret_shown: false,
            blink_epoch: 0,
        };
        cx.on_focus(&source.focus, window, |source, _, cx| {
            source.start_blinking(cx)
        })
        .detach();
        cx.on_blur(&source.focus, window, |source, _, cx| {
            source.blink_epoch += 1;
            source.caret_shown = false;
            cx.notify();
        })
        .detach();
        source.reload(window, cx);
        source
    }

    /// `pieces` (the whole text) split into lines, with tabs set out to stops every `tab`
    /// columns and no line break left in a line.
    fn lines_of(pieces: Vec<Piece>, tab: usize) -> Vec<Line> {
        let mut lines = vec![Line::default()];
        for piece in pieces {
            Self::add_piece(&mut lines, &piece, tab);
        }
        // A carriage return before a line feed is part of the line break.
        let broken = lines.len() - 1;
        for line in &mut lines[..broken] {
            Self::drop_return(line);
        }
        lines
    }

    /// Adds `piece` to the end of `lines`: each line break in it starts a line, and its tabs
    /// are set out from where the line has got to.
    fn add_piece(lines: &mut Vec<Line>, piece: &Piece, tab: usize) {
        for (index, part) in piece.text.split('\n').enumerate() {
            if index > 0 {
                lines.push(Line::default());
            }
            if part.is_empty() {
                continue;
            }
            let line = lines.last_mut().expect("one line at least");
            let set = expand_tabs(part, line.text.chars().count(), tab);
            line.text.push_str(&set);
            line.pieces.push(piece.saying(set));
        }
    }

    /// Takes the carriage return off the end of `line`, and the piece it leaves empty.
    fn drop_return(line: &mut Line) {
        if line.text.ends_with('\r') {
            line.text.pop();
            if let Some(last) = line.pieces.last_mut() {
                last.text.pop();
            }
            line.pieces.retain(|piece| !piece.text.is_empty());
        }
    }

    /// The columns of text the view is wide enough for.
    fn columns_shown(&self) -> usize {
        let advance = kit::text::width(" ", face());
        let room = f32::from(self.frame.size.width) - 2.0 * INSET;
        ((room / advance).floor() as usize).max(COLUMNS_MIN)
    }

    /// Each line of `text` as it is shown: its rows when long lines wrap.
    fn spans_of(&self, text: &str) -> Vec<Range<usize>> {
        if self.wraps {
            row_spans(text, self.columns, tab_spaces())
        } else {
            line_spans(text)
        }
    }

    /// Shows `pieces`, which are the shown text in colours. Pieces that do not say what the
    /// text says line for line are not used, and the text shows plain.
    fn show(&mut self, pieces: Vec<Piece>) {
        let tab = tab_spaces();
        let text = self.shown.as_deref().unwrap_or("");
        let spans = self.spans_of(text);
        let set = |span: &Range<usize>| expand_tabs(&text[span.clone()], 0, tab);
        let mut lines = Self::lines_of(pieces, tab);
        let faithful = lines.len() == spans.len()
            && lines
                .iter()
                .zip(&spans)
                .all(|(line, span)| line.text == set(span));
        if !faithful {
            lines = spans.iter().map(|span| Line::plain(set(span))).collect();
        }
        let advance = kit::text::width(" ", face());
        self.widest = lines
            .iter()
            .map(|line| line.text.chars().count() as f32 * advance)
            .fold(0.0, f32::max);
        self.lines = lines;
        self.spans = spans;
        let end = self.end();
        self.anchor = self.anchor.min(end);
        self.head = self.head.min(end);
    }

    fn plain(text: &str) -> Vec<Piece> {
        vec![Piece {
            text: text.to_owned(),
            color: None,
            bold: false,
            underline: false,
            strike: false,
        }]
    }

    /// The core's coloured runs, each colour moved to read on `palette`'s ground.
    fn coloured(runs: &[highlight::Run], palette: Palette) -> Vec<Piece> {
        let shown = |color: highlight::Rgba| {
            let [r, g, b] = highlight::on_ground(color, palette.ground);
            let channel = |value: u8| f32::from(value) / 255.0;
            kit::display::shown(Rgba {
                r: channel(r),
                g: channel(g),
                b: channel(b),
                a: 1.0,
            })
        };
        runs.iter()
            .map(|run| Piece {
                text: run.text.clone(),
                color: run.color.map(shown),
                bold: run.bold,
                underline: run.underline,
                strike: run.strikethrough,
            })
            .collect()
    }

    /// How the text is coloured in the theme in effect: its look, on the view's ground (the
    /// panel's, over the window's where a skin's picture shows through it).
    fn palette() -> Palette {
        let look = if nr_appearance_is_dark() {
            Look::Dark
        } else {
            Look::Light
        };
        let (sheet, under) = (stated(Token::PanelSheet), stated(Token::Background));
        let over = |top: f32, bottom: f32| {
            ((top * sheet.a + bottom * (1.0 - sheet.a)) * 255.0).round() as u8
        };
        Palette {
            look,
            ground: [
                over(sheet.r, under.r),
                over(sheet.g, under.g),
                over(sheet.b, under.b),
            ],
        }
    }

    /// Colours `shown` on a thread of its own; the colours replace the plain text once made,
    /// while it is still what is shown.
    fn colour(&mut self, shown: String, cx: &mut Context<Self>) {
        let named = text(&nr_opened_syntax_language());
        let palette = Self::palette();
        self.coloured_in = Some(palette);
        let Some(language) = highlight::language(&named) else {
            self._colouring = None;
            return;
        };
        let code = shown.clone();
        let made = cx
            .background_executor()
            .spawn(async move { highlight::colour(&code, language, palette.look) });
        self._colouring = Some(cx.spawn(async move |source, cx| {
            let Some(runs) = made.await else {
                return;
            };
            let _ = source.update(cx, |source, cx| {
                if source.shown.as_deref() != Some(shown.as_str()) {
                    return;
                }
                source.show(Self::coloured(&runs, palette));
                cx.notify();
            });
        }));
    }

    /// Colours the text again when the theme in effect colours it otherwise than it was.
    fn recolour(&mut self, cx: &mut Context<Self>) {
        let (Some(was), Some(shown)) = (self.coloured_in, self.shown.clone()) else {
            return;
        };
        if was != Self::palette() {
            self.colour(shown, cx);
        }
    }

    fn end(&self) -> Spot {
        let line = self.lines.len().saturating_sub(1);
        Spot {
            line,
            at: self.lines.get(line).map_or(0, |line| line.text.len()),
        }
    }

    /// The text origin in the window at the current scroll.
    fn origin(&self) -> Point<Pixels> {
        point(
            self.frame.origin.x + px(INSET - self.across.offset()),
            self.frame.origin.y + px(INSET - self.down.offset()),
        )
    }

    /// The text position nearest `at`.
    fn spot_at(&self, at: Point<Pixels>) -> Spot {
        let origin = self.origin();
        let row = (f32::from(at.y - origin.y) / LINE).floor();
        if row < 0.0 {
            return Spot::default();
        }
        if row as usize >= self.lines.len() {
            return self.end();
        }
        let line = row as usize;
        let kept = self.lines[line].set(color(Token::Foreground));
        let x = f32::from(at.x - origin.x);
        let at = places(&self.lines[line], kept.1.as_ref())
            .into_iter()
            .min_by(|one, other| (one.1 - x).abs().total_cmp(&(other.1 - x).abs()))
            .map_or(0, |(at, _)| at);
        Spot { line, at }
    }

    // MARK: Typing

    /// The byte of the file at `spot`.
    fn offset(&self, spot: Spot) -> usize {
        let text = self.shown.as_deref().unwrap_or("");
        let span = &self.spans[spot.line.min(self.spans.len() - 1)];
        span.start + file_at(&text[span.clone()], spot.at, tab_spaces())
    }

    /// Where byte `offset` of the file is shown.
    fn spot(&self, offset: usize) -> Spot {
        let text = self.shown.as_deref().unwrap_or("");
        let line = line_of(&self.spans, offset);
        let span = &self.spans[line];
        let at = offset.clamp(span.start, span.end) - span.start;
        Spot {
            line,
            at: shown_at(&text[span.clone()], at, tab_spaces()),
        }
    }

    /// The selection as bytes of the file.
    fn selected_range(&self) -> Range<usize> {
        let (start, end) = self.ordered();
        self.offset(start)..self.offset(end)
    }

    fn select(&mut self, range: Range<usize>) {
        self.anchor = self.spot(range.start);
        self.head = self.spot(range.end);
        self.column = None;
    }

    /// Shows the caret and starts it blinking, while the text can be typed in.
    fn start_blinking(&mut self, cx: &mut Context<Self>) {
        self.blink_epoch += 1;
        self.caret_shown = self.takes_changes;
        if !self.takes_changes {
            return;
        }
        let epoch = self.blink_epoch;
        cx.spawn(async move |source, cx| {
            loop {
                cx.background_executor().timer(BLINK).await;
                let going = source.update(cx, |source, cx| {
                    if source.blink_epoch != epoch {
                        return false;
                    }
                    source.caret_shown = !source.caret_shown;
                    cx.notify();
                    true
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    /// The x of the caret from the text's left edge.
    fn caret_x(&self) -> f32 {
        let line = &self.lines[self.head.line];
        let kept = line.set(color(Token::Foreground));
        x_of(&places(line, kept.1.as_ref()), self.head.at)
    }

    fn set_extents(&mut self) {
        self.down.set_extent(
            f32::from(self.frame.size.height),
            self.lines.len() as f32 * LINE + 2.0 * INSET,
        );
        self.across
            .set_extent(f32::from(self.frame.size.width), self.widest + 2.0 * INSET);
    }

    /// Scrolls just far enough to show the caret with the text's inset around it.
    fn reveal_caret(&mut self) {
        self.set_extents();
        let top = self.head.line as f32 * LINE;
        self.down.reveal(top, top + LINE + 2.0 * INSET);
        let x = self.caret_x();
        self.across.reveal(x, x + CARET + 2.0 * INSET);
    }

    /// Replaces bytes `range` of the file with `inserted`, leaving the caret after it.
    fn replace(&mut self, range: Range<usize>, inserted: &str, cx: &mut Context<Self>) {
        let Some(text) = self.shown.as_deref() else {
            return;
        };
        let splice = Splice {
            at: range.start,
            removed: text[range.clone()].to_owned(),
            inserted: inserted.to_owned(),
        };
        if splice.removed == splice.inserted {
            return;
        }
        let caret = range.start + inserted.len();
        if source_change(&splice, self.selected_range(), caret..caret) {
            self.made(&splice, caret..caret, cx);
        }
    }

    /// Shows a change the core made to the file, and selects `select`. Only the lines the
    /// change touched are set again.
    fn made(&mut self, splice: &Splice, select: Range<usize>, cx: &mut Context<Self>) {
        let Some(after) = self.shown.as_deref().and_then(|text| splice.applied(text)) else {
            return;
        };
        if self.wraps {
            // A change moves where every later row of its paragraph ends.
            self.shown = Some(after.clone());
            self.show(Self::plain(&after));
            self.select(select);
            self.reveal_caret();
            self.start_blinking(cx);
            cx.notify();
            return;
        }
        let tab = tab_spaces();
        let first = line_of(&self.spans, splice.at);
        let last_before = line_of(&self.spans, splice.at + splice.removed.len());
        let spans = line_spans(&after);
        let last_after = line_of(&spans, splice.at + splice.inserted.len());
        let set = |line: usize| expand_tabs(&after[spans[line].clone()], 0, tab);
        let lines: Vec<Line> = if first == last_before && first == last_after {
            vec![self.lines[first].restyled(set(first))]
        } else {
            (first..=last_after)
                .map(|line| Line::plain(set(line)))
                .collect()
        };
        let advance = kit::text::width(" ", face());
        for line in &lines {
            self.widest = self.widest.max(line.text.chars().count() as f32 * advance);
        }
        self.lines.splice(first..=last_before, lines);
        self.spans = spans;
        self.shown = Some(after.clone());
        self.select(select);
        self.reveal_caret();
        self.start_blinking(cx);
        self.colour(after, cx);
        cx.notify();
    }

    /// Types `typed` over the selection.
    fn type_text(&mut self, typed: &str, cx: &mut Context<Self>) {
        self.replace(self.selected_range(), typed, cx);
    }

    /// Return: the file's own line break, and the indentation of the line it leaves.
    fn break_line(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self.shown.as_deref() else {
            return;
        };
        let range = self.selected_range();
        let broken = format!(
            "{}{}",
            northroom_core::source::line_break(text),
            indent_at(text, range.start)
        );
        self.replace(range, &broken, cx);
    }

    fn type_tab(&mut self, cx: &mut Context<Self>) {
        let Some(text) = self.shown.as_deref() else {
            return;
        };
        let range = self.selected_range();
        let tab = tab_at(text, range.start, tab_spaces());
        self.replace(range, &tab, cx);
    }

    /// Deletes the selection, or with none what lies between the caret and one step `toward`.
    fn delete(&mut self, toward: Go, cx: &mut Context<Self>) {
        let mut range = self.selected_range();
        if range.is_empty() {
            let (caret, to) = (range.start, self.gone(toward));
            range = caret.min(to)..caret.max(to);
        }
        self.replace(range, "", cx);
    }

    fn cut(&mut self, cx: &mut Context<Self>) {
        if self.anchor != self.head {
            write_clipboard(&self.selected_text(), cx);
            self.type_text("", cx);
        }
    }

    /// Pastes the clipboard's text with the file's own line breaks.
    fn paste(&mut self, cx: &mut Context<Self>) {
        let (Some(pasted), Some(text)) = (read_clipboard(cx), self.shown.as_deref()) else {
            return;
        };
        let pasted = with_line_breaks_of(text, &pasted);
        self.type_text(&pasted, cx);
    }

    /// Takes the last change back (`again` false) or makes it again.
    fn take_back(&mut self, again: bool, cx: &mut Context<Self>) {
        let changed = if again { source_redo() } else { source_undo() };
        if let Some((splice, select)) = changed {
            self.made(&splice, select, cx);
        }
    }

    /// The byte of the file one step `toward` from the caret. A step across a line's end is
    /// over its whole line break.
    fn gone(&mut self, toward: Go) -> usize {
        let text = self.shown.as_deref().unwrap_or("");
        let head = self.offset(self.head);
        let line = self.head.line.min(self.spans.len() - 1);
        let span = self.spans[line].clone();
        let (words, at) = (&text[span.clone()], head - span.start);
        let before = |line: usize| line.checked_sub(1).map(|line| self.spans[line].end);
        let after = |line: usize| self.spans.get(line + 1).map(|span| span.start);
        let vertical = |target: Option<usize>, edge: usize, column: usize| {
            target.map_or(edge, |target| {
                let shown = &self.lines[target].text;
                let at = shown
                    .char_indices()
                    .nth(column)
                    .map_or(shown.len(), |(at, _)| at);
                self.offset(Spot { line: target, at })
            })
        };
        let column = self
            .column
            .unwrap_or_else(|| self.lines[line].text[..self.head.at].chars().count());
        let to = match toward {
            Go::Left if at > 0 => span.start + previous_grapheme(words, at),
            Go::WordLeft if at > 0 => span.start + previous_word(words, at),
            Go::Left | Go::WordLeft => before(line).unwrap_or(head),
            Go::Right if at < words.len() => span.start + next_grapheme(words, at),
            Go::WordRight if at < words.len() => span.start + next_word(words, at),
            Go::Right | Go::WordRight => after(line).unwrap_or(head),
            Go::LineStart => span.start,
            Go::LineEnd => span.end,
            Go::Start => 0,
            Go::End => text.len(),
            Go::Up => vertical(line.checked_sub(1), 0, column),
            Go::Down => vertical(
                (line + 1 < self.spans.len()).then_some(line + 1),
                text.len(),
                column,
            ),
        };
        self.column = matches!(toward, Go::Up | Go::Down).then_some(column);
        to
    }

    /// Moves the caret one step `toward`, or with `selecting` the end of the selection. A plain
    /// step left or right from a selection goes to that end of it.
    fn go(&mut self, toward: Go, selecting: bool, cx: &mut Context<Self>) {
        let (start, end) = self.ordered();
        let collapses = !selecting && start != end;
        let to = match toward {
            Go::Left if collapses => start,
            Go::Right if collapses => end,
            _ => {
                let to = self.gone(toward);
                self.spot(to)
            }
        };
        if collapses {
            self.column = None;
        }
        self.head = to;
        if !selecting {
            self.anchor = to;
        }
        self.reveal_caret();
        self.start_blinking(cx);
        cx.notify();
    }

    fn ordered(&self) -> (Spot, Spot) {
        (self.anchor.min(self.head), self.anchor.max(self.head))
    }

    fn selected_text(&self) -> String {
        let (start, end) = self.ordered();
        let mut out = String::new();
        for index in start.line..=end.line.min(self.lines.len().saturating_sub(1)) {
            let words = &self.lines[index].text;
            let from = if index == start.line { start.at } else { 0 };
            let to = if index == end.line {
                end.at
            } else {
                words.len()
            };
            out.push_str(&words[from.min(to)..to]);
            if index < end.line {
                out.push('\n');
            }
        }
        out
    }

    /// Selects the word or line around `spot`, for a double or triple click.
    fn select_around(&mut self, spot: Spot, clicks: usize) {
        let words = &self.lines[spot.line].text;
        if clicks >= 3 {
            self.anchor = Spot {
                line: spot.line,
                at: 0,
            };
            self.head = Spot {
                line: spot.line,
                at: words.len(),
            };
            return;
        }
        let word = word_around(words, spot.at);
        self.anchor = Spot {
            line: spot.line,
            at: word.start,
        };
        self.head = Spot {
            line: spot.line,
            at: word.end,
        };
    }

    // MARK: Pointer and keys

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let on_bar =
            event.button == MouseButton::Left && self.down.press(event.position, self.frame, now());
        if on_bar {
            cx.notify();
            return;
        }
        window.focus(&self.focus, cx);
        if event.button != MouseButton::Left {
            if event.button == MouseButton::Right {
                self.right_click(event.position, window, cx);
            }
            return;
        }
        // A press inside a tab's spaces lands on the nearer end of the tab.
        let spot = self.spot(self.offset(self.spot_at(event.position)));
        self.column = None;
        self.start_blinking(cx);
        if event.click_count > 1 {
            self.select_around(spot, event.click_count);
        } else {
            if !event.modifiers.shift {
                self.anchor = spot;
            }
            self.head = spot;
        }
        self.selecting = true;
        cx.notify();
    }

    /// A right click at window point `at` opens the text's menu. What is selected stays when the
    /// click is in it; else the word there is selected. Beside the words the caret goes there,
    /// where the file can be typed in.
    fn right_click(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let spot = self.spot(self.offset(self.spot_at(at)));
        let (from, to) = self.ordered();
        if from == to || !(from..=to).contains(&spot) {
            let takes_word = TAKES_WORD || !self.takes_changes;
            if let Some(word) = self.word_at(at).filter(|_| takes_word) {
                (self.anchor, self.head) = word;
            } else if self.takes_changes {
                (self.anchor, self.head) = (spot, spot);
            }
            self.column = None;
            self.start_blinking(cx);
            cx.notify();
        }
        let text = text_menu::Text {
            selected: self.anchor != self.head,
            takes: if self.takes_changes {
                Takes::Typed
            } else {
                Takes::Nothing
            },
            all: true,
            ..text_menu::Text::default()
        };
        text_menu::open(text, text_menu::On::text(at, None), window, cx);
    }

    /// The word window point `at` is on, from its start to its end.
    fn word_at(&self, at: Point<Pixels>) -> Option<(Spot, Spot)> {
        let within = at - self.origin();
        let line = (f32::from(within.y) / LINE).floor();
        let line = (line >= 0.0).then_some(line as usize)?;
        let shown = self.lines.get(line)?;
        let kept = shown.set(color(Token::Foreground));
        let places = places(shown, kept.1.as_ref());
        let word = word_under(&places, &shown.text, f32::from(within.x))?;
        let spot = |at| Spot { line, at };
        Some((spot(word.start), spot(word.end)))
    }

    fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        over: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = now();
        if self.down.is_held() {
            self.down.pointer(event.position, self.frame, now);
            cx.notify();
            return;
        }
        if self.selecting && event.pressed_button == Some(MouseButton::Left) {
            drag(self, event.position, window, cx);
            return;
        }
        if over && self.down.pointer(event.position, self.frame, now) {
            cx.notify();
        }
    }

    fn mouse_up(&mut self, cx: &mut Context<Self>) {
        self.selecting = false;
        self.edge.release();
        if self.down.release(now()) {
            cx.notify();
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let now = now();
        let mut moved = self.down.wheel(event, now);
        // Horizontal travel goes to the horizontal scroller as its own scroll axis.
        let across = ScrollEvent {
            delta: match event.delta {
                ScrollDelta::Lines(delta) => ScrollDelta::Lines(point(0.0, delta.x)),
                ScrollDelta::Pixels(delta) => ScrollDelta::Pixels(point(px(0.0), delta.x)),
            },
            ..event.clone()
        };
        moved |= self.across.wheel(&across, now);
        if moved {
            cx.notify();
        }
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        self.anchor = Spot::default();
        self.head = self.end();
        cx.notify();
    }

    fn copy(&self, cx: &mut Context<Self>) {
        if self.anchor != self.head {
            write_clipboard(&self.selected_text(), cx);
        }
    }

    /// A key that moves the caret, with ⌥ by words and with ⌘ to the ends.
    fn step_of(key: &str, platform: bool, alt: bool) -> Option<Go> {
        Some(match (key, platform, alt) {
            ("left", false, false) => Go::Left,
            ("right", false, false) => Go::Right,
            ("up", false, false) => Go::Up,
            ("down", false, false) => Go::Down,
            ("left", false, true) => Go::WordLeft,
            ("right", false, true) => Go::WordRight,
            ("left", true, false) | ("home", false, false) => Go::LineStart,
            ("right", true, false) | ("end", false, false) => Go::LineEnd,
            ("up" | "home", true, false) => Go::Start,
            ("down" | "end", true, false) => Go::End,
            _ => return None,
        })
    }

    /// A key that changes the text. False when `key` is none of them.
    fn edit_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        let keys = &kit::keys::editing(&event.keystroke);
        let held = keys.modifiers;
        if let Some(toward) = Self::step_of(&keys.key, held.platform, held.alt) {
            self.go(toward, held.shift, cx);
            return true;
        }
        match (keys.key.as_str(), held.platform, held.alt) {
            ("x", true, false) => self.cut(cx),
            ("v", true, false) => self.paste(cx),
            ("z", true, false) => self.take_back(held.shift, cx),
            ("backspace", false, false) => self.delete(Go::Left, cx),
            ("backspace", false, true) => self.delete(Go::WordLeft, cx),
            ("backspace", true, false) => self.delete(Go::LineStart, cx),
            ("delete", false, false) => self.delete(Go::Right, cx),
            ("delete", false, true) => self.delete(Go::WordRight, cx),
            ("enter", false, false) => self.break_line(cx),
            ("tab", false, false) if !held.shift => self.type_tab(cx),
            (_, false, _) => match keys.key_char.as_deref() {
                Some(typed) if !typed.is_empty() && !typed.chars().any(char::is_control) => {
                    self.type_text(typed, cx);
                }
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        if keys.modifiers.control {
            return;
        }
        let command = keys.modifiers.platform && !keys.modifiers.alt;
        let handled = match keys.key.as_str() {
            "a" if command => {
                self.select_all(cx);
                true
            }
            "c" if command => {
                self.copy(cx);
                self.anchor != self.head
            }
            _ => self.takes_changes && self.edit_key(event, cx),
        };
        if handled {
            cx.stop_propagation();
        }
    }

    // MARK: Edit menu

    fn menu_undo(&mut self, _: &input::Undo, _: &mut Window, cx: &mut Context<Self>) {
        if self.takes_changes {
            self.take_back(false, cx);
        }
    }

    fn menu_redo(&mut self, _: &input::Redo, _: &mut Window, cx: &mut Context<Self>) {
        if self.takes_changes {
            self.take_back(true, cx);
        }
    }

    fn menu_cut(&mut self, _: &input::Cut, _: &mut Window, cx: &mut Context<Self>) {
        if self.takes_changes {
            self.cut(cx);
        }
    }

    fn menu_copy(&mut self, _: &input::Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.copy(cx);
    }

    fn menu_paste(&mut self, _: &input::Paste, _: &mut Window, cx: &mut Context<Self>) {
        if self.takes_changes {
            self.paste(cx);
        }
    }

    fn menu_select_all(&mut self, _: &input::SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all(cx);
    }

    fn menu_delete(&mut self, _: &input::DeleteSelection, _: &mut Window, cx: &mut Context<Self>) {
        if self.takes_changes && self.anchor != self.head {
            self.type_text("", cx);
        }
    }

    // MARK: Drawing

    fn paint(&mut self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        self.recolour(cx);
        let now = now();
        let view = self.frame;
        fill(window, view, color(Token::PanelSheet));
        self.set_extents();
        if !self.lines.is_empty() {
            self.kept.follow(&mut self.down);
        }
        window.with_content_mask(Some(gpui::ContentMask { bounds: view }), |window| {
            self.paint_lines(window, cx);
            self.down.paint_bar(window, view, now);
            self.across.paint_bar_across(window, view, now);
        });
        if self.down.tick(now) | self.across.tick(now) {
            window.request_animation_frame();
        }
        window.set_cursor_style(CursorStyle::IBeam, hitbox);
        self.listen(hitbox, window, cx);
    }

    fn paint_lines(&self, window: &mut Window, cx: &mut App) {
        let caret = self.caret_shown && self.focus.is_focused(window);
        let origin = self.origin();
        let (top, bottom) = (
            self.frame.origin.y,
            self.frame.origin.y + self.frame.size.height,
        );
        let first = (f32::from(top - origin.y) / LINE).floor().max(0.0) as usize;
        let last =
            ((f32::from(bottom - origin.y) / LINE).ceil().max(0.0) as usize).min(self.lines.len());
        let foreground = color(Token::Foreground);
        let selection = mixed(Token::Primary, 0.25);
        let (start, end) = self.ordered();
        let space = kit::text::width(" ", face());
        let left = f32::from(origin.x);
        for index in first..last {
            let line = &self.lines[index];
            let line_top = f32::from(origin.y) + index as f32 * LINE;
            let kept = line.set(foreground);
            let (runs, set) = &*kept;
            if let Some((from, to)) = selected_span(line, index, set.as_ref(), (start, end), space)
            {
                fill(
                    window,
                    frame(left + from, line_top, to - from, LINE),
                    selection,
                );
            }
            if let Some(set) = set {
                draw_set_lines(
                    window,
                    cx,
                    runs,
                    std::slice::from_ref(set),
                    left,
                    line_top,
                    LINE,
                    face(),
                    Setting::Browser,
                    None,
                );
            }
            if caret && index == self.head.line {
                let x = x_of(&places(line, set.as_ref()), self.head.at);
                fill(window, frame(left + x, line_top, CARET, LINE), foreground);
            }
        }
    }

    /// Registers pointer handlers while the source is drawn: over the view, and anywhere in the
    /// window while one of its presses is held.
    fn listen(&self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity();
        let source = entity.clone();
        on_bubble_over(window, hitbox, move |event: &MouseDownEvent, window, cx| {
            source.update(cx, |source, cx| source.mouse_down(event, window, cx));
        });
        let (source, over) = (entity.clone(), hitbox.clone());
        on_bubble(window, move |event: &MouseMoveEvent, window, cx| {
            let hovered = over.is_hovered(window);
            source.update(cx, |source, cx| {
                source.mouse_move(event, hovered, window, cx)
            });
        });
        let source = entity.clone();
        on_bubble(window, move |event: &MouseUpEvent, _, cx| {
            if event.button == MouseButton::Left {
                source.update(cx, |source, cx| source.mouse_up(cx));
            }
        });
        let source = entity;
        on_bubble_over(window, hitbox, move |event: &ScrollEvent, _, cx| {
            source.update(cx, |source, cx| source.scroll(event, cx));
        });
    }
}

/// The monospace face for a piece's style. Bold is Geist Mono 700, matching AppKit's bold trait.
/// Geist Mono has no italic, so italic pieces stay upright, as AppKit leaves them.
fn face_of(piece: &Piece) -> Face {
    if piece.bold {
        Face {
            weight: 700.0,
            ..face()
        }
    } else {
        face()
    }
}

impl DragSelects for Source {
    fn room(&mut self) -> Option<Room<'_>> {
        Some(Room {
            shown: self.frame,
            down: &mut self.down,
            across: Some(&mut self.across),
            edge: &mut self.edge,
        })
    }

    fn select_to(&mut self, at: Point<Pixels>, _: &mut Window, cx: &mut Context<Self>) {
        self.head = self.spot(self.offset(self.spot_at(at)));
        cx.notify();
    }
}

impl EventEmitter<Ask> for Source {}

impl Screen for Source {
    /// Reads the open file from the core again. Changed text replaces what is shown, coloured if
    /// the core already has colours and plain until it does.
    fn reload(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let now = text(&nr_opened_text());
        if self.shown.as_deref() == Some(now.as_str()) {
            return;
        }
        self.shown = Some(now.clone());
        self.takes_changes = source_takes_changes();
        self.wraps = source_wraps();
        self.columns = self.columns_shown();
        self.show(Self::plain(&now));
        self.anchor = Spot::default();
        self.head = Spot::default();
        self.column = None;
        self.down = Scroller::default();
        self.across = Scroller::default();
        self.colour(now, cx);
        cx.notify();
    }

    fn place(&mut self, frame: Bounds<Pixels>, _: &NrWindowLayout, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            // A view of another width wraps its rows elsewhere; the selection stays on its text.
            let columns = self.columns_shown();
            if self.wraps && columns != self.columns {
                let selected = self.offset(self.anchor)..self.offset(self.head);
                self.columns = columns;
                let text = self.shown.clone().unwrap_or_default();
                self.show(Self::plain(&text));
                self.select(selected);
            }
            cx.notify();
        }
    }

    fn keys(&self, _: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }

    fn probe(&self, probe: &mut Probe, window: &Window, _: &App) {
        if self.focus.is_focused(window) {
            probe.keys = "SourceFileView".to_owned();
        }
    }

    fn scrolled_at(&self, at: Point<Pixels>, _: &App) -> Option<(f32, f32, f32)> {
        contains(&self.frame, at).then(|| {
            (
                self.down.offset(),
                f32::from(self.frame.size.height),
                self.lines.len() as f32 * LINE + 2.0 * INSET,
            )
        })
    }
}

impl Render for Source {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let source = cx.entity();
        placed("source", cx.entity_id(), self.frame)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::menu_undo))
            .on_action(cx.listener(Self::menu_redo))
            .on_action(cx.listener(Self::menu_cut))
            .on_action(cx.listener(Self::menu_copy))
            .on_action(cx.listener(Self::menu_paste))
            .on_action(cx.listener(Self::menu_select_all))
            .on_action(cx.listener(Self::menu_delete))
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |_, hitbox, window, cx| {
                        source.update(cx, |source, cx| source.paint(&hitbox, window, cx))
                    },
                )
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_under_the_pointer_only_on_its_letters() {
        // Each letter is 10 wide.
        let words = "let x_1 = f(ab)";
        let stops: Vec<(usize, f32)> = (0..=words.len()).map(|at| (at, at as f32 * 10.0)).collect();
        assert_eq!(word_under(&stops, words, 1.0), Some(0..3));
        assert_eq!(word_under(&stops, words, 29.0), Some(0..3));
        assert_eq!(word_under(&stops, words, 55.0), Some(4..7));
        assert_eq!(word_under(&stops, words, 125.0), Some(12..14));
        // A blank, a sign beside a word, past the end, before the start, and an empty line.
        assert_eq!(word_under(&stops, words, 35.0), None);
        assert_eq!(word_under(&stops, words, 115.0), None);
        assert_eq!(word_under(&stops, words, 151.0), None);
        assert_eq!(word_under(&stops, words, -1.0), None);
        assert_eq!(word_under(&[(0, 0.0)], "", 0.0), None);
    }

    #[test]
    fn a_long_file_is_split_into_lines_without_copying_it_for_each() {
        // 200,000 lines of 4 MB. A copy of it all for each line would be 800 GB.
        let text = "{ \"name\": \"value\" },\n".repeat(200_000);
        let began = std::time::Instant::now();
        let lines = Source::lines_of(Source::plain(&text), 4);
        assert_eq!(lines.len(), 200_001);
        assert_eq!(lines[7].text, "{ \"name\": \"value\" },");
        let took = began.elapsed();
        assert!(took < Duration::from_secs(4), "{took:?}");
    }
}
