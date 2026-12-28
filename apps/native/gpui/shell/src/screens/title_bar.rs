//! The title bar: the sidebar's button, the computer switcher, back, forward and home, the open
//! tabs, the update button and the menu's, laid out by the core (`nr_title_bar_lay_out`).
//!
//! A press asks the core what is under it (`nr_title_bar_hit`); a press on the bar itself moves
//! the window. A middle click closes the tab it releases on (`nr_title_bar_middle_up`), a right
//! click opens a tab's menu (`menus::ffi::menu_tab`), and a scroll moves the tab row when the
//! tabs overflow (`nr_title_bar_scroll`): a trackpad's sideways, a mouse wheel's sideways or up
//! and down. An end of the row past which tabs are hidden fades into the bar, so the row shows
//! there is more, and a tab wholly outside the row is not painted. Dragging a tab moves it along
//! the row and reorders the tabs (`nr_title_bar_hold`, `nr_title_bar_carry`,
//! `nr_title_bar_let_go`).
//!
//! Controls show tooltips (`nr_title_bar_tooltip`). The sidebar's button, back, forward, home, the
//! update button and the menu's fade their background on hover (`nr_hover_level`). A hovered tab shows
//! its close button over the end of its title, which fades out before it the way an overlong
//! title fades at the tab's edge; the core says when and where (`nr_title_bar_tab`). A title
//! that starts as another tab's does is cut in the middle instead, keeping the part that tells
//! it apart (`title_bar::own_parts`, `kit::text::cut_keeping`).

use super::{Ask, Screen, on_bubble, on_bubble_over};
use crate::script::{Answer, Pointer, Route, Step, Table, workspace};
use gpui::{
    App, Bounds, Context, EventEmitter, Hitbox, HitboxBehavior, Hsla, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels, Point, Render,
    ScrollDelta, ScrollEvent, Styled, Window, canvas, point, px,
};
use kit::controls::spinner;
use kit::core::{c, contains, frame, inset, offset, rect, text, zeroed};
use kit::draw::{fill, oval, rounded};
use kit::icons::{self, Glyph};
use kit::nr::*;
use kit::text::{cut_keeping, draw_fading_line, draw_line, width};
use kit::theme::{self, CONTROL_RADIUS, Face, Token, color, mixed};
use northroom_core::terminal::activity::{Activity, Sign};
use northroom_core::window::ffi::{NrShort, SidebarButton, sidebar_button, toggle_sidebar};
use northroom_core::window::title_bar::{WindowButtons, own_parts};
use std::ffi::CStr;
use std::rc::Rc;

/// What the bar shows, read from the core on change rather than every frame. A tab's title is
/// read through the drive (`Workspace::path`), which costs about 1 ms on a 5,000-file folder.
#[derive(Default)]
struct Bar {
    /// The button that hides and shows the sidebar; `None` until the bar is first read.
    sidebar: Option<SidebarButton>,
    titles: Vec<String>,
    /// Each title's width in the tab face, measured once the titles are read.
    measured: Vec<f64>,
    /// Where each title's own part begins, after the start it shares with another tab's
    /// (`own_parts`), and that start's width in the tab face, -1 for a title that shares none.
    kept: Vec<Option<usize>>,
    shared: Vec<f64>,
    glyphs: Vec<Option<Glyph>>,
    /// The agent each tab's terminal runs and its activity (`nr_tab_terminal`).
    terminals: Vec<TabTerminal>,
    /// Whether each tab holds a file another program opened that the person has not gone to
    /// (`nr_tab_unseen`).
    unseen: Vec<bool>,
    active: usize,
    /// Home shows, so its button is lit as an active tab is.
    home: bool,
    back: bool,
    forward: bool,
    /// The update button's label (`nr_update_button_label`); empty while it is hidden.
    update: String,
    /// The update is downloading, so the button shows a spinner and ignores presses.
    downloading: bool,
    /// The computer whose drive the window shows, while there is another to switch to.
    computer: Option<Computer>,
}

/// What the computer switcher says (`menus::ffi::computer_shown`).
struct Computer {
    name: String,
    /// The name's width in the tab face.
    width: f64,
    /// A session needs the person on a computer that is not shown.
    needs_you: bool,
}

impl Computer {
    fn read() -> Option<Self> {
        let (name, needs_you) = computer_shown()?;
        Some(Self {
            width: f64::from(width(&name, title_face())),
            name,
            needs_you,
        })
    }
}

impl Bar {
    fn read() -> Self {
        // With no drive chosen the bar has no tabs but still shows its controls.
        let count = if nr_drive_ready() { nr_tabs_count() } else { 0 };
        let titles: Vec<String> = (0..count).map(|index| text(&nr_tab_title(index))).collect();
        let kept = own_parts(&titles.iter().map(String::as_str).collect::<Vec<_>>());
        Self {
            sidebar: Some(sidebar_button()),
            measured: titles
                .iter()
                .map(|title| f64::from(width(title, title_face())))
                .collect(),
            shared: titles
                .iter()
                .zip(&kept)
                .map(|(title, kept)| {
                    kept.map_or(-1.0, |from| f64::from(width(&title[..from], title_face())))
                })
                .collect(),
            kept,
            titles,
            glyphs: (0..count)
                .map(|index| icons::named(&text(&nr_tab_glyph(index))))
                .collect(),
            terminals: (0..count).map(TabTerminal::read).collect(),
            unseen: (0..count).map(|index| nr_tab_unseen(index)).collect(),
            active: nr_tabs_active(),
            home: nr_home_shows(),
            back: nr_tab_can_go_back(),
            forward: nr_tab_can_go_forward(),
            update: text(&nr_update_button_label()),
            downloading: nr_update_button_downloading(),
            computer: Computer::read(),
        }
    }
}

/// What a terminal tab shows: its program's logo name (empty for none) and its session's
/// activity number.
struct TabTerminal {
    logo: String,
    activity: u32,
}

impl TabTerminal {
    fn read(index: usize) -> Self {
        let terminal = nr_tab_terminal(index);
        Self {
            logo: text(&terminal.logo),
            activity: terminal.activity,
        }
    }
}

/// The core's last layout of the bar and each tab.
struct Laid {
    bar: NrTitleBar,
    tabs: Vec<NrTitleBarTab>,
}

impl Default for Laid {
    fn default() -> Self {
        Self {
            bar: zeroed(),
            tabs: Vec::new(),
        }
    }
}

pub struct TitleBar {
    bar: Bar,
    laid: Laid,
    frame: Bounds<Pixels>,
    /// The pointer's window position while it is over the bar.
    pointer: Option<Point<Pixels>>,
}

impl TitleBar {
    pub fn new(_: &mut Window, _: &mut Context<Self>) -> Self {
        Self {
            bar: Bar::default(),
            laid: Laid::default(),
            frame: Bounds::default(),
            pointer: None,
        }
    }

    /// Converts `at` (window points) to the core's bar coordinates.
    fn local(&self, at: Point<Pixels>) -> (f64, f64) {
        (
            f64::from(at.x - self.frame.origin.x),
            f64::from(at.y - self.frame.origin.y),
        )
    }

    /// Converts a bar frame to a window frame.
    fn in_window(&self, frame: &NrRect) -> Bounds<Pixels> {
        offset(
            rect(frame),
            f32::from(self.frame.origin.x),
            f32::from(self.frame.origin.y),
        )
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(Ask::Tooltip(None));
        let (x, y) = self.local(event.position);
        if event.button == MouseButton::Right
            || (event.button == MouseButton::Left && event.modifiers.control)
        {
            self.tab_menu(event.position, x, y, cx);
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        let hit = nr_title_bar_hit(x, y);
        match hit.control {
            NrBarControl::Computer => {
                self.computers_menu(cx);
                return;
            }
            NrBarControl::Menu => {
                self.app_menu(cx);
                return;
            }
            NrBarControl::Sidebar => toggle_sidebar(),
            NrBarControl::Back => nr_tab_back(),
            NrBarControl::Forward => nr_tab_forward(),
            NrBarControl::Close => nr_tab_close(hit.tab as usize),
            NrBarControl::Home => nr_home_open(),
            NrBarControl::Tab => {
                nr_tab_select(hit.tab as usize);
                nr_title_bar_hold(hit.tab as usize, x, y);
            }
            NrBarControl::Update => {
                // Opens the update dialog: download the update, or restart into it.
                if !self.bar.downloading {
                    crate::updates::request(true, cx);
                }
                return;
            }
            // Anywhere else on the bar moves the window, and a double click does whatever the
            // system title-bar setting says.
            NrBarControl::Bar => {
                if event.click_count == 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
                return;
            }
        }
        cx.emit(Ask::Changed);
    }

    /// The pointer moved with the left button down, so the held tab, if any, follows it. Returns
    /// whether a tab is being dragged.
    fn carry(&mut self, at: Point<Pixels>, window: &Window, cx: &mut Context<Self>) -> bool {
        let (x, y) = self.local(at);
        match nr_title_bar_carry(x, y, f64::from(window.scale_factor())) {
            NrBarCarry::Still => return false,
            NrBarCarry::Moved => self.bar = Bar::read(),
            NrBarCarry::Carried => {}
        }
        self.pointer = Some(at);
        cx.emit(Ask::Tooltip(None));
        cx.notify();
        true
    }

    /// The left button was released anywhere in the window; a dragged tab settles in place.
    fn let_go(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        if event.button == MouseButton::Left && nr_title_bar_let_go() {
            cx.emit(Ask::Changed);
        }
    }

    /// The middle button was released; the core decides what happens to the tab under it.
    fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let (x, y) = self.local(event.position);
        if event.button == MouseButton::Middle && nr_title_bar_middle_up(x, y) {
            cx.emit(Ask::Tooltip(None));
            cx.emit(Ask::Changed);
        }
    }

    /// Hangs the menu of the computers under their switcher (`menus::computers`).
    fn computers_menu(&self, cx: &mut Context<Self>) {
        let under = self.in_window(&self.laid.bar.computer);
        let again: kit::menu::Again = Rc::new(|_| menu_computers());
        cx.emit(Ask::Menu {
            which: NrMenu::Computers,
            again,
            at: point(under.origin.x, under.origin.y + under.size.height),
            below: true,
        });
    }

    /// Hangs the app's menu (`menus::app`) under its button, their right edges in line.
    fn app_menu(&self, cx: &mut Context<Self>) {
        let under = self.in_window(&self.laid.bar.menu);
        let wide = px(kit::menu::Menus::width_of(&menu_app()));
        let again: kit::menu::Again = Rc::new(|_| menu_app());
        cx.emit(Ask::Menu {
            which: NrMenu::App,
            again,
            at: point(under.right() - wide, under.bottom()),
            below: true,
        });
    }

    /// Opens a tab's menu at the pointer on right click.
    fn tab_menu(&self, at: Point<Pixels>, x: f64, y: f64, cx: &mut Context<Self>) {
        let again: kit::menu::Again = Rc::new(move |_| menu_tab(x, y));
        cx.emit(Ask::Menu {
            which: NrMenu::Tab,
            again,
            at,
            below: false,
        });
    }

    fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        over: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if event.pressed_button == Some(MouseButton::Left) && self.carry(event.position, window, cx)
        {
            return;
        }
        let pointer = over.then_some(event.position);
        if pointer == self.pointer {
            return;
        }
        self.pointer = pointer;
        cx.notify();
        let Some(at) = pointer else {
            cx.emit(Ask::Tooltip(None));
            return;
        };
        // The core's tooltip for the control under the resting pointer.
        let (x, y) = self.local(at);
        let mut frame = kit::core::empty_rect();
        let update = c(&self.bar.update);
        // SAFETY: a NUL-terminated name and a rect to fill.
        let words = text(&unsafe { nr_title_bar_tooltip(x, y, update.as_ptr(), &mut frame) });
        if words.is_empty() {
            cx.emit(Ask::Tooltip(None));
        } else {
            cx.emit(Ask::Tooltip(Some((self.in_window(&frame), words))));
        }
    }

    /// Scrolls the tab row when the tabs overflow, by a trackpad's sideways travel or a mouse
    /// wheel's sideways or up-and-down travel (`title_bar::row_travel`).
    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let (across, down, unit) = match event.delta {
            ScrollDelta::Pixels(delta) => {
                (-f64::from(delta.x), -f64::from(delta.y), NR_WHEEL_POINTS)
            }
            ScrollDelta::Lines(delta) => {
                (-f64::from(delta.x), -f64::from(delta.y), NR_WHEEL_CLICKS)
            }
        };
        let (x, y) = self.local(event.position);
        match nr_title_bar_scroll(x, y, across, down, unit) {
            NrBarScroll::Moved => {
                cx.stop_propagation();
                cx.notify();
            }
            NrBarScroll::Kept => cx.stop_propagation(),
            NrBarScroll::PassOn => {}
        }
    }

    fn listen(&self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity();
        let bar = entity.clone();
        on_bubble_over(window, hitbox, move |event: &MouseDownEvent, window, cx| {
            bar.update(cx, |bar, cx| bar.mouse_down(event, window, cx));
        });
        let bar = entity.clone();
        on_bubble_over(window, hitbox, move |event: &MouseUpEvent, _, cx| {
            bar.update(cx, |bar, cx| bar.mouse_up(event, cx));
        });
        let bar = entity.clone();
        on_bubble(window, move |event: &MouseUpEvent, _, cx| {
            bar.update(cx, |bar, cx| bar.let_go(event, cx));
        });
        let bar = entity.clone();
        on_bubble_over(window, hitbox, move |event: &ScrollEvent, _, cx| {
            bar.update(cx, |bar, cx| bar.scroll(event, cx));
        });
        let (bar, over) = (entity, hitbox.clone());
        on_bubble(window, move |event: &MouseMoveEvent, window, cx| {
            let hovered = over.is_hovered(window);
            bar.update(cx, |bar, cx| bar.mouse_move(event, hovered, window, cx));
        });
    }

    /// The tab row's scroll offset and each tab's width as last drawn, for a check.
    fn said_tabs(&self) -> String {
        let widths: Vec<String> = self
            .laid
            .tabs
            .iter()
            .map(|tab| format!("{:.1}", tab.frame.width))
            .collect();
        format!(
            "tabs\toffset {} shown {}\twidths {}",
            self.laid.bar.offset.round() as i64,
            self.laid.bar.tabs.width.round() as i64,
            widths.join(" ")
        )
    }
}

impl EventEmitter<Ask> for TitleBar {}

impl Screen for TitleBar {
    fn reload(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.bar = Bar::read();
        cx.notify();
    }

    fn place(&mut self, frame: Bounds<Pixels>, _: &NrWindowLayout, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            cx.notify();
        }
    }
}

impl Render for TitleBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bar = cx.entity();
        kit::controls::placed("title-bar", cx.entity_id(), self.frame).child(
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                move |_, hitbox, window, cx| {
                    bar.update(cx, |bar, cx| {
                        bar.laid = paint(window, cx, &bar.bar, bar.frame, bar.pointer);
                        bar.listen(&hitbox, window, cx);
                    })
                },
            )
            .size_full(),
        )
    }
}

/// The hover level of button `key` now, given whether the pointer is over it. While a fade is
/// in progress the window keeps redrawing until every button settles.
fn fade(window: &mut Window, key: &CStr, on: bool) -> f32 {
    let now = kit::motion::now();
    // SAFETY: a NUL-terminated key.
    let level = unsafe { nr_hover_level(key.as_ptr(), on, now) };
    if !nr_hover_settled(now) {
        window.request_animation_frame();
    }
    level.level as f32
}

/// The face for tab titles.
fn title_face() -> Face {
    Face::sans(12.0, 500.0)
}

/// The bar's window frame and the pointer position, if any, which each part needs to place
/// itself and show hover.
struct Placed {
    frame: Bounds<Pixels>,
    pointer: Option<Point<Pixels>>,
}

impl Placed {
    /// Converts a core bar rect to window coordinates.
    fn at(&self, bounds: Bounds<Pixels>) -> Bounds<Pixels> {
        offset(
            bounds,
            f32::from(self.frame.origin.x),
            f32::from(self.frame.origin.y),
        )
    }

    /// Whether the pointer is over a core-laid-out rect.
    fn lit(&self, bounds: Bounds<Pixels>) -> bool {
        self.pointer
            .is_some_and(|pointer| contains(&self.at(bounds), pointer))
    }

    /// Fills a control's background with the text colour at opacity `strength`.
    fn light(&self, window: &mut Window, bounds: Bounds<Pixels>, strength: f32) {
        rounded(
            window,
            self.at(bounds),
            mixed(Token::Foreground, strength),
            CONTROL_RADIUS,
        );
    }
}

/// Draws the bar in `frame`, with the pointer's window position if any. Returns the core's
/// layout.
fn paint(
    window: &mut Window,
    cx: &mut App,
    read: &Bar,
    frame: Bounds<Pixels>,
    pointer: Option<Point<Pixels>>,
) -> Laid {
    let place = Placed { frame, pointer };
    kit::scene::title_bar(window, frame);
    kit::materials::lay(window, northroom_core::skin::Surface::TitleBar, frame);
    fill(window, frame, color(Token::TitleBar));
    kit::frames::paint(window, cx, northroom_core::skin::Frame::TitleBar, frame);
    let measured = &read.measured;
    // The pointer in the core's bar coordinates; the tab under it shows its close button.
    let pointed = pointer.map(|at| NrPoint {
        x: f64::from(at.x - frame.origin.x),
        y: f64::from(at.y - frame.origin.y),
    });
    // In full screen the window buttons are hidden and the bar reclaims their space.
    let window_buttons = match super::window_frame::has_buttons(window) {
        true => WindowButtons::Shown,
        false => WindowButtons::Hidden,
    };
    // SAFETY: `measured` and `shared` hold one width per tab, and `pointed` one point or none.
    let bar = unsafe {
        nr_title_bar_lay_out(
            f64::from(frame.size.width),
            read.computer.as_ref().map_or(-1.0, |shown| shown.width),
            measured.as_ptr(),
            read.shared.as_ptr(),
            measured.len(),
            !read.update.is_empty(),
            pointed
                .as_ref()
                .map_or(std::ptr::null(), std::ptr::from_ref),
            window_buttons,
        )
    };
    let tabs: Vec<NrTitleBarTab> = (0..bar.tab_count)
        .map(|index| {
            let mut tab: NrTitleBarTab = zeroed();
            // SAFETY: a tab to fill.
            unsafe { nr_title_bar_tab(index, &mut tab) };
            tab
        })
        .collect();
    if let Some(sidebar) = read.sidebar {
        paint_sidebar(window, cx, sidebar, rect(&bar.sidebar), &place);
    }
    if let Some(computer) = &read.computer {
        paint_computer(window, cx, computer, &bar, &place);
    }
    paint_ways(window, cx, read, &bar, &place);

    let tabs_frame = rect(&bar.tabs);
    let clip = bar.clipped.then(|| gpui::ContentMask {
        bounds: place.at(tabs_frame),
    });
    // A dragged tab draws last, on the bar background, over the tabs it passes and over the
    // fades at the row's ends.
    let carried = usize::try_from(bar.carried).ok();
    window.with_content_mask(clip, |window| {
        // A tab wholly outside the row is not painted: at the least width most of a long row
        // is out of sight, and each faded name costs a paint per glyph.
        let seen = |index: usize| rect(&tabs[index].frame).intersects(&tabs_frame);
        for index in (0..tabs.len()).filter(|&index| Some(index) != carried && seen(index)) {
            paint_tab(window, cx, read, &place, index, &tabs[index], tabs_frame);
        }
        paint_row_fade(
            window,
            place.at(rect(&bar.fade_before)),
            TOWARD_LEFT_DEGREES,
        );
        paint_row_fade(
            window,
            place.at(rect(&bar.fade_after)),
            TOWARD_RIGHT_DEGREES,
        );
        if let Some(index) = carried {
            let tab = &tabs[index];
            let ground = place.at(rect(&tab.frame));
            rounded(window, ground, color(Token::Frame), CONTROL_RADIUS);
            paint_tab(window, cx, read, &place, index, tab, tabs_frame);
        }
    });
    paint_update(window, cx, read, rect(&bar.update), &place);
    paint_menu(window, cx, rect(&bar.menu), &place);
    Laid { bar, tabs }
}

/// The angle that runs a linear gradient left to right.
const TOWARD_RIGHT_DEGREES: f32 = 90.0;
/// The angle that runs a linear gradient right to left.
const TOWARD_LEFT_DEGREES: f32 = 270.0;

/// Fades the tabs under `over` into the bar, fully at the side `angle_degrees` runs toward
/// (`TOWARD_RIGHT_DEGREES` or `TOWARD_LEFT_DEGREES`), so an end of the row that hides tabs shows
/// there is more. An empty `over` paints nothing.
fn paint_row_fade(window: &mut Window, over: Bounds<Pixels>, angle_degrees: f32) {
    if kit::core::is_empty(&over) {
        return;
    }
    let ground = color(Token::TitleBar);
    window.paint_quad(gpui::fill(
        over,
        gpui::linear_gradient(
            angle_degrees,
            gpui::linear_color_stop(theme::faded(ground, 0.0), 0.0),
            gpui::linear_color_stop(ground, 1.0),
        ),
    ));
}

/// Paints the button that hides and shows the sidebar, at 50% opacity while there is none to
/// show (Settings, or no drive yet). A dot at its corner says a session needs the person in a
/// sidebar that is put away.
fn paint_sidebar(
    window: &mut Window,
    cx: &mut App,
    sidebar: SidebarButton,
    button: Bounds<Pixels>,
    place: &Placed,
) {
    let level = fade(window, c"sidebar", sidebar.works && place.lit(button));
    place.light(window, button, 0.08 * level);
    let ink = color(Token::Foreground);
    let ink = if sidebar.works {
        ink
    } else {
        theme::faded(ink, 0.5)
    };
    let glyph = place.at(kit::core::inset(button, 6.0, 6.0));
    icons::draw(window, cx, Glyph::Sidebar, glyph, ink);
    if sidebar.needs_you {
        paint_needs_you(window, cx, glyph);
    }
}

/// Paints the computer switcher: a screen, the name of the computer shown and a caret, lit
/// under the pointer. A dot at the screen's corner says a session needs the person on a
/// computer that is not shown.
fn paint_computer(
    window: &mut Window,
    cx: &mut App,
    computer: &Computer,
    bar: &NrTitleBar,
    place: &Placed,
) {
    let button = rect(&bar.computer);
    let level = fade(window, c"computer", place.lit(button));
    place.light(window, button, 0.08 * level);
    let ink = color(Token::Foreground);
    let glyph = place.at(rect(&bar.computer_glyph));
    icons::draw(window, cx, Glyph::Monitor, glyph, ink);
    if computer.needs_you {
        paint_needs_you(window, cx, glyph);
    }
    let top = f32::from(place.at(button).center().y) - 8.0;
    draw_line(
        window,
        cx,
        &computer.name,
        title_face(),
        ink,
        f32::from(place.frame.origin.x) + bar.computer_label_x as f32,
        top,
        16.0,
        bar.computer_label_width as f32 + 1.0,
        None,
    );
    icons::draw(
        window,
        cx,
        Glyph::CaretDown,
        place.at(rect(&bar.computer_caret)),
        color(Token::MutedForeground),
    );
}

/// Paints back, forward and home, which is lit while Home shows. Back and forward each highlight on hover when enabled and draw
/// their arrow at 50% opacity when not.
fn paint_ways(window: &mut Window, cx: &mut App, read: &Bar, bar: &NrTitleBar, place: &Placed) {
    let text_color = color(Token::Foreground);
    let (back, forward) = (rect(&bar.back), rect(&bar.forward));
    let back_level = fade(window, c"back", read.back && place.lit(back));
    place.light(window, back, 0.08 * back_level);
    let forward_level = fade(window, c"forward", read.forward && place.lit(forward));
    place.light(window, forward, 0.08 * forward_level);
    // A disabled arrow draws at 50% opacity.
    let half = |open: bool| {
        if open {
            text_color
        } else {
            theme::faded(text_color, 0.5)
        }
    };
    icons::draw(
        window,
        cx,
        Glyph::ArrowLeft,
        place.at(kit::core::inset(back, 6.0, 6.0)),
        half(read.back),
    );
    icons::draw(
        window,
        cx,
        Glyph::ArrowRight,
        place.at(kit::core::inset(forward, 6.0, 6.0)),
        half(read.forward),
    );
    let home = rect(&bar.home);
    let home_level = fade(window, c"home", read.home || place.lit(home));
    place.light(window, home, 0.08 * home_level);
    icons::draw(
        window,
        cx,
        Glyph::House,
        place.at(kit::core::inset(home, 6.0, 6.0)),
        text_color,
    );
}

/// Paints tab `index` where the core placed it in `tabs_frame`: its background when active or
/// hovered, its glyph, its title shortened where the core says it doesn't fit, and its close
/// button over the end of the title when the core shows it.
fn paint_tab(
    window: &mut Window,
    cx: &mut App,
    read: &Bar,
    place: &Placed,
    index: usize,
    placed: &NrTitleBarTab,
    tabs_frame: Bounds<Pixels>,
) {
    let tab = rect(&placed.frame);
    let is_active = index == read.active;
    let hovered = place.lit(tab) && place.lit(tabs_frame);
    if is_active {
        place.light(window, tab, 0.08);
    } else if hovered {
        // An inactive tab fills at 5% and uses the text colour while hovered.
        place.light(window, tab, 0.05);
    }
    let shade = if is_active || hovered {
        color(Token::Foreground)
    } else {
        color(Token::MutedForeground)
    };
    paint_tab_mark(
        window,
        cx,
        read,
        index,
        place.at(rect(&placed.glyph)),
        shade,
    );
    paint_tab_title(window, cx, read, index, placed, place, shade);
    if placed.close_shown {
        paint_tab_close(window, cx, place, rect(&placed.close));
    }
}

/// Paints tab `index`'s title where the core placed it: whole, faded out over its end, or cut
/// in the middle keeping its own part (`NrShort`).
fn paint_tab_title(
    window: &mut Window,
    cx: &mut App,
    read: &Bar,
    index: usize,
    placed: &NrTitleBarTab,
    place: &Placed,
    shade: Hsla,
) {
    let left = f32::from(place.frame.origin.x);
    let x = left + placed.label_x as f32;
    let top = f32::from(place.frame.origin.y) + 13.0;
    let title = &read.titles[index];
    let room = (placed.name_end - placed.label_x) as f32;
    let fade = (left + placed.fade_start as f32)..(left + placed.name_end as f32);
    match (placed.short, read.kept[index]) {
        // The core cuts only a title with an own part (`Bar::shared`).
        (NrShort::Cut, Some(kept)) => {
            let cut = cut_keeping(title, title_face(), room, kept);
            draw_line(
                window,
                cx,
                &cut,
                title_face(),
                shade,
                x,
                top,
                16.0,
                room,
                None,
            );
        }
        (NrShort::Cut, None) => {
            draw_line(
                window,
                cx,
                title,
                title_face(),
                shade,
                x,
                top,
                16.0,
                room,
                None,
            );
        }
        (NrShort::Faded, _) => {
            draw_fading_line(
                window,
                cx,
                title,
                title_face(),
                shade,
                x,
                top,
                16.0,
                Some(fade),
            );
        }
        (NrShort::Whole, _) => {
            draw_fading_line(window, cx, title, title_face(), shade, x, top, 16.0, None);
        }
    }
}

/// Paints the icon at the start of tab `index` in `slot`: its terminal agent's logo, else its
/// glyph, with the session activity dot in the corner, as on its card and row. A tab another
/// program opened a file in, not gone to yet, has a still dot there in the text colour.
fn paint_tab_mark(
    window: &mut Window,
    cx: &mut App,
    read: &Bar,
    index: usize,
    slot: Bounds<Pixels>,
    shade: Hsla,
) {
    let terminal = &read.terminals[index];
    if !kit::lists::thumbs::paint_logo(window, cx, &terminal.logo, slot, shade)
        && let Some(glyph) = read.glyphs[index]
    {
        icons::draw(window, cx, glyph, slot, shade);
    }
    let look = nr_terminal_look(terminal.activity);
    let dot = text(&look.dot);
    if !dot.is_empty() {
        paint_corner_dot(
            window,
            cx,
            slot,
            &text(&look.sign),
            theme::faded(theme::named(&dot), look.dot_fade),
        );
    } else if read.unseen[index] {
        paint_corner_dot(window, cx, slot, Sign::Dot.name(), color(Token::StatusInfo));
    }
}

/// Draws the dot that says a session needs the person at the corner of a control's `glyph`.
fn paint_needs_you(window: &mut Window, cx: &App, glyph: Bounds<Pixels>) {
    let dot = text(&nr_terminal_look(Activity::NeedsYou as u32).sign);
    paint_corner_dot(window, cx, glyph, &dot, color(Token::StatusWarning));
}

/// Draws a 5 pt `sign` dot (`kit::signs`) at the bottom-right of `slot`, ringed in the bar
/// colour so it reads against the mark.
fn paint_corner_dot(window: &mut Window, cx: &App, slot: Bounds<Pixels>, sign: &str, shade: Hsla) {
    let at = frame(
        f32::from(slot.origin.x + slot.size.width) - 4.0,
        f32::from(slot.origin.y + slot.size.height) - 4.0,
        5.0,
        5.0,
    );
    oval(
        window,
        inset(kit::signs::reach(sign, at), -1.5, -1.5),
        color(Token::Frame),
    );
    kit::signs::paint(window, cx, sign, at, shade);
}

/// Paints a tab's close mark (`kit::controls::close`).
fn paint_tab_close(window: &mut Window, cx: &mut App, place: &Placed, close: Bounds<Pixels>) {
    use kit::controls::close::{Shown, State, draw};
    draw(
        window,
        cx,
        place.at(close),
        State::of(place.lit(close)),
        Shown::REST,
    );
}

/// Paints the update button: a ghost icon button in the call-to-action colour showing an arrow
/// in a circle, or a spinner while downloading (when the button is disabled).
fn paint_update(
    window: &mut Window,
    cx: &mut App,
    read: &Bar,
    button: Bounds<Pixels>,
    place: &Placed,
) {
    if kit::core::is_empty(&button) {
        return;
    }
    let level = fade(window, c"update", !read.downloading && place.lit(button));
    place.light(window, button, 0.08 * level);
    let middle = place.at(button).center();
    let glyph = Bounds {
        origin: point(middle.x - px(7.0), middle.y - px(7.0)),
        size: gpui::size(px(14.0), px(14.0)),
    };
    if read.downloading {
        // `animate-spin`: one turn per second, linear.
        spinner::paint(
            window,
            cx,
            glyph,
            Token::Cta,
            kit::motion::now(),
            kit::platform::reduce_motion(),
        );
    } else {
        icons::draw(window, cx, Glyph::ArrowCircleUp, glyph, color(Token::Cta));
    }
}

/// Paints the button that opens the app's menu, lit under the pointer.
fn paint_menu(window: &mut Window, cx: &mut App, button: Bounds<Pixels>, place: &Placed) {
    let level = fade(window, c"menu", place.lit(button));
    place.light(window, button, 0.08 * level);
    let glyph = place.at(kit::core::inset(button, 6.0, 6.0));
    icons::draw(window, cx, Glyph::Menu, glyph, color(Token::Foreground));
}

// MARK: A check's steps

pub fn register(table: &mut Table) {
    table.answer(Route::Event(NrScriptEvent::Tabs), said_tabs);
    table.answer(Route::Kind(NrScriptKind::UpdateChanged), update_changed);
    table.answer(Route::Kind(NrScriptKind::UpdateCheck), update_check);
}

/// `ev:tabs`: the tab row's scroll offset and each tab's width, after a fresh draw.
fn said_tabs(_: &Step, _: &mut Pointer, window: &mut Window, cx: &mut App) -> Answer {
    window.draw(cx).clear(cx);
    let bar = workspace(window).read(cx).bar.clone();
    eprintln!("{}", bar.read(cx).said_tabs());
    Answer::Done
}

/// The update status changed; the bar's button and the menu bar item follow it.
fn update_changed(_: &Step, _: &mut Pointer, window: &mut Window, cx: &mut App) -> Answer {
    workspace(window).update(cx, |workspace, cx| workspace.changed(window, cx));
    Answer::Done
}

/// `update:check` (`number` 1) or `update:background`.
fn update_check(step: &Step, _: &mut Pointer, window: &mut Window, cx: &mut App) -> Answer {
    workspace(window).update(cx, |_, cx| crate::updates::request(step.number == 1, cx));
    Answer::Done
}
