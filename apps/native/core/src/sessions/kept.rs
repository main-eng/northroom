//! Where a session's keeper is: the small program that holds its shell open while the app
//! quits, updates or crashes (ADR-0017). Each session has a socket of its own in the app's
//! folder, named from the drive it belongs to and its id, so the app that starts next finds
//! the keepers the last one left by looking where it would put them.

use crate::terminal::Keep;
use std::path::{Path, PathBuf};

/// The keeper's program, beside the app's own.
#[cfg(unix)]
const PROGRAM: &str = "northroom-keeper";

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
#[cfg(unix)]
fn program() -> Option<PathBuf> {
    let program = std::env::current_exe().ok()?.parent()?.join(PROGRAM);
    program.is_file().then_some(program)
}

/// The keeper for session `id` of the drive whose app data is `metadata`, listening in
/// `keepers`. `None` where sessions end with the app: on Windows, in a check that named no
/// folder for keepers, in a build without the keeper's program, and where the socket's path
/// would be longer than the system takes.
#[cfg(unix)]
pub fn keep_of(keepers: Option<&Path>, metadata: &Path, id: &str) -> Option<Keep> {
    let socket = socket(keepers?, metadata, id);
    northroom_keeper::link::reachable(&socket).then_some(())?;
    Some(Keep {
        program: program()?,
        socket,
    })
}

#[cfg(not(unix))]
pub fn keep_of(_: Option<&Path>, _: &Path, _: &str) -> Option<Keep> {
    None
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

    #[cfg(unix)]
    #[test]
    fn no_keeper_where_none_can_listen() {
        // A check names no folder for keepers; a path too long can't be listened at.
        assert_eq!(keep_of(None, Path::new("/data"), "session-1"), None);
        let long = PathBuf::from(format!("/{}", "k".repeat(100)));
        assert_eq!(keep_of(Some(&long), Path::new("/data"), "session-1"), None);
    }
}
