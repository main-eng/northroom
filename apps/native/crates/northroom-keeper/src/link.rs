//! The app's side of a keeper: starting one, joining one that runs, and what a joined app
//! says and hears (the crate's own page spells the messages).

use crate::order::Order;
pub use crate::said::HEAD_EVERY;
use crate::said::{self, Hello, HELLO_WAIT, KEPT_WAIT, SAY_WAIT};
use crate::wire;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Mutex;

/// A keeper this app has joined.
pub struct Link {
    /// The shell's output to read, first the `kept` bytes, and what is typed to write.
    data: UnixStream,
    control: UnixStream,
    /// What the keeper said that is not yet a whole line.
    heard: Vec<u8>,
    /// The terminal's app side, to resize and to see which program holds it. Never read or
    /// written here: the keeper does that.
    pub terminal: OwnedFd,
    /// The shell's process.
    pub shell: i32,
    /// How many bytes of earlier output `data` starts with.
    pub kept: usize,
    /// How many bytes the shell had written in all when those were taken.
    pub end: u64,
}

/// How a kept session stopped.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    /// Its shell ended.
    Exited(ExitStatus),
    /// Its keeper is gone, or another app took this one's place.
    Lost,
}

/// Starts a keeper for `order` with the program at `keeper`, and returns once it listens.
pub fn start(keeper: &Path, order: &Order) -> io::Result<()> {
    let ran = Command::new(keeper)
        .args(order.arguments())
        .env_clear()
        .stdin(Stdio::null())
        .output()?;
    if ran.status.success() {
        return Ok(());
    }
    Err(io::Error::other(
        String::from_utf8_lossy(&ran.stderr).trim().to_owned(),
    ))
}

/// Whether a socket at `socket` can be listened at and joined: its path is short enough.
pub fn reachable(socket: &Path) -> bool {
    socket.as_os_str().len() <= crate::MOST_PATH_BYTES
}

/// Joins the keeper listening at `socket`. An error when none does.
pub fn join(socket: &Path) -> io::Result<Link> {
    let control = connect(socket, said::CONTROL)?;
    control.set_read_timeout(Some(HELLO_WAIT))?;
    let (hello, heard, terminal) = hear_hello(&control)?;
    control.set_read_timeout(None)?;
    control.set_write_timeout(Some(SAY_WAIT))?;
    let data = connect(socket, said::DATA)?;
    Ok(Link {
        data,
        control,
        heard,
        terminal,
        shell: hello.shell,
        kept: hello.kept,
        end: hello.end,
    })
}

fn connect(socket: &Path, role: u8) -> io::Result<UnixStream> {
    let mut stream = UnixStream::connect(socket)?;
    stream.write_all(&[role])?;
    Ok(stream)
}

/// The keeper's greeting, what it said after it, and the terminal that came with it.
fn hear_hello(control: &UnixStream) -> io::Result<(Hello, Vec<u8>, OwnedFd)> {
    let unlike = || io::Error::other("the keeper's greeting was not one");
    let mut heard = Vec::new();
    let mut terminal = None;
    let mut buffer = [0u8; 256];
    loop {
        let (count, came) = wire::receive_with(control, &mut buffer)?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        terminal = terminal.or(came);
        heard.extend_from_slice(&buffer[..count]);
        if let Some(line) = said::take_line(&mut heard) {
            let hello = Hello::read(&line).ok_or_else(unlike)?;
            return Ok((hello, heard, terminal.ok_or_else(unlike)?));
        }
    }
}

impl Link {
    /// Has what the keeper kept come as what its shell writes now, for the app that just started
    /// it: a program may already have asked the terminal something, and nobody answered yet.
    pub fn from_the_start(mut self) -> Self {
        self.end -= self.kept as u64;
        self.kept = 0;
        self
    }

    /// Reads the output the keeper kept, all `kept` bytes of it, and leaves the data connection
    /// ready to be polled: reads and writes on it return at once from then on.
    pub fn take_kept(&mut self) -> io::Result<Vec<u8>> {
        let mut kept = vec![0u8; self.kept];
        self.data.set_read_timeout(Some(KEPT_WAIT))?;
        self.data.read_exact(&mut kept)?;
        self.data.set_read_timeout(None)?;
        self.data.set_nonblocking(true)?;
        Ok(kept)
    }

    /// Both connections, to poll: data, which is the shell's output to read and what is typed to
    /// write, then control.
    pub fn connections(&self) -> (&UnixStream, &UnixStream) {
        (&self.data, &self.control)
    }

    /// What this app says to the keeper, for any thread to use.
    pub fn says(&self) -> io::Result<Says> {
        Ok(Says(Mutex::new(self.control.try_clone()?)))
    }

    /// Whether the session stopped, read without waiting. Call when the control connection
    /// has something to read.
    pub fn ended(&mut self) -> Option<Ended> {
        let mut buffer = [0u8; 256];
        loop {
            // SAFETY: reads into `buffer`, no further than its length, without waiting.
            let read = unsafe {
                libc::recv(
                    self.control.as_raw_fd(),
                    buffer.as_mut_ptr().cast(),
                    buffer.len(),
                    libc::MSG_DONTWAIT,
                )
            };
            match usize::try_from(read) {
                // The keeper says how its shell ended, then closes.
                Ok(0) => return self.read_ended(&io::ErrorKind::UnexpectedEof.into()),
                Ok(count) => self.heard.extend_from_slice(&buffer[..count]),
                Err(_) => return self.read_ended(&io::Error::last_os_error()),
            }
        }
    }

    /// What the lines heard so far say of the session's end, once a read found no more.
    fn read_ended(&mut self, stopped: &io::Error) -> Option<Ended> {
        while let Some(line) = said::take_line(&mut self.heard) {
            if let Some(status) = said::read_exit(&line) {
                return Some(Ended::Exited(ExitStatus::from_raw(status)));
            }
        }
        let waits = matches!(
            stopped.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
        );
        (!waits).then_some(Ended::Lost)
    }
}

/// What a joined app says to its keeper. Each saying is written whole, whichever thread says
/// it.
pub struct Says(Mutex<UnixStream>);

impl Says {
    fn say(&self, line: &str, bytes: &[u8]) -> io::Result<()> {
        let mut control = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        control.write_all(line.as_bytes())?;
        control.write_all(bytes)
    }

    /// Has `bytes` stand in for everything the shell wrote before byte `at`, counted from the
    /// shell's first: what an app that joins later is shown first.
    pub fn head(&self, at: u64, bytes: &[u8]) -> io::Result<()> {
        self.say(&format!("head {at} {}\n", bytes.len()), bytes)
    }

    /// Ends the shell, as closing its terminal does.
    pub fn end(&self) -> io::Result<()> {
        self.say("end\n", &[])
    }
}

/// Tells the terminal whose app side is `terminal` its size, in cells and each cell's pixels,
/// which the program holding it then hears of.
pub fn fit(terminal: RawFd, columns: u16, lines: u16, cell: (u16, u16)) {
    let size = libc::winsize {
        ws_row: lines,
        ws_col: columns,
        ws_xpixel: columns.saturating_mul(cell.0),
        ws_ypixel: lines.saturating_mul(cell.1),
    };
    // SAFETY: sets the size of a terminal the caller holds open, from a value alive for the
    // call.
    unsafe { libc::ioctl(terminal, libc::TIOCSWINSZ as _, &size) };
}

/// The size of the terminal whose app side is `terminal`, as columns and lines. `None` when it
/// can't be read or has none.
pub fn size(terminal: RawFd) -> Option<(u16, u16)> {
    // SAFETY: an all-zero size is a valid value for the call to overwrite.
    let mut size: libc::winsize = unsafe { std::mem::zeroed() };
    // SAFETY: reads the size of a terminal the caller holds open into `size`.
    let read = unsafe { libc::ioctl(terminal, libc::TIOCGWINSZ as _, &mut size) } == 0;
    (read && size.ws_col > 0 && size.ws_row > 0).then_some((size.ws_col, size.ws_row))
}
