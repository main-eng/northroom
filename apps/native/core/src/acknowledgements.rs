//! The acknowledgements a release carries: the license of every package and work its programs
//! are built from, written for each system by `tools/acknowledgements` into
//! `apps/native/acknowledgements/` and copied into the release as `Acknowledgments.txt` by the
//! package scripts. Help ▸ Acknowledgments opens the file in the system's own viewer: it is the
//! app's file, not one of the drive's, and the app shows only the drive's (ADR-0002).

use std::path::{Path, PathBuf};

/// The file's name in a release.
pub const FILE_NAME: &str = "Acknowledgments.txt";

/// This system's file in the source, for a build run from its build folder.
const SOURCE: &str = if cfg!(target_os = "macos") {
    "mac.txt"
} else if cfg!(target_os = "windows") {
    "windows.txt"
} else {
    "linux.txt"
};

/// The acknowledgements of a release whose programs are in `folder`: `Contents/Resources` in a
/// Mac bundle (from `Contents/MacOS`), `Resources` beside the programs on Windows and Linux.
/// `None` when neither holds them.
pub fn beside(folder: &Path) -> Option<PathBuf> {
    [folder.join("../Resources"), folder.join("Resources")]
        .into_iter()
        .map(|resources| resources.join(FILE_NAME))
        .find(|file| file.is_file())
}

/// The running program's acknowledgements: its release's, else this system's in the source.
pub fn file() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|program| program.canonicalize().ok())
        .and_then(|program| beside(program.parent()?))
        .unwrap_or_else(|| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../acknowledgements")
                .join(SOURCE)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mac_bundle_keeps_them_in_its_resources() {
        let dir = tempfile::tempdir().unwrap();
        let programs = dir.path().join("Northroom.app/Contents/MacOS");
        let resources = dir.path().join("Northroom.app/Contents/Resources");
        std::fs::create_dir_all(&programs).unwrap();
        std::fs::create_dir_all(&resources).unwrap();
        std::fs::write(resources.join(FILE_NAME), "MIT").unwrap();
        let found = beside(&programs).unwrap();
        assert_eq!(std::fs::read_to_string(found).unwrap(), "MIT");
    }

    #[test]
    fn windows_and_linux_keep_them_beside_the_programs() {
        let dir = tempfile::tempdir().unwrap();
        let resources = dir.path().join("Resources");
        std::fs::create_dir_all(&resources).unwrap();
        std::fs::write(resources.join(FILE_NAME), "MIT").unwrap();
        assert_eq!(beside(dir.path()), Some(resources.join(FILE_NAME)));
    }

    #[test]
    fn a_build_folder_has_none_and_the_source_has_this_systems() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(beside(dir.path()), None);
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../acknowledgements")
            .join(SOURCE);
        assert!(
            source.is_file(),
            "{} is written by tools/acknowledgements",
            source.display()
        );
    }
}
