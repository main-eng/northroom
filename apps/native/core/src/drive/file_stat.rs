//! File facts the drive needs beyond std's `Metadata`, with one API on every platform: identity
//! that survives renames (the drive's ids), and whether an error is a link loop. Unix reads the
//! inode. On Windows the identity is the volume serial number plus the file index (unstable in
//! std).

use std::fs::Metadata;
use std::path::Path;

/// Device and inode, from which a file's id is made.
#[cfg(unix)]
pub fn identity(_path: &Path, stat: &Metadata) -> (String, String) {
    use std::os::unix::fs::MetadataExt;
    (stat.dev().to_string(), stat.ino().to_string())
}

/// Volume serial number and file index, read from the file (or from a link itself, as
/// `symlink_metadata` does). Empty when it can't be opened.
#[cfg(windows)]
pub fn identity(path: &Path, _stat: &Metadata) -> (String, String) {
    use std::os::windows::fs::OpenOptionsExt;
    use std::os::windows::io::AsRawHandle;

    #[repr(C)]
    #[derive(Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[repr(C)]
    #[derive(Default)]
    struct ByHandleFileInformation {
        attributes: u32,
        created: FileTime,
        accessed: FileTime,
        written: FileTime,
        volume_serial_number: u32,
        size_high: u32,
        size_low: u32,
        links: u32,
        index_high: u32,
        index_low: u32,
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetFileInformationByHandle(
            file: *mut std::ffi::c_void,
            information: *mut ByHandleFileInformation,
        ) -> i32;
    }
    // A folder opens only with backup semantics; a link opens as itself.
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    let Ok(file) = std::fs::OpenOptions::new()
        .access_mode(0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    else {
        return (String::new(), String::new());
    };
    let mut information = ByHandleFileInformation::default();
    // SAFETY: an open handle, and a structure of the layout the call fills.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut information) } == 0 {
        return (String::new(), String::new());
    }
    let index = (u64::from(information.index_high) << 32) | u64::from(information.index_low);
    (
        information.volume_serial_number.to_string(),
        index.to_string(),
    )
}

/// Whether `cause` is a symlink loop: `ELOOP`, or `ERROR_CANT_RESOLVE_FILENAME` on Windows.
pub fn is_link_loop(cause: &std::io::Error) -> bool {
    #[cfg(unix)]
    let code = libc::ELOOP;
    #[cfg(windows)]
    let code = 1921;
    cause.raw_os_error() == Some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_keeps_its_identity_when_renamed_and_another_file_has_its_own() {
        let folder = tempfile::tempdir().expect("folder");
        let (first, second, moved) = (
            folder.path().join("a"),
            folder.path().join("b"),
            folder.path().join("c"),
        );
        std::fs::write(&first, "a").expect("write");
        std::fs::write(&second, "b").expect("write");
        let identity_of =
            |path: &Path| identity(path, &std::fs::symlink_metadata(path).expect("stat"));
        let kept = identity_of(&first);
        assert!(!kept.0.is_empty() && !kept.1.is_empty());
        assert_ne!(kept, identity_of(&second));
        std::fs::rename(&first, &moved).expect("rename");
        assert_eq!(identity_of(&moved), kept);
    }
}
