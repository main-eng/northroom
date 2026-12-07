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
use std::collections::HashMap;
use std::time::{Duration, Instant};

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

/// How long a session must have waited before a device is told. A question answered at the
/// computer in that time, or a state that only flickered, is not worth a lock screen.
const HOLD: Duration = Duration::from_secs(4);
/// A connected device has shown a session that waited this long while it was connected. One
/// that left sooner may have closed before the session came up, so it is told.
const SHOWN_AFTER: Duration = Duration::from_secs(30);
/// A session back at the same wait sooner than this after a notice is not told of again.
const AGAIN_AFTER: Duration = Duration::from_secs(60);

/// A paired device that takes notices, and whether it is connected now.
pub struct Taker {
    /// The device's key as written, which names it between looks.
    pub device: String,
    pub at: Notify,
    pub here: bool,
}

/// What a session waits with, and since when.
struct Wait {
    activity: Activity,
    question: String,
    since: Instant,
}

/// What a device was last told, or shown, of a session.
struct Said {
    activity: Activity,
    question: String,
    at: Instant,
}

impl Wait {
    /// Whether a device that was told `said` has something new to hear in this wait.
    fn is_news_after(&self, said: Option<&Said>) -> bool {
        let Some(said) = said else { return true };
        let same = said.activity == self.activity && said.question == self.question;
        !same || self.since > said.at + AGAIN_AFTER
    }

    fn said(&self, at: Instant) -> Said {
        Said {
            activity: self.activity,
            question: self.question.clone(),
            at,
        }
    }
}

/// Which waits each device has been told of, so each is told once, by a notice or by being
/// connected while the session waited.
#[derive(Default)]
pub struct Told {
    waiting: HashMap<String, Wait>,
    told: HashMap<String, HashMap<String, Said>>,
}

impl Told {
    /// The notices to send at `now`, given every running session and every device that takes
    /// notices. A device seen for the first time is told of nothing that already waits.
    pub fn look(&mut self, running: &[Running], takers: &[Taker], now: Instant) -> Vec<Notice> {
        self.keep_waits(running, now);
        self.told
            .retain(|device, _| takers.iter().any(|taker| &taker.device == device));
        let mut notices = Vec::new();
        for taker in takers {
            for id in self.news_for(taker, now) {
                let about = running.iter().find(|session| session.id == id);
                notices.extend(about.map(|about| Notice {
                    to: taker.at.clone(),
                    about: about.clone(),
                }));
            }
        }
        notices
    }

    /// Notes which sessions wait now. One that waits as it did keeps the time it began.
    fn keep_waits(&mut self, running: &[Running], now: Instant) {
        let mut waiting = HashMap::new();
        for session in running.iter().filter(|session| waits(session.activity)) {
            let asked = question(&session.question);
            let since = match self.waiting.get(&session.id) {
                Some(was) if was.activity == session.activity && was.question == asked => was.since,
                _ => now,
            };
            let wait = Wait {
                activity: session.activity,
                question: asked,
                since,
            };
            waiting.insert(session.id.clone(), wait);
        }
        self.waiting = waiting;
    }

    /// The sessions `taker` is to be sent a notice of now, noted as told.
    fn news_for(&mut self, taker: &Taker, now: Instant) -> Vec<String> {
        let waiting = &self.waiting;
        let Some(said) = self.told.get_mut(&taker.device) else {
            let all = waiting
                .iter()
                .map(|(id, wait)| (id.clone(), wait.said(now)));
            self.told.insert(taker.device.clone(), all.collect());
            return Vec::new();
        };
        // What was said of a session that waits no more is kept a while: it may only flicker.
        said.retain(|id, said| {
            waiting.contains_key(id) || now.duration_since(said.at) < AGAIN_AFTER * 2
        });
        let ripe = if taker.here { SHOWN_AFTER } else { HOLD };
        let mut news = Vec::new();
        for (id, wait) in waiting {
            if now.duration_since(wait.since) < ripe || !wait.is_news_after(said.get(id)) {
                continue;
            }
            said.insert(id.clone(), wait.said(now));
            if !taker.here {
                news.push(id.clone());
            }
        }
        news.sort_unstable();
        news
    }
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

/// A session's question as a notice carries it.
pub fn question(asked: &str) -> String {
    cut(asked, QUESTION_MOST)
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
            question: question(&self.about.question),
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

    fn session(id: &str, activity: Activity, question: &str) -> Running {
        Running {
            id: id.to_owned(),
            activity,
            question: question.to_owned(),
            ..notice("").about
        }
    }

    fn taker(here: bool) -> Vec<Taker> {
        vec![Taker {
            device: "phone".to_owned(),
            at: notice("").to,
            here,
        }]
    }

    /// The sessions `told` sends notices of, `seconds` after `start`.
    fn sent(
        told: &mut Told,
        running: &[Running],
        here: bool,
        start: Instant,
        seconds: u64,
    ) -> Vec<String> {
        let now = start + Duration::from_secs(seconds);
        let notices = told.look(running, &taker(here), now);
        notices.into_iter().map(|notice| notice.about.id).collect()
    }

    #[test]
    fn a_wait_is_told_once_it_has_lasted_a_moment_and_not_when_it_was_answered_first() {
        let start = Instant::now();
        let mut told = Told::default();
        let working = [session("s", Activity::Working, "")];
        let asking = [session("s", Activity::NeedsYou, "Allow?")];
        assert_eq!(sent(&mut told, &working, false, start, 0), [] as [&str; 0]);
        // Answered at the computer within the hold: nothing is sent.
        assert_eq!(sent(&mut told, &asking, false, start, 1), [] as [&str; 0]);
        assert_eq!(sent(&mut told, &working, false, start, 3), [] as [&str; 0]);
        assert_eq!(sent(&mut told, &working, false, start, 10), [] as [&str; 0]);
        // Left to wait, it is sent once.
        assert_eq!(sent(&mut told, &asking, false, start, 11), [] as [&str; 0]);
        assert_eq!(sent(&mut told, &asking, false, start, 15), ["s"]);
        assert_eq!(sent(&mut told, &asking, false, start, 16), [] as [&str; 0]);
    }

    #[test]
    fn a_wait_that_flickers_is_not_told_again_but_a_new_question_is() {
        let start = Instant::now();
        let mut told = Told::default();
        let working = [session("s", Activity::Working, "")];
        let asking = [session("s", Activity::NeedsYou, "Allow?")];
        sent(&mut told, &working, false, start, 0);
        sent(&mut told, &asking, false, start, 1);
        assert_eq!(sent(&mut told, &asking, false, start, 5), ["s"]);
        // Another agent's tool reported working for a moment under the same question.
        sent(&mut told, &working, false, start, 6);
        sent(&mut told, &asking, false, start, 7);
        assert_eq!(sent(&mut told, &asking, false, start, 12), [] as [&str; 0]);
        // A different question is news, and so is the same one long after.
        let other = [session("s", Activity::NeedsYou, "Run rm?")];
        sent(&mut told, &other, false, start, 13);
        assert_eq!(sent(&mut told, &other, false, start, 17), ["s"]);
        sent(&mut told, &working, false, start, 20);
        sent(&mut told, &other, false, start, 200);
        assert_eq!(sent(&mut told, &other, false, start, 204), ["s"]);
    }

    #[test]
    fn a_device_that_left_just_after_a_session_came_to_wait_is_still_told() {
        let start = Instant::now();
        let mut told = Told::default();
        let working = [session("s", Activity::Working, "")];
        let asking = [session("s", Activity::NeedsYou, "Allow?")];
        sent(&mut told, &working, true, start, 0);
        // It came to wait while the device's link had not yet closed.
        assert_eq!(sent(&mut told, &asking, true, start, 10), [] as [&str; 0]);
        assert_eq!(sent(&mut told, &asking, false, start, 20), ["s"]);
        // One that was connected through a long wait has shown it.
        let done = [session("s", Activity::Finished, "")];
        sent(&mut told, &done, true, start, 100);
        sent(&mut told, &done, true, start, 131);
        assert_eq!(sent(&mut told, &done, false, start, 140), [] as [&str; 0]);
    }

    #[test]
    fn a_device_seen_for_the_first_time_is_told_of_nothing_that_already_waits() {
        let start = Instant::now();
        let mut told = Told::default();
        let asking = [session("s", Activity::NeedsYou, "Allow?")];
        assert_eq!(sent(&mut told, &asking, false, start, 0), [] as [&str; 0]);
        assert_eq!(sent(&mut told, &asking, false, start, 30), [] as [&str; 0]);
    }
}
