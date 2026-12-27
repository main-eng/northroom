//! A text file too large to read whole, drawn as a source file is (`source`): the same type,
//! inset and ground. The core reads the rows in view on a thread of its own and counts the rest
//! meanwhile (`long::Long`), so the first rows show at once, the view scrolls as far as the
//! count has come, and only what is near the view is held.
//!
//! The text is selected and copied but not typed in: a change near the start of a file this
//! large would write all of it again. There is no caret, and typing says so where the person
//! last pressed. It is not coloured, since how a line is coloured depends on every line before it.
//! A selection is kept as bytes of the file, so it holds when the view's width breaks the lines
//! elsewhere.

use super::drag_edge::{DragEdge, DragSelects, Room, drag};
use super::kept_scroll::KeptScroll;
use super::source::{COLUMNS_MIN, INSET, LINE, Line, face, places, x_of};
use super::{Ask, Screen, note, on_bubble, on_bubble_over};
use crate::script::probe::Probe;
use gpui::{
    App, Bounds, Context, CursorStyle, EventEmitter, FocusHandle, Hitbox, HitboxBehavior,
    InteractiveElement, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, ScrollDelta, ScrollEvent, Styled, Task,
    Window, canvas, point, px,
};
use kit::controls::input;
use kit::controls::placed;
use kit::core::{contains, frame};
use kit::draw::fill;
use kit::lists::scroll::Scroller;
use kit::motion::now;
use kit::nr::*;
use kit::platform::ClaimedClipboard;
use kit::text::{Setting, draw_set_lines};
use kit::text_menu;
use kit::theme::{Token, color, mixed};
use northroom_core::long::Long;
use northroom_core::long::ffi::{TextRows, copy_refused_note, opened_long_text, read_only_note};
use northroom_core::long::lines::{self, Lines};
use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;

/// Where in the file the selection started and where it ends now.
#[derive(Clone, Copy, Default)]
struct Selection {
    anchor: u64,
    head: u64,
}

impl Selection {
    fn range(self) -> Range<u64> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
}

pub struct LongText {
    frame: Bounds<Pixels>,
    focus: FocusHandle,
    text: Option<Arc<Long<Lines>>>,
    /// The rows in view, shaped.
    drawn: BTreeMap<u64, Line>,
    /// The byte the first row in view starts at.
    top: u64,
    down: Scroller,
    /// Where the tab left the text, and where it is now (`kept_scroll`).
    kept: KeptScroll,
    across: Scroller,
    selection: Selection,
    selecting: bool,
    edge: DragEdge,
    /// What is said where the person last pressed: why the text did not change, or was not
    /// copied.
    note: Option<&'static str>,
    copying: Option<Task<()>>,
}

impl LongText {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut long = Self {
            frame: Bounds::default(),
            focus: cx.focus_handle(),
            text: None,
            drawn: BTreeMap::new(),
            top: 0,
            down: Scroller::default(),
            kept: KeptScroll::opened(),
            across: Scroller::default(),
            selection: Selection::default(),
            selecting: false,
            edge: DragEdge::default(),
            note: None,
            copying: None,
        };
        long.reload(window, cx);
        long
    }

    /// The columns of text the view is wide enough for.
    fn columns(&self) -> usize {
        let advance = kit::text::width(" ", face());
        let room = f32::from(self.frame.size.width) - 2.0 * INSET;
        ((room / advance).floor() as usize).max(COLUMNS_MIN)
    }

    /// Takes the text as the core has it now: the file may have changed, and its rows may be
    /// counted for a new width.
    fn take_text(&mut self) {
        // A view with no place yet has no width to wrap to.
        if self.frame.size.width <= px(0.0) {
            return;
        }
        let text = opened_long_text(self.columns(), self.top);
        let is_shown = match (&self.text, &text) {
            (Some(shown), Some(text)) => Arc::ptr_eq(shown, text),
            (None, None) => true,
            _ => false,
        };
        if is_shown {
            return;
        }
        let before = std::mem::replace(&mut self.text, text);
        self.drawn.clear();
        let (Some(before), Some(text)) = (before, &self.text) else {
            return;
        };
        if !text.continues(&before) {
            // Another text under the same name: no place in the last one is a place in it.
            self.selection = Selection::default();
            self.note = None;
        } else if text.kind() != before.kind()
            && let Some(row) = text.row_at(self.top)
        {
            // Broken for another width, it stays at the words it showed.
            self.set_extents();
            self.down.scroll_to_long(row as f64 * f64::from(LINE));
        }
    }

    fn set_extents(&mut self) {
        let Some(text) = &self.text else {
            return;
        };
        let count = text.count();
        let room = 2.0 * f64::from(INSET);
        self.down.set_long_extent(
            f64::from(f32::from(self.frame.size.height)),
            count.rows as f64 * f64::from(LINE) + room,
        );
        let advance = kit::text::width(" ", face());
        self.across.set_extent(
            f32::from(self.frame.size.width),
            count.tally as f32 * advance + 2.0 * INSET,
        );
    }

    /// The top of row `row` in the window. Rows millions down keep their place to the point.
    fn row_top(&self, row: u64) -> f32 {
        let down = f64::from(INSET) + row as f64 * f64::from(LINE) - self.down.long_offset();
        f32::from(self.frame.origin.y) + down as f32
    }

    /// The rows in view.
    fn rows_in_view(&self) -> Range<u64> {
        let start = self.down.long_offset() - f64::from(INSET);
        let end = start + f64::from(f32::from(self.frame.size.height));
        let row = |at: f64| (at / f64::from(LINE)).max(0.0);
        row(start).floor() as u64..row(end).ceil() as u64
    }

    /// The left edge of the text in the window.
    fn left(&self) -> f32 {
        f32::from(self.frame.origin.x) + INSET - self.across.offset()
    }

    /// The byte of the file nearest `at`; `None` where it is not read yet.
    fn byte_near(&self, at: Point<Pixels>) -> Option<u64> {
        let (row, line) = self.row_near(at)?;
        let shaped = self.shaped(row, &line);
        let x = f32::from(at.x) - self.left();
        let near = places(&shaped, shaped.set(color(Token::Foreground)).1.as_ref())
            .into_iter()
            .min_by(|one, other| (one.1 - x).abs().total_cmp(&(other.1 - x).abs()))
            .map_or(0, |(at, _)| at);
        Some(line.byte_at(near))
    }

    /// The row at the height of `at`, or the nearest there is.
    fn row_near(&self, at: Point<Pixels>) -> Option<(u64, lines::Line)> {
        let text = self.text.as_ref()?;
        let down = f64::from(f32::from(at.y - self.frame.origin.y)) - f64::from(INSET);
        let row = (down + self.down.long_offset()) / f64::from(LINE);
        let last = text.count().rows.checked_sub(1)?;
        let row = (row.max(0.0) as u64).min(last);
        let line = text.rows(row..row + 1).get(row)?.clone();
        Some((row, line))
    }

    /// Row `row`, which says `line`, as it is drawn.
    fn shaped(&self, row: u64, line: &lines::Line) -> std::borrow::Cow<'_, Line> {
        match self.drawn.get(&row) {
            Some(drawn) => std::borrow::Cow::Borrowed(drawn),
            None => std::borrow::Cow::Owned(Line::plain(line.shown.clone())),
        }
    }

    // MARK: Selecting

    /// Selects the word or row around `at`, for a double or triple click.
    fn select_around(&mut self, at: Point<Pixels>, clicks: usize) {
        let (Some(byte), Some((_, line))) = (self.byte_near(at), self.row_near(at)) else {
            return;
        };
        let words = if clicks >= 3 {
            0..line.shown.len()
        } else {
            super::source::word_around(&line.shown, line.shown_at(byte))
        };
        self.selection = Selection {
            anchor: line.byte_at(words.start),
            head: line.byte_at(words.end),
        };
    }

    fn select_all(&mut self, cx: &mut Context<Self>) {
        if let Some(text) = &self.text {
            self.selection = Selection {
                anchor: 0,
                head: text.length(),
            };
            cx.notify();
        }
    }

    /// Copies the selection, read from the file off the window's thread.
    fn copy(&mut self, cx: &mut Context<Self>) {
        let range = self.selection.range();
        let Some(text) = self.text.clone().filter(|_| !range.is_empty()) else {
            return;
        };
        let copy = ClaimedClipboard::now(cx);
        let read = cx
            .background_executor()
            .spawn(async move { text.text(range) });
        // One still being read for an earlier copy would replace this one.
        self.copying = Some(cx.spawn(async move |long, cx| {
            let copied = read.await;
            let _ = long.update(cx, |long, cx| match copied {
                Some(copied) => copy.write(&copied, cx),
                None => long.say(copy_refused_note(), cx),
            });
        }));
    }

    fn say(&mut self, note: &'static str, cx: &mut Context<Self>) {
        self.note = Some(note);
        cx.notify();
    }

    // MARK: Pointer and keys

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let now = now();
        let left = event.button == MouseButton::Left;
        if left
            && (self.down.press(event.position, self.frame, now)
                || self.across.press_across(event.position, self.frame, now))
        {
            cx.notify();
            return;
        }
        window.focus(&self.focus, cx);
        if !left {
            if event.button == MouseButton::Right {
                self.right_click(event.position, window, cx);
            }
            return;
        }
        self.note = None;
        self.selecting = true;
        if event.click_count > 1 {
            self.select_around(event.position, event.click_count);
        } else if let Some(byte) = self.byte_near(event.position) {
            if !event.modifiers.shift {
                self.selection.anchor = byte;
            }
            self.selection.head = byte;
        }
        cx.notify();
    }

    /// A right click at window point `at` opens the text's menu. What is selected stays when the
    /// click is in it; else the word there is selected, and beside the words nothing changes.
    fn right_click(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.note = None;
        let selected = self.selection.range();
        let near = self.byte_near(at);
        let kept = near.is_some_and(|byte| (selected.start..=selected.end).contains(&byte));
        if (selected.is_empty() || !kept)
            && let Some(word) = self.word_under(at)
        {
            self.selection = word;
        }
        cx.notify();
        let text = text_menu::Text {
            selected: !self.selection.range().is_empty(),
            all: true,
            ..text_menu::Text::default()
        };
        text_menu::open(text, text_menu::On::text(at, None), window, cx);
    }

    /// The word window point `at` is on, as a selection of it.
    fn word_under(&self, at: Point<Pixels>) -> Option<Selection> {
        let rows = self.text.as_ref()?.count().rows as f64 * f64::from(LINE);
        let down = f64::from(f32::from(at.y - self.frame.origin.y) - INSET);
        if !(0.0..rows).contains(&(down + self.down.long_offset())) {
            return None;
        }
        let (row, line) = self.row_near(at)?;
        let shaped = self.shaped(row, &line);
        let places = places(&shaped, shaped.set(color(Token::Foreground)).1.as_ref());
        let x = f32::from(at.x) - self.left();
        let word = super::source::word_under(&places, &line.shown, x)?;
        Some(Selection {
            anchor: line.byte_at(word.start),
            head: line.byte_at(word.end),
        })
    }

    fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        over: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = now();
        if self.down.is_held() || self.across.is_held() {
            self.down.pointer(event.position, self.frame, now);
            self.across.pointer_across(event.position, self.frame, now);
            cx.notify();
            return;
        }
        if self.selecting && event.pressed_button == Some(MouseButton::Left) {
            drag(self, event.position, window, cx);
            return;
        }
        // Both bars hear the pointer, so each shows its track while the pointer is on it.
        if over
            && self.down.pointer(event.position, self.frame, now)
                | self.across.pointer_across(event.position, self.frame, now)
        {
            cx.notify();
        }
    }

    fn mouse_up(&mut self, cx: &mut Context<Self>) {
        self.selecting = false;
        self.edge.release();
        if self.down.release(now()) | self.across.release(now()) {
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
            self.note = None;
            cx.notify();
        }
    }

    /// With no caret to move, a key that would move it moves the view. `None` for any other.
    fn offset_after(&self, key: &str, command: bool) -> Option<f64> {
        let at = self.down.long_offset();
        let page = f64::from(f32::from(self.frame.size.height)) - f64::from(LINE);
        Some(match (key, command) {
            ("up", false) => at - f64::from(LINE),
            ("down", false) => at + f64::from(LINE),
            ("pageup", false) => at - page,
            ("pagedown", false) => at + page,
            ("up", true) | ("home", false) => 0.0,
            ("down", true) | ("end", false) => f64::MAX,
            _ => return None,
        })
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let held = keys.modifiers;
        if held.control {
            return;
        }
        let types = !held.platform && keys.key_char.is_some();
        match (keys.key.as_str(), held.platform && !held.alt) {
            ("a", true) => self.select_all(cx),
            ("c", true) => self.copy(cx),
            ("escape", false) if self.note.take().is_some() => cx.notify(),
            ("escape", _) => return,
            (key, command) if self.offset_after(key, command).is_some() => {
                if let Some(offset) = self.offset_after(key, command) {
                    self.down.scroll_to_long(offset);
                    self.down.flash(now());
                    self.note = None;
                    cx.notify();
                }
            }
            ("x" | "v", true) | ("backspace" | "delete" | "enter", false) => {
                self.say(read_only_note(), cx);
            }
            _ if types => self.say(read_only_note(), cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    // MARK: Edit menu

    fn menu_copy(&mut self, _: &input::Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.copy(cx);
    }

    fn menu_select_all(&mut self, _: &input::SelectAll, _: &mut Window, cx: &mut Context<Self>) {
        self.select_all(cx);
    }

    fn menu_cut(&mut self, _: &input::Cut, _: &mut Window, cx: &mut Context<Self>) {
        self.say(read_only_note(), cx);
    }

    fn menu_paste(&mut self, _: &input::Paste, _: &mut Window, cx: &mut Context<Self>) {
        self.say(read_only_note(), cx);
    }

    // MARK: Drawing

    fn paint(&mut self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let now = now();
        let view = self.frame;
        fill(window, view, color(Token::PanelSheet));
        self.set_extents();
        self.kept.follow(&mut self.down);
        if let Some(text) = self.text.clone() {
            let asked = self.rows_in_view();
            let rows = text.rows(asked.clone());
            self.hold(&asked, &rows);
            window.with_content_mask(Some(gpui::ContentMask { bounds: view }), |window| {
                self.paint_rows(&asked, &rows, window, cx);
                self.paint_note(&asked, &rows, window, cx);
                self.down.paint_bar(window, view, now);
                self.across.paint_bar_across(window, view, now);
            });
            // Rows still being read are drawn as they come.
            if text.is_reading() {
                window.request_animation_frame();
            }
        }
        if self.down.tick(now) | self.across.tick(now) {
            window.request_animation_frame();
        }
        window.set_cursor_style(CursorStyle::IBeam, hitbox);
        self.listen(hitbox, window, cx);
    }

    /// Holds the rows `asked` as they are drawn, and no others.
    fn hold(&mut self, asked: &Range<u64>, rows: &TextRows) {
        self.drawn.retain(|row, _| asked.contains(row));
        for row in asked.clone() {
            if let Some(line) = rows.get(row) {
                self.drawn
                    .entry(row)
                    .or_insert_with(|| Line::plain(line.shown.clone()));
            }
        }
        if let Some(first) = rows.get(asked.start) {
            self.top = first.start;
        }
    }

    fn paint_rows(&self, asked: &Range<u64>, rows: &TextRows, window: &mut Window, cx: &mut App) {
        let left = self.left();
        let foreground = color(Token::Foreground);
        for row in asked.clone() {
            let (Some(line), Some(drawn)) = (rows.get(row), self.drawn.get(&row)) else {
                continue;
            };
            let top = self.row_top(row);
            let kept = drawn.set(foreground);
            let (runs, set) = &*kept;
            if let Some((from, to)) = self.selected_span(line, drawn) {
                let ground = frame(left + from, top, to - from, LINE);
                fill(window, ground, mixed(Token::Primary, 0.25));
            }
            if let Some(set) = set {
                draw_set_lines(
                    window,
                    cx,
                    runs,
                    std::slice::from_ref(set),
                    left,
                    top,
                    LINE,
                    face(),
                    Setting::Browser,
                    None,
                );
            }
        }
    }

    /// The part of row `line`, drawn as `drawn`, the selection covers, from the text's left
    /// edge. A row it runs past is covered one space beyond its end.
    fn selected_span(&self, line: &lines::Line, drawn: &Line) -> Option<(f32, f32)> {
        let selected = self.selection.range();
        if selected.is_empty() || selected.start > line.end() || selected.end <= line.start {
            return None;
        }
        let kept = drawn.set(color(Token::Foreground));
        let places = places(drawn, kept.1.as_ref());
        let from = x_of(&places, line.shown_at(selected.start));
        let to = if selected.end > line.end() {
            x_of(&places, line.shown.len()) + kit::text::width(" ", face())
        } else {
            x_of(&places, line.shown_at(selected.end))
        };
        Some((from, to))
    }

    /// Says the note under the row last pressed, or at the top while that row is out of view.
    fn paint_note(&self, asked: &Range<u64>, rows: &TextRows, window: &mut Window, cx: &mut App) {
        let Some(said) = self.note else {
            return;
        };
        let head = self.selection.head;
        let pressed = asked.clone().find_map(|row| {
            let line = rows.get(row)?;
            (line.start..=line.end())
                .contains(&head)
                .then_some((row, line))
        });
        let at = match pressed {
            Some((row, line)) => {
                let shaped = self.shaped(row, line);
                let kept = shaped.set(color(Token::Foreground));
                let x = x_of(&places(&shaped, kept.1.as_ref()), line.shown_at(head));
                point(px(self.left() + x), px(self.row_top(row) + LINE + 4.0))
            }
            None => self.frame.origin + point(px(INSET), px(INSET)),
        };
        note::paint(said, at, self.frame, window, cx);
    }

    /// Registers pointer handlers while the text is drawn: over the view, and anywhere in the
    /// window while one of its presses is held.
    fn listen(&self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity();
        let long = entity.clone();
        on_bubble_over(window, hitbox, move |event: &MouseDownEvent, window, cx| {
            long.update(cx, |long, cx| long.mouse_down(event, window, cx));
        });
        let (long, over) = (entity.clone(), hitbox.clone());
        on_bubble(window, move |event: &MouseMoveEvent, window, cx| {
            let hovered = over.is_hovered(window);
            long.update(cx, |long, cx| long.mouse_move(event, hovered, window, cx));
        });
        let long = entity.clone();
        on_bubble(window, move |event: &MouseUpEvent, _, cx| {
            if event.button == MouseButton::Left {
                long.update(cx, |long, cx| long.mouse_up(cx));
            }
        });
        let long = entity;
        on_bubble_over(window, hitbox, move |event: &ScrollEvent, _, cx| {
            long.update(cx, |long, cx| long.scroll(event, cx));
        });
    }
}

impl DragSelects for LongText {
    fn room(&mut self) -> Option<Room<'_>> {
        Some(Room {
            shown: self.frame,
            down: &mut self.down,
            across: Some(&mut self.across),
            edge: &mut self.edge,
        })
    }

    fn select_to(&mut self, at: Point<Pixels>, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(byte) = self.byte_near(at) {
            self.selection.head = byte;
            cx.notify();
        }
    }
}

impl EventEmitter<Ask> for LongText {}

impl Screen for LongText {
    /// Takes the open file's text again: it is counted further, it changed, or it is counted for
    /// the view's width. A file that only grew keeps what is shown and selected.
    fn reload(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.take_text();
        cx.notify();
    }

    fn place(&mut self, frame: Bounds<Pixels>, _: &NrWindowLayout, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            self.take_text();
            cx.notify();
        }
    }

    fn keys(&self, _: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }

    fn probe(&self, probe: &mut Probe, window: &Window, _: &App) {
        if self.focus.is_focused(window) {
            probe.keys = "LongTextFileView".to_owned();
        }
    }

    fn scrolled_at(&self, at: Point<Pixels>, _: &App) -> Option<(f32, f32, f32)> {
        let text = self.text.as_ref().filter(|_| contains(&self.frame, at))?;
        Some((
            self.down.offset(),
            f32::from(self.frame.size.height),
            text.count().rows as f32 * LINE + 2.0 * INSET,
        ))
    }
}

impl Render for LongText {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let long = cx.entity();
        placed("long-text", cx.entity_id(), self.frame)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::menu_copy))
            .on_action(cx.listener(Self::menu_cut))
            .on_action(cx.listener(Self::menu_paste))
            .on_action(cx.listener(Self::menu_select_all))
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |_, hitbox, window, cx| {
                        long.update(cx, |long, cx| long.paint(&hitbox, window, cx))
                    },
                )
                .size_full(),
            )
    }
}
