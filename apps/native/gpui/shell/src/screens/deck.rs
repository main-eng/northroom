//! A presentation (`.pptx`), drawn as its slides one under another on the panel colour, each
//! as large as fits the view (ADR-0015). The core reads the file, places the slides and sets
//! their text (`deck::ffi`); this view draws the marks it is given and scrolls. A slide's
//! pictures are files the core keeps in the app's caches, loaded like any picture.
//!
//! A slide is not laid out again here, but two things on it are changed, each written to the
//! file by the core at once (ADR-0015). A PDF's form field is filled in: a press on a text
//! field opens it as a field, a press on a check box ticks or clears it (`pdf::forms`). A run
//! of text of a document is typed over where it stands: a press on it puts the caret there,
//! and the page sets what is typed as it sets the file's own text (`deck::edit`).

use super::drag_edge::{DragEdge, DragSelects, Room, drag};
use super::kept_scroll::KeptScroll;
use super::{Ask, Screen, on_bubble, on_bubble_over};
use crate::script::probe::Probe;
use gpui::{
    App, AppContext, Bounds, ContentMask, Context, Corners, Entity, EventEmitter, FocusHandle,
    Focusable, Hitbox, HitboxBehavior, Hsla, InteractiveElement, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder, Pixels, Point,
    Render, Rgba, ScrollEvent, Styled, Subscription, Task, Window, canvas, point, px,
};
use kit::controls::input::{
    Changed, Command as FieldKey, Committed, Field, Ground, Keys, Placeholder, Redo, Undo,
};
use kit::controls::{Frame, at_window_frames, placed};
use kit::core::contains;
use kit::draw::{fill, oval, rounded, stroke};
use kit::lists::scroll::Scroller;
use kit::lists::thumbs;
use kit::motion::now;
use kit::nr::*;
use kit::platform::ClaimedClipboard;
use kit::text::draw_line;
use kit::text_menu;
use kit::theme::{Face, Token, color};
use northroom_core::board::card::Font;
use northroom_core::deck::ffi::{
    Typing, deck_make_again, deck_marks, deck_page, deck_picture, deck_take_back, deck_text,
    field_at, field_frame, field_set, field_text, keep_text, opened_deck, refused_note, run_at,
    run_set, text_unread, typing_caret, typing_chosen, typing_line_from, typing_marks,
    typing_offset_at,
};
use northroom_core::deck::layout::{Mark, Page, Words};
use northroom_core::deck::text::{Glyph, glyph_at, lines_of, text_between, word_around};
use northroom_core::deck::{Colour, Command, Deck as Read, Form, Origin, Stroke};
use northroom_core::geometry::Rect;
use northroom_core::pdf::forms::Value;
use northroom_core::pdf::links::Target;
use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

/// The most pixels a slide's picture is loaded at, along its longer side.
const PICTURE_PIXELS_MAX: u32 = 4096;

/// The text size of a form field open for typing, when its page gives none.
const FILL_SIZE: f32 = 13.0;
const FILL_WEIGHT: f32 = 400.0;
/// The space between an open form field's edge and its text.
const FILL_INSET: f32 = 3.0;

/// How wide the caret in a run of text is, in points.
const CARET_WIDTH: f32 = 1.5;
/// How far under a line of refused text its warning line is, as a share of the line's
/// height, and how thick.
const REFUSED_DROP: f64 = 0.92;
const REFUSED_THICKNESS: f32 = 1.5;
/// The note under refused text: its size, and its gap from the text.
const NOTE_SIZE: f32 = 12.0;
const NOTE_WEIGHT: f32 = 500.0;
const NOTE_LINE: f32 = 22.0;
const NOTE_INSET: f32 = 8.0;
const NOTE_GAP: f32 = 4.0;

/// What an open text field writes to.
enum Filled {
    /// Field `index` of the slide's form fields.
    Field(usize),
    /// A run of a document's text, typed where it stands on the page.
    Run(Origin),
}

/// A form field of a PDF, or a run of a document's text, open as a text field.
struct Fill {
    slide: usize,
    filled: Filled,
    /// What it said when it was opened.
    before: String,
    field: Entity<Field>,
    /// The text the file last refused, until it is changed.
    refused: Option<String>,
    /// Where the slide of a typed run sits unscrolled, for the field's moves between lines.
    stage: Rc<Cell<Rect>>,
    _heard: [Subscription; 3],
}

impl Fill {
    /// The run being typed and what it says now, when this is a run.
    fn typing<'a>(&'a self, text: &'a str) -> Option<Typing<'a>> {
        match &self.filled {
            Filled::Run(origin) => Some(Typing {
                slide: self.slide,
                origin,
                text,
            }),
            Filled::Field(_) => None,
        }
    }
}

pub struct Deck {
    frame: Bounds<Pixels>,
    focus: FocusHandle,
    /// The deck as the core last read it.
    shown: Option<Arc<Read>>,
    /// Where its slides sit for the view's size.
    page: Option<Page>,
    down: Scroller,
    /// Where the tab left the slides, and where they are now (`kept_scroll`).
    kept: KeptScroll,
    /// Selected text: the glyph the drag began on and the one it reached.
    selection: Option<(GlyphAt, GlyphAt)>,
    /// Whether a drag is selecting text.
    selecting: bool,
    edge: DragEdge,
    /// Where the left button went down on a page, until it comes up, for following a link
    /// when the press didn't drag.
    pressed_at: Option<Point<Pixels>>,
    finder: Option<Finder>,
    /// What is copied or found once the text of a long PDF was read.
    copying: Option<Task<()>>,
    searching: Option<Task<()>>,
    fill: Option<Fill>,
    /// Where a press in the run being typed was, while a drag from it selects there.
    typed_from: Option<Point<Pixels>>,
}

/// A glyph of the deck's text: its slide, and its place among the slide's.
type GlyphAt = (usize, usize);

/// The key context of a deck view, where ⌘C copies the selected text, ⌘A selects a page's and
/// ⌘Z takes back the last fill of a form field.
const KEYS: &str = "deck";

gpui::actions!(deck_view, [Find]);

pub fn bindings() -> Vec<gpui::KeyBinding> {
    use kit::controls::input::{Copy, SelectAll};
    vec![
        gpui::KeyBinding::new("cmd-c", Copy, Some(KEYS)),
        gpui::KeyBinding::new("cmd-a", SelectAll, Some(KEYS)),
        gpui::KeyBinding::new("cmd-f", Find, Some(KEYS)),
        gpui::KeyBinding::new("cmd-z", Undo, Some(KEYS)),
        gpui::KeyBinding::new("cmd-shift-z", Redo, Some(KEYS)),
    ]
}

/// The find field, open over the view's top right, and what it found.
struct Finder {
    field: Entity<Field>,
    _changes: gpui::Subscription,
    _commands: gpui::Subscription,
    /// Each match: its page and its first and last glyph.
    matches: Vec<(usize, usize, usize)>,
    /// The match shown.
    current: usize,
}

/// How far the pointer moves from a press, in points, before it is a drag that selects.
const DRAG_MIN: f32 = 4.0;
/// How far left of a line of the run being typed a drag is still in it, in points.
const DRAG_MIN_ACROSS: f64 = 4.0;

/// The find field's size and its inset from the view's top right corner.
const FIND_WIDTH: f32 = 240.0;
const FIND_HEIGHT: f32 = 28.0;
const FIND_INSET: f32 = 12.0;

/// Where slide `index` of `page` sits in the view, scrolled by `scrolled` (view points).
fn slide_frame(page: &Page, index: usize, scrolled: f64) -> Option<Rect> {
    let slide = page.slides.get(index)?;
    Some(Rect::new(
        slide.x,
        slide.y - scrolled,
        slide.width,
        slide.height,
    ))
}

fn hsla(colour: Colour) -> Hsla {
    Rgba {
        r: f32::from(colour.red) / 255.0,
        g: f32::from(colour.green) / 255.0,
        b: f32::from(colour.blue) / 255.0,
        a: colour.alpha as f32,
    }
    .into()
}

fn face(font: Font) -> Face {
    Face {
        slanted: font.slanted,
        ..Face::sans(font.size as f32, font.weight as f32)
    }
}

/// The corner radius a form's fill or outline is drawn with; `None` for a line, which has
/// neither.
fn radius(form: Form, bounds: Bounds<Pixels>) -> Option<f32> {
    match form {
        Form::Box => Some(0.0),
        Form::Rounded(radius) => Some(radius as f32),
        Form::Oval => Some(f32::from(bounds.size.width.min(bounds.size.height)) / 2.0),
        Form::Line { .. } => None,
    }
}

fn paint_fill(window: &mut Window, bounds: Bounds<Pixels>, form: Form, colour: Colour) {
    match form {
        Form::Box => fill(window, bounds, hsla(colour)),
        Form::Rounded(radius) => rounded(window, bounds, hsla(colour), radius as f32),
        Form::Oval => oval(window, bounds, hsla(colour)),
        Form::Line { .. } => {}
    }
}

fn paint_outline(window: &mut Window, bounds: Bounds<Pixels>, form: Form, line: Stroke) {
    let width = line.width as f32;
    if let Some(radius) = radius(form, bounds) {
        stroke(window, bounds, hsla(line.colour), radius, width);
        return;
    }
    let Form::Line { rising } = form else {
        return;
    };
    let (left, right) = (bounds.origin.x, bounds.origin.x + bounds.size.width);
    let (top, bottom) = (bounds.origin.y, bounds.origin.y + bounds.size.height);
    let (from, to) = if rising {
        (point(left, bottom), point(right, top))
    } else {
        (point(left, top), point(right, bottom))
    };
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(from);
    path.line_to(to);
    if let Ok(path) = path.build() {
        window.paint_path(path, hsla(line.colour));
    }
}

/// Draws picture `index` of the open deck in `bounds`, with `crop` of each edge (left, top,
/// right, bottom, as shares of the picture) cut off. Nothing is drawn while it loads.
fn paint_picture(window: &mut Window, bounds: Bounds<Pixels>, index: usize, crop: [f64; 4]) {
    let longest = f32::from(bounds.size.width.max(bounds.size.height)) * window.scale_factor();
    let pixels = (longest.ceil() as u32)
        .next_power_of_two()
        .min(PICTURE_PIXELS_MAX);
    let image =
        deck_picture(index).and_then(|file| thumbs::picture_file(&file.to_string_lossy(), pixels));
    let Some(image) = image else {
        return;
    };
    let [left, top, right, bottom] = crop.map(|share| share as f32);
    let kept = (
        (1.0 - left - right).max(0.01),
        (1.0 - top - bottom).max(0.01),
    );
    let whole = (bounds.size.width / kept.0, bounds.size.height / kept.1);
    let full = Bounds {
        origin: point(
            bounds.origin.x - whole.0 * left,
            bounds.origin.y - whole.1 * top,
        ),
        size: gpui::size(whole.0, whole.1),
    };
    window.with_content_mask(Some(ContentMask { bounds }), |window| {
        let _ = window.paint_image(full, full, Corners::default(), image, 0, false);
    });
}

/// Fills a figure's path, its commands in view points from `origin`.
fn paint_figure(window: &mut Window, commands: &[Command], colour: Colour, origin: Point<Pixels>) {
    let at = |x: f64, y: f64| point(px(x as f32) + origin.x, px(y as f32) + origin.y);
    let mut path = PathBuilder::fill();
    for command in commands {
        match *command {
            Command::Move(x, y) => path.move_to(at(x, y)),
            Command::Line(x, y) => path.line_to(at(x, y)),
            Command::Quad(cx, cy, x, y) => path.curve_to(at(x, y), at(cx, cy)),
            Command::Cubic(ax, ay, bx, by, x, y) => {
                path.cubic_bezier_to(at(x, y), at(ax, ay), at(bx, by));
            }
            Command::Close => path.close(),
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, hsla(colour));
    }
}

/// Draws `note` in the app's own colours just under `under`, kept inside `view`.
fn paint_note(
    window: &mut Window,
    cx: &mut App,
    note: &str,
    under: Bounds<Pixels>,
    view: Bounds<Pixels>,
) {
    let face = Face::sans(NOTE_SIZE, NOTE_WEIGHT);
    let width = kit::text::width(note, face) + 2.0 * NOTE_INSET;
    let left = f32::from(under.origin.x)
        .min(f32::from(view.origin.x + view.size.width) - width - NOTE_INSET)
        .max(f32::from(view.origin.x) + NOTE_INSET);
    let frame = Bounds {
        origin: point(px(left), under.origin.y + under.size.height + px(NOTE_GAP)),
        size: gpui::size(px(width), px(NOTE_LINE)),
    };
    rounded(window, frame, color(Token::Popover), 6.0);
    stroke(window, frame, color(Token::Border), 6.0, 1.0);
    draw_line(
        window,
        cx,
        note,
        face,
        color(Token::Foreground),
        left + NOTE_INSET,
        f32::from(frame.origin.y),
        NOTE_LINE,
        f32::MAX,
        None,
    );
}

fn paint_words(window: &mut Window, cx: &mut App, words: &Words, origin: Point<Pixels>) {
    draw_line(
        window,
        cx,
        &words.text,
        face(words.font),
        hsla(words.colour),
        words.x as f32 + f32::from(origin.x),
        words.top as f32 + f32::from(origin.y),
        words.height as f32,
        f32::MAX,
        Some(face(words.line_font)),
    );
}

/// The text `chosen` on each slide, whose glyphs `text` gives, a line between two slides'.
fn copied(chosen: &[(usize, Range<usize>)], text: impl Fn(usize) -> Vec<Glyph>) -> String {
    let texts = chosen.iter().filter_map(|(slide, chosen)| {
        let glyphs = text(*slide);
        let last = chosen.end.min(glyphs.len()).checked_sub(1)?;
        (chosen.start <= last).then(|| text_between(&glyphs, chosen.start, last))
    });
    texts.collect::<Vec<_>>().join("\n")
}

/// Whether the point (`x`, `y`) is in `frame`, its edges included.
fn is_in(frame: &Rect, (x, y): (f64, f64)) -> bool {
    let (right, bottom) = (frame.x + frame.width, frame.y + frame.height);
    (frame.x..=right).contains(&x) && (frame.y..=bottom).contains(&y)
}

fn keep_copied(text: &str, cx: &mut App) {
    if !text.is_empty() {
        kit::platform::write_clipboard(text, cx);
    }
}

impl Drop for Deck {
    /// What was asked to be copied is, though the person went on to another tab.
    fn drop(&mut self) {
        if let Some(copying) = self.copying.take() {
            copying.detach();
        }
    }
}

impl Deck {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut deck = Self {
            frame: Bounds::default(),
            focus: cx.focus_handle(),
            shown: None,
            page: None,
            down: Scroller::default(),
            kept: KeptScroll::opened(),
            selection: None,
            selecting: false,
            edge: DragEdge::default(),
            pressed_at: None,
            finder: None,
            copying: None,
            searching: None,
            fill: None,
            typed_from: None,
        };
        nr_unlock_forget_asked();
        deck.reload(window, cx);
        deck
    }

    fn place_slides(&mut self) {
        self.page = deck_page(
            f64::from(self.frame.size.width),
            f64::from(self.frame.size.height),
        );
    }

    // MARK: Pointer

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A press inside the open form field is the field's own.
        if self
            .fill_frame()
            .is_some_and(|frame| contains(&frame, event.position))
        {
            return;
        }
        if self.press_typed(event, window, cx) {
            return;
        }
        // A press anywhere else keeps what was typed; text the file refused stays open.
        self.keep_field(cx);
        if self
            .fill
            .as_ref()
            .is_some_and(|fill| fill.refused.is_some())
        {
            return;
        }
        window.focus(&self.focus, cx);
        if self.down.press(event.position, self.frame, now()) {
            cx.notify();
            return;
        }
        // A press clears the selection; a drag from it selects (`mouse_move`).
        self.pressed_at = Some(event.position);
        self.selection = None;
        self.selecting = true;
        cx.notify();
    }

    /// A right click at window point `at` opens the menu of the text there. What is selected
    /// stays when the click is on it; else the word there is selected, and beside the words
    /// nothing changes. The open form field, and the run being typed, are the field's.
    fn right_click(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.fill_frame().is_some_and(|frame| contains(&frame, at)) {
            return;
        }
        if let Some((field, byte)) = self.typed_under(at, cx) {
            field.update(cx, |field, cx| {
                field.right_press((byte, Some(byte)), at, window, cx);
            });
            return;
        }
        self.keep_field(cx);
        let refused = |fill: &Fill| fill.refused.is_some();
        if self.fill.as_ref().is_some_and(refused) {
            return;
        }
        window.focus(&self.focus, cx);
        if let Some(word) = self.word_at(at) {
            self.selection = Some(word);
            cx.notify();
        }
        let text = text_menu::Text {
            selected: self.selection.is_some(),
            all: true,
            ..text_menu::Text::default()
        };
        let link = match self.target_at(at) {
            Some(Target::Address(address)) => Some(address),
            Some(Target::Page(_)) | None => None,
        };
        text_menu::open(text, text_menu::On::text(at, link), window, cx);
    }

    /// The word window point `at` is on, from its first glyph to its last, unless it is on what
    /// is selected.
    fn word_at(&self, at: Point<Pixels>) -> Option<(GlyphAt, GlyphAt)> {
        let slide = self.slide_under(at)?;
        let frame = slide_frame(self.page.as_ref()?, slide, f64::from(self.down.offset()))?;
        let glyphs = deck_text(slide, frame);
        let glyph = glyph_at(&glyphs, self.local(at))?;
        let chosen = self.chosen_on(slide);
        if !is_in(&glyphs[glyph].frame, self.local(at))
            || chosen.is_some_and(|chosen| chosen.contains(&glyph))
        {
            return None;
        }
        let (first, last) = word_around(&glyphs, glyph)?;
        Some(((slide, first), (slide, last)))
    }

    /// Whether the pointer at `at` has moved far enough from the press to be a drag.
    fn dragged(&self, at: Point<Pixels>) -> bool {
        self.pressed_at.is_some_and(|from| {
            (from.x - at.x).abs() >= px(DRAG_MIN) || (from.y - at.y).abs() >= px(DRAG_MIN)
        })
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(from) = self.typed_from {
            if self.leaves_typed(event.position, window, cx) {
                self.typed_from = None;
                self.pressed_at = Some(from);
                self.selection = None;
                self.selecting = true;
                drag(self, event.position, window, cx);
            } else if let Some((field, at)) = self.typed_at(event.position, cx) {
                field.update(cx, |field, cx| field.drag_to(at, window, cx));
            }
            return;
        }
        if self.selecting {
            drag(self, event.position, window, cx);
            return;
        }
        if self.down.pointer(event.position, self.frame, now()) || self.down.is_held() {
            cx.notify();
        }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.typed_from = None;
        self.selecting = false;
        self.edge.release();
        // A press that didn't drag fills the form field under it, or follows the link there.
        if self.pressed_at.is_some()
            && !self.dragged(event.position)
            && !self.press_field(event.position, window, cx)
        {
            self.follow_link(event.position, event.modifiers.alt, cx);
        }
        self.pressed_at = None;
        if self.down.release(now()) {
            cx.notify();
        }
    }

    /// Shows the open file's deck as the core now reads it, when that is not the one shown.
    fn show_read(&mut self, cx: &mut Context<Self>) {
        let deck = opened_deck();
        let same = match (&deck, &self.shown) {
            (Some(new), Some(old)) => Arc::ptr_eq(new, old),
            (None, None) => true,
            (Some(_), None) | (None, Some(_)) => false,
        };
        if same {
            return;
        }
        self.shown = deck;
        self.place_slides();
        // What was selected, found or open for typing belonged to the file as it was.
        self.selection = None;
        self.fill = None;
        if let Some(finder) = &self.finder {
            let query = finder.field.read(cx).editing.content.clone();
            self.search(&query, cx);
        }
        cx.notify();
    }

    // MARK: Form fields

    /// Where the open form field shows in the window. A run typed on the page has no frame
    /// of its own.
    fn fill_frame(&self) -> Option<Bounds<Pixels>> {
        let fill = self.fill.as_ref()?;
        let Filled::Field(index) = &fill.filled else {
            return None;
        };
        let slide = slide_frame(
            self.page.as_ref()?,
            fill.slide,
            f64::from(self.down.offset()),
        )?;
        Some(field_frame(fill.slide, *index, slide)?.at(self.frame.origin))
    }

    /// The size of the open form field's text and its distance from the field's edge, as the
    /// page draws the field.
    fn fill_text(&self) -> Option<(f32, f32)> {
        let (fill, slide) = (self.fill.as_ref()?, self.fill_slide()?);
        let Filled::Field(index) = &fill.filled else {
            return None;
        };
        let (size, inset) = field_text(fill.slide, *index, slide)?;
        Some((size as f32, inset as f32))
    }

    /// Where the slide of the open fill sits in the view, scrolled.
    fn fill_slide(&self) -> Option<Rect> {
        let fill = self.fill.as_ref()?;
        slide_frame(
            self.page.as_ref()?,
            fill.slide,
            f64::from(self.down.offset()),
        )
    }

    /// The field of the run being typed and the byte of its text nearest window point `at`.
    fn typed_at(&self, at: Point<Pixels>, cx: &App) -> Option<(Entity<Field>, usize)> {
        let (fill, slide) = (self.fill.as_ref()?, self.fill_slide()?);
        let text = &fill.field.read(cx).editing.content;
        let offset = typing_offset_at(fill.typing(text)?, slide, self.local(at))?;
        Some((fill.field.clone(), offset))
    }

    /// A press on the words of the run being typed moves its caret there, and a drag from
    /// it selects. False when the press is anywhere else.
    fn press_typed(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((field, at)) = self.typed_under(event.position, cx) else {
            return false;
        };
        field.update(cx, |field, cx| field.press(at, event, window, cx));
        self.typed_from = Some(event.position);
        true
    }

    /// `typed_at` for a window point on the words of the run being typed; `None` for one
    /// anywhere else.
    fn typed_under(&self, at: Point<Pixels>, cx: &App) -> Option<(Entity<Field>, usize)> {
        let (fill, slide) = (self.fill.as_ref()?, self.fill_slide()?);
        let content = &fill.field.read(cx).editing.content;
        let lines = typing_chosen(fill.typing(content)?, slide, 0..content.len());
        let local = self.local(at);
        lines.iter().any(|line| is_in(line, local)).then_some(())?;
        self.typed_at(at, cx)
    }

    /// Whether a drag from the run being typed has left its lines, which closes the run and
    /// keeps its text, so the drag selects on across the page. One whose text the file refused
    /// stays open, and so does a form field's.
    fn leaves_typed(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let (Some(fill), Some(slide)) = (self.fill.as_ref(), self.fill_slide()) else {
            return false;
        };
        let content = fill.field.read(cx).editing.content.clone();
        let Some(typing) = fill.typing(&content) else {
            return false;
        };
        let (x, y) = self.local(at);
        let lines = typing_chosen(typing, slide, 0..content.len());
        let inside = |line: &Rect| {
            let across = x >= line.x - DRAG_MIN_ACROSS && x <= line.x + line.width;
            across && y >= line.y && y <= line.y + line.height
        };
        if lines.is_empty() || lines.iter().any(inside) {
            return false;
        }
        self.keep_field(cx);
        if self.fill.is_some() {
            return false;
        }
        window.focus(&self.focus, cx);
        true
    }

    /// Fills the form field at window point `at`: a check box is ticked or cleared, a text
    /// field opens for typing. False when no field is there.
    fn press_field(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(slide) = self.slide_under(at) else {
            return false;
        };
        let scrolled = f64::from(self.down.offset());
        let Some(frame) = self
            .page
            .as_ref()
            .and_then(|page| slide_frame(page, slide, scrolled))
        else {
            return false;
        };
        let local = self.local(at);
        if let Some(found) = field_at(slide, frame, local) {
            match found.value {
                Value::Checked(checked) => {
                    if field_set(slide, found.index, &Value::Checked(!checked)) {
                        self.show_read(cx);
                    }
                }
                Value::Text(before) => {
                    self.open_field(slide, Filled::Field(found.index), before, window, cx);
                }
            }
            return true;
        }
        let Some(run) = run_at(slide, frame, local) else {
            return false;
        };
        self.open_field(slide, Filled::Run(run.origin), run.text, window, cx);
        if let Some(fill) = &self.fill {
            fill.field.update(cx, |field, cx| {
                field.editing.move_to(run.caret);
                cx.notify();
            });
        }
        true
    }

    /// The open field's text changed: what the file refused is no longer said once the text
    /// is another, and the page draws again.
    fn field_changed(&mut self, field: Entity<Field>, cx: &mut Context<Self>) {
        if let Some(fill) = &mut self.fill {
            let changed = fill
                .refused
                .as_ref()
                .is_some_and(|refused| *refused != field.read(cx).editing.content);
            if changed {
                fill.refused = None;
            }
        }
        cx.notify();
    }

    /// A key the open field hands on: Return and Tab keep its text, Escape puts it away.
    fn field_key(&mut self, key: &FieldKey, window: &mut Window, cx: &mut Context<Self>) {
        match key {
            FieldKey::Return | FieldKey::Tab | FieldKey::BackTab => {
                self.keep_field(cx);
                // A field whose text was not written stays open with the keys.
                if self.fill.is_none() {
                    window.focus(&self.focus, cx);
                }
            }
            FieldKey::Escape => {
                self.fill = None;
                window.focus(&self.focus, cx);
                cx.notify();
            }
        }
    }

    fn open_field(
        &mut self,
        slide: usize,
        filled: Filled,
        before: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stage = Rc::new(Cell::new(Rect::default()));
        let field = cx.new(|cx| {
            let mut field = Field::new("", &before, window, cx);
            field.keys = Keys::Dialog;
            // A form field is typed in on the page's own paper, in the page's ink.
            field.ground = Ground::Page { wrong: false };
            field.ink = Token::Ink;
            if let Filled::Run(origin) = &filled {
                let (origin, stage) = (origin.clone(), stage.clone());
                field.set_elsewhere = Some(Box::new(move |text, caret, lines| {
                    let typing = Typing {
                        slide,
                        origin: &origin,
                        text,
                    };
                    typing_line_from(typing, stage.get(), caret, lines)
                }));
            }
            field
        });
        // The page draws a typed run's text and caret, so it follows the field's changes.
        let drawn = cx.observe(&field, Self::field_changed);
        let keys = cx.subscribe_in(
            &field,
            window,
            |deck: &mut Self, _, key: &FieldKey, window, cx| deck.field_key(key, window, cx),
        );
        // Focus left the field for somewhere else, which keeps its text.
        let left = cx.subscribe_in(
            &field,
            window,
            |deck: &mut Self, _, _: &Committed, _, cx| {
                deck.keep_field(cx);
            },
        );
        field.update(cx, |field, cx| field.focus(window, cx));
        self.fill = Some(Fill {
            slide,
            filled,
            before,
            field,
            refused: None,
            stage,
            _heard: [keys, left, drawn],
        });
        cx.notify();
    }

    /// Writes the open field's text to the file if it changed, and closes the field. Text
    /// the file cannot hold there is not written: the field stays open, marked wrong, for the
    /// person to change it or leave with Escape.
    fn keep_field(&mut self, cx: &mut Context<Self>) {
        let Some(fill) = self.fill.as_ref() else {
            return;
        };
        let text = fill.field.read(cx).editing.content.clone();
        let written = text == fill.before
            || match &fill.filled {
                Filled::Field(index) => field_set(fill.slide, *index, &Value::Text(text.clone())),
                Filled::Run(origin) => run_set(origin, &text),
            };
        if !written {
            fill.field.update(cx, |field, cx| {
                field.ground = Ground::Page { wrong: true };
                cx.notify();
            });
            if let Some(fill) = &mut self.fill {
                fill.refused = Some(text);
            }
            cx.notify();
            return;
        }
        if text != fill.before {
            self.show_read(cx);
        }
        self.fill = None;
        cx.notify();
    }

    fn menu_undo(&mut self, _: &Undo, _: &mut Window, cx: &mut Context<Self>) {
        if deck_take_back() {
            self.show_read(cx);
        }
    }

    fn menu_redo(&mut self, _: &Redo, _: &mut Window, cx: &mut Context<Self>) {
        if deck_make_again() {
            self.show_read(cx);
        }
    }

    /// Follows the link at window point `at`: a web address opens in a web tab, or with ⌥
    /// (`elsewhere`) in the browser, a mail address in the mail app, and a page of the document
    /// scrolls into view.
    fn follow_link(&mut self, at: Point<Pixels>, elsewhere: bool, cx: &mut Context<Self>) {
        let Some(page) = self.page.as_ref() else {
            return;
        };
        match self.target_at(at) {
            Some(Target::Address(address)) => {
                if kit::platform::follow_address(&address, elsewhere, cx) {
                    cx.emit(Ask::Changed);
                }
            }
            Some(Target::Page(number)) => {
                if let Some(slide) = page.slides.get(number) {
                    self.down.scroll_to(slide.y as f32);
                    self.selection = None;
                    cx.notify();
                }
            }
            None => {}
        }
    }

    /// Where the link at window point `at` goes.
    fn target_at(&self, at: Point<Pixels>) -> Option<Target> {
        let index = self.slide_under(at)?;
        let frame = slide_frame(self.page.as_ref()?, index, f64::from(self.down.offset()))?;
        northroom_core::deck::ffi::link_at(index, frame, self.local(at))
    }

    /// The view point `at` in the view's own points.
    fn local(&self, at: Point<Pixels>) -> (f64, f64) {
        (
            f64::from(at.x - self.frame.origin.x),
            f64::from(at.y - self.frame.origin.y),
        )
    }

    /// The slide under window point `at`.
    fn slide_under(&self, at: Point<Pixels>) -> Option<usize> {
        let page = self.page.as_ref()?;
        let (x, y) = self.local(at);
        let scrolled = f64::from(self.down.offset());
        (0..page.slides.len()).find(|&index| {
            slide_frame(page, index, scrolled).is_some_and(|frame| is_in(&frame, (x, y)))
        })
    }

    /// The glyph of slide `slide`'s text nearest window point `at`.
    fn glyph_on(&self, slide: usize, at: Point<Pixels>) -> Option<usize> {
        let frame = slide_frame(self.page.as_ref()?, slide, f64::from(self.down.offset()))?;
        glyph_at(&deck_text(slide, frame), self.local(at))
    }

    /// The glyph nearest window point `at`: on the slide under it, or else the slide nearest
    /// in height. A slide with no text is passed as if it had one glyph.
    fn glyph_near(&self, at: Point<Pixels>) -> Option<GlyphAt> {
        let slides = &self.page.as_ref()?.slides;
        let y = self.local(at).1 + f64::from(self.down.offset());
        let away = |slide: &Rect| (slide.y - y).max(y - slide.y - slide.height).max(0.0);
        let slide = (0..slides.len())
            .min_by(|&one, &other| away(&slides[one]).total_cmp(&away(&slides[other])))?;
        Some((slide, self.glyph_on(slide, at).unwrap_or(0)))
    }

    /// The glyphs selected of slide `slide`, both ends included; past the slide's last glyph
    /// where the selection goes on to another.
    fn chosen_on(&self, slide: usize) -> Option<Range<usize>> {
        let (anchor, reached) = self.selection?;
        let (first, last) = (anchor.min(reached), anchor.max(reached));
        if !(first.0..=last.0).contains(&slide) {
            return None;
        }
        let from = if slide == first.0 { first.1 } else { 0 };
        let until = if slide == last.0 {
            last.1 + 1
        } else {
            usize::MAX
        };
        Some(from..until)
    }

    /// The slides the selection reaches over, and what is chosen on each.
    fn chosen(&self) -> Vec<(usize, Range<usize>)> {
        let Some((anchor, reached)) = self.selection else {
            return Vec::new();
        };
        (anchor.0.min(reached.0)..=anchor.0.max(reached.0))
            .filter_map(|slide| Some((slide, self.chosen_on(slide)?)))
            .collect()
    }

    /// Copies the selected text, as it reads. A long PDF's is read first, off the window's
    /// thread; what is copied is what was selected then, whatever the window shows by now, and
    /// takes the place of nothing copied since.
    fn copy(&mut self, _: &kit::controls::input::Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.copying = None;
        let chosen = self.chosen();
        let (Some((first, _)), Some((last, _))) = (chosen.first(), chosen.last()) else {
            return;
        };
        let Some(unread) = text_unread(*first..last + 1) else {
            let Some(page) = self.page.as_ref() else {
                return;
            };
            let text = copied(&chosen, |slide| {
                slide_frame(page, slide, 0.0).map_or_else(Vec::new, |frame| deck_text(slide, frame))
            });
            return keep_copied(&text, cx);
        };
        let read = cx.background_executor().spawn(async move {
            let read = unread.read()?;
            let text = copied(&chosen, |slide| read.page(slide).to_vec());
            Some((read, text))
        });
        let copy = ClaimedClipboard::now(cx);
        self.copying = Some(cx.spawn(async move |_, cx| {
            let Some((read, text)) = read.await else {
                return;
            };
            cx.update(|cx| {
                keep_text(read);
                if !text.is_empty() {
                    copy.write(&text, cx);
                }
            });
        }));
    }

    /// Selects the whole text of the page most in view.
    fn select_all(
        &mut self,
        _: &kit::controls::input::SelectAll,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(page) = self.page.as_ref() else {
            return;
        };
        let middle = f64::from(self.down.offset()) + f64::from(self.frame.size.height) / 2.0;
        let slide = (0..page.slides.len()).min_by(|&a, &b| {
            let distance = |index: usize| {
                (page.slides[index].y + page.slides[index].height / 2.0 - middle).abs()
            };
            distance(a).total_cmp(&distance(b))
        });
        let Some(slide) = slide else {
            return;
        };
        let count = slide_frame(page, slide, 0.0).map_or(0, |frame| deck_text(slide, frame).len());
        if count > 0 {
            self.selection = Some(((slide, 0), (slide, count - 1)));
            cx.notify();
        }
    }

    /// Opens the find field, or focuses it when open (⌘F).
    fn find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(finder) = &self.finder {
            let focus = finder.field.focus_handle(cx);
            window.focus(&focus, cx);
            return;
        }
        let placeholder = northroom_core::deck::ffi::find_placeholder();
        let field = cx.new(|cx| {
            let mut field = Field::new(placeholder, "", window, cx);
            field.keys = Keys::Dialog;
            field.placeholder = Placeholder::Words(placeholder.to_owned());
            field
        });
        let changes = cx.subscribe_in(
            &field,
            window,
            |deck: &mut Self, _, changed: &Changed, _, cx| {
                deck.search(&changed.0, cx);
            },
        );
        let commands = cx.subscribe_in(
            &field,
            window,
            |deck: &mut Self, _, key: &FieldKey, window, cx| match key {
                FieldKey::Return => deck.next_match(cx),
                FieldKey::Escape => deck.close_find(window, cx),
                FieldKey::Tab | FieldKey::BackTab => {}
            },
        );
        let focus = field.focus_handle(cx);
        window.focus(&focus, cx);
        self.finder = Some(Finder {
            field,
            _changes: changes,
            _commands: commands,
            matches: Vec::new(),
            current: 0,
        });
        cx.notify();
    }

    /// Finds `query`. A long PDF's text is read first, off the window's thread.
    fn search(&mut self, query: &str, cx: &mut Context<Self>) {
        // One reading does for all that is typed while it runs.
        if self.searching.is_some() {
            return;
        }
        let slides = self.page.as_ref().map_or(0, |page| page.slides.len());
        let unread = match query {
            "" => None,
            _ => text_unread(0..slides),
        };
        let Some(unread) = unread else {
            return self.found(northroom_core::deck::ffi::deck_find(query), cx);
        };
        let shown = self.shown.clone();
        let read = cx.background_executor().spawn(async move { unread.read() });
        self.searching = Some(cx.spawn(async move |deck, cx| {
            let read = read.await;
            let _ = deck.update(cx, |deck, cx| {
                deck.searching = None;
                match read {
                    Some(read) => keep_text(read),
                    // Another file, or another of its versions, took its place: that is read.
                    None if deck.shown.as_ref().map(Arc::as_ptr)
                        != shown.as_ref().map(Arc::as_ptr) => {}
                    None => return deck.found(Vec::new(), cx),
                }
                let typed = deck.finder.as_ref().map(|finder| finder.field.clone());
                if let Some(field) = typed {
                    let query = field.read(cx).editing.content.clone();
                    // Read again when the file changed meanwhile.
                    deck.search(&query, cx);
                }
            });
        }));
    }

    fn found(&mut self, matches: Vec<(usize, usize, usize)>, cx: &mut Context<Self>) {
        if let Some(finder) = &mut self.finder {
            finder.matches = matches;
            finder.current = 0;
        }
        self.reveal_match();
        cx.notify();
    }

    fn next_match(&mut self, cx: &mut Context<Self>) {
        if let Some(finder) = self
            .finder
            .as_mut()
            .filter(|finder| !finder.matches.is_empty())
        {
            finder.current = (finder.current + 1) % finder.matches.len();
        }
        self.reveal_match();
        cx.notify();
    }

    fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.finder = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Scrolls the match shown into view.
    fn reveal_match(&mut self) {
        let Some((page, finder)) = self.page.as_ref().zip(self.finder.as_ref()) else {
            return;
        };
        let Some(&(slide, first, last)) = finder.matches.get(finder.current) else {
            return;
        };
        let Some(frame) = slide_frame(page, slide, 0.0) else {
            return;
        };
        let glyphs = deck_text(slide, frame);
        let shown = glyphs
            .get(first..=last.min(glyphs.len().saturating_sub(1)))
            .unwrap_or(&[]);
        let top = shown
            .iter()
            .map(|glyph| glyph.frame.y)
            .fold(f64::MAX, f64::min);
        let bottom = shown
            .iter()
            .map(|glyph| glyph.frame.y + glyph.frame.height)
            .fold(f64::MIN, f64::max);
        if top <= bottom {
            self.down
                .reveal(top as f32 - FIND_HEIGHT * 3.0, bottom as f32 + FIND_HEIGHT);
        }
    }

    /// Paints the find's matches on slide `index`, placed at `slide`: the one shown stronger.
    fn paint_matches(&self, index: usize, slide: Rect, window: &mut Window) {
        let Some(finder) = &self.finder else {
            return;
        };
        let glyphs = deck_text(index, slide);
        for (number, &(page, first, last)) in finder.matches.iter().enumerate() {
            if page != index {
                continue;
            }
            let strength = if number == finder.current { 0.6 } else { 0.25 };
            let tint = Hsla {
                a: strength,
                ..color(Token::Accent)
            };
            for glyph in glyphs
                .get(first..=last.min(glyphs.len().saturating_sub(1)))
                .unwrap_or(&[])
            {
                fill(window, glyph.frame.at(self.frame.origin), tint);
            }
        }
    }

    /// Paints the selection's glyphs on slide `index`, placed at `slide`.
    fn paint_selection(&self, index: usize, slide: Rect, window: &mut Window) {
        let Some(chosen) = self.chosen_on(index) else {
            return;
        };
        let tint = Hsla {
            a: 0.3,
            ..color(Token::Accent)
        };
        for line in lines_of(&deck_text(index, slide), chosen) {
            fill(window, line.at(self.frame.origin), tint);
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if self.down.wheel(event, now()) {
            cx.notify();
        }
    }

    // MARK: Drawing

    /// Draws the slide at `slide` (view points, already scrolled), clipped to itself.
    fn paint_slide(&self, index: usize, slide: Rect, window: &mut Window, cx: &mut App) {
        let origin = self.frame.origin;
        let clip = slide.at(origin).intersect(&self.frame);
        window.with_content_mask(Some(ContentMask { bounds: clip }), |window| {
            let typed = self.fill.as_ref().filter(|fill| fill.slide == index);
            let content = typed.map(|fill| fill.field.read(cx).editing.content.clone());
            let typing = typed
                .zip(content.as_deref())
                .and_then(|(fill, text)| fill.typing(text));
            let marks = typing.map_or_else(
                || deck_marks(index, slide),
                |typing| typing_marks(typing, slide),
            );
            for mark in marks {
                match mark {
                    Mark::Fill {
                        frame,
                        form,
                        colour,
                    } => paint_fill(window, frame.at(origin), form, colour),
                    Mark::Outline {
                        frame,
                        form,
                        stroke,
                    } => paint_outline(window, frame.at(origin), form, stroke),
                    Mark::Picture {
                        frame,
                        picture,
                        crop,
                    } => paint_picture(window, frame.at(origin), picture, crop),
                    Mark::Words(words) => paint_words(window, cx, &words, origin),
                    Mark::Figure { commands, colour } => {
                        paint_figure(window, &commands, colour, origin);
                    }
                }
            }
            self.paint_matches(index, slide, window);
            self.paint_selection(index, slide, window);
            if let (Some(fill), Some(typing)) = (typed, typing) {
                self.paint_typing(fill, typing, slide, window, cx);
            }
        });
    }

    /// Draws what typing adds to a run's words: the selection, the caret, and under text the
    /// file refused a warning line and the reason.
    fn paint_typing(
        &self,
        open: &Fill,
        typing: Typing,
        slide: Rect,
        window: &mut Window,
        cx: &mut App,
    ) {
        let origin = self.frame.origin;
        let (chosen, caret, shown, focused) = {
            let field = open.field.read(cx);
            (
                field.editing.selected.clone(),
                field.editing.caret(),
                field.caret_shown(),
                field.is_focused(window),
            )
        };
        if open.refused.is_some() {
            self.paint_refused(typing, slide, window, cx);
        }
        if !chosen.is_empty() {
            let tint = Hsla {
                a: 0.3,
                ..color(Token::Accent)
            };
            for line in typing_chosen(typing, slide, chosen) {
                fill(window, line.at(origin), tint);
            }
        } else if focused && shown {
            self.paint_typing_caret(typing, slide, caret, window);
        }
    }

    /// Draws the warning line under each line of typed text the file refused, and the reason
    /// under the last.
    fn paint_refused(&self, typing: Typing, slide: Rect, window: &mut Window, cx: &mut App) {
        let origin = self.frame.origin;
        let lines = typing_chosen(typing, slide, 0..typing.text.len());
        let warning = color(Token::Destructive);
        for line in &lines {
            let under = Rect::new(line.x, line.y + line.height * REFUSED_DROP, line.width, 0.0);
            let mut frame = under.at(origin);
            frame.size.height = px(REFUSED_THICKNESS);
            fill(window, frame, warning);
        }
        if let Some(last) = lines.last() {
            paint_note(window, cx, refused_note(), last.at(origin), self.frame);
        }
    }

    /// Draws the caret before byte `caret` of the typed text, in the colour of the run's words.
    fn paint_typing_caret(&self, typing: Typing, slide: Rect, caret: usize, window: &mut Window) {
        let ink = typing_marks(typing, slide)
            .into_iter()
            .find_map(|mark| match mark {
                Mark::Words(words) if words.origin.as_ref() == Some(typing.origin) => {
                    Some(hsla(words.colour))
                }
                _ => None,
            })
            .unwrap_or_else(|| color(Token::Accent));
        if let Some(caret) = typing_caret(typing, slide, caret) {
            let mut frame = caret.at(self.frame.origin);
            frame.origin.x = frame.origin.x.round();
            frame.size.width = px(CARET_WIDTH);
            fill(window, frame, ink);
        }
    }

    fn paint(&mut self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        fill(window, self.frame, color(Token::PanelSheet));
        let Some(page) = self.page.clone() else {
            return;
        };
        let now = now();
        let shown = f32::from(self.frame.size.height);
        self.down.set_extent(shown, (page.height as f32).max(shown));
        self.kept.follow(&mut self.down);
        let scrolled = f64::from(self.down.offset());
        let view = f64::from(shown);
        for (index, slide) in page.slides.iter().enumerate() {
            let top = slide.y - scrolled;
            if top + slide.height < 0.0 || top > view {
                continue;
            }
            let placed = Rect::new(slide.x, top, slide.width, slide.height);
            self.paint_slide(index, placed, window, cx);
        }
        window.with_content_mask(Some(ContentMask { bounds: self.frame }), |window| {
            self.down.paint_bar(window, self.frame, now);
        });
        if self.down.tick(now) {
            window.request_animation_frame();
        }
        self.listen(hitbox, window, cx);
    }

    /// Registers the pointer handlers while the deck is drawn.
    fn listen(&self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity();
        let deck = entity.clone();
        on_bubble_over(window, hitbox, move |event: &MouseDownEvent, window, cx| {
            deck.update(cx, |deck, cx| match event.button {
                MouseButton::Left => deck.mouse_down(event, window, cx),
                MouseButton::Right => deck.right_click(event.position, window, cx),
                _ => {}
            });
        });
        let deck = entity.clone();
        on_bubble(window, move |event: &MouseMoveEvent, window, cx| {
            deck.update(cx, |deck, cx| deck.mouse_move(event, window, cx));
        });
        let deck = entity.clone();
        on_bubble(window, move |event: &MouseUpEvent, window, cx| {
            if event.button == MouseButton::Left {
                deck.update(cx, |deck, cx| deck.mouse_up(event, window, cx));
            }
        });
        let deck = entity;
        on_bubble_over(window, hitbox, move |event: &ScrollEvent, _, cx| {
            deck.update(cx, |deck, cx| deck.scroll(event, cx));
        });
    }
}

impl DragSelects for Deck {
    fn room(&mut self) -> Option<Room<'_>> {
        Some(Room {
            shown: self.frame,
            down: &mut self.down,
            across: None,
            edge: &mut self.edge,
        })
    }

    /// Selects from the glyph the drag began on to the one nearest `at`, across slides, once
    /// the press has moved far enough to be a drag.
    fn select_to(&mut self, at: Point<Pixels>, _: &mut Window, cx: &mut Context<Self>) {
        let anchor = match self.selection {
            Some((anchor, _)) => Some(anchor),
            None if self.dragged(at) => self.pressed_at.and_then(|from| self.glyph_near(from)),
            None => None,
        };
        if let (Some(anchor), Some(reached)) = (anchor, self.glyph_near(at)) {
            self.selection = Some((anchor, reached));
            cx.notify();
        }
    }
}

impl EventEmitter<Ask> for Deck {}

impl Screen for Deck {
    /// Reads the open file's deck from the core again. A file that changes on disk keeps its
    /// scroll position, so a slide an agent rewrites is redrawn in place.
    fn reload(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        // A locked file asks for its password (once; the core keeps track). Deferred, as the
        // first reload runs before the window listens to the new screen.
        let deck = cx.entity();
        cx.defer(move |cx| {
            deck.update(cx, |_, cx| {
                let unlock = nr_prompt_unlock();
                if unlock.effect == NrEffect::Prompt {
                    cx.emit(Ask::Said(kit::lists::rename::Said::of(&unlock)));
                }
            });
        });
        self.show_read(cx);
    }

    fn place(&mut self, frame: Bounds<Pixels>, _: &NrWindowLayout, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            self.place_slides();
            cx.notify();
        }
    }

    fn keys(&self, _: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }

    fn probe(&self, probe: &mut Probe, window: &Window, _: &App) {
        if self.focus.is_focused(window) {
            probe.keys = "DeckFileView".to_owned();
        }
    }

    fn scrolled_at(&self, at: Point<Pixels>, _: &App) -> Option<(f32, f32, f32)> {
        let page = self.page.as_ref().filter(|_| contains(&self.frame, at))?;
        let shown = f32::from(self.frame.size.height);
        Some((self.down.offset(), shown, (page.height as f32).max(shown)))
    }
}

impl Deck {
    /// Puts the field of a run being typed at its caret, where the system shows what it
    /// offers for the text (an input method's choices), and tells it where the slide sits.
    fn place_typed(&mut self, cx: &mut Context<Self>) {
        let (Some(fill), Some(page)) = (self.fill.as_ref(), self.page.as_ref()) else {
            return;
        };
        if let Some(unscrolled) = slide_frame(page, fill.slide, 0.0) {
            fill.stage.set(unscrolled);
        }
        let Some(slide) = self.fill_slide() else {
            return;
        };
        let field = fill.field.clone();
        let caret = {
            let field = field.read(cx);
            fill.typing(&field.editing.content)
                .and_then(|typing| typing_caret(typing, slide, field.editing.caret()))
        };
        if let Some(caret) = caret {
            let bounds = caret.at(self.frame.origin);
            field.update(cx, |field, cx| {
                if field.frame != bounds {
                    field.place(bounds, bounds, cx);
                }
            });
        }
    }
}

impl Render for Deck {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let deck = cx.entity();
        let finder = self.finder.as_ref().map(|finder| finder.field.clone());
        if let Some(field) = &finder {
            let origin = self.frame.origin;
            let bounds = Bounds {
                origin: point(
                    origin.x + self.frame.size.width - px(FIND_WIDTH + FIND_INSET),
                    origin.y + px(FIND_INSET),
                ),
                size: gpui::size(px(FIND_WIDTH), px(FIND_HEIGHT)),
            };
            field.update(cx, |field, cx| {
                field.place(bounds, Field::settings(bounds), cx)
            });
        }
        let fill = self.fill.as_ref().map(|fill| fill.field.clone());
        self.place_typed(cx);
        if let (Some(field), Some(bounds)) = (&fill, self.fill_frame()) {
            let (size, inset) = self.fill_text().unwrap_or((FILL_SIZE, FILL_INSET));
            let words = Bounds {
                origin: point(bounds.origin.x + px(inset), bounds.origin.y),
                size: gpui::size(
                    (bounds.size.width - px(2.0 * inset)).max(px(0.0)),
                    bounds.size.height,
                ),
            };
            field.update(cx, |field, cx| {
                field.face = Face::sans(size, FILL_WEIGHT);
                field.place(bounds, words, cx);
            });
        }
        placed("deck", cx.entity_id(), self.frame)
            .track_focus(&self.focus)
            .key_context(KEYS)
            .on_action(cx.listener(Self::menu_undo))
            .on_action(cx.listener(Self::menu_redo))
            .on_action(cx.listener(Self::copy))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::find))
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |_, hitbox, window, cx| {
                        deck.update(cx, |deck, cx| deck.paint(&hitbox, window, cx))
                    },
                )
                .size_full(),
            )
            .child(at_window_frames(self.frame).children(finder).children(fill))
    }
}
