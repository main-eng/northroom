//! Home's widgets, on their grid. A pin reuses the live HTML screen and its sealed page host.
//! Moving a pin keeps that screen, including the page's input, scroll and JavaScript state.
//!
//! They are moved as on a phone's home screen: one held down for a moment is in the hand, and
//! all of them shake until that is ended. While one is dragged the others make way, so what shows
//! is what letting go would leave. Its corner gives it any size, and a bar in the message box's
//! place has the space between them and ends it. The core has the grid, each one's cells and how
//! they make way (`window::widgets`); here is only what is on its way to its place.

use super::html::{Carried, Html, Place};
use super::{Ask, Screen, on_bubble};
use crate::script::probe::Probe;
use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Bounds, ContentMask, Context, CursorStyle, Entity, EventEmitter, FocusHandle,
    Hitbox, HitboxBehavior, Hsla, InteractiveElement, IntoElement, KeyDownEvent, LineCap,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder,
    PathStyle, Pixels, Point, Render, ScrollEvent, StrokeOptions, Styled, Task, Window, canvas,
    div, point, px, size,
};
use kit::controls::{Frame, Rect};
use kit::draw::{oval, rounded, stroke};
use kit::hosted::Stance;
use kit::nr::{
    NrMenu, NrWindowLayout, edit_widgets, menu_widget, nr_motion_spins, pinned_widgets,
    place_widgets, remove_widget, space_widgets, widgets_space_words,
};
use kit::theme::{Face, Token, color};
use northroom_core::board;
use northroom_core::columns::Widget;
use northroom_core::window::ffi::PinnedWidgets;
use northroom_core::window::widgets::{Cells, Change, Grid, MOST_SPACE, SPACE_STEP, make_way};
use std::rc::Rc;
use std::time::Duration;

/// Only Northroom's fixed token names and sRGB numbers enter this script. A live page can
/// opt into the skin, or keep all of its own colours. Nothing is written to its file.
pub(super) fn skin_script() -> String {
    use std::fmt::Write;
    let mut script = String::from("(() => { const root = document.documentElement;");
    let glass = kit::scene::live();
    for token in Token::ALL {
        let mut rgba = kit::theme::stated(token);
        if glass {
            rgba = on_glass(token, rgba);
        }
        let byte = |value: f32| (value * 255.0).round() as u8;
        let [r, g, b, a] = [rgba.r, rgba.g, rgba.b, rgba.a].map(byte);
        let name = token.name();
        let _ = write!(
            script,
            "root.style.setProperty('--nr-{name}', '#{r:02x}{g:02x}{b:02x}{a:02x}');"
        );
    }
    script.push_str("root.setAttribute('data-nr-widget',''); return null; })()");
    script
}

/// `token` for a page pinned over the skin's glass: a page's ground is the glass itself, and what
/// stands out from it is a little of the text's colour, so any page that takes the skin's colours
/// is of glass without knowing of it.
fn on_glass(token: Token, color: gpui::Rgba) -> gpui::Rgba {
    let share = match token {
        Token::Background | Token::Panel => return gpui::Rgba { a: 0.0, ..color },
        Token::Card | Token::PanelHeader => 0.05,
        Token::Muted | Token::Frame | Token::Secondary | Token::Input | Token::Field => 0.08,
        Token::Accent => 0.12,
        Token::Paper
        | Token::Ink
        | Token::OnAccent
        | Token::Foreground
        | Token::CardForeground
        | Token::PopoverForeground
        | Token::FieldForeground
        | Token::Popover
        | Token::SecondaryForeground
        | Token::AccentForeground
        | Token::MutedForeground
        | Token::Primary
        | Token::Ring
        | Token::StatusInfo
        | Token::PrimaryForeground
        | Token::Cta
        | Token::CtaForeground
        | Token::Destructive
        | Token::StatusSuccess
        | Token::StatusWarning
        | Token::StatusWarningForeground
        | Token::StatusIdle
        | Token::Added
        | Token::Ground
        | Token::Scene
        | Token::Sheet
        | Token::PanelSheet
        | Token::TitleBar
        | Token::Sidebar
        | Token::Border => return color,
    };
    gpui::Rgba {
        a: share,
        ..kit::theme::stated(Token::Foreground)
    }
}

/// How long a press is held, and how far it may stray, for it to pick a widget up.
const HOLD: Duration = Duration::from_millis(450);
const STRAY: f64 = 5.0;
/// How quickly widgets go to their places: each second, all but `e^-RATE` of the way is gone.
const RATE: f64 = 15.0;
/// How far a widget's edge sways to say it can be moved, in points, and how far it bounces.
const SWAY: f64 = 1.5;
const BOUNCE: f64 = 0.6;
/// How often a second the slowest does, and how much oftener the quickest.
const SWAYS: (f64, f64) = (3.7, 0.8);
/// How much larger a widget is while it is held.
const LIFTED: f64 = 1.04;
/// The button that takes a widget off, over its top left corner, and the room the corner that
/// sizes it takes presses in.
const REMOVE: f64 = 24.0;
const CORNER: f64 = 40.0;
/// How thick the handle on that corner is, and how far outside the widget's edge it is.
const GRIP: f32 = 7.0;
const GRIP_OUT: f64 = 2.0;
/// What is on the bar: the button that ends moving them, the two that change the space with its
/// number between them, and the room at the bar's ends.
const DONE: (f64, f64) = (52.0, 28.0);
const STEP: f64 = 28.0;
const NUMBER: f64 = 36.0;
const BAR_IN: f64 = 8.0;
/// The narrowest bar that says what its buttons change.
const SAYS_FROM: f64 = 340.0;

struct Pin {
    file: Widget,
    html: Entity<Html>,
    /// Where it goes, and where it is on the way there; `None` before it was first placed.
    rest: Rect,
    shown: Option<Rect>,
}

/// What the person does with the widget they hold.
#[derive(Clone, Copy)]
enum Act {
    /// Moves it, held so far across and down it, as shares of its size.
    Move { hold: (f64, f64) },
    /// Sizes it by its corner, held so far past that corner.
    Size { past: (f64, f64) },
}

/// A widget held by the pointer, by its place.
struct Held {
    at: usize,
    start: (f64, f64),
    pointer: (f64, f64),
    /// The pointer has gone far enough for it to be a drag.
    drags: bool,
    act: Act,
    /// The cells each widget would have if it were let go now.
    places: Vec<Cells>,
}

/// What a press is on.
#[derive(Clone, Copy, PartialEq)]
enum On {
    Done,
    /// The bar's buttons that change the space, to so much, and the bar between them.
    Space(u16),
    Bar,
    Remove(usize),
    Corner(usize),
    Widget(usize),
    /// Home itself, beside the widgets.
    Home,
}

/// A press that begins moving the widgets if it is held still.
struct Holding {
    start: (f64, f64),
    _waits: Task<()>,
}

#[derive(Default)]
pub struct Widgets {
    pins: Vec<Pin>,
    visible: bool,
    /// The widgets are being moved and sized by hand (`Columns::edit_widgets`).
    edited: bool,
    /// The grid as it is laid on Home.
    grid: Grid,
    /// The whole tab, and the bar the widgets are edited with in it, where the message box is.
    tab: Rect,
    bar: Rect,
    held: Option<Held>,
    holding: Option<Holding>,
    /// When the widgets were last moved on their way, while any is.
    moved: Option<f64>,
    keys: Option<FocusHandle>,
}

fn xy(at: Point<Pixels>) -> (f64, f64) {
    (f64::from(at.x), f64::from(at.y))
}

fn strayed(from: (f64, f64), to: (f64, f64)) -> bool {
    (to.0 - from.0).abs().max((to.1 - from.1).abs()) >= STRAY
}

fn within(rect: Rect, at: (f64, f64)) -> bool {
    (rect.x..rect.max_x()).contains(&at.0) && (rect.y..rect.max_y()).contains(&at.1)
}

/// `from` on its way to `to`, `share` of what is left nearer.
fn nearer(from: Rect, to: Rect, share: f64) -> Rect {
    let step = |from: f64, to: f64| {
        if (to - from).abs() < 0.4 {
            to
        } else {
            from + (to - from) * share
        }
    };
    Rect::new(
        step(from.x, to.x),
        step(from.y, to.y),
        step(from.width, to.width),
        step(from.height, to.height),
    )
}

/// Whether nothing is to move of itself: Reduce Motion, or a check that holds time.
fn still() -> bool {
    !nr_motion_spins(kit::platform::reduce_motion())
}

/// Whether a widget can sway: its page is a view of its own, which can turn, and what shows at
/// the corners it leaves is glass or a plain ground, not a flat picture.
fn sways() -> bool {
    let grounds = kit::scene::live() || color(Token::Ground).a >= 1.0;
    cfg!(target_os = "macos") && grounds && !still()
}

/// How a widget in `frame`, the one at `at`, stands `now` while it can be moved: turned a little
/// one way and the other, and bouncing. Its edge sways as far whatever its size. Each goes at a
/// pace of its own, so no two keep time.
fn shaken(at: usize, frame: Rect, now: f64) -> Stance {
    let reach = frame.width.max(frame.height).max(1.0) / 2.0;
    let apart = at as f64 * 0.618;
    let turn = now * (SWAYS.0 + SWAYS.1 * apart.fract()) + apart;
    let wave = |turn: f64| (turn * std::f64::consts::TAU).sin();
    Stance {
        tilt: wave(turn) * SWAY / reach,
        drop: wave(turn * 1.3) * BOUNCE,
        ..Stance::REST
    }
}

fn remove_button(tile: Rect) -> Rect {
    let out = REMOVE / 3.0;
    Rect::new(tile.x - out, tile.y - out, REMOVE, REMOVE)
}

fn corner(tile: Rect) -> Rect {
    let past = 8.0;
    // A small widget keeps a place to be picked up by.
    let side = |side: f64| CORNER.min(side / 2.0 + past);
    let (width, height) = (side(tile.width), side(tile.height));
    let (x, y) = (tile.max_x() + past, tile.max_y() + past);
    Rect::new(x - width, y - height, width, height)
}

/// The buttons on `bar`: the one that ends it at its right end, and beside it the two that
/// change the space, the one for less first.
fn done_button(bar: Rect) -> Rect {
    let (width, height) = DONE;
    let y = bar.y + (bar.height - height) / 2.0;
    Rect::new(bar.max_x() - BAR_IN - width, y, width, height)
}

fn space_buttons(bar: Rect) -> [Rect; 2] {
    let done = done_button(bar);
    let more = done.x - 2.0 * BAR_IN - STEP;
    [more - NUMBER - STEP, more].map(|x| Rect::new(x, done.y, STEP, STEP))
}

/// The space a press on each of those buttons gives.
fn spaces(space: u16) -> [u16; 2] {
    [
        space.saturating_sub(SPACE_STEP),
        (space + SPACE_STEP).min(MOST_SPACE),
    ]
}

impl Widgets {
    pub fn visible_pages(&self) -> impl Iterator<Item = &Entity<Html>> {
        self.pins
            .iter()
            .filter(|_| self.visible)
            .map(|pin| &pin.html)
    }

    /// Whether the person is moving and sizing them, with the bar where the message box is.
    pub fn edited(&self) -> bool {
        self.visible && self.edited
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        for page in self.visible_pages() {
            page.read(cx).hide();
        }
        self.visible = false;
        self.cancel();
        // Away from Home the widgets are at rest again.
        if self.edited {
            edit_widgets(false);
        }
        cx.notify();
    }

    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.visible_pages().any(|page| {
            page.read(cx)
                .keys(cx)
                .is_some_and(|keys| keys.is_focused(window))
        })
    }

    /// Whether the keys are here for Escape, which ends moving the widgets.
    pub fn waits_for_escape(&self, window: &Window) -> bool {
        self.keys
            .as_ref()
            .is_some_and(|keys| keys.is_focused(window))
    }

    fn screen(&self, file: Widget, window: &mut Window, cx: &mut Context<Self>) -> Pin {
        let kept = self
            .pins
            .iter()
            .find(|pin| pin.file.id == file.id && pin.file.path == file.path);
        let (html, rest, shown) = if let Some(pin) = kept {
            pin.html.update(cx, |html, cx| html.reload(window, cx));
            (pin.html.clone(), pin.rest, pin.shown)
        } else {
            let path = file.path.to_string_lossy();
            let html = cx.new(|cx| Html::new(&path, Place::Widget, window, cx));
            (html, Rect::default(), None)
        };
        Pin {
            file,
            html,
            rest,
            shown,
        }
    }

    fn cancel(&mut self) {
        self.held = None;
        self.holding = None;
    }

    // MARK: Where they are

    /// The cells each pin has, or would have if the held one were let go now.
    fn places(&self) -> Vec<Cells> {
        match &self.held {
            Some(held) => held.places.clone(),
            None => self.cells(),
        }
    }

    /// The cells each pin has.
    fn cells(&self) -> Vec<Cells> {
        self.pins.iter().map(|pin| pin.file.cells).collect()
    }

    /// Gives each pin its place on the grid, and takes each a frame nearer to it.
    fn lay(&mut self) {
        let places = self.places();
        for (pin, cells) in self.pins.iter_mut().zip(places) {
            pin.rest = self.grid.tile(cells);
        }
        let now = kit::motion::now();
        let since = (now - self.moved.unwrap_or(now)).clamp(0.0, 0.05);
        let share = if still() {
            1.0
        } else {
            1.0 - (-since * RATE).exp()
        };
        for at in 0..self.pins.len() {
            let to = self.goes(at);
            let pin = &mut self.pins[at];
            // One in the hand is where the hand is, and only grows or shrinks on its way.
            let from = match (pin.shown, self.held.as_ref().filter(|held| held.at == at)) {
                (Some(shown), Some(held)) if held.drags && matches!(held.act, Act::Move { .. }) => {
                    Rect::new(to.x, to.y, shown.width, shown.height)
                }
                (Some(shown), _) => shown,
                (None, _) => to,
            };
            pin.shown = Some(nearer(from, to, share));
        }
        let moves = (0..self.pins.len()).any(|at| self.pins[at].shown != Some(self.goes(at)));
        self.moved = moves.then_some(now);
    }

    /// Where the pin at `at` is going: its place, or the hand that drags it.
    fn goes(&self, at: usize) -> Rect {
        let rest = self.pins[at].rest;
        match &self.held {
            Some(held) if held.at == at && held.drags => match held.act {
                Act::Move { hold } => Rect::new(
                    held.pointer.0 - hold.0 * rest.width,
                    held.pointer.1 - hold.1 * rest.height,
                    rest.width,
                    rest.height,
                ),
                Act::Size { .. } => rest,
            },
            _ => rest,
        }
    }

    fn lifted(&self, at: usize) -> bool {
        let held = self.held.as_ref().filter(|held| held.at == at);
        held.is_some_and(|held| matches!(held.act, Act::Move { .. }))
    }

    fn carried(&self, at: usize, frame: Rect) -> Carried {
        let lifted = self.lifted(at);
        let stance = if lifted {
            Stance {
                scale: LIFTED,
                ..Stance::REST
            }
        } else if self.edited && sways() {
            shaken(at, frame, kit::motion::now())
        } else {
            Stance::REST
        };
        Carried { stance, lifted }
    }

    // MARK: The pointer

    /// What is at `at`: the buttons over the widgets first, and of two widgets the later one.
    fn on(&self, at: (f64, f64)) -> Option<On> {
        let within = |rect: Rect| within(rect, at);
        let tiles = || self.pins.iter().enumerate().rev();
        let over = |button: fn(Rect) -> Rect| {
            let mut tiles = tiles().filter_map(|(at, pin)| Some((at, pin.shown?)));
            tiles
                .find(|(_, tile)| within(button(*tile)))
                .map(|(at, _)| at)
        };
        if self.edited {
            if let Some(on) = self.on_bar(at) {
                return Some(on);
            }
            if let Some(at) = over(remove_button) {
                return Some(On::Remove(at));
            }
            if let Some(at) = over(corner) {
                return Some(On::Corner(at));
            }
        }
        over(|tile| tile)
            .map(On::Widget)
            .or_else(|| within(self.reach()).then_some(On::Home))
    }

    /// Where presses are heard: Home, and the whole tab while the widgets are edited.
    fn reach(&self) -> Rect {
        if self.edited {
            self.tab
        } else {
            self.grid.room
        }
    }

    /// What is at `at` on the bar.
    fn on_bar(&self, at: (f64, f64)) -> Option<On> {
        if !within(self.bar, at) {
            return None;
        }
        if within(done_button(self.bar), at) {
            return Some(On::Done);
        }
        let buttons = space_buttons(self.bar).into_iter();
        let mut spaces = buttons.zip(spaces(self.grid.space));
        let pressed = spaces.find(|(button, _)| within(*button, at));
        Some(pressed.map_or(On::Bar, |(_, space)| On::Space(space)))
    }

    fn menu(&self, index: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(pin) = self.pins.get(index) else {
            return;
        };
        let file = pin.file.id.clone();
        cx.emit(Ask::Menu {
            which: NrMenu::Widget,
            again: Rc::new(move |_| menu_widget(&file)),
            at,
            below: false,
        });
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = xy(event.position);
        let Some(on) = self.on(at) else { return };
        let left = event.button == MouseButton::Left;
        if event.button == MouseButton::Right || (left && event.modifiers.control) {
            self.press_for_menu(on, event, cx);
        } else if left && self.edited {
            cx.stop_propagation();
            // The second press of two on what takes a widget off meets what was under it.
            if event.click_count < 2 || matches!(on, On::Space(_)) {
                self.press_edited(on, at, cx);
            }
        } else if left {
            self.press_at_rest(on, event, window, cx);
        }
    }

    /// The menu of the widget pressed. With Option held the press is the page's own.
    fn press_for_menu(&mut self, on: On, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let (On::Widget(index) | On::Corner(index) | On::Remove(index)) = on else {
            return;
        };
        if !event.modifiers.alt {
            self.cancel();
            self.menu(index, event.position, cx);
            cx.stop_propagation();
        }
    }

    /// With Option held a widget is picked up at once; else the press has to be held.
    fn press_at_rest(
        &mut self,
        on: On,
        event: &MouseDownEvent,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let at = xy(event.position);
        match on {
            _ if !event.modifiers.alt => self.wait(on, at, window, cx),
            On::Widget(index) => {
                self.take(index, at, cx);
                cx.stop_propagation();
            }
            _ => {}
        }
    }

    fn press_edited(&mut self, on: On, at: (f64, f64), cx: &mut Context<Self>) {
        match on {
            On::Done | On::Home => self.edit(false, cx),
            On::Bar => {}
            On::Space(space) => {
                space_widgets(space);
                cx.emit(Ask::Changed);
            }
            On::Remove(index) => {
                self.cancel();
                remove_widget(&self.pins[index].file.id);
                cx.emit(Ask::Changed);
            }
            On::Corner(index) => {
                let pin = &self.pins[index];
                let tile = pin.shown.unwrap_or(pin.rest);
                let past = (at.0 - tile.max_x(), at.1 - tile.max_y());
                self.hold(index, at, Act::Size { past });
                cx.notify();
            }
            On::Widget(index) => self.take(index, at, cx),
        }
    }

    fn hold(&mut self, at: usize, start: (f64, f64), act: Act) {
        self.holding = None;
        self.held = Some(Held {
            at,
            start,
            pointer: start,
            drags: false,
            act,
            places: self.cells(),
        });
    }

    /// Picks up the pin at `at`, held where the pointer is on it.
    fn take(&mut self, at: usize, start: (f64, f64), cx: &mut Context<Self>) {
        let Some(tile) = self.pins.get(at).map(|pin| pin.shown.unwrap_or(pin.rest)) else {
            return;
        };
        let hold = (
            (start.0 - tile.x) / tile.width.max(1.0),
            (start.1 - tile.y) / tile.height.max(1.0),
        );
        self.hold(at, start, Act::Move { hold });
        cx.notify();
    }

    /// Waits to see whether a press, which the page under it has too, is held still.
    fn wait(&mut self, on: On, start: (f64, f64), window: &Window, cx: &mut Context<Self>) {
        self.holding = Some(Holding {
            start,
            _waits: cx.spawn_in(window, async move |widgets, cx| {
                cx.background_executor().timer(HOLD).await;
                let _ = widgets.update(cx, |widgets, cx| {
                    if widgets.holding.take().is_none() || !widgets.visible {
                        return;
                    }
                    if let On::Widget(at) = on
                        && let Some(pin) = widgets.pins.get(at)
                    {
                        pin.html.read(cx).let_go();
                        widgets.take(at, start, cx);
                    }
                    widgets.edit(true, cx);
                });
            }),
        });
    }

    fn edit(&mut self, on: bool, cx: &mut Context<Self>) {
        edit_widgets(on);
        cx.emit(Ask::Changed);
        cx.notify();
    }

    fn drag(&mut self, at: (f64, f64)) {
        let Some(held) = &mut self.held else { return };
        held.pointer = at;
        held.drags |= strayed(held.start, at);
        if !held.drags {
            return;
        }
        let (from, act) = (held.at, held.act);
        let cells = held.places[from];
        let (to, change) = match act {
            Act::Move { .. } => {
                let tile = self.goes(from);
                (self.grid.moved(cells, (tile.x, tile.y)), Change::Moved)
            }
            Act::Size { past } => {
                let corner = (at.0 - past.0, at.1 - past.1);
                (self.grid.sized(cells, corner), Change::Sized)
            }
        };
        if to == cells {
            return;
        }
        // Where there is no room for all of them, they stay as they last could be.
        let places = make_way(&self.cells(), from, to, change);
        if let (Some(held), Some(places)) = (&mut self.held, places) {
            held.places = places;
        }
    }

    fn release(&mut self, at: (f64, f64), cx: &mut Context<Self>) {
        self.drag(at);
        let Some(held) = self.held.take() else { return };
        if held.drags {
            let ids = self.pins.iter().map(|pin| pin.file.id.clone());
            let places: Vec<(String, Cells)> = ids.zip(held.places).collect();
            place_widgets(&places);
            cx.emit(Ask::Changed);
        }
        cx.notify();
    }

    fn pointer_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let at = xy(event.position);
        let pressed = event.pressed_button == Some(MouseButton::Left);
        if self
            .holding
            .as_ref()
            .is_some_and(|holding| !pressed || strayed(holding.start, at))
        {
            self.holding = None;
        }
        if self.held.is_none() {
            return;
        }
        if pressed {
            self.drag(at);
            cx.stop_propagation();
        } else {
            self.cancel();
        }
        cx.notify();
    }
}

impl EventEmitter<Ask> for Widgets {}

impl Screen for Widgets {
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PinnedWidgets {
            show,
            edited,
            space,
            pages,
        } = pinned_widgets();
        self.grid.space = space;
        if self.edited != edited {
            self.edited = edited;
            if edited {
                let keys = self.keys.get_or_insert_with(|| cx.focus_handle()).clone();
                window.focus(&keys, cx);
            } else {
                self.cancel();
                if self.waits_for_escape(window) {
                    window.blur(cx);
                }
            }
        }
        if !show {
            self.pins.retain(|pin| {
                pages
                    .iter()
                    .any(|file| file.id == pin.file.id && file.path == pin.file.path)
            });
            return;
        }
        if self.pins.iter().map(|pin| &pin.file).ne(&pages) {
            self.cancel();
        }
        self.pins = pages
            .into_iter()
            .map(|page| self.screen(page, window, cx))
            .collect();
        cx.notify();
    }

    fn place(&mut self, home: Bounds<Pixels>, laid: &NrWindowLayout, cx: &mut Context<Self>) {
        let (x, y) = xy(home.origin);
        let (width, height) = xy(home.bottom_right() - home.origin);
        let home = Rect::new(x, y, width, height);
        let tab = &laid.opened;
        self.tab = Rect::new(tab.x, tab.y, tab.width, tab.height);
        self.bar = bar(self.tab);
        if !self.visible || self.grid.room != home {
            // They are carried along with the window, and are in place when Home opens.
            self.grid.room = home;
            self.visible = true;
            for pin in &mut self.pins {
                pin.shown = None;
            }
            cx.notify();
        }
        self.lay();
        for (at, pin) in self.pins.iter().enumerate() {
            let tile = pin.shown.unwrap_or(pin.rest);
            let carried = self.carried(at, tile);
            pin.html.update(cx, |html, cx| {
                html.carry(carried, cx);
                html.place(tile.bounds(), laid, cx);
            });
        }
    }

    fn probe(&self, probe: &mut Probe, window: &Window, cx: &App) {
        if self.has_keys(window, cx) || self.waits_for_escape(window) {
            probe.keys = "WidgetView".to_owned();
        }
    }
}

/// The pointer, over `home`. A press that nothing here takes goes on to the page under it.
fn listen(entity: Entity<Widgets>, home: Hitbox, window: &mut Window, cx: &App) {
    let widgets = entity.read(cx);
    let over = widgets.on(xy(window.mouse_position()));
    let cursor = match (widgets.held.as_ref().map(|held| held.act), over) {
        (Some(Act::Move { .. }), _) => Some(CursorStyle::ClosedHand),
        (Some(Act::Size { .. }), _) => Some(CursorStyle::ResizeUpLeftDownRight),
        (None, Some(On::Corner(_))) => Some(CursorStyle::ResizeUpLeftDownRight),
        (None, Some(On::Done | On::Space(_) | On::Remove(_))) => Some(CursorStyle::PointingHand),
        (None, Some(On::Widget(_))) if widgets.edited || window.modifiers().alt => {
            Some(CursorStyle::OpenHand)
        }
        _ => None,
    };
    if let Some(cursor) = cursor {
        window.set_cursor_style(cursor, &home);
    }
    let (down, over) = (entity.clone(), home.clone());
    on_bubble(window, move |event: &MouseDownEvent, window, cx| {
        if over.is_hovered(window) {
            down.update(cx, |widgets, cx| widgets.press(event, window, cx));
        }
    });
    let moving = entity.clone();
    on_bubble(window, move |event: &MouseMoveEvent, _, cx| {
        moving.update(cx, |widgets, cx| widgets.pointer_moved(event, cx));
    });
    let up = entity.clone();
    on_bubble(window, move |event: &MouseUpEvent, _, cx| {
        if event.button != MouseButton::Left {
            return;
        }
        // The page hears it too: it had the press that was held, and lets go of it (`let_go`).
        up.update(cx, |widgets, cx| {
            widgets.holding = None;
            widgets.release(xy(event.position), cx);
        });
    });
    on_bubble(window, move |_: &ScrollEvent, window, cx| {
        if entity.read(cx).edited && home.should_handle_scroll(window) {
            cx.stop_propagation();
        }
    });
}

impl Widgets {
    fn paint(&self, window: &mut Window, cx: &mut App) {
        let tiles: Vec<(usize, Rect)> = self
            .pins
            .iter()
            .enumerate()
            .filter_map(|(at, pin)| Some((at, pin.shown?)))
            .collect();
        self.paint_landing(window);
        for &(at, tile) in &tiles {
            paint_edge(tile, self.carried(at, tile).stance, window);
        }
        if self.edited {
            self.paint_buttons(&tiles, window);
            paint_bar(self.bar, self.grid.space, window, cx);
        }
        if self.edited && sways() || self.moved.is_some() {
            window.request_animation_frame();
        }
    }

    /// The outline of where the one being moved would land, which nothing draws over the one in
    /// the hand: its page is under all that is drawn here.
    fn paint_landing(&self, window: &mut Window) {
        let moves = |held: &&Held| held.drags && matches!(held.act, Act::Move { .. });
        let Some(held) = self.held.as_ref().filter(moves) else {
            return;
        };
        let pin = &self.pins[held.at];
        let hand = pin.shown.unwrap_or(pin.rest).bounds();
        let grown = f32::from(hand.size.width.max(hand.size.height)) * (LIFTED as f32 - 1.0) / 2.0;
        let hand = kit::core::inset(hand, -grown.ceil(), -grown.ceil());
        let edge = kit::core::inset(pin.rest.bounds(), 1.0, 1.0);
        for bounds in around(self.tab.bounds(), hand) {
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                let line = color(Token::Foreground).alpha(0.45);
                stroke(window, edge, line, kit::scene::RADIUS - 1.0, 2.0);
            });
        }
    }

    /// The buttons and corners the widgets are edited by. One in the hand has none, and covers
    /// those of the widgets it is over.
    fn paint_buttons(&self, tiles: &[(usize, Rect)], window: &mut Window) {
        let lifted = tiles.iter().find(|(at, _)| self.lifted(*at));
        let covered = |button: Rect| lifted.is_some_and(|(_, tile)| overlap(*tile, button));
        for &(at, tile) in tiles.iter().filter(|(at, _)| !self.lifted(*at)) {
            let stance = self.carried(at, tile).stance;
            if !covered(remove_button(tile)) {
                paint_remove(tile, stance, window);
            }
            if !covered(corner(tile)) {
                paint_grip(tile, stance, window);
            }
        }
    }
}

/// The parts of `whole` over, under, left and right of `but`.
fn around(whole: Bounds<Pixels>, but: Bounds<Pixels>) -> [Bounds<Pixels>; 4] {
    let part = |left, top, right, foot| {
        Bounds::from_corners(point(left, top), point(right, foot)).intersect(&whole)
    };
    let (left, right) = (whole.left(), whole.right());
    [
        part(left, whole.top(), right, but.top()),
        part(left, but.bottom(), right, whole.bottom()),
        part(left, but.top(), but.left(), but.bottom()),
        part(but.right(), but.top(), right, but.bottom()),
    ]
}

/// The bar the widgets are edited with in `tab`: the message box's place, which has no use
/// while they are.
fn bar(tab: Rect) -> Rect {
    let area = board::Frame {
        x: tab.x,
        y: tab.y,
        width: tab.width,
        height: tab.height,
    };
    let laid = northroom_core::sessions::begin::place(area, 1).frame;
    Rect::new(laid.x, laid.y, laid.width, laid.height)
}

/// A widget's edge, which glass has of its own.
fn paint_edge(tile: Rect, stance: Stance, window: &mut Window) {
    if kit::scene::live() {
        return;
    }
    if stance == Stance::REST {
        round_corners(tile.bounds(), kit::scene::RADIUS, window);
    } else {
        let edge = card(tile, stance, 0.0, CARD_ALL);
        trace(window, &edge, color(Token::Border), 1.0);
    }
}

fn overlap(one: Rect, other: Rect) -> bool {
    one.x < other.max_x() && other.x < one.max_x() && one.y < other.max_y() && other.y < one.max_y()
}

/// What the buttons and handles over the widgets are of: the theme's text colour, which what is
/// under it shows through a little.
fn handle() -> Hsla {
    color(Token::Foreground).alpha(0.85)
}

/// The handle its bottom right corner is sized by: a thick line round the corner.
fn paint_grip(tile: Rect, stance: Stance, window: &mut Window) {
    let line = card(tile, stance, GRIP_OUT, CARD_CORNER);
    trace(window, &line, handle(), GRIP);
}

fn paint_remove(tile: Rect, stance: Stance, window: &mut Window) {
    let button = remove_button(tile);
    let middle = (button.x + REMOVE / 2.0, button.y + REMOVE / 2.0);
    let middle = turned(tile, stance, middle);
    let around = |wide: f32, tall: f32| Bounds::centered_at(middle, size(px(wide), px(tall)));
    let whole = REMOVE as f32;
    oval(window, around(whole, whole), handle());
    let dash = color(Token::Background).alpha(1.0);
    rounded(window, around(11.0, 2.0), dash, 1.0);
}

/// The bar: what the space is, less and more of it, and the tick that ends it.
fn paint_bar(bar: Rect, space: u16, window: &mut Window, cx: &mut App) {
    let radius = 14.0;
    if !kit::scene::pane(window, bar.bounds(), radius) {
        rounded(window, bar.bounds(), color(Token::Card), radius);
        let edge = kit::core::inset(bar.bounds(), 0.5, 0.5);
        stroke(window, edge, color(Token::Border), radius - 0.5, 1.0);
    }
    let [less, more] = space_buttons(bar);
    let face = Face::sans(13.0, 500.0);
    let mut words = |words: &str, token, x: f64, width: f64| {
        let line = bar.y + (bar.height - 20.0) / 2.0;
        let (x, line, width) = (x as f32, line as f32, width as f32);
        let ink = color(token);
        kit::text::draw_line(window, cx, words, face, ink, x, line, 20.0, width, None);
    };
    if bar.width >= SAYS_FROM {
        let x = bar.x + 2.0 * BAR_IN;
        let room = less.x - BAR_IN - x;
        words(widgets_space_words(), Token::MutedForeground, x, room);
    }
    let number = space.to_string();
    let wide = f64::from(kit::text::width(&number, face));
    let middle = (less.max_x() + more.x) / 2.0;
    words(&number, Token::Foreground, middle - wide / 2.0, NUMBER);
    for ((button, to), signs) in [less, more].into_iter().zip(spaces(space)).zip([1, 2]) {
        // One that would change nothing is faint.
        let shows = if to == space { 0.35 } else { 1.0 };
        let ink = color(Token::Foreground);
        oval(window, button.bounds(), ink.alpha(0.1 * shows));
        let middle = button.bounds().center();
        for (wide, tall) in [(11.0, 1.5), (1.5, 11.0)].into_iter().take(signs) {
            let line = Bounds::centered_at(middle, size(px(wide), px(tall)));
            rounded(window, line, ink.alpha(shows), 0.75);
        }
    }
    let done = done_button(bar);
    let round = (DONE.1 / 2.0) as f32;
    rounded(window, done.bounds(), color(Token::Primary), round);
    let middle = done.bounds().center();
    let tick = [(-5.0, 0.5), (-1.5, 4.5), (5.5, -5.0)]
        .map(|(across, down)| middle + point(px(across), px(down)));
    trace(window, &tick, color(Token::PrimaryForeground), 2.0);
}

/// Where `at` goes when `tile` stands as `stance` says.
fn turned(tile: Rect, stance: Stance, at: (f64, f64)) -> Point<Pixels> {
    let Stance { tilt, scale, drop } = stance;
    let (x, y) = (tile.x + tile.width / 2.0, tile.y + tile.height / 2.0);
    let (across, down) = ((at.0 - x) * scale, (at.1 - y) * scale);
    let (sin, cos) = tilt.sin_cos();
    point(
        px((x + across * cos - down * sin) as f32),
        px((y + across * sin + down * cos + drop) as f32),
    )
}

/// The parts of a widget's edge, in degrees clockwise from its right side: each corner's arc in
/// turn. All of them make the whole edge; the first is the corner that sizes it.
const CARD_ALL: std::ops::Range<usize> = 0..5;
const CARD_CORNER: std::ops::Range<usize> = 0..1;

/// Points along the edge of `tile`'s rounded card, or `out` outside it, over the corners
/// `corners`, bottom right first and clockwise.
fn card(
    tile: Rect,
    stance: Stance,
    out: f64,
    corners: std::ops::Range<usize>,
) -> Vec<Point<Pixels>> {
    let bounds = tile.bounds();
    let shown = kit::core::inset(bounds, 0.5, 0.5);
    let edge = |value: Pixels| f64::from(value);
    let radius = f64::from(kit::scene::RADIUS);
    let (left, top) = (edge(shown.left()) + radius, edge(shown.top()) + radius);
    let (right, bottom) = (edge(shown.right()) - radius, edge(shown.bottom()) - radius);
    let middles = [(right, bottom), (left, bottom), (left, top), (right, top)];
    corners
        .flat_map(|corner| (0..=8).map(move |step| (corner, step)))
        .map(|(corner, step)| {
            let (x, y) = middles[corner % 4];
            let turn = (corner as f64 + f64::from(step) / 8.0) * std::f64::consts::FRAC_PI_2;
            let reach = radius + out;
            let at = (x + reach * turn.cos(), y + reach * turn.sin());
            turned(tile, stance, at)
        })
        .collect()
}

/// Draws a line with round ends through `points`.
fn trace(window: &mut Window, points: &[Point<Pixels>], color: Hsla, width: f32) {
    let Some((first, rest)) = points.split_first() else {
        return;
    };
    let mut line = PathBuilder::stroke(px(width)).with_style(PathStyle::Stroke(StrokeOptions {
        line_width: width,
        line_cap: LineCap::Round,
        ..StrokeOptions::default()
    }));
    line.move_to(*first);
    for point in rest {
        line.line_to(*point);
    }
    if let Ok(line) = line.build() {
        window.paint_path(line, color);
    }
}

/// A page's hole in the window is square. This lays the ground over the hole's corners and an
/// edge along the rounded page. Glass has a rim of its own, and a skin's flat picture, which
/// shows through the ground, keeps its corners.
fn round_corners(page: Bounds<Pixels>, radius: f32, window: &mut Window) {
    let ground = color(Token::Ground);
    if ground.a >= 1.0 {
        // From a corner to its curve is √2 − 1 of the radius. A stroke is centred on its path.
        let over = (radius * 0.42).ceil();
        let around = kit::core::inset(page, -over / 2.0, -over / 2.0);
        stroke(window, around, ground, radius + over / 2.0, over);
    }
    let edge = kit::core::inset(page, 0.5, 0.5);
    stroke(window, edge, color(Token::Border), radius - 0.5, 1.0);
}

impl Render for Widgets {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let placing = cx.entity();
        let painting = cx.entity();
        // The one in the hand is drawn over the others.
        let held = self.held.as_ref().map(|held| held.at);
        let mut pages: Vec<(usize, Entity<Html>)> =
            self.visible_pages().cloned().enumerate().collect();
        pages.sort_by_key(|(at, _)| Some(*at) == held);
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .when_some(self.keys.as_ref().filter(|_| self.edited), |home, keys| {
                home.track_focus(keys).on_key_down(cx.listener(
                    |widgets, event: &KeyDownEvent, _, cx| {
                        if matches!(event.keystroke.key.as_str(), "escape" | "enter") {
                            widgets.edit(false, cx);
                            cx.stop_propagation();
                        }
                    },
                ))
            })
            .children(pages.into_iter().map(|(_, page)| page))
            .child(
                canvas(
                    move |_, window, cx| {
                        let home = placing.read(cx).reach().bounds();
                        window.insert_hitbox(home, HitboxBehavior::Normal)
                    },
                    move |_, home, window, cx| {
                        let widgets = painting.clone();
                        painting.update(cx, |widgets, cx| widgets.paint(window, cx));
                        listen(widgets, home, window, cx);
                    },
                )
                .absolute()
                .size_full(),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// However large a widget is, its edge moves a point or two, and two side by side are soon
    /// not in time.
    #[test]
    fn widgets_shake_a_little_and_out_of_time() {
        for wide in [170.0, 356.0, 728.0] {
            let frame = Rect::new(0.0, 0.0, wide, 170.0);
            let moments = || (0..200).map(|step| f64::from(step) * 0.01);
            let edge = |now: f64| {
                let Stance { tilt, scale, drop } = shaken(1, frame, now);
                assert!(scale == 1.0 && drop.abs() <= BOUNCE);
                (tilt * wide / 2.0).abs()
            };
            let most = moments().map(edge).fold(0.0, f64::max);
            assert!((1.0..=SWAY + 1e-9).contains(&most), "{wide}: {most}");
            let apart = |now: f64| (shaken(0, frame, now).tilt - shaken(1, frame, now).tilt).abs();
            assert!(moments().map(apart).fold(0.0, f64::max) * wide / 2.0 > SWAY);
        }
    }
}
