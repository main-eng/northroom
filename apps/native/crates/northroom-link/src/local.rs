//! A host's door on its own computer: a socket in the app's folder that only the person can
//! open. Whoever connects there already runs as that person, so a link through it needs no
//! key and no pairing code. It is how another computer comes in over a connection the person
//! made themselves, such as SSH: a program there joins this socket to the connection, and the
//! messages cross as they do on any link.

use crate::lanes::{Lane, Waiting};
use crate::line::{Lines, LAST_WORDS};
use crate::rules::Permit;
use crate::{error, wire, Error, Event};
use std::collections::HashMap;
use std::io::BufReader;
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};

/// The first number a link through the socket takes. A host's links from other devices count
/// up from one, so the two never meet.
const FIRST_LINK: u64 = 1 << 62;

/// Whether `link` came in through this computer's own socket, and so is the person's own.
pub fn is_local(link: u64) -> bool {
    link >= FIRST_LINK
}

/// The longest a socket's path may be, in bytes: the least of what macOS and Linux take, with
/// room for the byte that ends it.
pub const MOST_PATH_BYTES: usize = 103;

/// Each open link's socket, to close it.
type Sockets = Arc<Mutex<HashMap<u64, UnixStream>>>;

/// A listening socket. Dropping it ends every link through it and removes the socket.
pub struct Local {
    path: PathBuf,
    lines: Lines,
    sockets: Sockets,
    stopped: Arc<AtomicBool>,
}

impl Local {
    /// Listens at `path`, reporting links to `events` as a host does. A socket left there by a
    /// program that is gone is replaced; one a running program still listens at is an error.
    pub fn start(_: Permit, path: &Path, events: Sender<Event>) -> Result<Self, Error> {
        if path.as_os_str().len() > MOST_PATH_BYTES {
            return Err(Error("the socket's path is too long".to_owned()));
        }
        if UnixStream::connect(path).is_ok() {
            return Err(Error("another program listens at the socket".to_owned()));
        }
        let _ = std::fs::remove_file(path);
        let listener = UnixListener::bind(path).map_err(error)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(error)?;
        let (lines, sockets) = (Lines::default(), Sockets::default());
        let stopped = Arc::new(AtomicBool::new(false));
        let (saying, accepted) = (lines.clone(), Arc::clone(&sockets));
        let stopping = Arc::clone(&stopped);
        std::thread::Builder::new()
            .name("northroom-link-local".to_owned())
            .spawn(move || accept(&listener, &saying, &accepted, &events, &stopping))
            .map_err(error)?;
        Ok(Self {
            path: path.to_path_buf(),
            lines,
            sockets,
            stopped,
        })
    }

    /// Sends `bytes` as one message on `link`, in `lane` when the other end opened it. Nothing
    /// happens when the link has closed.
    pub fn send(&self, link: u64, lane: Lane, bytes: Vec<u8>) {
        self.lines.send(link, lane, bytes);
    }

    /// What waits to be sent on `link`.
    pub fn waiting(&self, link: u64) -> Waiting {
        self.lines.waiting(link)
    }

    /// Takes back what terminals wrote that waits to be sent on `link`, but for what began to
    /// leave. Nothing on a link that has no lane for it.
    pub fn skip_output(&self, link: u64) {
        self.lines.skip_output(link);
    }

    /// Ends `link`, once what was said in its live lane is sent. Its `Closed` event follows.
    pub fn close(&self, link: u64) {
        if !self.lines.end(link) {
            return;
        }
        let sockets = Arc::clone(&self.sockets);
        let cut = std::thread::Builder::new()
            .name("northroom-link-local-close".to_owned())
            .spawn(move || {
                std::thread::sleep(LAST_WORDS);
                shut(&sockets, link);
            });
        if cut.is_err() {
            shut(&self.sockets, link);
        }
    }
}

/// Closes the socket of `link`, if it is still open.
fn shut(sockets: &Sockets, link: u64) {
    let socket = sockets
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&link);
    if let Some(socket) = socket {
        let _ = socket.shutdown(Shutdown::Both);
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        let sockets =
            std::mem::take(&mut *self.sockets.lock().unwrap_or_else(PoisonError::into_inner));
        for (link, socket) in sockets {
            self.lines.end(link);
            let _ = socket.shutdown(Shutdown::Both);
        }
        // Wakes the accepting thread, which then sees it has stopped.
        let _ = UnixStream::connect(&self.path);
        let _ = std::fs::remove_file(&self.path);
    }
}

fn accept(
    listener: &UnixListener,
    lines: &Lines,
    sockets: &Sockets,
    events: &Sender<Event>,
    stopped: &AtomicBool,
) {
    let mut next_link = FIRST_LINK;
    for socket in listener.incoming() {
        if stopped.load(Ordering::Relaxed) {
            return;
        }
        let Ok(socket) = socket else { continue };
        let link = next_link;
        next_link += 1;
        let (lines, sockets, events) = (lines.clone(), Arc::clone(sockets), events.clone());
        let carried = std::thread::Builder::new()
            .name("northroom-link-local-link".to_owned())
            .spawn(move || carry(socket, link, &lines, &sockets, &events));
        if carried.is_err() {
            return;
        }
    }
}

/// One link from its opening to its end.
fn carry(socket: UnixStream, link: u64, lines: &Lines, sockets: &Sockets, events: &Sender<Event>) {
    let (Ok(mut reading), Ok(mut writing), Ok(closing)) =
        (socket.try_clone(), socket.try_clone(), socket.try_clone())
    else {
        return;
    };
    sockets
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(link, closing);
    let line = lines.add(link);
    let _ = events.send(Event::OpenedHere { link });
    let saying = Arc::clone(&line);
    let writer = std::thread::Builder::new()
        .name("northroom-link-local-writer".to_owned())
        .spawn(move || {
            wire::write_to(&mut writing, &saying);
            // A link that can no longer be written to is over for its reader too.
            let _ = writing.shutdown(Shutdown::Both);
        });
    wire::hear_from(&mut BufReader::new(&mut reading), &line, |bytes| {
        events.send(Event::Message { link, bytes }).is_ok()
    });
    lines.end(link);
    shut(sockets, link);
    let _ = socket.shutdown(Shutdown::Both);
    if let Ok(writer) = writer {
        let _ = writer.join();
    }
    let _ = events.send(Event::Closed { link });
}
