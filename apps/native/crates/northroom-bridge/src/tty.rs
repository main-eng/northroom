//! The session's terminal as the bridge uses it: what the app orders is read from it a line at
//! a time, nothing typed is echoed, and what the bridge reports is written to it as the escape
//! sequence a session's agent reports through (OSC 6973).

use std::io::{self, Write};

/// The terminal as it was, put back when this is dropped.
pub struct Quiet {
    was: Option<libc::termios>,
}

/// Has the terminal on standard input pass on what is written to it as it is: no echo, no
/// line editing, no key that signals. Standard input that is no terminal is left as it is.
pub fn quiet() -> Quiet {
    // SAFETY: an all-zero `termios` is a valid value for `tcgetattr` to overwrite.
    let mut mode: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY: reads the mode of a descriptor this process holds into `mode`.
    if unsafe { libc::tcgetattr(libc::STDIN_FILENO, &mut mode) } != 0 {
        return Quiet { was: None };
    }
    let was = mode;
    mode.c_lflag &= !(libc::ICANON | libc::ECHO | libc::ECHONL | libc::ISIG | libc::IEXTEN);
    mode.c_iflag &= !(libc::IXON | libc::ICRNL | libc::INLCR | libc::IGNCR | libc::ISTRIP);
    mode.c_cc[libc::VMIN] = 1;
    mode.c_cc[libc::VTIME] = 0;
    // SAFETY: sets the mode of a descriptor this process holds from a valid `termios`.
    unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSANOW, &mode) };
    Quiet { was: Some(was) }
}

impl Drop for Quiet {
    /// Puts the terminal back, and drops what was written to it and not read: an order of
    /// the app's that came as the bridge ended is nothing for the shell after it to read.
    fn drop(&mut self) {
        if let Some(was) = &self.was {
            // SAFETY: sets the mode of a descriptor this process holds from the `termios`
            // read from it.
            unsafe { libc::tcsetattr(libc::STDIN_FILENO, libc::TCSAFLUSH, was) };
        }
    }
}

/// Names the session `title`, as any program names its terminal (OSC 2). A character that
/// would end the name early is left out.
pub fn title(title: &str) {
    let title: String = title
        .chars()
        .filter(|letter| !letter.is_control())
        .collect();
    let mut out = io::stdout().lock();
    let _ = write!(out, "\x1b]2;{title}\x07");
    let _ = out.flush();
}

/// Reports `words` to the app through the terminal.
pub fn report(words: &str) {
    let mut out = io::stdout().lock();
    let _ = write!(out, "\x1b]6973;northroom;{words}\x07");
    let _ = out.flush();
}
