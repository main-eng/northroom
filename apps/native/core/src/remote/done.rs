//! What this computer did for a device by a token, so that it does it once however often it is
//! asked: the answer may have been lost with a link. It is kept in a file, since the link may be
//! lost because another program took over serving this computer (`remote::host`), and a device then
//! asks that one.

use crate::remote::devices::write_private;
use crate::remote::logs::opened;
use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The file in the app's folder it is kept in: a line for each, the last at its end.
pub const FILE: &str = "done.jsonl";
/// How many are remembered: more than wait on a link that went.
const KEPT: usize = 1024;

/// The tokens of what was done, each with what came of it, the last last.
#[derive(Default)]
pub struct Done {
    kept: VecDeque<(String, String)>,
    /// Where they are kept, when they are.
    path: Option<PathBuf>,
}

impl Done {
    /// Those kept at `path`, and from now on kept there.
    pub fn open(path: &Path) -> Self {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        // The last line may be half of one, from a program that ended as it wrote.
        let lines = text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok());
        let mut done = Self {
            kept: lines.collect(),
            path: Some(path.to_owned()),
        };
        done.trim();
        let left: String = done.kept.iter().map(line).collect();
        if left != text {
            done.wrote(write_private(path, left.as_bytes()));
        }
        done
    }

    /// What came of what was asked by `token`; `None` when it was not done.
    pub fn of(&self, token: &str) -> Option<&str> {
        let mut kept = self.kept.iter();
        kept.find(|(done, _)| done == token)
            .map(|(_, came)| came.as_str())
    }

    /// What was asked by `token` was done, and this `came` of it.
    pub fn add(&mut self, token: &str, came: &str) {
        let one = (token.to_owned(), came.to_owned());
        if let Some(path) = &self.path {
            let added = opened(path, false);
            self.wrote(added.and_then(|mut file| file.write_all(line(&one).as_bytes())));
        }
        self.kept.push_back(one);
        self.trim();
    }

    fn trim(&mut self) {
        let over = self.kept.len().saturating_sub(KEPT);
        self.kept.drain(..over);
    }

    fn wrote(&self, written: std::io::Result<()>) {
        if let Err(failed) = written {
            eprintln!("phone link\twhat was done for a device was not kept: {failed}");
        }
    }
}

fn line(one: &(String, String)) -> String {
    // Two strings always encode.
    serde_json::to_string(one).unwrap_or_default() + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_done_is_known_to_the_program_that_serves_next() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(FILE);
        let mut done = Done::open(&path);
        assert_eq!(done.of("one"), None);
        done.add("one", "");
        done.add("two\n", "session-7");
        // The program ended as it wrote the next.
        let mut file = opened(&path, false).unwrap();
        file.write_all(b"[\"thr").unwrap();
        let mut next = Done::open(&path);
        assert_eq!((next.of("one"), next.of("thr")), (Some(""), None));
        assert_eq!(next.of("two\n"), Some("session-7"));

        for at in 0..KEPT {
            next.add(&at.to_string(), "");
        }
        let after = Done::open(&path);
        assert_eq!((after.of("one"), after.of("0")), (None, Some("")));
        let kept = std::fs::read_to_string(&path).unwrap();
        assert_eq!(kept.lines().count(), KEPT);
    }
}
