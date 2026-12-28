//! The keeper's own side on Windows: it opens a console, starts the shell in it, and from then on
//! passes bytes between the two and whichever app has joined, until the shell ends.
//!
//! Each thing that is waited for has a thread. Nothing holds the shell up: what it writes is
//! always read, and an app that stops reading is let go.

use super::console::{Console, Opened};
use super::process::{hears_ctrl_c, Process, Starts};
use super::socket::{self, Stream};
use crate::kept::Kept;
use crate::order::Order;
use crate::said::{self, Hello, Said, END_WAIT, FAREWELL_WAIT, ROLE_WAIT};
use socket2::Socket;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::process::ExitCode;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows::Win32::System::Threading::PROCESS_CREATION_FLAGS;

/// The most output sent to an app at a time.
const PIECE: usize = 64 * 1024;

/// How long after a connection that could not be taken the next is waited for.
const ACCEPT_AGAIN: Duration = Duration::from_millis(100);

/// The app that has joined.
struct Client {
    /// Which it is, counted from the first.
    number: u64,
    control: Stream,
    /// Its data connection, once it has made it.
    data: Option<Stream>,
    /// Output it has not been sent yet.
    owed: VecDeque<u8>,
    /// A piece of it is being sent.
    sending: bool,
    /// Its data connection has closed: it is sent nothing more. What it said on the other as it
    /// left is still heard and done, so it is let go only as that one closes.
    deaf: bool,
}

impl Client {
    /// Closes its connections, which ends the threads that wait on them.
    fn close(&self) {
        for connection in std::iter::once(&self.control).chain(&self.data) {
            let _ = connection.shutdown(Shutdown::Both);
        }
    }
}

struct Held {
    kept: Kept,
    client: Option<Client>,
    /// How many apps have joined.
    joined: u64,
    /// The terminal's size, as columns and lines.
    size: (u16, u16),
    /// The console, until the shell is told to end or has ended.
    console: Option<Console>,
    /// The console has nothing more to say: it is closed, and all it said is read.
    silent: bool,
}

struct Keeper {
    held: Mutex<Held>,
    /// Told of output, of an app joined or gone, and of what was sent.
    changed: Condvar,
    typed: Mutex<File>,
    shell: Process,
}

/// Runs a keeper for `order` until its shell has ended. It listens once it can be joined; one that
/// can't start ends with the system's number for why.
pub fn run(order: &Order) -> ExitCode {
    match Keeper::open(order) {
        Ok((keeper, listener, shown)) => {
            keeper.serve(listener, shown, &order.socket);
            ExitCode::SUCCESS
        }
        Err(error) => std::process::exit(error.raw_os_error().unwrap_or(1)),
    }
}

impl Keeper {
    /// Starts the shell, and listens once it runs: the app that is told so joins at once, and has
    /// a shell of its own run the same command when it can't.
    fn open(order: &Order) -> io::Result<(Arc<Self>, Socket, File)> {
        let listener = socket::take(&order.socket)?;
        let started = Self::start(order).and_then(|(keeper, shown)| {
            if let Err(error) = socket::listen(&listener) {
                keeper.shell.kill();
                return Err(error);
            }
            Ok((keeper, shown))
        });
        let (keeper, shown) = started.inspect_err(|_| {
            let _ = std::fs::remove_file(&order.socket);
        })?;
        Ok((keeper, listener, shown))
    }

    /// The shell in its console, and what it shows.
    fn start(order: &Order) -> io::Result<(Arc<Self>, File)> {
        let Opened {
            console,
            typed,
            shown,
        } = Console::open(order.columns, order.lines)?;
        hears_ctrl_c();
        let shell = Process::start(Starts {
            program: &order.program,
            folder: &order.folder,
            environment: None,
            flags: PROCESS_CREATION_FLAGS::default(),
            console: Some(console.handle()),
        })?;
        let keeper = Self {
            held: Mutex::new(Held {
                kept: Kept::default(),
                client: None,
                joined: 0,
                size: (order.columns, order.lines),
                console: Some(console),
                silent: false,
            }),
            changed: Condvar::new(),
            typed: Mutex::new(typed),
            shell,
        };
        Ok((Arc::new(keeper), shown))
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Passes bytes until the shell ends, and sees the app off.
    fn serve(self: &Arc<Self>, listener: Socket, shown: File, socket: &Path) {
        let keeper = Arc::clone(self);
        std::thread::spawn(move || keeper.read_output(shown));
        let keeper = Arc::clone(self);
        std::thread::spawn(move || {
            loop {
                // One that fails is not the last: with nobody listening, the next app would take the
                // session for gone and start another in its place.
                let Ok(joined) = socket::accept(&listener) else {
                    std::thread::sleep(ACCEPT_AGAIN);
                    continue;
                };
                keeper.meet(joined);
            }
        });
        let status = self.shell.wait();
        // Nothing is joined from here on.
        self.close_console();
        let _ = std::fs::remove_file(socket);
        self.wait_for(FAREWELL_WAIT, |held| held.silent);
        self.farewell(status);
    }

    /// Waits until what is held is as `there` has it, and no longer than `most`.
    fn wait_for(&self, most: Duration, there: impl Fn(&Held) -> bool) {
        let until = Instant::now() + most;
        let mut held = self.held();
        while !there(&held) {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            let waited = self.changed.wait_timeout(held, left);
            held = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    /// Closes the console, on a thread of its own: the system may wait until all is read.
    fn close_console(&self) {
        if let Some(console) = self.held().console.take() {
            std::thread::spawn(move || drop(console));
        }
    }

    /// Reads what the shell writes, keeps it and owes it to the joined app.
    fn read_output(&self, mut shown: File) {
        let mut buffer = vec![0u8; PIECE];
        while let Ok(count @ 1..) = shown.read(&mut buffer) {
            let bytes = &buffer[..count];
            let mut held = self.held();
            held.kept.wrote(bytes);
            let owes = held.client.as_mut().filter(|client| !client.deaf);
            if owes.is_some_and(|client| !said::owe(&mut client.owed, bytes)) {
                held.let_go();
            }
            self.changed.notify_all();
        }
        self.held().silent = true;
        self.changed.notify_all();
    }

    /// Takes a new connection and what it says it is. They are taken one after the other as they
    /// come: a data connection does not say whose it is, so it goes to the app that joined last.
    fn meet(self: &Arc<Self>, joined: Stream) {
        let mut role = [0u8; 1];
        let _ = joined.set_read_timeout(Some(ROLE_WAIT));
        if (&*joined).read_exact(&mut role).is_err() || joined.set_read_timeout(None).is_err() {
            return;
        }
        let keeper = Arc::clone(self);
        match role[0] {
            said::CONTROL => {
                if let Some(number) = self.greet(&joined) {
                    std::thread::spawn(move || {
                        keeper.hear(&joined, number);
                        keeper.let_go(number);
                    });
                }
            }
            said::DATA => {
                if let Some(number) = self.give_data(&joined) {
                    std::thread::spawn(move || keeper.pass(&joined, number));
                }
            }
            _ => {}
        }
    }

    /// Greets an app's control connection with what it needs to show the session, and has it take
    /// the place of any app joined before. Returns which app it is.
    fn greet(&self, control: &Stream) -> Option<u64> {
        let number = {
            let mut held = self.held();
            if held.silent || held.console.is_none() {
                return None;
            }
            let owed = held.kept.all();
            let hello = Hello {
                shell: self.shell.id.cast_signed(),
                kept: owed.len(),
                end: held.kept.end(),
                size: Some(held.size),
            };
            let _ = control.set_write_timeout(Some(ROLE_WAIT));
            if (&**control).write_all(hello.line().as_bytes()).is_err() {
                return None;
            }
            held.let_go();
            held.joined += 1;
            held.client = Some(Client {
                number: held.joined,
                control: Arc::clone(control),
                data: None,
                owed,
                sending: false,
                deaf: false,
            });
            held.joined
        };
        self.changed.notify_all();
        Some(number)
    }

    /// Lets the app `number` go, if it is still the one joined.
    fn let_go(&self, number: u64) {
        let mut held = self.held();
        if held.is_joined(number) {
            held.let_go();
        }
        self.changed.notify_all();
    }

    /// Does what the app `number` says on its `control` connection until that closes.
    fn hear(&self, mut control: &TcpStream, number: u64) {
        let mut heard = Vec::new();
        let mut buffer = [0u8; 16 * 1024];
        while let Ok(count @ 1..) = control.read(&mut buffer) {
            heard.extend_from_slice(&buffer[..count]);
            while let Some(said) = said::next(&mut heard) {
                if said == Said::Nonsense || !self.obey(said, number) {
                    return;
                }
            }
        }
    }

    /// Does what the app `number` `said`. False once another has taken its place.
    fn obey(&self, said: Said, number: u64) -> bool {
        let mut held = self.held();
        if !held.is_joined(number) {
            return false;
        }
        match said {
            Said::Head { at, bytes } => held.kept.head(at, bytes),
            Said::Size(columns, lines) => {
                held.size = (columns, lines);
                if let Some(console) = &held.console {
                    console.fit(columns, lines);
                }
            }
            Said::End => {
                drop(held);
                self.end();
            }
            Said::Nonsense => {}
        }
        true
    }

    /// Ends the shell as closing its window does: whatever runs in its console is told it is gone.
    /// A shell still running after `END_WAIT` is killed.
    fn end(&self) {
        self.close_console();
        if self.shell.ended().is_none() {
            std::thread::sleep(END_WAIT);
            self.shell.kill();
        }
    }

    /// Takes the joined app's data connection. Returns which app that is.
    fn give_data(&self, data: &Stream) -> Option<u64> {
        let mut held = self.held();
        let client = held.client.as_mut();
        let client = client.filter(|client| client.data.is_none())?;
        client.data = Some(Arc::clone(data));
        Some(client.number)
    }

    /// Sends the app `number` what it is owed on its `data` connection, on a thread of its own, and
    /// passes on what it types there on this one, until that closes.
    fn pass(&self, data: &TcpStream, number: u64) {
        std::thread::scope(|threads| {
            threads.spawn(|| self.send(data, number));
            self.take_typed(data);
            self.deafen(number);
        });
    }

    /// The data connection of the app `number` has closed, or is to.
    fn deafen(&self, number: u64) {
        let mut held = self.held();
        let client = held.client.as_mut();
        if let Some(client) = client.filter(|client| client.number == number) {
            client.deaf = true;
            client.owed.clear();
            if let Some(data) = &client.data {
                let _ = data.shutdown(Shutdown::Both);
            }
        }
        self.changed.notify_all();
    }

    /// Passes on what an app types, until its connection closes.
    fn take_typed(&self, mut data: &TcpStream) {
        let mut buffer = [0u8; 16 * 1024];
        while let Ok(count @ 1..) = data.read(&mut buffer) {
            let mut typed = self.typed.lock().unwrap_or_else(PoisonError::into_inner);
            // A console that is closed takes nothing: the shell is ending.
            let _ = typed.write_all(&buffer[..count]);
        }
    }

    /// Sends the app `number` what it is owed, for as long as it is the one joined.
    fn send(&self, mut data: &TcpStream, number: u64) {
        while let Some(piece) = self.next_piece(number) {
            if data.write_all(&piece).is_err() {
                return self.deafen(number);
            }
        }
    }

    /// Waits for more that the app `number` is owed. `None` once it can be sent no more.
    fn next_piece(&self, number: u64) -> Option<Vec<u8>> {
        let mut held = self.held();
        loop {
            let client = held.client.as_mut();
            let client = client.filter(|client| client.number == number && !client.deaf)?;
            let count = client.owed.len().min(PIECE);
            client.sending = count > 0;
            if client.sending {
                return Some(client.owed.drain(..count).collect());
            }
            // What waits for all to be sent hears that it is.
            self.changed.notify_all();
            let waited = self.changed.wait(held);
            held = waited.unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// Gives the app the shell's last output and how it ended, waiting no longer than
    /// `FAREWELL_WAIT` for it to take them.
    fn farewell(&self, status: u32) {
        self.wait_for(FAREWELL_WAIT, |held| match &held.client {
            Some(client) => {
                client.data.is_none() || client.deaf || (client.owed.is_empty() && !client.sending)
            }
            None => true,
        });
        let control = {
            let held = self.held();
            held.client
                .as_ref()
                .map(|client| Arc::clone(&client.control))
        };
        let Some(control) = control else {
            return;
        };
        let _ = control.set_write_timeout(Some(FAREWELL_WAIT));
        let _ = writeln!(&*control, "exit {status}");
        let _ = control.shutdown(Shutdown::Write);
        // What was sent may go with this program: it stays until the app has closed.
        self.wait_for(FAREWELL_WAIT, |held| held.client.is_none());
    }
}

impl Held {
    fn is_joined(&self, number: u64) -> bool {
        let joined = self.client.as_ref();
        joined.is_some_and(|client| client.number == number)
    }

    fn let_go(&mut self) {
        if let Some(client) = self.client.take() {
            client.close();
        }
    }
}
