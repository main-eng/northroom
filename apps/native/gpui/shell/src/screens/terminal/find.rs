//! The find field over a plain terminal (⌘F), placed and drawn as a conversation's is: what is
//! typed is found in the terminal's text, its scrollback included, every match in view is
//! marked and the newest shown (`terminal::ffi::terminal_find`). Return shows the match
//! before, ⇧Return the one after, and Escape closes it.

use super::conversation::{FIND_HEIGHT, FIND_INSET, FIND_WIDTH};
use gpui::{
    App, AppContext, Bounds, Entity, FocusHandle, Focusable, Pixels, Point, Window, point, px, size,
};
use kit::controls::input::{Field, Ground, Keys, Placeholder};
use northroom_core::terminal::ffi::{
    terminal_find, terminal_find_asks, terminal_find_end, terminal_find_next,
};

pub struct Finder {
    field: Entity<Field>,
    keys: FocusHandle,
    open: bool,
    /// Where the field was last placed in the window, while it is open.
    frame: Option<Bounds<Pixels>>,
}

impl Finder {
    /// A closed find field; with `blinks` its caret blinks, which a check turns off.
    pub fn new(blinks: bool, window: &mut Window, cx: &mut App) -> Self {
        let asks = terminal_find_asks();
        let field = cx.new(|cx| {
            let mut field = Field::new(asks, "", window, cx);
            field.keys = Keys::Dialog;
            field.ground = Ground::Dialog { wrong: false };
            field.placeholder = Placeholder::Words(asks.to_owned());
            field.blinks = blinks;
            field
        });
        let keys = field.focus_handle(cx);
        Self {
            field,
            keys,
            open: false,
            frame: None,
        }
    }

    pub fn field(&self) -> &Entity<Field> {
        &self.field
    }

    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Whether the field has the keys.
    pub fn has_keys(&self, window: &Window) -> bool {
        self.open && self.keys.is_focused(window)
    }

    /// Opens the field, or brings the keys back to it, with what it holds selected to be typed
    /// over; a field opened again finds that again in terminal `number`.
    pub fn open(&mut self, number: u64, window: &mut Window, cx: &mut App) {
        let was_open = std::mem::replace(&mut self.open, true);
        let query = self.field.update(cx, |field, cx| {
            field.editing.selected = 0..field.editing.content.len();
            cx.notify();
            field.editing.content.clone()
        });
        if !was_open {
            self.find(number, &query, cx);
        }
        window.focus(&self.keys, cx);
    }

    /// What is typed changed to `query`: it is found in terminal `number`, and the field says
    /// so when it is nowhere.
    pub fn find(&mut self, number: u64, query: &str, cx: &mut App) {
        let found = terminal_find(number, query);
        self.nothing_found(!found && !query.is_empty(), cx);
    }

    /// Shows the match before the one shown (`older`, Return) or after it (⇧Return).
    pub fn find_next(&mut self, number: u64, older: bool, cx: &mut App) {
        let query = self.field.read(cx).editing.content.clone();
        let found = terminal_find_next(number, older);
        self.nothing_found(!found && !query.is_empty(), cx);
    }

    /// Closes the field (Escape): nothing is marked any more. The keys go back to the terminal.
    pub fn close(&mut self, number: u64) {
        self.open = false;
        self.frame = None;
        terminal_find_end(number);
    }

    /// The field has the warning border while what is typed in it is found `nothing`.
    fn nothing_found(&self, nothing: bool, cx: &mut App) {
        self.field.update(cx, |field, cx| {
            field.ground = Ground::Dialog { wrong: nothing };
            cx.notify();
        });
    }

    /// Places the field over the top right of the terminal at `frame`, while it is open, and
    /// gives it to be drawn.
    pub fn place(&mut self, frame: Bounds<Pixels>, cx: &mut App) -> Option<Entity<Field>> {
        if !self.open {
            return None;
        }
        let bounds = Bounds {
            origin: point(
                frame.origin.x + frame.size.width - px(FIND_WIDTH + FIND_INSET),
                frame.origin.y + px(FIND_INSET),
            ),
            size: size(px(FIND_WIDTH), px(FIND_HEIGHT)),
        };
        self.frame = Some(bounds);
        self.field.update(cx, |field, cx| {
            if field.frame != bounds {
                field.place(bounds, Field::settings(bounds), cx);
            }
        });
        Some(self.field.clone())
    }

    /// Whether window point `at` is on the field, whose presses are its own.
    pub fn over(&self, at: Point<Pixels>) -> bool {
        self.frame
            .is_some_and(|frame| kit::core::contains(&frame, at))
    }
}
