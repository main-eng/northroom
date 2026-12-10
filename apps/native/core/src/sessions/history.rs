//! What was said in a session, read from the history its agent keeps (ADR-0016): what the
//! person asked, what the agent answered and what it did between, for a paired device to show
//! as a conversation where a terminal is hard to read.
//!
//! Each agent keeps its history its own way, in a file it does not document and may change. So
//! a history is only read, never written; a line that does not read as expected is passed
//! over; and a history that reads as nothing is none, which leaves the device showing the
//! terminal as before. Nothing read here is kept, and it goes only to the person's own devices.

use crate::terminal::agent::Agent;
use serde::Serialize;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// The most characters of one thing said that are kept.
const TEXT_MOST_CHARS: usize = 64 * 1024;
/// The most characters of one step.
const STEP_MOST_CHARS: usize = 160;
/// The most steps one part holds; the steps after them start another.
const STEPS_MOST: usize = 200;
/// The most parts one answer carries, and the most bytes of them: well inside the link's
/// longest message.
pub const PARTS_MOST: usize = 100;
const ANSWER_MOST_BYTES: usize = 1024 * 1024;
/// The most of a history's end read. One longer than this keeps its newest part.
const READ_MOST_BYTES: u64 = 256 * 1024 * 1024;
/// The most of a history held in memory at once, but for a line longer than it: a history is
/// read a piece at a time, each ending with a whole line.
const PIECE_BYTES: u64 = 4 * 1024 * 1024;

/// One part of a conversation, in the order it happened.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "part", rename_all = "kebab-case")]
pub enum Part {
    /// What the person asked.
    You { text: String },
    /// What the agent answered, as it wrote it (Markdown).
    Said { text: String },
    /// What the agent did between its words, a step a line.
    Did { steps: Vec<String> },
}

impl Part {
    /// About how many bytes the part is as a message. A part that has grown weighs more.
    pub(crate) fn weight(&self) -> usize {
        match self {
            Self::You { text } | Self::Said { text } => text.len(),
            Self::Did { steps } => steps.iter().map(|step| step.len() + 4).sum(),
        }
    }
}

/// Which parts a device asks for: `count` of them, the ones from part `from` on, else the ones
/// just before part `before`, else the newest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Which {
    pub before: Option<usize>,
    pub from: Option<usize>,
    pub count: usize,
}

/// The parts of `parts` that `window` asks for, and the number of the first. No more than one
/// answer holds: asked for from a part on, the later ones wait; else the earlier ones do.
pub fn windowed(parts: &[Part], window: Which) -> (usize, &[Part]) {
    let count = window.count.clamp(1, PARTS_MOST);
    if let Some(from) = window.from {
        let start = from.min(parts.len());
        let mut end = start.saturating_add(count).min(parts.len());
        while end - start > 1 && weight(&parts[start..end]) > ANSWER_MOST_BYTES {
            end -= 1;
        }
        return (start, &parts[start..end]);
    }
    let end = window
        .before
        .map_or(parts.len(), |before| before.min(parts.len()));
    let mut start = end.saturating_sub(count);
    while end - start > 1 && weight(&parts[start..end]) > ANSWER_MOST_BYTES {
        start += 1;
    }
    (start, &parts[start..end])
}

fn weight(parts: &[Part]) -> usize {
    parts.iter().map(Part::weight).sum()
}

/// Reads one line of an agent's history into the parts so far.
type Reader = fn(&serde_json::Value, &mut Vec<Part>);

/// A session's history as far as it has been read. The file only grows, so reading again
/// (`catch_up`) takes up where the last reading stopped.
pub struct Reading {
    path: PathBuf,
    reader: Reader,
    /// The bytes read so far, up to the end of the last whole line.
    read: u64,
    parts: Vec<Part>,
}

impl Reading {
    /// The history `agent` keeps of `conversation` under the person's `home`, nothing read
    /// yet. `None` for an agent whose history is not known here, or when it keeps none of this
    /// conversation.
    pub fn of(agent: Agent, home: &Path, conversation: &str) -> Option<Self> {
        let (path, reader): (PathBuf, Reader) = match agent {
            Agent::Claude => (claude_file(home, conversation)?, claude_line),
            // Their histories have no reader yet: a device shows their terminals.
            Agent::Codex | Agent::Cursor | Agent::Antigravity | Agent::OpenCode | Agent::Gemini => {
                return None
            }
        };
        Some(Self {
            path,
            reader,
            read: 0,
            parts: Vec::new(),
        })
    }

    /// Reads what the agent has written since the last reading. A file that can't be read
    /// leaves the parts as they were; one shorter than what was read is read from its start.
    pub fn catch_up(&mut self) {
        let Ok(mut file) = fs::File::open(&self.path) else {
            return;
        };
        let length = file.metadata().map_or(0, |details| details.len());
        if length < self.read {
            self.read = 0;
            self.parts.clear();
        }
        // A history too long to read is read from where its last part begins, the line cut at
        // that point left out.
        let skipped = (length - self.read).saturating_sub(READ_MOST_BYTES);
        if skipped > 0 {
            let from = self.read + skipped;
            let cut = whole_lines(&mut file, from, PIECE_BYTES);
            let Some(end) = cut.and_then(|cut| cut.iter().position(|byte| *byte == b'\n')) else {
                return;
            };
            self.read = from + end as u64 + 1;
        }
        while let Some(lines) = whole_lines(&mut file, self.read, PIECE_BYTES) {
            self.read_lines(&lines);
        }
    }

    /// Reads `lines`, the whole lines that follow what was read, into the parts.
    fn read_lines(&mut self, lines: &[u8]) {
        for line in lines.split(|byte| *byte == b'\n') {
            if let Ok(line) = serde_json::from_slice::<serde_json::Value>(line) {
                (self.reader)(&line, &mut self.parts);
            }
        }
        self.read += lines.len() as u64;
    }

    pub fn parts(&self) -> &[Part] {
        &self.parts
    }
}

/// The whole lines of `file` from byte `from` on, the last one's end included: about `piece`
/// bytes of them, or one line however long when it is longer than that. `None` when no whole
/// line is there: at the file's end, where the last line may be half written and is read once
/// its end is, or when the file can't be read.
fn whole_lines(file: &mut fs::File, from: u64, piece: u64) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(from)).ok()?;
    let mut bytes = Vec::new();
    let mut more = piece;
    loop {
        let had = bytes.len();
        let got = file.by_ref().take(more).read_to_end(&mut bytes).ok()? as u64;
        if let Some(end) = bytes[had..].iter().rposition(|byte| *byte == b'\n') {
            bytes.truncate(had + end + 1);
            return Some(bytes);
        }
        if got < more {
            return None;
        }
        // A line longer than what was read: twice as much is tried.
        more = bytes.len() as u64;
    }
}

/// `text` as one thing said: its ends trimmed, cut to what is kept. `None` for nothing.
fn said(text: &str) -> Option<String> {
    let text = text.trim();
    (!text.is_empty()).then(|| crate::sessions::shortened(text, TEXT_MOST_CHARS))
}

/// Adds a step to what the agent is doing, after its last words.
fn did(parts: &mut Vec<Part>, step: String) {
    match parts.last_mut() {
        Some(Part::Did { steps }) if steps.len() < STEPS_MOST => steps.push(step),
        _ => parts.push(Part::Did { steps: vec![step] }),
    }
}

/// One step in words: what the agent said it was for when it said, else the tool and the file,
/// command or search it was used on, else the tool alone.
fn step(tool: &str, input: &serde_json::Value) -> String {
    let given = |key: &&str| {
        let words = input.get(*key)?.as_str()?;
        let line = words.split_whitespace().collect::<Vec<_>>().join(" ");
        (!line.is_empty()).then_some(line)
    };
    // A tool another program lends is named `mcp__<program>__<tool>`.
    let tool = tool.rsplit("__").next().unwrap_or(tool);
    let words = if let Some(purpose) = given(&"description") {
        purpose
    } else if let Some(path) = ["file_path", "path", "notebook_path"]
        .iter()
        .find_map(given)
    {
        let name = path.rsplit(['/', '\\']).next().unwrap_or(&path);
        format!("{tool} {name}")
    } else if let Some(what) = ["command", "pattern", "query", "url", "skill", "prompt"]
        .iter()
        .find_map(given)
    {
        format!("{tool} {what}")
    } else {
        tool.to_owned()
    };
    crate::sessions::shortened(&words, STEP_MOST_CHARS)
}

// MARK: Claude Code

/// Where Claude Code keeps `conversation`: `~/.claude/projects/<a name for its folder>/<id>.jsonl`,
/// one JSON object a line. The folder's name is Claude Code's to choose, so each is looked in.
fn claude_file(home: &Path, conversation: &str) -> Option<PathBuf> {
    if !crate::terminal::resume::is_conversation_id(conversation) {
        return None;
    }
    let name = format!("{conversation}.jsonl");
    fs::read_dir(home.join(".claude").join("projects"))
        .ok()?
        .filter_map(Result::ok)
        .map(|folder| folder.path().join(&name))
        .find(|file| file.is_file())
}

/// Whether `line` says `flag` of itself.
fn flagged(line: &serde_json::Value, flag: &str) -> bool {
    line.get(flag).and_then(serde_json::Value::as_bool) == Some(true)
}

/// One line of Claude Code's history. A `user` line is what the person typed when its content
/// is text; the same kind of line carries what a tool answered and what Claude Code told the
/// agent itself, which are not the person's words. An `assistant` line holds blocks: `text` is
/// what the agent said, `tool_use` a step, and its thinking is left out.
fn claude_line(line: &serde_json::Value, parts: &mut Vec<Part>) {
    use serde_json::Value;
    // An agent another agent started, a note Claude Code wrote itself, and its summary of
    // earlier turns.
    if ["isSidechain", "isMeta", "isCompactSummary"]
        .iter()
        .any(|flag| flagged(line, flag))
    {
        return;
    }
    let Some(content) = line.pointer("/message/content") else {
        return;
    };
    match line.get("type").and_then(Value::as_str) {
        Some("user") => {
            if let Some(text) = typed(line, content) {
                parts.push(Part::You { text });
            }
        }
        Some("assistant") => {
            for block in content.as_array().into_iter().flatten() {
                agent_block(block, parts);
            }
        }
        _ => {}
    }
}

/// What kind of block of a line's content `block` is.
fn kind_of(block: &serde_json::Value) -> Option<&str> {
    block.get("type").and_then(serde_json::Value::as_str)
}

/// What the person typed, from a `user` line whose content is `content`: none when the line is
/// what a tool answered or what Claude Code wrote in the person's place.
fn typed(line: &serde_json::Value, content: &serde_json::Value) -> Option<String> {
    use serde_json::Value;
    let origin = line.pointer("/origin/kind").and_then(Value::as_str);
    if origin.is_some_and(|origin| origin != "human") {
        return None;
    }
    let text = match content {
        Value::String(text) => text.clone(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|block| kind_of(block) == Some("text"))
            .filter_map(|block| block.get("text")?.as_str())
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => return None,
    };
    // What Claude Code wrote in the person's place is in tags or brackets of its own.
    let written = text.trim_start();
    if written.starts_with('<') || written.starts_with("[Request interrupted") {
        return None;
    }
    said(&text)
}

/// One block of an `assistant` line: `text` is what the agent said and `tool_use` a step.
fn agent_block(block: &serde_json::Value, parts: &mut Vec<Part>) {
    use serde_json::Value;
    match kind_of(block) {
        Some("text") => {
            let text = block.get("text").and_then(Value::as_str);
            if let Some(text) = text.and_then(said) {
                parts.push(Part::Said { text });
            }
        }
        Some("tool_use") => {
            let tool = block.get("name").and_then(Value::as_str).unwrap_or("");
            let input = block.get("input").unwrap_or(&Value::Null);
            if !tool.is_empty() {
                did(parts, step(tool, input));
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    const ID: &str = "0734a619-04ea-49e9-90f0-894b901ce8c8";

    /// A home whose Claude Code keeps conversation `ID` as `lines`.
    fn home(lines: &[&str]) -> (tempfile::TempDir, PathBuf) {
        let home = tempfile::tempdir().expect("home");
        let folder = home.path().join(".claude/projects/-Users-someone-Work");
        fs::create_dir_all(&folder).expect("folder");
        fs::create_dir_all(home.path().join(".claude/projects/-Users-someone-Other"))
            .expect("another folder");
        let file = folder.join(format!("{ID}.jsonl"));
        fs::write(
            &file,
            lines
                .iter()
                .map(|line| format!("{line}\n"))
                .collect::<String>(),
        )
        .expect("history");
        (home, file)
    }

    fn read(lines: &[&str]) -> Vec<Part> {
        let (home, _file) = home(lines);
        let mut reading = Reading::of(Agent::Claude, home.path(), ID).expect("a history");
        reading.catch_up();
        reading.parts().to_vec()
    }

    fn you(text: &str) -> Part {
        Part::You {
            text: text.to_owned(),
        }
    }

    fn said_part(text: &str) -> Part {
        Part::Said {
            text: text.to_owned(),
        }
    }

    const ASKED: &str = r#"{"type":"user","origin":{"kind":"human"},"message":{"role":"user","content":"Sort the new transactions"}}"#;
    const ANSWERED: &str = r#"{"type":"assistant","message":{"content":[{"type":"text","text":"Sorted 41.\n\n- 38 matched"}]}}"#;

    #[test]
    fn a_conversation_reads_as_what_was_asked_done_and_said() {
        let parts = read(&[
            r#"{"type":"mode","mode":"default","sessionId":"x"}"#,
            ASKED,
            r#"{"type":"assistant","message":{"content":[{"type":"thinking","thinking":"hm"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"/Users/someone/Work/money.db"}}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"tool_result","content":"rows"}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"python3 money.py sync","description":"Sync  the\nbank"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"mcp__massive__call_api","input":{"store_as":"t"}}]}}"#,
            r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Grep","input":{"pattern":"fn main"}}]}}"#,
            ANSWERED,
        ]);
        assert_eq!(
            parts,
            [
                you("Sort the new transactions"),
                Part::Did {
                    steps: vec![
                        "Read money.db".to_owned(),
                        "Sync the bank".to_owned(),
                        "call_api".to_owned(),
                        "Grep fn main".to_owned(),
                    ]
                },
                said_part("Sorted 41.\n\n- 38 matched"),
            ]
        );
    }

    #[test]
    fn only_the_person_s_own_words_are_theirs() {
        let parts = read(&[
            r#"{"type":"user","isMeta":true,"message":{"content":"a note Claude Code wrote"}}"#,
            r#"{"type":"user","origin":{"kind":"task-notification"},"message":{"content":"a task ended"}}"#,
            r#"{"type":"user","message":{"content":"<command-name>/clear</command-name>"}}"#,
            r#"{"type":"user","message":{"content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#,
            r#"{"type":"user","isCompactSummary":true,"message":{"content":"Earlier, in short"}}"#,
            r#"{"type":"user","isSidechain":true,"message":{"content":"asked of another agent"}}"#,
            r#"{"type":"assistant","isSidechain":true,"message":{"content":[{"type":"text","text":"its answer"}]}}"#,
            r#"{"type":"user","message":{"content":[{"type":"image","source":{}},{"type":"text","text":" What is this? "}]}}"#,
        ]);
        assert_eq!(parts, [you("What is this?")]);
    }

    #[test]
    fn what_does_not_read_as_a_line_is_passed_over() {
        let parts = read(&[
            "not json",
            r#"{"type":"assistant"}"#,
            r#"{"type":"assistant","message":{"content":"words, not blocks"}}"#,
            r#"{"type":"user","message":{"content":7}}"#,
            r#"["a","list"]"#,
            ANSWERED,
        ]);
        assert_eq!(parts, [said_part("Sorted 41.\n\n- 38 matched")]);
    }

    #[test]
    fn reading_again_takes_up_where_it_stopped() {
        let (home, file) = home(&[ASKED]);
        let mut reading = Reading::of(Agent::Claude, home.path(), ID).expect("a history");
        reading.catch_up();
        assert_eq!(reading.parts().len(), 1);

        // Half a line is not read until its end is written.
        let (first, rest) = ANSWERED.split_at(40);
        let mut grown = fs::OpenOptions::new()
            .append(true)
            .open(&file)
            .expect("open");
        grown.write_all(first.as_bytes()).expect("half a line");
        reading.catch_up();
        assert_eq!(reading.parts().len(), 1);
        grown
            .write_all(format!("{rest}\n").as_bytes())
            .expect("its end");
        reading.catch_up();
        reading.catch_up();
        assert_eq!(reading.parts().len(), 2);

        // Written anew and shorter, it is read from its start.
        fs::write(&file, format!("{ANSWERED}\n")).expect("anew");
        reading.catch_up();
        assert_eq!(reading.parts(), [said_part("Sorted 41.\n\n- 38 matched")]);
    }

    #[test]
    fn a_history_is_read_a_piece_at_a_time_each_ending_with_a_whole_line() {
        let folder = tempfile::tempdir().expect("folder");
        let path = folder.path().join("lines");
        let lines = |text: &str, from, piece| {
            fs::write(&path, text).expect("lines");
            let mut file = fs::File::open(&path).expect("open");
            whole_lines(&mut file, from, piece).map(|bytes| String::from_utf8(bytes).expect("text"))
        };
        // A piece ends with the last whole line in it, and the next takes up after it.
        assert_eq!(lines("ab\ncd\nef", 0, 4).as_deref(), Some("ab\n"));
        assert_eq!(lines("ab\ncd\nef", 3, 4).as_deref(), Some("cd\n"));
        // A last line with no end yet is not read, and nothing is past the file's end.
        assert_eq!(lines("ab\ncd\nef", 6, 4), None);
        assert_eq!(lines("ab\ncd\nef", 8, 4), None);
        // A line longer than a piece is read whole, with the whole lines read along with it.
        assert_eq!(
            lines("abcdefgh\nij\nk", 0, 2).as_deref(),
            Some("abcdefgh\nij\n")
        );

        // So a history with such a line in it reads as it would have in one go.
        let long = format!(
            r#"{{"type":"user","message":{{"content":[{{"type":"tool_result","content":"{}"}}]}}}}"#,
            "x".repeat(PIECE_BYTES as usize + 1)
        );
        assert_eq!(read(&[ASKED, &long, ANSWERED]), read(&[ASKED, ANSWERED]));
        assert_eq!(read(&[ASKED, ANSWERED]).len(), 2);
    }

    #[test]
    fn a_history_is_found_by_its_conversation_only() {
        let (home, _file) = home(&[ASKED]);
        assert!(Reading::of(Agent::Claude, home.path(), ID).is_some());
        assert!(Reading::of(Agent::Claude, home.path(), "another-conversation").is_none());
        assert!(Reading::of(Agent::Claude, home.path(), "../../../etc/passwd").is_none());
        assert!(Reading::of(Agent::Codex, home.path(), ID).is_none());
        let empty = tempfile::tempdir().expect("home");
        assert!(Reading::of(Agent::Claude, empty.path(), ID).is_none());
    }

    #[test]
    fn many_steps_and_long_words_are_held_to_what_is_kept() {
        let tool = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{}}]}}"#;
        let long = format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"text","text":"{}"}}]}}}}"#,
            "word ".repeat(TEXT_MOST_CHARS)
        );
        let mut lines = vec![tool; STEPS_MOST + 1];
        lines.push(&long);
        let parts = read(&lines);
        let [Part::Did { steps: first }, Part::Did { steps: second }, Part::Said { text }] =
            parts.as_slice()
        else {
            panic!("two runs of steps and what was said: {}", parts.len());
        };
        assert_eq!((first.len(), second.len()), (STEPS_MOST, 1));
        assert!(text.chars().count() <= TEXT_MOST_CHARS);
        assert!(text.ends_with('…'));
    }

    #[test]
    fn a_window_is_the_newest_parts_the_ones_before_or_the_ones_from_a_part_on() {
        let parts: Vec<Part> = (0..10).map(|number| you(&number.to_string())).collect();
        let window = |before, from, count| {
            let (first, found) = windowed(
                &parts,
                Which {
                    before,
                    from,
                    count,
                },
            );
            (first, found.len())
        };
        assert_eq!(window(None, None, 4), (6, 4));
        assert_eq!(window(Some(6), None, 4), (2, 4));
        assert_eq!(window(Some(2), None, 4), (0, 2));
        assert_eq!(window(None, Some(9), 4), (9, 1));
        assert_eq!(window(None, Some(10), 4), (10, 0));
        assert_eq!(window(None, Some(99), 4), (10, 0));
        assert_eq!(window(Some(99), None, 0), (9, 1));
        assert_eq!(window(None, None, 5000), (0, 10));
    }

    #[test]
    fn a_window_holds_no_more_than_one_answer_does() {
        let heavy = said_part(&"x".repeat(ANSWER_MOST_BYTES / 2 + 1));
        let parts = vec![heavy.clone(), heavy.clone(), heavy];
        let newest = Which {
            count: 3,
            ..Which::default()
        };
        assert_eq!(windowed(&parts, newest).0, 2);
        let from_first = Which {
            from: Some(0),
            count: 3,
            ..Which::default()
        };
        let (first, found) = windowed(&parts, from_first);
        assert_eq!((first, found.len()), (0, 1));
    }
}
