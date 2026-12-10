//! The log the bridge keeps of one conversation: a JSON object a line, in the order things
//! happened. `{"sent": …}` is a message the bridge sent the agent and `{"got": …}` one the
//! agent sent it, both as they went over the wire but for what a picture is made of;
//! `{"note": …}` is the bridge's own:
//!
//! - `{"opened":{"agent":"claude-acp","folder":"/the/folder"}}`: the bridge started, for this
//!   agent of the registry's, in this folder. Written again each time the conversation is
//!   taken up.
//! - `{"fetching":"Claude Agent"}`: the agent's program is being downloaded.
//! - `{"anew":true}`: the agent could not take its conversation up again and began another.
//! - `{"error":{"text":"…","code":-32000}}`: something failed, in the agent's or the system's
//!   words, with the agent's code when it gave one.
//! - `{"ended":0}`: the agent's program ended, with this status.
//!
//! The file only grows. The app reads it and never writes it.

use serde_json::{json, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

pub const SENT: &str = "sent";
pub const GOT: &str = "got";
pub const NOTE: &str = "note";
/// The folder the logs are in, inside the one the bridge keeps its files in.
const LOGS: &str = "conversations";

/// The log of `conversation`, in the folder the bridge keeps its files in.
pub fn file(keeps_in: &Path, conversation: &str) -> PathBuf {
    keeps_in.join(LOGS).join(format!("{conversation}.jsonl"))
}

/// A conversation's log, open to be added to.
pub struct Log {
    file: File,
}

impl Log {
    /// Opens the log at `path`, made with its folder when it is not there.
    pub fn open(path: &Path) -> io::Result<Self> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self { file })
    }

    pub fn sent(&mut self, message: &Value) {
        self.line(SENT, &slim(message));
    }

    pub fn got(&mut self, message: &Value) {
        self.line(GOT, message);
    }

    pub fn note(&mut self, note: &Value) {
        self.line(NOTE, note);
    }

    /// Adds a line. One that can't be written is lost: the conversation goes on without it.
    fn line(&mut self, kind: &str, value: &Value) {
        let line = format!("{}\n", json!({ kind: value }));
        let _ = self.file.write_all(line.as_bytes());
    }
}

/// `message` without what its pictures and sounds are made of, which the agent needs and a
/// reader of the log does not.
fn slim(message: &Value) -> Value {
    let mut kept = message.clone();
    let blocks = kept
        .pointer_mut("/params/prompt")
        .and_then(Value::as_array_mut);
    for block in blocks.into_iter().flatten() {
        if let Some(block) = block.as_object_mut() {
            block.remove("data");
        }
    }
    kept
}

/// What a log says of the conversation it is of, for the bridge that takes it up again.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Begun {
    /// The agent, by its id in the registry.
    pub agent: String,
    /// The folder the agent works in.
    pub folder: String,
    /// The id the agent last gave its side of the conversation.
    pub session: Option<String>,
}

/// What the log at `path` says of its conversation. `None` when it can't be read or was never
/// opened for an agent.
pub fn begun(path: &Path) -> Option<Begun> {
    let mut begun = Begun::default();
    for line in BufReader::new(File::open(path).ok()?).lines() {
        let Ok(line) = serde_json::from_str::<Value>(&line.ok()?) else {
            continue;
        };
        read(&line, &mut begun);
    }
    (!begun.agent.is_empty()).then_some(begun)
}

fn read(line: &Value, begun: &mut Begun) {
    let text = |at: &str| line.pointer(at).and_then(Value::as_str).map(str::to_owned);
    if let Some(agent) = text("/note/opened/agent") {
        begun.agent = agent;
        begun.folder = text("/note/opened/folder").unwrap_or_default();
    }
    if let Some(session) = text("/got/result/sessionId") {
        begun.session = Some(session);
    }
    // A conversation taken up again is named by the bridge, in what it asked for.
    if let Some(session) = text("/sent/params/sessionId") {
        begun.session = Some(session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_log_keeps_a_line_for_each_thing_and_no_picture() {
        let folder = tempfile::tempdir().expect("folder");
        let path = file(folder.path(), "3f2a");
        let mut log = Log::open(&path).expect("log");
        log.note(&json!({ "opened": { "agent": "claude-acp", "folder": "/work" } }));
        log.got(&json!({ "id": 2, "result": { "sessionId": "theirs-1" } }));
        log.sent(&json!({
            "id": 3,
            "method": "session/prompt",
            "params": { "sessionId": "theirs-1", "prompt": [
                { "type": "text", "text": "What is this?" },
                { "type": "image", "mimeType": "image/png", "data": "AAAA", "uri": "file:///a.png" },
            ] },
        }));
        let kept = fs::read_to_string(&path).expect("kept");
        let lines: Vec<Value> = kept
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        assert_eq!(lines.len(), 3);
        let picture = &lines[2]["sent"]["params"]["prompt"][1];
        assert_eq!(picture["uri"], "file:///a.png");
        assert!(picture.get("data").is_none());

        // Opened again, it is added to; and it says what it is of.
        Log::open(&path)
            .expect("again")
            .got(&json!({ "id": 9, "result": { "sessionId": "theirs-2" } }));
        let begun = begun(&path).expect("begun");
        assert_eq!(begun.agent, "claude-acp");
        assert_eq!(begun.folder, "/work");
        assert_eq!(begun.session.as_deref(), Some("theirs-2"));
    }

    #[test]
    fn a_file_that_is_no_log_says_nothing() {
        let folder = tempfile::tempdir().expect("folder");
        assert_eq!(begun(&file(folder.path(), "none")), None);
        let path = folder.path().join("other.jsonl");
        fs::write(&path, "not json\n{\"got\":{}}\n").expect("written");
        assert_eq!(begun(&path), None);
    }
}
