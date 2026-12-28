//! The programs the bridge runs by name, and ending one with what it started.
//!
//! On macOS and Linux a program that is ended is asked to (`SIGTERM`), and a group of processes
//! ends as one. Windows has neither for programs with no window, so there the processes a program
//! started are looked up and ended (`windows`).

use std::path::{Path, PathBuf};
use std::process::Child;

#[cfg(windows)]
mod windows;

/// What a program's file can end with. A person's own are found as their shell finds them:
/// npm's are scripts (`npx.cmd`).
const ENDINGS: &[&str] = if cfg!(windows) {
    &[".exe", ".cmd"]
} else {
    &[""]
};

/// The program named `name` in a folder of the `PATH`.
pub(crate) fn on_path(name: &str) -> Option<PathBuf> {
    folders().find_map(|folder| in_folder(&folder, name, ENDINGS))
}

/// The program named `name` on the `PATH` that another program can start as it is: no script,
/// which on Windows only a shell runs.
pub(crate) fn on_path_whole(name: &str) -> Option<PathBuf> {
    folders().find_map(|folder| in_folder(&folder, name, &ENDINGS[..1]))
}

/// The folders of the `PATH`. An empty part of it, as two separators in a row make, is the folder
/// the program is started in, and so is any that is not a whole path: the session's, which may be
/// from someone else and hold a program by any name.
fn folders() -> impl Iterator<Item = PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let folders: Vec<PathBuf> = std::env::split_paths(&path).collect();
    folders.into_iter().filter(|folder| folder.is_absolute())
}

/// Leaves nothing but those folders in the `PATH` of this program and of all it starts. A program
/// run by name in the session's folder, as the `node` the first line of many asks for, would be
/// that folder's own otherwise. For the program's start, while nothing else reads its variables.
pub fn whole_path() {
    // Each came out of a path that is put together the same way. One that is there and empty means
    // that folder too, where none at all means the system's.
    match std::env::join_paths(folders()) {
        Ok(path) if !path.is_empty() => std::env::set_var("PATH", path),
        _ => std::env::remove_var("PATH"),
    }
}

fn in_folder(folder: &Path, name: &str, endings: &[&str]) -> Option<PathBuf> {
    let named = endings
        .iter()
        .map(|ending| folder.join(format!("{name}{ending}")));
    named.into_iter().find(|program| program.is_file())
}

/// The system's own program `name`. On Windows it is named by its whole path: another of the same
/// name may come before it on the `PATH`, as Git's `tar` does, which opens no zip and takes the
/// `C:` of a path for another computer.
pub(crate) fn of_the_system(name: &str) -> PathBuf {
    if cfg!(windows) {
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        return Path::new(&root)
            .join("System32")
            .join(format!("{name}.exe"));
    }
    on_path(name).unwrap_or_else(|| Path::new("/usr/bin").join(name))
}

/// Asks `child`, which has not been waited for, to end, as a terminal's Control-C would, so that
/// it ends what it started too.
#[cfg(unix)]
pub(crate) fn ask_to_end(child: &mut Child) {
    let Ok(number) = libc::pid_t::try_from(child.id()) else {
        return;
    };
    // SAFETY: `kill` takes two numbers and touches no memory. The process is this one's child and
    // has not been waited for, so the number names it and nothing else.
    unsafe {
        libc::kill(number, libc::SIGTERM);
    }
}

/// Ends `child`, which has not been waited for, and what it started.
#[cfg(windows)]
pub(crate) fn ask_to_end(child: &mut Child) {
    let _ = child.kill();
    windows::end_started_by(child.id());
}

/// Has what this program starts, and what that starts, end with it (`end`).
pub(crate) fn begin() {
    // SAFETY: `setpgid` takes two numbers and touches no memory; 0 and 0 are this process and a
    // group of its own.
    #[cfg(unix)]
    unsafe {
        libc::setpgid(0, 0);
    }
}

/// Ends this program and everything it started.
pub(crate) fn end() -> ! {
    // SAFETY: `kill` takes two numbers and touches no memory. 0 is this process's own group.
    #[cfg(unix)]
    unsafe {
        libc::kill(0, libc::SIGTERM);
    }
    #[cfg(windows)]
    windows::end_started_by(std::process::id());
    std::process::exit(1)
}

/// Fills `bytes` at random, as the system makes what nobody can guess.
pub(crate) fn random(bytes: &mut [u8]) -> std::io::Result<()> {
    #[cfg(unix)]
    return std::io::Read::read_exact(&mut std::fs::File::open("/dev/urandom")?, bytes);
    #[cfg(windows)]
    windows::random(bytes)
}

/// `path` as the system resolves it, or as it is when it can't be. On Windows without the `\\?\`
/// the system puts before it, which few programs read and nobody writes.
pub fn resolved(path: &Path) -> PathBuf {
    plain(&path.canonicalize().unwrap_or_else(|_| path.to_owned()))
}

/// `path` as it is told to another program or to the system: on Windows without the `\\?\` of a
/// path the system resolved. `cmd` works in no such folder, and the shell's own calls and many
/// programs find no such file.
pub fn plain(path: &Path) -> PathBuf {
    let plain = cfg!(windows).then(|| path.to_str().and_then(plainly));
    plain.flatten().map_or_else(|| path.to_owned(), Into::into)
}

/// The Windows path `resolved` without its `\\?\`; `None` for one that has none, or that means
/// something else without it.
pub fn plainly(resolved: &str) -> Option<String> {
    let after = resolved.strip_prefix(r"\\?\")?;
    if let Some(share) = after.strip_prefix(r"UNC\") {
        return Some(format!(r"\\{share}"));
    }
    matches!(after.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic())
        .then(|| after.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_program_is_found_by_the_first_ending_its_folder_has() {
        let folder = tempfile::tempdir().expect("folder");
        let at = |name: &str| folder.path().join(name);
        std::fs::write(at("npx"), "").expect("a script for another shell");
        std::fs::write(at("npx.cmd"), "").expect("a script");
        let windows = &[".exe", ".cmd"];
        let found = |name, endings| in_folder(folder.path(), name, endings);
        assert_eq!(found("npx", windows), Some(at("npx.cmd")));
        assert_eq!(found("npx", &windows[..1]), None);
        assert_eq!(found("npx", &[""]), Some(at("npx")));
        std::fs::write(at("npx.exe"), "").expect("a program");
        assert_eq!(found("npx", windows), Some(at("npx.exe")));
    }

    #[test]
    fn a_resolved_windows_path_is_as_a_person_writes_it() {
        assert_eq!(plainly(r"\\?\C:\a b").as_deref(), Some(r"C:\a b"));
        assert_eq!(
            plainly(r"\\?\UNC\server\share\a").as_deref(),
            Some(r"\\server\share\a")
        );
        assert_eq!(plainly(r"\\?\Volume{1}\a"), None);
        assert_eq!(plainly(r"C:\a"), None);
    }

    #[test]
    fn what_is_random_is_not_the_same_twice() {
        let (mut one, mut other) = ([0; 16], [0; 16]);
        random(&mut one).expect("random");
        random(&mut other).expect("random");
        assert_ne!(one, other);
    }
}
