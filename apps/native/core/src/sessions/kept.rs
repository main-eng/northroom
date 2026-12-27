//! Where a session's keeper is: the small program that holds its shell open while the app
//! quits, updates or crashes (ADR-0017). Each session has a socket of its own in the app's
//! folder, named from the drive it belongs to and its id, so the app that starts next finds
//! the keepers the last one left by looking where it would put them.
//!
//! Windows lets nobody replace a program that runs, and an update puts the next version of the app
//! in this one's place while the sessions run on. So what a session runs of the app's own, its
//! keeper and its agent's bridge, runs there from a copy beside the sockets (`outlasting`).

use crate::terminal::Keep;
use std::path::{Path, PathBuf};

/// The keeper's program, beside the app's own.
const PROGRAM: &str = if cfg!(windows) {
    "northroom-keeper.exe"
} else {
    "northroom-keeper"
};

/// A name for `text` that is the same on every launch and every version: FNV-1a, 64 bits.
fn name_of(parts: &[&[u8]]) -> u64 {
    let mut name: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in parts.iter().flat_map(|part| part.iter().chain(&[0u8])) {
        name ^= u64::from(*byte);
        name = name.wrapping_mul(0x0000_0100_0000_01b3);
    }
    name
}

/// The socket in `keepers` for session `id` of the drive whose app data is `metadata`.
pub fn socket(keepers: &Path, metadata: &Path, id: &str) -> PathBuf {
    let name = name_of(&[metadata.as_os_str().as_encoded_bytes(), id.as_bytes()]);
    keepers.join(format!("{name:016x}.sock"))
}

/// The keeper's program, when it is where the app's own is.
fn program() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?.parent()?.join(PROGRAM);
    program.is_file().then_some(program)
}

/// What `program`, one of the app's own that a session runs, is run from to outlast this version of
/// the app: itself.
#[cfg(unix)]
pub(super) fn outlasting(_: &Path, program: PathBuf) -> PathBuf {
    program
}

/// What `program`, one of the app's own that a session runs, is run from to outlast this version of
/// the app: a copy in `keepers`, or itself where none can be made.
#[cfg(windows)]
pub(super) fn outlasting(keepers: &Path, program: PathBuf) -> PathBuf {
    type Copies = std::collections::BTreeMap<PathBuf, PathBuf>;
    static COPIED: std::sync::Mutex<Copies> = std::sync::Mutex::new(Copies::new());
    let mut copied = crate::Relock::relock(&COPIED);
    if let Some(copy) = copied.get(&program).filter(|copy| copy.is_file()) {
        return copy.clone();
    }
    match copied_into(keepers, &program) {
        Ok(copy) => {
            copied.insert(program, copy.clone());
            copy
        }
        Err(error) => {
            eprintln!("sessions\t{} was not copied: {error}", program.display());
            program
        }
    }
}

/// The copy of `program` in `folder`, made when it isn't there. It has the program's name, by which
/// it is known among others that run, in a folder named from what it holds: each version has its
/// own. Those of other versions are removed once nothing runs them.
#[cfg(any(windows, test))]
fn copied_into(folder: &Path, program: &Path) -> std::io::Result<PathBuf> {
    let holds = std::fs::read(program)?;
    let (Some(name), Some(stem)) = (program.file_name(), program.file_stem()) else {
        return Err(std::io::ErrorKind::InvalidInput.into());
    };
    let versions = format!("{}-", stem.to_string_lossy());
    let own = folder.join(format!("{versions}{:016x}", name_of(&[&holds])));
    std::fs::create_dir_all(&own)?;
    for other in std::fs::read_dir(folder)?.flatten() {
        let named = other.file_name();
        let is_one = named
            .to_str()
            .is_some_and(|name| name.starts_with(&versions));
        if is_one && other.path() != own {
            // One that runs stays: Windows refuses.
            let _ = std::fs::remove_dir_all(other.path());
        }
    }
    let copy = own.join(name);
    if std::fs::read(&copy).is_ok_and(|there| there == holds) {
        return Ok(copy);
    }
    let whole = own.join(format!("{}.part", std::process::id()));
    std::fs::write(&whole, &holds)?;
    std::fs::rename(&whole, &copy)?;
    Ok(copy)
}

/// The keeper for session `id` of the drive whose app data is `metadata`, listening in
/// `keepers`. `None` where sessions end with the app: in a check that named no folder for
/// keepers, in a build without the keeper's program, and where the socket's path would be longer
/// than the system takes.
pub fn keep_of(keepers: Option<&Path>, metadata: &Path, id: &str) -> Option<Keep> {
    let keepers = keepers?;
    let socket = socket(keepers, metadata, id);
    northroom_keeper::link::reachable(&socket).then_some(())?;
    Some(Keep {
        program: outlasting(keepers, program()?),
        socket,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_s_socket_is_its_own_and_the_same_every_time() {
        let keepers = Path::new("/k");
        let one = socket(keepers, Path::new("/data/a"), "session-1");
        // Pinned: a keeper left by one version is found by the next.
        assert_eq!(one, Path::new("/k/b3cca1fd247d67f0.sock"));
        assert_ne!(one, socket(keepers, Path::new("/data/a"), "session-2"));
        assert_ne!(one, socket(keepers, Path::new("/data/b"), "session-1"));
        // The drive and the id are kept apart: neither runs into the other.
        assert_ne!(
            socket(keepers, Path::new("/data/a1"), "2"),
            socket(keepers, Path::new("/data/a"), "12")
        );
    }

    #[test]
    fn each_version_of_a_program_has_its_own_copy_and_an_old_one_goes() {
        let folder = tempfile::tempdir().expect("a folder");
        let (program, copies) = (folder.path().join("keeper.exe"), folder.path().join("k"));
        std::fs::write(&program, "one").expect("a program");
        let first = copied_into(&copies, &program).expect("copied");
        assert!(first.ends_with("keeper.exe"));
        std::fs::write(copies.join("abc.sock"), "").expect("a session's");
        let bridge = folder.path().join("bridge.exe");
        std::fs::write(&bridge, "another").expect("a program");
        let bridge = copied_into(&copies, &bridge).expect("copied");
        assert_eq!(copied_into(&copies, &program).expect("there"), first);
        // One that was cut short is made again.
        std::fs::write(&first, "o").expect("cut short");
        assert_eq!(copied_into(&copies, &program).expect("again"), first);
        assert_eq!(std::fs::read(&first).expect("read"), b"one");
        std::fs::write(&program, "two").expect("the next version");
        let second = copied_into(&copies, &program).expect("copied");
        assert_ne!(first, second);
        assert!(!first.exists() && copies.join("abc.sock").exists() && bridge.exists());
        assert_eq!(std::fs::read_dir(&copies).expect("listed").count(), 3);
        // Nothing half written is left beside it.
        let beside = std::fs::read_dir(second.parent().expect("its folder"));
        assert_eq!(beside.expect("listed").count(), 1);
    }

    #[test]
    fn no_keeper_where_none_can_listen() {
        // A check names no folder for keepers; a path too long can't be listened at.
        assert_eq!(keep_of(None, Path::new("/data"), "session-1"), None);
        let long = PathBuf::from(format!("/{}", "k".repeat(100)));
        assert_eq!(keep_of(Some(&long), Path::new("/data"), "session-1"), None);
    }
}
