//! What the bridge does about a call of the agent's to one of the app's tools (`tools`). Nothing
//! here reads or writes, so it is tested without an app.
//!
//! The app is asked through the session's terminal, as it is told everything else (OSC 6973):
//! `tool={"request":3,"at":1766430000000,"tool":"open_file","with":{"path":"/a/file"}}`, each path
//! whole. `at` is when, in milliseconds since 1970: a terminal shown again says its last reports
//! again, and the app passes over one that is old. The app answers with an order (`Order::Done`),
//! which the bridge reports as heard: `tool-answered=3`.

use crate::tools::{wrong, Call};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;

/// The longest a report may be: a longer one is passed over by the app
/// (`terminal::activity::OSC_MAX_CHARS`, less what goes before it).
const MOST: usize = 4000;

pub struct Desk {
    /// The folder a path that is not whole is from: the session's.
    folder: PathBuf,
    next: u64,
    /// Where the answer to each call the app has not answered goes.
    waits: BTreeMap<u64, Sender<Value>>,
}

impl Desk {
    pub fn new(folder: &Path) -> Self {
        Self {
            folder: folder.to_owned(),
            next: 1,
            waits: BTreeMap::new(),
        }
    }

    /// The agent made `call`, `at` this time: what the app is asked, as a report. `None` when it
    /// can't be asked, which the agent is told.
    pub fn called(&mut self, call: Call, at: u64) -> Option<String> {
        let request = self.next;
        self.next += 1;
        let mut with = call.with;
        self.make_whole(&mut with);
        let asks = json!({ "request": request, "at": at, "tool": call.tool, "with": with });
        let report = format!("tool={}", plain(&asks.to_string()));
        if report.len() > MOST {
            let _ = call
                .reply
                .send(wrong("The files' names are too long together."));
            return None;
        }
        self.waits.insert(request, call.reply);
        Some(report)
    }

    /// The app answered `request` with `done`. An agent that no longer waits was told the app is
    /// away. Returns what is said of it, as a report: an app that joins the session later reads
    /// all that was said, and does not do again what was answered.
    pub fn done(&mut self, request: u64, done: Value) -> String {
        if let Some(reply) = self.waits.remove(&request) {
            let _ = reply.send(done);
        }
        format!("tool-answered={request}")
    }

    /// Makes each `path` in `with` whole.
    fn make_whole(&self, with: &mut Value) {
        match with {
            Value::Object(fields) => {
                for (name, value) in fields {
                    match value.as_str().filter(|_| name == "path") {
                        Some(path) => *value = json!(self.folder.join(path).to_string_lossy()),
                        None => self.make_whole(value),
                    }
                }
            }
            Value::Array(values) => values.iter_mut().for_each(|value| self.make_whole(value)),
            _ => {}
        }
    }
}

/// The JSON `asks` with every letter a terminal could read as something else written by its
/// number, as an order's is, and besides those every letter outside ASCII: what the app reads
/// may be cut between two of its bytes, and one of them alone can end an escape.
fn plain(asks: &str) -> String {
    let mut plain = String::with_capacity(asks.len());
    for letter in crate::order::inert(asks).chars() {
        if letter.is_ascii() {
            plain.push(letter);
            continue;
        }
        for half in letter.encode_utf16(&mut [0; 2]) {
            plain.push_str(&format!("\\u{half:04x}"));
        }
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver};

    fn call(tool: &str, with: Value) -> (Call, Receiver<Value>) {
        let (reply, answer) = channel();
        let tool = tool.to_owned();
        (Call { tool, with, reply }, answer)
    }

    fn asks(report: Option<String>) -> Value {
        let report = report.expect("a report");
        // Nothing in it ends the terminal's escape early, or splits what it says.
        assert!(!report.contains(';') && report.is_ascii());
        serde_json::from_str(report.strip_prefix("tool=").expect("a tool")).expect("JSON")
    }

    #[test]
    fn the_app_is_asked_with_whole_paths_and_its_answer_goes_to_the_call() {
        let (work, other) = match cfg!(windows) {
            true => (r"C:\work", r"D:\other\b.html"),
            false => ("/work", "/other/b.html"),
        };
        let at_work = |name: &str| Path::new(work).join(name).to_string_lossy().into_owned();
        let mut desk = Desk::new(Path::new(work));
        let (open, answer) = call("open_file", json!({ "path": "\u{c9}t\u{e9}; 1.html" }));
        let asked = asks(desk.called(open, 9));
        let whole = json!({ "path": at_work("\u{c9}t\u{e9}; 1.html") });
        assert_eq!(
            asked,
            json!({ "request": 1, "at": 9, "tool": "open_file", "with": whole })
        );
        let stack = json!({ "side": "left", "stack": [{ "path": "a.html", "share": 2 },
            { "path": other }] });
        let (arrange, arranged) = call("arrange_widgets", stack);
        let asked = asks(desk.called(arrange, 9));
        assert_eq!(asked["with"]["stack"][0]["path"], at_work("a.html"));
        assert_eq!(asked["with"]["stack"][1]["path"], other);
        // Each answer goes to its own call, once.
        desk.done(2, json!({ "side": "left" }));
        desk.done(2, json!({}));
        // The terminal is told which one it was, for an app that comes later.
        assert_eq!(desk.done(1, json!({})), "tool-answered=1");
        assert_eq!(answer.try_recv(), Ok(json!({})));
        assert_eq!(arranged.try_recv(), Ok(json!({ "side": "left" })));
        assert!(arranged.try_recv().is_err());
    }

    #[test]
    fn what_the_app_would_pass_over_is_not_asked() {
        let mut desk = Desk::new(Path::new("/work"));
        let (long, answer) = call("open_file", json!({ "path": "a".repeat(MOST) }));
        assert_eq!(desk.called(long, 9), None);
        assert!(answer.recv().expect("an answer")["wrong"].is_string());
    }
}
