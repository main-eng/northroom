//! A column's sessions list, at its bottom: the open terminals' sessions that run in the
//! column's folder (`sessions::ffi::listed_sessions`), the ones that need the person first. A
//! row shows the session's mark with its activity, as a terminal's tab does, then the task it
//! reports. Under the sessions are the folder's past conversations, muted, from whichever app
//! they were had in (`sessions::ffi::listed_past`); a press resumes one in a session of its
//! own. A press on a session shows it beside the columns; the X on the row under the pointer
//! ends it, and that row's session is glanced at beside the list (what its agent said last, or
//! its terminal's last lines), as a row of the sessions menu is (`menu::draw_peek_beside`). The core decides the rows, their order and their column, and how tall the list is
//! (`window::sessions_list_height`).

use super::rename::Said;
use super::scroll::Scroller;
use super::{Item, file_icon, selection_bar};
use crate::controls::close;
use crate::core::{c, contains, frame};
use crate::draw::fill;
use crate::menu::{PEEK_EVERY, draw_peek_beside};
use crate::motion::now;
use crate::text::draw_line;
use crate::theme::{Face, Token, color, mixed};
use gpui::{
    App, Bounds, Context, DispatchPhase, EventEmitter, Hitbox, HitboxBehavior, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Render, ScrollEvent, Styled, Task,
    Window, canvas, deferred, div, prelude::*,
};
use northroom_core::ffi::{NrFileKind, nr_column_row_layout};
use northroom_core::menus::ffi::{NrMenu, nr_menu_run};
use northroom_core::sessions::ffi::{
    ListedPast, ListedSession, end_listed_session_entry, resume_listed_past, show_listed_session,
};
use northroom_core::sessions::peek;
use northroom_core::window::{SESSION_ROW_HEIGHT, SESSIONS_INSET, sessions_list_height};

/// What a sessions list asks of the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A session was shown; the window should refresh.
    Shown,
    /// The core's reply to ending a session, to be carried out.
    Said(Said),
}

#[derive(Default)]
pub struct Sessions {
    rows: Vec<ListedSession>,
    /// The folder's past conversations, listed under its sessions.
    past: Vec<ListedPast>,
    /// The list's frame in the window; `None` while it has no rows.
    frame: Option<Bounds<Pixels>>,
    scroller: Scroller,
    /// The row under the pointer, which shows its X, and whether the pointer is on that X.
    pointed: Option<usize>,
    over_end: bool,
    /// The glance at the pointed row's session (`peek::shown`), unless the tab already shows it.
    peek: Option<Peek>,
}

/// The glance at a session, shown beside the list while the pointer is on its row.
struct Peek {
    /// The terminal file.
    file: String,
    lines: Vec<String>,
    /// Reads the lines again as the screen changes, for as long as the peek is kept.
    _follow: Task<()>,
}

impl EventEmitter<Event> for Sessions {}

impl Sessions {
    /// Shows `rows`, the sessions of this list's column.
    pub fn show(
        &mut self,
        rows: Vec<ListedSession>,
        past: Vec<ListedPast>,
        cx: &mut Context<Self>,
    ) {
        if self.rows != rows || self.past != past {
            self.rows = rows;
            self.past = past;
            self.pointed = None;
            self.over_end = false;
            self.peek = None;
            cx.notify();
        }
    }

    /// How tall the list is at the bottom of a column `column_height` tall; 0 with no rows.
    pub fn height(&self, column_height: f32) -> f32 {
        sessions_list_height(self.count(), f64::from(column_height)) as f32
    }

    /// How many rows the list has: its sessions, then its past conversations.
    fn count(&self) -> usize {
        self.rows.len() + self.past.len()
    }

    /// Places the list at `frame`, or hides it.
    pub fn place(&mut self, frame: Option<Bounds<Pixels>>, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            cx.notify();
        }
    }

    /// The window point at the middle of the row saying `words`, for a check.
    pub fn point_of(&self, words: &str) -> Option<Point<Pixels>> {
        let row = self
            .rows
            .iter()
            .map(|row| &row.words)
            .chain(self.past.iter().map(|row| &row.words))
            .position(|said| said == words)?;
        Some(self.row_frame(self.frame?, row).center())
    }

    fn row_frame(&self, view: Bounds<Pixels>, row: usize) -> Bounds<Pixels> {
        let top = SESSIONS_INSET as f32 + row as f32 * SESSION_ROW_HEIGHT as f32;
        frame(
            f32::from(view.origin.x),
            f32::from(view.origin.y) + top - self.scroller.offset(),
            f32::from(view.size.width),
            SESSION_ROW_HEIGHT as f32,
        )
    }

    /// The square of row `row`'s X, where a folder's row has its caret.
    fn end_frame(&self, view: Bounds<Pixels>, row: usize) -> Bounds<Pixels> {
        let at = self.row_frame(view, row);
        let caret = nr_column_row_layout().caret as f32;
        frame(
            f32::from(at.origin.x) + caret + 6.0 - close::SIDE / 2.0,
            f32::from(at.origin.y) + (SESSION_ROW_HEIGHT as f32 - close::SIDE) / 2.0,
            close::SIDE,
            close::SIDE,
        )
    }

    fn row_at(&self, view: Bounds<Pixels>, at: Point<Pixels>) -> Option<usize> {
        (0..self.count()).find(|&row| contains(&self.row_frame(view, row), at))
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, view: Bounds<Pixels>, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if event.button != MouseButton::Left {
            return;
        }
        let Some(row) = self.row_at(view, event.position) else {
            return;
        };
        match self.rows.get(row) {
            Some(session) if contains(&self.end_frame(view, row), event.position) => {
                let entry = c(&end_listed_session_entry(&session.id));
                // SAFETY: a NUL-terminated string.
                let effect = unsafe { nr_menu_run(NrMenu::Sessions, entry.as_ptr()) };
                cx.emit(Event::Said(Said::of(&effect)));
            }
            Some(session) => show_listed_session(&session.id),
            // A past conversation resumes in a session of its own.
            None => resume_listed_past(&self.past[row - self.rows.len()].id),
        }
        cx.emit(Event::Shown);
    }

    fn mouse_move(
        &mut self,
        at: Point<Pixels>,
        view: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pointed = self.row_at(view, at);
        // Only a session has an X; a past conversation has nothing to end.
        let over_end = pointed
            .is_some_and(|row| row < self.rows.len() && contains(&self.end_frame(view, row), at));
        if self.pointed != pointed {
            self.pointed = pointed;
            self.follow_peek(window, cx);
            cx.notify();
        }
        if self.over_end != over_end {
            self.over_end = over_end;
            cx.notify();
        }
    }

    /// Keeps the peek on the pointed row's terminal: read now, then again every `PEEK_EVERY`
    /// while the pointer stays, and dropped when it leaves. A session the tab already shows has
    /// none.
    fn follow_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let wanted = self
            .pointed
            .and_then(|row| self.rows.get(row))
            .filter(|session| !session.shown)
            .map(|session| session.id.clone());
        self.peek = wanted.map(|file| Peek {
            lines: peek::shown(&file),
            file,
            _follow: cx.spawn_in(window, async move |list, cx| {
                loop {
                    cx.background_executor().timer(PEEK_EVERY).await;
                    if list.update(cx, Self::read_peek).is_err() {
                        return;
                    }
                }
            }),
        });
    }

    fn read_peek(&mut self, cx: &mut Context<Self>) {
        let Some(peek) = &mut self.peek else { return };
        let now = peek::shown(&peek.file);
        if now != peek.lines {
            peek.lines = now;
            cx.notify();
        }
    }

    /// Draws the peek beside the list, level with the pointed row.
    fn draw_peek(&self, view: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        if let (Some(peek), Some(row)) = (&self.peek, self.pointed) {
            let top = self.row_frame(view, row).origin.y;
            draw_peek_beside(&peek.lines, view, top, window, cx);
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if self.scroller.wheel(event, now()) {
            cx.notify();
        }
        cx.stop_propagation();
    }

    fn paint(
        &mut self,
        view: Bounds<Pixels>,
        hitbox: &Hitbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = now();
        self.scroller.set_extent(
            f32::from(view.size.height),
            self.count() as f32 * SESSION_ROW_HEIGHT as f32 + 2.0 * SESSIONS_INSET as f32,
        );
        // The same hairlines as a column's edge: above the list and at its right.
        let (left, top) = (f32::from(view.origin.x), f32::from(view.origin.y));
        let (wide, tall) = (f32::from(view.size.width), f32::from(view.size.height));
        let hairline = mixed(Token::Foreground, 0.06);
        fill(window, frame(left, top, wide, 1.0), hairline);
        fill(window, frame(left + wide - 1.0, top, 1.0, tall), hairline);
        window.with_content_mask(Some(gpui::ContentMask { bounds: view }), |window| {
            for row in 0..self.count() {
                self.paint_row(window, cx, view, row);
            }
            self.scroller.paint_bar(window, view, now);
        });
        if self.scroller.tick(now) {
            window.request_animation_frame();
        }
        self.listen(view, hitbox, window, cx);
    }

    /// Draws row `row`: the session's mark and activity in the 24 pt slot a column's row uses,
    /// then its words, and its X while the pointer is on it; the session the tab shows has the
    /// selection's bar.
    fn paint_row(&self, window: &mut Window, cx: &mut App, view: Bounds<Pixels>, row: usize) {
        let Some(session) = self.rows.get(row) else {
            return self.paint_past(window, cx, view, row);
        };
        let at = self.row_frame(view, row);
        let (left, top) = (f32::from(at.origin.x), f32::from(at.origin.y));
        let ink = if session.shown {
            let bar = frame(
                left + 4.0,
                top,
                f32::from(at.size.width) - 9.0,
                f32::from(at.size.height),
            );
            selection_bar(window, bar, true, false, false);
            color(Token::AccentForeground)
        } else {
            color(Token::Foreground)
        };
        let layout = nr_column_row_layout();
        let mark = Item {
            id: session.id.clone(),
            title: session.words.clone(),
            kind: NrFileKind::Terminal,
            glyph: None,
            holds_files: false,
            terminal_activity: session.activity,
            terminal_logo: session.logo.to_owned(),
        };
        file_icon(
            window,
            cx,
            &mark,
            frame(left + layout.icon as f32, top + 2.0, 24.0, 24.0),
            ink,
        );
        let (name, caret) = (layout.name as f32, layout.caret as f32);
        let pointed = self.pointed == Some(row);
        let trailing = if pointed { caret - 6.0 } else { caret + 12.0 };
        draw_line(
            window,
            cx,
            &session.words,
            Face::sans(12.0, 400.0),
            ink,
            left + name,
            top + 6.0,
            16.0,
            trailing - name,
            None,
        );
        if pointed {
            let state = close::State::of(self.over_end);
            let end = self.end_frame(view, row);
            close::draw(window, cx, end, state, close::Shown::REST);
        }
    }

    /// Draws row `row`, a past conversation: its agent's mark with no activity, and what it was
    /// about in the muted colour, as something that is not running.
    fn paint_past(&self, window: &mut Window, cx: &mut App, view: Bounds<Pixels>, row: usize) {
        let past = &self.past[row - self.rows.len()];
        let at = self.row_frame(view, row);
        let (left, top) = (f32::from(at.origin.x), f32::from(at.origin.y));
        let ink = color(Token::MutedForeground);
        let layout = nr_column_row_layout();
        let mark = Item {
            id: past.id.clone(),
            title: past.words.clone(),
            kind: NrFileKind::Terminal,
            glyph: None,
            holds_files: false,
            terminal_activity: 0,
            terminal_logo: past.logo.to_owned(),
        };
        file_icon(
            window,
            cx,
            &mark,
            frame(left + layout.icon as f32, top + 2.0, 24.0, 24.0),
            ink,
        );
        let (name, caret) = (layout.name as f32, layout.caret as f32);
        draw_line(
            window,
            cx,
            &past.words,
            Face::sans(12.0, 400.0),
            ink,
            left + name,
            top + 6.0,
            16.0,
            caret + 12.0 - name,
            None,
        );
    }

    fn listen(
        &self,
        view: Bounds<Pixels>,
        hitbox: &Hitbox,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (list, over) = (cx.entity(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && over.is_hovered(window) {
                list.update(cx, |list, cx| list.mouse_down(event, view, cx));
            }
        });
        let list = cx.entity();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                list.update(cx, |list, cx| {
                    list.mouse_move(event.position, view, window, cx)
                });
            }
        });
        let (list, over) = (cx.entity(), hitbox.clone());
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && over.is_hovered(window) {
                list.update(cx, |list, cx| list.scroll(event, cx));
            }
        });
    }
}

impl Render for Sessions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(view) = self.frame else {
            return div();
        };
        let (list, peeking) = (cx.entity(), cx.entity());
        div()
            .absolute()
            .left(view.origin.x)
            .top(view.origin.y)
            .w(view.size.width)
            .h(view.size.height)
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::BlockMouse),
                    move |_, hitbox, window, cx| {
                        list.update(cx, |list, cx| list.paint(view, &hitbox, window, cx))
                    },
                )
                .size_full(),
            )
            // Over the file beside the columns, which is drawn after them.
            .child(deferred(
                canvas(
                    |_, _, _| (),
                    move |_, (), window, cx| {
                        peeking.update(cx, |list, cx| list.draw_peek(view, window, cx))
                    },
                )
                .absolute()
                .size_full(),
            ))
    }
}
