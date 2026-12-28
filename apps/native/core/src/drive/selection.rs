//! Which folder on this computer is the drive. The choice is the settings file's `drive`
//! (`file::DRIVE`), which the person or their agent may also edit. It is read at
//! launch. Choosing another folder never moves either folder's files.

use crate::settings::file;
use crate::strings::{self, key};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selection {
    /// No folder has been chosen yet.
    Unconfigured,
    Ready(PathBuf),
    /// The chosen folder cannot be used now: gone, moved, or on a drive that is not connected.
    Unavailable(PathBuf),
}

/// Whether `directory` is a real folder, at its own path, that can be read and written.
fn is_usable(directory: &Path) -> bool {
    let at_own_path = fs::canonicalize(directory).is_ok_and(|resolved| resolved == directory);
    at_own_path && takes_files(directory) && fs::read_dir(directory).is_ok()
}

/// Whether `directory` is a folder that files can be added to.
#[cfg(not(windows))]
fn takes_files(directory: &Path) -> bool {
    fs::metadata(directory).is_ok_and(|stat| stat.is_dir() && !stat.permissions().readonly())
}

/// Whether `directory` is a folder that files can be added to. Windows marks a folder read-only to
/// say that it has an icon or a name of its own, as Documents, Desktop and Downloads have on every
/// computer, and files are added to it all the same. So the system is asked for leave to add one,
/// which adds none.
#[cfg(windows)]
fn takes_files(directory: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt;
    use windows::Win32::Storage::FileSystem::{FILE_ADD_FILE, FILE_FLAG_BACKUP_SEMANTICS};
    let asked = fs::OpenOptions::new()
        .access_mode(FILE_ADD_FILE.0)
        // A folder is opened with this alone.
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(directory);
    asked.is_ok_and(|opened| opened.metadata().is_ok_and(|stat| stat.is_dir()))
}

/// The folder chosen on this device, as the settings file `file` records it. A leading `~`
/// means the home folder, since people write paths that way by hand.
pub fn read(file: &Path) -> Selection {
    let chosen = file::read(file)
        .ok()
        .and_then(|mut settings| settings.remove(file::DRIVE))
        .and_then(|drive| drive.as_str().map(expand_home))
        .filter(|directory| directory.is_absolute())
        .map(as_resolved);
    match chosen {
        None => Selection::Unconfigured,
        Some(directory) if is_usable(&directory) => Selection::Ready(directory),
        Some(directory) => Selection::Unavailable(directory),
    }
}

/// `written` as the system resolves it when that is the same path, written as nobody writes one by
/// hand (`\\?\C:\Work` for `C:\Work`, on Windows): the drive is known by it. Any other as it is.
fn as_resolved(written: PathBuf) -> PathBuf {
    match fs::canonicalize(&written) {
        Ok(resolved) if northroom_bridge::plain(&resolved) == written => resolved,
        _ => written,
    }
}

fn expand_home(written: &str) -> PathBuf {
    match written.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with(['/', '\\']) => {
            match crate::paths::home() {
                Some(home) => home.join(rest.trim_start_matches(['/', '\\'])),
                None => PathBuf::from(written),
            }
        }
        _ => PathBuf::from(written),
    }
}

/// Makes `directory` the drive, stored by its canonical path so a symlink and its target are
/// the same choice. Fails, with a message in `language`, unless it is a readable and writable
/// folder.
pub fn choose(file: &Path, directory: &Path, language: &str) -> Result<PathBuf, String> {
    let resolved = fs::canonicalize(directory)
        .map_err(|_| strings::text(language, key::ONBOARDING_FOLDER_GONE).to_owned())?;
    if !is_usable(&resolved) {
        return Err(strings::text(language, key::ONBOARDING_FOLDER_UNUSABLE).to_owned());
    }
    file::write(
        file,
        file::DRIVE,
        serde_json::Value::String(resolved.to_string_lossy().into_owned()),
    )
    .map_err(|cause| cause.to_string())?;
    Ok(resolved)
}

/// The folder under the app's folder that holds each drive's app data (`metadata_directory`).
const DRIVES: &str = "drives";

/// The app data of every drive kept under `support` (`metadata_directory`), opened since or
/// not; none when there are none.
pub fn metadata_directories(support: &Path) -> Vec<PathBuf> {
    let Ok(listed) = std::fs::read_dir(support.join(DRIVES)) else {
        return Vec::new();
    };
    let folders = listed
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()));
    folders.map(|entry| entry.path()).collect()
}

/// Where the app keeps per-drive state, such as how the view was left: a folder under
/// `support` named from the drive's path, so two drives never share one.
pub fn metadata_directory(support: &Path, directory: &Path) -> PathBuf {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in directory.to_string_lossy().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    support.join(DRIVES).join(format!("{hash:016x}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_choice_is_kept_and_a_folder_that_has_gone_is_unavailable() {
        let support = tempfile::tempdir().expect("support");
        let settings = support.path().join("northroom").join("settings.json");
        let drive = tempfile::tempdir().expect("drive");
        assert_eq!(read(&settings), Selection::Unconfigured);

        let chosen = choose(&settings, drive.path(), "en").expect("choose");
        assert_eq!(read(&settings), Selection::Ready(chosen.clone()));
        let by_hand = northroom_bridge::plain(&chosen);
        file::write(&settings, file::DRIVE, by_hand.to_string_lossy().into())
            .expect("written by hand");
        assert_eq!(read(&settings), Selection::Ready(chosen.clone()));
        assert!(choose(&settings, &drive.path().join("missing"), "en").is_err());
        assert_eq!(
            read(&settings),
            Selection::Ready(chosen.clone()),
            "a refused choice changes nothing"
        );

        let other = tempfile::tempdir().expect("other");
        assert_ne!(
            metadata_directory(support.path(), &chosen),
            metadata_directory(support.path(), other.path())
        );
        drop(drive);
        assert_eq!(read(&settings), Selection::Unavailable(by_hand));
    }

    #[test]
    fn a_drive_written_by_hand_is_read_with_its_home_folder() {
        let folder = tempfile::tempdir().expect("folder");
        let settings = folder.path().join("settings.json");
        fs::write(&settings, "{ \"drive\": \"relative/path\" }").expect("relative");
        assert_eq!(
            read(&settings),
            Selection::Unconfigured,
            "only a whole path is a drive"
        );
        assert_eq!(
            expand_home("~/Northroom"),
            PathBuf::from(std::env::var_os("HOME").expect("home")).join("Northroom")
        );
        assert_eq!(expand_home("/a/~b"), PathBuf::from("/a/~b"));
        assert_eq!(expand_home("~other/x"), PathBuf::from("~other/x"));
    }

    /// Documents, Desktop and Downloads are, on every computer with Windows.
    #[cfg(windows)]
    #[test]
    fn a_folder_windows_marks_read_only_is_a_drive() {
        let support = tempfile::tempdir().expect("support");
        let settings = support.path().join("settings.json");
        let documents = tempfile::tempdir().expect("documents");
        let mark = |marked: bool| {
            let mut kept = fs::metadata(documents.path()).expect("it").permissions();
            kept.set_readonly(marked);
            fs::set_permissions(documents.path(), kept).expect("marked");
        };
        mark(true);
        let chosen = choose(&settings, documents.path(), "en");
        let kept = read(&settings);
        // One that is marked is not removed after the test.
        mark(false);
        assert_eq!(kept, Selection::Ready(chosen.expect("chosen")));
    }

    #[test]
    fn a_file_is_not_a_drive() {
        let support = tempfile::tempdir().expect("support");
        let file = support.path().join("notes.txt");
        fs::write(&file, b"x").expect("file");
        assert!(choose(&support.path().join("settings.json"), &file, "en").is_err());
    }
}
