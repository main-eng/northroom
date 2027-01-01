//! The log the bridge keeps of one conversation: a JSON object a line, in the order things
//! happened. `{"sent": …}` is a message the bridge sent the agent and `{"got": …}` one the
//! agent sent it, both as they went over the wire but for what a reader of the log has no
//! use for: of a step the agent did, its output a second time and any text of it past
//! `HELD_MOST_BYTES`. The agent keeps the whole of what it did itself. A picture is a file
//! beside the log, which its block names (`pictures`). `{"note": …}` is the bridge's own:
//!
//! - `{"opened":{"agent":"claude-acp","folder":"/the/folder"}}`: the bridge started, for this
//!   agent of the registry's, in this folder. Written again each time the conversation is
//!   taken up. With `"sets":{"mode":"plan"}` in it when the command that began it asks for
//!   options of the agent's (`crate::SETS`), each by its id.
//! - `{"fetching":"Claude Agent"}`: the agent's program is being downloaded, for this
//!   conversation when no version of it was here, else for the ones begun after it (`ready`).
//! - `{"not-updated":"…"}`: a newer version of the agent could not be looked for or fetched,
//!   for this reason. The conversation goes on with the version it began with.
//! - `{"no-tools":"…"}`: the agent has none of the app's own tools (`tools`) in this run, for
//!   this reason.
//! - `{"no-voice":"…"}`: the agent's voice can't be reached in this run, for this reason.
//! - `{"settles":true}`: a conversation just opened is being set to what the command that began
//!   it asks for, and to the model and effort the person last picked (`next`), so what the agent
//!   says it is set to is about to change; `false` once it is.
//! - `{"not-carried":"…"}`: what the next conversation opens with could not be kept, for
//!   this reason.
//! - `{"anew":true}`: the agent could not take its conversation up again and began another.
//! - `{"voice":{"offers":true}}`: the person can call the agent (`voice`); `false` once they can't.
//! - `{"voice":{"call":"5c1e…","answer":"v=0…"}}`: the call they gave this id is on, and their
//!   device connects by this. It is of use for that call alone.
//! - `{"voice":{"call":"5c1e…","over":""}}`: that call is over, for this reason when it was
//!   neither side that ended it.
//! - `{"voice":{"hears":" Hello"}}` and `{"voice":{"says":" Hi"}}`: a few words more of what the person
//!   is saying aloud, and of what the agent's voice is saying to them, as they come. The two may speak
//!   at once.
//! - `{"voice":{"you":"…"}}` and `{"voice":{"said":"…"}}`: the whole of that, once it is said, in place of
//!   those pieces; with nothing in it, they stay as they are.
//! - `{"error":{"text":"…","code":-32000}}`: something failed, in the agent's or the system's
//!   words, with the agent's code when it gave one.
//! - `{"ended":0}`: the agent's program ended, with this status.
//! - `{"tidied":{"logs":[],"programs":["claude-acp/0.117.1"],"bytes":406000000,"left":[]}}`:
//!   before fetching a new version of the agent's program, the versions it replaces that no
//!   running program used were taken out (`tidy`); or `{"tidied":{"unknown":"…"}}`, nothing
//!   was, since what the running programs use could not be known.
//!
//! Each line also says when it was written (`"at"`, milliseconds since 1970 on this computer's
//! clock), which is how long the agents an agent starts have been at work is known (ADR-0026).
//! A log kept before this has no `at`.
//!
//! The file only grows. The app reads it and never writes it.

use crate::attach;
use serde_json::{json, Map, Value};
use std::borrow::Cow;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

mod pictures;

pub use pictures::KEPT;

pub const SENT: &str = "sent";
pub const GOT: &str = "got";
pub const NOTE: &str = "note";
/// When a line was written, in milliseconds since 1970.
pub const AT: &str = "at";
/// The folder the logs are in, inside the one the bridge keeps its files in.
const LOGS: &str = "conversations";
/// What a log's name ends with, after its conversation's id.
pub const ENDING: &str = ".jsonl";
/// The most that is kept of one text a step holds: what a tool was given, or what came of
/// it. A reader shows less; a tool's output can be megabytes.
pub const HELD_MOST_BYTES: usize = 32 * 1024;
/// What ends a text that was cut.
const CUT: &str = "…";

/// The log of `conversation`, in the folder the bridge keeps its files in.
pub fn file(keeps_in: &Path, conversation: &str) -> PathBuf {
    folder(keeps_in).join(format!("{conversation}{ENDING}"))
}

/// The folder the logs are in, in the folder the bridge keeps its files in.
pub fn folder(keeps_in: &Path) -> PathBuf {
    keeps_in.join(LOGS)
}

/// Deletes the log at `file` and the conversation's pictures, which go with it. A log that is
/// not there is an error; pictures that are not are none.
pub fn remove(file: &Path) -> io::Result<()> {
    let pictures = || match fs::remove_dir_all(pictures::folder_of(file)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    };
    // Before the log, by which what is left of them is found if this is cut short, and after it,
    // since a bridge still going keeps them for as long as there is one.
    pictures()?;
    fs::remove_file(file)?;
    pictures()
}

/// The folder the pictures of the conversation whose log is `file` are in, once it has one.
pub fn pictures(file: &Path) -> PathBuf {
    pictures::folder_of(file)
}

/// A conversation's log, open to be added to.
pub struct Log {
    file: File,
    path: PathBuf,
}

impl Log {
    /// Opens the log at `path`, made with its folder when it is not there.
    pub fn open(path: &Path) -> io::Result<Self> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        // It holds what was said and what the agent read: nobody else on the computer is to
        // read it, one made before this was so either.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = file.set_permissions(fs::Permissions::from_mode(0o600));
        }
        Ok(Self {
            file,
            path: path.to_owned(),
        })
    }

    pub fn sent(&mut self, message: &Value) {
        self.line(SENT, &slim(message, &self.path));
    }

    pub fn got(&mut self, message: &Value) {
        self.line(GOT, &lean(message, &self.path));
    }

    pub fn note(&mut self, note: &Value) {
        self.line(NOTE, note);
    }

    /// Adds a line, with when it was written. One that can't be written is lost: the
    /// conversation goes on without it.
    fn line(&mut self, kind: &str, value: &Value) {
        let line = format!("{}\n", json!({ kind: value, AT: now() }));
        let _ = self.file.write_all(line.as_bytes());
    }
}

/// Now, in milliseconds since 1970; 0 on a clock set before then.
pub(crate) fn now() -> u64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// `message` with its pictures as files beside the log at `log`, those it only links to as well,
/// and without what its sounds are made of, which the agent needs and a reader of the log does not.
/// What is said before the agent told that it takes pictures has links to them.
fn slim(message: &Value, log: &Path) -> Value {
    let mut kept = message.clone();
    let Some(blocks) = kept.pointer_mut("/params/prompt") else {
        return kept;
    };
    attach::with_pictures(blocks);
    for block in blocks.as_array_mut().into_iter().flatten() {
        if let Some(block) = block.as_object_mut() {
            pictures::keep(block, log);
        }
    }
    kept
}

/// `message` from the agent as it is kept. A step it did (`tool_call`, `tool_call_update`)
/// is kept without its output as the tool gave it (`rawOutput`) when the agent wrote that
/// out to be read (`content`), with its pictures as files beside the log at `log`, and with
/// each text it holds cut to `HELD_MOST_BYTES`. Anything else is kept as it came.
fn lean<'a>(message: &'a Value, log: &Path) -> Cow<'a, Value> {
    let step = message
        .pointer("/params/update")
        .and_then(Value::as_object)
        .filter(|update| {
            let kind = update.get("sessionUpdate").and_then(Value::as_str);
            matches!(kind, Some("tool_call" | "tool_call_update"))
        });
    let (Some(step), Some(params)) = (step, message.get("params").and_then(Value::as_object))
    else {
        return Cow::Borrowed(message);
    };
    let params = with(params, "update", Value::Object(lean_step(step, log)));
    let kept = message
        .as_object()
        .map(|message| with(message, "params", Value::Object(params)));
    kept.map_or(Cow::Borrowed(message), |kept| {
        Cow::Owned(Value::Object(kept))
    })
}

/// `step` without its output a second time, its pictures as files beside the log at `log`, its
/// texts cut.
fn lean_step(step: &Map<String, Value>, log: &Path) -> Map<String, Value> {
    let written_out = step
        .get("content")
        .and_then(Value::as_array)
        .is_some_and(|content| !content.is_empty());
    step.iter()
        .filter(|(name, _)| !(written_out && name.as_str() == "rawOutput"))
        .map(|(name, value)| match value {
            Value::Array(content) if name == "content" => {
                let kept = content.iter().map(|item| cut(&pictured(item, log)));
                (name.clone(), Value::Array(kept.collect()))
            }
            _ => (name.clone(), cut(value)),
        })
        .collect()
}

/// `item` of what came of a step, with the picture it holds, if it holds one, as a file beside
/// the log at `log`.
fn pictured<'a>(item: &'a Value, log: &Path) -> Cow<'a, Value> {
    if item.pointer("/content/data").is_none() {
        return Cow::Borrowed(item);
    }
    let mut item = item.clone();
    if let Some(block) = item.pointer_mut("/content").and_then(Value::as_object_mut) {
        pictures::keep(block, log);
    }
    Cow::Owned(item)
}

/// `object` with `value` under `name`, in place of what it had there. What it had there is
/// not copied: it may be large.
fn with(object: &Map<String, Value>, name: &str, value: Value) -> Map<String, Value> {
    let mut copy: Map<String, Value> = object
        .iter()
        .filter(|(held, _)| held.as_str() != name)
        .map(|(held, value)| (held.clone(), value.clone()))
        .collect();
    copy.insert(name.to_owned(), value);
    copy
}

/// `value` with every text in it cut to `HELD_MOST_BYTES`, at the end of a whole letter.
fn cut(value: &Value) -> Value {
    match value {
        Value::String(text) if text.len() > HELD_MOST_BYTES => {
            let mut end = HELD_MOST_BYTES;
            while !text.is_char_boundary(end) {
                end -= 1;
            }
            Value::String(format!("{}{CUT}", &text[..end]))
        }
        Value::Array(values) => Value::Array(values.iter().map(cut).collect()),
        Value::Object(fields) => {
            let cut = fields
                .iter()
                .map(|(name, value)| (name.clone(), cut(value)));
            Value::Object(cut.collect())
        }
        other => other.clone(),
    }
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
    let mut loading = None;
    for line in BufReader::new(File::open(path).ok()?).lines() {
        let Ok(line) = serde_json::from_str::<Value>(&line.ok()?) else {
            continue;
        };
        read(&line, &mut begun, &mut loading);
    }
    (!begun.agent.is_empty()).then_some(begun)
}

fn read(line: &Value, begun: &mut Begun, loading: &mut Option<(Value, String)>) {
    let text = |at: &str| line.pointer(at).and_then(Value::as_str).map(str::to_owned);
    if let Some(agent) = text("/note/opened/agent") {
        *loading = None;
        begun.agent = agent;
        begun.folder = text("/note/opened/folder").unwrap_or_default();
    }
    // A request to take up a conversation can fail, or the bridge can go
    // away before it is answered. Only a successful answer changes the id.
    if matches!(
        line.pointer("/sent/method").and_then(Value::as_str),
        Some("session/load" | "session/resume")
    ) {
        *loading = line
            .pointer("/sent/id")
            .cloned()
            .zip(text("/sent/params/sessionId"));
    }
    if let Some((id, session)) = loading {
        if line.pointer("/got/id") == Some(id) {
            if line.pointer("/got/result").is_some() {
                begun.session = Some(std::mem::take(session));
            }
            *loading = None;
        }
    }
    if let Some(session) = text("/got/result/sessionId").filter(|id| !id.trim().is_empty()) {
        begun.session = Some(session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restarting_uses_only_a_conversation_the_agent_actually_opened() {
        let folder = tempfile::tempdir().unwrap();
        let path = file(folder.path(), "3f2a");
        let mut log = Log::open(&path).unwrap();
        log.note(&json!({"opened":{"agent":"codex-acp","folder":"/work"}}));
        log.got(&json!({"id":2,"result":{"sessionId":"open"}}));
        let session = || begun(&path).unwrap().session.unwrap();
        log.sent(&json!({"id":3,"method":"session/load","params":{"sessionId":"gone"}}));
        assert_eq!(session(), "open");
        log.got(&json!({"id":3,"error":{"message":"gone"}}));
        assert_eq!(session(), "open");
        log.sent(&json!({"id":4,"method":"session/resume","params":{"sessionId":"old"}}));
        log.got(&json!({"id":9,"result":{}}));
        assert_eq!(session(), "open");
        log.got(&json!({"id":4,"result":null}));
        log.sent(&json!({"id":5,"method":"session/close","params":{"sessionId":"open"}}));
        assert_eq!(session(), "old");
    }

    #[test]
    fn a_log_keeps_a_line_for_each_thing_and_its_pictures_beside_it() {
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
        // Each line says when it was written, in order.
        let at: Vec<u64> = lines.iter().filter_map(|line| line[AT].as_u64()).collect();
        assert_eq!(at.len(), 3);
        assert!(at.windows(2).all(|two| two[0] <= two[1]));
        assert!(
            at[0] > 1_700_000_000_000,
            "milliseconds since 1970: {}",
            at[0]
        );
        let picture = &lines[2]["sent"]["params"]["prompt"][1];
        assert_eq!(picture["uri"], "file:///a.png");
        assert!(picture.get("data").is_none());
        // The picture is a file of its own, whatever comes of the one it was sent from.
        let kept = PathBuf::from(picture[KEPT].as_str().expect("kept"));
        assert_eq!(fs::read(&kept).expect("the picture"), [0, 0, 0]);
        assert_eq!(kept.parent(), Some(pictures(&path).as_path()));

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
    fn a_step_is_kept_without_its_output_twice_and_with_its_long_texts_cut() {
        let folder = tempfile::tempdir().expect("folder");
        let path = file(folder.path(), "3f2a");
        let mut log = Log::open(&path).expect("log");
        let long = "é".repeat(HELD_MOST_BYTES);
        let update = |update: Value| {
            json!({ "jsonrpc": "2.0", "method": "session/update",
                "params": { "sessionId": "theirs", "update": update } })
        };
        // Written out to be read, the output is kept once; a long text is cut.
        log.got(&update(
            json!({ "sessionUpdate": "tool_call_update", "toolCallId": "t1",
            "status": "completed", "rawInput": { "command": "cat big", "note": long },
            "rawOutput": { "stdout": long },
            "content": [{ "type": "content", "content": { "type": "text", "text": long } }] }),
        ));
        // With nothing written out, the output the tool gave is what there is.
        log.got(&update(
            json!({ "sessionUpdate": "tool_call", "toolCallId": "t2",
            "content": [], "rawOutput": "short" }),
        ));
        // What the agent says is kept whole.
        let said = update(json!({ "sessionUpdate": "agent_message_chunk",
            "content": { "type": "text", "text": long } }));
        log.got(&said);

        let kept = fs::read_to_string(&path).expect("kept");
        let lines: Vec<Value> = kept
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        let step = &lines[0]["got"]["params"]["update"];
        assert_eq!(lines[0]["got"]["params"]["sessionId"], "theirs");
        assert_eq!(lines[0]["got"]["method"], "session/update");
        assert!(step.get("rawOutput").is_none());
        assert_eq!(step["rawInput"]["command"], "cat big");
        assert_eq!(step["status"], "completed");
        for text in [
            &step["rawInput"]["note"],
            &step["content"][0]["content"]["text"],
        ] {
            let text = text.as_str().expect("text");
            // Half the letters fit: each is two bytes.
            assert_eq!(text.chars().count(), HELD_MOST_BYTES / 2 + 1);
            assert!(text.ends_with(CUT));
        }
        assert_eq!(lines[1]["got"]["params"]["update"]["rawOutput"], "short");
        assert_eq!(lines[2]["got"], said);
    }

    #[test]
    fn a_picture_only_linked_to_is_kept_as_it_was_when_it_was_sent() {
        let folder = tempfile::tempdir().expect("folder");
        let shot = folder.path().join("Shot 1.png");
        fs::write(&shot, "before").expect("a picture");
        let path = file(folder.path(), "3f2a");
        let mut log = Log::open(&path).expect("log");
        let files = [
            shot.to_string_lossy().into_owned(),
            "/a/notes.md".to_owned(),
        ];
        let said = attach::blocks("Look", &files, false);
        log.sent(&json!({ "id": 2, "method": "session/prompt", "params": { "prompt": said } }));
        fs::write(&shot, "after").expect("another");
        let line = fs::read_to_string(&path).expect("kept");
        let line: Value = serde_json::from_str(line.trim()).expect("json");
        let blocks = &line["sent"]["params"]["prompt"];
        assert_eq!(blocks[1]["uri"], said[1]["uri"]);
        let kept = blocks[1][KEPT].as_str().expect("kept");
        assert_eq!(fs::read(kept).expect("the picture"), b"before");
        assert_eq!(blocks[2], said[2]);
    }

    #[test]
    fn a_picture_a_step_gave_is_a_file_beside_the_log_and_goes_with_it() {
        let folder = tempfile::tempdir().expect("folder");
        let path = file(folder.path(), "3f2a");
        let mut log = Log::open(&path).expect("log");
        // More than a text is cut to: cut, it would be no picture.
        let data = "QUJD".repeat(HELD_MOST_BYTES);
        let step = |id: &str, kind: &str| {
            json!({ "method": "session/update", "params": { "sessionId": "theirs", "update": {
                "sessionUpdate": "tool_call_update", "toolCallId": id, "content": [
                    { "type": "content", "content": { "type": "text", "text": "Shot" } },
                    { "type": "content",
                      "content": { "type": "image", "mimeType": kind, "data": data } },
                ] } } })
        };
        log.got(&step("t1", "image/png"));
        log.got(&step("t2", "image/png"));
        log.got(&step("t3", "image/x-unknown"));
        let read = || fs::read_to_string(&path).expect("kept");
        let lines: Vec<Value> = read()
            .lines()
            .map(|line| serde_json::from_str(line).expect("json"))
            .collect();
        let block = |line: usize| &lines[line]["got"]["params"]["update"]["content"][1]["content"];
        let kept = PathBuf::from(block(0)[KEPT].as_str().expect("kept"));
        assert_eq!(
            fs::read(&kept).expect("whole"),
            "ABC".repeat(HELD_MOST_BYTES).as_bytes()
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = |path: &Path| fs::metadata(path).expect("it").permissions().mode() & 0o777;
            assert_eq!(mode(&kept), 0o600);
            assert_eq!(mode(&pictures(&path)), 0o700);
        }
        // Given again it is the same file, and nothing half written is left beside it.
        assert_eq!(block(1)[KEPT], block(0)[KEPT]);
        assert_eq!(fs::read_dir(pictures(&path)).expect("folder").count(), 1);
        // One of a kind that is not kept leaves its line without what it was made of.
        assert!(block(2).get("data").is_none() && block(2).get(KEPT).is_none());

        // The pictures go with the log, and a bridge still going makes none after.
        remove(&path).expect("removed");
        assert!(!path.exists() && !pictures(&path).exists());
        log.got(&step("t4", "image/png"));
        assert!(!pictures(&path).exists());
        assert!(remove(&path).is_err());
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
