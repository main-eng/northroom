//! The folders the first run offers a person's work to live in.

use std::path::{Path, PathBuf};

/// The folder of the person's documents under `home`, where there is one. A Linux desktop may name
/// another in its own settings, and Windows has it elsewhere once OneDrive keeps it.
pub fn documents(home: &Path) -> Option<PathBuf> {
    let named = if cfg!(target_os = "linux") {
        std::fs::read_to_string(home.join(".config/user-dirs.dirs"))
            .ok()
            .and_then(|dirs| named_documents(&dirs, home))
    } else {
        known_documents(home)
    };
    let documents = named.unwrap_or_else(|| home.join("Documents"));
    (documents != home && documents.is_dir()).then_some(documents)
}

/// Where Windows says the documents of the person whose home is `home` are.
#[cfg(windows)]
fn known_documents(home: &Path) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    if crate::paths::home()? != home {
        return None;
    }
    // SAFETY: the system hands over a NUL-terminated path in memory of its own, which is read
    // whole and then freed once.
    unsafe {
        let named = SHGetKnownFolderPath(&FOLDERID_Documents, KF_FLAG_DEFAULT, None).ok()?;
        let path = std::ffi::OsString::from_wide(named.as_wide());
        CoTaskMemFree(Some(named.0.cast_const().cast()));
        Some(path.into())
    }
}

#[cfg(not(windows))]
fn known_documents(_: &Path) -> Option<PathBuf> {
    None
}

/// The documents folder a desktop's `user-dirs.dirs` names: `XDG_DOCUMENTS_DIR="$HOME/Dokumente"`.
fn named_documents(dirs: &str, home: &Path) -> Option<PathBuf> {
    let named = dirs
        .lines()
        .find_map(|line| line.trim().strip_prefix("XDG_DOCUMENTS_DIR="))?;
    let named = named.trim().trim_matches('"');
    match named.strip_prefix("$HOME/") {
        Some(rest) => Some(home.join(rest)),
        None => Some(PathBuf::from(named)).filter(|path| path.is_absolute()),
    }
}

/// What the folder `at` is called.
pub fn called(at: &Path) -> String {
    let name = at.file_name().unwrap_or(at.as_os_str());
    name.to_string_lossy().into_owned()
}

/// Whether `folder` is the person's `home`, or has it somewhere inside.
pub fn holds(folder: &Path, home: &Path) -> bool {
    let home = std::fs::canonicalize(home).unwrap_or_else(|_| home.to_owned());
    home.starts_with(folder)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_is_offered_only_where_there_is_one() {
        let home = tempfile::tempdir().expect("home");
        assert_eq!(documents(home.path()), None);
        let at = home.path().join("Documents");
        std::fs::create_dir(&at).expect("documents");
        assert_eq!(documents(home.path()), Some(at.clone()));
        assert_eq!(called(&at), "Documents");
    }

    // Only a Linux desktop has the file, and `/data` is no whole path on Windows.
    #[cfg(unix)]
    #[test]
    fn a_desktop_in_another_language_names_its_own() {
        let home = Path::new("/home/ada");
        let dirs = "# made by the desktop\nXDG_MUSIC_DIR=\"$HOME/Musik\"\nXDG_DOCUMENTS_DIR=\"$HOME/Dokumente\"\n";
        assert_eq!(named_documents(dirs, home), Some(home.join("Dokumente")));
        let elsewhere = "XDG_DOCUMENTS_DIR=\"/data/papers\"";
        assert_eq!(
            named_documents(elsewhere, home),
            Some(PathBuf::from("/data/papers"))
        );
        assert_eq!(named_documents("XDG_DOCUMENTS_DIR=\"papers\"", home), None);
        assert_eq!(named_documents("", home), None);
    }

    #[test]
    fn the_home_folder_and_those_around_it_hold_everything() {
        let home = tempfile::tempdir().expect("home");
        let resolved = std::fs::canonicalize(home.path()).expect("home");
        let work = resolved.join("Work");
        std::fs::create_dir(&work).expect("work");
        assert!(holds(&resolved, home.path()));
        assert!(holds(resolved.parent().expect("around it"), home.path()));
        let root = resolved.ancestors().last().expect("the disk's own folder");
        assert!(holds(root, home.path()));
        assert!(!holds(&work, home.path()));
    }
}
