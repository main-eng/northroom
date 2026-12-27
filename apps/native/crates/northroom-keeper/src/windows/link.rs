//! The app's side of a keeper on Windows: starting one, joining one that runs, and what a joined
//! app says and hears (the crate's own page spells the messages).

use super::process::{environment_with, is_raised, Process, Starts};
use super::socket::{self, Stream};
use crate::order::Order;
pub use crate::said::HEAD_EVERY;
use crate::said::{self, Hello, HELLO_WAIT, KEPT_WAIT, SAY_WAIT};
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::os::windows::process::ExitStatusExt;
use std::path::Path;
use std::process::ExitStatus;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::ERROR_ACCESS_DENIED;
use windows::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, DETACHED_PROCESS};

/// How long a keeper has to listen once it is started.
const START_WAIT: Duration = Duration::from_secs(20);
const LOOKED_EVERY: Duration = Duration::from_millis(5);
/// How long the keeper's last words are waited for once some are there.
const LAST_WORDS: Duration = Duration::from_millis(100);

/// A keeper this app has joined.
pub struct Link {
    /// The shell's output to read, first the `kept` bytes, and what is typed to write.
    data: Stream,
    control: Stream,
    /// What the keeper said that is not yet a whole line.
    heard: Vec<u8>,
    /// The shell's process.
    pub shell: i32,
    /// How many bytes of earlier output `data` starts with.
    pub kept: usize,
    /// How many bytes the shell had written in all when those were taken.
    pub end: u64,
    /// The terminal's size as the shell's program knows it, as columns and lines.
    pub size: Option<(u16, u16)>,
}

/// How a kept session stopped.
#[derive(Debug, PartialEq, Eq)]
pub enum Ended {
    /// Its shell ended.
    Exited(ExitStatus),
    /// Its keeper is gone, or another app took this one's place.
    Lost,
}

/// Starts a keeper for `order` with the program at `keeper`, and returns once it listens. Its
/// shell has this program's environment with `sets` in it.
///
/// None holds the shell of an administrator, which this program's is once the person ran it as
/// one: whatever they run without that could join it and type there.
pub fn start(keeper: &Path, order: &Order, sets: &[(String, String)]) -> io::Result<()> {
    if is_raised()? {
        return Err(io::Error::other(
            "an administrator's session ends with the app",
        ));
    }
    if socket::connect(&order.socket).is_ok() {
        return Err(io::Error::other("a keeper already holds this session"));
    }
    let mut program = vec![keeper.as_os_str().to_owned()];
    program.extend(order.arguments());
    let own = std::env::current_dir().unwrap_or_default();
    let starts = |flags| {
        Process::start(Starts {
            program: &program,
            // Not the session's: a folder a program is in can't be renamed.
            folder: keeper.parent().unwrap_or(&own),
            environment: Some(environment_with(sets)),
            flags,
            console: None,
        })
    };
    // What started the app may have what it starts end together, and may let nothing out of that.
    let denied =
        |error: &io::Error| error.raw_os_error() == Some(ERROR_ACCESS_DENIED.0.cast_signed());
    let keeper = match starts(DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB) {
        Err(error) if denied(&error) => starts(DETACHED_PROCESS)?,
        started => started?,
    };
    let since = Instant::now();
    while socket::connect(&order.socket).is_err() {
        if let Some(why) = keeper.ended() {
            return Err(io::Error::from_raw_os_error(why.cast_signed()));
        }
        if since.elapsed() >= START_WAIT {
            keeper.kill();
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(LOOKED_EVERY);
    }
    Ok(())
}

/// Whether a socket at `socket` can be listened at and joined: its path is short enough.
pub fn reachable(socket: &Path) -> bool {
    socket.as_os_str().len() <= crate::MOST_PATH_BYTES
}

/// Joins the keeper listening at `socket`. An error when none does.
pub fn join(socket: &Path) -> io::Result<Link> {
    let control = connect(socket, said::CONTROL)?;
    control.set_read_timeout(Some(HELLO_WAIT))?;
    let (hello, heard) = hear_hello(&control)?;
    control.set_read_timeout(Some(LAST_WORDS))?;
    control.set_write_timeout(Some(SAY_WAIT))?;
    let data = connect(socket, said::DATA)?;
    Ok(Link {
        data,
        control,
        heard,
        shell: hello.shell,
        kept: hello.kept,
        end: hello.end,
        size: hello.size,
    })
}

fn connect(socket: &Path, role: u8) -> io::Result<Stream> {
    let stream = socket::connect(socket)?;
    (&*stream).write_all(&[role])?;
    Ok(stream)
}

/// The keeper's greeting, and what it said after it.
fn hear_hello(mut control: &TcpStream) -> io::Result<(Hello, Vec<u8>)> {
    let mut heard = Vec::new();
    let mut buffer = [0u8; 256];
    loop {
        let count = control.read(&mut buffer)?;
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        heard.extend_from_slice(&buffer[..count]);
        if let Some(line) = said::take_line(&mut heard) {
            let hello = Hello::read(&line);
            let hello = hello.ok_or_else(|| io::Error::other("the keeper's greeting was not one"));
            return Ok((hello?, heard));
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
        (&*self.data).read_exact(&mut kept)?;
        self.data.set_read_timeout(None)?;
        self.data.set_nonblocking(true)?;
        Ok(kept)
    }

    /// Both connections, to poll: data, which is the shell's output to read and what is typed to
    /// write, then control.
    pub fn connections(&self) -> (&TcpStream, &TcpStream) {
        (&self.data, &self.control)
    }

    /// What this app says to the keeper, for any thread to use.
    pub fn says(&self) -> io::Result<Says> {
        Ok(Says(Mutex::new(Arc::clone(&self.control))))
    }

    /// Whether the session stopped. Call when the control connection has something to read: a
    /// keeper says one thing there after its greeting, how its shell ended.
    pub fn ended(&mut self) -> Option<Ended> {
        let mut buffer = [0u8; 256];
        loop {
            while let Some(line) = said::take_line(&mut self.heard) {
                if let Some(status) = said::read_exit(&line) {
                    return Some(Ended::Exited(ExitStatus::from_raw(status)));
                }
            }
            match (&*self.control).read(&mut buffer) {
                Ok(0) => return Some(Ended::Lost),
                Ok(count) => self.heard.extend_from_slice(&buffer[..count]),
                Err(error) => {
                    let waits = matches!(
                        error.kind(),
                        io::ErrorKind::WouldBlock
                            | io::ErrorKind::TimedOut
                            | io::ErrorKind::Interrupted
                    );
                    return (!waits).then_some(Ended::Lost);
                }
            }
        }
    }
}

/// What a joined app says to its keeper. Each saying is written whole, whichever thread says
/// it.
pub struct Says(Mutex<Stream>);

impl Says {
    fn say(&self, line: &str, bytes: &[u8]) -> io::Result<()> {
        let control = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut control: &TcpStream = &control;
        control.write_all(line.as_bytes())?;
        control.write_all(bytes)
    }

    /// Has `bytes` stand in for everything the shell wrote before byte `at`, counted from the
    /// shell's first: what an app that joins later is shown first.
    pub fn head(&self, at: u64, bytes: &[u8]) -> io::Result<()> {
        self.say(&format!("head {at} {}\n", bytes.len()), bytes)
    }

    /// Sets the terminal's size, in cells, which the program in it then hears of.
    pub fn size(&self, columns: u16, lines: u16) -> io::Result<()> {
        self.say(&format!("size {columns} {lines}\n"), &[])
    }

    /// Ends the shell, as closing its terminal does.
    pub fn end(&self) -> io::Result<()> {
        self.say("end\n", &[])
    }
}
