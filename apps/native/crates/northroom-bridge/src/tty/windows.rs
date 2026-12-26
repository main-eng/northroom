//! The terminal of Windows: a console, which the app holds the other side of (ConPTY).

use std::io::{self, Read};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Console::{
    FlushConsoleInputBuffer, GetConsoleMode, GetStdHandle, SetConsoleMode, CONSOLE_MODE,
    ENABLE_ECHO_INPUT, ENABLE_LINE_INPUT, ENABLE_PROCESSED_INPUT, ENABLE_PROCESSED_OUTPUT,
    ENABLE_VIRTUAL_TERMINAL_INPUT, ENABLE_VIRTUAL_TERMINAL_PROCESSING, STD_HANDLE,
    STD_INPUT_HANDLE, STD_OUTPUT_HANDLE,
};

/// The console as it was, put back when this is dropped.
pub struct Quiet {
    input: Option<(HANDLE, CONSOLE_MODE)>,
    output: Option<(HANDLE, CONSOLE_MODE)>,
}

/// Has the console on standard input pass on what is written to it as it is: no echo, no line
/// editing, no key that signals. And has the one on standard output take the escape sequences
/// written to it, which a console does only when it is told to. What is no console is left as it
/// is.
pub fn quiet() -> Quiet {
    let edits = ENABLE_ECHO_INPUT
        | ENABLE_LINE_INPUT
        | ENABLE_PROCESSED_INPUT
        | ENABLE_VIRTUAL_TERMINAL_INPUT;
    let sequences = ENABLE_PROCESSED_OUTPUT | ENABLE_VIRTUAL_TERMINAL_PROCESSING;
    Quiet {
        input: changed(STD_INPUT_HANDLE, |mode| mode & !edits),
        output: changed(STD_OUTPUT_HANDLE, |mode| mode | sequences),
    }
}

/// Sets the mode of the console `which` to what `to` makes of it. The console and the mode it had.
fn changed(
    which: STD_HANDLE,
    to: impl Fn(CONSOLE_MODE) -> CONSOLE_MODE,
) -> Option<(HANDLE, CONSOLE_MODE)> {
    let mut was = CONSOLE_MODE::default();
    // SAFETY: reads and sets the mode of a handle of this process's own, which it never closes.
    // Neither works on one that is no console.
    unsafe {
        let console = GetStdHandle(which).ok()?;
        GetConsoleMode(console, &mut was).ok()?;
        SetConsoleMode(console, to(was)).ok()?;
        Some((console, was))
    }
}

impl Drop for Quiet {
    /// Puts the console back, and drops what was written to it and not read: an order of the
    /// app's that came as the bridge ended is nothing for the shell after it to read.
    fn drop(&mut self) {
        // SAFETY: the handles are this process's own standard ones, and the modes theirs.
        unsafe {
            if let Some((console, was)) = self.input {
                let _ = FlushConsoleInputBuffer(console);
                let _ = SetConsoleMode(console, was);
            }
            if let Some((console, was)) = self.output {
                let _ = SetConsoleMode(console, was);
            }
        }
    }
}

/// What the app writes to the console, as the bridge reads it.
pub fn orders() -> Orders {
    Orders(io::stdin())
}

/// Standard input with every return read as the end of a line. A console says the key that ended
/// one, and may say either.
pub struct Orders(io::Stdin);

impl Read for Orders {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = self.0.read(buffer)?;
        let returns = buffer[..count].iter_mut().filter(|byte| **byte == b'\r');
        returns.for_each(|byte| *byte = b'\n');
        Ok(count)
    }
}
