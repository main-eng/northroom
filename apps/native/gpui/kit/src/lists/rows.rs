//! Pointer and key handling for the tree's rows. A press selects on release, with
//! ⌘, ⇧ and Control as the core decides (`nr_rows_press`). A press that moves past the core's
//! threshold (`nr_drag_starts`) picks up the rows (`nr_rows_pick_up`). Keys, including
//! type-to-select, go to the core (`nr_rows_key`).

use super::rows_of;
use crate::keys::press as key_press;
use gpui::{Keystroke, Pixels, Point};
use northroom_core::ffi::nr_drag_starts;
use northroom_core::window::ffi::{NrRowIntent, nr_rows_key, nr_rows_pick_up, nr_rows_press};

#[derive(Clone, Copy, Debug)]
struct Press {
    row: i64,
    at: Point<Pixels>,
    held: u32,
    double: bool,
}

/// A press let go, after the core selected by it (`nr_rows_press`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Released {
    /// The row pressed; `None` for the space below the rows.
    pub row: Option<usize>,
    /// The second press of a double click.
    pub double: bool,
    /// No key was held, so the press selected the row alone.
    pub plain: bool,
}

/// What a key asks of the view that has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// Not handled here; let it propagate.
    PassOn,
    /// The selection changed; scroll `Some(row)` into view.
    Selection(Option<usize>),
    /// A folder expanded or collapsed in place; reload the list.
    Reload,
    /// Open row `n`.
    Open(usize),
    /// Rename row `n`.
    Rename(usize),
    /// Move the selection to the trash.
    Trash,
}

/// The press the tree is following, until it moves far enough to drag or is let go.
#[derive(Debug, Default)]
pub struct Rows {
    press: Option<Press>,
}

impl Rows {
    /// Records a press on `row` (-1 for the space below the rows) at `at`, with `held`
    /// modifiers (`keys::held`), until it moves or is released.
    pub fn down(&mut self, row: i64, at: Point<Pixels>, held: u32, clicks: usize) {
        self.press = Some(Press {
            row,
            at,
            held,
            double: clicks == 2,
        });
    }

    pub fn is_pressed(&self) -> bool {
        self.press.is_some()
    }

    /// Handles a drag move to `at`. Once the press travels far enough on a row, returns the
    /// rows picked up (`nr_rows_pick_up`) to start a drag; empty when nothing may leave.
    pub fn moved(&mut self, at: Point<Pixels>, scale: f32) -> Option<Vec<usize>> {
        let press = self.press?;
        if press.row < 0 {
            return None;
        }
        let (dx, dy) = (f64::from(at.x - press.at.x), f64::from(at.y - press.at.y));
        if !nr_drag_starts(dx, dy, f64::from(scale)) {
            return None;
        }
        self.press = None;
        Some(rows_of(&nr_rows_pick_up(press.row as usize)))
    }

    /// Handles release: the press selects as the core says. Returns what was let go; `None`
    /// when no press was followed.
    pub fn up(&mut self) -> Option<Released> {
        let press = self.press.take()?;
        nr_rows_press(press.row, press.held);
        Some(Released {
            row: usize::try_from(press.row).ok(),
            double: press.double,
            plain: press.held == 0,
        })
    }

    /// Drops the followed press (a drag or menu took it).
    pub fn forget(&mut self) {
        self.press = None;
    }

    pub fn key(&mut self, keystroke: &Keystroke) -> Key {
        let asked = nr_rows_key(key_press(keystroke));
        let row = usize::try_from(asked.row).ok();
        match asked.intent {
            NrRowIntent::PassOn => Key::PassOn,
            NrRowIntent::Selection => Key::Selection(row),
            NrRowIntent::Reload => Key::Reload,
            NrRowIntent::Open => row.map_or(Key::PassOn, Key::Open),
            NrRowIntent::Rename => row.map_or(Key::PassOn, Key::Rename),
            NrRowIntent::Trash => Key::Trash,
        }
    }
}
