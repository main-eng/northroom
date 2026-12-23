//! The drive as a tree, in the sidebar: one row per file, placed by the core's row layout
//! (`nr_list_row_layout`), drawing only visible rows. A folder's files are listed under it,
//! one step in, while it is open. The selection uses the accent bar whether or not the tree
//! has the keys. The core owns the rows and their order (`nr_list_load`) and decides what
//! presses, keys, drags, drops and renames do.

use super::chip;
use super::rename::{Ended, Rename, Said};
use super::rows::{Key, Released, Rows};
use super::scroll::Scroller;
use super::{
    DriveCommands, Item, bar_of, drop_ring, file_icon, hover_bar, rows_of, selected, selection_bar,
    voiceover,
};
use crate::core::{c, contains, frame, inset, text, zeroed};
use crate::draw::fill;
use crate::icons::{self, Glyph};
use crate::keys::held;
use crate::motion::now;
use crate::nr::NrDriveEdit;
use crate::text::draw_line;
use crate::theme::{self, Face, Token, color, mixed};
use gpui::{
    App, Bounds, Context, DispatchPhase, Entity, EventEmitter, FocusHandle, Focusable, Hitbox,
    HitboxBehavior, Hsla, IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement, Pixels, Point, Render, ScrollEvent, Styled, Window, canvas, div,
    prelude::*,
};
use northroom_core::ffi::{
    NrListRow, nr_list_drop, nr_list_load, nr_list_open_in, nr_list_row, nr_list_row_layout,
    nr_list_toggle_expanded,
};
use northroom_core::menus::ffi::nr_folder_drop;
use northroom_core::window::ffi::{NrDropPlace, nr_list_drop_place, nr_rows_context};
use std::rc::Rc;

/// The space above the first row and below the last.
const INSET: f32 = 4.0;

/// One row as the core lists it (`NrListRow`).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub item: Item,
    pub depth: u32,
    pub expanded: bool,
    /// The parent folder's id; empty at the drive root.
    pub parent: String,
    /// A placeholder row's text ("Empty folder"); empty for a file row.
    pub placeholder: String,
}

/// What the list asks of the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The core's folders, selection or open file changed; the window should refresh.
    Changed,
    /// A right click on `row` (-1 for the space below the rows) at `at` in the window. The core
    /// has already updated the selection; `about` are the rows the menu acts on.
    RowMenu {
        row: i64,
        about: Vec<usize>,
        at: Point<Pixels>,
    },
    /// The core's reply to a rename, drop or drive command, to be carried out.
    Said(Said),
}

pub struct List {
    focus: FocusHandle,
    rows: Vec<Row>,
    row_height: f32,
    frame: Bounds<Pixels>,
    table: Rows,
    pub scroller: Scroller,
    /// The row under the pointer, which shows the hover bar.
    hover: Option<usize>,
    /// The folder row the dragged files would drop into.
    drop_target: Option<usize>,
    /// The row and files of the last drop query, while `drop_target` still holds its answer,
    /// so the same files over the same row are not asked again.
    drop_asked: Option<(i64, Vec<String>)>,
    rename: Option<Rename>,
}

impl EventEmitter<Event> for List {}

impl Focusable for List {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl List {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut list = Self {
            focus: cx.focus_handle(),
            rows: Vec::new(),
            row_height: nr_list_row_layout(0, 0.0).height as f32,
            frame: Bounds::default(),
            table: Rows::default(),
            scroller: Scroller::default(),
            hover: None,
            drop_target: None,
            drop_asked: None,
            rename: None,
        };
        list.reload();
        list
    }

    /// Reloads the tree (`nr_list_load`), keeping the selection.
    pub fn reload(&mut self) {
        // The rows may be different files now, so re-ask any drag over them.
        self.drop_asked = None;
        let count = nr_list_load();
        self.rows = (0..count)
            .filter_map(|index| {
                let mut row: NrListRow = zeroed();
                // SAFETY: a row to fill.
                if !unsafe { nr_list_row(index, &mut row) } {
                    return None;
                }
                Some(Row {
                    item: Item::of(&row.file),
                    depth: row.depth,
                    expanded: row.expanded,
                    parent: text(&row.parent),
                    placeholder: text(&row.placeholder),
                })
            })
            .collect();
        self.row_height = nr_list_row_layout(0, 0.0).height as f32;
    }

    /// Places the tree at `frame`, the sidebar's files.
    pub fn place(&mut self, frame: Bounds<Pixels>, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            cx.notify();
        }
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    pub fn hovered(&self) -> Option<usize> {
        self.hover
    }

    pub fn is_renaming(&self) -> bool {
        self.rename.is_some()
    }

    pub fn has_keys(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// Focuses the list.
    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        window.focus(&self.focus, cx);
    }

    /// The row under `at`: `Some(-1)` for the space around the rows, `None` outside the tree.
    pub fn row_at(&self, at: Point<Pixels>) -> Option<i64> {
        if !contains(&self.frame, at) || self.row_height <= 0.0 {
            return None;
        }
        let down = f32::from(at.y - self.frame.origin.y) - INSET + self.scroller.offset();
        let row = (down / self.row_height).floor();
        Some(if row >= 0.0 && (row as usize) < self.rows.len() {
            row as i64
        } else {
            -1
        })
    }

    /// Where the row named `title` is drawn in the window, for scripted checks.
    pub fn row_frame(&self, title: &str) -> Option<Bounds<Pixels>> {
        let row = self.rows.iter().position(|row| row.item.title == title)?;
        Some(self.frame_of(row))
    }

    fn frame_of(&self, row: usize) -> Bounds<Pixels> {
        let top = f32::from(self.frame.origin.y) + INSET + row as f32 * self.row_height
            - self.scroller.offset();
        frame(
            f32::from(self.frame.origin.x),
            top,
            f32::from(self.frame.size.width),
            self.row_height,
        )
    }

    /// How tall the rows are together, with the space above and below them.
    fn content_height(&self) -> f32 {
        self.rows.len() as f32 * self.row_height + 2.0 * INSET
    }

    fn reveal(&mut self, row: usize) {
        let top = row as f32 * self.row_height;
        self.scroller
            .reveal(top, top + self.row_height + 2.0 * INSET);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(Event::Changed);
        cx.notify();
    }

    /// Opens row `index`: a folder opens in place or closes, a file shows beside the tree
    /// (`nr_list_open_in`).
    pub fn open(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self
            .rows
            .get(index)
            .filter(|row| row.placeholder.is_empty())
        else {
            return;
        };
        if self.rename.is_some() {
            return;
        }
        let (parent, id) = (c(&row.parent), c(&row.item.id));
        // SAFETY: NUL-terminated ids.
        unsafe { nr_list_open_in(parent.as_ptr(), id.as_ptr()) };
        self.reload();
        self.changed(cx);
    }

    // MARK: Rename

    /// Opens the rename field over `row`'s name.
    pub fn begin_rename(&mut self, row: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shown) = self.rows.get(row).filter(|row| row.placeholder.is_empty()) else {
            return;
        };
        if self.rename.is_some() {
            return;
        }
        let (id, title) = (shown.item.id.clone(), shown.item.title.clone());
        self.reveal(row);
        let rename = Rename::begin(
            &id,
            &title,
            window,
            cx,
            |list: &mut Self, ended, window, cx| list.end_rename(ended, window, cx),
        );
        self.rename = Some(rename);
        cx.notify();
    }

    fn end_rename(&mut self, ended: Ended, window: &mut Window, cx: &mut Context<Self>) {
        self.rename = None;
        window.focus(&self.focus, cx);
        if let Ended::Committed(said) = ended {
            self.reload();
            cx.emit(Event::Said(said));
        }
        self.changed(cx);
    }

    /// The rename field's rect over its row's name (the core's `rename` offset).
    fn rename_frame(&self, id: &str) -> Option<Bounds<Pixels>> {
        let row = self.rows.iter().position(|row| row.item.id == id)?;
        let at = self.frame_of(row);
        let layout = nr_list_row_layout(self.rows[row].depth, f64::from(at.size.width));
        let bar = bar_of(at, layout.gap as f32);
        let x = f32::from(at.origin.x) + layout.rename as f32;
        let end = f32::from(bar.origin.x) + f32::from(bar.size.width);
        Some(frame(x, f32::from(bar.origin.y) + 4.0, end - x, 20.0))
    }

    // MARK: Pointer

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let at = event.position;
        if self.scroller.press(at, self.frame, now()) {
            cx.notify();
            return;
        }
        // A press on the tree gives it the keys.
        window.focus(&self.focus, cx);
        let Some(row) = self.row_at(at) else { return };
        if super::asks_for_menu(event) {
            self.table.forget();
            let about = rows_of(&nr_rows_context(row));
            cx.emit(Event::RowMenu { row, about, at });
            cx.notify();
            return;
        }
        if event.button != MouseButton::Left {
            return;
        }
        self.table
            .down(row, at, held(&event.modifiers), event.click_count);
        cx.notify();
    }

    /// Opens the folder at `row` in place, or closes it. False when the row is no folder.
    fn toggle_folder(&mut self, row: usize) -> bool {
        let Some(shown) = self.rows.get(row) else {
            return false;
        };
        if !shown.item.holds_files || !shown.placeholder.is_empty() {
            return false;
        }
        let id = c(&shown.item.id);
        // SAFETY: a NUL-terminated id.
        unsafe { nr_list_toggle_expanded(id.as_ptr()) };
        self.reload();
        true
    }

    fn mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        over: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rows = self.frame;
        let at = event.position;
        let now = now();
        if self.scroller.is_held() {
            self.scroller.pointer(at, rows, now);
            cx.notify();
            return;
        }
        if chip::follow(at) {
            self.drag_over(over.then(|| self.row_at(at)).flatten());
            // Outside the window, the files continue as a platform drag.
            chip::carry_out(at, window, cx);
            window.refresh();
            return;
        }
        if event.pressed_button == Some(MouseButton::Left)
            && let Some(carried) = self.table.moved(at, window.scale_factor())
        {
            cx.notify();
            self.carry(&carried, at, window);
            return;
        }
        let hover = over
            .then(|| self.row_at(at))
            .flatten()
            .and_then(|row| usize::try_from(row).ok());
        if hover != self.hover {
            self.hover = hover;
            cx.notify();
        }
        if self.scroller.pointer(at, rows, now) {
            cx.notify();
        }
    }

    /// Starts dragging `carried` from `at` (empty for a drag that carries nothing).
    fn carry(&mut self, carried: &[usize], at: Point<Pixels>, window: &mut Window) {
        if carried.is_empty() {
            return;
        }
        let picked: Vec<&Row> = carried
            .iter()
            .filter_map(|&row| self.rows.get(row))
            .collect();
        let ids = picked.iter().map(|row| row.item.id.clone()).collect();
        let titles: Vec<String> = picked.iter().map(|row| row.item.title.clone()).collect();
        chip::begin(ids, &titles, at);
        self.drag_over(self.row_at(at));
        window.refresh();
    }

    /// Rings only the folder a drag over `row` would drop into (-1 for the space below the
    /// rows, `None` when not over the list).
    ///
    /// Each query makes the core reload the list, so the same files over the same row reuse the
    /// last answer. Terminal rows are always re-asked, since whether they take files depends on
    /// what the session is doing.
    fn drag_over(&mut self, row: Option<i64>) {
        let Some((row, ids)) = row.zip(chip::carried()) else {
            self.drop_target = None;
            self.drop_asked = None;
            return;
        };
        let terminal = usize::try_from(row)
            .ok()
            .and_then(|row| self.rows.get(row))
            .is_some_and(|shown| shown.item.kind == northroom_core::ffi::NrFileKind::Terminal);
        let asked = self
            .drop_asked
            .as_ref()
            .is_some_and(|(asked, carried)| *asked == row && *carried == ids);
        if asked && !terminal {
            return;
        }
        let place = self.drop_place(&ids, row);
        self.drop_target =
            matches!(place, NrDropPlace::Folder | NrDropPlace::Terminal).then_some(row as usize);
        self.drop_asked = Some((row, ids));
    }

    fn drop_place(&self, ids: &[String], row: i64) -> NrDropPlace {
        let ids = c(&ids.join("\n"));
        // SAFETY: a NUL-terminated list.
        unsafe { nr_list_drop_place(ids.as_ptr(), row) }
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, over: bool, cx: &mut Context<Self>) {
        if self.scroller.release(now()) {
            cx.notify();
            return;
        }
        if let Some(drag) = chip::current() {
            self.drop_target = None;
            self.drop_asked = None;
            if let Some(row) = over.then(|| self.row_at(event.position)).flatten() {
                chip::end();
                self.drop(&drag.ids, row, cx);
            }
            cx.notify();
            return;
        }
        let Some(released) = self.table.up() else {
            return;
        };
        self.let_go(released, cx);
    }

    /// A press let go on a row, which the core has selected. A folder pressed alone opens in
    /// place or closes; the second press of a double click leaves it as the first put it. A
    /// file shows beside the tree as it is selected, and a double click opens it, which hands
    /// a file the window cannot show to its application.
    fn let_go(&mut self, released: Released, cx: &mut Context<Self>) {
        let folder = released
            .row
            .and_then(|row| self.rows.get(row))
            .is_some_and(|shown| shown.item.holds_files);
        match released.row {
            Some(row) if folder && released.plain && !released.double => {
                self.toggle_folder(row);
            }
            Some(row) if !folder && released.double => return self.open(row, cx),
            _ => {}
        }
        self.changed(cx);
    }

    /// Drops `ids` onto `row`, where the core decides.
    fn drop(&mut self, ids: &[String], row: i64, cx: &mut Context<Self>) {
        let joined = c(&ids.join("\n"));
        let target = || {
            c(&self
                .rows
                .get(row as usize)
                .map(|row| row.item.id.clone())
                .unwrap_or_default())
        };
        let said = match self.drop_place(ids, row) {
            NrDropPlace::Nowhere => return,
            NrDropPlace::Folder => {
                let folder = target();
                // SAFETY: NUL-terminated strings.
                Said::refused(&unsafe { nr_list_drop(joined.as_ptr(), folder.as_ptr()) })
            }
            NrDropPlace::Shown => {
                let shown = c("");
                // SAFETY: NUL-terminated strings.
                Said::refused(&unsafe { nr_list_drop(joined.as_ptr(), shown.as_ptr()) })
            }
            NrDropPlace::Terminal => {
                let terminal = target();
                // SAFETY: NUL-terminated strings.
                Said::of(&unsafe { nr_folder_drop(joined.as_ptr(), terminal.as_ptr()) })
            }
        };
        self.reload();
        cx.emit(Event::Said(said));
        self.changed(cx);
    }

    fn scroll(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        if self.scroller.wheel(event, now()) {
            cx.notify();
        }
    }

    /// The scroll offset, visible height and content height when `at` is over the tree
    /// (`ev:scrolled`).
    pub fn scrolled_at(&self, at: Point<Pixels>) -> Option<(f32, f32, f32)> {
        contains(&self.frame, at).then(|| {
            (
                self.scroller.offset(),
                f32::from(self.frame.size.height),
                self.content_height(),
            )
        })
    }

    // MARK: Keys

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // The rename field takes keys while renaming.
        if !self.focus.is_focused(window) {
            return;
        }
        if event.keystroke.key == "escape" && chip::end().is_some() {
            // Escape cancels a drag in progress without moving anything.
            self.drop_target = None;
            self.drop_asked = None;
            window.refresh();
            cx.stop_propagation();
            return;
        }
        match self.table.key(&event.keystroke) {
            Key::PassOn => return,
            Key::Selection(row) => {
                if let Some(row) = row {
                    self.reveal(row);
                }
                self.changed(cx);
            }
            Key::Reload => {
                self.reload();
                self.changed(cx);
            }
            Key::Open(row) => self.open(row, cx),
            Key::Rename(row) => self.begin_rename(row, window, cx),
            // Trash the selection without asking; ⌘Z undoes it.
            Key::Trash => {
                let said = super::edit_files(NrDriveEdit::Trash);
                self.reload();
                cx.emit(Event::Said(said));
                self.changed(cx);
            }
        }
        cx.stop_propagation();
    }

    // MARK: Drawing

    fn paint(&mut self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.frame;
        let now = now();
        self.scroller
            .set_extent(f32::from(view.size.height), self.content_height());
        // Right edge: a hairline at 6% of the text colour. A pane of glass has its own.
        if !crate::scene::live() {
            fill(
                window,
                frame(
                    f32::from(view.origin.x) + f32::from(view.size.width) - 1.0,
                    f32::from(view.origin.y),
                    1.0,
                    f32::from(view.size.height),
                ),
                mixed(Token::Foreground, 0.06),
            );
        }
        window.with_content_mask(Some(gpui::ContentMask { bounds: view }), |window| {
            self.paint_rows(window, cx);
            self.scroller.paint_bar(window, view, now);
        });
        if self.scroller.tick(now) {
            window.request_animation_frame();
        }
        self.listen(hitbox, window, cx);
    }

    /// Listens for pointer events over the list, and anywhere in the window while a followed
    /// press is held.
    fn listen(&self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity();
        Self::listen_for_buttons(&entity, hitbox, window);
        let (list, over) = (entity.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble {
                let hovered = over.is_hovered(window);
                list.update(cx, |list, cx| list.mouse_move(event, hovered, window, cx));
            }
        });
        let (list, over) = (entity, hitbox.clone());
        // A scroll is the list's under the pointer though the keys were used last: GPUI calls
        // nothing hovered then.
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && over.should_handle_scroll(window) {
                list.update(cx, |list, cx| list.scroll(event, cx));
            }
        });
    }

    /// Routes to the list a press over its `hitbox` and any left-button release.
    fn listen_for_buttons(entity: &Entity<Self>, hitbox: &Hitbox, window: &mut Window) {
        let (list, over) = (entity.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && over.is_hovered(window) {
                list.update(cx, |list, cx| list.mouse_down(event, window, cx));
            }
        });
        let (list, over) = (entity.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && event.button == MouseButton::Left {
                let hovered = over.is_hovered(window);
                list.update(cx, |list, cx| list.mouse_up(event, hovered, cx));
            }
        });
    }

    fn paint_rows(&self, window: &mut Window, cx: &mut App) {
        let (height, gap) = (self.row_height, nr_list_row_layout(0, 0.0).gap as f32);
        let scrolled = self.scroller.offset() - INSET;
        let selected = selected();
        // Visible rows only.
        let first = (scrolled / height).floor().max(0.0) as usize;
        let last = (((scrolled + f32::from(self.frame.size.height)) / height)
            .ceil()
            .max(0.0) as usize)
            .min(self.rows.len());
        for (index, row) in self.rows.iter().enumerate().take(last).skip(first) {
            let at = self.frame_of(index);
            let bar = bar_of(at, gap);
            let is_selected = selected.binary_search(&index).is_ok();
            if is_selected {
                // The selection uses the accent whether or not the tree has the keys.
                selection_bar(window, bar);
            } else if self.hover == Some(index) && row.placeholder.is_empty() {
                hover_bar(window, bar);
            }
            if self.drop_target == Some(index) {
                drop_ring(window, bar, is_selected);
            }
            let renaming = self
                .rename
                .as_ref()
                .is_some_and(|rename| rename.id == row.item.id);
            paint_row(window, cx, row, (at, bar), is_selected, renaming);
        }
    }
}

/// Draws one row: its parts across the row `at` (the core's offsets), down from the top of its
/// `bar`. With `renaming`, the field over it draws the name.
fn paint_row(
    window: &mut Window,
    cx: &mut App,
    row: &Row,
    (at, bar): (Bounds<Pixels>, Bounds<Pixels>),
    emphasized: bool,
    renaming: bool,
) {
    let x0 = f32::from(at.origin.x);
    let y0 = f32::from(bar.origin.y);
    let end = f32::from(bar.origin.x) + f32::from(bar.size.width) - 6.0;
    let ink = if emphasized {
        color(Token::AccentForeground)
    } else {
        color(Token::Foreground)
    };
    let font = Face::sans(12.0, 400.0);
    // One step in for each open folder the row is inside, less once its name runs short.
    let layout = nr_list_row_layout(row.depth, f64::from(at.size.width));
    let words = |window: &mut Window, cx: &mut App, said: &str, (x, end): (f32, f32), ink: Hsla| {
        draw_line(
            window,
            cx,
            said,
            font,
            ink,
            x,
            y0 + 6.0,
            16.0,
            end - x,
            None,
        );
    };
    if !row.placeholder.is_empty() {
        let x = x0 + layout.placeholder as f32;
        words(
            window,
            cx,
            &row.placeholder,
            (x, end),
            color(Token::MutedForeground),
        );
        return;
    }
    // The 24 px icon slot, then the name, short of the caret when there is one.
    let slot = frame(x0 + layout.icon as f32, y0 + 2.0, 24.0, 24.0);
    let caret = frame(x0 + layout.caret as f32, y0 + 8.0, 12.0, 12.0);
    let end = if paint_icon(window, cx, row, (slot, caret), ink) {
        f32::from(caret.origin.x) - 6.0
    } else {
        end
    };
    if !renaming {
        let x = x0 + layout.name as f32;
        words(window, cx, &row.item.title, (x, end), ink);
    }
}

/// Draws a row's icon in `slot`. A folder's says whether it is open; a caret at the row's end,
/// in `caret`, says it for one whose icon can't. Whether there is a caret.
fn paint_icon(
    window: &mut Window,
    cx: &mut App,
    row: &Row,
    (slot, caret): (Bounds<Pixels>, Bounds<Pixels>),
    ink: Hsla,
) -> bool {
    let sign = folder_sign(&row.item, icons::folder_opens());
    if sign == Some(FolderSign::Icon) {
        icons::draw_folder(window, cx, row.expanded, inset(slot, 2.0, 2.0), ink);
        return false;
    }
    file_icon(window, cx, &row.item, slot, ink);
    if sign.is_none() {
        return false;
    }
    let glyph = if row.expanded {
        Glyph::CaretDown
    } else {
        Glyph::CaretRight
    };
    icons::draw(window, cx, glyph, caret, theme::faded(ink, 0.6));
    true
}

/// How a folder's row says whether the folder is open.
#[derive(Clone, Copy, Debug, PartialEq)]
enum FolderSign {
    /// Its icon is drawn closed or open.
    Icon,
    /// A caret at the row's end: an icon the person chose, or a skin's own, has no open drawing.
    Caret,
}

/// The sign `item`'s row has, none for a file. `opens` is whether the folder icon can be drawn
/// open (`icons::folder_opens`).
fn folder_sign(item: &Item, opens: bool) -> Option<FolderSign> {
    item.holds_files.then(|| {
        if opens && item.glyph == Some(Glyph::Folder) {
            FolderSign::Icon
        } else {
            FolderSign::Caret
        }
    })
}

impl List {
    /// Every row's accessibility node, built only while assistive tech reads the window.
    fn heard(&self, window: &Window) -> Vec<voiceover::HeardRow> {
        if !window.is_a11y_active() {
            return Vec::new();
        }
        let chosen = selected();
        self.rows
            .iter()
            .enumerate()
            .map(|(index, row)| voiceover::HeardRow {
                name: if row.placeholder.is_empty() {
                    row.item.title.clone()
                } else {
                    row.placeholder.clone()
                },
                selected: chosen.contains(&index),
                frame: self.frame_of(index),
            })
            .collect()
    }
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(rename) = &self.rename
            && let Some(at) = self.rename_frame(&rename.id)
        {
            rename.place(at, cx);
        }
        let list = cx.entity();
        let commanded = list.clone();
        let frame = self.frame;
        let field = self.rename.as_ref().map(|rename| rename.field.clone());
        let heard = self.heard(window);
        div()
            .id(("kit-list", cx.entity_id()))
            .absolute()
            .left(frame.origin.x)
            .top(frame.origin.y)
            .w(frame.size.width)
            .h(frame.size.height)
            .role(voiceover::SCROLL_AREA)
            .a11y_synthetic_children(voiceover::scroll_area())
            // Copy files dropped from outside into the folder a paste goes to, wherever they
            // land.
            .on_drop(cx.listener(|list, dropped: &gpui::ExternalPaths, _, cx| {
                let said = super::import(dropped);
                list.reload();
                cx.emit(Event::Said(said));
                list.changed(cx);
            }))
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |_, hitbox, window, cx| {
                        list.update(cx, |list, cx| list.paint(&hitbox, window, cx))
                    },
                )
                .size_full(),
            )
            // The table sits in a scroll area, as `NSTableView` does. It holds focus and takes
            // the drive's commands on the selection.
            .child(
                div()
                    .id("table")
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full()
                    .role(voiceover::TABLE)
                    .aria_row_count(self.rows.len())
                    .track_focus(&self.focus)
                    .key_context(super::CONTEXT)
                    .take_drive_commands(
                        &self.focus,
                        Rc::new(move |said, _, cx| {
                            commanded.update(cx, |list, cx| {
                                list.reload();
                                cx.emit(Event::Said(said));
                                list.changed(cx);
                            })
                        }),
                    )
                    .on_key_down(cx.listener(Self::key_down))
                    .children(voiceover::rows(heard, frame.origin))
                    .children(voiceover::column("row"))
                    // The field uses window points, so its parent sits at the window origin.
                    .children(field.map(|field| {
                        div()
                            .absolute()
                            .left(-frame.origin.x)
                            .top(-frame.origin.y)
                            .child(field)
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use northroom_core::ffi::NrFileKind;

    fn item(holds_files: bool, glyph: Glyph) -> Item {
        Item {
            id: "Plans".to_owned(),
            title: "Plans".to_owned(),
            kind: if holds_files {
                NrFileKind::Folder
            } else {
                NrFileKind::File
            },
            glyph: Some(glyph),
            use_icon: glyph != Glyph::Folder,
            holds_files,
            terminal_activity: 0,
            terminal_logo: String::new(),
        }
    }

    #[test]
    fn a_folder_says_it_is_open_by_its_icon_or_else_by_a_caret() {
        let plain = item(true, Glyph::Folder);
        assert_eq!(folder_sign(&plain, true), Some(FolderSign::Icon));
        // A skin that draws folders its own way and brings no open one.
        assert_eq!(folder_sign(&plain, false), Some(FolderSign::Caret));
        // An icon the person chose for it.
        let chosen = item(true, Glyph::House);
        assert_eq!(folder_sign(&chosen, true), Some(FolderSign::Caret));
        // A file has neither, whatever its icon.
        assert_eq!(folder_sign(&item(false, Glyph::Folder), true), None);
    }
}
