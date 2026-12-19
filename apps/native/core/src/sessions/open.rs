//! The sessions a drive has open (ADR-0005). A session is not a file: it has an id of its own
//! and the folder its shell runs in, and nothing is written into the person's folders. The
//! list is kept in the drive's app data, so the sessions open at one quit come back at the
//! next launch. It is read strictly: a file that does not parse counts as empty.
//!
//! A later version that keeps more about a session adds a field with a default, so a list this
//! version wrote still reads.

use crate::terminal::launch::Elsewhere;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// The list's file in the drive's app data.
const FILE: &str = "sessions.json";
/// The list of ended conversations that versions up to 1.5.6 kept beside it, for a Recent
/// group the sessions list no longer has.
const RECENT_FILE: &str = "recent-conversations.json";
/// What every session's id starts with, before its number.
const ID_PREFIX: &str = "session-";

/// One open session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Session {
    /// Unique among the sessions this drive ever opened, and the same after a relaunch.
    pub id: String,
    /// The folder its shell runs in.
    pub folder: PathBuf,
    /// The session on another computer it shows, in place of a shell of this one's.
    #[serde(default)]
    pub far: Option<Elsewhere>,
    /// What it is called until it reports a task, an agent runs in it or, for a plain shell,
    /// its program or folder names it (`sessions::name_of`): the terminal word for a session of
    /// this computer, and for one of another computer its name there with that computer's.
    pub title: String,
}

/// A drive's open sessions, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Open {
    /// The number the next session's id takes.
    next: u64,
    sessions: Vec<Session>,
}

impl Open {
    /// The sessions kept in `metadata`, the drive's app data; none when nothing was kept or
    /// what was kept does not parse.
    pub fn read(metadata: &Path) -> Self {
        std::fs::read_to_string(metadata.join(FILE))
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    /// Deletes from `metadata` the file of ended conversations an earlier version kept there
    /// (`RECENT_FILE`). Nothing reads it now; with none there, nothing happens.
    pub fn forget_recent_conversations(metadata: &Path) {
        match std::fs::remove_file(metadata.join(RECENT_FILE)) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                eprintln!("the earlier list of recent conversations was not deleted: {error}");
            }
            _ => {}
        }
    }

    /// Keeps the list in `metadata`, whole or not at all.
    pub fn keep(&self, metadata: &Path) -> std::io::Result<()> {
        let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        std::fs::create_dir_all(metadata)?;
        let staged = metadata.join(format!("{FILE}.writing"));
        std::fs::write(&staged, text)?;
        std::fs::rename(staged, metadata.join(FILE))
    }

    /// Opens a session in `folder`, called `title`.
    pub fn start(&mut self, folder: PathBuf, title: &str) -> &Session {
        self.push(folder, None, title)
    }

    /// Opens a session that shows `far`, a session of another computer, called `title` here.
    /// `folder` is the drive's own, as it runs no shell on this computer.
    pub fn start_far(&mut self, folder: PathBuf, far: Elsewhere, title: &str) -> &Session {
        self.push(folder, Some(far), title)
    }

    fn push(&mut self, folder: PathBuf, far: Option<Elsewhere>, title: &str) -> &Session {
        let id = format!("{ID_PREFIX}{}", self.next);
        self.next += 1;
        self.sessions.push(Session {
            id,
            folder,
            far,
            title: title.to_owned(),
        });
        self.sessions.last().expect("the session just pushed")
    }

    pub fn get(&self, id: &str) -> Option<&Session> {
        self.sessions.iter().find(|session| session.id == id)
    }

    /// The session that shows `far`.
    pub fn showing(&self, far: &Elsewhere) -> Option<&Session> {
        self.sessions
            .iter()
            .find(|session| session.far.as_ref() == Some(far))
    }

    /// Ends the session `id`. Returns whether it was open.
    pub fn end(&mut self, id: &str) -> bool {
        let before = self.sessions.len();
        self.sessions.retain(|session| session.id != id);
        self.sessions.len() != before
    }

    pub fn all(&self) -> &[Session] {
        &self.sessions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recent_conversations_an_earlier_version_kept_are_deleted_and_nothing_else_is() {
        let metadata = tempfile::tempdir().expect("metadata");
        let mut open = Open::default();
        open.start(PathBuf::from("/drive"), "Terminal");
        open.keep(metadata.path()).expect("kept");
        let earlier = metadata.path().join(RECENT_FILE);
        std::fs::write(&earlier, "{}").expect("an earlier version's list");
        Open::forget_recent_conversations(metadata.path());
        assert!(!earlier.exists());
        assert_eq!(Open::read(metadata.path()), open);
        // With none there, nothing happens.
        Open::forget_recent_conversations(metadata.path());
    }

    #[test]
    fn sessions_keep_their_ids_through_a_relaunch_and_an_ended_ones_id_is_not_reused() {
        let metadata = tempfile::tempdir().expect("metadata");
        let mut open = Open::read(metadata.path());
        assert!(open.all().is_empty());
        let first = open
            .start(PathBuf::from("/drive/Films"), "Terminal")
            .id
            .clone();
        let second = open.start(PathBuf::from("/drive"), "Terminal").id.clone();
        assert_eq!(
            (first.as_str(), second.as_str()),
            ("session-0", "session-1")
        );
        assert!(open.end(&second) && !open.end(&second));
        open.keep(metadata.path()).expect("kept");

        let mut again = Open::read(metadata.path());
        assert_eq!(again, open);
        assert_eq!(
            again.get(&first).map(|session| session.folder.as_path()),
            Some(Path::new("/drive/Films"))
        );
        assert_eq!(
            again.start(PathBuf::from("/drive"), "Terminal").id,
            "session-2"
        );
    }

    #[test]
    fn a_session_of_another_computer_is_found_by_what_it_shows() {
        let far = Elsewhere {
            computer: "ab12".to_owned(),
            session: "one".to_owned(),
        };
        let mut open = Open::default();
        let id = open
            .start_far(PathBuf::from("/drive"), far.clone(), "Shell on Studio")
            .id
            .clone();
        assert_eq!(
            open.showing(&far).map(|session| session.id.as_str()),
            Some(&*id)
        );
        assert_eq!(
            open.get(&id).map(|session| session.title.as_str()),
            Some("Shell on Studio")
        );
    }

    #[test]
    fn a_list_that_does_not_parse_is_no_sessions() {
        let metadata = tempfile::tempdir().expect("metadata");
        std::fs::write(metadata.path().join(FILE), "{ not json").expect("written");
        assert_eq!(Open::read(metadata.path()), Open::default());
    }
}
