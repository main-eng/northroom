//! A notice for a paired device that is not connected: a session has come to need the person,
//! or has finished. A phone whose app is not running is reached only through its maker, so the
//! notice goes to a relay that hands it on (`northroom_link::notice`), sealed with a key only
//! this computer and the device have. This is what the notice says and who gets it; the
//! sending is the link's (`remote::run`).

use crate::remote::devices::{parse_key_hex, Notify};
use crate::sessions::Running;
use crate::terminal::activity::Activity;
use serde::Serialize;
use sha2::{Digest, Sha256};

/// The relay Northroom's own phone app is reached through. It holds the key Apple gave the app.
pub const RELAY: &str = "https://push.northroom.com/v1/send";

/// The most characters of each part a notice carries: a phone's maker takes four kilobytes in
/// all, and a lock screen shows less.
const NAME_MOST: usize = 80;
const DOING_MOST: usize = 160;
const QUESTION_MOST: usize = 240;

/// Whether a session doing `activity` waits for the person, which is what a notice is for.
pub fn waits(activity: Activity) -> bool {
    matches!(activity, Activity::NeedsYou | Activity::Finished)
}

/// One notice: the session it is about, for the device that takes notices at `to`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notice {
    pub to: Notify,
    pub about: Running,
}

/// What a notice says, as the device reads it once unsealed. The device puts it into words in
/// its own language.
#[derive(Serialize)]
struct Words<'a> {
    session: &'a str,
    name: String,
    doing: String,
    question: String,
    /// `needs-you` or `finished`.
    activity: &'static str,
}

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

/// What the relay is sent.
#[derive(Serialize)]
struct Posted<'a> {
    token: &'a str,
    sandbox: bool,
    sealed: String,
    collapse: String,
}

impl Notice {
    fn words(&self) -> Vec<u8> {
        let words = Words {
            session: &self.about.id,
            name: cut(&self.about.name, NAME_MOST),
            doing: cut(&self.about.doing, DOING_MOST),
            question: cut(&self.about.question, QUESTION_MOST),
            activity: if self.about.activity == Activity::NeedsYou {
                "needs-you"
            } else {
                "finished"
            },
        };
        serde_json::to_vec(&words).unwrap_or_default()
    }

    /// What a later notice of the same session replaces this one by, on the device's lock
    /// screen. The relay and the maker read it, so it says nothing of the session.
    fn collapse(&self) -> String {
        let mut hash = Sha256::new();
        hash.update(self.to.key.as_bytes());
        hash.update(self.about.id.as_bytes());
        let hash = hash.finalize();
        hash[..16]
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// The message for the relay, with the words sealed by `seal`; `None` when the device's
    /// key can't be read or nothing could be sealed.
    pub fn posted(
        &self,
        seal: impl FnOnce(&[u8; 32], &[u8]) -> Option<Vec<u8>>,
    ) -> Option<Vec<u8>> {
        let sealed = seal(&parse_key_hex(&self.to.key)?, &self.words())?;
        let posted = Posted {
            token: &self.to.token,
            sandbox: self.to.sandbox,
            sealed: crate::remote::bytes::written(&sealed),
            collapse: self.collapse(),
        };
        serde_json::to_vec(&posted).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::remote::devices::key_hex;

    fn notice(question: &str) -> Notice {
        Notice {
            to: Notify::read(&"ab".repeat(32), true, &key_hex(&[5; 32])).unwrap(),
            about: Running {
                id: "session-1".to_owned(),
                name: "app".to_owned(),
                folder: "Work".to_owned(),
                doing: "Fixing the terminal".to_owned(),
                agent: "Claude Code".to_owned(),
                question: question.to_owned(),
                activity: Activity::NeedsYou,
            },
        }
    }

    #[test]
    fn the_relay_is_sent_where_and_a_seal_and_nothing_the_notice_says() {
        let posted = notice("Allow edit to Terminal.swift?")
            .posted(|key, words| {
                assert_eq!(key, &[5; 32]);
                let words: serde_json::Value = serde_json::from_slice(words).unwrap();
                assert_eq!(words["session"], "session-1");
                assert_eq!(words["name"], "app");
                assert_eq!(words["question"], "Allow edit to Terminal.swift?");
                assert_eq!(words["activity"], "needs-you");
                Some(b"sealed".to_vec())
            })
            .unwrap();
        let text = String::from_utf8(posted).unwrap();
        let posted: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(posted["token"], "ab".repeat(32));
        assert_eq!(posted["sandbox"], true);
        assert_eq!(posted["sealed"], "c2VhbGVk");
        assert_eq!(posted["collapse"].as_str().unwrap().len(), 32);
        for said in ["session-1", "app", "Terminal", "Fixing"] {
            assert!(!text.contains(said), "{said} is told to the relay");
        }
    }

    #[test]
    fn a_long_question_is_cut_to_what_a_notice_carries() {
        let long = "é".repeat(5000);
        let posted = notice(&long)
            .posted(|_, words| Some(words.to_vec()))
            .unwrap();
        assert!(posted.len() < 3000, "{} bytes", posted.len());
    }
}
