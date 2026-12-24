//! Home's widgets, on their grid. A pin reuses the live HTML screen and its sealed page host.
//! Moving a pin keeps that screen, including the page's input, scroll and JavaScript state.
//!
//! They are moved as on a phone's home screen: one held down for a moment is in the hand, and
//! all of them shake until that is ended. While one is dragged the others make way, so what shows
//! is what letting go would leave. Its corner gives it any size, and a bar in the message box's
//! place has the space between them and ends it. The core has the grid, each one's cells and how
//! they make way (`window::widgets`); here is only what is on its way to its place.
//!
//! Home has pages of them side by side, turned by a swipe across, by Home itself pulled across
//! with the pointer, by ← and →, by a press on the dots under the message box, and by holding a
//! widget at Home's edge. A page's widgets are laid out where
//! they are once it is in sight, and drawn as far to a side as it is from there (`aside`).

use super::html::{Carried, Html, Place};
use super::{Ask, Screen, on_bubble};
use crate::script::probe::Probe;
use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Bounds, ContentMask, Context, CursorStyle, Entity, EventEmitter, FocusHandle,
    Hitbox, HitboxBehavior, Hsla, InteractiveElement, IntoElement, KeyDownEvent, LineCap,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder,
    PathStyle, Pixels, Point, Render, ScrollDelta, ScrollEvent, StrokeOptions, Styled, Task,
    TouchPhase, Window, canvas, div, point, px, size,
};
use kit::controls::{Frame, Rect};
use kit::draw::{oval, rounded, stroke};
use kit::hosted::Stance;
use kit::nr::{
    NrMenu, NrWindowLayout, edit_widgets, menu_widget, nr_motion_spins, pinned_widgets,
    place_widgets, remove_widget, space_widgets, turn_widgets, widgets_space_words,
};
use kit::theme::{Face, Token, color};
use northroom_core::board;
use northroom_core::columns::Widget;
use northroom_core::window::ffi::PinnedWidgets;
use northroom_core::window::widgets::{Background, Cells, Change, Grid, make_way};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

/// Only Northroom's fixed token names and sRGB numbers enter this script. A live page can
/// opt into the skin, or keep all of its own colours. Nothing is written to its file.
pub(super) fn skin_script(background: &Background) -> String {
    use std::fmt::Write;
    let mut script = String::from("(() => { const root = document.documentElement;");
    let glass = kit::scene::live();
    for token in Token::ALL {
        let mut rgba = kit::theme::stated(token);
        // A solid widget keeps the panel's colour, for what the page paints with it.
        let ground = matches!(token, Token::Background | Token::Panel);
        if glass && !(ground && *background == Background::Solid) {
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
    let _ = write!(
        script,
        "root.setAttribute('data-nr-widget',''); ({GROUND})({}, {}); return null; }})()",
        serde_json::json!(ground_of(background, glass)),
        serde_json::json!(under(background))
    );
    script
}

/// Has the page stand on the CSS background it is given in place of its own, or on its own again
/// when that is null. With a colour `under` it, that is the page's and the background is laid
/// over it, behind everything on the page. A sheet of the app's does it, so what the page says of
/// itself is not lost.
const GROUND: &str = "(ground, under) => { const kept = window.__nrGround;\
    const others = document.adoptedStyleSheets.filter((sheet) => sheet !== kept);\
    if (ground === null) { document.adoptedStyleSheets = others; return }\
    const sheet = new CSSStyleSheet();\
    sheet.insertRule(':root {}'); sheet.insertRule('body { background: none !important }', 1);\
    sheet.cssRules[0].style.setProperty('background', under ?? ground, 'important');\
    if (under !== null) { sheet.insertRule(':root::before { content: \"\" !important; display: block !important; position: fixed !important; inset: 0 !important; z-index: -2147483648 !important; pointer-events: none !important }', 2);\
        sheet.cssRules[2].style.setProperty('background', ground, 'important') }\
    window.__nrGround = sheet; document.adoptedStyleSheets = [...others, sheet] }";

/// `token`'s colour as CSS.
fn css(token: Token) -> String {
    let color = kit::theme::stated(token);
    let [r, g, b] = [color.r, color.g, color.b].map(|part| (part * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Home's ground, for a background of the person's own that lets something through. On a Mac Home
/// itself is behind the page (`html::behind`); elsewhere a page's picture is taken over white.
fn under(background: &Background) -> Option<String> {
    let lets_through = matches!(background, Background::Own(_)) && !cfg!(target_os = "macos");
    lets_through.then(|| css(Token::Ground))
}

/// The CSS a page's own ground gives way to; `None` where the page keeps its own.
fn ground_of(background: &Background, glass: bool) -> Option<String> {
    Some(match background {
        Background::Theme => return None,
        // The pane, or the picture itself, is under the page.
        Background::Glass | Background::Clear if glass => "transparent".to_owned(),
        Background::Glass | Background::Solid => css(Token::Panel),
        Background::Clear => css(Token::Ground),
        Background::Own(own) => own.clone(),
    })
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

gpui::actions!(
    northroom_home,
    [
        /// Turns Home to the page before the one in sight, or after it.
        PageBefore,
        PageAfter,
    ]
);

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
/// How large a page's dot is, and the room each takes presses in across the line it is on.
const DOT: f32 = 6.0;
/// How far the dots' ground over a picture is in from where they take presses.
const DOTS_IN: f32 = 2.0;
const DOT_ROOM: f64 = 16.0;
/// How near Home's side a widget is held, and for how long, for the next page to come.
const EDGE: f64 = 24.0;
const EDGE_HOLD: Duration = Duration::from_millis(600);
/// How much of a page a swipe goes, or how quickly at its end in points a second, to turn it.
const TURNS_AT: f64 = 0.4;
const TURNS_FROM: f64 = 300.0;
/// How much of a swipe past the first or last page is followed.
const PAST_END: f64 = 0.25;
/// How long after its last event a swipe that does not say it ended has: Linux, and a wheel
/// anywhere, say only how far they went.
const QUIET: Duration = Duration::from_millis(120);
/// How far one line of a wheel goes, in points.
const WHEEL_LINE: f64 = 20.0;
/// The longest between two events of one momentum, in seconds.
const MOMENTUM_GAP: f64 = 0.25;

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
    /// A page's dot.
    Dot(u16),
    /// Home itself, beside the widgets.
    Home,
}

/// A press that begins moving the widgets if it is held still.
struct Holding {
    start: (f64, f64),
    _waits: Task<()>,
}

/// A press on Home itself, beside the widgets, which takes the pages along when it is dragged
/// across.
struct Pull {
    start: (f64, f64),
    /// How far across the pointer last was, from when the pages go with it.
    along: Option<f64>,
    /// Let go where it was, it ends the editing it began in.
    ends: bool,
}

/// Two fingers on the trackpad over Home, from when they are put down, or the pointer that pulls
/// Home itself.
#[derive(Clone, Copy, Default)]
enum Swipe {
    /// None are, and the last to be did not turn a page.
    #[default]
    None,
    /// They have not moved yet.
    Begun,
    /// They went up or down first: what is under them scrolls.
    Scrolls,
    /// They went across: the pages go with them, at so many points a second, last at a time.
    Turns { speed: f64, at: f64 },
    /// They were lifted from that, and what comes of their momentum, last at a time, is nobody's.
    Turned { at: f64 },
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
    pull: Option<Pull>,
    /// The page in sight, or on its way there, and how many there are.
    page: u16,
    pages: u16,
    /// Which page Home stands at: between two of them while it is turned.
    stands: f64,
    swipe: Swipe,
    /// The wait for the end of a swipe that does not say when that is (`QUIET`).
    quiet: Option<Task<()>>,
    /// The page to a side that comes when the held widget stays at that side, and the wait.
    beside: Option<(u16, Task<()>)>,
    /// Home is over a skin's picture, where the dots need a ground of their own.
    pictured: Rc<Cell<bool>>,
    /// When the widgets were last moved on their way, while any is.
    moved: Option<f64>,
    keys: Option<FocusHandle>,
    /// The sidebar's tree, which gives the keys up to a press here.
    tree: Option<FocusHandle>,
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

impl Widgets {
    pub fn new(pictured: Rc<Cell<bool>>, tree: Option<FocusHandle>) -> Self {
        Self {
            pictured,
            tree,
            ..Self::default()
        }
    }

    pub fn visible_pages(&self) -> impl Iterator<Item = &Entity<Html>> {
        self.in_sight().map(|(at, _)| &self.pins[at].html)
    }

    /// The pins on the page in sight, or on those it is turned between, and where each shows.
    fn in_sight(&self) -> impl DoubleEndedIterator<Item = (usize, Rect)> + '_ {
        let pins = 0..self.pins.len();
        pins.filter(|_| self.visible)
            .filter_map(|at| Some((at, self.seen(at)?)))
    }

    /// Whether the person is moving and sizing them, with the bar where the message box is.
    pub fn edited(&self) -> bool {
        self.visible && self.edited
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        for pin in &self.pins {
            pin.html.read(cx).hide();
        }
        self.visible = false;
        self.swipe = Swipe::None;
        self.quiet = None;
        self.stands = f64::from(self.page);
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
            pin.html
                .update(cx, |html, cx| html.stand_on(&file.background, cx));
            (pin.html.clone(), pin.rest, pin.shown)
        } else {
            let path = file.path.to_string_lossy();
            let html = cx.new(|cx| Html::new(&path, Place::Widget, window, cx));
            html.update(cx, |html, cx| html.stand_on(&file.background, cx));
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
        self.beside = None;
        if self.pull.take().is_some_and(|pull| pull.along.is_some()) {
            self.swipe = Swipe::None;
        }
    }

    // MARK: Home's pages

    /// Whether Home is in sight and has another page to turn to.
    pub fn has_pages(&self) -> bool {
        self.visible && self.pages > 1
    }

    /// Turns to the page after the one in sight, or before it.
    pub fn step(&mut self, after: bool, window: &mut Window, cx: &mut Context<Self>) {
        let page = if after {
            self.page + 1
        } else {
            self.page.saturating_sub(1)
        };
        self.turn(page, window, cx);
    }

    /// How far from one page to the next is.
    fn stride(&self) -> f64 {
        (self.grid.room.width + f64::from(self.grid.space())).max(1.0)
    }

    /// How far to the right of its place the pin at `at` is drawn.
    fn aside(&self, at: usize) -> f64 {
        if self.in_hand(at) {
            return 0.0;
        }
        let held = self.held.as_ref().map(|held| held.places[at]);
        let cells = held.unwrap_or(self.pins[at].file.cells);
        (f64::from(cells.page) - self.stands) * self.stride()
    }

    /// Whether the pin at `at` is where the hand that drags it is.
    fn in_hand(&self, at: usize) -> bool {
        let held = self.held.as_ref().filter(|held| held.at == at);
        held.is_some_and(|held| held.drags && matches!(held.act, Act::Move { .. }))
    }

    /// Where the pin at `at` is drawn, part of it out of Home or none; `None` out of sight.
    fn seen(&self, at: usize) -> Option<Rect> {
        let tile = self.pins[at].shown?;
        let tile = Rect::new(tile.x + self.aside(at), tile.y, tile.width, tile.height);
        let room = self.grid.room;
        let shows = tile.x < room.max_x() - 1.0 && room.x < tile.max_x() - 1.0;
        (shows || self.in_hand(at)).then_some(tile)
    }

    /// Where the pin at `at`, drawn at `tile`, is cut while its page is turned.
    fn within(&self, at: usize, tile: Rect) -> Option<Bounds<Pixels>> {
        let room = self.grid.room;
        let out = tile.x < room.x || tile.max_x() > room.max_x();
        (out && !self.in_hand(at) && self.turning()).then(|| room.bounds())
    }

    /// Has `page` of `pages` in sight at once when it is another: pages closed up, or it is a new
    /// pin's, and Home does not slide past the rest.
    fn stand_at(&mut self, page: u16, pages: u16) {
        self.pages = pages;
        if self.page != page {
            self.page = page;
            self.stands = f64::from(page);
        }
    }

    fn turning(&self) -> bool {
        self.stands != f64::from(self.page)
    }

    /// Brings `page` in sight. The keys leave a widget that goes.
    fn turn(&mut self, page: u16, window: &mut Window, cx: &mut Context<Self>) {
        let page = page.min(self.pages.saturating_sub(1));
        if page != self.page {
            if self.has_keys(window, cx) {
                window.blur(cx);
            }
            self.page = page;
            turn_widgets(page);
        }
        cx.notify();
    }

    /// Two fingers moved on the trackpad over Home. Whether that was to turn the page, and so is
    /// not for the widget under them.
    fn scrolled(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.pulls() {
            // The pointer has the pages.
            return true;
        }
        let moved = match event.delta {
            ScrollDelta::Pixels(moved) => xy(moved),
            ScrollDelta::Lines(lines) => (
                f64::from(lines.x) * WHEEL_LINE,
                f64::from(lines.y) * WHEEL_LINE,
            ),
        };
        match event.touch_phase {
            TouchPhase::Started => {
                self.quiet = None;
                self.swipe = Swipe::Begun;
            }
            TouchPhase::Moved if self.takes_momentum() => return true,
            TouchPhase::Moved => self.wait_for_quiet(window, cx),
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.lifted_from_swipe(window, cx);
                // The widget under them hears it too: it may have heard them begin.
                return false;
            }
        }
        self.choose_way(moved);
        self.follow(moved.0, cx)
    }

    /// Begins a swipe that did not say it began, and waits for no more of it to come.
    fn wait_for_quiet(&mut self, window: &Window, cx: &mut Context<Self>) {
        if matches!(self.swipe, Swipe::None) {
            self.swipe = Swipe::Begun;
        } else if self.quiet.is_none() {
            return;
        }
        self.end_in_quiet(window, cx);
    }

    /// Ends the swipe once no more of it comes for a while.
    fn end_in_quiet(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.quiet = Some(cx.spawn_in(window, async move |widgets, cx| {
            cx.background_executor().timer(QUIET).await;
            let _ = widgets.update_in(cx, |widgets, window, cx| {
                widgets.quiet = None;
                // No momentum follows: what comes next is another swipe.
                if let Swipe::Turns { speed, .. } = std::mem::take(&mut widgets.swipe) {
                    let page = turns_to(widgets.page, widgets.stands, speed);
                    widgets.turn(page, window, cx);
                }
            });
        }));
    }

    /// Whether what comes now is the momentum of the swipe that turned a page.
    fn takes_momentum(&mut self) -> bool {
        let Swipe::Turned { at } = &mut self.swipe else {
            return false;
        };
        let now = kit::motion::now();
        let takes = now - *at < MOMENTUM_GAP;
        *at = now;
        if !takes {
            // Momentum comes without a break: this is another device's.
            self.swipe = Swipe::None;
        }
        takes
    }

    /// The fingers of a swipe were lifted: the page it went far or quickly enough to comes.
    fn lifted_from_swipe(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Swipe::Turns { speed, at } = self.swipe else {
            // The momentum of a scroll goes on with it. A wheel says nothing of beginning, so
            // what comes after that is another swipe.
            return self.end_in_quiet(window, cx);
        };
        let now = kit::motion::now();
        self.swipe = Swipe::Turned { at: now };
        self.thrown(speed, now - at, window, cx);
    }

    /// The pages, last taken along at `speed` so many seconds ago, were let go: the one they went
    /// far or quickly enough to comes.
    fn thrown(&mut self, speed: f64, ago: f64, window: &mut Window, cx: &mut Context<Self>) {
        // A hand that rested before it let go threw nothing.
        let speed = if ago > 0.1 { 0.0 } else { speed };
        self.turn(turns_to(self.page, self.stands, speed), window, cx);
    }

    /// Whether the pointer takes the pages along.
    fn pulls(&self) -> bool {
        self.pull.as_ref().is_some_and(|pull| pull.along.is_some())
    }

    /// The pointer that pressed Home itself went to `at`. Whether the pages go with it: the first
    /// way it goes is its way to the end, as with a swipe.
    fn pulled(&mut self, at: (f64, f64), cx: &mut Context<Self>) -> bool {
        let Some(pull) = &mut self.pull else {
            return false;
        };
        if let Some(along) = pull.along.replace(at.0) {
            return self.follow(at.0 - along, cx);
        }
        let start = pull.start;
        if !strayed(start, at) {
            pull.along = None;
            return false;
        }
        self.quiet = None;
        self.swipe = Swipe::Begun;
        self.choose_way((at.0 - start.0, at.1 - start.1));
        if !matches!(self.swipe, Swipe::Turns { .. }) {
            self.swipe = Swipe::None;
            self.pull = None;
            return false;
        }
        cx.notify();
        true
    }

    /// Lets go of Home itself. No momentum follows, as it does fingers.
    fn let_go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pull) = self.pull.take() else { return };
        if pull.along.is_none() {
            if pull.ends {
                self.edit(false, cx);
            }
        } else if let Swipe::Turns { speed, at } = std::mem::take(&mut self.swipe) {
            self.thrown(speed, kit::motion::now() - at, window, cx);
        }
    }

    /// The first way the fingers go is the swipe's to its end.
    fn choose_way(&mut self, (across, down): (f64, f64)) {
        if !matches!(self.swipe, Swipe::Begun) || (across, down) == (0.0, 0.0) {
            return;
        }
        let turns = across.abs() > down.abs() && self.pages > 1 && self.held.is_none();
        if !turns {
            self.swipe = Swipe::Scrolls;
            return;
        }
        self.holding = None;
        let at = kit::motion::now();
        self.swipe = Swipe::Turns { speed: 0.0, at };
    }

    /// Takes the pages along with fingers that went `across`, when they turn them.
    fn follow(&mut self, across: f64, cx: &mut Context<Self>) -> bool {
        let Swipe::Turns { speed, at } = &mut self.swipe else {
            return false;
        };
        let now = kit::motion::now();
        let since = (now - *at).max(1.0 / 120.0);
        (*speed, *at) = (*speed * 0.4 - across / since * 0.6, now);
        let last = f64::from(self.pages.saturating_sub(1));
        let past = !(0.0..=last).contains(&self.stands);
        let share = if past { PAST_END } else { 1.0 };
        // One swipe turns one page.
        let from = f64::from(self.page);
        let to = self.stands - across * share / self.stride();
        self.stands = to.clamp(from - 1.0, from + 1.0);
        cx.notify();
        true
    }

    /// Begins to wait for the next page while a widget is dragged at Home's side, or stops.
    fn wait_beside(&mut self, window: &Window, cx: &mut Context<Self>) {
        let next = self.next_beside();
        if self.beside.as_ref().map(|(page, _)| *page) == next {
            return;
        }
        self.beside = next.map(|page| {
            let wait = cx.spawn_in(window, async move |widgets, cx| {
                cx.background_executor().timer(EDGE_HOLD).await;
                let _ = widgets.update_in(cx, |widgets, window, cx| {
                    widgets.beside = None;
                    let Some(at) = widgets.held.as_ref().map(|held| held.pointer) else {
                        return;
                    };
                    widgets.turn(page, window, cx);
                    widgets.drag(at);
                    widgets.wait_beside(window, cx);
                });
            });
            (page, wait)
        });
    }

    /// The page to the side a dragged widget is held at.
    fn next_beside(&self) -> Option<u16> {
        let held = self.held.as_ref().filter(|held| self.in_hand(held.at))?;
        let room = self.grid.room;
        if held.pointer.0 < room.x + EDGE {
            self.page.checked_sub(1)
        } else {
            let next = held.pointer.0 > room.max_x() - EDGE;
            (next && self.page + 1 < self.pages).then_some(self.page + 1)
        }
    }

    /// Where the pages' dots take presses, the first page's first: in the middle of what is left
    /// under the message box. None with a single page.
    fn dots(&self) -> Vec<Rect> {
        if self.pages < 2 || !self.visible {
            return Vec::new();
        }
        let line = northroom_core::sessions::begin::under(framed(self.tab));
        let left = line.x + (line.width - DOT_ROOM * f64::from(self.pages)) / 2.0;
        let dot = |page| {
            let x = left + DOT_ROOM * f64::from(page);
            Rect::new(x, line.y, DOT_ROOM, line.height)
        };
        (0..self.pages).map(dot).collect()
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

    /// Takes the page in sight `share` of what is left nearer to its place, unless fingers have it.
    fn slide(&mut self, share: f64) {
        if matches!(self.swipe, Swipe::Turns { .. }) {
            return;
        }
        let page = f64::from(self.page);
        let left = page - self.stands;
        // Less than half a point from its place it is there.
        let there = left.abs() * self.stride() < 0.5;
        self.stands = if there {
            page
        } else {
            self.stands + left * share
        };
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
        self.slide(share);
        let moves = (0..self.pins.len()).any(|at| self.pins[at].shown != Some(self.goes(at)))
            || self.turning();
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
        // One that is cut is on its way with its page, and does not sway.
        let within = self.within(at, frame);
        let stance = within.map_or(stance, |_| Stance::REST);
        Carried {
            stance,
            within,
            lifted,
        }
    }

    // MARK: The pointer

    /// What is at `at`: the buttons over the widgets first, and of two widgets the later one.
    fn on(&self, at: (f64, f64)) -> Option<On> {
        let within = |rect: Rect| within(rect, at);
        let over = |button: fn(Rect) -> Rect| {
            let mut tiles = self.in_sight().rev();
            tiles
                .find(|(_, tile)| within(button(*tile)))
                .map(|(at, _)| at)
        };
        if let Some(page) = self.dots().into_iter().position(within) {
            return Some(On::Dot(page as u16));
        }
        if self.edited {
            if let Some(on) = self.on_bar(at) {
                return Some(on);
            }
            // They are drawn once the page is there (`paint`).
            let buttons = !self.turning();
            if let Some(at) = over(remove_button).filter(|_| buttons) {
                return Some(On::Remove(at));
            }
            if let Some(at) = over(corner).filter(|_| buttons) {
                return Some(On::Corner(at));
            }
        }
        over(|tile| tile)
            .map(On::Widget)
            .or_else(|| within(self.tab).then_some(On::Home))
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
        let mut spaces = buttons.zip(self.grid.spaces());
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
        let left = event.button == MouseButton::Left;
        let on = self.on(xy(event.position));
        // ⌘Z takes back what is done here, and in the tree what was done to files.
        let tree = self.tree.as_ref().filter(|_| on.is_some());
        // A press on Home itself takes the keys from a widget, so that ← and → turn its pages.
        let from_widget = on == Some(On::Home) && self.has_keys(window, cx);
        if from_widget || tree.is_some_and(|tree| tree.is_focused(window)) {
            window.blur(cx);
        }
        match on {
            Some(On::Dot(page)) => self.press_dot(page, left, window, cx),
            Some(on) => self.press_on(on, event, window, cx),
            None => {}
        }
    }

    fn press_on(
        &mut self,
        on: On,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = xy(event.position);
        let left = event.button == MouseButton::Left;
        if event.button == MouseButton::Right || (left && event.modifiers.control) {
            self.press_for_menu(on, event, cx);
        } else if left && self.edited {
            cx.stop_propagation();
            // The second press of two on what takes a widget off meets what was under it.
            let first = event.click_count < 2;
            if on == On::Home {
                self.press_home(at, first);
            } else if first || matches!(on, On::Space(_)) {
                self.press_edited(on, at, cx);
            }
        } else if left {
            self.press_at_rest(on, event, window, cx);
        }
    }

    /// Home itself is pressed: what `ends` the editing does so once it is let go where it was.
    fn press_home(&mut self, start: (f64, f64), ends: bool) {
        self.pull = Some(Pull {
            start,
            along: None,
            ends,
        });
    }

    fn press_dot(&mut self, page: u16, left: bool, window: &mut Window, cx: &mut Context<Self>) {
        if left {
            self.turn(page, window, cx);
            window.prevent_default();
            cx.stop_propagation();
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
        if on == On::Home {
            self.press_home(at, false);
        }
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
            On::Done => self.edit(false, cx),
            On::Home | On::Bar | On::Dot(_) => {}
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
                let tile = self.seen(index).unwrap_or(self.pins[index].rest);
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
        if at >= self.pins.len() {
            return;
        }
        let tile = self.seen(at).unwrap_or(self.pins[at].rest);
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
                let to = self.grid.moved(cells, (tile.x, tile.y));
                (to.on(self.page), Change::Moved)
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
        self.beside = None;
        let Some(held) = self.held.take() else { return };
        if held.drags {
            let ids = self.pins.iter().map(|pin| pin.file.id.clone());
            let places: Vec<(String, Cells)> = ids.zip(held.places).collect();
            place_widgets(&places);
            cx.emit(Ask::Changed);
        }
        cx.notify();
    }

    fn pointer_moved(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = xy(event.position);
        let pressed = event.pressed_button == Some(MouseButton::Left);
        if self
            .holding
            .as_ref()
            .is_some_and(|holding| !pressed || strayed(holding.start, at))
        {
            self.holding = None;
        }
        if !pressed {
            self.let_go(window, cx);
        } else if self.pulled(at, cx) {
            cx.stop_propagation();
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

impl Widgets {
    /// Editing the widgets begins or ends: its keys are Home's while it lasts.
    fn take_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.edited {
            let keys = self.keys.get_or_insert_with(|| cx.focus_handle()).clone();
            window.focus(&keys, cx);
            return;
        }
        self.cancel();
        if self.waits_for_escape(window) {
            window.blur(cx);
        }
    }
}

impl EventEmitter<Ask> for Widgets {}

impl Screen for Widgets {
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let PinnedWidgets {
            show,
            edited,
            space,
            page: (page, count),
            pages,
        } = pinned_widgets();
        self.grid.space = space;
        let had_keys = self.has_keys(window, cx);
        self.stand_at(page, count);
        if self.edited != edited {
            self.edited = edited;
            self.take_keys(window, cx);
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
        // The keys leave a widget that went out of sight: an agent may have pinned another while
        // the person typed. One still in sight keeps them, though its page has a new number, and
        // so do the edit controls when editing began.
        if had_keys && !self.has_keys(window, cx) && !self.waits_for_escape(window) {
            window.blur(cx);
        }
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
            self.stands = f64::from(self.page);
            cx.notify();
        }
        self.lay();
        for (at, pin) in self.pins.iter().enumerate() {
            let Some(tile) = self.seen(at) else {
                pin.html.read(cx).hide();
                continue;
            };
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
        _ if widgets.pulls() => Some(CursorStyle::ClosedHand),
        (Some(Act::Move { .. }), _) => Some(CursorStyle::ClosedHand),
        (Some(Act::Size { .. }), _) => Some(CursorStyle::ResizeUpLeftDownRight),
        (None, Some(On::Corner(_))) => Some(CursorStyle::ResizeUpLeftDownRight),
        (None, Some(On::Done | On::Space(_) | On::Remove(_) | On::Dot(_))) => {
            Some(CursorStyle::PointingHand)
        }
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
    on_bubble(window, move |event: &MouseMoveEvent, window, cx| {
        moving.update(cx, |widgets, cx| {
            widgets.pointer_moved(event, window, cx);
            widgets.wait_beside(window, cx);
        });
    });
    let up = entity.clone();
    on_bubble(window, move |event: &MouseUpEvent, window, cx| {
        if event.button != MouseButton::Left {
            return;
        }
        // The page hears it too: it had the press that was held, and lets go of it (`let_go`).
        up.update(cx, |widgets, cx| {
            widgets.holding = None;
            widgets.let_go(window, cx);
            widgets.release(xy(event.position), cx);
        });
    });
    listen_to_swipes(entity, home, window);
}

/// Swipes over `home`, which turn its pages, before the page under the pointer has them.
fn listen_to_swipes(entity: Entity<Widgets>, home: Hitbox, window: &mut Window) {
    on_bubble(window, move |event: &ScrollEvent, window, cx| {
        // A swipe that turns a page is followed to its end, wherever the pointer is by then.
        let follows = matches!(entity.read(cx).swipe, Swipe::Turns { .. });
        if !follows && !home.should_handle_scroll(window) {
            return;
        }
        let turns = entity.update(cx, |widgets, cx| widgets.scrolled(event, window, cx));
        if turns || entity.read(cx).edited {
            cx.stop_propagation();
        }
    });
}

impl Widgets {
    fn paint(&self, window: &mut Window, cx: &mut App) {
        let tiles: Vec<(usize, Rect)> = self.in_sight().collect();
        self.paint_landing(window);
        for &(at, tile) in &tiles {
            let Carried { stance, within, .. } = self.carried(at, tile);
            // One that stands on Home itself is no card, but its size shows while it is edited.
            let lined = self.edited || self.pins[at].file.background != Background::Clear;
            paint_edge(cut(tile, within), stance, lined, window);
        }
        self.paint_dots(window);
        if self.edited {
            // On a page that is turned they come with it once it is there.
            if !self.turning() {
                self.paint_buttons(&tiles, window);
            }
            paint_bar(self.bar, self.grid, window, cx);
        }
        if self.edited && sways() || self.moved.is_some() {
            window.request_animation_frame();
        }
    }

    /// A dot for each page, the one in sight full.
    fn paint_dots(&self, window: &mut Window) {
        let dots = self.dots();
        let (Some(first), Some(last)) = (dots.first(), dots.last()) else {
            return;
        };
        if self.pictured.get() {
            // Clear of the message box over it and the window's foot, and glass as the box is.
            let whole = Bounds::from_corners(first.bounds().origin, last.bounds().bottom_right());
            let ground = kit::core::inset(whole, DOTS_IN, DOTS_IN);
            let round = f32::from(ground.size.height) / 2.0;
            if !kit::scene::pane(window, ground, round) {
                rounded(window, ground, color(Token::Panel), round);
            }
        }
        for (dot, page) in dots.iter().zip(0..) {
            // Between two pages each has its share.
            let near = (1.0 - (self.stands - f64::from(page)).abs()).clamp(0.0, 1.0);
            let ink = color(Token::Foreground).alpha(0.28 + 0.6 * near as f32);
            let round = Bounds::centered_at(dot.bounds().center(), size(px(DOT), px(DOT)));
            oval(window, round, ink);
        }
    }

    /// The outline of where the one being moved would land, which nothing draws over the one in
    /// the hand: its page is under all that is drawn here.
    fn paint_landing(&self, window: &mut Window) {
        let moves = |held: &&Held| held.drags && matches!(held.act, Act::Move { .. });
        let Some(held) = self.held.as_ref().filter(moves) else {
            return;
        };
        if held.places[held.at].page != self.page {
            // This page has no room for it: let go, it is on the one it came from.
            return;
        }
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
    let laid = northroom_core::sessions::begin::rests(framed(tab));
    Rect::new(laid.x, laid.y, laid.width, laid.height)
}

fn framed(tab: Rect) -> board::Frame {
    board::Frame {
        x: tab.x,
        y: tab.y,
        width: tab.width,
        height: tab.height,
    }
}

/// The part of `tile` that is `within`.
fn cut(tile: Rect, within: Option<Bounds<Pixels>>) -> Rect {
    let Some(within) = within else { return tile };
    let shows = tile.bounds().intersect(&within);
    let ((x, y), (right, foot)) = (xy(shows.origin), xy(shows.bottom_right()));
    Rect::new(x, y, right - x, foot - y)
}

/// The page a swipe leaves in sight that began on `page` and left Home standing at `stands`,
/// going `speed` points a second towards the pages after it.
fn turns_to(page: u16, stands: f64, speed: f64) -> u16 {
    let gone = stands - f64::from(page);
    // Thrown back the way it came, it stays.
    let thrown = |way: f64| speed * way > TURNS_FROM;
    if (gone > TURNS_AT && !thrown(-1.0)) || (gone > 0.0 && thrown(1.0)) {
        page + 1
    } else if (gone < -TURNS_AT && !thrown(1.0)) || (gone < 0.0 && thrown(-1.0)) {
        page.saturating_sub(1)
    } else {
        page
    }
}

/// A widget's edge, which glass has of its own, and the line along it when `lined`.
fn paint_edge(tile: Rect, stance: Stance, lined: bool, window: &mut Window) {
    if kit::scene::live() {
        return;
    }
    if stance == Stance::REST {
        round_corners(tile.bounds(), kit::scene::RADIUS, window);
        if lined {
            let edge = kit::core::inset(tile.bounds(), 0.5, 0.5);
            let radius = kit::scene::RADIUS - 0.5;
            stroke(window, edge, color(Token::Border), radius, 1.0);
        }
    } else if lined {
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
fn paint_bar(bar: Rect, grid: Grid, window: &mut Window, cx: &mut App) {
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
    let space = grid.space();
    let number = space.to_string();
    let wide = f64::from(kit::text::width(&number, face));
    let middle = (less.max_x() + more.x) / 2.0;
    words(&number, Token::Foreground, middle - wide / 2.0, NUMBER);
    for ((button, to), signs) in [less, more].into_iter().zip(grid.spaces()).zip([1, 2]) {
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

/// A page's hole in the window is square. This lays the ground over the hole's corners. A skin's
/// flat picture, which shows through the ground, keeps its corners.
fn round_corners(page: Bounds<Pixels>, radius: f32, window: &mut Window) {
    let ground = color(Token::Ground);
    if ground.a >= 1.0 {
        // From a corner to its curve is √2 − 1 of the radius. A stroke is centred on its path.
        let over = (radius * 0.42).ceil();
        let around = kit::core::inset(page, -over / 2.0, -over / 2.0);
        stroke(window, around, ground, radius + over / 2.0, over);
    }
}

impl Render for Widgets {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let placing = cx.entity();
        let painting = cx.entity();
        // The one in the hand is drawn over the others.
        let held = self.held.as_ref().map(|held| held.at);
        let mut pages: Vec<(usize, Entity<Html>)> = self
            .in_sight()
            .map(|(at, _)| (at, self.pins[at].html.clone()))
            .collect();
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
                        // One place to press: all of the tab, whose message box is over it.
                        let home = placing.read(cx).tab.bounds();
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

    /// A swipe turns one page, once it has gone far enough or was quick, and never one it was
    /// taken back from.
    #[test]
    fn a_swipe_turns_a_page_by_how_far_or_how_quickly_it_went() {
        for (stands, speed, to) in [
            (1.5, 0.0, 2),
            (1.3, 0.0, 1),
            (1.1, 900.0, 2),
            (1.5, -900.0, 1),
            (0.5, 0.0, 0),
            (0.9, -900.0, 0),
            (0.5, 900.0, 1),
            (1.0, 0.0, 1),
        ] {
            assert_eq!(turns_to(1, stands, speed), to, "{stands} {speed}");
        }
        assert_eq!(turns_to(0, -0.5, -900.0), 0);
    }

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
