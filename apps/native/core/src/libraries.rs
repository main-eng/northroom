//! Where Windows looks for a library that a program names without its folder. It looks in the
//! folder the program was started in too, and in those of the search path. The app is started in
//! the folder of a file it is opened with, which may hold a library somebody put there to be found.
//! The terminal's emulator names one so (`conpty.dll`) each time a session starts.

use windows::Win32::System::LibraryLoader::{
    SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS,
};

/// Has a library that is named without its folder looked for beside the app and among Windows's
/// own, and nowhere else.
pub(crate) fn only_ours_and_the_systems() {
    // SAFETY: only sets where this process looks for libraries from here on.
    if let Err(why) = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) } {
        eprintln!("libraries\tany folder's may be loaded: {why}");
    }
}

#[cfg(test)]
mod tests {
    use windows::core::w;
    use windows::Win32::Foundation::FreeLibrary;
    use windows::Win32::System::LibraryLoader::LoadLibraryW;

    const IN_THE_FOLDER: &str = "NR_IN_THE_FOLDER";

    fn is_loaded() -> bool {
        // SAFETY: loads a copy of a library of the system's, and lets it go.
        unsafe {
            let loaded = LoadLibraryW(w!("northroom-planted.dll"));
            loaded.is_ok_and(|library| FreeLibrary(library).is_ok())
        }
    }

    /// Where libraries are looked for is the whole process's, and so is the folder it is in: this
    /// starts itself again in the folder.
    #[test]
    fn a_library_in_the_folder_the_app_is_opened_in_is_not_loaded() {
        if std::env::var_os(IN_THE_FOLDER).is_some() {
            assert!(is_loaded(), "Windows would load it");
            super::only_ours_and_the_systems();
            assert!(!is_loaded());
            return;
        }
        let folder = tempfile::tempdir().expect("a folder");
        let system = std::env::var_os("SystemRoot").expect("Windows");
        let any = std::path::Path::new(&system).join("System32/version.dll");
        std::fs::copy(any, folder.path().join("northroom-planted.dll")).expect("a library");
        let ran = std::process::Command::new(std::env::current_exe().expect("this program"))
            .args(["--exact", "--nocapture"])
            .arg("libraries::tests::a_library_in_the_folder_the_app_is_opened_in_is_not_loaded")
            .env(IN_THE_FOLDER, "1")
            .current_dir(folder.path())
            .output()
            .expect("it runs");
        let said = String::from_utf8_lossy(&ran.stdout);
        assert!(ran.status.success() && said.contains("1 passed"), "{said}");
    }
}
