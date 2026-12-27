//! A socket at a path, as macOS and Linux have. Windows has them since its version 1803 (2018),
//! but Rust's library does not offer them there yet: `socket2` makes one, which is then read and
//! written as any stream is. Who may open the file may connect, and a file is made with its
//! folder's own rules: the app's folder is the person's.

use socket2::{Domain, SockAddr, Socket, Type};
use std::io;
use std::net::TcpStream;
use std::path::Path;
use std::sync::Arc;

/// A connection. It is shared, not copied, between the threads that read and write it.
pub(crate) type Stream = Arc<TcpStream>;

/// How many connections may wait to be taken: one app makes two.
const WAITING_MOST: i32 = 16;

fn new() -> io::Result<Socket> {
    Socket::new(Domain::UNIX, Type::STREAM, None)
}

pub(crate) fn connect(path: &Path) -> io::Result<Stream> {
    let socket = new()?;
    socket.connect(&SockAddr::unix(path)?)?;
    Ok(Arc::new(socket.into()))
}

/// Takes `path` for a socket of this program's, which nobody can connect to until it listens. A
/// socket file nobody listens at, left by a keeper that was killed, is replaced.
pub(crate) fn take(path: &Path) -> io::Result<Socket> {
    if connect(path).is_ok() {
        return Err(io::ErrorKind::AddrInUse.into());
    }
    let _ = std::fs::remove_file(path);
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let listener = new()?;
    listener.bind(&SockAddr::unix(path)?)?;
    Ok(listener)
}

pub(crate) fn listen(listener: &Socket) -> io::Result<()> {
    listener.listen(WAITING_MOST)
}

/// Waits for the next connection.
pub(crate) fn accept(listener: &Socket) -> io::Result<Stream> {
    let (joined, _) = listener.accept()?;
    Ok(Arc::new(joined.into()))
}
