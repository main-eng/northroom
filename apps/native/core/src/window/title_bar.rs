//! The strip across the top of the window: the sidebar's button, the computer it shows, Back,
//! Forward and Home, the open tabs, the update button and the menu's (`menus::app`).
//!
//! The shell measures text and passes the widths in. Everything else is decided here: layout,
//! hit testing, tooltips, tab scrolling and the fades over the row's ends that hide tabs, tab
//! dragging, and when a tab shows its cross and where its name fades.

use crate::board::Frame;
use crate::columns::TabId;
use crate::window::text_size;

/// The computer switcher, which is here only while another computer is paired: 8 pt padding, a
/// 14 pt glyph, 6 pt to the name, 4 pt to a 10 pt caret and 8 pt padding. It follows the
/// sidebar's button, in the place of Back, which comes 6 pt after it. A name wider than the most
/// is cut at its end.
const SWITCHER_GLYPH: f64 = 14.0;
const SWITCHER_LABEL: f64 = 8.0 + SWITCHER_GLYPH + 6.0;
const SWITCHER_LABEL_MOST: f64 = 200.0;
const SWITCHER_CARET: f64 = 10.0;
const SWITCHER_CARET_GAP: f64 = 4.0;
const SWITCHER_END: f64 = 8.0;
const PAST_SWITCHER: f64 = 6.0;
/// Forward and Home follow Back. The tabs start 12 pt after Home, so that the buttons and the tabs
/// read as two groups.
const TABS_PAST_BACK: f64 = 3.0 * BUTTON + 12.0;
/// The gap between tabs.
const TAB_GAP: f64 = 2.0;
/// How far the fade over an end of the tab row reaches once tabs are scrolled out of sight past
/// it.
const ROW_FADE: f64 = 32.0;
/// Less than this hidden past an end of the tab row shows no fade there.
const ROW_FADE_LEAST: f64 = 0.5;
/// Tab width limits.
const TAB_LEAST: f64 = 64.0;
const TAB_MOST: f64 = 176.0;
/// A bar button: 26 pt square, 8 pt below the bar's top.
const BUTTON: f64 = 26.0;
const BUTTON_TOP: f64 = 8.0;
/// A tab's chrome besides its name: 8 pt padding, a 14 pt glyph, 6 pt to the name and 8 pt
/// padding. The cross takes no room because it is drawn over the end of the name.
const TAB_PADDING: f64 = 8.0;
const TAB_GLYPH: f64 = 14.0;
const TAB_LABEL: f64 = TAB_PADDING + TAB_GLYPH + 6.0;
const TAB_CHROME: f64 = TAB_LABEL + TAB_PADDING;
/// A tab's cross: the close mark's 20 pt square (`kit::controls::close`), 3 pt inside the tab's
/// right edge, which is also what it has above and below.
const CLOSE: f64 = 20.0;
const CLOSE_INSET: f64 = 3.0;
/// A name is fully faded this far before a cross drawn over it.
const CLOSE_CLEAR: f64 = 2.0;
/// A name that does not fit fades over this length, capped at half its room.
const TITLE_FADE: f64 = 16.0;
/// Slack for measuring error: a name this far past its room still counts as fitting.
const TITLE_SLACK: f64 = 1.0;
/// Inset of the menu button from the bar's right end, and of the tab row from the buttons there.
const EDGE: f64 = 8.0;

/// Text the bar shows.
pub const BACK: &str = "Back";
pub const FORWARD: &str = "Forward";
pub const HOME: &str = "Home";

/// The bar's current content, as measured by the shell.
pub struct Shown<'a> {
    pub width: f64,
    /// How wide the shown computer's name is; `None` with no other computer to switch to.
    pub computer: Option<f64>,
    /// Each tab's name width in the tab font.
    pub titles: &'a [f64],
    /// How wide, in the tab font, the start is that each tab's name shares with another's, up
    /// to where its own part begins (`own_parts`); `None` for a name that shares none.
    pub shared: &'a [Option<f64>],
    /// Whether each tab can close; its cross shows on hover.
    pub closes: &'a [bool],
    /// The pointer position, while it is over the bar.
    pub pointer: Option<(f64, f64)>,
    pub active: usize,
    /// The active tab (`Columns::active_tab_id`); `None` while Home shows.
    pub active_id: Option<TabId>,
    /// The update button sits before the menu's.
    pub update: bool,
    pub window_buttons: WindowButtons,
}

/// Whether the window buttons (close, minimise, zoom) sit at the bar's left end. Full screen
/// hides them, and what follows takes their room.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowButtons {
    Shown,
    Hidden,
}

impl WindowButtons {
    /// Where the bar's first control starts.
    fn first_x(self) -> f64 {
        match self {
            Self::Shown => text_size::past_window_buttons(text_size::shown()),
            Self::Hidden => EDGE,
        }
    }
}

/// What the bar's controls say in their tooltips, and whether Back and Forward can go.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tips<'a> {
    pub can_go_back: bool,
    pub can_go_forward: bool,
    /// What a press on the sidebar's button does; empty while it does nothing.
    pub sidebar: &'a str,
    /// The update button's label; empty while it is hidden.
    pub update: &'a str,
}

/// One tab as it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub frame: Frame,
    /// The glyph for its content.
    pub glyph: Frame,
    /// Where its name starts.
    pub label_x: f64,
    /// How its name is shortened when it does not fit; `None` when it all shows.
    pub short: Option<Short>,
    /// Its cross, when it can close.
    pub close: Option<Close>,
}

/// How a name too long for its tab is shortened.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Short {
    /// It fades out over its end, as a browser fades a long title.
    Faded(Fade),
    /// It is cut in the middle so that it ends by `end`, as Finder cuts a long name: as much
    /// of its start as fits, "…", then its own part (`own_parts`), so "root file 059" reads
    /// "root…059". A name is cut where the start it shares with another tab's would fill the
    /// room up to its fade, which would leave every such tab reading the same.
    Cut { end: f64 },
}

/// Where a name fades: opaque up to `start`, gone at `end`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fade {
    pub start: f64,
    pub end: f64,
}

/// A tab's cross. It takes no room: it is drawn over the end of the name, which fades before
/// it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Close {
    /// Where a press closes the tab.
    pub frame: Frame,
    /// The pointer is on the tab, so the cross is drawn.
    pub shown: bool,
}

/// The switcher between computers: a press opens their menu (`menus::computers`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Switcher {
    pub frame: Frame,
    pub glyph: Frame,
    /// Where the computer's name starts, and the room it has.
    pub label_x: f64,
    pub label_width: f64,
    pub caret: Frame,
}

/// The switcher at `x`, for a computer's name `label` wide.
fn switcher(x: f64, label: f64) -> Switcher {
    let label_width = label.min(SWITCHER_LABEL_MOST);
    let caret_x = x + SWITCHER_LABEL + label_width + SWITCHER_CARET_GAP;
    let square = |x: f64, side: f64| Frame {
        x,
        y: BUTTON_TOP + (BUTTON - side) / 2.0,
        width: side,
        height: side,
    };
    Switcher {
        frame: Frame {
            x,
            y: BUTTON_TOP,
            width: caret_x + SWITCHER_CARET + SWITCHER_END - x,
            height: BUTTON,
        },
        glyph: square(x + 8.0, SWITCHER_GLYPH),
        label_x: x + SWITCHER_LABEL,
        label_width,
        caret: square(caret_x, SWITCHER_CARET),
    }
}

/// Positions of everything on the bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// The button that hides and shows the sidebar, first whether the sidebar shows or not, so
    /// the press that hid it is made again in the same place.
    pub sidebar: Option<Frame>,
    /// The computer switcher, while there is another computer.
    pub computer: Option<Switcher>,
    pub back: Option<Frame>,
    pub forward: Option<Frame>,
    pub home: Option<Frame>,
    pub tabs: Vec<Tab>,
    /// The visible part of the tab row, and whether the tabs overflow it (clipped and
    /// scrolled).
    pub tabs_view: Option<Frame>,
    pub clipped: bool,
    pub update: Option<Frame>,
    /// The button that opens the app's menu, last at the right, where browsers have theirs.
    pub menu: Option<Frame>,
    /// How far the tabs are scrolled, and the row's length.
    pub offset: f64,
    pub length: f64,
}

impl Layout {
    /// The fades over the start and the end of the tab row, where tabs are scrolled out of
    /// sight, so the row shows there is more of it. Each reaches as far as tabs are hidden past
    /// its end, up to `ROW_FADE`, so it grows in as the row starts to move instead of appearing
    /// at once. Less than `ROW_FADE_LEAST` hidden has none.
    pub fn row_fades(&self) -> (Option<Frame>, Option<Frame>) {
        let Some(view) = self.tabs_view else {
            return (None, None);
        };
        let reach = |hidden: f64| hidden.min(ROW_FADE).min(view.width / 2.0);
        let before = reach(self.offset);
        let after = reach(self.length - view.width - self.offset);
        let fade = |x: f64, width: f64| {
            (width >= ROW_FADE_LEAST).then_some(Frame {
                x,
                y: view.y,
                width,
                height: view.height,
            })
        };
        (
            fade(view.x, before),
            fade(view.x + view.width - after, after),
        )
    }
}

/// What a point on the bar is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Control {
    /// The button that hides and shows the sidebar.
    Sidebar,
    /// The computer switcher.
    Computer,
    Back,
    Forward,
    Home,
    Update,
    /// The menu button.
    Menu,
    /// The cross of the tab at this index.
    Close(usize),
    Tab(usize),
    /// The bar itself, which moves the window.
    Bar,
}

/// A pressed tab. Once the pointer passes the drag threshold (`row_pointer::drag_starts`) the tab
/// follows it along the row and the other tabs make room at the nearest place, as browser tabs
/// do.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Held {
    tab: usize,
    /// Where the press was.
    pressed: (f64, f64),
    /// The press's offset from the tab's left edge.
    grab: f64,
    carried: bool,
    /// The pointer's x along the bar.
    pointer: f64,
}

/// The result of dragging a held tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Carry {
    /// No tab is dragged: none is held, or the pointer has not moved far enough.
    Still,
    /// The tab follows the pointer without changing place.
    Carried,
    /// The tab moved from the first index to the second.
    Moved(usize, usize),
}

/// Bar state kept between draws: tab scroll, the tab last scrolled into view, the last layout
/// and the held tab.
#[derive(Debug, Default)]
pub struct TitleBar {
    revealed: Option<TabId>,
    layout: Layout,
    held: Option<Held>,
}

fn button(x: f64) -> Frame {
    Frame {
        x,
        y: BUTTON_TOP,
        width: BUTTON,
        height: BUTTON,
    }
}

fn contains(frame: Option<Frame>, x: f64, y: f64) -> bool {
    frame.is_some_and(|frame| {
        x >= frame.x && x < frame.x + frame.width && y >= frame.y && y < frame.y + frame.height
    })
}

impl TitleBar {
    /// Lays the bar out for `shown`. A newly active tab (opened, chosen, or the neighbour of a
    /// closed active tab) is scrolled into view. Otherwise the scroll stays put, clamped to the
    /// row, so closing another tab leaves the rest in place.
    pub fn lay_out(&mut self, shown: &Shown) -> &Layout {
        let menu = button(shown.width - EDGE - BUTTON);
        let update = shown.update.then(|| button(menu.x - BUTTON));
        let first = shown.window_buttons.first_x();
        let past_sidebar = first + BUTTON;
        let computer = shown.computer.map(|label| switcher(past_sidebar, label));
        let back = computer.map_or(past_sidebar, |computer| {
            computer.frame.x + computer.frame.width + PAST_SWITCHER
        });
        let origin = back + TABS_PAST_BACK;
        let mut layout = Layout {
            sidebar: Some(button(first)),
            computer,
            back: Some(button(back)),
            forward: Some(button(back + BUTTON)),
            home: Some(button(back + 2.0 * BUTTON)),
            update,
            menu: Some(menu),
            offset: self.layout.offset,
            ..Layout::default()
        };
        let wanted: Vec<f64> = shown
            .titles
            .iter()
            .map(|title| title + TAB_CHROME)
            .collect();
        // The row ends an inset before the buttons at the bar's right end.
        let end = update.unwrap_or(menu).x - EDGE;
        let available = (end - origin).max(TAB_LEAST);
        let strip = strip(&wanted, available, TAB_GAP, TAB_LEAST, TAB_MOST);
        let view = strip.length.min(available);
        layout.tabs_view = Some(Frame {
            x: origin,
            y: 0.0,
            width: view,
            height: crate::window::TITLE_BAR_HEIGHT,
        });
        layout.clipped = strip.length > available;
        layout.length = strip.length;
        let newly = shown.active_id != self.revealed;
        self.revealed = shown.active_id;
        if newly && shown.active_id.is_some() {
            let before: f64 =
                strip.widths.iter().take(shown.active).sum::<f64>() + TAB_GAP * shown.active as f64;
            let width = strip.widths.get(shown.active).copied().unwrap_or(0.0);
            // A fade's room past the tab, so an end that hides more tabs does not fade over it.
            layout.offset = crate::scroll::route::reveal(
                layout.offset,
                view,
                strip.length,
                before - ROW_FADE,
                before + width + ROW_FADE,
            );
        }
        layout.offset = crate::scroll::route::clamp(layout.offset, view, strip.length);
        self.held = self.held.filter(|held| held.tab < shown.titles.len());
        let carried = self.held.filter(|held| held.carried);
        // The pointer is on a tab only inside the visible part of the row.
        let pointer = shown
            .pointer
            .filter(|&(x, y)| contains(layout.tabs_view, x, y));
        let mut x = origin - layout.offset;
        for (index, &width) in strip.widths.iter().enumerate() {
            let left = match carried {
                Some(held) if held.tab == index => carried_left(held, width, origin, view, &layout),
                _ => x,
            };
            let frame = Frame {
                x: left,
                y: BUTTON_TOP,
                width,
                height: BUTTON,
            };
            let pointed = pointer.is_some_and(|(x, y)| contains(Some(frame), x, y));
            let close = shown.closes[index].then(|| Close {
                frame: close_frame(frame),
                shown: pointed,
            });
            let name = Name {
                width: shown.titles[index],
                shared: shown.shared[index],
            };
            layout.tabs.push(place_tab(frame, name, close));
            x += width + TAB_GAP;
        }
        self.layout = layout;
        &self.layout
    }

    /// The bar as last laid out.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Holds tab `tab`, pressed at (`x`, `y`). It is dragged once the pointer moves.
    pub fn hold(&mut self, tab: usize, x: f64, y: f64) {
        self.held = self.layout.tabs.get(tab).map(|placed| Held {
            tab,
            pressed: (x, y),
            grab: x - placed.frame.x,
            carried: false,
            pointer: x,
        });
    }

    /// Moves the pressed pointer to (`x`, `y`) on a screen of `scale` pixels per point. Past the
    /// drag threshold the held tab follows it and takes the nearest place. The row is reordered
    /// now, so a second carry before the next layout counts from the new order.
    pub fn carry(&mut self, x: f64, y: f64, scale: f64) -> Carry {
        let Some(mut held) = self.held else {
            return Carry::Still;
        };
        let (dx, dy) = (x - held.pressed.0, y - held.pressed.1);
        if !held.carried && !crate::list::row_pointer::drag_starts(dx, dy, scale) {
            return Carry::Still;
        }
        held.carried = true;
        held.pointer = x;
        let from = held.tab;
        let to = self.place_for(held);
        held.tab = to;
        self.held = Some(held);
        if to == from {
            return Carry::Carried;
        }
        let tab = self.layout.tabs.remove(from);
        self.layout.tabs.insert(to, tab);
        Carry::Moved(from, to)
    }

    /// Releases the held tab where it is. Returns whether it was dragged.
    pub fn let_go(&mut self) -> bool {
        self.held.take().is_some_and(|held| held.carried)
    }

    /// The tab being dragged, if any. It is drawn over the others.
    pub fn carried(&self) -> Option<usize> {
        self.held.filter(|held| held.carried).map(|held| held.tab)
    }

    /// The tab index nearest where `held` is drawn.
    fn place_for(&self, held: Held) -> usize {
        let tabs = &self.layout.tabs;
        let Some(view) = self.layout.tabs_view else {
            return held.tab;
        };
        let width = tabs[held.tab].frame.width;
        let left = carried_left(held, width, view.x, view.width, &self.layout);
        let others: Vec<f64> = tabs
            .iter()
            .enumerate()
            .filter(|&(index, _)| index != held.tab)
            .map(|(_, tab)| tab.frame.width)
            .collect();
        nearest_place(&others, view.x - self.layout.offset, TAB_GAP, left)
    }

    /// Scrolls the tabs by wheel travel along the row `travel` (positive is right, `row_travel`)
    /// in `unit` (`scroll::route::wheel_scrolled`), clamped to the row. Returns whether they
    /// moved.
    pub fn scroll(&mut self, travel: f64, unit: u32) -> bool {
        let Some(view) = self.layout.tabs_view else {
            return false;
        };
        let moved = crate::scroll::route::wheel_scrolled(
            self.layout.offset,
            travel,
            unit,
            view.width,
            self.layout.length,
        );
        let changed = moved != self.layout.offset;
        self.layout.offset = moved;
        changed
    }

    /// Whether (`x`, `y`) is over the tab row, where sideways scrolling applies.
    pub fn over_tabs(&self, x: f64, y: f64) -> bool {
        contains(self.layout.tabs_view, x, y)
    }

    /// The control at (`x`, `y`). Tabs and crosses count only inside the visible part of the
    /// row.
    pub fn hit(&self, x: f64, y: f64) -> Control {
        let layout = &self.layout;
        let in_tabs = contains(layout.tabs_view, x, y);
        let tab = || {
            layout
                .tabs
                .iter()
                .position(|tab| contains(Some(tab.frame), x, y))
                .filter(|_| in_tabs)
        };
        if contains(layout.sidebar, x, y) {
            Control::Sidebar
        } else if contains(layout.computer.map(|computer| computer.frame), x, y) {
            Control::Computer
        } else if contains(layout.back, x, y) {
            Control::Back
        } else if contains(layout.forward, x, y) {
            Control::Forward
        } else if contains(layout.home, x, y) {
            Control::Home
        } else if contains(layout.update, x, y) {
            Control::Update
        } else if contains(layout.menu, x, y) {
            Control::Menu
        } else if let Some(index) = tab().filter(|&index| layout.tabs[index].closes_at(x, y)) {
            Control::Close(index)
        } else if let Some(index) = tab() {
            Control::Tab(index)
        } else {
            Control::Bar
        }
    }

    /// The tab under (`x`, `y`), cross included. A right click opens its menu
    /// (`menus::tab_menu`); a middle-button release closes it unless it is the last.
    pub fn tab_at(&self, x: f64, y: f64) -> Option<usize> {
        match self.hit(x, y) {
            Control::Close(tab) | Control::Tab(tab) => Some(tab),
            _ => None,
        }
    }

    /// The tooltip and frame for the control under (`x`, `y`), from what each control says
    /// (`Tips`). Disabled Back or Forward and tabs have none.
    pub fn tooltip(&self, x: f64, y: f64, tips: &Tips) -> Option<(Frame, String)> {
        let layout = &self.layout;
        let (frame, words) = match self.hit(x, y) {
            Control::Sidebar => (layout.sidebar, tips.sidebar),
            Control::Computer => (
                layout.computer.map(|computer| computer.frame),
                crate::menus::computers::COMPUTER,
            ),
            Control::Home => (layout.home, HOME),
            Control::Update => (layout.update, tips.update),
            Control::Menu => (layout.menu, crate::menus::app::MENU),
            Control::Back if tips.can_go_back => (layout.back, BACK),
            Control::Forward if tips.can_go_forward => (layout.forward, FORWARD),
            _ => return None,
        };
        (!words.is_empty()).then(|| {
            (
                frame.expect("the control under the point has a frame"),
                words.to_owned(),
            )
        })
    }
}

/// The travel along the tab row for a wheel's `across` and `down` travel (positive is right and
/// down) in `unit`. A mouse wheel's click goes by its larger axis, a tie counting as vertical
/// as in `scroll::route`, so a wheel that turns only up and down moves the row too, down toward
/// the later tabs, as browser and editor tab rows do. Trackpad travel moves it only sideways,
/// so a swipe down the bar leaves it and a diagonal swipe cannot shake it back and forth.
pub fn row_travel(across: f64, down: f64, unit: u32) -> f64 {
    match unit {
        crate::scroll::route::WHEEL_CLICKS if down.abs() >= across.abs() => down,
        _ => across,
    }
}

/// The left edge of the dragged tab `held`, `width` wide: kept under the pointer at the press
/// offset and inside the visible row, `view` wide from `origin`.
fn carried_left(held: Held, width: f64, origin: f64, view: f64, layout: &Layout) -> f64 {
    let first = origin.max(origin - layout.offset);
    let last = (origin + view).min(origin - layout.offset + layout.length) - width;
    (held.pointer - held.grab).clamp(first, last.max(first))
}

/// The place for a tab with its left edge at `left`, among tabs `others` wide laid from `start`
/// with `gap` between them: the place whose left edge is nearest, the first on a tie.
pub fn nearest_place(others: &[f64], start: f64, gap: f64, left: f64) -> usize {
    let mut edge = start;
    let mut nearest = (0, (left - start).abs());
    for (index, width) in others.iter().enumerate() {
        edge += width + gap;
        let distance = (left - edge).abs();
        if distance < nearest.1 {
            nearest = (index + 1, distance);
        }
    }
    nearest.0
}

impl Tab {
    /// Whether a press at (`x`, `y`) is on its cross.
    fn closes_at(&self, x: f64, y: f64) -> bool {
        contains(self.close.map(|close| close.frame), x, y)
    }
}

/// The cross frame for `tab`: inside its right edge, vertically centred.
fn close_frame(tab: Frame) -> Frame {
    Frame {
        x: tab.x + tab.width - CLOSE_INSET - CLOSE,
        y: tab.y + (tab.height - CLOSE) / 2.0,
        width: CLOSE,
        height: CLOSE,
    }
}

/// A tab's name as the layout weighs it: its width, and the width of the start it shares with
/// another tab's name (`Shown::shared`).
#[derive(Clone, Copy)]
struct Name {
    width: f64,
    shared: Option<f64>,
}

/// The tab at `frame` with `name`. The name runs from the glyph to the padding, or to just
/// before a drawn cross, and fades where it does not fit, or is cut in the middle where a fade
/// would show only the start it shares with another tab's name (`Short`).
fn place_tab(frame: Frame, name: Name, close: Option<Close>) -> Tab {
    let label_x = frame.x + TAB_LABEL;
    let limit = match close {
        Some(Close {
            frame: cross,
            shown: true,
        }) => cross.x - CLOSE_CLEAR,
        Some(Close { shown: false, .. }) | None => frame.x + frame.width - TAB_PADDING,
    };
    Tab {
        frame,
        glyph: Frame {
            x: frame.x + TAB_PADDING,
            y: frame.y + (frame.height - TAB_GLYPH) / 2.0,
            width: TAB_GLYPH,
            height: TAB_GLYPH,
        },
        label_x,
        short: shortened(label_x, name, limit),
        close,
    }
}

/// How `name`, starting at `start`, is shortened to end by `limit`; `None` when it fits.
fn shortened(start: f64, name: Name, limit: f64) -> Option<Short> {
    let fade = fade(start, name.width, limit)?;
    Some(match name.shared {
        Some(shared) if start + shared >= fade.start => Short::Cut { end: limit },
        Some(_) | None => Short::Faded(fade),
    })
}

/// The fade for a name `title` wide from `start` so it is gone at `limit`; `None` when it ends
/// by then.
fn fade(start: f64, title: f64, limit: f64) -> Option<Fade> {
    if start + title <= limit + TITLE_SLACK {
        return None;
    }
    let room = (limit - start).max(0.0);
    Some(Fade {
        start: limit - TITLE_FADE.min(room / 2.0),
        end: limit,
    })
}

/// Where each of `names` begins to be its own (a byte offset), for a name cut in the middle
/// (`Short::Cut`): the start of the word it first differs in from the name it shares the
/// longest start with, a word being a run of letters or of digits, so "root file 051" keeps
/// "051" and "IMG_0042" keeps "0042". `None` for a name that differs from every other in its
/// first word, or whose whole is another's start, since its own start then shows what it is.
pub fn own_parts(names: &[&str]) -> Vec<Option<usize>> {
    let mut order: Vec<usize> = (0..names.len()).collect();
    order.sort_by(|&left, &right| names[left].cmp(names[right]));
    // In that order a name shares its longest start with one beside it.
    let mut shared = vec![0; names.len()];
    for pair in order.windows(2) {
        let alike = shared_start(names[pair[0]], names[pair[1]]);
        for &name in pair {
            shared[name] = alike.max(shared[name]);
        }
    }
    names
        .iter()
        .zip(shared)
        .map(|(name, shared)| own_part(name, shared))
        .collect()
}

/// How many bytes `left` and `right` start with alike, ending between characters.
fn shared_start(left: &str, right: &str) -> usize {
    left.char_indices()
        .zip(right.chars())
        .take_while(|((_, one), other)| one == other)
        .last()
        .map_or(0, |((at, character), _)| at + character.len_utf8())
}

/// Where `name`'s own part begins when its first `shared` bytes are another name's too: the
/// start of the word the first byte after them is in.
fn own_part(name: &str, shared: usize) -> Option<usize> {
    let differs = name.get(shared..)?.chars().next()?;
    let word = WordKind::of(differs);
    let start = name[..shared]
        .char_indices()
        .rev()
        .take_while(|&(_, character)| word.is_some() && WordKind::of(character) == word)
        .last()
        .map_or(shared, |(at, _)| at);
    (shared > 0 && start > 0).then_some(start)
}

/// What a word of a name is made of: a word is a run of one kind.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WordKind {
    Letters,
    Digits,
}

impl WordKind {
    /// The kind of word `character` belongs to; `None` for what stands between words.
    fn of(character: char) -> Option<Self> {
        if character.is_numeric() {
            Some(Self::Digits)
        } else if character.is_alphabetic() {
            Some(Self::Letters)
        } else {
            None
        }
    }
}

/// Title bar tabs laid out in `available` points with `gap` between them.
#[derive(Clone, Debug, PartialEq)]
pub struct Strip {
    /// Each tab's width.
    pub widths: Vec<f64>,
    /// Total length with gaps; more than `available` when the row must scroll.
    pub length: f64,
}

/// Lays out tabs that want `wanted` points each, clamped to `least`..=`most`. When they do not
/// fit, they shrink like flex items (`flex-shrink: 1`): each gives up room in proportion to its
/// width, and a tab that reaches `least` stops while the others give up the rest. If every tab
/// is at `least` and they still overflow, the row is longer than `available` and scrolls.
pub fn strip(wanted: &[f64], available: f64, gap: f64, least: f64, most: f64) -> Strip {
    let base: Vec<f64> = wanted
        .iter()
        .map(|width| width.clamp(least, most))
        .collect();
    let gaps = gap * base.len().saturating_sub(1) as f64;
    let mut tabs = Shrinking {
        widths: base.clone(),
        frozen: vec![false; base.len()],
        base,
        least,
    };
    loop {
        let room = available - gaps - tabs.frozen_width();
        let asked = tabs.free_width();
        if asked <= room || asked == 0.0 {
            break;
        }
        // Every unfrozen tab gives up the same share of its width.
        if !tabs.shrink_free((asked - room) / asked) {
            break;
        }
        // Tabs that froze at `least` kept more than their share, so the rest start over.
        tabs.restore_free();
    }
    let length = tabs.widths.iter().sum::<f64>() + gaps;
    Strip {
        widths: tabs.widths,
        length,
    }
}

/// Tabs shrinking like flex items: each one's original width, current width, and whether it
/// froze at `least`.
struct Shrinking {
    base: Vec<f64>,
    widths: Vec<f64>,
    frozen: Vec<bool>,
    least: f64,
}

impl Shrinking {
    /// Total width of the tabs frozen at `least`.
    fn frozen_width(&self) -> f64 {
        self.widths
            .iter()
            .zip(&self.frozen)
            .map(|(width, &held)| if held { *width } else { 0.0 })
            .sum::<f64>()
    }

    /// Total width of the unfrozen tabs.
    fn free_width(&self) -> f64 {
        self.base
            .iter()
            .zip(&self.frozen)
            .filter(|(_, &held)| !held)
            .map(|(width, _)| *width)
            .sum()
    }

    /// Shrinks each unfrozen tab by `share` of its width, freezing any that would go below
    /// `least`. Returns whether any froze.
    fn shrink_free(&mut self, share: f64) -> bool {
        let mut froze = false;
        for index in 0..self.base.len() {
            if self.frozen[index] {
                continue;
            }
            let shrunk = self.base[index] * (1.0 - share);
            if shrunk < self.least {
                self.widths[index] = self.least;
                self.frozen[index] = true;
                froze = true;
            } else {
                self.widths[index] = shrunk;
            }
        }
        froze
    }

    /// Restores unfrozen tabs to their original widths.
    fn restore_free(&mut self) {
        for index in 0..self.base.len() {
            if !self.frozen[index] {
                self.widths[index] = self.base[index];
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scroll::route::{WHEEL_CLICKS, WHEEL_POINTS};

    /// A bar whose tab row holds 1012 pt: 8 pt in from the menu button, 8 from the right end,
    /// less the 202 before the first tab.
    const WIDTH: f64 = 1256.0;

    /// No name shares its start with another's, for up to 64 tabs.
    const NONE_SHARED: [Option<f64>; 64] = [None; 64];

    fn shown<'a>(titles: &'a [f64], closes: &'a [bool], active: usize) -> Shown<'a> {
        Shown {
            computer: None,
            width: WIDTH,
            titles,
            shared: &NONE_SHARED[..titles.len()],
            closes,
            pointer: None,
            active,
            // Tabs keep their places in these rows: a tab's id is its place.
            active_id: Some(TabId(active as u64)),
            update: false,
            window_buttons: WindowButtons::Shown,
        }
    }

    fn tips(can_go_back: bool, can_go_forward: bool, update: &str) -> Tips<'_> {
        Tips {
            can_go_back,
            can_go_forward,
            sidebar: "Hide Sidebar",
            update,
        }
    }

    #[test]
    fn tabs_that_fit_keep_their_widths() {
        let laid = strip(&[40.0, 100.0, 300.0], 1000.0, 2.0, 64.0, 176.0);
        assert_eq!(laid.widths, [64.0, 100.0, 176.0]);
        assert_eq!(laid.length, 344.0);
    }

    #[test]
    fn tabs_shrink_in_proportion_before_the_row_scrolls() {
        // Two tabs of 176 and 88 in 200 (198 after the gap): each gives up a quarter.
        let laid = strip(&[176.0, 88.0], 200.0, 2.0, 64.0, 176.0);
        assert!(
            (laid.widths[0] - 132.0).abs() < 1e-9 && (laid.widths[1] - 66.0).abs() < 1e-9,
            "{laid:?}"
        );
        assert!((laid.length - 200.0).abs() < 1e-9);
    }

    #[test]
    fn a_tab_at_its_least_stops_and_the_others_give_up_the_rest() {
        // 176 and 70 in 182 (180 after the gap): in proportion the second would be 51; it
        // stops at 64 and the first takes what is left.
        let laid = strip(&[176.0, 70.0], 182.0, 2.0, 64.0, 176.0);
        assert!(
            (laid.widths[0] - 116.0).abs() < 1e-9 && laid.widths[1] == 64.0,
            "{laid:?}"
        );
        assert!((laid.length - 182.0).abs() < 1e-9);
    }

    #[test]
    fn tabs_all_at_their_least_make_a_row_that_scrolls() {
        let laid = strip(&[176.0; 10], 300.0, 2.0, 64.0, 176.0);
        assert_eq!(laid.widths, [64.0; 10]);
        assert_eq!(laid.length, 658.0);
    }

    #[test]
    fn no_tabs_make_an_empty_row() {
        assert_eq!(
            strip(&[], 300.0, 2.0, 64.0, 176.0),
            Strip {
                widths: vec![],
                length: 0.0
            }
        );
    }

    #[test]
    fn a_tab_asks_for_its_name_and_glyph_and_nothing_for_its_cross() {
        let mut bar = TitleBar::default();
        let layout = bar
            .lay_out(&shown(&[40.0, 60.0], &[false, true], 1))
            .clone();
        // 36 of chrome and the name, whether the tab can close or not.
        assert_eq!(
            layout.tabs[0].frame,
            Frame {
                x: 202.0,
                y: 8.0,
                width: 76.0,
                height: 26.0
            }
        );
        assert_eq!(
            layout.tabs[0].glyph,
            Frame {
                x: 210.0,
                y: 14.0,
                width: 14.0,
                height: 14.0
            }
        );
        assert_eq!(layout.tabs[1].frame.x, 202.0 + 76.0 + 2.0);
        assert_eq!(layout.tabs[1].frame.width, 96.0);
        assert_eq!(layout.tabs[1].label_x, 280.0 + 28.0);
        assert_eq!(layout.tabs[1].short, None, "a name that fits shows whole");
        // The cross sits inside the tab's right edge, over the end of the name, and is not
        // drawn with the pointer elsewhere.
        assert_eq!(
            layout.tabs[1].close,
            Some(Close {
                frame: Frame {
                    x: 280.0 + 96.0 - 23.0,
                    y: 11.0,
                    width: 20.0,
                    height: 20.0
                },
                shown: false
            })
        );
        assert_eq!(layout.tabs[0].close, None);
        assert!(!layout.clipped);
    }

    #[test]
    fn the_pointer_on_a_tab_shows_its_cross_over_a_name_that_fades_out_before_it() {
        let titles = [40.0, 60.0];
        let closes = [true, true];
        let mut bar = TitleBar::default();
        let rested = bar.lay_out(&shown(&titles, &closes, 1)).clone();
        // On the second tab, selected, which runs from 280 to 376.
        let pointed = bar
            .lay_out(&Shown {
                pointer: Some((290.0, 20.0)),
                ..shown(&titles, &closes, 1)
            })
            .clone();
        let frames = |layout: &Layout| -> Vec<(Frame, f64)> {
            layout
                .tabs
                .iter()
                .map(|tab| (tab.frame, tab.label_x))
                .collect()
        };
        assert_eq!(
            frames(&rested),
            frames(&pointed),
            "the cross moves no tab and no name"
        );
        assert_eq!(pointed.tabs_view, rested.tabs_view);
        let cross = pointed.tabs[1].close.expect("it can close");
        assert!(cross.shown);
        assert_eq!(cross.frame, rested.tabs[1].close.expect("a cross").frame);
        // The name runs from 308 to 368; the cross starts at 353. Nothing of the name is
        // left 2 before it, after a fade of 16.
        assert_eq!(
            pointed.tabs[1].short,
            Some(Short::Faded(Fade {
                start: 335.0,
                end: 351.0
            }))
        );
        // The other tab, selected or not, shows no cross and its whole name.
        assert_eq!(pointed.tabs[0].close.map(|close| close.shown), Some(false));
        assert_eq!(pointed.tabs[0].short, None);
        let other = bar
            .lay_out(&Shown {
                pointer: Some((210.0, 20.0)),
                ..shown(&titles, &closes, 1)
            })
            .clone();
        assert_eq!(
            (
                other.tabs[0].close.map(|close| close.shown),
                other.tabs[1].close.map(|close| close.shown)
            ),
            (Some(true), Some(false)),
            "a tab that is not selected shows its cross under the pointer too"
        );
    }

    #[test]
    fn a_tab_that_cannot_close_shows_no_cross_under_the_pointer() {
        let mut bar = TitleBar::default();
        let layout = bar
            .lay_out(&Shown {
                pointer: Some((210.0, 20.0)),
                ..shown(&[40.0], &[false], 0)
            })
            .clone();
        assert_eq!((layout.tabs[0].close, layout.tabs[0].short), (None, None));
        assert_eq!(bar.hit(264.0, 20.0), Control::Tab(0));
    }

    #[test]
    fn a_name_too_long_for_its_tab_fades_out_at_the_tabs_padding() {
        // A tab is at most 176 wide: a name of 200 has 140 of it, from 230 to 370.
        let mut bar = TitleBar::default();
        let rested = bar
            .lay_out(&shown(&[200.0, 40.0], &[true, true], 0))
            .clone();
        assert_eq!(rested.tabs[0].frame.width, 176.0);
        assert_eq!(
            rested.tabs[0].short,
            Some(Short::Faded(Fade {
                start: 354.0,
                end: 370.0
            }))
        );
        // On hover it is gone 2 before the cross, which starts at 355.
        let pointed = bar
            .lay_out(&Shown {
                pointer: Some((210.0, 20.0)),
                ..shown(&[200.0, 40.0], &[true, true], 0)
            })
            .clone();
        assert_eq!(
            pointed.tabs[0].short,
            Some(Short::Faded(Fade {
                start: 337.0,
                end: 353.0
            }))
        );
    }

    #[test]
    fn a_narrow_tabs_name_fades_over_no_more_than_half_its_room() {
        // Twenty tabs at their least, 64: a name has 28 of it, and 14 under the pointer.
        let titles = [176.0; 20];
        let closes = [true; 20];
        let mut bar = TitleBar::default();
        let rested = bar.lay_out(&shown(&titles, &closes, 0)).clone();
        assert_eq!(
            rested.tabs[0].short,
            Some(Short::Faded(Fade {
                start: 244.0,
                end: 258.0
            }))
        );
        let pointed = bar
            .lay_out(&Shown {
                pointer: Some((210.0, 20.0)),
                ..shown(&titles, &closes, 0)
            })
            .clone();
        assert_eq!(pointed.tabs[0].frame.width, 64.0);
        assert_eq!(
            pointed.tabs[0].short,
            Some(Short::Faded(Fade {
                start: 235.5,
                end: 241.0
            }))
        );
        assert_eq!(bar.hit(250.0, 20.0), Control::Close(0));
        assert_eq!(bar.hit(240.0, 20.0), Control::Tab(0));
    }

    #[test]
    fn a_crowded_tab_whose_shared_start_fills_its_room_is_cut_in_the_middle() {
        // Twenty tabs at their least: a name has 28 from 230, fading from 244.
        let titles = [176.0; 20];
        let closes = [true; 20];
        let mut shared = [Some(60.0); 20];
        // A start of 10 ends before the fade, which shows what follows it.
        shared[1] = Some(10.0);
        shared[2] = None;
        let mut bar = TitleBar::default();
        let rested = bar
            .lay_out(&Shown {
                shared: &shared,
                ..shown(&titles, &closes, 0)
            })
            .clone();
        assert_eq!(rested.tabs[0].short, Some(Short::Cut { end: 258.0 }));
        assert!(matches!(rested.tabs[1].short, Some(Short::Faded(_))));
        assert!(matches!(rested.tabs[2].short, Some(Short::Faded(_))));
        // Under the pointer it ends before the cross instead.
        let pointed = bar
            .lay_out(&Shown {
                shared: &shared,
                pointer: Some((210.0, 20.0)),
                ..shown(&titles, &closes, 0)
            })
            .clone();
        assert_eq!(pointed.tabs[0].short, Some(Short::Cut { end: 241.0 }));
        // A name that fits shows whole, whatever it shares.
        let roomy = bar
            .lay_out(&Shown {
                shared: &[Some(30.0), Some(30.0)],
                ..shown(&[40.0, 40.0], &[true, true], 0)
            })
            .clone();
        assert_eq!(roomy.tabs[0].short, None);
    }

    #[test]
    fn a_name_keeps_the_word_it_first_differs_in_from_names_that_start_alike() {
        let files: Vec<String> = (0..60).map(|n| format!("root file {n:03}")).collect();
        let mut names: Vec<&str> = files.iter().map(String::as_str).collect();
        names.extend([
            "IMG_0042",
            "IMG_0043",
            "Notes on cats",
            "Notes on dogs",
            "Northroom plan",
            "file10",
            "file11",
            "Terminal",
            "Terminal",
            "Space 0",
            "Space 01",
            "café crème",
            "café noir",
        ]);
        let kept = own_parts(&names);
        let own = |at: usize| kept[at].map(|from| &names[at][from..]);
        assert_eq!(own(0), Some("000"));
        assert_eq!(own(59), Some("059"));
        assert_eq!((own(60), own(61)), (Some("0042"), Some("0043")));
        assert_eq!((own(62), own(63)), (Some("cats"), Some("dogs")));
        assert_eq!(own(64), None, "differs within its first word");
        assert_eq!((own(65), own(66)), (Some("10"), Some("11")));
        assert_eq!((own(67), own(68)), (None, None), "the same name");
        assert_eq!(own(69), None, "the whole of another's start");
        assert_eq!(own(70), Some("01"));
        assert_eq!((own(71), own(72)), (Some("crème"), Some("noir")));
        assert_eq!(own_parts(&["alone"]), [None]);
        assert!(own_parts(&[]).is_empty());
    }

    #[test]
    fn a_pointer_outside_the_rows_view_is_on_no_tab() {
        let titles = [176.0; 20];
        let closes = [true; 20];
        let mut bar = TitleBar::default();
        // Scrolled 306, the fifth tab runs from 160 to 224: at 165 it is under Home, out of the
        // row's view.
        let layout = bar
            .lay_out(&Shown {
                pointer: Some((165.0, 20.0)),
                ..shown(&titles, &closes, 19)
            })
            .clone();
        assert_eq!(layout.tabs[4].frame.x, 160.0);
        assert!(layout
            .tabs
            .iter()
            .all(|tab| !tab.close.expect("a cross").shown));
    }

    #[test]
    fn without_the_window_buttons_every_control_starts_at_the_bars_edge() {
        let titles = [40.0, 40.0, 40.0];
        let closes = [false; 3];
        let mut bar = TitleBar::default();
        // Beside the window's own buttons, the sidebar's button starts 86 in, and Back after it.
        let beside = bar.lay_out(&shown(&titles, &closes, 0)).clone();
        assert_eq!(beside.sidebar, Some(button(86.0)));
        assert_eq!(
            (beside.back, beside.forward),
            (Some(button(112.0)), Some(button(138.0)))
        );
        assert_eq!(beside.home, Some(button(164.0)));
        assert_eq!(beside.tabs[0].frame.x, 202.0);
        // In full screen they are hidden: the sidebar's button is 8 in, matching the right-end
        // inset, and everything after it moves left by 78.
        let hidden = Shown {
            window_buttons: WindowButtons::Hidden,
            ..shown(&titles, &closes, 0)
        };
        let full = bar.lay_out(&hidden).clone();
        assert_eq!(
            (full.sidebar, full.back, full.forward),
            (Some(button(8.0)), Some(button(34.0)), Some(button(60.0)))
        );
        assert_eq!(full.home, Some(button(86.0)));
        assert_eq!(full.tabs_view.map(|view| view.x), Some(124.0));
        let lefts: Vec<f64> = full.tabs.iter().map(|tab| tab.frame.x).collect();
        assert_eq!(lefts, [124.0, 202.0, 280.0]);
        assert_eq!(bar.hit(10.0, 20.0), Control::Sidebar);
        assert_eq!(bar.hit(130.0, 20.0), Control::Tab(0));
        // A dragged tab takes its places from the row's new start.
        bar.hold(0, 144.0, 20.0);
        assert_eq!(bar.carry(204.0, 20.0, 2.0), Carry::Moved(0, 1));
        assert_eq!(bar.lay_out(&hidden).tabs[1].frame.x, 184.0);
        assert!(bar.let_go());
    }

    #[test]
    fn the_update_button_takes_room_from_the_tabs() {
        let titles = [176.0; 12];
        let closes = [false; 12];
        let mut bar = TitleBar::default();
        let without = bar
            .lay_out(&shown(&titles, &closes, 0))
            .tabs_view
            .expect("tabs")
            .width;
        let with = bar
            .lay_out(&Shown {
                update: true,
                ..shown(&titles, &closes, 0)
            })
            .clone();
        // The row gives up the update button's 26 pt; the tabs shrink to fit.
        assert!((without - 1012.0).abs() < 1e-9, "{without}");
        assert!((with.tabs_view.expect("tabs").width - 986.0).abs() < 1e-9);
        // The menu button is last whether there is an update or not, so it is always found there.
        assert_eq!(with.menu, Some(button(WIDTH - 34.0)));
        assert_eq!(bar.lay_out(&shown(&titles, &closes, 0)).menu, with.menu);
        assert_eq!(with.update, Some(button(WIDTH - 60.0)));
        // The row ends 8 pt before them.
        let view = with.tabs_view.expect("tabs");
        assert!((view.x + view.width - (WIDTH - 60.0 - 8.0)).abs() < 1e-9);
    }

    #[test]
    fn a_tab_just_chosen_stops_a_fade_short_of_the_end_that_hides_more() {
        let titles = [176.0; 20];
        let closes = [false; 20];
        let mut bar = TitleBar::default();
        bar.lay_out(&shown(&titles, &closes, 0));
        // Tab 15 runs from 990 to 1054 in the row, past the 1012 shown: it is scrolled in until
        // the end fade, over the tabs still hidden, lies past it and not over its close button.
        let chosen = bar.lay_out(&shown(&titles, &closes, 15)).clone();
        assert_eq!(chosen.offset, 1054.0 + ROW_FADE - 1012.0);
        assert_eq!(chosen.tabs[15].frame.x + 64.0, 202.0 + 1012.0 - ROW_FADE);
        // Back to the first tab, the fade's room before it is clamped away.
        assert_eq!(bar.lay_out(&shown(&titles, &closes, 0)).offset, 0.0);
    }

    #[test]
    fn a_tab_just_chosen_is_scrolled_into_view_and_a_scroll_is_held_to_the_row() {
        let titles = [176.0; 20];
        let closes = [false; 20];
        let mut bar = TitleBar::default();
        // Twenty tabs at their least: 20 × 64 and 19 gaps, more than the 1012 the bar holds.
        let first = bar.lay_out(&shown(&titles, &closes, 0)).clone();
        assert!(first.clipped);
        assert_eq!((first.length, first.offset), (1318.0, 0.0));
        let last = bar.lay_out(&shown(&titles, &closes, 19)).clone();
        assert_eq!(last.offset, 1318.0 - 1012.0);
        assert_eq!(last.tabs[19].frame.x + 64.0, 202.0 + 1012.0);
        // Redrawn with no change, it stays put; a scroll stops at either end.
        assert_eq!(bar.lay_out(&shown(&titles, &closes, 19)).offset, 306.0);
        assert!(bar.scroll(-100.0, WHEEL_POINTS));
        assert_eq!(bar.layout().offset, 206.0);
        assert!(bar.scroll(-400.0, WHEEL_POINTS));
        assert_eq!(bar.layout().offset, 0.0);
        assert!(!bar.scroll(-10.0, WHEEL_POINTS));
        assert!(bar.scroll(1000.0, WHEEL_POINTS));
        assert_eq!(bar.layout().offset, 306.0);
        // A wheel's click with ⇧ held goes 40 points.
        assert!(bar.scroll(-1.0, WHEEL_CLICKS));
        assert_eq!(bar.layout().offset, 266.0);
    }

    #[test]
    fn a_mouse_wheel_turned_up_or_down_moves_the_row_and_a_trackpad_moves_it_only_sideways() {
        // A wheel's click turned down goes toward the later tabs, up toward the first.
        assert_eq!(row_travel(0.0, 3.0, WHEEL_CLICKS), 3.0);
        assert_eq!(row_travel(0.0, -3.0, WHEEL_CLICKS), -3.0);
        // A click goes by its larger axis; a tie counts as vertical.
        assert_eq!(row_travel(-5.0, 2.0, WHEEL_CLICKS), -5.0);
        assert_eq!(row_travel(2.0, -2.0, WHEEL_CLICKS), -2.0);
        // A trackpad's swipe down the bar leaves the row; its sideways travel moves it.
        assert_eq!(row_travel(0.0, 30.0, WHEEL_POINTS), 0.0);
        assert_eq!(row_travel(-12.0, 30.0, WHEEL_POINTS), -12.0);
    }

    #[test]
    fn an_end_of_the_row_that_hides_tabs_fades_and_one_that_hides_none_does_not() {
        let titles = [176.0; 20];
        let closes = [false; 20];
        let mut bar = TitleBar::default();
        let fade = |x: f64, width: f64| {
            Some(Frame {
                x,
                y: 0.0,
                width,
                height: crate::window::TITLE_BAR_HEIGHT,
            })
        };
        // Tabs that fit hide nothing.
        let fits = bar.lay_out(&shown(&titles[..3], &closes[..3], 0)).clone();
        assert_eq!(fits.row_fades(), (None, None));
        // Twenty tabs at the row's start hide 306 pt past its end, which fades its last 32.
        let start = bar.lay_out(&shown(&titles, &closes, 0)).clone();
        assert_eq!(start.row_fades(), (None, fade(202.0 + 1012.0 - 32.0, 32.0)));
        // Moved 10 pt, the start fades by as much as it hides.
        assert!(bar.scroll(10.0, WHEEL_POINTS));
        let moved = bar.lay_out(&shown(&titles, &closes, 0)).clone();
        assert_eq!(moved.row_fades(), (fade(202.0, 10.0), fade(1182.0, 32.0)));
        // At the row's end only the start fades.
        assert!(bar.scroll(1000.0, WHEEL_POINTS));
        let end = bar.lay_out(&shown(&titles, &closes, 0)).clone();
        assert_eq!(end.row_fades(), (fade(202.0, 32.0), None));
    }

    #[test]
    fn closing_another_tab_leaves_the_row_where_it_is_scrolled() {
        let titles = [176.0; 20];
        let closes = [true; 20];
        let mut bar = TitleBar::default();
        // The last of twenty tabs is active and in view; the row is then wheeled to its start.
        bar.lay_out(&shown(&titles, &closes, 19));
        assert!(bar.scroll(-1000.0, WHEEL_POINTS));
        assert_eq!(bar.layout().offset, 0.0);
        // The third tab closes: the active tab is the same one, now the nineteenth of
        // nineteen, and the row stays at its start.
        let closed = bar
            .lay_out(&Shown {
                active_id: Some(TabId(19)),
                ..shown(&titles[..19], &closes[..19], 18)
            })
            .clone();
        assert_eq!(closed.offset, 0.0);
        assert_eq!(closed.tabs[2].frame.x, 202.0 + 2.0 * 66.0);
        // The active tab closes: its neighbour is active now, and is brought into view.
        let next = bar
            .lay_out(&Shown {
                active_id: Some(TabId(18)),
                ..shown(&titles[..18], &closes[..18], 17)
            })
            .clone();
        assert_eq!(next.offset, next.length - 1012.0);
    }

    #[test]
    fn a_row_scrolled_past_its_end_by_a_tab_closing_is_held_to_its_end() {
        let titles = [176.0; 20];
        let closes = [true; 20];
        let mut bar = TitleBar::default();
        // The first tab is active; the row is wheeled to its end, 306 along.
        bar.lay_out(&shown(&titles, &closes, 0));
        assert!(bar.scroll(1000.0, WHEEL_POINTS));
        assert_eq!(bar.layout().offset, 306.0);
        // The last tab closes: the row is 66 shorter and scrolls back by that much.
        let closed = bar.lay_out(&shown(&titles[..19], &closes[..19], 0)).clone();
        assert_eq!(closed.offset, 240.0);
    }

    #[test]
    fn a_scroll_is_measured_against_the_rows_own_length() {
        // The row's length is the strip's, gaps included, whatever is drawn of it.
        let titles = [176.0; 20];
        let closes = [false; 20];
        let mut bar = TitleBar::default();
        bar.lay_out(&shown(&titles, &closes, 0));
        bar.scroll(10_000.0, WHEEL_POINTS);
        let layout = bar.layout();
        assert_eq!(
            layout.offset,
            layout.length - layout.tabs_view.expect("tabs").width
        );
    }

    #[test]
    fn a_point_is_on_one_control() {
        let mut bar = TitleBar::default();
        bar.lay_out(&Shown {
            update: true,
            ..shown(&[40.0, 60.0], &[false, true], 1)
        });
        assert_eq!(bar.hit(90.0, 20.0), Control::Sidebar);
        assert_eq!(bar.hit(120.0, 20.0), Control::Back);
        assert_eq!(bar.hit(150.0, 20.0), Control::Forward);
        assert_eq!(bar.hit(176.0, 20.0), Control::Home);
        assert_eq!(bar.hit(210.0, 20.0), Control::Tab(0));
        assert_eq!(bar.hit(290.0, 20.0), Control::Tab(1));
        assert_eq!(bar.hit(360.0, 20.0), Control::Close(1));
        assert_eq!(bar.hit(385.0, 20.0), Control::Bar);
        assert_eq!(bar.hit(WIDTH - 20.0, 20.0), Control::Menu);
        assert_eq!(bar.hit(WIDTH - 46.0, 20.0), Control::Update);
        assert_eq!(bar.hit(600.0, 20.0), Control::Bar);
        assert_eq!(
            bar.hit(210.0, 2.0),
            Control::Bar,
            "above the tab, on the bar"
        );
        assert_eq!(
            (bar.tab_at(210.0, 20.0), bar.tab_at(360.0, 20.0)),
            (Some(0), Some(1)),
            "a tab's cross is the tab's"
        );
        assert_eq!(
            (bar.tab_at(385.0, 20.0), bar.tab_at(600.0, 20.0)),
            (None, None)
        );
    }

    #[test]
    fn a_tab_scrolled_out_of_the_row_takes_no_press() {
        let titles = [176.0; 20];
        let closes = [false; 20];
        let mut bar = TitleBar::default();
        bar.lay_out(&shown(&titles, &closes, 19));
        // Scrolled 306, the fifth tab runs from 160 to 224: only its part inside the row's
        // view, from 202, is a tab.
        assert_eq!(bar.layout().tabs[4].frame.x, 160.0);
        assert_eq!(bar.hit(200.0, 20.0), Control::Bar);
        assert_eq!(bar.hit(210.0, 20.0), Control::Tab(4));
    }

    #[test]
    fn a_rested_pointer_names_what_is_open() {
        let mut bar = TitleBar::default();
        bar.lay_out(&shown(&[40.0], &[false], 0));
        assert_eq!(
            bar.tooltip(90.0, 20.0, &tips(false, false, "")),
            Some((button(86.0), "Hide Sidebar".to_owned()))
        );
        assert_eq!(
            bar.tooltip(90.0, 20.0, &Tips::default()),
            None,
            "there is no sidebar to hide"
        );
        assert_eq!(
            bar.tooltip(120.0, 20.0, &tips(false, true, "")),
            None,
            "Back goes nowhere"
        );
        assert_eq!(
            bar.tooltip(120.0, 20.0, &tips(true, false, ""))
                .map(|(_, words)| words),
            Some(BACK.to_owned())
        );
        assert_eq!(
            bar.tooltip(150.0, 20.0, &tips(true, true, ""))
                .map(|(_, words)| words),
            Some(FORWARD.to_owned())
        );
        assert_eq!(
            bar.tooltip(176.0, 20.0, &tips(false, false, "")),
            Some((button(164.0), HOME.to_owned()))
        );
        assert_eq!(
            bar.tooltip(210.0, 20.0, &tips(true, true, "")),
            None,
            "a tab says nothing"
        );
    }

    #[test]
    fn a_carried_tab_goes_to_the_place_nearest_its_left_edge() {
        // Others 100 and 60 wide from 0 with gaps of 2: places start at 0, 102 and 164.
        assert_eq!(nearest_place(&[100.0, 60.0], 0.0, 2.0, -30.0), 0);
        assert_eq!(
            nearest_place(&[100.0, 60.0], 0.0, 2.0, 50.0),
            0,
            "a tie keeps the first"
        );
        assert_eq!(nearest_place(&[100.0, 60.0], 0.0, 2.0, 52.0), 1);
        assert_eq!(nearest_place(&[100.0, 60.0], 0.0, 2.0, 140.0), 2);
        assert_eq!(nearest_place(&[], 0.0, 2.0, 140.0), 0);
    }

    #[test]
    fn the_computer_switcher_follows_the_sidebars_button_and_moves_the_rest_along() {
        let mut bar = TitleBar::default();
        let alone = bar.lay_out(&shown(&[40.0], &[false], 0)).clone();
        assert_eq!(alone.computer, None, "no other computer, no switcher");
        let two = Shown {
            computer: Some(50.0),
            ..shown(&[40.0], &[false], 0)
        };
        let laid = bar.lay_out(&two).clone();
        let switcher = laid.computer.unwrap();
        assert_eq!(
            laid.sidebar, alone.sidebar,
            "the sidebar's button stays put"
        );
        assert_eq!(switcher.frame.x, alone.back.unwrap().x, "in Back's place");
        // 8, a 14 pt glyph, 6, the name, 4, a 10 pt caret and 8.
        assert_eq!(switcher.frame.width, 100.0);
        assert_eq!((switcher.label_x, switcher.label_width), (140.0, 50.0));
        assert_eq!(switcher.caret.x, 194.0);
        let along = |laid: &Layout| {
            [
                laid.back.unwrap().x,
                laid.home.unwrap().x,
                laid.tabs[0].frame.x,
            ]
        };
        assert_eq!(along(&laid), along(&alone).map(|x| x + 106.0));
        assert_eq!(bar.hit(120.0, 20.0), Control::Computer);
        assert_eq!(bar.hit(213.0, 20.0), Control::Bar, "the gap after it");
        assert_eq!(bar.hit(220.0, 20.0), Control::Back);
        let tip = bar.tooltip(120.0, 20.0, &Tips::default());
        assert_eq!(tip.unwrap().1, "Computer");
        // A long name is held to its room.
        let long = bar.lay_out(&Shown {
            computer: Some(400.0),
            ..shown(&[40.0], &[false], 0)
        });
        assert_eq!(long.computer.unwrap().label_width, 200.0);
    }

    #[test]
    fn a_held_tab_is_carried_only_past_a_drags_start() {
        let titles = [40.0, 40.0, 40.0];
        let closes = [false; 3];
        let mut bar = TitleBar::default();
        bar.lay_out(&shown(&titles, &closes, 0));
        // Three tabs 76 wide from 202: at 202, 280 and 358. The first is pressed 20 in.
        bar.hold(0, 222.0, 20.0);
        assert_eq!(
            bar.carry(223.0, 20.0, 2.0),
            Carry::Still,
            "1 point is no drag"
        );
        assert_eq!(bar.carried(), None);
        assert_eq!(bar.carry(223.5, 20.0, 2.0), Carry::Carried, "1.5 points is");
        assert_eq!(bar.carried(), Some(0));
        let laid = bar.lay_out(&shown(&titles, &closes, 0)).clone();
        assert_eq!(laid.tabs[0].frame.x, 203.5, "it follows the pointer");
        assert_eq!(laid.tabs[0].label_x, 203.5 + 28.0);
        assert_eq!(laid.tabs[1].frame.x, 280.0, "the others stay");
        assert!(bar.let_go());
        assert!(!bar.let_go(), "nothing is held after");
        assert_eq!(bar.carry(360.0, 20.0, 2.0), Carry::Still);
    }

    #[test]
    fn a_carried_tab_takes_the_others_places_as_it_passes_them() {
        let titles = [40.0, 40.0, 40.0];
        let closes = [false; 3];
        let mut bar = TitleBar::default();
        bar.lay_out(&shown(&titles, &closes, 0));
        bar.hold(0, 222.0, 20.0);
        // Its left edge at 240 is nearer the first place (202) than the second (280); at 242,
        // the second.
        assert_eq!(bar.carry(260.0, 20.0, 2.0), Carry::Carried);
        assert_eq!(bar.carry(262.0, 20.0, 2.0), Carry::Moved(0, 1));
        // Past the third before the next layout: counted from the new order.
        assert_eq!(bar.carry(360.0, 20.0, 2.0), Carry::Moved(1, 2));
        let laid = bar.lay_out(&shown(&titles, &closes, 2)).clone();
        assert_eq!(bar.carried(), Some(2));
        assert_eq!((laid.tabs[0].frame.x, laid.tabs[1].frame.x), (202.0, 280.0));
        assert_eq!(laid.tabs[2].frame.x, 340.0, "drawn under the pointer");
        // It is clamped to the row's end and start.
        bar.carry(900.0, 20.0, 2.0);
        assert_eq!(
            bar.lay_out(&shown(&titles, &closes, 2)).tabs[2].frame.x,
            358.0
        );
        assert_eq!(bar.carry(0.0, 20.0, 2.0), Carry::Moved(2, 0));
        assert_eq!(
            bar.lay_out(&shown(&titles, &closes, 0)).tabs[0].frame.x,
            202.0
        );
        assert!(bar.let_go());
        let laid = bar.lay_out(&shown(&titles, &closes, 0)).clone();
        assert_eq!(laid.tabs[0].frame.x, 202.0, "it settles in its place");
    }
}
