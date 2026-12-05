//! The keeper's own side: it opens a terminal, starts the shell on it, and from then on passes
//! bytes between the two and whichever app has joined, until the shell ends.
//!
//! It runs on one thread and never waits on anyone but in `poll`: a joined app that stops
//! reading is let go, not waited for, so the shell is never held up by the app.

use crate::kept::Kept;
use crate::wire;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitCode, ExitStatus, Stdio};
use std::sync::atomic::{AtomicI32, Ordering};
use std::time::{Duration, Instant};

/// The most typed input held for a shell that is not reading; past it the app is not read.
const TYPED_MOST: usize = 1024 * 1024;
/// The most output held for a joined app that is not reading; past it the app is let go.
const OWED_MOST: usize = 64 * 1024 * 1024;
/// The longest head an app may write. A longer one is not an app's.
const HEAD_MOST: usize = 64 * 1024 * 1024;
/// How long a new connection has to say which it is.
const ROLE_WAIT: Duration = Duration::from_millis(500);
/// How long a shell told to end has before it is killed.
const END_WAIT: Duration = Duration::from_secs(3);
/// How long the app has to take the shell's last output and its exit.
const FAREWELL_WAIT: Duration = Duration::from_secs(2);
/// The most output read in one turn, so a shell writing without pause never keeps the app's
/// typing waiting.
const READS_A_TURN: usize = 16;

/// What a keeper is started with: where it listens and what it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Order {
    pub socket: PathBuf,
    /// The terminal's first size.
    pub columns: u16,
    pub lines: u16,
    /// The folder the program starts in.
    pub folder: PathBuf,
    /// The program and its arguments.
    pub program: Vec<OsString>,
}

impl Order {
    /// The order `arguments` spell: the socket, the columns, the lines, the folder, then the
    /// program and its arguments.
    pub fn read(mut arguments: impl Iterator<Item = OsString>) -> Option<Self> {
        let socket = PathBuf::from(arguments.next()?);
        let columns = arguments.next()?.to_str()?.parse().ok()?;
        let lines = arguments.next()?.to_str()?.parse().ok()?;
        let folder = PathBuf::from(arguments.next()?);
        let program: Vec<OsString> = arguments.collect();
        (!program.is_empty()).then_some(Self {
            socket,
            columns,
            lines,
            folder,
            program,
        })
    }

    /// The arguments `read` takes back.
    pub fn arguments(&self) -> Vec<OsString> {
        let mut arguments = vec![
            self.socket.clone().into_os_string(),
            self.columns.to_string().into(),
            self.lines.to_string().into(),
            self.folder.clone().into_os_string(),
        ];
        arguments.extend(self.program.iter().cloned());
        arguments
    }
}

/// Starts a keeper for `order` as a process of its own, in no terminal and no longer a child
/// of whoever asked, and returns once it listens: with success, or with the reason it could
/// not start printed as an error.
pub fn run(order: &Order) -> ExitCode {
    close_strays();
    let Ok((told, tells)) = pipe() else {
        eprintln!("the keeper could not open a pipe");
        return ExitCode::FAILURE;
    };
    // SAFETY: this program has one thread here, so the copy `fork` makes is whole.
    match unsafe { libc::fork() } {
        -1 => {
            eprintln!("the keeper could not fork: {}", io::Error::last_os_error());
            ExitCode::FAILURE
        }
        0 => {
            drop(told);
            keep(order, File::from(tells))
        }
        _ => {
            drop(tells);
            report(File::from(told))
        }
    }
}

/// The most descriptors looked at for strays.
const STRAYS_MOST: libc::c_int = 65_536;

/// Closes every descriptor this process was started with beyond its input and output. A
/// program that starts another from one thread while a second thread opens a file can pass
/// that file on without meaning to, and a keeper would then hold it open for as long as its
/// shell runs: a pipe so held never ends for whoever reads it.
fn close_strays() {
    // SAFETY: asks how many descriptors a process may have open.
    let most = unsafe { libc::sysconf(libc::_SC_OPEN_MAX) };
    let most = libc::c_int::try_from(most).map_or(STRAYS_MOST, |most| most.min(STRAYS_MOST));
    for descriptor in 3..most {
        // SAFETY: nothing in this process has opened a descriptor yet, so each one closed
        // here came from whoever started it; closing one that is not open does nothing.
        unsafe { libc::close(descriptor) };
    }
}

/// What the keeper said of its start, as the starting process's own result.
fn report(mut told: File) -> ExitCode {
    let mut said = String::new();
    let _ = told.read_to_string(&mut said);
    if said == "ok" {
        return ExitCode::SUCCESS;
    }
    eprintln!(
        "{}",
        if said.is_empty() {
            "the keeper ended as it started"
        } else {
            &said
        }
    );
    ExitCode::FAILURE
}

/// The keeper proper: opens everything, says how that went through `tells`, and serves until
/// the shell ends.
fn keep(order: &Order, mut tells: File) -> ExitCode {
    // SAFETY: makes this process the leader of a new session with no terminal, so nothing
    // that happens to the starting app's session reaches it.
    unsafe { libc::setsid() };
    match Keeper::open(order) {
        Ok(mut keeper) => {
            let _ = tells.write_all(b"ok");
            drop(tells);
            leave_the_terminal();
            keeper.serve();
            ExitCode::SUCCESS
        }
        Err(error) => {
            let _ = write!(tells, "the keeper could not start: {error}");
            ExitCode::FAILURE
        }
    }
}

/// A pipe's two ends, reading then writing, both closed when a program is started.
fn pipe() -> io::Result<(OwnedFd, OwnedFd)> {
    let mut ends: [RawFd; 2] = [0; 2];
    // SAFETY: `ends` has room for the two descriptors the call writes.
    if unsafe { libc::pipe(ends.as_mut_ptr()) } < 0 {
        return Err(io::Error::last_os_error());
    }
    ends.iter().for_each(|end| wire::close_on_start(*end));
    // SAFETY: both descriptors were just opened and belong to nobody else.
    Ok(unsafe { (OwnedFd::from_raw_fd(ends[0]), OwnedFd::from_raw_fd(ends[1])) })
}

/// Points this process's own input and output at nothing, so it holds no terminal or pipe of
/// whoever started it.
fn leave_the_terminal() {
    let Ok(nothing) = File::options().read(true).write(true).open("/dev/null") else {
        return;
    };
    for standard in 0..=2 {
        // SAFETY: both descriptors are open; the call only makes one a copy of the other.
        unsafe { libc::dup2(nothing.as_raw_fd(), standard) };
    }
}

/// Where the handler for an ended child writes, to wake the keeper's `poll`.
static WAKE: AtomicI32 = AtomicI32::new(-1);

extern "C" fn child_ended(_signal: libc::c_int) {
    let wake = WAKE.load(Ordering::Relaxed);
    if wake >= 0 {
        // SAFETY: `write` may be called from a signal handler; the byte is a constant.
        unsafe { libc::write(wake, [1u8].as_ptr().cast(), 1) };
    }
}

/// Has an ended child wake `poll`: returns the end to poll and read.
fn watch_children() -> io::Result<OwnedFd> {
    let (woken, wakes) = pipe()?;
    wire::set_status(woken.as_raw_fd(), libc::O_NONBLOCK, true)?;
    wire::set_status(wakes.as_raw_fd(), libc::O_NONBLOCK, true)?;
    // The writing end stays open for as long as the process lives.
    WAKE.store(
        std::os::fd::IntoRawFd::into_raw_fd(wakes),
        Ordering::Relaxed,
    );
    // SAFETY: an all-zero action is valid; the handler only calls `write`.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = child_ended as extern "C" fn(libc::c_int) as usize;
        action.sa_flags = libc::SA_RESTART | libc::SA_NOCLDSTOP;
        if libc::sigaction(libc::SIGCHLD, &action, std::ptr::null_mut()) < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(woken)
}

/// Listens at `socket`, which only the person can open. A socket file nobody listens at, left
/// by a keeper that was killed, is replaced.
fn listen(socket: &Path) -> io::Result<UnixListener> {
    if UnixStream::connect(socket).is_ok() {
        return Err(io::Error::other("a keeper already holds this session"));
    }
    let _ = std::fs::remove_file(socket);
    if let Some(folder) = socket.parent() {
        std::fs::create_dir_all(folder)?;
        std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    }
    let listener = UnixListener::bind(socket)?;
    std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))?;
    listener.set_nonblocking(true)?;
    Ok(listener)
}

/// Opens a terminal `columns` by `lines`: the side the keeper reads and writes, and the side
/// the shell runs on.
fn open_terminal(columns: u16, lines: u16) -> io::Result<(File, OwnedFd)> {
    let mut size = libc::winsize {
        ws_row: lines,
        ws_col: columns,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let (mut ours, mut theirs): (RawFd, RawFd) = (0, 0);
    // SAFETY: the call writes the two descriptors and reads `size`; the name and the settings
    // are left to the system.
    let opened = unsafe {
        libc::openpty(
            &mut ours,
            &mut theirs,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            &raw mut size,
        )
    };
    if opened < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: both descriptors were just opened and belong to nobody else.
    let (ours, theirs) = unsafe { (OwnedFd::from_raw_fd(ours), OwnedFd::from_raw_fd(theirs)) };
    wire::close_on_start(ours.as_raw_fd());
    wire::close_on_start(theirs.as_raw_fd());
    wire::set_status(ours.as_raw_fd(), libc::O_NONBLOCK, true)?;
    read_as_utf8(ours.as_raw_fd());
    Ok((File::from(ours), theirs))
}

/// Tells the terminal its input is UTF-8, so erasing a character at a plain prompt erases all
/// of its bytes.
fn read_as_utf8(terminal: RawFd) {
    // SAFETY: an all-zero termios is a valid value for the call to overwrite, and both calls
    // act on a descriptor the caller holds open.
    unsafe {
        let mut settings: libc::termios = std::mem::zeroed();
        if libc::tcgetattr(terminal, &mut settings) == 0 {
            settings.c_iflag |= libc::IUTF8;
            libc::tcsetattr(terminal, libc::TCSANOW, &settings);
        }
    }
}

/// In the new process, before the program starts: a session of its own with the terminal as
/// its controlling one, and every signal as a program expects to find it.
fn take_the_terminal() -> io::Result<()> {
    // SAFETY: only calls that are safe between `fork` and `exec`. Descriptor 0 is the
    // terminal's shell side by now.
    unsafe {
        if libc::setsid() < 0 || libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
            return Err(io::Error::last_os_error());
        }
        for signal in [
            libc::SIGHUP,
            libc::SIGPIPE,
            libc::SIGCHLD,
            libc::SIGINT,
            libc::SIGQUIT,
            libc::SIGTERM,
            libc::SIGALRM,
        ] {
            libc::signal(signal, libc::SIG_DFL);
        }
    }
    Ok(())
}

/// Starts `order`'s program on the terminal whose shell side is `terminal`.
fn start_shell(order: &Order, terminal: OwnedFd) -> io::Result<Child> {
    let (program, arguments) = order
        .program
        .split_first()
        .ok_or_else(|| io::Error::other("no program was named"))?;
    let mut command = Command::new(program);
    command
        .args(arguments)
        .current_dir(&order.folder)
        .stdin(Stdio::from(terminal.try_clone()?))
        .stdout(Stdio::from(terminal.try_clone()?))
        .stderr(Stdio::from(terminal));
    // SAFETY: `take_the_terminal` makes only calls that are safe between `fork` and `exec`.
    unsafe { command.pre_exec(take_the_terminal) };
    command.spawn()
}

/// Tells every process in `group` its terminal is gone, as the system does when a terminal
/// closes, and wakes any that are stopped so they hear it.
fn hang_up(group: libc::pid_t) {
    if group > 1 {
        // SAFETY: signals a process group by its number; nothing is read or written here.
        unsafe {
            libc::kill(-group, libc::SIGHUP);
            libc::kill(-group, libc::SIGCONT);
        }
    }
}

fn would_block(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

/// What one app told the keeper on its control connection.
#[derive(Debug, PartialEq, Eq)]
enum Said {
    Head {
        at: u64,
        bytes: Vec<u8>,
    },
    End,
    /// Something no app says, which ends its connection.
    Nonsense,
}

/// The app that has joined.
struct Client {
    control: UnixStream,
    /// What it has said that is not yet a whole saying.
    heard: Vec<u8>,
    /// Its data connection, once it has made it.
    data: Option<UnixStream>,
    /// Output it has not been sent yet.
    owed: VecDeque<u8>,
}

impl Client {
    /// Reads what the app has said so far. False once its connection has closed.
    fn listen(&mut self) -> bool {
        let mut buffer = [0u8; 16 * 1024];
        loop {
            match self.control.read(&mut buffer) {
                Ok(0) => return false,
                Ok(count) => self.heard.extend_from_slice(&buffer[..count]),
                Err(error) => return would_block(&error),
            }
        }
    }

    /// Takes the next whole saying out of what was heard, skipping lines that say nothing
    /// known. `None` until one is whole.
    fn said(&mut self) -> Option<Said> {
        loop {
            let end = self.heard.iter().position(|byte| *byte == b'\n')?;
            let Some((at, length)) = read_head(&self.heard[..end]) else {
                let line: Vec<u8> = self.heard.drain(..=end).collect();
                if line == b"end\n" {
                    return Some(Said::End);
                }
                continue;
            };
            if length > HEAD_MOST {
                return Some(Said::Nonsense);
            }
            let whole = end + 1 + length;
            if self.heard.len() < whole {
                return None;
            }
            let bytes = self.heard[end + 1..whole].to_vec();
            self.heard.drain(..whole);
            return Some(Said::Head { at, bytes });
        }
    }

    /// Sends what it is owed, as much as it takes now. False once it can't be sent to.
    fn send(&mut self) -> bool {
        let Some(mut data) = self.data.as_ref() else {
            return true;
        };
        while !self.owed.is_empty() {
            match data.write(self.owed.as_slices().0) {
                Ok(0) => return false,
                Ok(sent) => {
                    self.owed.drain(..sent);
                }
                Err(error) => return would_block(&error),
            }
        }
        true
    }

    /// Gives the app the shell's last output and how it ended, waiting no longer than
    /// `FAREWELL_WAIT` for it to take them.
    fn farewell(mut self, status: ExitStatus) {
        if let Some(mut data) = self.data.as_ref() {
            let _ = data.set_nonblocking(false);
            let _ = data.set_write_timeout(Some(FAREWELL_WAIT));
            let (first, rest) = self.owed.as_slices();
            let _ = data.write_all(first).and_then(|()| data.write_all(rest));
        }
        let _ = self.control.set_nonblocking(false);
        let _ = self.control.set_write_timeout(Some(FAREWELL_WAIT));
        let _ = writeln!(self.control, "exit {}", status.into_raw());
    }
}

/// The byte a head stands in up to and its length, if `line` is `head <at> <length>`.
fn read_head(line: &[u8]) -> Option<(u64, usize)> {
    let words = wire::words(line)?;
    let [said, at, length] = words.as_slice() else {
        return None;
    };
    (*said == "head").then_some(())?;
    Some((at.parse().ok()?, length.parse().ok()?))
}

/// What `poll` found.
#[derive(Default)]
struct Ready {
    joining: bool,
    wrote: bool,
    woken: bool,
    said: bool,
    typed: bool,
}

fn asks(descriptor: RawFd, events: libc::c_short) -> libc::pollfd {
    libc::pollfd {
        fd: descriptor,
        events,
        revents: 0,
    }
}

/// Whether there is something to read, or the other side is gone, which a read then finds.
fn readable(asked: &libc::pollfd) -> bool {
    asked.revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0
}

fn when(wanted: bool, events: libc::c_short) -> libc::c_short {
    if wanted {
        events
    } else {
        0
    }
}

struct Keeper {
    listener: UnixListener,
    socket: PathBuf,
    /// The terminal's keeper side, until the shell is told to end.
    terminal: Option<File>,
    /// The terminal has nothing more to read: its shell side is closed.
    silent: bool,
    shell: Child,
    woken: File,
    kept: Kept,
    /// Typed input the shell has not taken yet.
    typed: VecDeque<u8>,
    client: Option<Client>,
    /// When a shell told to end is killed.
    ending: Option<Instant>,
}

impl Keeper {
    fn open(order: &Order) -> io::Result<Self> {
        // SAFETY: both only change how this process takes a signal. A closed terminal or a
        // closed connection is found by the read or write that meets it.
        unsafe {
            libc::signal(libc::SIGHUP, libc::SIG_IGN);
            libc::signal(libc::SIGPIPE, libc::SIG_IGN);
        }
        let listener = listen(&order.socket)?;
        let woken = File::from(watch_children()?);
        let (terminal, shell_side) = open_terminal(order.columns, order.lines)?;
        let shell = start_shell(order, shell_side)?;
        // The keeper holds no folder open, so one can be renamed or its disk taken out.
        let _ = std::env::set_current_dir("/");
        Ok(Self {
            listener,
            socket: order.socket.clone(),
            terminal: Some(terminal),
            silent: false,
            shell,
            woken,
            kept: Kept::default(),
            typed: VecDeque::new(),
            client: None,
            ending: None,
        })
    }

    /// Passes bytes until the shell ends.
    fn serve(&mut self) {
        loop {
            let ready = self.wait();
            self.turn(&ready);
            if let Ok(Some(status)) = self.shell.try_wait() {
                return self.finish(status);
            }
            if self.ending.is_some_and(|by| Instant::now() >= by) {
                return self.kill();
            }
        }
    }

    fn turn(&mut self, ready: &Ready) {
        if ready.woken {
            let mut woken = [0u8; 64];
            let _ = self.woken.read(&mut woken);
        }
        if ready.wrote {
            self.read_output();
        }
        if ready.joining {
            self.accept();
        }
        if ready.said {
            self.hear();
        }
        if ready.typed {
            self.take_typed();
        }
        self.write_typed();
        self.send_owed();
    }

    fn descriptor_of<T: AsRawFd>(of: Option<&T>) -> RawFd {
        of.map_or(-1, AsRawFd::as_raw_fd)
    }

    /// Waits until there is something to do. `poll` passes over a descriptor of -1.
    fn wait(&self) -> Ready {
        let terminal = Self::descriptor_of(self.terminal.as_ref());
        let client = self.client.as_ref();
        let data = client.and_then(|client| client.data.as_ref());
        let owes = client.is_some_and(|client| !client.owed.is_empty());
        let reads = when(!self.silent, libc::POLLIN);
        let mut asked = [
            asks(self.listener.as_raw_fd(), libc::POLLIN),
            asks(
                terminal,
                reads | when(!self.typed.is_empty(), libc::POLLOUT),
            ),
            asks(self.woken.as_raw_fd(), libc::POLLIN),
            asks(
                Self::descriptor_of(client.map(|client| &client.control)),
                libc::POLLIN,
            ),
            asks(
                Self::descriptor_of(data),
                when(self.typed.len() < TYPED_MOST, libc::POLLIN) | when(owes, libc::POLLOUT),
            ),
        ];
        let within = self.ending.map_or(-1, |by| {
            let left = by.saturating_duration_since(Instant::now()).as_millis();
            i32::try_from(left).unwrap_or(i32::MAX)
        });
        // SAFETY: `asked` is an array of that many entries, alive for the call.
        unsafe { libc::poll(asked.as_mut_ptr(), asked.len() as libc::nfds_t, within) };
        Ready {
            joining: readable(&asked[0]),
            wrote: !self.silent && readable(&asked[1]),
            woken: readable(&asked[2]),
            said: readable(&asked[3]),
            typed: asked[4].revents & (libc::POLLIN | libc::POLLHUP | libc::POLLERR) != 0
                && self.typed.len() < TYPED_MOST,
        }
    }

    /// Reads what the shell wrote, keeps it and owes it to the joined app.
    fn read_output(&mut self) {
        let mut buffer = [0u8; 64 * 1024];
        for _ in 0..READS_A_TURN {
            let read = match self.terminal.as_ref() {
                Some(mut terminal) => terminal.read(&mut buffer),
                None => return,
            };
            match read {
                Ok(count) if count > 0 => self.wrote(&buffer[..count]),
                Err(error) if would_block(&error) => return,
                // Nothing is left to read once the shell side is closed.
                Ok(_) | Err(_) => {
                    self.silent = true;
                    return;
                }
            }
        }
    }

    fn wrote(&mut self, bytes: &[u8]) {
        self.kept.wrote(bytes);
        let Some(client) = &mut self.client else {
            return;
        };
        client.owed.extend(bytes);
        if client.owed.len() > OWED_MOST {
            self.client = None;
        }
    }

    /// Takes a new connection and what it says it is.
    fn accept(&mut self) {
        let Ok((joined, _)) = self.listener.accept() else {
            return;
        };
        let _ = joined.set_nonblocking(false);
        let _ = joined.set_read_timeout(Some(ROLE_WAIT));
        let mut role = [0u8; 1];
        if (&joined).read_exact(&mut role).is_err() {
            return;
        }
        let _ = joined.set_read_timeout(None);
        match role[0] {
            wire::CONTROL => self.greet(joined),
            wire::DATA => self.give_data(joined),
            _ => {}
        }
    }

    /// Greets an app's control connection with what it needs to show the session, and has it
    /// take the place of any app joined before.
    fn greet(&mut self, control: UnixStream) {
        let Some(terminal) = self.terminal.as_ref().filter(|_| !self.silent) else {
            return;
        };
        let owed = self.kept.all();
        let hello = format!(
            "hello {} {} {} {}\n",
            crate::VERSION,
            self.shell.id(),
            owed.len(),
            self.kept.end()
        );
        let greeted = wire::send_with(&control, hello.as_bytes(), terminal.as_raw_fd())
            .and_then(|()| control.set_nonblocking(true));
        if greeted.is_ok() {
            self.client = Some(Client {
                control,
                heard: Vec::new(),
                data: None,
                owed,
            });
        }
    }

    fn give_data(&mut self, data: UnixStream) {
        let Some(client) = self.client.as_mut().filter(|client| client.data.is_none()) else {
            return;
        };
        if data.set_nonblocking(true).is_ok() {
            client.data = Some(data);
        }
    }

    /// Hears what the joined app says and does it.
    fn hear(&mut self) {
        let Some(client) = &mut self.client else {
            return;
        };
        if !client.listen() {
            return self.let_go();
        }
        self.obey();
    }

    /// Does everything the joined app has said in full.
    fn obey(&mut self) {
        while let Some(said) = self.client.as_mut().and_then(Client::said) {
            match said {
                Said::Head { at, bytes } => self.kept.head(at, bytes),
                Said::End => self.end(),
                Said::Nonsense => self.client = None,
            }
        }
    }

    /// Lets the joined app go, once its connection has closed or broken. An app may say its
    /// last and close at once, so what it said is still heard and done.
    fn let_go(&mut self) {
        if let Some(client) = &mut self.client {
            client.listen();
        }
        self.obey();
        self.client = None;
    }

    /// Ends the shell as closing its terminal does: whatever holds the terminal and the shell
    /// itself are told it is gone, and it is closed. A shell still running after `END_WAIT` is
    /// killed (`serve`).
    fn end(&mut self) {
        if self.ending.is_some() {
            return;
        }
        self.ending = Some(Instant::now() + END_WAIT);
        if let Some(terminal) = self.terminal.take() {
            // SAFETY: asks which group holds a terminal this process has open.
            hang_up(unsafe { libc::tcgetpgrp(terminal.as_raw_fd()) });
        }
        hang_up(libc::pid_t::try_from(self.shell.id()).unwrap_or_default());
        self.typed.clear();
    }

    /// Takes what the app typed.
    fn take_typed(&mut self) {
        let mut buffer = [0u8; 16 * 1024];
        let read = match self.client.as_ref().and_then(|client| client.data.as_ref()) {
            Some(mut data) => data.read(&mut buffer),
            None => return,
        };
        match read {
            Ok(count) if count > 0 => self.typed.extend(&buffer[..count]),
            Err(error) if would_block(&error) => {}
            // The app closed its connection, or it broke.
            Ok(_) | Err(_) => self.let_go(),
        }
    }

    /// Writes what was typed to the shell, as much as it takes now.
    fn write_typed(&mut self) {
        let Some(mut terminal) = self.terminal.as_ref() else {
            return;
        };
        while !self.typed.is_empty() {
            match terminal.write(self.typed.as_slices().0) {
                Ok(written) if written > 0 => {
                    self.typed.drain(..written);
                }
                Ok(_) | Err(_) => return,
            }
        }
    }

    fn send_owed(&mut self) {
        if self.client.as_mut().is_some_and(|client| !client.send()) {
            self.let_go();
        }
    }

    /// The shell would not end: kills it and everything in its group.
    fn kill(&mut self) {
        if let Ok(group) = libc::pid_t::try_from(self.shell.id()) {
            // SAFETY: signals the shell's own group by its number.
            unsafe { libc::kill(-group, libc::SIGKILL) };
        }
        let status = self
            .shell
            .wait()
            .unwrap_or_else(|_| ExitStatus::from_raw(0));
        self.finish(status);
    }

    /// The shell ended with `status`: the joined app gets its last output and its exit, and
    /// nothing listens at the socket any more.
    fn finish(&mut self, status: ExitStatus) {
        self.read_output();
        if let Some(client) = self.client.take() {
            client.farewell(status);
        }
        let _ = std::fs::remove_file(&self.socket);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_reads_back_from_its_arguments() {
        let order = Order {
            socket: PathBuf::from("/tmp/k/a.sock"),
            columns: 80,
            lines: 24,
            folder: PathBuf::from("/tmp"),
            program: vec!["/bin/sh".into(), "-i".into()],
        };
        assert_eq!(Order::read(order.arguments().into_iter()), Some(order));
        // Without a program there is nothing to keep.
        let short = ["/tmp/a.sock", "80", "24", "/tmp"].map(OsString::from);
        assert_eq!(Order::read(short.into_iter()), None);
    }

    #[test]
    fn a_head_is_read_with_the_bytes_after_its_line() {
        let (control, _other) = UnixStream::pair().expect("pair");
        let mut client = Client {
            control,
            heard: b"what\nhead 7 5\nab".to_vec(),
            data: None,
            owed: VecDeque::new(),
        };
        // An unknown line is skipped; the head waits for all of its bytes.
        assert_eq!(client.said(), None);
        client.heard.extend_from_slice(b"cdeend\n");
        assert_eq!(
            client.said(),
            Some(Said::Head {
                at: 7,
                bytes: b"abcde".to_vec()
            })
        );
        assert_eq!(client.said(), Some(Said::End));
        assert_eq!(client.said(), None);
        client.heard = format!("head 0 {}\n", HEAD_MOST + 1).into_bytes();
        assert_eq!(client.said(), Some(Said::Nonsense));
    }
}
