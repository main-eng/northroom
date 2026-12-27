//! The keeper: a small program that holds one session's shell open, so the shell and the agent
//! in it keep running while the app quits, updates or crashes (ADR-0017). The app starts one
//! keeper for each session and talks to it over a socket only the person can open; when the app
//! comes back it joins the keepers still running and shows their sessions as they are.
//!
//! The keeper knows nothing of Northroom: no emulator, no agents, no files. It passes bytes
//! between the shell's terminal and whoever has joined, and keeps what the shell wrote lately so
//! a joining app can show it. That is why it almost never changes, and a session started under
//! one version of the app is still joined by the next.
//!
//! # What the two sides say
//!
//! This is an outside contract: a keeper started by an older app is joined by a newer one, so
//! nothing here changes meaning. A side skips a line it does not know.
//!
//! The app connects to the keeper's socket twice, and says which connection is which with its
//! first byte: `C` for control, then `D` for data.
//!
//! - **Control.** The keeper answers with one line, `hello <version> <shell> <kept> <end>`,
//!   and with it the descriptor of the terminal's app side, for the app to resize and to see
//!   which program holds it. `shell` is the shell's process, `kept` how many bytes of earlier
//!   output the data connection starts with, and `end` how many bytes the shell had written in
//!   all when those were taken. After that the app may say `head <at> <length>` followed by
//!   that many bytes, which stand in for everything the shell wrote before byte `at`, or `end`,
//!   which ends the shell. The keeper says `exit <status>` when the shell has ended, with the
//!   status as the system's `wait` gives it.
//! - **Data.** Bytes as they are: from the keeper what the shell writes, first the `kept` ones;
//!   to the keeper what is typed.
//!
//! One app is joined at a time; a second control connection takes the first one's place.
//!
//! # On Windows
//!
//! A console has no side that can be handed on, so no descriptor comes with the greeting. It ends
//! with the terminal's size instead, `hello <version> <shell> <kept> <end> <columns> <lines>`, and
//! the app says `size <columns> <lines>` to set another. The status in `exit` is the number the
//! shell ended with.

#[cfg(unix)]
pub mod keep;
mod kept;
#[cfg(unix)]
pub mod link;
pub mod order;
mod said;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
mod wire;
#[cfg(windows)]
pub use crate::windows::{keep, link};

/// The number the keeper says in its `hello`. It tells the two sides nothing they act on:
/// what they say never changes meaning, so every version reads every other.
pub const VERSION: u32 = 1;

/// The longest a socket's path may be, in bytes: the least of what the systems take, with
/// room for the byte that ends it. A session whose path is longer runs without a keeper.
pub const MOST_PATH_BYTES: usize = 103;
