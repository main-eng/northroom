//! Drawn menus. The core describes the menu (`menus::Menu`), lays out its rows
//! (`nr_menu_layout`), handles keys and hover (`nr_menu_key`, `nr_menu_hover`) and places it
//! (`nr_menu_place`). This module draws it on the popover surface with a 1 px border and 10 px
//! corners, including submenus, ticks, shortcuts, rows that are slid along a scale
//! (`menus::Slide`) and the core's entrance and exit.
//!
//! As in GPUI Kit's popover and dialog, open menus share one deferred layer at the window
//! origin. Each panel's hitbox blocks the pointer from what is under it, as AppKit's menu window
//! does. A press anywhere else closes every menu and doesn't reach what is under it. The layer
//! takes key focus while a menu is open and returns it on close. A menu over text leaves the focus
//! in the text and hears the keys before it (`open_over_text`).

mod slide;

use crate::core::{c, contains, rect};
use crate::icons::{self, Glyph};
use crate::menu_model::{Check, Entry, Kind, Menu, Slide};
use crate::motion::{Move, Pose, number};
use crate::popover::{Layer, fitted_height, place};
use crate::theme::{Face, Token, color, mixed};
use gpui::{
    App, Bounds, Context, DispatchPhase, Entity, FocusHandle, HitboxBehavior, Hsla, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, Render,
    ScrollDelta, ScrollEvent, Subscription, Task, Window, canvas, div, point, prelude::*, px, size,
};
use northroom_core::ffi::{
    NR_WHEEL_CLICKS, NR_WHEEL_POINTS, NrKey, NrKeyPress, NrMotion, nr_appearance_is_dark,
    nr_wheel_scrolled,
};
use northroom_core::list::row_keys::{Typed, typed_row};
use northroom_core::menus::ffi::{
    NrMenuIntent, NrMenuItem, NrMenuRow, NrMenuRowKind, NrMenuStyle, nr_menu_first_row,
    nr_menu_hover, nr_menu_key, nr_menu_layout, nr_menu_light, nr_menu_replacing_y,
    nr_menu_revealed, nr_menu_stays_lit,
};
use northroom_core::menus::glide::Glide;
pub use northroom_core::menus::keys::Opens;
use northroom_core::menus::layout;
use std::ffi::CString;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// Runs the chosen entry.
pub type Run = Rc<dyn Fn(&Entry, &mut Window, &mut App)>;
/// Rebuilds the menu after an entry that keeps it open.
pub type Again = Rc<dyn Fn(&mut App) -> Menu>;

/// How far a context menu opens from the pointer.
const CONTEXT_GAP: f64 = 2.0;

/// Where one row's parts go, copied from the core's `NrMenuRowPlace`.
#[derive(Clone, Copy, Debug)]
struct Place {
    frame: Bounds<Pixels>,
    selectable: bool,
    check: Bounds<Pixels>,
    icon: Bounds<Pixels>,
    caret: Bounds<Pixels>,
    words: Bounds<Pixels>,
    words_face: Face,
    keys: Bounds<Pixels>,
    keys_face: Face,
    detail: Bounds<Pixels>,
    detail_face: Face,
    /// The scale it is slid along; empty for any other row.
    track: Bounds<Pixels>,
}

/// One drawn row: its entry's index in the menu, its row kind and where its parts go.
#[derive(Clone, Debug)]
struct Row {
    entry: usize,
    kind: NrMenuRowKind,
    place: Place,
    /// How the handle of one that is slid along a scale moves.
    glide: Option<Glide>,
}

impl Row {
    /// A row that shows text and does nothing.
    fn is_label(&self) -> bool {
        self.kind == NrMenuRowKind::Label
    }
}

/// A menu's rows as the core lays them out, and its drawn size in whole points.
struct Laid {
    rows: Vec<Row>,
    /// The core's layout width, before rounding to whole points.
    laid_width: f32,
    width: f32,
    height: f32,
    content_height: f32,
}

/// The row kind of `entry`.
fn kind_of(entry: &Entry) -> NrMenuRowKind {
    match entry.kind {
        Kind::Separator => NrMenuRowKind::Separator,
        Kind::Label => NrMenuRowKind::Label,
        Kind::Item => NrMenuRowKind::Item,
    }
}

/// A row's title, shortcut and detail line for the core, and what one that is slid can be at, one a
/// line; empty for a separator.
fn texts_of(entry: &Entry, kind: NrMenuRowKind) -> [CString; 4] {
    let title = match kind {
        NrMenuRowKind::Separator => "",
        _ => &entry.title,
    };
    // An item has both; a label may show keys that pass through to what is under the menu.
    let (shortcut, detail) = match kind {
        NrMenuRowKind::Item => (entry.shortcut.as_str(), entry.detail.as_str()),
        NrMenuRowKind::Label => (entry.shortcut.as_str(), ""),
        _ => ("", ""),
    };
    let slides = entry.slide.iter().flat_map(Slide::names);
    let slides = slides.collect::<Vec<_>>().join("\n");
    [c(title), c(shortcut), c(detail), c(&slides)]
}

/// The handle of `slide`, at rest where it is.
fn gliding(slide: &Slide) -> Glide {
    Glide::new(slide.steps.len(), slide.at)
}

fn lay_out(menu: &Menu) -> Laid {
    // Hidden entries belong only to the platform menu bar.
    let shown: Vec<(usize, &Entry)> = menu
        .entries
        .iter()
        .enumerate()
        .filter(|(_, entry)| !entry.hidden)
        .collect();
    let kinds: Vec<NrMenuRowKind> = shown.iter().map(|&(_, entry)| kind_of(entry)).collect();
    let item = |kind: NrMenuRowKind| kind == NrMenuRowKind::Item;
    let texts: Vec<[CString; 4]> = shown
        .iter()
        .zip(&kinds)
        .map(|(&(_, entry), &kind)| texts_of(entry, kind))
        .collect();
    let items: Vec<NrMenuItem> = shown
        .iter()
        .zip(&kinds)
        .zip(&texts)
        .map(
            |((&(index, entry), &kind), [title, shortcut, detail, slides])| NrMenuItem {
                kind,
                title: title.as_ptr(),
                shortcut: shortcut.as_ptr(),
                detail: detail.as_ptr(),
                image: item(kind) && entry.icon.is_some(),
                // A row that keeps the menu open toggles its tick in place, so it always reserves
                // the tick's space and its text never moves.
                ticked: item(kind) && (entry.check != Check::Off || entry.keeps_open),
                submenu: item(kind) && entry.submenu.is_some(),
                enabled: match kind {
                    NrMenuRowKind::Label => false,
                    _ => entry.enabled,
                },
                tight: menu.tight.contains(&index),
                slides: slides.as_ptr(),
            },
        )
        .collect();
    let style = NrMenuStyle {
        min_width: menu.min_width,
        max_height: menu.max_height,
        icon_size: menu.icon_size,
        icon_gap: menu.icon_gap,
        quiet_labels: menu.quiet_labels,
    };
    // SAFETY: `items` holds `len` rows whose texts live in `texts` for the call.
    let placed = unsafe { nr_menu_layout(items.as_ptr(), items.len(), style) };
    let places = if placed.count == 0 {
        &[][..]
    } else {
        // SAFETY: the core lends `count` places until its next layout call.
        unsafe { std::slice::from_raw_parts(placed.places, placed.count) }
    };
    let rows = shown
        .iter()
        .zip(kinds)
        .zip(places)
        .map(|((&(index, entry), kind), place)| Row {
            entry: index,
            kind,
            glide: entry.slide.as_ref().map(gliding),
            place: Place {
                frame: rect(&place.frame),
                selectable: place.selectable,
                check: rect(&place.check),
                icon: rect(&place.icon),
                caret: rect(&place.caret),
                words: rect(&place.words),
                words_face: Face::of(&place.words_font),
                keys: rect(&place.keys),
                keys_face: Face::of(&place.keys_font),
                detail: rect(&place.detail),
                detail_face: Face::of(&place.detail_font),
                track: rect(&place.track),
            },
        })
        .collect();
    Laid {
        rows,
        // An AppKit menu is its own window, sized in whole points, so place, draw and scale it
        // at that size.
        laid_width: placed.width as f32,
        width: placed.width.round() as f32,
        height: placed.height.round() as f32,
        content_height: placed.content_height as f32,
    }
}

/// Where a row's X goes (`Entry::ends`): the close mark's square, 4 pt from the far end,
/// vertically centred.
fn end_mark(frame: Bounds<Pixels>) -> Bounds<Pixels> {
    use crate::controls::close::SIDE;
    let middle = frame.center();
    crate::core::frame(
        f32::from(frame.origin.x + frame.size.width) - 4.0 - SIDE,
        f32::from(middle.y) - SIDE / 2.0,
        SIDE,
        SIDE,
    )
}

/// One open menu.
struct Panel {
    /// Distinguishes this panel from one opened later in its place, for a pending submenu.
    serial: u64,
    menu: Menu,
    rows: Vec<Row>,
    width: f32,
    height: f32,
    content_height: f32,
    /// The side of what opened it that it is on.
    opens: Opens,
    /// Resting top-left in the window.
    at: Point<Pixels>,
    /// The full slide-in offset, and the panel-local point it grows from.
    slide: Point<Pixels>,
    origin: Point<Pixels>,
    /// Its entrance or exit; `None` for a menu redrawn in place of another.
    motion: Option<Move>,
    lit: Option<usize>,
    /// Scroll offset, for a menu taller than its drawn height.
    offset: f32,
    /// The row in the parent menu that opened this submenu.
    from_row: Option<usize>,
    /// Whether the pointer is over it.
    pointed: bool,
    /// Whether the pointer is over the lit row's X (`Entry::ends`).
    over_end: bool,
}

impl Panel {
    fn bounds(&self) -> Bounds<Pixels> {
        Bounds {
            origin: self.at,
            size: size(px(self.width), px(self.height)),
        }
    }

    /// Where a menu `height` tall redrawn in this one's place goes, and the height it is drawn
    /// at: one that stands on its control keeps its foot there, and any other its top.
    fn replaced_by(&self, height: f32, window: &Window) -> (Point<Pixels>, f32) {
        let held = |origin| Bounds {
            origin,
            size: size(px(0.0), px(0.0)),
        };
        if self.opens == Opens::Above {
            let foot = held(self.bounds().bottom_left());
            let height = fitted_height(foot, height, Opens::Above, window);
            let placed = place(foot, self.width, height, 0.0, Opens::Above, window);
            return (placed.at, height);
        }
        let view_height = f64::from(window.viewport_size().height);
        let top = view_height - f64::from(self.at.y);
        let height = fitted_height(held(self.at), height, Opens::Below, window);
        let bottom = nr_menu_replacing_y(top, f64::from(height), 0.0);
        let at = point(self.at.x, px((view_height - bottom) as f32 - height));
        (at, height)
    }

    fn pose(&self) -> Pose {
        match &self.motion {
            Some(motion) => Pose::of(&motion.frame(), self.at, self.slide, self.origin),
            None => Pose::rest(self.at),
        }
    }

    /// A row's frame in the window, after scrolling.
    fn row_frame(&self, index: usize) -> Bounds<Pixels> {
        let frame = self.rows[index].place.frame;
        Bounds {
            origin: point(
                self.at.x + frame.origin.x,
                self.at.y + frame.origin.y - px(self.offset),
            ),
            size: frame.size,
        }
    }

    fn entry(&self, index: usize) -> &Entry {
        &self.menu.entries[self.rows[index].entry]
    }

    /// Whether `at` (window points) is on row `index`'s X, if it has one.
    fn on_end(&self, index: usize, at: Point<Pixels>) -> bool {
        !self.entry(index).ends.is_empty() && contains(&end_mark(self.row_frame(index)), at)
    }

    /// The selectable row under `at` (window points), with 1 pt of slack above and below.
    fn index_at(&self, at: Point<Pixels>) -> Option<usize> {
        let local = point(at.x - self.at.x, at.y - self.at.y + px(self.offset));
        self.rows.iter().position(|row| {
            let frame = crate::core::inset(row.place.frame, 0.0, -1.0);
            row.place.selectable && contains(&frame, local)
        })
    }

    /// The row of the choice in use, in a list of choices that may be too long to show whole
    /// (`Menu::max_height`).
    fn ticked(&self) -> Option<usize> {
        (self.menu.max_height > 0.0)
            .then(|| (0..self.rows.len()).find(|&index| self.entry(index).check == Check::On))?
    }

    /// The first selectable row whose title starts with `typed` (`row_keys::typed_row`).
    fn starting(&self, typed: &str) -> Option<usize> {
        let typed = typed.trim_start();
        let titles: Vec<Option<&str>> = (0..self.rows.len())
            .map(|index| {
                let selectable = self.rows[index].place.selectable;
                selectable.then(|| self.entry(index).title.as_str())
            })
            .collect();
        (!typed.is_empty()).then(|| typed_row(&titles, typed))?
    }

    /// Lights row `index` from the keys and shows it.
    fn light(&mut self, index: usize) {
        self.lit = Some(index);
        self.reveal(index);
    }

    /// Scrolls just far enough to show row `index` (`nr_menu_revealed`).
    fn reveal(&mut self, index: usize) {
        let frame = self.rows[index].place.frame;
        let top = f64::from(frame.origin.y);
        self.offset = nr_menu_revealed(
            f64::from(self.offset),
            f64::from(self.height),
            f64::from(self.content_height),
            top,
            top + f64::from(frame.size.height),
        ) as f32;
    }

    /// Whether any of `row` is inside the drawn height at the current scroll.
    fn shows(&self, row: &Row) -> bool {
        let frame = row.place.frame;
        let top = frame.origin.y - px(self.offset);
        top + frame.size.height > px(0.0) && top < px(self.height)
    }

    /// The rows in the form `nr_menu_key` takes.
    fn key_rows(&self) -> Vec<NrMenuRow> {
        self.rows
            .iter()
            .map(|row| NrMenuRow {
                selectable: row.place.selectable,
                has_submenu: self.menu.entries[row.entry].submenu.is_some(),
                slides: self.menu.entries[row.entry].slide.is_some(),
            })
            .collect()
    }

    /// The scale of row `index` in the window, after scrolling.
    fn track(&self, index: usize) -> Bounds<Pixels> {
        let down = f32::from(self.at.y) - self.offset;
        let track = self.rows[index].place.track;
        crate::core::offset(track, f32::from(self.at.x), down)
    }

    /// Whether window point `at` is on the scale of row `index`, or as near above or below it as the
    /// handle it is held by reaches.
    fn on_scale(&self, index: usize, at: Point<Pixels>) -> bool {
        const NEAR: f32 = 4.0;
        let track = crate::core::inset(self.track(index), -NEAR, -NEAR);
        self.entry(index).slide.is_some() && contains(&track, at)
    }

    /// The handle of row `index` is held and the pointer at window point `at`: it goes with it, and
    /// the row is at the step nearest it.
    fn pull(&mut self, index: usize, at: Point<Pixels>) {
        let track = self.track(index);
        let across = (f64::from(track.origin.x), f64::from(track.size.width));
        let Some(slide) = &self.entry(index).slide else {
            return;
        };
        let step = layout::step_at(across, slide.steps.len(), f64::from(at.x));
        self.slide(index, step);
        if let Some(glide) = &mut self.rows[index].glide {
            glide.hold(Some(layout::along(across, f64::from(at.x))));
        }
    }

    /// Slides row `index` to `step`. True when that is another than it was at.
    fn slide(&mut self, index: usize, step: usize) -> bool {
        let row = &mut self.rows[index];
        if let Some(glide) = &mut row.glide {
            glide.goes(step);
        }
        let slide = self.menu.entries[row.entry].slide.as_mut();
        slide.is_some_and(|slide| slide.at.replace(step) != Some(step))
    }

    /// `rows` of `menu`, which is drawn in place of this one: the handle of a scale that is in both
    /// goes on from where it is.
    fn go_on_in(&self, menu: &Menu, rows: &mut [Row]) {
        for row in rows {
            let now = &menu.entries[row.entry];
            let was = self.rows.iter().find(|row| {
                let was = &self.menu.entries[row.entry];
                was.title == now.title && steps_of(was) == steps_of(now)
            });
            let to = now.slide.as_ref().and_then(|slide| slide.at);
            let (Some(glide), Some(to)) = (was.and_then(|was| was.glide.clone()), to) else {
                continue;
            };
            row.glide.insert(glide).goes(to);
        }
    }

    /// The pointer left the panel. A row whose submenu is open stays lit while the pointer is in
    /// the submenu.
    fn exited(&mut self) {
        if let Some(lit) = self.lit
            && nr_menu_stays_lit(self.entry(lit).submenu.is_some())
        {
            return;
        }
        self.lit = None;
    }
}

/// The steps of an entry that is slid.
fn steps_of(entry: &Entry) -> Option<&[(String, String)]> {
    entry.slide.as_ref().map(|slide| slide.steps.as_slice())
}

/// A row whose handle is held: how deep its menu is, which row it is, and the step it was at before.
/// The pointer holds it until the button comes up, and the keys until the menu closes or something
/// else in it is picked: a step gone through on the way to another is never set.
#[derive(Clone, Copy, Debug)]
struct Held {
    depth: usize,
    index: usize,
    from: Option<usize>,
    /// Whether the pointer holds it, which takes the handle along.
    pulled: bool,
}

/// The open menus, deepest last, plus those leaving.
pub struct Menus {
    focus: FocusHandle,
    /// What had focus when the first menu opened.
    previous_focus: Option<FocusHandle>,
    panels: Vec<Panel>,
    leaving: Vec<Panel>,
    opened: u64,
    pending_submenu: Option<Task<()>>,
    run: Option<Run>,
    again: Option<Again>,
    /// Where the pointer was as the menu opened, until the button is pressed again or let go:
    /// the release of the press that opened it picks nothing (`opens_with`).
    opened_at: Option<Point<Pixels>>,
    /// The handle that is held, whose step is not set yet.
    held: Option<Held>,
    /// The letters typed lately, which light the first row they start.
    typed: Typed,
    /// Hears the keys before the text that has the focus, while a menu over text is open.
    hears: Option<Subscription>,
}

/// How far the pointer goes between a press that opens a menu and its release before the
/// release picks the row it is over, as dragging to a row does.
const DRAGGED: f32 = 4.0;

/// Whether a release at `at` is the end of the press that opened a menu at `opened`, with the
/// pointer held still. A menu near the window's foot is moved up to fit, so a row of it can be
/// under the pointer as it opens: picked by that release, the menu went as soon as it came.
fn opens_with(opened: Option<Point<Pixels>>, at: Point<Pixels>) -> bool {
    opened.is_some_and(|opened| {
        let (x, y) = (f32::from(at.x - opened.x), f32::from(at.y - opened.y));
        x.hypot(y) < DRAGGED
    })
}

impl Menus {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            previous_focus: None,
            panels: Vec::new(),
            leaving: Vec::new(),
            opened: 0,
            pending_submenu: None,
            run: None,
            again: None,
            opened_at: None,
            held: None,
            typed: Typed::default(),
            hears: None,
        }
    }

    pub fn is_open(&self) -> bool {
        !self.panels.is_empty()
    }

    /// Opens a context menu at `at` (window points), 2 pt right of the pointer. It flips left at
    /// the window's right edge and moves up at the bottom.
    pub fn open_context(
        &mut self,
        menu: Menu,
        at: Point<Pixels>,
        run: Run,
        again: Again,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.show(menu, at, CONTEXT_GAP, Opens::Beside, run, again, window, cx) {
            self.take_focus(window, cx);
        }
    }

    /// Opens a context menu over text at `at`, as `open_context` does, and leaves the focus in
    /// the text: what is typed there is not ended, what is selected stays drawn, and what is
    /// chosen is done to it. The menu has every key until it closes.
    pub fn open_over_text(
        &mut self,
        menu: Menu,
        at: Point<Pixels>,
        run: Run,
        again: Again,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.show(menu, at, CONTEXT_GAP, Opens::Beside, run, again, window, cx) {
            return;
        }
        let menus = cx.weak_entity();
        self.hears = Some(cx.intercept_keystrokes(move |event, window, cx| {
            let press = crate::keys::press(&event.keystroke);
            let heard = menus.update(cx, |menus, cx| {
                let open = menus.is_open();
                if open {
                    menus.key(press, window, cx);
                }
                open
            });
            if heard.unwrap_or(false) {
                cx.stop_propagation();
            }
        }));
    }

    /// Opens the menu with its top-left at `at`, hanging under its control (a select or dropdown)
    /// and sliding down into place.
    pub fn open_below(
        &mut self,
        menu: Menu,
        at: Point<Pixels>,
        run: Run,
        again: Again,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.show(menu, at, 0.0, Opens::Below, run, again, window, cx) {
            self.take_focus(window, cx);
        }
    }

    /// Opens the menu with its bottom-left at `at`, standing on its control and sliding up into
    /// place: for one at the window's foot.
    pub fn open_above(
        &mut self,
        menu: Menu,
        at: Point<Pixels>,
        run: Run,
        again: Again,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.show(menu, at, 0.0, Opens::Above, run, again, window, cx) {
            self.take_focus(window, cx);
        }
    }

    /// Takes the focus, for the keys, until the menu closes.
    fn take_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.previous_focus = window.focused(cx);
        window.focus(&self.focus, cx);
    }

    /// The drawn width of `menu`, for placing it by its right edge.
    pub fn width_of(menu: &Menu) -> f32 {
        lay_out(menu).laid_width
    }

    /// The drawn height of `menu`, for placing it by its bottom edge.
    pub fn height_of(menu: &Menu) -> f32 {
        lay_out(menu).height
    }

    /// Shows `menu` in place of any that is open. False when it has nothing to show.
    #[allow(clippy::too_many_arguments)]
    fn show(
        &mut self,
        menu: Menu,
        at: Point<Pixels>,
        gap: f64,
        opens: Opens,
        run: Run,
        again: Again,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.close_all(window, cx);
        if menu.entries.iter().all(|entry| entry.hidden) {
            return false;
        }
        self.run = Some(run);
        self.again = Some(again);
        self.opened_at = Some(window.mouse_position());
        let anchor = Bounds {
            origin: at,
            size: size(px(0.0), px(0.0)),
        };
        self.open(menu, anchor, gap, opens, None, window);
        self.typed = Typed::default();
        cx.notify();
        true
    }

    /// Opens `menu` `gap` away from `anchor` (window points), placed and animated by the core.
    fn open(
        &mut self,
        menu: Menu,
        anchor: Bounds<Pixels>,
        gap: f64,
        opens: Opens,
        from_row: Option<usize>,
        window: &Window,
    ) {
        let laid = lay_out(&menu);
        let height = fitted_height(anchor, laid.height, opens, window);
        let placed = place(anchor, laid.width, height, gap, opens, window);
        self.opened += 1;
        self.panels.push(Panel {
            serial: self.opened,
            menu,
            rows: laid.rows,
            width: laid.width,
            height,
            content_height: laid.content_height,
            opens,
            at: placed.at,
            slide: placed.slide,
            origin: placed.origin,
            motion: Some(Move::entering(NrMotion::Popup)),
            lit: None,
            offset: 0.0,
            from_row,
            pointed: false,
            over_end: false,
        });
        let opened = self.panels.last_mut().expect("a menu just opened");
        if let Some(row) = opened.ticked() {
            opened.reveal(row);
        }
    }

    /// Closes every menu with a fade and shrink, and returns focus to where it was.
    pub fn close_all(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_submenu = None;
        self.hears = None;
        self.let_go(0, window, cx);
        if self.panels.is_empty() {
            return;
        }
        let gone = std::mem::take(&mut self.panels);
        gone.into_iter().for_each(|panel| self.dismiss(panel));
        if self.focus.is_focused(window) {
            match self.previous_focus.take() {
                Some(previous) => window.focus(&previous, cx),
                None => window.blur(cx),
            }
        }
        cx.notify();
    }

    /// Starts `panel`'s exit, fading and shrinking about its top-left. It ignores the pointer
    /// while leaving.
    fn dismiss(&mut self, mut panel: Panel) {
        panel.at = panel.pose().at;
        panel.slide = Point::default();
        panel.origin = Point::default();
        panel.motion = Some(Move::leaving(NrMotion::Popup));
        self.leaving.push(panel);
    }

    /// The pointer is over row `index` of the menu at `depth`. Deeper menus close, and a row with
    /// a submenu opens it, immediately or, with `wait`, after the pointer rests briefly.
    fn hover(
        &mut self,
        index: Option<usize>,
        depth: usize,
        wait: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.pending_submenu = None;
        if depth >= self.panels.len() {
            return;
        }
        let panel = &self.panels[depth];
        let wanted = index.and_then(|index| panel.entry(index).submenu.clone());
        let enabled = index.is_some_and(|index| panel.entry(index).enabled);
        let deeper_open = self.panels.len() > depth + 1;
        let deeper_is_rows =
            deeper_open && wanted.is_some() && self.panels[depth + 1].from_row == index;
        let answer = nr_menu_hover(
            index.is_some(),
            NrMenuRow {
                selectable: true,
                has_submenu: wanted.is_some(),
                slides: false,
            },
            enabled,
            deeper_open,
            deeper_is_rows,
        );
        if answer.close_deeper {
            self.let_go(depth + 1, window, cx);
            let deeper: Vec<Panel> = self.panels.drain(depth + 1..).collect();
            deeper.into_iter().for_each(|panel| self.dismiss(panel));
        }
        let (true, Some(index), Some(submenu)) = (answer.open, index, wanted) else {
            return;
        };
        let serial = self.panels[depth].serial;
        if !wait {
            self.open_submenu(depth, serial, index, submenu, window);
            return;
        }
        let delay = Duration::from_secs_f64(number(NrMotion::SubmenuDelay) / 1000.0);
        self.pending_submenu = Some(cx.spawn_in(window, async move |menus, cx| {
            cx.background_executor().timer(delay).await;
            let _ = menus.update_in(cx, |menus, window, cx| {
                menus.open_submenu(depth, serial, index, submenu, window);
                cx.notify();
            });
        }));
    }

    /// Opens row `index`'s submenu beside the row, aligned to its edge and top, if that menu is
    /// still the deepest.
    fn open_submenu(
        &mut self,
        depth: usize,
        serial: u64,
        index: usize,
        submenu: Menu,
        window: &Window,
    ) {
        if self.panels.len() != depth + 1 || self.panels[depth].serial != serial {
            return;
        }
        let row = self.panels[depth].row_frame(index);
        self.open(submenu, row, 0.0, Opens::Beside, Some(index), window);
    }

    fn choose(&mut self, depth: usize, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let entry = self.panels[depth].entry(index).clone();
        let (Some(run), Some(again)) = (self.run.clone(), self.again.clone()) else {
            return;
        };
        self.let_go(0, window, cx);
        let menus = cx.entity();
        if entry.keeps_open {
            // Run the entry, then redraw the menu as it now stands.
            window.defer(cx, move |window, cx| {
                run(&entry, window, cx);
                let now = again(cx);
                if let Some(menu) = now.holding(&entry.id).cloned() {
                    menus.update(cx, |menus, cx| menus.replace_last(menu, window, cx));
                }
            });
            return;
        }
        self.close_all(window, cx);
        window.defer(cx, move |window, cx| run(&entry, window, cx));
    }

    /// The handle that is held in a menu at least `depth` deep, if one is, is let go: runs the step
    /// it is at now, when that is not the one it came from. The row stays as the person left it.
    fn let_go(&mut self, depth: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(held) = self.held.take_if(|held| held.depth >= depth) else {
            return;
        };
        let Some(panel) = self.panels.get_mut(held.depth) else {
            return;
        };
        if let Some(glide) = &mut panel.rows[held.index].glide {
            glide.hold(None);
        }
        let entry = panel.entry(held.index);
        let slide = entry.slide.as_ref();
        let Some(slide) = slide.filter(|slide| slide.at != held.from) else {
            return;
        };
        let step = slide.at.and_then(|at| slide.steps.get(at));
        let (Some((id, _)), Some(run)) = (step, self.run.clone()) else {
            return;
        };
        let chosen = Entry {
            id: id.clone(),
            ..entry.clone()
        };
        window.defer(cx, move |window, cx| run(&chosen, window, cx));
    }

    /// Row `index` of the menu at `depth` is held from now on, by the pointer (`pulled`) or the keys:
    /// from where it was before either held it. Another row that was held is let go.
    fn take_hold(
        &mut self,
        (depth, index): (usize, usize),
        pulled: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let same = |held: &&mut Held| (held.depth, held.index) == (depth, index);
        if let Some(held) = self.held.as_mut().filter(same) {
            held.pulled = pulled;
            return;
        }
        self.let_go(0, window, cx);
        let slide = self.panels[depth].entry(index).slide.as_ref();
        self.held = Some(Held {
            depth,
            index,
            from: slide.and_then(|slide| slide.at),
            pulled,
        });
    }

    /// Steps row `index` of the deepest menu along its scale, `up` it or down. From no step it
    /// goes to the first. A handle the pointer holds stays with the pointer.
    fn step(&mut self, index: usize, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(depth) = self.panels.len().checked_sub(1) else {
            return;
        };
        let slide = self.panels[depth].entry(index).slide.as_ref();
        let Some(slide) = slide.filter(|_| !self.held.is_some_and(|held| held.pulled)) else {
            return;
        };
        let last = slide.steps.len().saturating_sub(1);
        let to = match (slide.at, up) {
            (Some(at), true) => (at + 1).min(last),
            (Some(at), false) => at.saturating_sub(1),
            (None, _) => 0,
        };
        self.take_hold((depth, index), false, window, cx);
        self.panels[depth].slide(index, to);
    }

    /// The button went down on, or came up over, the scale under `at`: the handle goes there and is
    /// held, and its row is lit, so → and ← go on from there.
    fn hold(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(depth) = self.panel_at(at) else {
            return false;
        };
        let panel = &self.panels[depth];
        let found = panel.index_at(at);
        let Some(index) = found.filter(|&index| panel.on_scale(index, at)) else {
            return false;
        };
        self.take_hold((depth, index), true, window, cx);
        let panel = &mut self.panels[depth];
        panel.pull(index, at);
        panel.lit = Some(index);
        true
    }

    /// Replaces the deepest open menu with `menu` where it stands (`Panel::replaced_by`), keeping
    /// its scroll as far as the new rows reach. Used after an entry that keeps the menu open.
    fn replace_last(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        let Some(old) = self.panels.pop() else {
            return;
        };
        let mut laid = lay_out(&menu);
        old.go_on_in(&menu, &mut laid.rows);
        let depth = self.panels.len();
        // A scale of other steps, or none, is not the one that is held.
        self.held = self.held.filter(|held| {
            let now = laid
                .rows
                .get(held.index)
                .map(|row| &menu.entries[row.entry]);
            let steps = now.and_then(steps_of);
            held.depth != depth || (steps.is_some() && steps == steps_of(old.entry(held.index)))
        });
        let (at, height) = old.replaced_by(laid.height, window);
        let rows = laid.rows.len();
        self.panels.push(Panel {
            serial: old.serial,
            menu,
            rows: laid.rows,
            width: laid.width,
            height,
            content_height: laid.content_height,
            opens: old.opens,
            at,
            slide: Point::default(),
            origin: Point::default(),
            motion: None,
            // A menu read again with fewer rows lights none past its end.
            lit: old.lit.filter(|&lit| lit < rows),
            offset: old.offset.min((laid.content_height - height).max(0.0)),
            from_row: old.from_row,
            pointed: old.pointed,
            over_end: false,
        });
        cx.notify();
    }

    /// Refreshes a lone open menu from the core (`Again`) in place. A menu whose rows haven't
    /// changed is left alone, and one with an open submenu waits, so nothing moves mid-choice.
    pub fn read_again(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let ([panel], Some(again)) = (self.panels.as_slice(), self.again.clone()) else {
            return;
        };
        let mut now = again(cx);
        // A row the person slid stays where they left it: what it sets may not have said so yet.
        for (entry, shown) in now.entries.iter_mut().zip(&panel.menu.entries) {
            if let (Some(slide), Some(shown)) = (&mut entry.slide, &shown.slide)
                && slide.steps == shown.steps
            {
                slide.at = shown.at;
            }
        }
        if now != panel.menu {
            self.replace_last(now, window, cx);
        }
    }

    /// Redraws the open menus, such as when a row's value arrives.
    pub fn redraw(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }

    /// The depth of the deepest open menu under `at`.
    fn panel_at(&self, at: Point<Pixels>) -> Option<usize> {
        self.panels
            .iter()
            .rposition(|panel| contains(&panel.bounds(), at))
    }

    fn mouse_move(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Held { depth, index, .. }) = self.held.filter(|held| held.pulled) {
            if let Some(panel) = self.panels.get_mut(depth) {
                panel.pull(index, at);
                cx.notify();
            }
            return;
        }
        let over = self.panel_at(at);
        for (depth, panel) in self.panels.iter_mut().enumerate() {
            if panel.pointed && over != Some(depth) {
                panel.pointed = false;
                panel.exited();
            }
        }
        if let Some(depth) = over {
            let panel = &mut self.panels[depth];
            panel.pointed = true;
            let found = panel.index_at(at);
            panel.lit = found;
            panel.over_end = found.is_some_and(|index| panel.on_end(index, at));
            self.hover(found, depth, true, window, cx);
        }
        cx.notify();
    }

    /// A press anywhere but in a menu closes every menu.
    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.opened_at = None;
        if self.panel_at(event.position).is_none() {
            self.close_all(window, cx);
        } else if event.button == MouseButton::Left && self.hold(event.position, window, cx) {
            cx.notify();
        }
    }

    fn mouse_up(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if opens_with(self.opened_at.take(), at) {
            return;
        }
        // A press on another control that came to a scale and was let go there sets it too.
        let pulled = |held: Held| held.pulled;
        if !self.held.is_some_and(pulled) {
            self.hold(at, window, cx);
        }
        if self.held.is_some_and(pulled) {
            self.let_go(0, window, cx);
            cx.notify();
            return;
        }
        let Some(depth) = self.panel_at(at) else {
            return;
        };
        let panel = &self.panels[depth];
        let Some(found) = panel.index_at(at) else {
            return;
        };
        let entry = panel.entry(found);
        if panel.on_end(found, at) {
            let ending = Entry {
                id: entry.ends.clone(),
                ..entry.clone()
            };
            self.end(ending, window, cx);
        } else if entry.submenu.is_none() && entry.slide.is_none() {
            self.choose(depth, found, window, cx);
        }
    }

    /// The X of a row runs its own entry and the menu stays open, read again as it now stands, so
    /// the next row's X is under the pointer. A dialog the entry asks for closes it.
    fn end(&mut self, ending: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let Some(run) = self.run.clone() else { return };
        self.let_go(0, window, cx);
        let menus = cx.entity();
        window.defer(cx, move |window, cx| {
            run(&ending, window, cx);
            menus.update(cx, |menus, cx| {
                menus.read_again(window, cx);
                menus.mouse_move(window.mouse_position(), window, cx);
            });
        });
    }

    /// Scrolls a menu taller than its drawn height (`nr_wheel_scrolled`).
    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(depth) = self.panel_at(event.position) else {
            return;
        };
        let (down, unit) = match event.delta {
            ScrollDelta::Pixels(delta) => (-f64::from(delta.y), NR_WHEEL_POINTS),
            ScrollDelta::Lines(delta) => (-f64::from(delta.y), NR_WHEEL_CLICKS),
        };
        let panel = &mut self.panels[depth];
        let moved = nr_wheel_scrolled(
            f64::from(panel.offset),
            down,
            unit,
            f64::from(panel.height),
            f64::from(panel.content_height),
        ) as f32;
        if moved != panel.offset {
            panel.offset = moved;
            // The rows moved under a still pointer: light the one it is on now, so Return picks
            // what a click would.
            panel.lit = panel.index_at(event.position);
            panel.over_end = panel
                .lit
                .is_some_and(|index| panel.on_end(index, event.position));
            cx.notify();
        }
    }

    /// The menu takes every key while open (`nr_menu_key`).
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        let press = crate::keys::press(&event.keystroke);
        self.key(press, window, cx);
    }

    /// Handles a key while a menu is open.
    pub fn key(&mut self, press: NrKeyPress, window: &mut Window, cx: &mut Context<Self>) {
        let Some(panel) = self.panels.last() else {
            return;
        };
        let depth = self.panels.len() - 1;
        let rows = panel.key_rows();
        let lit = panel.lit.map_or(-1, |lit| lit as i64);
        // SAFETY: `rows` holds `len` rows.
        let answer = unsafe { nr_menu_key(press, rows.as_ptr(), rows.len(), lit, depth) };
        let row = answer.row;
        match answer.intent {
            NrMenuIntent::CloseAll => self.close_all(window, cx),
            NrMenuIntent::Light => self.panels[depth].light(row),
            NrMenuIntent::OpenSubmenu => {
                self.hover(Some(row), depth, false, window, cx);
                if self.panels.len() > depth + 1 {
                    let opened = self.panels.last_mut().expect("a submenu opened");
                    let rows = opened.key_rows();
                    // SAFETY: `rows` holds `len` rows.
                    let first = unsafe { nr_menu_first_row(rows.as_ptr(), rows.len()) };
                    opened.lit = usize::try_from(first).ok();
                }
            }
            NrMenuIntent::Choose => self.choose(depth, row, window, cx),
            NrMenuIntent::CloseSubmenu => {
                self.let_go(depth, window, cx);
                let deepest = self.panels.pop().expect("a menu is open");
                self.dismiss(deepest);
            }
            NrMenuIntent::SlideDown => self.step(row, false, window, cx),
            NrMenuIntent::SlideUp => self.step(row, true, window, cx),
            NrMenuIntent::Nothing => self.find(press),
        }
        cx.notify();
    }

    /// Lights the first row of the deepest menu whose title starts with the letters typed lately.
    fn find(&mut self, press: NrKeyPress) {
        let letter = match press.key {
            NrKey::Space => Some(' '),
            _ => char::from_u32(press.character).filter(|typed| !typed.is_control()),
        };
        let (Some(letter), Some(panel)) = (letter, self.panels.last_mut()) else {
            return;
        };
        if let Some(row) = panel.starting(self.typed.add(letter, Instant::now())) {
            panel.light(row);
        }
    }

    // For checks.

    /// The open menus, back to front, as row titles ("-" for a separator).
    pub fn open_rows(&self) -> Vec<Vec<String>> {
        self.panels
            .iter()
            .map(|panel| {
                panel
                    .rows
                    .iter()
                    .map(|row| {
                        let entry = &panel.menu.entries[row.entry];
                        match row.kind {
                            NrMenuRowKind::Separator => "-".to_owned(),
                            _ => entry.title.clone(),
                        }
                    })
                    .collect()
            })
            .collect()
    }

    /// The frame of every open menu in the window.
    pub fn frames(&self) -> Vec<Bounds<Pixels>> {
        self.panels.iter().map(Panel::bounds).collect()
    }

    /// The deepest menu's scroll offset, visible height and content height.
    pub fn scrolled(&self) -> Option<(f32, f32, f32)> {
        self.panels
            .last()
            .map(|panel| (panel.offset, panel.height, panel.content_height))
    }

    fn paint(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leaving
            .retain(|panel| !panel.motion.as_ref().is_some_and(Move::gone));
        let moving = self
            .panels
            .iter()
            .chain(&self.leaving)
            .any(|panel| panel.motion.as_ref().is_some_and(Move::runs));
        let rows = self.panels.iter_mut().flat_map(|panel| &mut panel.rows);
        slide::go_on(rows.filter_map(|row| row.glide.as_mut()), window, cx);
        for panel in self.leaving.iter().chain(&self.panels) {
            draw_panel(panel, window, cx);
        }
        if moving {
            window.request_animation_frame();
        }
        Self::listen_to_pointer(window, cx);
    }

    /// Registers this frame's pointer handlers: moves and presses anywhere, and releases and
    /// scrolls over an open menu, which stop there.
    fn listen_to_pointer(window: &mut Window, cx: &mut Context<Self>) {
        let menus = cx.entity();
        window.on_mouse_event({
            let menus = menus.clone();
            move |event: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    menus.update(cx, |menus, cx| menus.mouse_move(event.position, window, cx));
                }
            }
        });
        window.on_mouse_event({
            let menus = menus.clone();
            move |event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    cx.stop_propagation();
                    menus.update(cx, |menus, cx| menus.mouse_down(event, window, cx));
                }
            }
        });
        window.on_mouse_event({
            let menus = menus.clone();
            move |event: &MouseUpEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                    Self::release_over_menu(&menus, event.position, window, cx);
                }
            }
        });
        window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
            if phase == DispatchPhase::Bubble && menus.read(cx).panel_at(event.position).is_some() {
                cx.stop_propagation();
                menus.update(cx, |menus, cx| menus.scroll(event, cx));
            }
        });
    }

    /// A left-button release over an open menu, or that lets a handle in it go, stops at the menu.
    fn release_over_menu(
        menus: &Entity<Self>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let open = menus.read(cx);
        if open.panel_at(at).is_none() && open.held.is_none() {
            return;
        }
        cx.stop_propagation();
        menus.update(cx, |menus, cx| menus.mouse_up(at, window, cx));
    }
}

/// Draws a menu on the popover surface: 1 px border, 10 px corners, 4 px padding, 24 pt rows
/// 2 pt apart, 12 px type, muted 14 px glyphs, and the hovered row on 8% of the text colour. It
/// appears and leaves as one group (`crate::layer::group`).
fn draw_panel(panel: &Panel, window: &mut Window, cx: &mut App) {
    let pose = panel.pose();
    crate::layer::group(window, cx, pose.opacity, |window, cx| {
        draw_panel_at(
            panel,
            Pose {
                opacity: 1.0,
                ..pose
            },
            window,
            cx,
        )
    });
}

/// Paints the surface menus sit on over panel-local `whole`: the popover colour, a 1 px border
/// and 10 px corners.
fn draw_surface(pose: Pose, whole: Bounds<Pixels>, window: &mut Window) {
    window.paint_quad(gpui::quad(
        pose.rect(whole),
        px(pose.length(10.0)),
        pose.color(color(Token::Popover)),
        px(pose.length(1.0)),
        pose.color(color(Token::Border)),
        gpui::BorderStyle::Solid,
    ));
}

fn draw_panel_at(panel: &Panel, pose: Pose, window: &mut Window, cx: &mut App) {
    let whole = Bounds {
        origin: Point::default(),
        size: size(px(panel.width), px(panel.height)),
    };
    draw_surface(pose, whole, window);
    let painter = RowPainter {
        panel,
        pose,
        text: color(Token::Foreground),
        muted: color(Token::MutedForeground),
        destructive: color(Token::Destructive),
    };
    // Rows, scrolled and clipped inside the border.
    let clip = pose.rect(crate::core::inset(whole, 1.0, 1.0));
    window.with_content_mask(Some(gpui::ContentMask { bounds: clip }), |window| {
        for (index, row) in panel.rows.iter().enumerate() {
            if panel.shows(row) {
                painter.draw_row(window, cx, index, row);
            }
        }
    });
}

/// Draws one panel's rows with its pose and text colours.
struct RowPainter<'a> {
    panel: &'a Panel,
    pose: Pose,
    text: Hsla,
    muted: Hsla,
    destructive: Hsla,
}

/// One row being drawn, scrolled, with its text colour. Everything is faded by `fade` while the
/// row is disabled.
struct DrawnRow<'a> {
    row: &'a Row,
    entry: &'a Entry,
    place: Place,
    ink: Hsla,
    fade: f32,
}

impl RowPainter<'_> {
    /// Fills panel-local `frame` with `color` and corner `radius`.
    fn fill(&self, window: &mut Window, frame: Bounds<Pixels>, color: Hsla, radius: f32) {
        let pose = &self.pose;
        window.paint_quad(
            gpui::fill(pose.rect(frame), pose.color(color)).corner_radii(px(pose.length(radius))),
        );
    }

    /// Draws `words` in the line box `frame`, truncated to its width.
    fn draw_words(
        &self,
        window: &mut Window,
        cx: &mut App,
        words: &str,
        face: Face,
        ink: Hsla,
        frame: Bounds<Pixels>,
    ) {
        let max_width = f32::from(frame.size.width);
        self.pose
            .line(window, cx, words, face, ink, frame, max_width);
    }

    /// A row's parts, after scrolling.
    fn scrolled(&self, place: &Place) -> Place {
        let scrolled = |frame: Bounds<Pixels>| crate::core::offset(frame, 0.0, -self.panel.offset);
        Place {
            frame: scrolled(place.frame),
            check: scrolled(place.check),
            icon: scrolled(place.icon),
            caret: scrolled(place.caret),
            words: scrolled(place.words),
            keys: scrolled(place.keys),
            detail: scrolled(place.detail),
            track: scrolled(place.track),
            ..*place
        }
    }

    /// A row's text colour: the destructive colour or the normal text colour.
    fn ink_of(&self, entry: &Entry) -> Hsla {
        if entry.destructive {
            self.destructive
        } else {
            self.text
        }
    }

    fn draw_row(&self, window: &mut Window, cx: &mut App, index: usize, row: &Row) {
        let entry = &self.panel.menu.entries[row.entry];
        let place = self.scrolled(&row.place);
        if row.kind == NrMenuRowKind::Separator {
            self.fill(window, place.frame, color(Token::Border), 0.0);
            return;
        }
        let enabled = row.is_label() || entry.enabled;
        let fade = if enabled { 1.0 } else { 0.5 };
        let is_lit = self.panel.lit == Some(index);
        // A scale says so itself.
        if is_lit && entry.slide.is_none() {
            self.draw_light(window, entry, place.frame);
        }
        let drawn = DrawnRow {
            row,
            entry,
            place,
            ink: self.ink_of(entry).alpha(fade),
            fade,
        };
        self.draw_check(window, cx, &drawn);
        match row.kind {
            NrMenuRowKind::Item => {
                self.draw_item_marks(window, cx, &drawn);
                self.draw_slide(window, cx, &drawn, is_lit);
                self.draw_title(window, cx, &drawn);
                if is_lit && !entry.ends.is_empty() {
                    self.draw_end(window, cx, place.frame);
                }
            }
            NrMenuRowKind::Label => {
                self.draw_keys(window, cx, &drawn);
                self.draw_title(window, cx, &drawn);
            }
            // Already drawn above.
            NrMenuRowKind::Separator => {}
        }
    }

    /// The lit row's X at its far end (`controls::close`).
    fn draw_end(&self, window: &mut Window, cx: &mut App, frame: Bounds<Pixels>) {
        use crate::controls::close::{Shown, State, draw};
        let shown = Shown {
            opacity: self.pose.opacity,
            scale: self.pose.scale,
        };
        let square = self.pose.rect(end_mark(frame));
        draw(window, cx, square, State::of(self.panel.over_end), shown);
    }

    /// The hovered row's highlight, in the destructive colour or the text colour.
    fn draw_light(&self, window: &mut Window, entry: &Entry, frame: Bounds<Pixels>) {
        let strength = nr_menu_light(entry.destructive, nr_appearance_is_dark()) as f32;
        let light = if entry.destructive {
            self.destructive.alpha(strength)
        } else {
            mixed(Token::Foreground, strength)
        };
        self.fill(window, frame, light, 6.0);
    }

    /// A tick, or a dash when mixed, if the row has room for one.
    fn draw_check(&self, window: &mut Window, cx: &mut App, drawn: &DrawnRow) {
        let check = drawn.place.check;
        if crate::core::is_empty(&check) {
            return;
        }
        match drawn.entry.check {
            Check::On => icons::draw(
                window,
                cx,
                Glyph::Check,
                self.pose.rect(check),
                self.pose.color(drawn.ink),
            ),
            Check::Mixed => {
                let dash = crate::core::frame(
                    f32::from(check.origin.x) + 2.0,
                    f32::from(check.center().y) - 0.75,
                    8.0,
                    1.5,
                );
                self.fill(window, dash, drawn.ink, 0.0);
            }
            Check::Off => {}
        }
    }

    /// An item's glyph, its submenu's caret and its shortcut.
    fn draw_item_marks(&self, window: &mut Window, cx: &mut App, drawn: &DrawnRow) {
        let (entry, place) = (drawn.entry, &drawn.place);
        if let Some(icon) = &entry.icon {
            // Glyphs are muted except on destructive rows.
            let glyph = if entry.destructive {
                self.destructive
            } else {
                self.muted
            }
            .alpha(drawn.fade);
            icons::draw(
                window,
                cx,
                *icon,
                self.pose.rect(place.icon),
                self.pose.color(glyph),
            );
        }
        if !entry.detail.is_empty() {
            self.draw_words(
                window,
                cx,
                &entry.detail,
                place.detail_face,
                self.muted.alpha(drawn.fade),
                place.detail,
            );
        }
        if entry.submenu.is_some() {
            icons::draw(
                window,
                cx,
                Glyph::CaretRight,
                self.pose.rect(place.caret),
                self.pose.color(self.muted.alpha(drawn.fade)),
            );
        }
        self.draw_keys(window, cx, drawn);
    }

    /// The row's shortcut at its far edge, if any.
    fn draw_keys(&self, window: &mut Window, cx: &mut App, drawn: &DrawnRow) {
        let (entry, place) = (drawn.entry, &drawn.place);
        if entry.shortcut.is_empty() {
            return;
        }
        self.draw_words(
            window,
            cx,
            &entry.shortcut,
            place.keys_face,
            self.muted.alpha(drawn.fade),
            place.keys,
        );
    }

    /// An item's or label's title.
    fn draw_title(&self, window: &mut Window, cx: &mut App, drawn: &DrawnRow) {
        // Quiet labels (the page's block menu) use the muted colour, and so does what a scale is
        // of, beside what it is at.
        let is_quiet_label = drawn.row.is_label() && self.panel.menu.quiet_labels;
        let quiet = is_quiet_label || drawn.entry.slide.is_some();
        let ink = if quiet { self.muted } else { drawn.ink };
        let place = &drawn.place;
        self.draw_words(
            window,
            cx,
            &drawn.entry.title,
            place.words_face,
            ink,
            place.words,
        );
    }
}

impl Render for Menus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.panels.is_empty() && self.leaving.is_empty() {
            return div().into_any_element();
        }
        let view = window.viewport_size();
        let this = cx.entity();
        let frames: Vec<Bounds<Pixels>> = self.frames();
        let open = self.is_open();
        let layer = div()
            .id("menus")
            .absolute()
            .top_0()
            .left_0()
            .w(view.width)
            .h(view.height)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(
                canvas(
                    move |_, window, _| {
                        // Open menus block the pointer from what is under them; leaving menus
                        // don't.
                        for frame in frames.iter().filter(|_| open) {
                            window.insert_hitbox(*frame, HitboxBehavior::BlockMouse);
                        }
                    },
                    move |_, (), window, cx| {
                        this.update(cx, |menus, cx| {
                            if menus.is_open() {
                                menus.paint(window, cx);
                            } else {
                                menus.paint_leaving(window, cx);
                            }
                        })
                    },
                )
                .size_full(),
            );
        crate::popover::layer(layer, Layer::Menu)
    }
}

impl Menus {
    /// Draws only leaving menus, which take no pointer or key input.
    fn paint_leaving(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.leaving
            .retain(|panel| !panel.motion.as_ref().is_some_and(Move::gone));
        for panel in &self.leaving {
            draw_panel(panel, window, cx);
        }
        if self
            .leaving
            .iter()
            .any(|panel| panel.motion.as_ref().is_some_and(Move::runs))
        {
            window.request_animation_frame();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::VisualTestContext;

    fn entry(kind: Kind) -> Entry {
        Entry {
            kind,
            ..Entry::item("", "")
        }
    }

    #[test]
    fn the_release_of_the_press_that_opened_a_menu_picks_no_row() {
        let opened = point(px(400.0), px(780.0));
        assert!(opens_with(Some(opened), opened));
        assert!(opens_with(Some(opened), point(px(402.0), px(779.0))));
        // Dragged to a row and let go there, it picks that row, as on a Mac.
        assert!(!opens_with(Some(opened), point(px(410.0), px(740.0))));
        // Pressed again since, the release is that press's.
        assert!(!opens_with(None, opened));
    }

    /// A menu of two rows, the second slid along five steps and at the second.
    fn effort(names: &str) -> Menu {
        let steps = names
            .chars()
            .map(|name| (format!("to {name}"), name.into()));
        let slide = Slide {
            steps: steps.collect(),
            at: Some(1),
            off: String::new(),
        };
        let rows = vec![
            Entry::item("model", "Model"),
            Entry::sliding("Effort", slide),
        ];
        Menu::new("", rows)
    }

    /// The entries run, by their ids.
    type Ran = Rc<std::cell::RefCell<Vec<String>>>;

    /// A window's menus, with none open, and what they run once one is (`open_effort`).
    fn in_window(cx: &mut gpui::TestAppContext) -> (Entity<Menus>, Ran, &mut VisualTestContext) {
        crate::nr::nr_app_start();
        cx.update(|cx| crate::text::install(cx.text_system().clone()));
        let (menus, cx) = cx.add_window_view(|_, cx| Menus::new(cx));
        (menus, Ran::default(), cx)
    }

    /// Opens the menu with the scale, drawn.
    fn open_effort(menus: &Entity<Menus>, ran: &Ran, cx: &mut VisualTestContext) {
        let runs = ran.clone();
        cx.update(|window, cx| {
            let run: Run = Rc::new(move |entry, _, _| runs.borrow_mut().push(entry.id.clone()));
            let again: Again = Rc::new(|_| effort("abcde"));
            menus.update(cx, |menus, cx| {
                menus.open_below(effort("abcde"), Point::default(), run, again, window, cx);
            });
            window.draw(cx).clear(cx);
        });
    }

    #[gpui::test]
    fn a_step_gone_to_is_set_as_the_menu_closes_or_before_what_else_is_picked(
        cx: &mut gpui::TestAppContext,
    ) {
        let (menus, ran, cx) = in_window(cx);
        let none = gpui::Modifiers::default();
        let left = MouseButton::Left;
        open_effort(&menus, &ran, cx);
        cx.simulate_keystrokes("down down right right");
        cx.run_until_parked();
        assert!(ran.borrow().is_empty());
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
        assert_eq!(*ran.borrow(), ["to d"]);
        // Closed with the button still down on it, it is set once.
        open_effort(&menus, &ran, cx);
        let track = cx.read(|cx| menus.read(cx).panels[0].track(1));
        cx.simulate_mouse_down(track.center(), left, none);
        cx.simulate_keystrokes("escape");
        cx.simulate_mouse_up(track.center(), left, none);
        cx.run_until_parked();
        assert_eq!(*ran.borrow(), ["to d", "to c"]);
        // Another entry picked runs after it.
        open_effort(&menus, &ran, cx);
        cx.simulate_keystrokes("down down left up enter");
        cx.run_until_parked();
        assert_eq!(*ran.borrow(), ["to d", "to c", "to a", "model"]);
        assert!(!cx.read(|cx| menus.read(cx).is_open()));
    }

    #[gpui::test]
    fn a_scale_follows_the_pointer_and_sets_its_step_once_as_it_is_let_go(
        cx: &mut gpui::TestAppContext,
    ) {
        let (menus, ran, cx) = in_window(cx);
        open_effort(&menus, &ran, cx);
        let draw = |cx: &mut VisualTestContext| {
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        let at = |cx: &mut VisualTestContext| {
            cx.read(|cx| {
                let panel = &menus.read(cx).panels[0];
                panel.entry(1).slide.as_ref().and_then(|slide| slide.at)
            })
        };
        draw(cx);
        let track = cx.read(|cx| menus.read(cx).panels[0].track(1));
        let none = gpui::Modifiers::default();
        let left = MouseButton::Left;
        // The words over the scale are not the scale.
        cx.simulate_click(track.origin - point(px(0.0), px(16.0)), none);
        assert_eq!((at(cx), ran.borrow().len()), (Some(1), 0));
        cx.simulate_mouse_down(track.center(), left, none);
        assert_eq!(at(cx), Some(2));
        // Held, it goes with the pointer wherever that is.
        cx.simulate_mouse_move(
            track.bottom_right() + point(px(90.0), px(200.0)),
            left,
            none,
        );
        draw(cx);
        assert_eq!((at(cx), ran.borrow().len()), (Some(4), 0));
        cx.simulate_mouse_up(
            track.bottom_right() + point(px(90.0), px(200.0)),
            left,
            none,
        );
        cx.run_until_parked();
        assert_eq!(*ran.borrow(), ["to e"]);
        // The keys hold it too: what they go through on the way is not set.
        cx.simulate_keystrokes("left left right");
        cx.run_until_parked();
        assert_eq!((at(cx), ran.borrow().len()), (Some(3), 1));
        assert!(cx.read(|cx| menus.read(cx).is_open()));
        // Nor is it when the pointer takes it on from there, which the keys then leave alone.
        cx.simulate_mouse_down(track.center(), left, none);
        cx.simulate_keystrokes("left");
        cx.simulate_mouse_up(track.center(), left, none);
        cx.run_until_parked();
        assert_eq!(*ran.borrow(), ["to e", "to c"]);
        // Read again with other rows while it is held, it is held no longer.
        cx.simulate_mouse_down(track.center(), left, none);
        cx.update(|window, cx| {
            menus.update(cx, |menus, cx| {
                let short = Menu::new("", vec![Entry::item("model", "Model")]);
                menus.replace_last(short, window, cx);
            });
        });
        cx.simulate_mouse_move(track.origin, left, none);
        cx.simulate_mouse_up(track.origin, left, none);
        draw(cx);
        assert_eq!(ran.borrow().len(), 2);
    }

    #[gpui::test]
    fn a_menu_over_its_control_keeps_its_foot_there_when_rows_come_and_go(
        cx: &mut gpui::TestAppContext,
    ) {
        let (menus, _, cx) = in_window(cx);
        let rows = |count: usize| {
            let row = |at: usize| Entry::item(format!("{at}"), "Computer");
            Menu::new("", (0..count).map(row).collect())
        };
        let foot = point(px(4.0), px(500.0));
        // Opened with two rows, then read again with each of these.
        for (count, scrolls) in [(2, false), (5, false), (1, false), (60, true)] {
            let bounds = cx.update(|window, cx| {
                menus.update(cx, |menus, cx| {
                    if !menus.is_open() {
                        let again: Again = Rc::new(move |_| rows(2));
                        let run: Run = Rc::new(|_, _, _| {});
                        menus.open_above(rows(2), foot, run, again, window, cx);
                    }
                    menus.replace_last(rows(count), window, cx);
                    let panel = &menus.panels[0];
                    assert_eq!(panel.content_height > panel.height, scrolls, "{count}");
                    panel.bounds()
                })
            });
            assert_eq!(bounds.bottom_left(), foot, "{count} rows");
            assert!(bounds.top() >= px(8.0), "{count} rows");
        }
    }

    #[test]
    fn a_menu_read_again_lets_the_handle_go_on_and_new_steps_start_anew() {
        let laid = |names: &str| lay_out(&effort(names)).rows;
        let panel = |rows| Panel {
            serial: 0,
            menu: effort("abcde"),
            rows,
            width: 0.0,
            height: 0.0,
            content_height: 0.0,
            opens: Opens::Beside,
            at: Point::default(),
            slide: Point::default(),
            origin: Point::default(),
            motion: None,
            lit: None,
            offset: 0.0,
            from_row: None,
            pointed: false,
            over_end: false,
        };
        let mut old = panel(laid("abcde"));
        old.slide(1, 4);
        let along = |rows: &[Row]| rows[1].glide.as_ref().map(Glide::moves);
        for (names, goes_on) in [("abcde", true), ("abc", false)] {
            let mut rows = laid(names);
            old.go_on_in(&effort(names), &mut rows);
            assert_eq!(along(&rows), Some(goes_on), "{names}");
        }
    }

    #[test]
    fn each_entry_is_laid_out_as_the_row_kind_the_core_names() {
        assert_eq!(kind_of(&entry(Kind::Item)), NrMenuRowKind::Item);
        assert_eq!(kind_of(&entry(Kind::Separator)), NrMenuRowKind::Separator);
        assert_eq!(kind_of(&entry(Kind::Label)), NrMenuRowKind::Label);
    }
}
