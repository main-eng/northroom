//! The sidebar's sessions list, under the tree (`sessions::list`): the row that starts a
//! session, the drive's open sessions, the ones that need the person first, then the paired
//! computers, each under a heading. Nothing has to be opened to
//! see them.
//!
//! An open session's row shows its mark with its activity, as a terminal's tab does, then the
//! task it reports, in a row as tall as the tree's. A press shows it beside the sidebar; Command-click adds a row to the
//! selection or takes it out, and Shift-click selects the rows from the last one clicked; a
//! right click opens the menu of the selected rows, or of the row alone when it is not among
//! them (`menus::listed_sessions_menu`); the X on the row under the pointer ends it. While
//! something its agent left running in the background goes on, a small still mark is at the
//! row's end, where the X is under the pointer, and the row says what it is while the pointer
//! rests on it. It does not turn: what turns is an agent at work, and this one can be spoken to.
//!
//! The first row starts a session with what was started last. The arrow at its end, where a
//! session's row has its X, lists what it can start, and so does a right click on the row: the
//! arrow is always there, since a list behind a right click alone is one a person has to be
//! told of. A computer's rows start a terminal there or show one of its sessions.
//! Such a row runs its sessions menu entry.
//!
//! The core decides the rows, their order, how tall each is and how tall the list is
//! (`window::sessions_list_height`): half the sidebar, until the line above the list is dragged
//! in the sidebar screen, which sets how much of the sidebar the list takes.

use super::rename::Said;
use super::scroll::Scroller;
use super::{Item, TILE_INSET, asks_for_menu, bar_of, file_icon, hover_bar, selection_bar};
use crate::controls::close;
use crate::core::{c, contains, frame, inset};
use crate::draw::fill;
use crate::icons;
use crate::motion::now;
use crate::text::draw_line;
use crate::theme::{Face, Token, color, mixed};
use gpui::{
    App, Bounds, Context, DispatchPhase, EventEmitter, Hitbox, HitboxBehavior, IntoElement,
    MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, Point, Render, ScrollEvent, Styled, Task,
    Window, canvas, div, prelude::*,
};
use northroom_core::ffi::{NrFileKind, NrRowLayout, nr_list_row_layout};
use northroom_core::menus::ffi::{NrMenu, nr_menu_run};
use northroom_core::sessions::ffi::{sessions_share, show_listed_session};
use northroom_core::sessions::list::{self, Kind, Row};
use northroom_core::terminal::activity::Activity;
use northroom_core::window::{SESSION_ROW_HEIGHT, sessions_list_height, sessions_share_dragged};
use std::time::Duration;

/// What a sessions list asks of the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// A session was shown; the window should refresh.
    Shown,
    /// The core's reply to a row's entry or its X, to be carried out.
    Said(Said),
    /// The row that starts a session was pressed at `at`: a session starts, or with `choose`
    /// (a press on its arrow, or a right click) the person is asked what to start.
    Start { choose: bool, at: Point<Pixels> },
    /// A right click at `at` asks for the menu of the sessions of terminal files `files`: the
    /// selected rows, or the clicked one alone.
    Menu {
        files: Vec<String>,
        at: Point<Pixels>,
    },
    /// The pointer rests on a row with something to say, at these bounds; `None` once it left.
    Tooltip(Option<(Bounds<Pixels>, String)>),
}

#[derive(Default)]
pub struct Sessions {
    rows: Vec<Row>,
    /// The terminal files of the selected sessions, in the order they are listed.
    selected: Vec<String>,
    /// The row a Shift-click selects from: the last one clicked.
    anchor: Option<usize>,
    /// The list's frame in the window; `None` until it is placed.
    frame: Option<Bounds<Pixels>>,
    scroller: Scroller,
    /// The row under the pointer, which shows its X, and whether the pointer is on that X.
    pointed: Option<usize>,
    over_end: bool,
    /// What the row under the pointer says in a tooltip, as the window was last told.
    hint: Option<(Bounds<Pixels>, String)>,
    /// The pointer is on the list, which then keeps its sessions where they are (`list::held`).
    over: bool,
    /// The rows as they are listed once the pointer leaves, while they are held otherwise.
    settled: Option<Vec<Row>>,
    /// When the pointer last moved (`motion::now`), and the wait for it to rest (`rest`).
    moved_at: f64,
    resting: Option<Task<()>>,
}

/// How long the pointer lies still on the list, in seconds, before the rows it holds go to
/// their headings: the person has stopped pointing, as when they read or type in the session
/// they pressed, and a list left as it was would say less and less of what the sessions do.
const REST: f64 = 3.0;
const REST_CHECK: Duration = Duration::from_millis(500);

impl EventEmitter<Event> for Sessions {}

impl Sessions {
    /// Shows `rows` (`sessions::ffi::listed_rows`).
    /// While the pointer is on the list its sessions stay where they are, so a press that makes
    /// a finished session idle does not move the rows under the pointer.
    pub fn show(&mut self, rows: Vec<Row>, cx: &mut Context<Self>) {
        let rows = if self.over {
            let held = list::held(&self.rows, rows.clone());
            self.settled = (held != rows).then_some(rows);
            if self.settled.is_some() && self.resting.is_none() {
                self.resting = Some(cx.spawn(async move |list, cx| {
                    let mut held = true;
                    while held {
                        cx.background_executor().timer(REST_CHECK).await;
                        held = list.update(cx, |list, cx| list.rest(cx)).unwrap_or(false);
                    }
                }));
            }
            held
        } else {
            self.settled = None;
            rows
        };
        self.put(rows, cx);
    }

    /// Lets the held rows go to their headings once the pointer has lain still for `REST`.
    /// Returns whether rows are still held.
    fn rest(&mut self, cx: &mut Context<Self>) -> bool {
        if now() - self.moved_at >= REST {
            self.over = false;
            if let Some(rows) = self.settled.take() {
                self.put(rows, cx);
            }
        }
        if self.settled.is_none() {
            self.resting = None;
        }
        self.settled.is_some()
    }

    fn put(&mut self, rows: Vec<Row>, cx: &mut Context<Self>) {
        if self.rows != rows {
            self.selected
                .retain(|file| rows.iter().any(|row| &row.id == file));
            self.anchor = None;
            self.rows = rows;
            // What it says may have ended, or moved from under the pointer.
            self.hints(None, cx);
            cx.notify();
        }
    }

    /// What the row under the pointer says while the pointer rests on it: what its session's
    /// agent left running. Not on its X, which ends the session.
    fn hint_at(&self, view: Bounds<Pixels>) -> Option<(Bounds<Pixels>, String)> {
        let row = self.pointed.filter(|_| !self.over_end)?;
        let left = &self.rows.get(row)?.left;
        (!left.is_empty()).then(|| (self.row_frame(view, row), left.clone()))
    }

    /// Tells the window the tooltip is `hint`, once for each change: the pointer moves over
    /// other controls too, whose tooltips are not this list's to hide.
    fn hints(&mut self, hint: Option<(Bounds<Pixels>, String)>, cx: &mut Context<Self>) {
        if self.hint != hint {
            self.hint.clone_from(&hint);
            cx.emit(Event::Tooltip(hint));
        }
    }

    /// The list is not drawn for now, so it does not hear the pointer leave.
    pub fn put_away(&mut self, cx: &mut Context<Self>) {
        self.hints(None, cx);
    }

    /// How tall the list is at the foot of a sidebar `column_height` tall.
    pub fn height(&self, column_height: f32) -> f32 {
        let rows = list::height(&self.rows);
        sessions_list_height(rows, f64::from(column_height), sessions_share()) as f32
    }

    /// The share a drag sets when it puts the line above this list `height` above the foot of
    /// a column `column_height` tall (`window::sessions_share_dragged`).
    pub fn dragged_share(&self, height: f32, column_height: f32) -> f64 {
        sessions_share_dragged(f64::from(height), f64::from(column_height))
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
        let top = list::top_of(&self.rows, row) as f32;
        let tall = self.rows.get(row).map_or(SESSION_ROW_HEIGHT, Row::tall) as f32;
        frame(
            f32::from(view.origin.x),
            f32::from(view.origin.y) + top - self.scroller.offset(),
            f32::from(view.size.width),
            tall,
        )
    }

    /// The square of the mark at row `row`'s end: a session's X, or the arrow of the row that
    /// starts one.
    fn end_frame(&self, view: Bounds<Pixels>, row: usize) -> Bounds<Pixels> {
        let at = self.row_frame(view, row);
        let depth = self.rows.get(row).map_or(0, |row| row.depth);
        let caret = layout_of(view, depth).caret as f32;
        frame(
            f32::from(at.origin.x) + caret + 6.0 - close::SIDE / 2.0,
            f32::from(at.origin.y) + (f32::from(at.size.height) - close::SIDE) / 2.0,
            close::SIDE,
            close::SIDE,
        )
    }

    /// Whether `row` has a mark at its end that takes a press of its own (`end_frame`).
    fn has_end(row: &Row) -> bool {
        !row.ends.is_empty() || row.kind == Kind::Start
    }

    /// The row at `at` that takes a press: a heading takes none.
    fn row_at(&self, view: Bounds<Pixels>, at: Point<Pixels>) -> Option<usize> {
        (0..self.count())
            .find(|&row| contains(&self.row_frame(view, row), at))
            .filter(|&row| self.rows[row].kind != Kind::Heading)
    }

    /// Runs sessions menu entry `entry`, as choosing it in a menu does, and hands the core's
    /// reply on.
    fn run(entry: &str, cx: &mut Context<Self>) {
        let entry = c(entry);
        // SAFETY: a NUL-terminated string.
        let effect = unsafe { nr_menu_run(NrMenu::Sessions, entry.as_ptr()) };
        cx.emit(Event::Said(Said::of(&effect)));
        cx.emit(Event::Shown);
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, view: Bounds<Pixels>, cx: &mut Context<Self>) {
        cx.stop_propagation();
        self.hints(None, cx);
        let Some((row, pressed)) = self
            .row_at(view, event.position)
            .and_then(|row| Some((row, self.rows.get(row)?.clone())))
        else {
            return;
        };
        let (menu, left) = (asks_for_menu(event), event.button == MouseButton::Left);
        let on_end =
            Self::has_end(&pressed) && contains(&self.end_frame(view, row), event.position);
        match pressed.kind {
            Kind::Session => self.press_session(row, &pressed, on_end, event, cx),
            Kind::Start if menu || left => {
                let end = self.end_frame(view, row);
                cx.emit(Self::start(menu, on_end, event.position, end));
            }
            Kind::Entry if left && !menu => Self::run(&pressed.entry, cx),
            Kind::Start | Kind::Entry | Kind::Heading => {}
        }
    }

    /// What a press at `at` on the row that starts a session asks for: a right click (`menu`)
    /// lists what it can start at the pointer, and a press on its arrow (`on_end`, the square
    /// `end`) lists it beside the arrow, which stays in sight; any other press starts one.
    fn start(menu: bool, on_end: bool, at: Point<Pixels>, end: Bounds<Pixels>) -> Event {
        let beside = Point {
            x: end.right(),
            y: end.top(),
        };
        Event::Start {
            choose: menu || on_end,
            at: if on_end && !menu { beside } else { at },
        }
    }

    /// A press on open session `session`'s row `row`: its menu, a change of the selection, its
    /// X (`on_end`), or showing it.
    fn press_session(
        &mut self,
        row: usize,
        session: &Row,
        on_end: bool,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) {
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
        self.selected.clear();
        self.anchor = Some(row);
        cx.notify();
        if on_end {
            Self::run(&session.ends, cx);
        } else {
            show_listed_session(&session.id);
            cx.emit(Event::Shown);
        }
    }

    /// Command-click on session `row` adds it to the selection or takes it out; Shift-click
    /// (`range`) selects the sessions from the anchor to it, as the tree's rows do.
    fn select(&mut self, row: usize, range: bool) {
        let sessions = |from: usize, to: usize| -> Vec<String> {
            self.rows[from..=to]
                .iter()
                .filter(|row| row.kind == Kind::Session)
                .map(|row| row.id.clone())
                .collect()
        };
        match self.anchor.filter(|_| range) {
            Some(anchor) => self.selected = sessions(anchor.min(row), anchor.max(row)),
            None => {
                let id = self.rows[row].id.clone();
                if let Some(at) = self.selected.iter().position(|each| *each == id) {
                    self.selected.remove(at);
                } else {
                    self.selected.push(id);
                    // Kept in the order the rows are listed.
                    let listed = sessions(0, self.rows.len() - 1);
                    self.selected
                        .sort_by_key(|each| listed.iter().position(|listed| listed == each));
                }
                self.anchor = Some(row);
            }
        }
    }

    /// Whether row `row` is drawn selected: one of the selection, else, with none, the session
    /// the tab shows.
    fn lit(&self, row: usize) -> bool {
        self.rows.get(row).is_some_and(|session| {
            if session.kind != Kind::Session {
                false
            } else if self.selected.is_empty() {
                session.shown
            } else {
                self.selected.contains(&session.id)
            }
        })
    }

    /// The row under a pointer at `at`, and whether the pointer is on the mark at that row's
    /// end; none when the pointer is not over the list (`over`).
    fn under(&self, view: Bounds<Pixels>, at: Point<Pixels>, over: bool) -> (Option<usize>, bool) {
        let pointed = self.row_at(view, at).filter(|_| over);
        let over_end = pointed.is_some_and(|row| {
            Self::has_end(&self.rows[row]) && contains(&self.end_frame(view, row), at)
        });
        (pointed, over_end)
    }

    fn mouse_move(
        &mut self,
        at: Point<Pixels>,
        view: Bounds<Pixels>,
        over: bool,
        cx: &mut Context<Self>,
    ) {
        (self.over, self.moved_at) = (over, now());
        if let Some(rows) = self.settled.take_if(|_| !over) {
            self.put(rows, cx);
        }
        let under = self.under(view, at, over);
        if (self.pointed, self.over_end) != under {
            (self.pointed, self.over_end) = under;
            cx.notify();
        }
        self.hints(self.hint_at(view), cx);
    }

    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if self.scroller.wheel(event, now()) {
            self.hints(None, cx);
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
        self.scroller
            .set_extent(f32::from(view.size.height), list::height(&self.rows) as f32);
        // The rows move under a pointer that stays still, when one ends or the list scrolls:
        // what is under it is found again each time the list is drawn.
        (self.pointed, self.over_end) =
            self.under(view, window.mouse_position(), hitbox.is_hovered(window));
        // The sidebar's hairlines: above the list and at its right.
        let (left, top) = (f32::from(view.origin.x), f32::from(view.origin.y));
        let (wide, tall) = (f32::from(view.size.width), f32::from(view.size.height));
        let hairline = mixed(Token::Foreground, 0.06);
        fill(window, frame(left, top, wide, 1.0), hairline);
        // A pane of glass has an edge of its own.
        if !crate::scene::live() {
            fill(window, frame(left + wide - 1.0, top, 1.0, tall), hairline);
        }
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

    /// Draws row `row`: its mark or glyph in the 24 pt slot a tree row uses, where a tree row
    /// has it, then its words where a tree row has its name, and its X and the hover bar while
    /// the pointer is on it; the session the tab shows has the selection's bar. The row that
    /// starts a session has its arrow always. A heading is its words alone, small and muted.
    fn paint_row(&self, window: &mut Window, cx: &mut App, view: Bounds<Pixels>, row: usize) {
        let Some(shown) = self.rows.get(row) else {
            return;
        };
        let at = self.row_frame(view, row);
        let (left, top) = (f32::from(at.origin.x), f32::from(at.origin.y));
        // A row of another computer's drive steps in by its depth, as a tree's row does.
        let layout = layout_of(view, shown.depth);
        let (name, caret) = (left + layout.name as f32, left + layout.caret as f32);
        if shown.kind == Kind::Heading {
            paint_heading(window, cx, shown, &layout, left, top);
            return;
        }
        let bar = bar_of(at, layout.gap as f32);
        let ink = self.paint_bar(window, bar, row, shown.quiet);
        let tall = f32::from(at.size.height);
        let slot = frame(
            left + layout.icon as f32,
            top + (tall - 24.0) / 2.0,
            24.0,
            24.0,
        );
        paint_mark(window, cx, shown, slot, ink);
        let marked = self.shows_end(row);
        let runs = !marked && !shown.left.is_empty();
        let trailing = if marked || runs {
            caret - 6.0
        } else {
            caret + 12.0
        };
        draw_line(
            window,
            cx,
            &shown.words,
            Face::sans(12.0, 400.0),
            ink,
            name,
            top + (tall - 16.0) / 2.0,
            16.0,
            trailing - name,
            None,
        );
        if marked {
            self.paint_end(window, cx, view, row, shown.kind == Kind::Start);
        }
        if runs {
            let end = inset(self.end_frame(view, row), RUNS_INSET, RUNS_INSET);
            let ink = color(Token::MutedForeground);
            icons::draw(window, cx, icons::Glyph::TerminalWindow, end, ink);
        }
    }

    /// Whether row `row` shows the mark at its end now: the row that starts a session its
    /// arrow, always, and a session its X while the pointer is on its row.
    fn shows_end(&self, row: usize) -> bool {
        self.rows.get(row).is_some_and(|shown| {
            shown.kind == Kind::Start || (self.pointed == Some(row) && !shown.ends.is_empty())
        })
    }

    /// Draws the mark at row `row`'s end (`end_frame`): the arrow that lists what a session
    /// can start with (`chooses`), or a session's X.
    fn paint_end(
        &self,
        window: &mut Window,
        cx: &mut App,
        view: Bounds<Pixels>,
        row: usize,
        chooses: bool,
    ) {
        let state = close::State::of(self.pointed == Some(row) && self.over_end);
        let glyph = if chooses {
            icons::Glyph::CaretDown
        } else {
            icons::Glyph::Close
        };
        let end = self.end_frame(view, row);
        close::draw_mark(window, cx, glyph, end, state, close::Shown::REST);
    }

    /// Draws the bar behind row `row`, the selection's or the hover's, and gives the colour
    /// its mark and words are drawn in.
    fn paint_bar(
        &self,
        window: &mut Window,
        bar: Bounds<Pixels>,
        row: usize,
        quiet: bool,
    ) -> gpui::Hsla {
        let pointed = self.pointed == Some(row);
        if self.lit(row) {
            selection_bar(window, bar);
            return color(Token::AccentForeground);
        }
        if pointed {
            hover_bar(window, bar);
        }
        color(if quiet && !pointed {
            Token::MutedForeground
        } else {
            Token::Foreground
        })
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
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                let over = over.is_hovered(window);
                list.update(cx, |list, cx| {
                    list.mouse_move(event.position, view, over, cx);
                });
            }
        });
        let (list, over) = (cx.entity(), hitbox.clone());
        // A scroll is the list's under the pointer though the keys were used last: GPUI calls
        // nothing hovered then.
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && over.should_handle_scroll(window) {
                list.update(cx, |list, cx| list.scroll(event, cx));
            }
        });
    }
}

/// The layout of a row `depth` folders deep in the list at `view`, as wide as the sidebar.
fn layout_of(view: Bounds<Pixels>, depth: u32) -> NrRowLayout {
    nr_list_row_layout(depth, f64::from(f32::from(view.size.width)))
}

/// Draws a heading row's words, small and muted, from the row's `left` and `top` across its
/// `layout`, starting where the tiles of the marks under it start. The heading over the
/// sessions that need the person is in their mark's colour, the one worth seeing first.
fn paint_heading(
    window: &mut Window,
    cx: &mut App,
    shown: &Row,
    layout: &NrRowLayout,
    left: f32,
    top: f32,
) {
    let face = Face::sans(11.0, 500.0);
    let calls = Activity::numbered(shown.activity) == Some(Activity::NeedsYou);
    let ink = color(if calls {
        Token::StatusWarning
    } else {
        Token::MutedForeground
    });
    let x = left + layout.icon as f32 + TILE_INSET;
    let room = layout.caret as f32 + 12.0 - x + left;
    // In the skin's heading face when it brings one (ADR-0027), set by the platform.
    if let Some(family) = crate::fonts::heading_family(cx) {
        let heading = crate::text::PlatformFace {
            family,
            size: HEADING_POINTS,
        };
        let (ascent, descent) = heading.metrics(cx);
        let baseline = top + 3.0 + (16.0 + ascent - descent) / 2.0;
        let clip = Bounds {
            origin: gpui::point(gpui::px(x), gpui::px(top)),
            size: gpui::size(gpui::px(room.max(0.0)), gpui::px(22.0)),
        };
        window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| {
            heading.paint(window, cx, &shown.words, ink, x, baseline);
        });
        return;
    }
    draw_line(
        window,
        cx,
        &shown.words,
        face,
        ink,
        x,
        top + 3.0,
        16.0,
        room,
        None,
    );
}

/// A heading in the skin's heading face is set at this size, a display face reading small at the
/// list's own 11 points.
const HEADING_POINTS: f32 = 14.0;

/// How far inside the square at a row's end the mark of what a session left running is, so it
/// is as large as the X that takes its place.
const RUNS_INSET: f32 = 4.0;

/// Draws a row's glyph in `slot`, or with none the mark of the terminal it stands for.
fn paint_mark(
    window: &mut Window,
    cx: &mut App,
    shown: &Row,
    slot: Bounds<Pixels>,
    ink: gpui::Hsla,
) {
    match shown.glyph {
        Some(glyph) => icons::draw(window, cx, glyph, inset(slot, 4.0, 4.0), ink),
        None => {
            let mark = Item {
                id: shown.id.clone(),
                title: shown.words.clone(),
                kind: NrFileKind::Terminal,
                glyph: None,
                use_icon: false,
                holds_files: false,
                terminal_activity: shown.activity,
                terminal_logo: shown.logo.to_owned(),
            };
            file_icon(window, cx, &mark, slot, ink);
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{point, px, size};

    #[test]
    fn the_arrow_lists_what_starts_beside_itself_and_a_plain_press_starts() {
        let end = Bounds::new(point(px(213.0), px(770.0)), size(px(20.0), px(20.0)));
        let pointer = point(px(100.0), px(780.0));
        let asked = |choose, at| Event::Start { choose, at };
        assert_eq!(
            Sessions::start(false, false, pointer, end),
            asked(false, pointer)
        );
        // A press on the arrow lists beside it, so the arrow stays in sight.
        let beside = point(px(233.0), px(770.0));
        assert_eq!(
            Sessions::start(false, true, pointer, end),
            asked(true, beside)
        );
        // A right click lists at the pointer, on the arrow too.
        for on_end in [false, true] {
            assert_eq!(
                Sessions::start(true, on_end, pointer, end),
                asked(true, pointer)
            );
        }
    }

    #[test]
    fn the_row_that_starts_a_session_has_its_arrow_always_and_a_session_its_x_when_pointed() {
        let session = Row {
            kind: Kind::Session,
            id: "t1".to_owned(),
            ends: "end:t1".to_owned(),
            glyph: None,
            ..Row::start("Fix the login")
        };
        let mut list = Sessions {
            rows: vec![Row::start("New session"), session],
            ..Sessions::default()
        };
        assert!(Sessions::has_end(&list.rows[0]) && Sessions::has_end(&list.rows[1]));
        assert_eq!((list.shows_end(0), list.shows_end(1)), (true, false));
        list.pointed = Some(1);
        assert_eq!((list.shows_end(0), list.shows_end(1)), (true, true));
        assert!(!list.shows_end(2), "past the rows");
    }

    #[test]
    fn a_row_says_what_its_session_left_running_but_not_on_its_x() {
        let view = frame(0.0, 0.0, 240.0, 300.0);
        let row = |id: &str, left: &str| Row {
            left: left.to_owned(),
            ..Row::session(id, id.to_owned(), format!("end:{id}"))
        };
        let mut list = Sessions {
            rows: vec![row("a", "Running: Build"), row("b", "")],
            ..Sessions::default()
        };
        let said = |list: &Sessions| list.hint_at(view).map(|(_, words)| words);
        assert_eq!(said(&list), None);
        list.pointed = Some(0);
        assert_eq!(said(&list).as_deref(), Some("Running: Build"));
        list.over_end = true;
        assert_eq!(said(&list), None);
        (list.pointed, list.over_end) = (Some(1), false);
        assert_eq!(said(&list), None);
    }
}
