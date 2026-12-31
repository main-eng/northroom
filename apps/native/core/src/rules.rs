//! The rules whoever runs this computer sets (ADR-0037), while the app runs. The link reads them
//! each time one begins (`northroom_link::rules`); this hears of a change to their file, for the
//! links that are open already, and has the words a person is told.

use crate::drive::watch::FolderWatch;
use crate::strings::{format, key, text};
use crate::Relock;
use northroom_link::rules::{self, Closed};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::SystemTime;

pub use northroom_link::rules::permit;

/// Whether this computer may link with another device now.
pub fn allow_links() -> bool {
    permit().is_ok()
}

/// What a person who asks for a link is told in its place, and what that means.
pub fn words(closed: &Closed, language: &str) -> (&'static str, String) {
    match closed {
        Closed::ByRule => (
            text(language, key::RULES_CLOSED),
            text(language, key::RULES_CLOSED_DETAIL).to_owned(),
        ),
        Closed::Broken(why) => (
            text(language, key::RULES_BROKEN),
            format(language, key::RULES_BROKEN_DETAIL, &[("why", why)]),
        ),
    }
}

/// The rules' folders as they are watched.
struct Watched {
    watch: FolderWatch,
    folders: Vec<PathBuf>,
    /// When each that is there was made: one put in the place of another needs a watch of its own.
    made: BTreeMap<PathBuf, Option<SystemTime>>,
}

impl Watched {
    /// Watches each folder that is there, and the one above it, which tells when it comes or goes.
    fn look(&mut self) {
        let made = |folder: &PathBuf| {
            let details = std::fs::metadata(folder).ok()?;
            let made = details.created().ok();
            details.is_dir().then(|| (folder.clone(), made))
        };
        let there: BTreeMap<_, _> = self.folders.iter().filter_map(made).collect();
        let same = there
            .iter()
            .filter(|&(at, made)| self.made.get(at) == Some(made));
        let same: Vec<PathBuf> = same.map(|(folder, _)| folder.clone()).collect();
        let above = self.folders.iter().filter_map(|folder| folder.parent());
        let above: Vec<PathBuf> = above.map(Into::into).collect();
        // Those that are new are let go of first, in case they were watched under that name.
        self.watch.watch(&[above.clone(), same].concat());
        let every = [above, there.keys().cloned().collect()].concat();
        for unwatched in self.watch.watch(&every) {
            let at = unwatched.display();
            eprintln!("rules\ta change to the rules in {at} is not heard until a link begins");
        }
        self.made = there;
    }
}

/// Hears of changes to the rules' files. Dropping it ends that.
pub struct Following {
    _watched: Arc<Mutex<Option<Watched>>>,
}

/// Calls `changed` on a thread of its own whenever the rules may have changed. Read them after
/// this returns: nothing before that is told.
pub fn follow(changed: impl Fn() + Send + 'static) -> Result<Following, String> {
    follow_in(rules::folders()?, changed)
}

fn follow_in(
    folders: Vec<PathBuf>,
    changed: impl Fn() + Send + 'static,
) -> Result<Following, String> {
    let watched = Arc::new(Mutex::new(None::<Watched>));
    // Weak, so the watch does not keep itself alive.
    let again = Arc::downgrade(&watched);
    let watch = FolderWatch::start(move || {
        let Some(watched) = again.upgrade() else {
            return;
        };
        if let Some(watched) = watched.relock().as_mut() {
            watched.look();
        }
        changed();
    });
    let mut first = Watched {
        watch: watch.map_err(|failed| failed.to_string())?,
        folders,
        made: BTreeMap::new(),
    };
    first.look();
    *watched.relock() = Some(first);
    Ok(Following { _watched: watched })
}

/// Waits until the rules allow links, for a program that is there only to be reached.
pub fn wait_for_links() {
    if allow_links() {
        return;
    }
    let rung = Arc::new((Mutex::new(()), Condvar::new()));
    let rings = Arc::clone(&rung);
    let following = follow(move || {
        // Held for a moment, so it is never rung between a look at the rules and the wait.
        drop(rings.0.relock());
        rings.1.notify_all();
    });
    if let Err(why) = &following {
        eprintln!("rules\ta change to them is not heard: {why}");
    }
    let mut held = rung.0.relock();
    while !allow_links() {
        held = rung.1.wait(held).unwrap_or_else(|held| held.into_inner());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};
    use std::time::Duration;

    /// Waits for a change to be told, and for what follows it to be told too.
    fn heard(told: &Receiver<()>, what: &str) {
        assert!(told.recv_timeout(Duration::from_secs(10)).is_ok(), "{what}");
        while told.recv_timeout(Duration::from_millis(300)).is_ok() {}
    }

    #[test]
    fn a_rule_is_heard_of_whenever_its_file_comes_changes_or_goes() {
        let above = tempfile::tempdir().unwrap();
        let folder = above.path().join("northroom");
        let file = folder.join(rules::FILE);
        let (tell, told) = channel();
        let following = follow_in(vec![folder.clone()], move || {
            let _ = tell.send(());
        });
        let following = following.unwrap();
        // Twice: a folder made again in the place of one that is gone is another folder.
        for _ in 0..2 {
            std::fs::create_dir(&folder).unwrap();
            heard(&told, "the folder came");
            std::fs::write(&file, "{}").unwrap();
            heard(&told, "the file came");
            std::fs::write(&file, r#"{ "other_devices": false }"#).unwrap();
            heard(&told, "the file changed");
            std::fs::remove_file(&file).unwrap();
            heard(&told, "the file went");
            std::fs::remove_dir(&folder).unwrap();
            heard(&told, "the folder went");
        }
        drop(following);
        std::fs::create_dir(&folder).unwrap();
        assert!(told.recv_timeout(Duration::from_millis(500)).is_err());
    }

    #[test]
    fn a_folder_swapped_for_another_at_once_is_still_heard_of() {
        let above = tempfile::tempdir().unwrap();
        let folder = above.path().join("northroom");
        std::fs::create_dir(&folder).unwrap();
        let (tell, told) = channel();
        let following = follow_in(vec![folder.clone()], move || {
            let _ = tell.send(());
        });
        let _following = following.unwrap();
        std::fs::remove_dir(&folder).unwrap();
        std::fs::create_dir(&folder).unwrap();
        heard(&told, "it was swapped");
        std::fs::write(folder.join(rules::FILE), "{}").unwrap();
        heard(&told, "the file came to the new one");
    }

    #[test]
    fn a_person_is_told_who_turned_links_off_or_what_is_wrong_with_the_file() {
        let (title, detail) = words(&Closed::ByRule, "en");
        assert_eq!(title, "Turned off by your company");
        assert!(!detail.is_empty());
        let (title, detail) = words(&Closed::Broken("rules.json: no".to_owned()), "en");
        assert_ne!(title, "Turned off by your company");
        assert!(detail.contains("rules.json: no"), "{detail}");
    }
}
