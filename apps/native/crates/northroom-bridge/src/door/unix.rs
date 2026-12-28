//! The way in on macOS and Linux: a socket in a folder only the person can enter.

use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The folder the sockets are in, in the one the bridge keeps its files in.
const FOLDER: &str = "t";
/// The longest a socket's path may be, in bytes: the least of what macOS and Linux take, with
/// room for the byte that ends it.
const MOST_PATH_BYTES: usize = 103;
/// How old a socket nobody listens at is before it is removed.
const LEFT: Duration = Duration::from_secs(60);

/// What a program that came in is spoken to over.
pub(crate) type Stream = UnixStream;

/// A socket that is listened at, removed when this is dropped.
pub(crate) struct Door {
    pub address: PathBuf,
}

impl Door {
    /// Listens at a socket named `name` in the folder the bridge `keeps_in`, or in the system's
    /// folder for passing files when that path is too long for a socket.
    pub fn open(
        keeps_in: &Path,
        name: &str,
        enters: impl Fn(Stream) + Send + 'static,
    ) -> io::Result<Self> {
        let folders = [
            keeps_in.join(FOLDER),
            std::env::temp_dir().join(format!("northroom-{name}")),
        ];
        let folder = folders
            .into_iter()
            .find(|folder| folder.as_os_str().len() + 1 + name.len() <= MOST_PATH_BYTES)
            .ok_or(io::ErrorKind::InvalidFilename)?;
        let address = folder.join(name);
        let listener = listen(&folder, &address)?;
        std::thread::spawn(move || {
            listener.incoming().map_while(Result::ok).for_each(enters);
        });
        Ok(Self { address })
    }
}

impl Drop for Door {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.address);
    }
}

pub(crate) fn enter(address: &Path) -> io::Result<Stream> {
    UnixStream::connect(address)
}

/// Listens at `socket` in `folder`, which only the person can enter. The folder is a real one:
/// a link in its place could lead to anything of theirs.
fn listen(folder: &Path, socket: &Path) -> io::Result<UnixListener> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(folder)?;
    if !std::fs::symlink_metadata(folder)?.is_dir() {
        return Err(io::ErrorKind::NotADirectory.into());
    }
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))?;
    clear(folder, LEFT);
    UnixListener::bind(socket)
}

/// Removes the sockets in `folder` that bridges which were killed left: nobody listens at one,
/// and it is older than `left`, so it is not one another bridge is just making.
fn clear(folder: &Path, left: Duration) {
    for found in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let about = found.metadata().ok();
        let about = about.filter(|about| about.file_type().is_socket());
        let made = about.and_then(|about| about.modified().ok());
        let old = made.is_some_and(|made| made.elapsed().is_ok_and(|age| age >= left));
        if old && UnixStream::connect(found.path()).is_err() {
            let _ = std::fs::remove_file(found.path());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_socket_is_cleared_once_nobody_listens_at_it() {
        let folder = tempfile::Builder::new()
            .prefix("t")
            .tempdir_in("/tmp")
            .expect("folder");
        let door = Door::open(folder.path(), "0a1b2c3d4e5f", drop).expect("listening");
        assert_eq!(door.address, folder.path().join("t/0a1b2c3d4e5f"));
        // One a killed bridge left is cleared; one in use is not.
        let left = folder.path().join("t/left");
        drop(UnixListener::bind(&left).expect("bound"));
        let other = Door::open(folder.path(), "ffff", drop).expect("listening");
        assert!(left.exists(), "it may be one just being made");
        // A program another test is just starting holds every open socket until it runs.
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while left.exists() && std::time::Instant::now() < until {
            clear(&folder.path().join("t"), Duration::ZERO);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!left.exists() && door.address.exists());
        let address = door.address.clone();
        drop((door, other));
        assert!(!address.exists());
    }

    /// What stands where the sockets go may lead to the person's own files.
    #[test]
    fn a_link_is_not_followed_and_only_a_socket_is_ever_removed() {
        let theirs = tempfile::tempdir().expect("theirs");
        let kept = theirs.path().join("kept");
        std::fs::write(&kept, "").expect("a file");
        std::fs::set_permissions(theirs.path(), std::fs::Permissions::from_mode(0o755))
            .expect("open to all");
        let folder = tempfile::tempdir().expect("folder");
        let link = folder.path().join("t");
        std::os::unix::fs::symlink(theirs.path(), &link).expect("a link");
        assert!(listen(&link, &link.join("s")).is_err());
        let refused = Door::open(folder.path(), "s", drop).err();
        assert_eq!(
            refused.map(|why| why.kind()),
            Some(io::ErrorKind::NotADirectory)
        );
        let mode = std::fs::metadata(theirs.path()).expect("about");
        assert_eq!(mode.permissions().mode() & 0o777, 0o755);
        clear(theirs.path(), Duration::ZERO);
        assert!(kept.exists());
    }
}
