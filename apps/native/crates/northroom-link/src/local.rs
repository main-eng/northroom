//! A host's door on its own computer: a socket in the app's folder that only the person can
//! open. Whoever connects there already runs as that person, so a link through it needs no
//! key and no pairing code. It is how another computer comes in over a connection the person
//! made themselves, such as SSH: a program there joins this socket to the connection, and the
//! messages cross as they do on any link.

use crate::{error, wire, Error, Event};
use std::collections::HashMap;
use std::io::BufWriter;
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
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

/// Each open link's outgoing messages and its socket, to close it.
type Links = Arc<Mutex<HashMap<u64, (Sender<Vec<u8>>, UnixStream)>>>;

/// A listening socket. Dropping it ends every link through it and removes the socket.
pub struct Local {
    path: PathBuf,
    links: Links,
    stopped: Arc<AtomicBool>,
}

impl Local {
    /// Listens at `path`, reporting links to `events` as a host does. A socket left there by a
    /// program that is gone is replaced; one a running program still listens at is an error.
    pub fn start(path: &Path, events: Sender<Event>) -> Result<Self, Error> {
        if path.as_os_str().len() > MOST_PATH_BYTES {
            return Err(Error("the socket's path is too long".to_owned()));
        }
        if UnixStream::connect(path).is_ok() {
            return Err(Error("another program listens at the socket".to_owned()));
        }
        let _ = std::fs::remove_file(path);
        let listener = UnixListener::bind(path).map_err(error)?;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600)).map_err(error)?;
        let links = Links::default();
        let stopped = Arc::new(AtomicBool::new(false));
        let (accepted, stopping) = (Arc::clone(&links), Arc::clone(&stopped));
        std::thread::Builder::new()
            .name("northroom-link-local".to_owned())
            .spawn(move || accept(&listener, &accepted, &events, &stopping))
            .map_err(error)?;
        Ok(Self {
            path: path.to_path_buf(),
            links,
            stopped,
        })
    }

    /// Sends `bytes` as one message on `link`. Nothing happens when the link has closed.
    pub fn send(&self, link: u64, bytes: Vec<u8>) {
        let links = self.links.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((outgoing, _)) = links.get(&link) {
            let _ = outgoing.send(bytes);
        }
    }

    /// Ends `link`. Its `Closed` event follows.
    pub fn close(&self, link: u64) {
        let closed = self
            .links
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&link);
        if let Some((_, socket)) = closed {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

impl Drop for Local {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        let links: Vec<_> = self
            .links
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain()
            .collect();
        for (_, (_, socket)) in links {
            let _ = socket.shutdown(Shutdown::Both);
        }
        // Wakes the accepting thread, which then sees it has stopped.
        let _ = UnixStream::connect(&self.path);
        let _ = std::fs::remove_file(&self.path);
    }
}

fn accept(listener: &UnixListener, links: &Links, events: &Sender<Event>, stopped: &AtomicBool) {
    let mut next_link = FIRST_LINK;
    for socket in listener.incoming() {
        if stopped.load(Ordering::Relaxed) {
            return;
        }
        let Ok(socket) = socket else { continue };
        let link = next_link;
        next_link += 1;
        let (links, events) = (Arc::clone(links), events.clone());
        let carried = std::thread::Builder::new()
            .name("northroom-link-local-link".to_owned())
            .spawn(move || carry(socket, link, &links, &events));
        if carried.is_err() {
            return;
        }
    }
}

/// One link from its opening to its end.
fn carry(socket: UnixStream, link: u64, links: &Links, events: &Sender<Event>) {
    let (Ok(mut reading), Ok(writing), Ok(closing)) =
        (socket.try_clone(), socket.try_clone(), socket.try_clone())
    else {
        return;
    };
    let (outgoing, queued) = channel();
    links
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(link, (outgoing, closing));
    let _ = events.send(Event::OpenedHere { link });
    let writer = std::thread::Builder::new()
        .name("northroom-link-local-writer".to_owned())
        .spawn(move || write_queued(writing, &queued));
    while let Some(bytes) = wire::read_from(&mut reading) {
        let _ = events.send(Event::Message { link, bytes });
    }
    // Dropping the link's sender ends its writer.
    links
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&link);
    let _ = socket.shutdown(Shutdown::Both);
    if let Ok(writer) = writer {
        let _ = writer.join();
    }
    let _ = events.send(Event::Closed { link });
}

/// Sends each queued message until the queue's sender is dropped or a send fails.
fn write_queued(socket: UnixStream, queued: &Receiver<Vec<u8>>) {
    let mut socket = BufWriter::new(socket);
    while let Ok(bytes) = queued.recv() {
        if !wire::write_to(&mut socket, &bytes) {
            break;
        }
    }
    // A link that can no longer be written to is over for its reader too.
    let _ = socket.get_ref().shutdown(Shutdown::Both);
}
