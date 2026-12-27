//! Puts new contents in the place of a file of the person's, whole or not at all, and leaves
//! the rest of it as it was: who may read and run it, its access list, tags and other extended
//! attributes. The new contents are on the disk before they take the place of the old, so a
//! power cut leaves the one or the other.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// How the names end of what is being written, until it is whole.
pub const WRITING: &str = ".northroom-writing";

/// The file to write for the one at `path`: where a link leads, when that is in the folder
/// `within`, as `CLAUDE.md` leads to `AGENTS.md`. A link that leads out of it is the file
/// itself, to be replaced: a folder from anyone may hold one to a file of the person's that it
/// was never given.
pub fn place_of(path: &Path, within: &Path) -> PathBuf {
    let is_link = fs::symlink_metadata(path).is_ok_and(|stat| stat.is_symlink());
    let led = is_link.then(|| fs::canonicalize(path).ok()).flatten();
    led.filter(|led| fs::canonicalize(within).is_ok_and(|within| led.starts_with(within)))
        .unwrap_or_else(|| path.into())
}

/// Replaces the file at `path` with `bytes`. With no file there, one is made. A link there is
/// replaced, not followed (`place_of`).
pub fn replace(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let (mut staged, at) = stage(path)?;
    let replaced = staged.write_all(bytes).and_then(|()| {
        keep_nature(path, &staged)?;
        reach_disk(&staged)?;
        drop(staged);
        fs::rename(&at, path)
    });
    if replaced.is_err() {
        let _ = fs::remove_file(&at);
    }
    replaced
}

/// A new empty file in `path`'s folder, hidden, for what will take its place. It is one nothing
/// had made before, link or file, and while it stands in for a file only the person may read it:
/// that one may be private.
fn stage(path: &Path) -> io::Result<(File, PathBuf)> {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    if path.exists() {
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    }
    loop {
        let one = LAST.fetch_add(1, Ordering::Relaxed);
        let at = path.with_file_name(format!(".{:x}-{one:x}{WRITING}", std::process::id()));
        match options.open(&at) {
            Err(taken) if taken.kind() == io::ErrorKind::AlreadyExists => {}
            opened => return opened.map(|file| (file, at)),
        }
    }
}

/// Gives `new` what the file at `path`, or where a link there leads, is besides its contents:
/// its permissions, and on a Mac its access list and extended attributes, which some disks
/// don't keep. With no file there, `new` stays as it was made.
pub fn keep_nature(path: &Path, new: &File) -> io::Result<()> {
    let old = match File::open(path) {
        Ok(old) => old,
        Err(none) if none.kind() == io::ErrorKind::NotFound => return Ok(()),
        // One the person may write and not read still has permissions to keep.
        Err(_) => return new.set_permissions(fs::metadata(path)?.permissions()),
    };
    // Some disks give every file the same and refuse to be told so.
    let permissions = old.metadata()?.permissions();
    if new.metadata()?.permissions() != permissions {
        new.set_permissions(permissions)?;
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        let what = libc::COPYFILE_ACL | libc::COPYFILE_XATTR;
        // SAFETY: both files are open for the length of the call, and no state is passed.
        unsafe { libc::fcopyfile(old.as_raw_fd(), new.as_raw_fd(), std::ptr::null_mut(), what) };
    }
    Ok(())
}

/// Has the disk take `file`'s bytes before anything written after them. On a Mac that is a
/// barrier, a small part of the time a full flush takes: the last save may be lost to a power
/// cut, but not the file.
pub fn reach_disk(file: &File) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        let file = file.as_raw_fd();
        // SAFETY: the file is open for the length of the call, which takes no other argument.
        if unsafe { libc::fcntl(file, libc::F_BARRIERFSYNC) } != -1 {
            return Ok(());
        }
        let why = io::Error::last_os_error();
        if matches!(
            why.raw_os_error(),
            Some(libc::EIO | libc::ENOSPC | libc::EDQUOT)
        ) {
            return Err(why);
        }
        // A disk that takes no barrier, such as another computer's, may refuse the full flush
        // that `sync_data` asks for as well, so it gets the plain one.
        // SAFETY: as above.
        match unsafe { libc::fsync(file) } {
            0 => Ok(()),
            _ => flushed(Err(io::Error::last_os_error())),
        }
    }
    #[cfg(not(target_os = "macos"))]
    flushed(file.sync_data())
}

/// How a flush went, where one that the disk does not know at all went well: a file on such a disk
/// is saved as any other program saves it there.
fn flushed(went: io::Result<()>) -> io::Result<()> {
    #[cfg(unix)]
    let unknown = [
        libc::EINVAL,
        libc::ENOTSUP,
        libc::EOPNOTSUPP,
        libc::ENOSYS,
        libc::ENOTTY,
    ];
    // What Windows says of a device that has no such call: "Incorrect function", "not supported".
    #[cfg(windows)]
    let unknown = [1, 50];
    went.or_else(|why| match why.raw_os_error() {
        Some(code) if unknown.contains(&code) => Ok(()),
        _ => Err(why),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_that_knows_no_flush_takes_a_save_and_a_full_one_does_not() {
        let said = |code| flushed(Err(io::Error::from_raw_os_error(code)));
        let (unknown, full) = if cfg!(windows) { (1, 112) } else { (22, 28) };
        assert!(said(unknown).is_ok());
        assert!(said(full).is_err());
        assert!(flushed(Ok(())).is_ok());
    }

    #[test]
    fn a_file_is_replaced_whole_and_one_that_is_gone_is_made() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("notes.md");
        replace(&path, b"one").unwrap();
        replace(&path, b"two").unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        // What can't take the file's place is not left beside it.
        let holds = folder.path().join("a folder");
        fs::create_dir_all(holds.join("with a file")).unwrap();
        assert!(replace(&holds, b"three").is_err());
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn a_private_file_stays_private_and_a_program_still_runs() {
        use std::os::unix::fs::PermissionsExt;
        let folder = tempfile::tempdir().unwrap();
        for mode in [0o600, 0o755, 0o640] {
            let path = folder.path().join("a file");
            fs::write(&path, b"before").unwrap();
            fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
            replace(&path, b"after").unwrap();
            assert_eq!(fs::read(&path).unwrap(), b"after");
            let now = fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_eq!(now, mode, "{now:o}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_followed_within_the_folder_and_replaced_when_it_leads_out() {
        use std::os::unix::fs::symlink;
        let folder = tempfile::tempdir().unwrap();
        let drive = folder.path().join("drive");
        fs::create_dir(&drive).unwrap();
        let is_link = |path: &Path| fs::symlink_metadata(path).unwrap().is_symlink();
        let (file, link) = (drive.join("AGENTS.md"), drive.join("CLAUDE.md"));
        fs::write(&file, b"before").unwrap();
        symlink("AGENTS.md", &link).unwrap();
        replace(&place_of(&link, &drive), b"after").unwrap();
        assert!(is_link(&link));
        assert_eq!(fs::read(&file).unwrap(), b"after");

        let (private, planted) = (folder.path().join("private"), drive.join("Notes.md"));
        fs::write(&private, b"mine").unwrap();
        symlink("../private", &planted).unwrap();
        replace(&place_of(&planted, &drive), b"after").unwrap();
        assert!(!is_link(&planted));
        assert_eq!(fs::read(&private).unwrap(), b"mine");
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_file_keeps_its_extended_attributes() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("tagged.txt");
        fs::write(&path, b"before").unwrap();
        let xattr = |arguments: &[&str]| {
            let ran = std::process::Command::new("/usr/bin/xattr")
                .args(arguments)
                .arg(&path)
                .output()
                .unwrap();
            assert!(ran.status.success());
            String::from_utf8(ran.stdout).unwrap()
        };
        xattr(&["-w", "com.northroom.test", "kept"]);
        replace(&path, b"after").unwrap();
        assert_eq!(xattr(&["-p", "com.northroom.test"]).trim(), "kept");
        assert_eq!(fs::read(&path).unwrap(), b"after");
    }
}
