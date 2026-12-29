//! A session shown as a conversation (ADR-0021): what was said in it, read from the log the
//! app's bridge keeps of it (`sessions::history`) and kept read for everything that shows it
//! (`readings`), laid out as marks a shell draws (`layout`), only the parts in view (`view`),
//! with the places in them a press acts on (`hit`) and the words found in them (`find`).
//! `screen` holds the ones on screen and keeps them read; `options` says in the message box
//! what the agent is set to, `sending` has the button that says what is in it, and `footer` is
//! under it when a limit is nearly used up; `commands` is the list over the message box, of what
//! the agent takes by name and of the choices it gives with what it asks, `questions` is how the questions it
//! asks are answered there, `mentions` how a file is named there, and `gap` the line over it
//! that offers a way to check a change; `export` saves a conversation as a Markdown file, and
//! `as_sheet` a table of it as delimited text (`new_file`). A shell asks for what to draw
//! through `ffi`.
//!
//! A session is a conversation when the bridge runs its agent, and a terminal otherwise
//! (ADR-0005). What the person says, picks and sets is ordered of the bridge
//! (`northroom_bridge::order`); nothing is typed into a program made for a terminal.

mod as_sheet;
pub mod commands;
mod export;
pub mod ffi;
pub mod find;
mod footer;
pub mod gap;
pub mod hit;
pub mod layout;
mod mentions;
mod new_file;
pub mod options;
pub mod questions;
pub mod readings;
mod screen;
pub mod select;
pub mod sending;
mod skills;
#[cfg(test)]
mod timed;
pub mod view;

/// The copy of a conversation's log another computer sends grew (`remote::logs`): those on
/// screen are read on at once, and not when the reading thread next looks.
pub(crate) fn log_grew() {
    screen::stir();
}
