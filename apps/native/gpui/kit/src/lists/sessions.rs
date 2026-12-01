//! A column's sessions list, at its bottom: the open terminals' sessions that run in the
//! column's folder (`sessions::ffi::listed_sessions`), the ones that need the person first. A
//! row shows the session's mark with its activity, as a terminal's tab does, then the task it
//! reports. A press on a session shows it beside the columns; Command-click adds a row to the
//! selection or takes it out, and Shift-click selects the rows from the last one clicked; a
//! right click opens the menu of the selected rows, or of the row alone when it is not among
//! them (`menus::listed_sessions_menu`); the X on the row under the pointer ends it, and that row's session is glanced at beside the list (what its agent said last, or
//! its terminal's last lines), as a row of the sessions menu is (`menu::draw_peek_beside`). The core decides the rows, their order and their column, and how tall the list is
//! (`window::sessions_list_height`); the line above the list is dragged in the columns screen,
//! which sets how much of the column the lists may take.

use super::rename::Said;
use super::scroll::Scroller;
use super::{Item, asks_for_menu, file_icon, hover_bar, selection_bar};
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
    ListedSession, end_listed_session_entry, sessions_share, show_listed_session,
};
use northroom_core::sessions::peek;
use northroom_core::window::{
    SESSION_ROW_HEIGHT, SESSIONS_INSET, sessions_list_height, sessions_share_dragged,
};

/// What a sessions list asks of the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A session was shown; the window should refresh.
    Shown,
    /// The core's reply to ending a session, to be carried out.
    Said(Said),
    /// A right click at `at` asks for the menu of the sessions of terminal files `files`: the
    /// selected rows, or the clicked one alone.
    Menu {
        files: Vec<String>,
        at: Point<Pixels>,
    },
}

#[derive(Default)]
pub struct Sessions {
    rows: Vec<ListedSession>,
    /// The terminal files of the selected rows, in the order they are listed.
    selected: Vec<String>,
    /// The row a Shift-click selects from: the last one clicked.
    anchor: Option<usize>,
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
    pub fn show(&mut self, rows: Vec<ListedSession>, cx: &mut Context<Self>) {
        if self.rows != rows {
            self.selected
                .retain(|file| rows.iter().any(|row| &row.id == file));
            self.anchor = None;
            self.rows = rows;
            self.pointed = None;
            self.over_end = false;
            self.peek = None;
            cx.notify();
        }
    }

    /// How tall the list is at the bottom of a column `column_height` tall; 0 with no rows.
    pub fn height(&self, column_height: f32) -> f32 {
        sessions_list_height(self.count(), f64::from(column_height), sessions_share()) as f32
    }

    /// The share a drag sets when it puts the line above this list `height` above the foot of
    /// a column `column_height` tall (`window::sessions_share_dragged`).
    pub fn dragged_share(&self, height: f32, column_height: f32) -> f64 {
        sessions_share_dragged(self.count(), f64::from(height), f64::from(column_height))
    }

    /// How many rows the list has.
    fn count(&self) -> usize {
        self.rows.len()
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
        let Some((row, session)) = self
            .row_at(view, event.position)
            .and_then(|row| Some((row, self.rows.get(row)?)))
        else {
            return;
        };
        if asks_for_menu(event) {
            let files = if self.selected.contains(&session.id) {
                self.selected.clone()
            } else {
                vec![session.id.clone()]
            };
            cx.emit(Event::Menu {
                files,
                at: event.position,
            });
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        if event.modifiers.platform || event.modifiers.shift {
            self.select(row, event.modifiers.shift);
            cx.notify();
            return;
        }
        let (file, ends) = (
            session.id.clone(),
            contains(&self.end_frame(view, row), event.position),
        );
        self.selected.clear();
        self.anchor = Some(row);
        cx.notify();
        if ends {
            let entry = c(&end_listed_session_entry(&file));
            // SAFETY: a NUL-terminated string.
            let effect = unsafe { nr_menu_run(NrMenu::Sessions, entry.as_ptr()) };
            cx.emit(Event::Said(Said::of(&effect)));
        } else {
            show_listed_session(&file);
        }
        cx.emit(Event::Shown);
    }

    /// Command-click on `row` adds it to the selection or takes it out; Shift-click (`range`)
    /// selects the rows from the anchor to it, as a column's rows do.
    fn select(&mut self, row: usize, range: bool) {
        let ids: Vec<&String> = self.rows.iter().map(|row| &row.id).collect();
        match self.anchor.filter(|_| range) {
            Some(anchor) => {
                let (first, last) = (anchor.min(row), anchor.max(row));
                self.selected = ids[first..=last].iter().map(|id| (*id).clone()).collect();
            }
            None => {
                let id = ids[row];
                if let Some(at) = self.selected.iter().position(|each| each == id) {
                    self.selected.remove(at);
                } else {
                    self.selected.push(id.clone());
                    // Kept in the order the rows are listed.
                    self.selected
                        .sort_by_key(|each| ids.iter().position(|listed| *listed == each));
                }
                self.anchor = Some(row);
            }
        }
    }

    /// Whether row `row` is drawn selected: one of the selection, else, with none, the session
    /// the tab shows.
    fn lit(&self, row: usize) -> bool {
        self.rows.get(row).is_some_and(|session| {
            if self.selected.is_empty() {
                session.shown
            } else {
                self.selected.contains(&session.id)
            }
        })
    }

    fn mouse_move(
        &mut self,
        at: Point<Pixels>,
        view: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let pointed = self.row_at(view, at);
        let over_end = pointed.is_some_and(|row| contains(&self.end_frame(view, row), at));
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
    /// then its words, and its X and the hover bar while the pointer is on it; the session the
    /// tab shows has the selection's bar.
    fn paint_row(&self, window: &mut Window, cx: &mut App, view: Bounds<Pixels>, row: usize) {
        let Some(session) = self.rows.get(row) else {
            return;
        };
        let at = self.row_frame(view, row);
        let (left, top) = (f32::from(at.origin.x), f32::from(at.origin.y));
        let bar = frame(
            left + 4.0,
            top,
            f32::from(at.size.width) - 9.0,
            f32::from(at.size.height),
        );
        let ink = if self.lit(row) {
            // Selected rows next to each other read as one shape.
            let (above, below) = (row > 0 && self.lit(row - 1), self.lit(row + 1));
            selection_bar(window, bar, true, above, below);
            color(Token::AccentForeground)
        } else {
            if self.pointed == Some(row) {
                hover_bar(window, bar);
            }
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
