//! The system's trash for a host with no window, which has no shell to ask (`workspace::Trash`),
//! and for the Mac's shell. Nothing is ever deleted outright: what the trash does not take stays
//! where it is.

use std::io;
use std::path::{Path, PathBuf};

/// Moves what is at `path` to the trash, so Finder's Put Back works
/// (`-[NSFileManager trashItemAtURL:resultingItemURL:error:]`). Returns where it is now, when the
/// system says.
#[cfg(target_os = "macos")]
pub fn trash(path: &Path) -> io::Result<Option<PathBuf>> {
    use objc2::rc::autoreleasepool;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    use std::ffi::{CStr, CString, OsStr};
    use std::os::unix::ffi::OsStrExt;
    let name = CString::new(path.as_os_str().as_bytes())?;
    autoreleasepool(|_| {
        let mut landed: *mut AnyObject = std::ptr::null_mut();
        // SAFETY: Foundation's own classes, each message with the types it is declared with. What
        // they return is autoreleased, and used before the pool ends.
        let taken: bool = unsafe {
            let folder: *mut AnyObject = std::ptr::null_mut();
            let url: *mut AnyObject = msg_send![
                class!(NSURL),
                fileURLWithFileSystemRepresentation: name.as_ptr(),
                isDirectory: false,
                relativeToURL: folder
            ];
            let manager: *mut AnyObject = msg_send![class!(NSFileManager), defaultManager];
            msg_send![
                manager,
                trashItemAtURL: url,
                resultingItemURL: &raw mut landed,
                error: std::ptr::null_mut::<*mut AnyObject>()
            ]
        };
        if !taken {
            return Err(io::Error::other("the trash did not take it"));
        }
        if landed.is_null() {
            return Ok(None);
        }
        // SAFETY: a file's URL, whose path lives as long as the pool.
        let landed = unsafe {
            let path: *const std::ffi::c_char = msg_send![landed, fileSystemRepresentation];
            CStr::from_ptr(path)
        };
        Ok(Some(PathBuf::from(OsStr::from_bytes(landed.to_bytes()))))
    })
}

/// Moves what is at `path` to the person's own trash, as the freedesktop.org Trash specification
/// keeps it, so any file manager there can put it back. What is on another disk is refused: a move
/// there would be a copy.
#[cfg(target_os = "linux")]
pub fn trash(path: &Path) -> io::Result<Option<PathBuf>> {
    let data = std::env::var_os("XDG_DATA_HOME").filter(|data| !data.is_empty());
    let home = std::env::var_os("HOME").map(|home| Path::new(&home).join(".local/share"));
    let data = data.map(PathBuf::from).or(home);
    let can = data.ok_or_else(|| io::Error::other("there is no home folder"))?;
    into_can(&can.join("Trash"), path).map(Some)
}

/// `path` in the trash folder `can`, with the record the specification asks for beside it. The
/// record is made first and only if there is none of its name, which keeps the name to this file.
#[cfg(any(target_os = "linux", all(test, unix)))]
fn into_can(can: &Path, path: &Path) -> io::Result<PathBuf> {
    use std::io::Write;
    let (files, info) = (can.join("files"), can.join("info"));
    std::fs::create_dir_all(&files)?;
    std::fs::create_dir_all(&info)?;
    let name = path.file_name().ok_or(io::ErrorKind::InvalidInput)?;
    for number in 1.. {
        let mut named = name.to_owned();
        if number > 1 {
            named.push(format!(".{number}"));
        }
        let mut record_name = named.clone();
        record_name.push(".trashinfo");
        let record_path = info.join(record_name);
        let made = std::fs::File::create_new(&record_path);
        let mut record = match made {
            Err(taken) if taken.kind() == io::ErrorKind::AlreadyExists => continue,
            made => made?,
        };
        let landed = files.join(named);
        let written = write!(record, "{}", record_of(path));
        match written.and_then(|()| move_to_free(path, &landed)) {
            Ok(()) => return Ok(landed),
            Err(failed) => {
                std::fs::remove_file(&record_path)?;
                if failed.kind() != io::ErrorKind::AlreadyExists {
                    return Err(failed);
                }
            }
        }
    }
    Err(io::ErrorKind::AlreadyExists.into())
}

/// Moves what is at `path` to `landed`, unless something is there: left by a trash whose record was
/// lost, it is not written over.
#[cfg(any(target_os = "linux", all(test, unix)))]
fn move_to_free(path: &Path, landed: &Path) -> io::Result<()> {
    if landed.symlink_metadata().is_ok() {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(path, landed)
}

/// The record of a file that was at `path`: where it was, with what a URL would escape escaped, and
/// when it went, in the computer's own time.
#[cfg(any(target_os = "linux", all(test, unix)))]
fn record_of(path: &Path) -> String {
    use std::os::unix::ffi::OsStrExt;
    let plain = |byte: &u8| byte.is_ascii_alphanumeric() || b"/-_.~".contains(byte);
    let escape = |byte: &u8| match plain(byte) {
        true => char::from(*byte).to_string(),
        false => format!("%{byte:02X}"),
    };
    let path: String = path.as_os_str().as_bytes().iter().map(escape).collect();
    let now = local_now();
    format!("[Trash Info]\nPath={path}\nDeletionDate={now}\n")
}

#[cfg(any(target_os = "linux", all(test, unix)))]
fn local_now() -> String {
    // SAFETY: `localtime_r` fills the whole value it is given, which is plain numbers.
    let time = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut time = std::mem::zeroed::<libc::tm>();
        libc::localtime_r(&raw const now, &raw mut time);
        time
    };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        time.tm_year + 1900,
        time.tm_mon + 1,
        time.tm_mday,
        time.tm_hour,
        time.tm_min,
        time.tm_sec
    )
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    #[ignore = "puts a file of its own in the person's trash and takes it out again"]
    fn the_mac_s_own_trash_takes_a_file_and_says_where_it_is() {
        let folder = tempfile::tempdir().unwrap();
        let name = format!("northroom check {}.md", std::process::id());
        let file = folder.path().join(&name);
        std::fs::write(&file, "one").unwrap();
        let landed = trash(&file).unwrap().expect("where it is");
        assert!(!file.exists());
        assert_eq!(landed.file_name().unwrap().to_string_lossy(), name);
        std::fs::rename(&landed, &file).expect("put back");
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "one");
    }

    #[test]
    fn what_goes_in_the_trash_has_a_record_of_where_it_was_and_two_of_a_name_both_fit() {
        let folder = tempfile::tempdir().unwrap();
        let can = folder.path().join("Trash");
        let file = folder.path().join("Ana's notes.md");
        for (words, landed_as) in [("one", "Ana's notes.md"), ("two", "Ana's notes.md.2")] {
            std::fs::write(&file, words).unwrap();
            let landed = into_can(&can, &file).unwrap();
            assert_eq!(landed, can.join("files").join(landed_as));
            assert_eq!(std::fs::read_to_string(&landed).unwrap(), words);
            assert!(!file.exists());
            let record = can.join("info").join(format!("{landed_as}.trashinfo"));
            let record = std::fs::read_to_string(record).unwrap();
            assert!(record.starts_with("[Trash Info]\nPath=/"), "{record}");
            assert!(
                record.contains("/Ana%27s%20notes.md\nDeletionDate=20"),
                "{record}"
            );
        }
        // Nothing there: no record is left of it either.
        assert!(into_can(&can, &file).is_err());
        assert_eq!(std::fs::read_dir(can.join("info")).unwrap().count(), 2);
    }
}
