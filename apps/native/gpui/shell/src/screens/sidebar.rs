//! The sidebar: the drive as a tree (`kit::lists::list`) with the sessions list under it
//! (`kit::lists::sessions`). A folder opens in place under its row, and the file selected shows
//! beside the sidebar. The tree ends where the sessions list starts. Dragging the line between
//! them moves it (`window::sessions_share_dragged`), kept for the drive; a double click puts it
//! back.
//!
//! Kit owns the rows, scrollers, rename field and drags; the core decides what presses, keys,
//! drags and renames do. This screen places the two in the window and turns their requests
//! into menus, dialogs and effects.

use super::{Ask, Folder, Open, Screen, folder_menu, on_bubble};
use crate::script::probe::Probe;
use gpui::{
    App, AppContext, Bounds, Context, CursorStyle, Entity, EventEmitter, FocusHandle, Focusable,
    Hitbox, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ParentElement, Pixels, Point, Render, Styled, Subscription, Window, canvas, div,
};
use kit::core::{c, contains, frame};
use kit::lists::list::{self, List};
use kit::lists::selected;
use kit::lists::sessions::{self, Sessions};
use kit::nr::*;
use std::rc::Rc;

/// How far either side of the line above the sessions list a press takes hold of it.
const LINE_REACH: f32 = 3.0;

pub struct Sidebar {
    pub tree: Entity<List>,
    sessions: Entity<Sessions>,
    /// The sidebar's window frame.
    frame: Bounds<Pixels>,
    /// How far below the line above the sessions list it was pressed, while it is dragged.
    dragging: Option<f32>,
    _events: [Subscription; 2],
}

impl Sidebar {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tree = cx.new(List::new);
        let sessions = cx.new(|_| Sessions::default());
        let events = [
            cx.subscribe_in(&tree, window, Self::tree_event),
            cx.subscribe(&sessions, |sidebar, _, event: &sessions::Event, cx| {
                sidebar.sessions_event(event, cx)
            }),
        ];
        Self {
            tree,
            sessions,
            frame: Bounds::default(),
            dragging: None,
            _events: events,
        }
    }

    /// Reads the open sessions again (`listed_sessions`). The tree is placed again, since the
    /// list's height follows its rows.
    pub fn reload_sessions(&mut self, cx: &mut Context<Self>) {
        let listed = listed_sessions();
        self.sessions.update(cx, |list, cx| list.show(listed, cx));
        self.place_parts(cx);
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

    /// The tree's frame, and under it the frame of the sessions list when it has rows.
    fn frames(&self, cx: &App) -> (Bounds<Pixels>, Option<Bounds<Pixels>>) {
        let (left, top) = (
            f32::from(self.frame.origin.x),
            f32::from(self.frame.origin.y),
        );
        let (wide, tall) = (
            f32::from(self.frame.size.width),
            f32::from(self.frame.size.height),
        );
        let list = self.sessions.read(cx).height(tall);
        let under = (list > 0.0).then(|| frame(left, top + tall - list, wide, list));
        (frame(left, top, wide, tall - list), under)
    }

    fn place_parts(&self, cx: &mut App) {
        let (tree, under) = self.frames(cx);
        self.tree.update(cx, |list, cx| list.place(tree, cx));
        self.sessions.update(cx, |list, cx| list.place(under, cx));
    }

    /// The line above the sessions list that a drag moves: `LINE_REACH` either side of the
    /// hairline, across the sidebar.
    fn line(&self, cx: &App) -> Option<Bounds<Pixels>> {
        let under = self.frames(cx).1?;
        Some(frame(
            f32::from(under.origin.x),
            f32::from(under.origin.y) - LINE_REACH,
            f32::from(under.size.width) - 1.0,
            2.0 * LINE_REACH,
        ))
    }

    /// A press on the line: takes hold of it, or with a double click puts it back where it
    /// starts.
    fn press_line(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if event.click_count == 2 {
            self.dragging = None;
            set_sessions_share(northroom_core::window::SESSIONS_SHARE, true);
        } else if let Some(under) = self.frames(cx).1 {
            self.dragging = Some(f32::from(event.position.y - under.origin.y));
        }
        self.place_parts(cx);
        cx.notify();
    }

    /// Moves the line being dragged to the pointer at `at`, and keeps where it is when let go
    /// (`done`).
    fn drag_line(&mut self, at: Point<Pixels>, done: bool, cx: &mut Context<Self>) {
        let Some(grab) = self.dragging else {
            return;
        };
        if done {
            self.dragging = None;
        }
        let tall = f32::from(self.frame.size.height);
        let foot = f32::from(self.frame.origin.y) + tall;
        let share = self
            .sessions
            .read(cx)
            .dragged_share(foot - (f32::from(at.y) - grab), tall);
        set_sessions_share(share, done);
        self.place_parts(cx);
        cx.notify();
    }

    fn sessions_event(&mut self, event: &sessions::Event, cx: &mut Context<Self>) {
        match event {
            sessions::Event::Shown => cx.emit(Ask::Changed),
            sessions::Event::Said(said) => cx.emit(Ask::Said(said.clone())),
            // A row's menu runs its entries as the sessions menu's.
            sessions::Event::Menu { files, at } => {
                let files = files.clone();
                let again: kit::menu::Again = Rc::new(move |_| menu_listed_sessions(&files));
                cx.emit(Ask::Menu {
                    which: NrMenu::Sessions,
                    again,
                    at: *at,
                    below: false,
                });
            }
        }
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

    /// Shows the up-down cursor over the line above the sessions list, takes hold of it when
    /// pressed, and follows the pointer anywhere in the window until it is let go.
    fn listen_line(sidebar: &Entity<Self>, line: Option<Hitbox>, window: &mut Window, cx: &App) {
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
        if sidebar.read(cx).dragging.is_none() {
            return;
        }
        window.set_window_cursor_style(CursorStyle::ResizeUpDown);
        let moving = sidebar.clone();
        on_bubble(window, move |event: &MouseMoveEvent, window, cx| {
            moving.update(cx, |sidebar, cx| {
                sidebar.drag_line(event.position, false, cx)
            });
            window.refresh();
        });
        let letting_go = sidebar.clone();
        on_bubble(window, move |event: &MouseUpEvent, window, cx| {
            if event.button == MouseButton::Left {
                letting_go.update(cx, |sidebar, cx| {
                    sidebar.drag_line(event.position, true, cx)
                });
                window.refresh();
            }
        });
    }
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

    fn place(&mut self, frame: Bounds<Pixels>, _: &NrWindowLayout, cx: &mut Context<Self>) {
        self.frame = frame;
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

    /// The tree's row named `title`, else the sessions list's row that says it.
    fn point_of(&self, title: &str, cx: &App) -> Option<Point<Pixels>> {
        self.tree
            .read(cx)
            .row_frame(title)
            .map(|frame| frame.center())
            .or_else(|| self.sessions.read(cx).point_of(title))
    }
}

impl Render for Sidebar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (placing, listening) = (cx.entity(), cx.entity());
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .child(self.tree.clone())
            .child(self.sessions.clone())
            .child(
                // The line above the sessions list, over the tree and the list it divides.
                canvas(
                    move |_, window, cx| {
                        let line = placing.read(cx).line(cx);
                        line.map(|line| window.insert_hitbox(line, HitboxBehavior::BlockMouse))
                    },
                    move |_, line, window, cx| Self::listen_line(&listening, line, window, cx),
                )
                .absolute()
                .size_full(),
            )
    }
}
