//! The conversations read so far (`history::Reading`), one reading of each however many show
//! it: every paired device that asks for a session's conversation reads the same one
//! (ADR-0016), so a history is read from its file once and caught up from where it stopped.

use crate::sessions::history::Reading;
use crate::terminal::agent::Agent;
use crate::Relock;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The most readings kept that nothing else holds. Past it those are let go, and read again
/// when asked for.
const KEPT: usize = 16;

/// One conversation as far as it was read. Whoever reads its file holds the lock while it does.
pub type Read = Arc<Mutex<Reading>>;

/// Every conversation read so far, by its id.
#[derive(Default)]
pub struct Readings {
    read: Mutex<HashMap<String, Read>>,
}

impl Readings {
    /// The reading of the history `agent` keeps of `conversation` under the person's `home`:
    /// the one already begun, else a new one with nothing read yet. `None` when the agent keeps
    /// no history that can be read of it (`Reading::of`), which is asked again each time, since
    /// an agent writes a conversation's history only once something is said in it.
    pub fn reading(&self, agent: Agent, home: &Path, conversation: &str) -> Option<Read> {
        let mut read = self.read.relock();
        if let Some(reading) = read.get(conversation) {
            return Some(Arc::clone(reading));
        }
        let reading = Arc::new(Mutex::new(Reading::of(agent, home, conversation)?));
        if read.len() >= KEPT {
            read.retain(|_, kept| Arc::strong_count(kept) > 1);
        }
        read.insert(conversation.to_owned(), Arc::clone(&reading));
        Some(reading)
    }

    /// The reading of the log the app's bridge keeps of `conversation` in the folder it
    /// `keeps_in` (`Reading::bridged`): the one already begun, else a new one. `None` when
    /// the bridge keeps no log of it yet.
    pub fn bridged(&self, keeps_in: &Path, conversation: &str) -> Option<Read> {
        let mut read = self.read.relock();
        if let Some(reading) = read.get(conversation) {
            return Some(Arc::clone(reading));
        }
        let reading = Arc::new(Mutex::new(Reading::bridged(keeps_in, conversation)?));
        if read.len() >= KEPT {
            read.retain(|_, kept| Arc::strong_count(kept) > 1);
        }
        read.insert(conversation.to_owned(), Arc::clone(&reading));
        Some(reading)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    /// A home whose Claude Code keeps a conversation of one thing asked under each of `ids`.
    fn home(ids: &[String]) -> tempfile::TempDir {
        let home = tempfile::tempdir().expect("home");
        let folder = home.path().join(".claude/projects/-Users-someone-Work");
        fs::create_dir_all(&folder).expect("folder");
        for id in ids {
            let line = r#"{"type":"user","message":{"content":"Sort the receipts"}}"#;
            fs::write(folder.join(format!("{id}.jsonl")), format!("{line}\n")).expect("history");
        }
        home
    }

    #[test]
    fn a_conversation_is_read_once_however_many_ask_for_it() {
        let ids = ["one".to_owned(), "two".to_owned()];
        let home = home(&ids);
        let read = Readings::default();
        let reading = |id: &str| read.reading(Agent::Claude, home.path(), id);

        let first = reading("one").expect("a history");
        first.relock().catch_up();
        // Asked for again, it is the same reading, as far as it was read.
        let again = reading("one").expect("the same history");
        assert!(Arc::ptr_eq(&first, &again));
        assert_eq!(again.relock().parts().len(), 1);
        // Another conversation is another reading, and one with no history has none.
        assert!(!Arc::ptr_eq(&first, &reading("two").expect("another")));
        assert!(reading("three").is_none());
        assert!(read.reading(Agent::Codex, home.path(), "four").is_none());
    }

    #[test]
    fn readings_nothing_holds_are_let_go_once_there_are_many() {
        let ids: Vec<String> = (0..=KEPT)
            .map(|number| format!("conversation-{number}"))
            .collect();
        let home = home(&ids);
        let read = Readings::default();
        let reading = |id: &str| {
            read.reading(Agent::Claude, home.path(), id)
                .expect("a history")
        };

        // One is held, as a view showing it would; the rest were only asked for.
        let held = reading(&ids[0]);
        held.relock().catch_up();
        for id in &ids[1..KEPT] {
            reading(id);
        }
        assert_eq!(read.read.relock().len(), KEPT);
        // The next one asked for lets the others go, but not the one held.
        reading(&ids[KEPT]);
        assert_eq!(read.read.relock().len(), 2);
        assert!(Arc::ptr_eq(&held, &reading(&ids[0])));
        assert_eq!(held.relock().parts().len(), 1);
    }
}
