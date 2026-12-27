//! A session's process when a keeper holds its shell (ADR-0017): the keeper reads and writes
//! the shell's terminal, and the emulator here reads and writes the keeper's data connection
//! in its place. The terminal itself came with the link, so its size is set and its foreground
//! program seen as for a shell this app runs. On Windows it can't: the keeper is told the size,
//! and the foreground is known by the shell's process.
//!
//! The app also writes the keeper a head now and then (`Side::head`): the emulator's state as
//! bytes (`replay`), which the keeper gives the next app to join instead of everything the
//! shell ever wrote.

use super::super::launch::Launch;
use super::super::{Keep, TextArea};
use alacritty_terminal::event::WindowSize;
use alacritty_terminal::tty::ChildEvent;
use northroom_keeper::link::{self, Ended, Link, Says};
use northroom_keeper::order::Order;
use polling::{Event, PollMode, Poller};
use std::io::{self, Read, Write};
#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
#[cfg(windows)]
use std::os::windows::process::ExitStatusExt;
use std::process::ExitStatus;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// The keys the emulator's reader knows its process's events by (`tty::PTY_READ_WRITE_TOKEN`
/// and `tty::PTY_CHILD_EVENT_TOKEN`, which the library keeps to itself).
const READ_WRITE_KEY: usize = if cfg!(windows) { 2 } else { 0 };
const ENDED_KEY: usize = 1;

/// How a shell ends whose terminal closes: by a hangup.
#[cfg(unix)]
const CLOSED_ON: i32 = libc::SIGHUP;
/// How a shell ends whose console closes (`STATUS_CONTROL_C_EXIT`).
#[cfg(windows)]
const CLOSED_ON: u32 = 0xC000_013A;

/// What the app says to a session's keeper, and where in the shell's output the app has read
/// to.
pub(in crate::terminal) struct Side {
    says: Says,
    /// How many bytes the shell had written when this app joined.
    joined_at: u64,
    /// How many more this app has read since.
    read: AtomicU64,
    /// The byte the keeper's head stands in up to.
    head_at: AtomicU64,
}

impl Side {
    fn read_to(&self) -> u64 {
        self.joined_at + self.read.load(Ordering::Acquire)
    }

    /// Whether the shell has written enough since the last head for the keeper to need another.
    pub(in crate::terminal) fn head_is_due(&self) -> bool {
        self.read_to() - self.head_at.load(Ordering::Acquire) >= link::HEAD_EVERY
    }

    /// Where this app has read to, as the byte the next head stands in up to. Call with the
    /// reader held still, so the emulator shows exactly what was read up to here.
    pub(in crate::terminal) fn mark(&self) -> u64 {
        let at = self.read_to();
        self.head_at.store(at, Ordering::Release);
        at
    }

    /// Writes the keeper `bytes` as its head: the session as the emulator showed it when
    /// `at` was marked.
    pub(in crate::terminal) fn head(&self, at: u64, bytes: &[u8]) {
        if let Err(error) = self.says.head(at, bytes) {
            eprintln!("terminal\tthe keeper was not given the screen: {error}");
        }
    }

    /// Ends the session's shell.
    pub(in crate::terminal) fn end(&self) {
        if let Err(error) = self.says.end() {
            eprintln!("terminal\tthe keeper was not told to end its shell: {error}");
        }
    }
}

/// The keeper's connections as the emulator's process.
pub(super) struct Kept {
    link: Link,
    side: Arc<Side>,
}

/// The order that has a keeper run `launch` on a terminal `area` large, listening at `keep`'s
/// socket.
fn order(keep: &Keep, launch: &Launch, area: TextArea) -> Order {
    Order {
        socket: keep.socket.clone(),
        columns: u16::try_from(area.grid.columns).unwrap_or(u16::MAX),
        lines: u16::try_from(area.grid.lines).unwrap_or(u16::MAX),
        folder: launch.cwd.clone(),
        program: super::program_of(launch)
            .into_iter()
            .map(Into::into)
            .collect(),
    }
}

/// Starts a keeper running `launch` and joins it, trying twice: a session whose keeper is not
/// joined runs `launch` a second time, under this app.
pub(super) fn start(keep: &Keep, launch: &Launch, area: TextArea) -> io::Result<Link> {
    let order = order(keep, launch, area);
    #[cfg(unix)]
    link::start(&keep.program, &order)?;
    #[cfg(windows)]
    link::start(&keep.program, &order, &launch.env)?;
    let joined = link::join(&keep.socket).or_else(|_| link::join(&keep.socket))?;
    Ok(joined.from_the_start())
}

impl Kept {
    pub(super) fn of(link: Link) -> io::Result<Self> {
        let side = Arc::new(Side {
            says: link.says()?,
            joined_at: link.end,
            read: AtomicU64::new(0),
            // What the keeper gave this app is all it holds: nothing is due yet.
            head_at: AtomicU64::new(link.end),
        });
        Ok(Self { link, side })
    }

    pub(super) fn side(&self) -> Arc<Side> {
        Arc::clone(&self.side)
    }

    /// The shell's process.
    pub(super) fn shell(&self) -> i32 {
        self.link.shell
    }

    /// What the terminal's foreground is asked by.
    pub(super) fn terminal(&self) -> super::AppSide {
        #[cfg(unix)]
        return std::os::fd::AsRawFd::as_raw_fd(&self.link.terminal);
        #[cfg(windows)]
        self.shell()
    }

    /// The terminal's size as the shell's program knows it.
    pub(super) fn grid(&self) -> Option<super::super::cells::GridSize> {
        #[cfg(unix)]
        let size = link::size(self.terminal());
        #[cfg(windows)]
        let size = self.link.size;
        let (columns, lines) = size?;
        Some(super::super::cells::GridSize {
            columns: usize::from(columns),
            lines: usize::from(lines),
        })
    }

    /// The output the keeper kept from before this app joined.
    pub(super) fn take_kept(&mut self) -> io::Result<Vec<u8>> {
        self.link.take_kept()
    }

    /// Reads the shell's output, counting it. Call with the session's followers held, as
    /// `Side::head` is.
    pub(super) fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let (mut data, _) = self.link.connections();
        let count = data.read(buffer)?;
        self.side.read.fetch_add(count as u64, Ordering::AcqRel);
        Ok(count)
    }

    pub(super) fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let (mut data, _) = self.link.connections();
        data.write(bytes)
    }

    /// # Safety
    ///
    /// The connections must outlive their registration in `poller`.
    pub(super) unsafe fn register(
        &mut self,
        poller: &Arc<Poller>,
        mut interest: Event,
        mode: PollMode,
    ) -> io::Result<()> {
        let (data, control) = self.link.connections();
        interest.key = READ_WRITE_KEY;
        // SAFETY: the caller keeps both connections alive while they are registered.
        unsafe {
            poller.add_with_mode(data, interest, mode)?;
            poller.add_with_mode(control, Event::readable(ENDED_KEY), PollMode::Level)
        }
    }

    pub(super) fn reregister(
        &mut self,
        poller: &Arc<Poller>,
        mut interest: Event,
        mode: PollMode,
    ) -> io::Result<()> {
        let (data, control) = self.link.connections();
        interest.key = READ_WRITE_KEY;
        poller.modify_with_mode(data, interest, mode)?;
        poller.modify_with_mode(control, Event::readable(ENDED_KEY), PollMode::Level)
    }

    pub(super) fn deregister(&mut self, poller: &Arc<Poller>) -> io::Result<()> {
        let (data, control) = self.link.connections();
        poller.delete(data)?;
        poller.delete(control)
    }

    /// Whether the session stopped. A keeper that is gone, or that another app took, counts
    /// as a shell its terminal closed on.
    pub(super) fn next_child_event(&mut self) -> Option<ChildEvent> {
        let status = match self.link.ended()? {
            Ended::Exited(status) => status,
            Ended::Lost => ExitStatus::from_raw(CLOSED_ON),
        };
        Some(ChildEvent::Exited(Some(status)))
    }

    #[cfg(windows)]
    pub(super) fn on_resize(&mut self, size: WindowSize) {
        if let Err(error) = self.side.says.size(size.num_cols, size.num_lines) {
            eprintln!("terminal\tthe keeper was not told the terminal's size: {error}");
        }
    }

    #[cfg(unix)]
    pub(super) fn on_resize(&mut self, size: WindowSize) {
        link::fit(
            self.terminal(),
            size.num_cols,
            size.num_lines,
            (size.cell_width, size.cell_height),
        );
    }
}
