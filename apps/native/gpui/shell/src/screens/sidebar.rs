//! The sidebar: the drive as a tree (`kit::lists::list`) with the sessions list under it
//! (`kit::lists::sessions`), which starts a session and lists the open ones, and at its foot the
//! computer whose drive it is and the app's menu (`foot`). A folder opens in place under its row, and the file
//! selected shows beside the sidebar. The tree ends where the sessions list starts. Dragging
//! the line between them moves it (`window::sessions_share_dragged`), so the list takes more of
//! the sidebar than half or less; a double click puts the line back in the middle.
//! Dragging the sidebar's right edge makes it wider or narrower (`window::sidebar_width`); a
//! double click puts it back. Both are kept for the drive.
//!
//! Kit owns the rows, scrollers, rename field and drags; the core decides what presses, keys,
//! drags and renames do. This screen places the two in the window and turns their requests
//! into menus, dialogs and effects.

use super::foot::Foot;
use super::{Ask, Folder, Open, Screen, folder_menu, on_bubble};
use crate::script::probe::Probe;
use gpui::{
    App, AppContext, Bounds, Context, CursorStyle, Entity, EventEmitter, FocusHandle, Focusable,
    Hitbox, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Point, Render, Styled, Subscription, Window, canvas, div, px,
};
use kit::core::{c, contains, frame};
use kit::lists::list::{self, List};
use kit::lists::selected;
use kit::lists::sessions::{self, Sessions};
use kit::menu::Opens;
use kit::nr::*;
use northroom_core::window::foot::HEIGHT as FOOT_HEIGHT;
use std::rc::Rc;

/// How far either side of the line above the sessions list a press takes hold of it.
const LINE_REACH: f32 = 3.0;
/// How far inside the sidebar's right edge, and past it, a press takes hold of the edge.
pub const EDGE_REACH: (f32, f32) = (4.0, 3.0);
/// How far the rows are inside their pane of glass over a skin's scene, clear of its corners.
const INSIDE_GLASS: f32 = 6.0;

/// What a drag in the sidebar moves, with how far from it the pointer pressed.
#[derive(Clone, Copy, PartialEq)]
enum Drag {
    /// The line above the sessions list, pressed this far below it.
    Line(f32),
    /// The sidebar's right edge, pressed this far right of it.
    Edge(f32),
}

pub struct Sidebar {
    pub tree: Entity<List>,
    sessions: Entity<Sessions>,
    foot: Entity<Foot>,
    /// The sidebar's window frame.
    frame: Bounds<Pixels>,
    /// Its pane of glass over a skin's scene; the frame itself without one.
    glass: Bounds<Pixels>,
    /// What is being dragged: the line above the sessions list, or the sidebar's edge.
    dragging: Option<Drag>,
    _events: [Subscription; 3],
}

impl Sidebar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tree = cx.new(List::new);
        let sessions = cx.new(|_| Sessions::default());
        let foot = cx.new(|_| Foot::default());
        let events = [
            cx.subscribe_in(&tree, window, Self::tree_event),
            cx.subscribe(&sessions, |sidebar, _, event: &sessions::Event, cx| {
                sidebar.sessions_event(event, cx)
            }),
            cx.subscribe(&foot, |_, _, ask: &Ask, cx| cx.emit(ask.clone())),
        ];
        Self {
            tree,
            sessions,
            foot,
            frame: Bounds::default(),
            glass: Bounds::default(),
            dragging: None,
            _events: events,
        }
    }

    /// Reads the sessions list's rows again (`listed_rows`), and the foot, which says when a
    /// session waits on another computer. The tree is placed again, since the list's height
    /// follows its rows.
    pub fn reload_sessions(&mut self, cx: &mut Context<Self>) {
        let listed = listed_rows();
        self.sessions.update(cx, |list, cx| list.show(listed, cx));
        self.foot.update(cx, |foot, cx| foot.reload(cx));
        self.place_parts(cx);
    }

    /// The sidebar is not drawn for now: a tooltip over a part of it goes with it.
    pub fn put_away(&mut self, cx: &mut Context<Self>) {
        self.sessions.update(cx, |list, cx| list.put_away(cx));
        self.foot.update(cx, |foot, cx| foot.point_at(None, cx));
    }

    /// Puts the rename field over the row of file `id`; false when no row shows it.
    pub fn rename(&self, id: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let row = self
            .tree
            .read(cx)
            .rows()
            .iter()
            .position(|row| row.item.id == id);
        let Some(row) = row else { return false };
        self.tree
            .update(cx, |tree, cx| tree.begin_rename(row, window, cx));
        true
    }

    /// The room of what the sidebar holds: all of it, or what is inside its pane of glass over a
    /// skin's scene, clear of its corners.
    fn inside(&self) -> Bounds<Pixels> {
        if kit::scene::live() {
            self.glass.inset(px(INSIDE_GLASS))
        } else {
            self.frame
        }
    }

    /// The room of the tree and the sessions list, and the foot's under it.
    fn parted(&self) -> (Bounds<Pixels>, Bounds<Pixels>) {
        let inside = self.inside();
        let (left, top) = (f32::from(inside.origin.x), f32::from(inside.origin.y));
        let (wide, tall) = (f32::from(inside.size.width), f32::from(inside.size.height));
        let foot = FOOT_HEIGHT as f32;
        let lists = (tall - foot).max(0.0);
        (
            frame(left, top, wide, lists),
            frame(left, top + lists, wide, foot),
        )
    }

    /// The tree's frame, and under it the frame of the sessions list once the sidebar is
    /// placed.
    fn frames(&self, cx: &App) -> (Bounds<Pixels>, Option<Bounds<Pixels>>) {
        let room = self.parted().0;
        let (left, top) = (f32::from(room.origin.x), f32::from(room.origin.y));
        let (wide, tall) = (f32::from(room.size.width), f32::from(room.size.height));
        let list = self.sessions.read(cx).height(tall);
        let under = (list > 0.0).then(|| frame(left, top + tall - list, wide, list));
        (frame(left, top, wide, tall - list), under)
    }

    fn place_parts(&self, cx: &mut App) {
        let (tree, under) = self.frames(cx);
        self.tree.update(cx, |list, cx| list.place(tree, cx));
        self.sessions.update(cx, |list, cx| list.place(under, cx));
        let foot = self.parted().1;
        self.foot.update(cx, |part, cx| part.place(foot, cx));
    }

    /// The line above the sessions list that a drag moves: `LINE_REACH` either side of the
    /// hairline, across the sidebar.
    fn line(&self, cx: &App) -> Option<Bounds<Pixels>> {
        self.frames(cx).1.map(line_over)
    }

    /// The sidebar's right edge that a drag moves, down the whole sidebar.
    fn edge(&self) -> Bounds<Pixels> {
        let right = f32::from(self.frame.origin.x + self.frame.size.width);
        frame(
            right - EDGE_REACH.0,
            f32::from(self.frame.origin.y),
            EDGE_REACH.0 + EDGE_REACH.1,
            f32::from(self.frame.size.height),
        )
    }

    /// A press on the edge: takes hold of it, or with a double click puts the sidebar back to
    /// the width it starts with.
    fn press_edge(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if event.click_count == 2 {
            self.dragging = None;
            nr_set_sidebar_width(northroom_core::window::SIDEBAR_WIDTH, true);
        } else {
            let right = self.frame.origin.x + self.frame.size.width;
            self.dragging = Some(Drag::Edge(f32::from(event.position.x - right)));
        }
        cx.notify();
    }

    /// A press on the line: takes hold of it, or with a double click puts it back in the
    /// sidebar's middle.
    fn press_line(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if event.click_count == 2 {
            self.dragging = None;
            set_sessions_share(None, true);
        } else if let Some(under) = self.frames(cx).1 {
            self.dragging = Some(Drag::Line(f32::from(event.position.y - under.origin.y)));
        }
        self.place_parts(cx);
        cx.notify();
    }

    /// Moves what is being dragged to the pointer at `at`, and keeps where it is when let go
    /// (`done`). The window lays the sidebar out again at its new width.
    fn drag(&mut self, at: Point<Pixels>, done: bool, window: &Window, cx: &mut Context<Self>) {
        let Some(dragging) = self.dragging else {
            return;
        };
        if done {
            self.dragging = None;
        }
        match dragging {
            Drag::Line(grab) => {
                let room = self.parted().0;
                let tall = f32::from(room.size.height);
                let foot = f32::from(room.origin.y) + tall;
                let share = self
                    .sessions
                    .read(cx)
                    .dragged_share(foot - (f32::from(at.y) - grab), tall);
                set_sessions_share(Some(share), done);
                self.place_parts(cx);
            }
            Drag::Edge(grab) => {
                let asked = f32::from(at.x - self.frame.origin.x) - grab;
                drag_sidebar(
                    f64::from(asked),
                    f64::from(window.viewport_size().width),
                    done,
                );
            }
        }
        cx.notify();
    }

    fn sessions_event(&mut self, event: &sessions::Event, cx: &mut Context<Self>) {
        match event {
            sessions::Event::Shown => cx.emit(Ask::Changed),
            sessions::Event::Tooltip(hint) => cx.emit(Ask::Tooltip(hint.clone())),
            sessions::Event::Said(said) => cx.emit(Ask::Said(said.clone())),
            sessions::Event::Start { choose, at } => self.start_session(*choose, *at, cx),
            // A row's menu runs its entries as the sessions menu's.
            sessions::Event::Menu { files, at } => {
                let files = files.clone();
                let again: kit::menu::Again = Rc::new(move |_| menu_listed_sessions(&files));
                cx.emit(Ask::Menu {
                    which: NrMenu::Sessions,
                    again,
                    at: *at,
                    opens: Opens::Beside,
                });
            }
        }
    }

    /// A press at `at` on the row that starts a session: one starts with what was started
    /// last. A right click (`choose`) lists what it can start instead, as does a press before
    /// anything was started, when there is nothing to start again. The core rebuilds the menu
    /// on every opening, so it follows the settings file.
    fn start_session(&mut self, choose: bool, at: Point<Pixels>, cx: &mut Context<Self>) {
        if choose || nr_start_session_asks() {
            let again: kit::menu::Again = Rc::new(|_| menu_start_session());
            cx.emit(Ask::Menu {
                which: NrMenu::StartSession,
                again,
                at,
                opens: Opens::Beside,
            });
            return;
        }
        let entry = c(northroom_core::menus::START_TERMINAL_ENTRY);
        // SAFETY: a NUL-terminated string.
        let effect = unsafe { nr_menu_run(NrMenu::Bar, entry.as_ptr()) };
        cx.emit(Ask::Said(kit::lists::rename::Said::of(&effect)));
        cx.emit(Ask::Changed);
    }

    fn tree_event(
        &mut self,
        tree: &Entity<List>,
        event: &list::Event,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            list::Event::Changed => cx.emit(Ask::Changed),
            list::Event::Said(said) => cx.emit(Ask::Said(said.clone())),
            list::Event::RowMenu { row, about, at } => {
                let ask = row_menu(tree.read(cx).rows(), *row, about, *at);
                cx.emit(ask);
            }
        }
    }

    /// Shows the up-down cursor over the line above the sessions list and the left-right one
    /// over the sidebar's edge, takes hold of either when pressed, and follows the pointer
    /// anywhere in the window until it is let go.
    fn listen_drags(
        sidebar: &Entity<Self>,
        (line, edge): (Option<Hitbox>, Hitbox),
        window: &mut Window,
        cx: &App,
    ) {
        if let Some(hitbox) = line {
            window.set_cursor_style(CursorStyle::ResizeUpDown, &hitbox);
            let sidebar = sidebar.clone();
            on_bubble(window, move |event: &MouseDownEvent, window, cx| {
                if event.button == MouseButton::Left && hitbox.is_hovered(window) {
                    sidebar.update(cx, |sidebar, cx| sidebar.press_line(event, cx));
                    cx.stop_propagation();
                }
            });
        }
        window.set_cursor_style(CursorStyle::ResizeLeftRight, &edge);
        let pressed = sidebar.clone();
        on_bubble(window, move |event: &MouseDownEvent, window, cx| {
            if event.button == MouseButton::Left && edge.is_hovered(window) {
                pressed.update(cx, |sidebar, cx| sidebar.press_edge(event, cx));
                window.refresh();
                cx.stop_propagation();
            }
        });
        let Some(dragging) = sidebar.read(cx).dragging else {
            return;
        };
        Self::follow_drag(sidebar, dragging, window);
    }

    /// While `dragging` is held: keeps its cursor over the whole window and follows the
    /// pointer until the button is let go.
    fn follow_drag(sidebar: &Entity<Self>, dragging: Drag, window: &mut Window) {
        window.set_window_cursor_style(match dragging {
            Drag::Line(_) => CursorStyle::ResizeUpDown,
            Drag::Edge(_) => CursorStyle::ResizeLeftRight,
        });
        let moving = sidebar.clone();
        on_bubble(window, move |event: &MouseMoveEvent, window, cx| {
            moving.update(cx, |sidebar, cx| {
                sidebar.drag(event.position, false, window, cx)
            });
            window.refresh();
        });
        let letting_go = sidebar.clone();
        on_bubble(window, move |event: &MouseUpEvent, window, cx| {
            if event.button == MouseButton::Left {
                letting_go.update(cx, |sidebar, cx| {
                    sidebar.drag(event.position, true, window, cx)
                });
                window.refresh();
            }
        });
    }
}

/// The line over the part of the sidebar at `part`: `LINE_REACH` either side of its hairline, up
/// to where a press takes hold of the sidebar's edge.
fn line_over(part: Bounds<Pixels>) -> Bounds<Pixels> {
    frame(
        f32::from(part.origin.x),
        f32::from(part.origin.y) - LINE_REACH,
        f32::from(part.size.width) - EDGE_REACH.0,
        2.0 * LINE_REACH,
    )
}

/// The menu a right click on row `row` of `rows` asks for (-1 and a placeholder row count as
/// the empty space), acting on rows `about`.
fn row_menu(rows: &[list::Row], row: i64, about: &[usize], at: Point<Pixels>) -> Ask {
    let ids: Vec<String> = about
        .iter()
        .filter_map(|&row| rows.get(row))
        .map(|row| row.item.id.clone())
        .collect();
    let clicked = usize::try_from(row)
        .ok()
        .and_then(|row| rows.get(row))
        .filter(|row| row.placeholder.is_empty());
    let Some(clicked) = clicked else {
        let which = NrMenu::Background;
        return Ask::FileMenu {
            which,
            again: folder_menu(which, "", &ids),
            at,
            folder: Folder { open: None },
        };
    };
    let which = NrMenu::File;
    // Its Open opens the file in the folder the tree shows it in.
    let (parent, id) = (clicked.parent.clone(), clicked.item.id.clone());
    let open: Open = Rc::new(move |_, _| {
        let (parent, id) = (c(&parent), c(&id));
        // SAFETY: NUL-terminated ids.
        unsafe { nr_list_open_in(parent.as_ptr(), id.as_ptr()) };
    });
    Ask::FileMenu {
        which,
        again: folder_menu(which, &clicked.item.id, &ids),
        at,
        folder: Folder { open: Some(open) },
    }
}

impl EventEmitter<Ask> for Sidebar {}

impl Screen for Sidebar {
    fn reload(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.tree.update(cx, |tree, cx| {
            tree.reload();
            cx.notify();
        });
        self.reload_sessions(cx);
        cx.notify();
    }

    fn place(&mut self, frame: Bounds<Pixels>, laid: &NrWindowLayout, cx: &mut Context<Self>) {
        self.frame = frame;
        self.glass = super::on_glass(frame, laid);
        self.place_parts(cx);
    }

    fn keys(&self, cx: &App) -> Option<FocusHandle> {
        Some(self.tree.focus_handle(cx))
    }

    fn probe(&self, probe: &mut Probe, window: &Window, cx: &App) {
        let tree = self.tree.read(cx);
        let titles: Vec<String> = tree
            .rows()
            .iter()
            .map(|row| row.item.title.clone())
            .collect();
        let chosen: Vec<String> = selected()
            .into_iter()
            .filter_map(|row| titles.get(row).cloned())
            .collect();
        let expanded: Vec<String> = tree
            .rows()
            .iter()
            .filter(|row| row.expanded)
            .map(|row| row.item.title.clone())
            .collect();
        probe.said = format!(
            "tree {} rows; selected {}; open {}{}",
            titles.len(),
            chosen.join(","),
            expanded.join(","),
            if tree.is_renaming() { "; renaming" } else { "" }
        );
        probe.rows = titles;
        probe.selected = chosen;
        probe.expanded = expanded;
        probe.renaming = tree.is_renaming();
        if tree.has_keys(window) {
            probe.keys = "RowPointerTableView".to_owned();
        }
    }

    fn scrolled_at(&self, at: Point<Pixels>, cx: &App) -> Option<(f32, f32, f32)> {
        contains(&self.frame, at)
            .then(|| self.tree.read(cx).scrolled_at(at))
            .flatten()
    }

    /// The tree's row named `title`, else the sessions list's row that says it, else what the
    /// foot calls that.
    fn point_of(&self, title: &str, cx: &App) -> Option<Point<Pixels>> {
        self.tree
            .read(cx)
            .row_frame(title)
            .map(|frame| frame.center())
            .or_else(|| self.sessions.read(cx).point_of(title))
            .or_else(|| self.foot.read(cx).point_of(title))
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (placing, listening, grounding) = (cx.entity(), cx.entity(), cx.entity());
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            // The skin's material under the rows, and as much of the sidebar's colour over it as
            // they need (ADR-0027).
            .child(
                canvas(
                    move |_, _, cx| {
                        let sidebar = grounding.read(cx);
                        let foot = line_over(sidebar.parted().1);
                        (sidebar.glass, [sidebar.line(cx), Some(foot)])
                    },
                    |_, (frame, lines), window, cx| {
                        use northroom_core::skin::{Frame, Surface};
                        kit::scene::standing_pane(window, frame);
                        kit::materials::lay(window, Surface::Sidebar, frame);
                        kit::draw::fill(
                            window,
                            frame,
                            kit::theme::color(kit::theme::Token::Sidebar),
                        );
                        kit::frames::paint(window, cx, Frame::Sidebar, frame);
                        for line in lines.into_iter().flatten() {
                            kit::frames::paint(window, cx, Frame::Divider, line);
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(self.tree.clone())
            .child(self.sessions.clone())
            .child(self.foot.clone())
            .child(
                // The line above the sessions list and the sidebar's edge, over the tree and
                // the list.
                canvas(
                    move |_, window, cx| {
                        let sidebar = placing.read(cx);
                        let (line, edge) = (sidebar.line(cx), sidebar.edge());
                        (
                            line.map(|line| window.insert_hitbox(line, HitboxBehavior::BlockMouse)),
                            window.insert_hitbox(edge, HitboxBehavior::BlockMouse),
                        )
                    },
                    move |_, held, window, cx| Self::listen_drags(&listening, held, window, cx),
                )
                .absolute()
                .size_full(),
            )
    }
}
