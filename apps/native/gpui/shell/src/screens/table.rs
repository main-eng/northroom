//! A spreadsheet file: delimited text (`.csv`, `.tsv`) as one sheet, an Excel or OpenDocument
//! workbook (`.xlsx`, `.xlsm`, `.ods`) as its visible sheets, or a SQLite database as its tables
//! (rows read as they scroll into view). The grid keeps column headings and row numbers fixed
//! while it scrolls, with a line below and right of every cell.
//!
//! A sheet's charts are drawn over its cells where it anchors them and under the pinned
//! headings, from marks the core places (`table_charts`): boxes, dots, lines, shapes and words.
//!
//! A workbook with several sheets shows them as flat tabs in a bar under the grid, on the muted
//! ground with a line to the right of each. The open tab sits on the background with no top line
//! and a 2 px primary-colour line below; the others sit under a line and highlight on hover. The
//! core lays out the table, cells, text and tabs (`table_view`, `table_grid`, `nr_table_tab_at`).
//!
//! A press chooses a cell, drawn under a 2 px primary-colour ring, and the arrow keys and Tab move
//! the choice. Return, a second press or typing opens the cell as a text field in the cell's own
//! type. Return there keeps the text and moves down, Tab and ⇧Tab keep it and move across,
//! Escape drops it, and scrolling or pressing elsewhere keeps it. Delete empties the chosen
//! cell, ⌘C and ⌘V copy and paste its text, and ⌘Z and ⇧⌘Z take a change back and make it
//! again. Every change is written to the file at once by the core.
//!
//! A drag from the chosen cell takes in the block of cells up to the pointer, scrolling past the
//! grid's edges (`drag_edge`), as ⇧ does with a press or an arrow key. ⌘C copies the block as
//! rows of cells. A change is still to one cell: Delete says so of a block.
//!
//! A delimited file too large to read whole (`Table::Long`) is read a piece at a time as it
//! scrolls, and drawn as far as it is counted. Its cells are chosen and copied; typing in one
//! says the file is too large to change here.

use super::drag_edge::{DragEdge, DragSelects, Room, drag, is_drag};
use super::kept_scroll::KeptScroll;
use super::{Ask, Screen, on_bubble, on_bubble_over};
use crate::script::probe::Probe;
use gpui::{
    App, AppContext, Bounds, ContentMask, Context, Entity, EventEmitter, FocusHandle, Hitbox,
    HitboxBehavior, Hsla, InteractiveElement, IntoElement, KeyDownEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, PathBuilder, Pixels, Point,
    Render, Rgba, ScrollDelta, ScrollEvent, Styled, Subscription, Task, Window, canvas, point, px,
};
use kit::controls::input::{self, Command as FieldKey, Committed, Field, Ground, Keys};
use kit::controls::{Drawn, Frame};
use kit::controls::{at_window_frames, placed};
use kit::core::{contains, frame};
use kit::draw::{fill, oval, stroke};
use kit::lists::scroll::Scroller;
use kit::motion::now;
use kit::nr::*;
use kit::platform::{ClaimedClipboard, read_clipboard, write_clipboard};
use kit::text_menu::{self, Takes};
use kit::theme::{Face, Token, color, mixed};
use northroom_core::geometry::Rect;
use northroom_core::long::ffi::copy_refused_note;
use northroom_core::sheets::block::{self, Block};
use northroom_core::sheets::chart::layout::{Ink, Mark};
use northroom_core::sheets::ffi::{
    Copied, table_block_copied, table_block_frame, table_cell_near, table_copied, table_copy_note,
    table_one_cell_note, table_refused_note,
};
use northroom_core::sheets::layout::{self, Tabs, Toward, View};

/// The ring around the chosen cell.
const RING: f32 = 2.0;
/// How strong the tint over a block of cells is: as over selected words, light enough to read
/// through.
const TINT: f32 = 0.18;
/// A cell's text as it is typed: the grid's own 14 px regular.
const CELL_SIZE: f32 = 14.0;
const CELL_WEIGHT: f32 = 400.0;

/// The gap between a cell and the note under it.
const NOTE_GAP: f32 = 4.0;

/// A cell open as a text field.
struct Editor {
    row: usize,
    column: usize,
    /// What the cell said when it was opened.
    before: String,
    /// Whether the file refused what the cell says now.
    refused: bool,
    field: Entity<Field>,
    _heard: [Subscription; 3],
}

pub struct Table {
    frame: Bounds<Pixels>,
    focus: FocusHandle,
    /// The table as the core last gave it.
    shown: Option<layout::Table>,
    sheet: usize,
    /// The tab under the pointer.
    hovered: Option<usize>,
    placed: Option<View>,
    down: Scroller,
    /// Where the tab left the sheet shown, and where it is now (`kept_scroll`).
    kept: KeptScroll,
    across: Scroller,
    /// The chosen cell's row and column.
    chosen: Option<(usize, usize)>,
    /// The cell at the other end of the block chosen, when that is more than one cell.
    reach: Option<(usize, usize)>,
    /// Where the button went down on a cell, until it comes up.
    pressed: Option<Point<Pixels>>,
    edge: DragEdge,
    editor: Option<Editor>,
    /// What is said under the chosen cell: why it did not take a change.
    note: Option<&'static str>,
    /// What is being copied from a long file.
    copying: Option<Task<()>>,
}

impl Table {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut table = Self {
            frame: Bounds::default(),
            focus: cx.focus_handle(),
            shown: None,
            sheet: 0,
            hovered: None,
            placed: None,
            down: Scroller::default(),
            kept: KeptScroll::opened(),
            across: Scroller::default(),
            chosen: None,
            reach: None,
            pressed: None,
            edge: DragEdge::default(),
            editor: None,
            note: None,
            copying: None,
        };
        table.reload(window, cx);
        table
    }

    /// Lays the view out for its size and the hovered tab, as the core places it.
    fn place_parts(&mut self) {
        self.placed = table_view(
            self.sheet,
            f64::from(self.frame.size.width),
            f64::from(self.frame.size.height),
            self.hovered,
        );
    }

    /// Shows one sheet, scrolled to its own top-left.
    fn show(&mut self, sheet: usize, cx: &mut Context<Self>) {
        self.sheet = sheet;
        self.down = Scroller::default();
        self.across = Scroller::default();
        self.chosen = None;
        self.reach = None;
        self.editor = None;
        self.place_parts();
        cx.notify();
    }

    // MARK: The chosen cell

    /// The cell under `at` in the window, where cells can be chosen.
    fn cell_at(&self, at: Point<Pixels>) -> Option<(usize, usize)> {
        let grid = self.grid_frame().filter(|grid| contains(grid, at))?;
        table_cell_at(
            self.sheet,
            f64::from(at.x - grid.origin.x),
            f64::from(at.y - grid.origin.y),
            self.across.long_offset(),
            self.down.long_offset(),
        )
    }

    /// The chosen cell's frame and text area in the window, and the part of the grid the pinned
    /// headings leave to cells.
    fn chosen_frames(&self) -> Option<(Bounds<Pixels>, Bounds<Pixels>, Bounds<Pixels>)> {
        let (row, column) = self.chosen?;
        let grid = self.grid_frame()?;
        let cell = table_chosen(self.sheet, row, column)?;
        let (across, down) = (self.across.long_offset(), self.down.long_offset());
        let shown = |rect: Rect| {
            Rect::new(rect.x - across, rect.y - down, rect.width, rect.height).at(grid.origin)
        };
        let (left, top) = (cell.pinned_width as f32, cell.pinned_height as f32);
        let cells = frame(
            f32::from(grid.origin.x) + left,
            f32::from(grid.origin.y) + top,
            (f32::from(grid.size.width) - left).max(0.0),
            (f32::from(grid.size.height) - top).max(0.0),
        );
        Some((shown(cell.frame), shown(cell.words), cells))
    }

    /// Chooses the cell at `row`, `column` alone and scrolls to it.
    fn choose(&mut self, row: usize, column: usize, cx: &mut Context<Self>) {
        if table_chosen(self.sheet, row, column).is_some() {
            self.chosen = Some((row, column));
            self.reach = None;
            self.show_cell(row, column, cx);
        }
    }

    /// Takes the block chosen from the chosen cell to the one at `row`, `column`.
    fn choose_to(&mut self, row: usize, column: usize, cx: &mut Context<Self>) {
        self.reach = Some((row, column)).filter(|reach| Some(*reach) != self.chosen);
        self.note = None;
        cx.notify();
    }

    /// The cells chosen, when they are more than one.
    fn block(&self) -> Option<Block> {
        Some(Block::between(self.chosen?, self.reach?))
    }

    /// Scrolls just far enough to show the cell at `row`, `column` clear of the pinned headings.
    fn show_cell(&mut self, row: usize, column: usize, cx: &mut Context<Self>) {
        let Some(cell) = table_chosen(self.sheet, row, column) else {
            return;
        };
        self.note = None;
        self.down
            .reveal_long(cell.frame.y - cell.pinned_height, cell.frame.max_y());
        self.across
            .reveal_long(cell.frame.x - cell.pinned_width, cell.frame.max_x());
        cx.notify();
    }

    /// Moves the choice one cell `toward`.
    fn step(&mut self, toward: Toward, cx: &mut Context<Self>) {
        if let Some((row, column)) = self.chosen {
            let (row, column) = table_stepped(self.sheet, row, column, toward);
            self.choose(row, column, cx);
        }
    }

    /// Moves the block's other end one cell `toward`.
    fn stretch(&mut self, toward: Toward, cx: &mut Context<Self>) {
        if let Some((row, column)) = self.reach.or(self.chosen) {
            let (row, column) = table_stepped(self.sheet, row, column, toward);
            self.choose_to(row, column, cx);
            self.show_cell(row, column, cx);
        }
    }

    /// Opens the chosen cell as a text field saying `typed`, or what the cell says.
    fn open_cell(&mut self, typed: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some((row, column)) = self.chosen else {
            return;
        };
        let before = match table_typed_over(self.sheet, row, column) {
            Ok(before) => before,
            Err(note) => {
                self.note = note;
                cx.notify();
                return;
            }
        };
        self.choose(row, column, cx);
        let field = cx.new(|cx| {
            let mut field = Field::new("", typed.unwrap_or(&before), window, cx);
            field.keys = Keys::Dialog;
            field.ground = Ground::Bare;
            field.face = Face::sans(CELL_SIZE, CELL_WEIGHT);
            field
        });
        let keys = cx.subscribe_in(
            &field,
            window,
            |table: &mut Self, _, key: &FieldKey, window, cx| match key {
                FieldKey::Return => table.close_cell(Some(Toward::Down), window, cx),
                FieldKey::Tab => table.close_cell(Some(Toward::Right), window, cx),
                FieldKey::BackTab => table.close_cell(Some(Toward::Left), window, cx),
                FieldKey::Escape => table.drop_cell(window, cx),
            },
        );
        // Focus left the field for somewhere else, which keeps its text.
        let left = cx.subscribe_in(
            &field,
            window,
            |table: &mut Self, _, _: &Committed, _, cx| table.keep_cell(cx),
        );
        // Text typed after a refusal is a new try.
        let typed_again = cx.subscribe(&field, |table: &mut Self, _, _: &input::Changed, cx| {
            if let Some(editor) = &mut table.editor {
                editor.refused = false;
                table.note = None;
                cx.notify();
            }
        });
        field.update(cx, |field, cx| field.focus(window, cx));
        self.editor = Some(Editor {
            row,
            column,
            before,
            refused: false,
            field,
            _heard: [keys, left, typed_again],
        });
        cx.notify();
    }

    /// Writes the open cell's text to the file if it changed, and closes the cell. Text the
    /// file cannot hold there is not written: the cell stays open, marked, for the person to
    /// change it or leave with Escape.
    fn keep_cell(&mut self, cx: &mut Context<Self>) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let text = editor.field.read(cx).editing.content.clone();
        let (row, column) = (editor.row, editor.column);
        let changed = text != editor.before;
        if changed && let Err(refused) = table_set_cell(self.sheet, row, column, &text) {
            editor.refused = true;
            self.note = Some(table_refused_note(refused));
            cx.notify();
            return;
        }
        self.editor = None;
        if changed {
            self.read_again(cx);
        }
        cx.notify();
    }

    /// Keeps the open cell's text, takes the keys back and moves the choice one cell `toward`.
    /// A cell whose text was refused stays open with the keys.
    fn close_cell(&mut self, toward: Option<Toward>, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_none() {
            return;
        }
        self.keep_cell(cx);
        if self.editor.is_some() {
            return;
        }
        window.focus(&self.focus, cx);
        if let Some(toward) = toward {
            self.step(toward, cx);
        }
    }

    /// Closes the open cell without keeping its text.
    fn drop_cell(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor = None;
        self.note = None;
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// Makes a cell say `text` in the file and shows the table as the file now reads.
    fn set_cell(&mut self, row: usize, column: usize, text: &str, cx: &mut Context<Self>) {
        match table_set_cell(self.sheet, row, column, text) {
            Ok(()) => self.read_again(cx),
            Err(refused) => {
                self.note = Some(table_refused_note(refused));
                cx.notify();
            }
        }
    }

    /// Reads the table again after the core changed its file.
    fn read_again(&mut self, cx: &mut Context<Self>) {
        self.shown = opened_table();
        self.place_parts();
        cx.notify();
    }

    /// Takes the last change back (`again` false) or makes it again, and chooses its cell.
    fn take_back(&mut self, again: bool, cx: &mut Context<Self>) {
        let changed = if again { table_redo() } else { table_undo() };
        if let Some((sheet, row, column)) = changed {
            if sheet != self.sheet {
                nr_table_choose_sheet(sheet);
                self.show(sheet, cx);
            }
            self.read_again(cx);
            self.choose(row, column, cx);
        }
    }

    fn copy_cell(&mut self, cx: &mut Context<Self>) {
        if let Some(block) = self.block() {
            return self.copy_block(block, cx);
        }
        // One still being read for an earlier copy would replace this one.
        self.copying = None;
        let Some((row, column)) = self.chosen else {
            return;
        };
        let file = match table_copied(self.sheet, row, column) {
            Some(Copied::Said(text)) => return write_clipboard(&text, cx),
            Some(Copied::Read(file)) => file,
            None => return,
        };
        let read = move || file.field(row, column).ok_or(block::Refused::TooLong);
        self.copy_read(read, cx);
    }

    /// Copies the block of cells chosen.
    fn copy_block(&mut self, block: Block, cx: &mut Context<Self>) {
        self.copying = None;
        match table_block_copied(self.sheet, block) {
            Some(block::Copied::Said(text)) => write_clipboard(&text, cx),
            Some(copied) => self.copy_read(move || copied.read(), cx),
            None => {
                self.note = Some(copy_refused_note());
                cx.notify();
            }
        }
    }

    /// Copies what `read` reads from the file, off the window's thread.
    fn copy_read(
        &mut self,
        read: impl FnOnce() -> Result<String, block::Refused> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let asked = (self.chosen, self.reach);
        let copy = ClaimedClipboard::now(cx);
        let read = cx.background_executor().spawn(async move { read() });
        self.copying = Some(cx.spawn(async move |table, cx| {
            let copied = read.await;
            let _ = table.update(cx, |table, cx| match copied {
                Ok(copied) => copy.write(&copied, cx),
                Err(refused) if (table.chosen, table.reach) == asked => {
                    table.note = Some(table_copy_note(refused));
                    cx.notify();
                }
                Err(_) => {}
            });
        }));
    }

    /// Pastes the clipboard's text into the chosen cell, without the line break that ends it.
    fn paste_cell(&mut self, cx: &mut Context<Self>) {
        let (Some((row, column)), Some(text)) = (self.chosen, read_clipboard(cx)) else {
            return;
        };
        let text = text.strip_suffix('\n').unwrap_or(&text);
        let text = text.strip_suffix('\r').unwrap_or(text);
        self.set_cell(row, column, text, cx);
    }

    fn empty_cell(&mut self, cx: &mut Context<Self>) {
        if self.reach.is_some() {
            self.note = Some(table_one_cell_note());
            return cx.notify();
        }
        if let Some((row, column)) = self.chosen {
            self.set_cell(row, column, "", cx);
        }
    }

    /// Keys while no cell is open; an open cell's field has the keys. A change is taken back
    /// or made again whether or not a cell is chosen, and every other key is the chosen cell's.
    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.editor.is_some() {
            return;
        }
        let keys = &event.keystroke;
        let held = keys.modifiers;
        if held.control || held.alt {
            return;
        }
        if self.chosen.is_none() && !(keys.key == "z" && held.platform) {
            return;
        }
        if self.take_key(keys, window, cx) {
            cx.stop_propagation();
        }
    }

    /// Does what key `keys` asks of the chosen cell or of the last change. `false` when the
    /// key is not one of the table's.
    fn take_key(
        &mut self,
        keys: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let held = keys.modifiers;
        match (keys.key.as_str(), held.platform, held.shift) {
            ("left", false, false) => self.step(Toward::Left, cx),
            ("right", false, false) => self.step(Toward::Right, cx),
            ("up", false, false) => self.step(Toward::Up, cx),
            ("down", false, false) => self.step(Toward::Down, cx),
            ("left", false, true) => self.stretch(Toward::Left, cx),
            ("right", false, true) => self.stretch(Toward::Right, cx),
            ("up", false, true) => self.stretch(Toward::Up, cx),
            ("down", false, true) => self.stretch(Toward::Down, cx),
            ("tab", false, false) => self.step(Toward::Right, cx),
            ("tab", false, true) => self.step(Toward::Left, cx),
            ("enter", false, false) => self.open_cell(None, window, cx),
            ("backspace" | "delete", false, false) => self.empty_cell(cx),
            // Escape puts away what is said under the cell, then the choice.
            ("escape", false, false) => self.put_away(cx),
            ("z", true, false) => self.take_back(false, cx),
            ("z", true, true) => self.take_back(true, cx),
            ("c", true, false) => self.copy_cell(cx),
            ("v", true, false) => self.paste_cell(cx),
            (_, false, _) => return self.type_in_cell(keys, window, cx),
            _ => return false,
        }
        true
    }

    /// Escape: puts away what is said under the cell, or with nothing said the choice.
    fn put_away(&mut self, cx: &mut Context<Self>) {
        if self.note.take().is_none() {
            self.chosen = None;
            self.reach = None;
        }
        cx.notify();
    }

    /// Opens the chosen cell with the text key `keys` types. `false` when it types none.
    fn type_in_cell(
        &mut self,
        keys: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match keys.key_char.as_deref() {
            Some(typed) if !typed.is_empty() && !typed.chars().any(char::is_control) => {
                self.open_cell(Some(typed), window, cx);
                true
            }
            _ => false,
        }
    }

    // MARK: Edit menu

    fn menu_undo(&mut self, _: &input::Undo, _: &mut Window, cx: &mut Context<Self>) {
        self.take_back(false, cx);
    }

    fn menu_redo(&mut self, _: &input::Redo, _: &mut Window, cx: &mut Context<Self>) {
        self.take_back(true, cx);
    }

    fn menu_copy(&mut self, _: &input::Copy, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_cell(cx);
    }

    fn menu_paste(&mut self, _: &input::Paste, _: &mut Window, cx: &mut Context<Self>) {
        self.paste_cell(cx);
    }

    fn menu_delete(&mut self, _: &input::DeleteSelection, _: &mut Window, cx: &mut Context<Self>) {
        self.empty_cell(cx);
    }

    /// The grid scroller's window frame, while the grid shows.
    fn grid_frame(&self) -> Option<Bounds<Pixels>> {
        let placed = self.placed.as_ref()?;
        placed
            .grid_shown
            .then(|| placed.scroll.at(self.frame.origin))
    }

    /// The sheet bar's window frame, if there is one.
    fn bar_frame(&self) -> Option<Bounds<Pixels>> {
        let tabs = self.placed.as_ref()?.tabs.as_ref()?;
        Some(tabs.frame.at(self.frame.origin))
    }

    fn tab_at(&self, at: Point<Pixels>) -> Option<usize> {
        let bar = self.bar_frame().filter(|bar| contains(bar, at))?;
        let found = nr_table_tab_at(
            self.sheet,
            f64::from(at.x - bar.origin.x),
            f64::from(at.y - bar.origin.y),
        );
        usize::try_from(found).ok()
    }

    // MARK: Pointer

    /// Whether window point `at` is in the open cell, whose field takes the press.
    fn in_open_cell(&self, at: Point<Pixels>) -> bool {
        let frames = self.chosen_frames().filter(|_| self.editor.is_some());
        frames.is_some_and(|(cell, _, _)| contains(&cell, at))
    }

    /// A right click at window point `at` opens the menu of the cell there, which is chosen
    /// unless it already is, alone or in a block.
    fn right_click(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(cell) = self.cell_at(at).filter(|_| !self.in_open_cell(at)) else {
            return;
        };
        self.close_cell(None, window, cx);
        // One whose text the file refused stays open.
        if self.editor.is_some() {
            return;
        }
        let in_block = self.block().is_some_and(|block| block.has(cell));
        if !in_block && (self.reach.is_some() || self.chosen != Some(cell)) {
            self.choose(cell.0, cell.1, cx);
        }
        window.focus(&self.focus, cx);
        let text = text_menu::Text {
            selected: self.chosen.is_some(),
            takes: Takes::Pasted,
            ..text_menu::Text::default()
        };
        text_menu::open(text, text_menu::On::text(at, None), window, cx);
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // A press in the open cell is the field's. One anywhere else keeps what the cell says.
        if self.in_open_cell(event.position) {
            return;
        }
        self.close_cell(None, window, cx);
        if let Some(grid) = self.grid_frame()
            && (self.down.press(event.position, grid, now())
                || self.across.press_across(event.position, grid, now()))
        {
            cx.notify();
            return;
        }
        if let Some((row, column)) = self.cell_at(event.position) {
            window.focus(&self.focus, cx);
            self.press_cell((row, column), event, window, cx);
        }
    }

    /// A press on the cell at `row`, `column`: it is chosen, or with ⇧ the block up to it is,
    /// and a second press opens it.
    fn press_cell(
        &mut self,
        (row, column): (usize, usize),
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.modifiers.shift && self.chosen.is_some() {
            self.choose_to(row, column, cx);
        } else {
            self.choose(row, column, cx);
            if event.click_count > 1 {
                return self.open_cell(None, window, cx);
            }
        }
        self.pressed = Some(event.position);
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(from) = self.pressed
            && event.pressed_button == Some(MouseButton::Left)
        {
            if self.reach.is_some() || is_drag(from, event.position) {
                drag(self, event.position, window, cx);
            }
            return;
        }
        let hovered = self.tab_at(event.position);
        if !self.move_bars(event.position, cx) && hovered != self.hovered {
            self.hovered = hovered;
            self.place_parts();
            cx.notify();
        }
    }

    /// The scroll bars hear that the pointer is at `at`; whether one of them is held.
    fn move_bars(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        let Some(grid) = self.grid_frame() else {
            return false;
        };
        let (now, held) = (now(), self.down.is_held() || self.across.is_held());
        // Both hear it, so each shows its track while the pointer is on it.
        let moved = self.down.pointer(at, grid, now) | self.across.pointer_across(at, grid, now);
        if held || moved {
            cx.notify();
        }
        held
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        if self.down.release(now()) | self.across.release(now()) {
            cx.notify();
            return;
        }
        self.edge.release();
        if self.pressed.take().is_some() {
            return;
        }
        // A press on a sheet tab; the core keeps the choice.
        if let Some(tab) = self.tab_at(event.position) {
            nr_table_choose_sheet(tab);
            self.show(nr_table_sheet(), cx);
        }
    }

    fn scroll(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) {
        // An open cell does not scroll with the grid: scrolling keeps its text and closes it.
        self.close_cell(None, window, cx);
        let now = now();
        let mut moved = self.down.wheel(event, now);
        // Horizontal travel goes to the horizontal scroller as its own scroll axis.
        let across = ScrollEvent {
            delta: match event.delta {
                ScrollDelta::Lines(delta) => ScrollDelta::Lines(point(0.0, delta.x)),
                ScrollDelta::Pixels(delta) => ScrollDelta::Pixels(point(px(0.0), delta.x)),
            },
            ..event.clone()
        };
        moved |= self.across.wheel(&across, now);
        if moved {
            cx.notify();
        }
    }

    // MARK: Drawing

    fn paint(&mut self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let Some(placed) = self.placed.clone() else {
            return;
        };
        let origin = self.frame.origin;
        if !kit::scene::live() {
            fill(window, self.frame, color(placed.ground));
        }
        if let Some(message) = &placed.message {
            message.draw(window, cx, origin, None);
        }
        if let Some(grid) = self.grid_frame() {
            let now = now();
            // A database table can be taller than an `f32` holds at point precision.
            let shown = f64::from(f32::from(grid.size.height));
            self.down
                .set_long_extent(shown, placed.grid_height.max(shown));
            self.kept.follow(&mut self.down);
            // A sheet of thousands of columns is millions of points wide.
            let across = f64::from(f32::from(grid.size.width));
            self.across
                .set_long_extent(across, placed.grid_width.max(across));
            window.with_content_mask(Some(gpui::ContentMask { bounds: grid }), |window| {
                self.paint_grid(grid, window, cx);
                self.paint_block(grid, window);
                self.paint_chosen(window);
                self.paint_refusal(window, cx);
                self.down.paint_bar(window, grid, now);
                self.across.paint_bar_across(window, grid, now);
            });
            // Rows still being read are drawn as they come.
            if self.down.tick(now) | self.across.tick(now) | table_waits() {
                window.request_animation_frame();
            }
        }
        if let (Some(tabs), Some(bar)) = (&placed.tabs, self.bar_frame()) {
            paint_tabs(tabs, bar, window, cx);
        }
        self.listen(hitbox, window, cx);
    }

    /// The visible part of the grid, as the core places its cells: the rows' cells, then the
    /// charts over them, then the pinned headings over both. Positions are relative to the
    /// view's top-left, so a row millions down draws as precisely as the first.
    fn paint_grid(&self, grid: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        if !kit::scene::live() {
            fill(window, grid, color(Token::Sheet));
        }
        let (across, down) = (self.across.long_offset(), self.down.long_offset());
        let (width, height) = (f64::from(grid.size.width), f64::from(grid.size.height));
        let cells = table_grid(self.sheet, across, down, width, height);
        let corner = grid.origin;
        // The rows' cells come first, then the headings, the corner last.
        let headings = cells.partition_point(|cell| !cell.heading);
        let marks = table_charts(self.sheet, across, down, width, height);
        let pinned = cells
            .last()
            .map_or(Rect::new(0.0, 0.0, 0.0, 0.0), |corner| corner.frame);
        // Each part keeps to its own room, so nothing shows through headings on glass.
        let past = |right: f64, below: f64| ContentMask {
            bounds: frame(
                f32::from(corner.x) + right as f32,
                f32::from(corner.y) + below as f32,
                (width - right).max(0.0) as f32,
                (height - below).max(0.0) as f32,
            ),
        };
        let cells_room = past(pinned.width, pinned.height);
        window.with_content_mask(Some(cells_room), |window| {
            for cell in &cells[..headings] {
                paint_cell(cell, corner, window, cx);
            }
            for mark in &marks {
                paint_mark(mark, corner, window, cx);
            }
        });
        for cell in &cells[headings..] {
            let is_corner = std::ptr::eq(cell, &raw const cells[cells.len() - 1]);
            let names_row = cell.frame.x == 0.0 && cell.frame.y != 0.0;
            let room = match (is_corner, names_row) {
                (true, _) => past(0.0, 0.0),
                (_, true) => past(0.0, pinned.height),
                (_, false) => past(pinned.width, 0.0),
            };
            window.with_content_mask(Some(room), |window| {
                paint_cell(cell, corner, window, cx);
            });
        }
    }

    /// The tint over the block of cells chosen, under the pinned headings.
    fn paint_block(&self, grid: Bounds<Pixels>, window: &mut Window) {
        let (Some(block), Some((_, _, cells))) = (self.block(), self.chosen_frames()) else {
            return;
        };
        let visible = Rect::new(
            self.across.long_offset(),
            self.down.long_offset(),
            f64::from(grid.size.width),
            f64::from(grid.size.height),
        );
        if let Some(tinted) = table_block_frame(self.sheet, block, visible) {
            window.with_content_mask(Some(ContentMask { bounds: cells }), |window| {
                fill(window, tinted.at(grid.origin), mixed(Token::Primary, TINT));
            });
        }
    }

    /// The ring around the chosen cell, on the cell's background while it is open so the text
    /// typed there covers what the cell said. The pinned headings stay over both.
    fn paint_chosen(&self, window: &mut Window) {
        let Some((cell, _, cells)) = self.chosen_frames() else {
            return;
        };
        let refused = self.editor.as_ref().is_some_and(|editor| editor.refused);
        window.with_content_mask(Some(ContentMask { bounds: cells }), |window| {
            if self.editor.is_some() {
                fill(window, cell, color(Token::Background));
            }
            let ring = if refused {
                Token::Destructive
            } else {
                Token::Primary
            };
            stroke(window, cell, color(ring), 0.0, RING);
        });
    }

    /// Says under the chosen cell why it did not take a change.
    fn paint_refusal(&self, window: &mut Window, cx: &mut App) {
        let (Some(note), Some((cell, _, cells))) = (self.note, self.chosen_frames()) else {
            return;
        };
        let under = cell.origin + point(px(0.0), cell.size.height + px(NOTE_GAP));
        super::note::paint(note, under, cells, window, cx);
    }

    /// Registers the pointer handlers while the table is drawn.
    fn listen(&self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let entity = cx.entity();
        let table = entity.clone();
        on_bubble_over(window, hitbox, move |event: &MouseDownEvent, window, cx| {
            table.update(cx, |table, cx| match event.button {
                MouseButton::Left => table.mouse_down(event, window, cx),
                MouseButton::Right => table.right_click(event.position, window, cx),
                _ => {}
            });
        });
        let table = entity.clone();
        on_bubble(window, move |event: &MouseMoveEvent, window, cx| {
            table.update(cx, |table, cx| table.mouse_move(event, window, cx));
        });
        let (table, over) = (entity.clone(), hitbox.clone());
        on_bubble(window, move |event: &MouseUpEvent, window, cx| {
            if event.button == MouseButton::Left
                && (over.is_hovered(window) || {
                    let table = table.read(cx);
                    table.down.is_held() || table.across.is_held() || table.pressed.is_some()
                })
            {
                table.update(cx, |table, cx| table.mouse_up(event, cx));
            }
        });
        let table = entity;
        on_bubble_over(window, hitbox, move |event: &ScrollEvent, window, cx| {
            table.update(cx, |table, cx| table.scroll(event, window, cx));
        });
    }
}

/// A grid cell at its frame from `corner`: a heading's muted ground, the lines along its bottom
/// and right, and its words.
fn paint_cell(cell: &layout::Cell, corner: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let bounds = cell.frame.at(corner);
    if cell.heading && !kit::scene::live() {
        fill(window, bounds, color(Token::Muted));
    }
    let (left, top) = (f32::from(bounds.origin.x), f32::from(bounds.origin.y));
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    let line = color(Token::Border);
    fill(window, frame(left, top + height - 1.0, width, 1.0), line);
    fill(window, frame(left + width - 1.0, top, 1.0, height), line);
    if let Some(words) = &cell.words {
        words.draw(window, cx, corner, None);
    }
}

/// One mark of a chart, placed from `corner`.
fn paint_mark(mark: &Mark, corner: Point<Pixels>, window: &mut Window, cx: &mut App) {
    let at = |(x, y): (f64, f64)| point(corner.x + px(x as f32), corner.y + px(y as f32));
    let traced = |mut path: PathBuilder, points: &[(f64, f64)]| {
        let (first, rest) = points.split_first()?;
        path.move_to(at(*first));
        for point in rest {
            path.line_to(at(*point));
        }
        Some(path)
    };
    match mark {
        Mark::Fill { frame, ink } => fill(window, frame.at(corner), ink_colour(*ink)),
        Mark::Dot { frame, ink } => oval(window, frame.at(corner), ink_colour(*ink)),
        Mark::Stroke { points, width, ink } => {
            let line = traced(PathBuilder::stroke(px(*width as f32)), points);
            if let Some(line) = line.and_then(|line| line.build().ok()) {
                window.paint_path(line, ink_colour(*ink));
            }
        }
        Mark::Shape { points, ink } => {
            let shape = traced(PathBuilder::fill(), points).and_then(|mut shape| {
                shape.close();
                shape.build().ok()
            });
            if let Some(shape) = shape {
                window.paint_path(shape, ink_colour(*ink));
            }
        }
        Mark::Words(words) => words.draw(window, cx, corner, None),
    }
}

/// A chart's ink: a theme colour, or a data colour (sRGB) in the window's colour space.
fn ink_colour(ink: Ink) -> Hsla {
    match ink {
        Ink::Theme(token) => color(token),
        Ink::Data(colour) => kit::display::shown(Rgba {
            r: f32::from(colour.red) / 255.0,
            g: f32::from(colour.green) / 255.0,
            b: f32::from(colour.blue) / 255.0,
            a: colour.alpha as f32,
        }),
    }
}

/// Paints the sheet bar at `bar` in the window.
fn paint_tabs(tabs: &Tabs, bar: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
    if !kit::scene::live() {
        fill(window, bar, color(Token::Muted));
    }
    let line = color(Token::Border);
    let origin = bar.origin;
    for tab in &tabs.tabs {
        let at = tab.frame.at(origin);
        let (left, top) = (f32::from(at.origin.x), f32::from(at.origin.y));
        let (width, height) = (f32::from(at.size.width), f32::from(at.size.height));
        let side = if tab.open {
            mark_open_tab(at, window);
            height - 2.0
        } else {
            if tab.hovered {
                fill(window, at, mixed(Token::Foreground, 0.08));
            }
            fill(window, frame(left, top, width, 1.0), line);
            height
        };
        fill(window, frame(left + width - 1.0, top, 1.0, side), line);
        tab.words.draw(window, cx, origin, None);
    }
    // The rest of the bar, under its line.
    fill(window, tabs.rest.at(origin), line);
}

/// Marks the open sheet's tab, `at` in the window: the sheet's own ground and a line along its
/// foot. On glass it is the line alone, clear of the pane's round corner.
fn mark_open_tab(at: Bounds<Pixels>, window: &mut Window) {
    let clear = if kit::scene::live() {
        kit::scene::RADIUS
    } else {
        fill(window, at, color(Token::Background));
        0.0
    };
    let foot = frame(
        f32::from(at.origin.x) + clear,
        f32::from(at.origin.y + at.size.height) - 2.0,
        f32::from(at.size.width) - 1.0 - 2.0 * clear,
        2.0,
    );
    fill(window, foot, color(Token::Primary));
}

impl DragSelects for Table {
    fn room(&mut self) -> Option<Room<'_>> {
        let (_, _, shown) = self.chosen_frames()?;
        Some(Room {
            shown,
            down: &mut self.down,
            across: Some(&mut self.across),
            edge: &mut self.edge,
        })
    }

    fn select_to(&mut self, at: Point<Pixels>, _: &mut Window, cx: &mut Context<Self>) {
        let Some(grid) = self.grid_frame() else {
            return;
        };
        let near = table_cell_near(
            self.sheet,
            f64::from(at.x - grid.origin.x),
            f64::from(at.y - grid.origin.y),
            self.across.long_offset(),
            self.down.long_offset(),
        );
        if let Some((row, column)) = near {
            self.choose_to(row, column, cx);
        }
    }
}

impl EventEmitter<Ask> for Table {}

impl Screen for Table {
    /// Reads the open file's table from the core again. The core keeps the chosen sheet while the
    /// file stays the same (`nr_table_sheet`). A file that changes on disk keeps its scroll
    /// position while its sheet exists, so rows written to a database appear in place.
    fn reload(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let table = opened_table();
        if table == self.shown {
            return;
        }
        self.shown = table;
        // A choice outlives a change to the file only while its cell is still there.
        let gone = |(row, column): (usize, usize)| table_chosen(self.sheet, row, column).is_none();
        if self.chosen.is_some_and(gone) {
            self.chosen = None;
            self.editor = None;
        }
        if self.chosen.is_none() || self.reach.is_some_and(gone) {
            self.reach = None;
        }
        let sheet = nr_table_sheet();
        if sheet == self.sheet {
            self.place_parts();
            cx.notify();
        } else {
            self.show(sheet, cx);
        }
    }

    fn place(&mut self, frame: Bounds<Pixels>, _: &NrWindowLayout, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            self.place_parts();
            cx.notify();
        }
    }

    fn keys(&self, _: &App) -> Option<FocusHandle> {
        Some(self.focus.clone())
    }

    fn probe(&self, probe: &mut Probe, window: &Window, _: &App) {
        if self.focus.is_focused(window) {
            probe.keys = "TableFileView".to_owned();
        }
    }

    fn scrolled_at(&self, at: Point<Pixels>, _: &App) -> Option<(f32, f32, f32)> {
        let grid = self.grid_frame().filter(|grid| contains(grid, at))?;
        let placed = self.placed.as_ref()?;
        Some((
            self.down.offset(),
            f32::from(grid.size.height),
            (placed.grid_height as f32).max(f32::from(grid.size.height)),
        ))
    }
}

impl Render for Table {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let table = cx.entity();
        let field = self.editor.as_ref().map(|editor| editor.field.clone());
        if let (Some(field), Some((cell, words, _))) = (&field, self.chosen_frames()) {
            field.update(cx, |field, cx| field.place(cell, words, cx));
        }
        placed("table", cx.entity_id(), self.frame)
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .on_action(cx.listener(Self::menu_undo))
            .on_action(cx.listener(Self::menu_redo))
            .on_action(cx.listener(Self::menu_copy))
            .on_action(cx.listener(Self::menu_paste))
            .on_action(cx.listener(Self::menu_delete))
            .child(
                canvas(
                    |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
                    move |_, hitbox, window, cx| {
                        table.update(cx, |table, cx| table.paint(&hitbox, window, cx))
                    },
                )
                .size_full(),
            )
            .child(at_window_frames(self.frame).children(field))
    }
}
