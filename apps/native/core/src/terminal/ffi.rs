//! The boundary for what opens from a terminal's text and for finding in it (⌘F): the shell
//! says where the pointer is and which keys are held, and the core says what is there and opens
//! it (`terminal::links`).

use crate::ffi::{open_in_tab, with_shown, NR_HELD_COMMAND, NR_HELD_CONTROL};
use crate::terminal::links::Target;

/// The keys that make a press on a link in a terminal open it: Command on a Mac, Control
/// elsewhere.
const LINK_KEYS: u32 = if cfg!(target_os = "macos") {
    NR_HELD_COMMAND
} else {
    NR_HELD_COMMAND | NR_HELD_CONTROL
};

/// What a press on a terminal's text opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opened {
    /// Nothing: the press is the terminal's, to select or to pass to its program.
    Nothing,
    /// A file or folder, in a tab of its own.
    File,
    /// A web or mail address, for the shell to hand to the system.
    Address(String),
}

/// Opens what the link at `x`, `y` (the view's pixels from its top left) of the terminal on
/// screen as `number` opens, when the keys held (`NR_HELD_*`) are the ones that open links: a
/// file in a tab as a path another program asks for (`Columns::open_from_outside`), or an
/// address the shell opens. Neither the program nor the selection hears of a press that
/// opened something.
pub fn terminal_open_link(number: u64, (x, y): (f32, f32), held: u32) -> Opened {
    if held & LINK_KEYS == 0 {
        return Opened::Nothing;
    }
    let Some(link) = with_shown(number, |terminal| terminal.link_at(x, y)).flatten() else {
        return Opened::Nothing;
    };
    match link.target {
        Target::File(path) if open_in_tab(&path) => Opened::File,
        Target::File(_) => Opened::Nothing,
        Target::Address(address) => Opened::Address(address),
    }
}

/// The pointer is at `at` over the terminal on screen as `number` (the view's pixels from its
/// top left), or left it (`None`), with the keys `held` (`NR_HELD_*`). Returns whether a press
/// there opens a link, which shows underlined while the keys are held.
pub fn terminal_point(number: u64, at: Option<(f32, f32)>, held: u32) -> bool {
    with_shown(number, |terminal| terminal.point(at, held & LINK_KEYS != 0)) == Some(true)
}

/// What the find field says before anything is typed in it.
pub fn terminal_find_asks() -> &'static str {
    crate::strings::text(
        crate::ffi::interface_language(),
        crate::strings::key::SESSIONS_FIND,
    )
}

/// Finds `query` in the text of the terminal on screen as `number`, its scrollback included
/// (`Terminal::find`). True when it is somewhere; an empty `query` stops finding.
pub fn terminal_find(number: u64, query: &str) -> bool {
    with_shown(number, |terminal| terminal.find(query)) == Some(true)
}

/// Shows the match before the one shown (`older`, up the scrollback) or after it, going round
/// at the ends. True when there is one.
pub fn terminal_find_next(number: u64, older: bool) -> bool {
    with_shown(number, |terminal| terminal.find_next(older)) == Some(true)
}

/// Stops finding in the terminal on screen as `number`.
pub fn terminal_find_end(number: u64) {
    with_shown(number, crate::terminal::Terminal::find_end);
}
