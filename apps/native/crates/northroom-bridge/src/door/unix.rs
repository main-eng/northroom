//! The way in on macOS and Linux: a socket in a folder only the person can enter.

use std::io;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt};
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
pub type Stream = UnixStream;

/// A socket that is listened at, removed when this is dropped.
pub struct Door {
    pub address: PathBuf,
}

/// Where the socket named `name` is: in the folder its program `keeps_in`, or in the system's folder
/// for passing files when that path is too long for a socket.
pub fn address(keeps_in: &Path, name: &str) -> io::Result<PathBuf> {
    let folders = [
        keeps_in.join(FOLDER),
        std::env::temp_dir().join(format!("northroom-{name}")),
    ];
    folders
        .into_iter()
        .map(|folder| folder.join(name))
        .find(|address| address.as_os_str().len() <= MOST_PATH_BYTES)
        .ok_or_else(|| io::ErrorKind::InvalidFilename.into())
}

impl Door {
    /// Listens at the socket named `name` (`address`). One that a program which was killed left
    /// there is replaced; where a running program listens it is an error.
    pub fn open(
        keeps_in: &Path,
        name: &str,
        enters: impl Fn(Stream) + Send + 'static,
    ) -> io::Result<Self> {
        let address = address(keeps_in, name)?;
        let folder = address.parent().ok_or(io::ErrorKind::InvalidFilename)?;
        let listener = listen(folder, &address)?;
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

/// Comes in at `address`, in a folder of the person's own: where that is in the one everybody passes
/// files in, another person of this computer may have made it first, and listen there.
pub fn enter(address: &Path) -> io::Result<Stream> {
    let folder = address.parent().ok_or(io::ErrorKind::InvalidFilename)?;
    let about = std::fs::symlink_metadata(folder)?;
    // SAFETY: `geteuid` reads this process's user and can't fail.
    if !about.is_dir() || about.uid() != unsafe { libc::geteuid() } {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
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
    // One at a time: of two that find the same socket left, the second would take away the one the
    // first now listens at.
    let alone = std::fs::File::open(folder)?;
    alone.lock()?;
    clear(folder, LEFT);
    match UnixListener::bind(socket) {
        Err(taken) if taken.kind() == io::ErrorKind::AddrInUse && is_left(socket) => {
            std::fs::remove_file(socket)?;
            UnixListener::bind(socket)
        }
        bound => bound,
    }
}

/// Whether what is at `socket` is a socket that nobody listens at.
fn is_left(socket: &Path) -> bool {
    let about = std::fs::symlink_metadata(socket);
    about.is_ok_and(|about| about.file_type().is_socket()) && UnixStream::connect(socket).is_err()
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

    /// The app's own door has the same name each time, so one that was killed must not keep the next
    /// from listening, nor may the next take the door of one that runs.
    #[test]
    fn a_socket_a_killed_program_left_is_listened_at_again_and_one_in_use_is_not() {
        let folder = tempfile::Builder::new()
            .prefix("t")
            .tempdir_in("/tmp")
            .expect("folder");
        let at = address(folder.path(), "same").expect("short enough");
        std::fs::create_dir(folder.path().join("t")).expect("its folder");
        drop(UnixListener::bind(&at).expect("bound"));
        let until = std::time::Instant::now() + Duration::from_secs(5);
        // A program another test is just starting holds every open socket until it runs.
        let door = loop {
            match Door::open(folder.path(), "same", drop) {
                Err(_) if std::time::Instant::now() < until => {
                    std::thread::sleep(Duration::from_millis(5));
                }
                opened => break opened.expect("listening"),
            }
        };
        let second = Door::open(folder.path(), "same", drop).err();
        assert_eq!(second.map(|why| why.kind()), Some(io::ErrorKind::AddrInUse));
        assert!(enter(&door.address).is_ok());
    }

    /// The app was killed, and is started twice at once.
    #[test]
    fn of_several_that_find_the_same_socket_left_one_listens() {
        let folder = tempfile::Builder::new()
            .prefix("t")
            .tempdir_in("/tmp")
            .expect("folder");
        let at = address(folder.path(), "same").expect("short enough");
        std::fs::create_dir(folder.path().join("t")).expect("its folder");
        let mut listened = 0;
        for _ in 0..40 {
            drop(UnixListener::bind(&at).expect("bound"));
            let together = std::sync::Barrier::new(4);
            let open = || {
                together.wait();
                Door::open(folder.path(), "same", drop).ok()
            };
            let doors: Vec<Option<Door>> = std::thread::scope(|scope| {
                let starts: Vec<_> = (0..4).map(|_| scope.spawn(open)).collect();
                let ended = starts
                    .into_iter()
                    .map(|start| start.join().expect("it ran"));
                ended.collect()
            });
            // None does while a program another test is just starting holds the one that was left.
            let count = doors.iter().flatten().count();
            assert!(count <= 1, "{count} listen at one socket");
            assert!(count == 0 || enter(&at).is_ok());
            listened += count;
            drop(doors);
            let _ = std::fs::remove_file(&at);
        }
        assert!(listened > 0);
    }

    #[test]
    fn a_folder_that_is_not_the_person_s_is_not_entered() {
        let kind = |entered: io::Result<Stream>| entered.err().map(|why| why.kind());
        let denied = Some(io::ErrorKind::PermissionDenied);
        // The system's own.
        assert_eq!(kind(enter(Path::new("/northroom"))), denied);
        let folder = tempfile::Builder::new()
            .prefix("t")
            .tempdir_in("/tmp")
            .expect("folder");
        let _door = Door::open(folder.path(), "s", drop).expect("listening");
        let link = folder.path().join("l");
        std::os::unix::fs::symlink(folder.path().join("t"), &link).expect("a link");
        assert_eq!(kind(enter(&link.join("s"))), denied);
        assert_eq!(kind(enter(&folder.path().join("t/s"))), None);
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
