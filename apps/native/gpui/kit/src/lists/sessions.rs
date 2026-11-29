//! The sessions list at the bottom of the window's first column: every open terminal's session
//! (`sessions::ffi::listed_sessions`), the ones that need the person first. A row shows the
//! session's mark with its activity, as a terminal's row and tab do, then the task it reports.
//! A press shows the session beside the columns. The core lays the list out
//! (`NrWindowLayout::sessions`) and decides the rows and their order.

use super::scroll::Scroller;
use super::{Item, file_icon, selection_bar};
use crate::core::{contains, frame};
use crate::draw::fill;
use crate::motion::now;
use crate::text::draw_line;
use crate::theme::{Face, Token, color, mixed};
use gpui::{
    App, Bounds, Context, DispatchPhase, EventEmitter, Hitbox, HitboxBehavior, IntoElement,
    MouseButton, MouseDownEvent, Pixels, Point, Render, ScrollEvent, Styled, Window, canvas, div,
    prelude::*,
};
use northroom_core::ffi::{NrFileKind, nr_column_row_layout};
use northroom_core::sessions::ffi::{ListedSession, listed_sessions, show_listed_session};
use northroom_core::window::{SESSION_ROW_HEIGHT, SESSIONS_INSET};

/// A session was shown; the window should refresh.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown;

pub struct Sessions {
    rows: Vec<ListedSession>,
    /// The list's frame in the window; `None` while it is not drawn.
    frame: Option<Bounds<Pixels>>,
    scroller: Scroller,
}

impl EventEmitter<Shown> for Sessions {}

impl Default for Sessions {
    fn default() -> Self {
        Self::new()
    }
}

impl Sessions {
    pub fn new() -> Self {
        Self {
            rows: Vec::new(),
            frame: None,
            scroller: Scroller::default(),
        }
    }

    /// Reads the sessions again. Returns how many there are, which the layout asks for.
    pub fn reload(&mut self) -> usize {
        self.rows = listed_sessions();
        self.rows.len()
    }

    /// Places the list at `frame`, or hides it.
    pub fn place(&mut self, frame: Option<Bounds<Pixels>>, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            cx.notify();
        }
    }

    /// The list's frame in the window while it is drawn.
    pub fn frame(&self) -> Option<Bounds<Pixels>> {
        self.frame
    }

    /// What each row says, top to bottom, for a check.
    pub fn words(&self) -> Vec<String> {
        self.rows.iter().map(|row| row.words.clone()).collect()
    }

    /// The window point at the middle of the row saying `words`, for a check.
    pub fn point_of(&self, words: &str) -> Option<Point<Pixels>> {
        let row = self.rows.iter().position(|row| row.words == words)?;
        Some(self.row_frame(self.frame?, row).center())
    }

    fn row_frame(&self, view: Bounds<Pixels>, row: usize) -> Bounds<Pixels> {
        frame(
            f32::from(view.origin.x),
            f32::from(view.origin.y)
                + SESSIONS_INSET as f32
                + row as f32 * SESSION_ROW_HEIGHT as f32
                - self.scroller.offset(),
            f32::from(view.size.width),
            SESSION_ROW_HEIGHT as f32,
        )
    }

    fn row_at(&self, view: Bounds<Pixels>, at: Point<Pixels>) -> Option<usize> {
        (0..self.rows.len()).find(|&row| contains(&self.row_frame(view, row), at))
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, view: Bounds<Pixels>, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        if let Some(row) = self.row_at(view, event.position) {
            show_listed_session(&self.rows[row].id);
            cx.emit(Shown);
        }
        cx.stop_propagation();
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
            self.rows.len() as f32 * SESSION_ROW_HEIGHT as f32 + 2.0 * SESSIONS_INSET as f32,
        );
        fill(window, view, color(Token::Background));
        // The same hairlines as a column's edge: above the list and at its right.
        let (left, top) = (f32::from(view.origin.x), f32::from(view.origin.y));
        let (wide, tall) = (f32::from(view.size.width), f32::from(view.size.height));
        let hairline = mixed(Token::Foreground, 0.06);
        fill(window, frame(left, top, wide, 1.0), hairline);
        fill(window, frame(left + wide - 1.0, top, 1.0, tall), hairline);
        window.with_content_mask(Some(gpui::ContentMask { bounds: view }), |window| {
            for row in 0..self.rows.len() {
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
    /// then its words; the session the tab shows has the selection's bar.
    fn paint_row(&self, window: &mut Window, cx: &mut App, view: Bounds<Pixels>, row: usize) {
        let session = &self.rows[row];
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
        draw_line(
            window,
            cx,
            &session.words,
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
        let list = cx.entity();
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
    }
}
