//! The console a shell runs in, with the keeper at its other side (ConPTY).

use super::process::system_s;
use std::fs::File;
use std::io;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Console::{
    ClosePseudoConsole, CreatePseudoConsole, ResizePseudoConsole, COORD, HPCON,
};
use windows::Win32::System::Pipes::CreatePipe;

/// A console. Dropping it closes it: whatever still runs in it is told, as when its window
/// closes, and ended. The system may wait then until all it wrote is read.
pub(super) struct Console(HPCON);

/// A console with its two pipes: what is typed goes into the first, and what it shows comes out
/// of the second.
pub(super) struct Opened {
    pub console: Console,
    pub typed: File,
    pub shown: File,
}

/// A size as the system takes it, which has room for no more than this and none for nothing.
fn size(columns: u16, lines: u16) -> COORD {
    let fits = |count: u16| i16::try_from(count.max(1)).unwrap_or(i16::MAX);
    COORD {
        X: fits(columns),
        Y: fits(lines),
    }
}

/// A pipe's two ends, reading then writing. Neither is passed on to a program.
fn pipe() -> io::Result<(OwnedHandle, OwnedHandle)> {
    let (mut reads, mut writes) = (HANDLE::default(), HANDLE::default());
    // SAFETY: the call writes the two handles, which are owned here alone.
    unsafe {
        CreatePipe(&mut reads, &mut writes, None, 0).map_err(system_s)?;
        Ok((
            OwnedHandle::from_raw_handle(reads.0),
            OwnedHandle::from_raw_handle(writes.0),
        ))
    }
}

impl Console {
    pub fn open(columns: u16, lines: u16) -> io::Result<Opened> {
        use std::os::windows::io::AsRawHandle;
        let (takes, typed) = pipe()?;
        let (shown, shows) = pipe()?;
        // SAFETY: the console keeps copies of the two ends it is given, so these close as they
        // go out of use here.
        let console = unsafe {
            CreatePseudoConsole(
                size(columns, lines),
                HANDLE(takes.as_raw_handle()),
                HANDLE(shows.as_raw_handle()),
                0,
            )
            .map_err(system_s)?
        };
        Ok(Opened {
            console: Self(console),
            typed: File::from(typed),
            shown: File::from(shown),
        })
    }

    /// The system's own name for it, to start a program in it.
    pub fn handle(&self) -> HPCON {
        self.0
    }

    pub fn fit(&self, columns: u16, lines: u16) {
        // SAFETY: sets the size of a console this holds open.
        unsafe {
            let _ = ResizePseudoConsole(self.0, size(columns, lines));
        }
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        // SAFETY: closes a console this alone holds, once.
        unsafe { ClosePseudoConsole(self.0) };
    }
}
