//! The look follows the person to every computer of theirs (ADR-0032): each shows the one they
//! chose last, wherever they chose it. When that was is what the app remembers on its own, beside
//! what the settings file said then, so a change written into the file while no app was open counts
//! as one made when the file was written.

use super::Settings;
use crate::settings::file;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

fn milliseconds(at: SystemTime) -> u64 {
    let since = at.duration_since(UNIX_EPOCH).unwrap_or_default();
    since.as_millis() as u64
}

/// What tells one appearance in the settings file from another. `None` while it says nothing of
/// it.
fn said(settings: &Path) -> Option<String> {
    let said = file::read(settings).ok()?.remove(file::APPEARANCE)?;
    let digest = Sha256::digest(said.to_string());
    Some(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// When the person last changed the look in the file `settings`, in milliseconds since 1970, as
/// `record` has it. 0 when they never did.
pub fn changed_at(settings: &Path, record: &Path) -> u64 {
    let Some(now) = said(settings) else {
        return 0;
    };
    let kept = std::fs::read_to_string(record).unwrap_or_default();
    let known = kept.trim().split_once(' ').filter(|(_, was)| *was == now);
    known
        .and_then(|(changed, _)| changed.parse().ok())
        .or_else(|| {
            let written = std::fs::metadata(settings).ok()?.modified().ok()?;
            Some(milliseconds(written))
        })
        .unwrap_or_default()
}

/// Keeps in `record` that the look in the file `settings` is of `changed`.
pub fn remember(settings: &Path, record: &Path, changed: u64) -> std::io::Result<()> {
    let Some(said) = said(settings) else {
        return Ok(());
    };
    std::fs::write(record, format!("{changed} {said}\n"))
}

impl Settings {
    /// The person changed the look just now: later than any change before it, though it may have
    /// been made on a computer whose clock is ahead.
    pub fn touch(&mut self) {
        self.since = milliseconds(SystemTime::now()).max(self.since + 1);
    }

    /// The look as the settings file has it.
    pub fn kept(&self) -> Map<String, Value> {
        match serde_json::to_value(self) {
            Ok(Value::Object(kept)) => kept,
            _ => Map::new(),
        }
    }

    /// Takes the look `kept` that the person chose on another computer at `changed`, unless they
    /// chose the one here later. Whether it did; a check's own look is kept.
    pub fn follow(&mut self, changed: u64, kept: Map<String, Value>) -> bool {
        if self.path.is_none() || changed <= self.since {
            return false;
        }
        let Ok(read) = serde_json::from_value::<Self>(Value::Object(kept)) else {
            return false;
        };
        let mut read = Self {
            path: self.path.clone(),
            ..read
        };
        read.wear();
        self.since = changed;
        self.adopt(read);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_look_is_as_old_as_the_change_that_made_it_and_one_never_changed_has_no_age() {
        let folder = tempfile::tempdir().unwrap();
        let (file, record) = (folder.path().join("settings.json"), folder.path().join("r"));
        assert_eq!(changed_at(&file, &record), 0, "no file");
        file::write(&file, file::DRIVE, json!("/a")).unwrap();
        assert_eq!(changed_at(&file, &record), 0, "nothing of the look");

        // Written before there was a record, or by hand while no app was open.
        file::write(&file, file::APPEARANCE, json!({ "theme": "dark" })).unwrap();
        let written = milliseconds(std::fs::metadata(&file).unwrap().modified().unwrap());
        assert_eq!(changed_at(&file, &record), written);

        remember(&file, &record, 7).unwrap();
        assert_eq!(changed_at(&file, &record), 7);
        file::write(&file, file::DRIVE, json!("/b")).unwrap();
        assert_eq!(changed_at(&file, &record), 7, "the look is the same");
        file::write(&file, file::APPEARANCE, json!({ "theme": "light" })).unwrap();
        assert!(changed_at(&file, &record) >= written);
    }

    #[test]
    fn the_look_chosen_last_is_taken_with_all_it_says_and_an_older_one_is_not() {
        let folder = tempfile::tempdir().unwrap();
        let mut here = Settings::open(&folder.path().join("settings.json"));
        let there = json!({ "theme": "dark", "skin": "nord", "playGif": false, "later": [1] });
        let there = there.as_object().unwrap().clone();
        assert!(here.follow(5, there.clone()));
        assert_eq!((here.since, here.skin.as_str()), (5, "nord"));
        assert_eq!(here.dark.preset, "nord", "it is put on");
        assert_eq!(here.kept(), there, "with what a later version wrote");

        let older = json!({ "theme": "light" });
        assert!(!here.follow(5, older.as_object().unwrap().clone()));
        assert_eq!(here.kept(), there);

        // That computer's clock was far ahead: a change here is still the later one.
        here.since = u64::MAX / 2;
        here.touch();
        assert_eq!(here.since, u64::MAX / 2 + 1);

        let mut check = Settings::default();
        assert!(!check.follow(9, there), "a check's own look is kept");
    }
}
