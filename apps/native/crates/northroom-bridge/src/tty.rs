//! The session's terminal as the bridge uses it: what the app orders is read from it a line at
//! a time, nothing typed is echoed, and what the bridge reports is written to it as the escape
//! sequence a session's agent reports through (OSC 6973).

use std::io::{self, Write};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
pub use unix::{orders, quiet};
#[cfg(windows)]
pub use windows::{orders, quiet};

/// Names the session `title`, as any program names its terminal (OSC 2), and says so to the app
/// as its bridge: on Windows whatever runs in the terminal can name it. A character that would
/// end the name early is left out.
pub fn title(title: &str) {
    let title: String = title
        .chars()
        .filter(|letter| !letter.is_control())
        .collect();
    let mut out = io::stdout().lock();
    let _ = write!(
        out,
        "\x1b]2;{title}\x07\x1b]6973;northroom;name={title}\x07"
    );
    let _ = out.flush();
}

/// Reports `words` to the app through the terminal.
pub fn report(words: &str) {
    let mut out = io::stdout().lock();
    let _ = write!(out, "\x1b]6973;northroom;{words}\x07");
    let _ = out.flush();
}
