//! The drive's lists: the tree (`list`), the `sessions` list under it, the shared `scroll`er,
//! the `rename` field, the command `palette` and the drag `chip`.
//!
//! The core owns rows, their order, pitch and layout (`nr_list_row_layout`), and what presses and
//! keys do to the selection (`nr_rows_press`, `nr_rows_key`, `nr_rows_pick_up`,
//! `nr_rows_selected`). Only visible rows are built and drawn.
//!
//! The technique is GPUI Kit's virtual list, reimplemented without its code (no notice owed): a
//! view paints its visible rows in one canvas from the row pitch and hit-tests the pointer with
//! the same arithmetic. A followed press is heard through the window's mouse listeners.

pub mod chip;
pub mod clips;
pub mod list;
pub mod palette;
pub mod rename;
pub mod rows;
pub mod scroll;
pub mod sessions;
pub mod thumbs;
pub mod voiceover;

use crate::controls::input;
use crate::core::{frame, inset, text};
use crate::draw::{oval, rounded};
use crate::icons::{self, Glyph};
use crate::nr::{NrDriveEdit, nr_drive_edit, nr_drive_paste};
use crate::theme::{self, CONTROL_RADIUS, Token, color, mixed};
use gpui::{
    App, Bounds, Corners, FocusHandle, Hsla, InteractiveElement, KeyBinding, MouseButton,
    MouseDownEvent, Pixels, Window, actions, px,
};
use northroom_core::ffi::{NrFileKind, NrFileRow, nr_terminal_look};
use northroom_core::window::ffi::{NrRows, nr_rows_selected};
use std::rc::Rc;

/// Whether a press opens a row or header menu: a right click, or a Control-left click.
pub(crate) fn asks_for_menu(event: &MouseDownEvent) -> bool {
    event.button == MouseButton::Right
        || (event.button == MouseButton::Left && event.modifiers.control)
}

/// What a row of the tree shows of its file (`NrFileRow`).
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub kind: NrFileKind,
    /// The core's glyph for the file's kind, if any.
    pub glyph: Option<Glyph>,
    pub use_icon: bool,
    pub holds_files: bool,
    pub terminal_activity: u32,
    pub terminal_logo: String,
}

impl Item {
    pub fn of(row: &NrFileRow) -> Self {
        Self {
            id: text(&row.id),
            title: text(&row.title),
            kind: row.kind,
            use_icon: row.use_icon,
            glyph: icons::named(&text(&row.glyph)),
            holds_files: row.holds_files,
            terminal_activity: row.terminal_activity,
            terminal_logo: text(&row.terminal_logo),
        }
    }
}

/// The key context of the tree.
pub const CONTEXT: &str = "KitRows";

actions!(kit_rows, [Duplicate]);

/// The drive's key bindings in `CONTEXT`: ⌘C copy, ⌘V paste into the folder, ⌘D duplicate, ⌘Z
/// and ⇧⌘Z undo and redo. The menu bar's Edit commands send the same actions to the focused view.
pub fn bindings() -> Vec<KeyBinding> {
    let context = Some(CONTEXT);
    vec![
        KeyBinding::new("cmd-c", input::Copy, context),
        KeyBinding::new("cmd-v", input::Paste, context),
        KeyBinding::new("cmd-d", Duplicate, context),
        KeyBinding::new("cmd-z", input::Undo, context),
        KeyBinding::new("cmd-shift-z", input::Redo, context),
    ]
}

/// Handles the core's reply to a drive command.
pub type OnSaid = Rc<dyn Fn(rename::Said, &mut Window, &mut App)>;

/// Lets a drive view's element take the drive's file commands.
pub trait DriveCommands: InteractiveElement + Sized {
    /// Handles Copy, Paste, Duplicate, Undo and Redo on the selection while `focus` has the
    /// keys, passing each reply to `said`. A focused field inside, such as a rename, keeps
    /// these keys for itself.
    fn take_drive_commands(self, focus: &FocusHandle, said: OnSaid) -> Self {
        let editing = |edit: NrDriveEdit| {
            let (focus, said) = (focus.clone(), said.clone());
            move |window: &mut Window, cx: &mut App| {
                if !focus.is_focused(window) {
                    cx.propagate();
                    return;
                }
                said(edit_files(edit), window, cx);
            }
        };
        let (copy, duplicate, undo, redo) = (
            editing(NrDriveEdit::Copy),
            editing(NrDriveEdit::Duplicate),
            editing(NrDriveEdit::Undo),
            editing(NrDriveEdit::Redo),
        );
        let pasting = focus.clone();
        self.on_action(move |_: &input::Copy, window, cx| {
            // Files are no words to send on, and the window would copy them after the catching.
            if !crate::platform::is_catching() {
                copy(window, cx);
            }
        })
        .on_action(move |_: &Duplicate, window, cx| duplicate(window, cx))
        .on_action(move |_: &input::Undo, window, cx| undo(window, cx))
        .on_action(move |_: &input::Redo, window, cx| redo(window, cx))
        .on_action(move |_: &input::Paste, window, cx| {
            if !pasting.is_focused(window) {
                cx.propagate();
                return;
            }
            if let Some(pasted) = paste_files(cx) {
                said(pasted, window, cx);
            }
        })
    }
}

impl<E: InteractiveElement> DriveCommands for E {}

/// Copies, duplicates or trashes the selection, or undoes or redoes (`nr_drive_edit`).
pub fn edit_files(edit: NrDriveEdit) -> rename::Said {
    rename::Said::of(&nr_drive_edit(edit))
}

/// Pastes the clipboard's files into the folder being worked in (`nr_drive_paste`). `None`
/// when the clipboard holds no files.
pub fn paste_files(cx: &App) -> Option<rename::Said> {
    let files = crate::platform::read_clipboard_files(cx);
    if files.is_empty() {
        return None;
    }
    let lines: Vec<String> = files
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    let lines = crate::core::c(&lines.join("\n"));
    // SAFETY: a NUL-terminated list.
    Some(rename::Said::of(&unsafe { nr_drive_paste(lines.as_ptr()) }))
}

/// Copies files dropped from outside the app into the folder a paste goes to
/// (`nr_drive_import`).
pub fn import(dropped: &gpui::ExternalPaths) -> rename::Said {
    let paths: Vec<String> = dropped
        .paths()
        .iter()
        .map(|path| path.to_string_lossy().into_owned())
        .collect();
    let paths = crate::core::c(&paths.join("\n"));
    // SAFETY: a NUL-terminated list.
    rename::Said::refused(&unsafe { northroom_core::ffi::nr_drive_import(paths.as_ptr()) })
}

/// Copies the rows the core lent.
pub fn rows_of(rows: &NrRows) -> Vec<usize> {
    if rows.count == 0 {
        return Vec::new();
    }
    // SAFETY: the core lends `count` rows until its next call.
    unsafe { std::slice::from_raw_parts(rows.rows, rows.count) }.to_vec()
}

/// The tree's selected rows, sorted and unique, so lookups can binary search.
pub fn selected() -> Vec<usize> {
    rows_of(&nr_rows_selected())
}

/// How far a row's bar starts from the row's left, and how much narrower than the row it is.
const BAR_LEFT: f32 = 4.0;
const BAR_SHORT: f32 = 9.0;

/// The bar of the row at `row`, the selection's or the hover's: a little in from the row's
/// sides, with half the `gap` to the next row's bar above it and half below, so the bars of two
/// rows next to each other never touch.
pub fn bar_of(row: Bounds<Pixels>, gap: f32) -> Bounds<Pixels> {
    frame(
        f32::from(row.origin.x) + BAR_LEFT,
        f32::from(row.origin.y) + gap / 2.0,
        f32::from(row.size.width) - BAR_SHORT,
        f32::from(row.size.height) - gap,
    )
}

/// The bar behind the row under the pointer: the hover overlay, the text colour at 8%.
pub fn hover_bar(window: &mut Window, bar: Bounds<Pixels>) {
    rounded(window, bar, mixed(Token::Foreground, 0.08), CONTROL_RADIUS);
}

/// Draws a selected row's bar, in the accent surface (a raised grey, never the inverted
/// primary).
pub fn selection_bar(window: &mut Window, bar: Bounds<Pixels>) {
    rounded(window, bar, color(Token::Accent), CONTROL_RADIUS);
}

/// Draws a 2 px ring inside a row's bar to mark the drop target folder. Square unless the row
/// is selected, then it follows the selection's corners.
pub fn drop_ring(window: &mut Window, bar: Bounds<Pixels>, selected: bool) {
    let radius = if selected { CONTROL_RADIUS - 1.0 } else { 0.0 };
    crate::draw::stroke(
        window,
        inset(bar, 1.0, 1.0),
        color(Token::Primary),
        radius,
        2.0,
    );
}

/// Draws a row's icon in its 24 px slot: a folder glyph, a picture or video thumbnail, a 3D
/// model still (`nr_model_still`), a terminal mark, or the system thumbnail for other files.
/// Falls back to the kind's glyph.
pub fn file_icon(
    window: &mut Window,
    cx: &mut App,
    item: &Item,
    slot: Bounds<Pixels>,
    text_color: Hsla,
) {
    let glyph = |window: &mut Window, cx: &mut App| {
        if let Some(glyph) = item.glyph {
            icons::draw(window, cx, glyph, inset(slot, 4.0, 4.0), text_color);
        }
    };
    match item.kind {
        _ if item.use_icon => large_icon(window, cx, item, slot, text_color),
        NrFileKind::Folder => large_icon(window, cx, item, slot, text_color),
        NrFileKind::Terminal => terminal_icon(window, cx, item, slot),
        NrFileKind::Image | NrFileKind::Video => {
            match thumbs::picture(&item.id, 96, item.kind == NrFileKind::Video) {
                Some(image) => crate::draw::cover(window, &image, slot, Corners::all(px(2.0))),
                None => glyph(window, cx),
            }
        }
        NrFileKind::File => {
            if !file_picture(window, item, slot) {
                glyph(window, cx);
            }
        }
        _ => glyph(window, cx),
    }
}

/// Draws a generic file's picture in `slot`: a 3D model's still, or the system thumbnail with
/// a border so a white page shows on a white row. False while loading or when there is none.
fn file_picture(window: &mut Window, item: &Item, slot: Bounds<Pixels>) -> bool {
    let named = crate::core::c(&item.id);
    // SAFETY: a NUL-terminated id.
    let still = text(&unsafe { northroom_core::ffi::nr_model_still(named.as_ptr()) });
    if !still.is_empty() {
        let Some(image) = thumbs::picture_file(&still, 96) else {
            return false;
        };
        crate::draw::contain(window, &image, slot, Corners::default());
        return true;
    }
    let Some(image) = thumbs::system_picture(&item.id, 96) else {
        return false;
    };
    let page = crate::draw::contain(window, &image, slot, Corners::all(px(2.0)));
    crate::draw::stroke(window, page, color(Token::Border), 2.0, 1.0);
    true
}

fn large_icon(
    window: &mut Window,
    cx: &mut App,
    item: &Item,
    slot: Bounds<Pixels>,
    text_color: Hsla,
) {
    if let Some(glyph) = item.glyph {
        icons::draw(window, cx, glyph, inset(slot, 2.0, 2.0), text_color);
    }
}

/// How far a terminal's tile is inside its row's 24 pt slot: the tile is 20 pt, as large as a
/// folder's glyph, and a heading over the sessions starts where the tiles do.
pub const TILE_INSET: f32 = 2.0;

/// Draws a terminal's mark (its program's logo or a terminal glyph) on a 20 pt tile of the
/// theme's muted surface, a step from the person's own background in light and dark alike, as
/// large as a folder's glyph in the same slot, with a corner dot while it has something to say.
/// No ring: the dot says what it is doing.
fn terminal_icon(window: &mut Window, cx: &mut App, item: &Item, slot: Bounds<Pixels>) {
    let look = nr_terminal_look(item.terminal_activity);
    let (tile, ground) = (inset(slot, TILE_INSET, TILE_INSET), color(Token::Muted));
    rounded(window, tile, ground, 6.0);
    let mark = color(Token::Foreground);
    if !thumbs::paint_logo(window, cx, &item.terminal_logo, inset(tile, 3.0, 3.0), mark) {
        icons::draw(
            window,
            cx,
            Glyph::TerminalWindow,
            inset(tile, 4.0, 4.0),
            mark,
        );
    }
    let dot = text(&look.dot);
    if !dot.is_empty() {
        // 7 pt, its middle 2 in from the tile's corner.
        let at = frame(
            f32::from(tile.origin.x + tile.size.width) - 5.5,
            f32::from(tile.origin.y + tile.size.height) - 5.5,
            7.0,
            7.0,
        );
        let sign = text(&look.sign);
        oval(
            window,
            inset(crate::signs::reach(&sign, at), -1.5, -1.5),
            ground,
        );
        crate::signs::paint(
            window,
            cx,
            &sign,
            at,
            theme::faded(theme::named(&dot), look.dot_fade),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::{catch_copy, stop_catching};
    use gpui::{Context, IntoElement, Render, TestAppContext, div};
    use std::cell::Cell;

    struct Tree {
        focus: FocusHandle,
        said: OnSaid,
    }

    impl Render for Tree {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .track_focus(&self.focus)
                .take_drive_commands(&self.focus, self.said.clone())
        }
    }

    /// Looking words up asks the view with the keys for its Copy. Files are none, and the window
    /// would put them on the clipboard once the asking was over.
    #[gpui::test]
    fn files_are_copied_when_asked_and_never_for_their_words(cx: &mut TestAppContext) {
        crate::nr::nr_app_start();
        let copied = Rc::new(Cell::new(0));
        let count = copied.clone();
        let (tree, cx) = cx.add_window_view(|_, cx| Tree {
            focus: cx.focus_handle(),
            said: Rc::new(move |_, _, _| count.set(count.get() + 1)),
        });
        tree.update_in(cx, |tree, window, cx| window.focus(&tree.focus, cx));
        cx.dispatch_action(input::Copy);
        assert_eq!(copied.get(), 1);

        cx.update(|_, _| catch_copy(Box::new(|_, _| unreachable!("no words were copied"))));
        cx.dispatch_action(input::Copy);
        assert_eq!(copied.get(), 1);
        assert!(stop_catching(), "nothing was heard");
    }
}
