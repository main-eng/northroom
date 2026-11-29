//! The conversations agents keep on this computer, wherever they were started: in a terminal
//! here, in another terminal, or in the agent's own app. A folder's past conversations are
//! listed under it and resume in a session (ADR-0005).
//!
//! Each agent keeps its history its own way, in files it does not document and may change.
//! So a store is only read, never written; only a conversation's id, folder, title and time
//! are taken from it; and a file that does not read as expected is passed over, so a store
//! whose format has moved lists fewer conversations and nothing else goes wrong. Nothing read
//! here leaves this computer.
//!
//! An agent with no reader here (`reader`) is still resumed from the sessions it ran in
//! (`sessions::recent`); it only has no history from elsewhere.

use crate::terminal::agent::Agent;
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// How many of a store's newest conversations are read. A store holds every conversation ever
/// had; only the latest are worth listing.
const NEWEST: usize = 60;
/// How much of each end of a conversation's file is read for its folder and title.
const END_BYTES: u64 = 256 * 1024;
/// The longest title kept, in characters.
const TITLE_CHARS: usize = 80;

/// A conversation an agent keeps, as it was last seen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Past {
    pub agent: Agent,
    /// The id the agent resumes it by (`resume::is_conversation_id`).
    pub id: String,
    /// The folder it ran in.
    pub folder: PathBuf,
    /// What it was about, in the agent's own words; its label when it kept none.
    pub title: String,
    /// When its file last changed, in seconds since the epoch.
    pub seen: i64,
}

/// Reads one agent's store under the person's `home` for conversations in `drive` or a folder
/// inside it.
type Reader = fn(&Path, &Path) -> Vec<Past>;

/// The reader for `agent`'s store, for the agents whose stores are known.
fn reader(agent: Agent) -> Option<Reader> {
    match agent {
        Agent::Claude => Some(claude),
        Agent::Codex => Some(codex),
        // Their stores are not known yet: none was found holding a conversation to learn its
        // form from.
        Agent::Cursor | Agent::Antigravity | Agent::OpenCode | Agent::Gemini => None,
    }
}

/// Every conversation the agents keep under `home` that ran in `drive` or a folder inside it,
/// most recent first.
pub fn read(home: &Path, drive: &Path) -> Vec<Past> {
    let mut past: Vec<Past> = Agent::ALL
        .into_iter()
        .filter_map(reader)
        .flat_map(|read| read(home, drive))
        .collect();
    past.sort_by(|left, right| right.seen.cmp(&left.seen).then(left.id.cmp(&right.id)));
    past
}

/// A file's last change, in seconds since the epoch.
fn changed(path: &Path) -> Option<i64> {
    let changed = fs::metadata(path).ok()?.modified().ok()?;
    Some(changed.duration_since(UNIX_EPOCH).ok()?.as_secs() as i64)
}

/// The `NEWEST` of `files` by last change, newest first, each with that time.
fn newest(files: Vec<PathBuf>) -> Vec<(PathBuf, i64)> {
    let mut dated: Vec<(PathBuf, i64)> = files
        .into_iter()
        .filter_map(|file| changed(&file).map(|seen| (file, seen)))
        .collect();
    dated.sort_by_key(|(_, seen)| std::cmp::Reverse(*seen));
    dated.truncate(NEWEST);
    dated
}

/// The files in `folder` with `extension`; none when it cannot be listed.
fn files_in(folder: &Path, extension: &str) -> Vec<PathBuf> {
    let Ok(listed) = fs::read_dir(folder) else {
        return Vec::new();
    };
    listed
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|found| found.to_str()) == Some(extension))
        .collect()
}

/// The folders in `folder`; none when it cannot be listed.
fn folders_in(folder: &Path) -> Vec<PathBuf> {
    let Ok(listed) = fs::read_dir(folder) else {
        return Vec::new();
    };
    listed
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect()
}

/// A title as it is listed: one line, cut to `TITLE_CHARS`. `None` for nothing to show.
fn titled(words: &str) -> Option<String> {
    let line = words.split_whitespace().collect::<Vec<_>>().join(" ");
    (!line.is_empty()).then(|| crate::sessions::shortened(&line, TITLE_CHARS))
}

/// The lines of the first `END_BYTES` of `file`, the last one left out when it was cut.
fn first_lines(file: &Path) -> Vec<String> {
    let Ok(opened) = fs::File::open(file) else {
        return Vec::new();
    };
    let mut text = Vec::new();
    if opened.take(END_BYTES).read_to_end(&mut text).is_err() {
        return Vec::new();
    }
    let whole = (text.len() as u64) < END_BYTES;
    let text = String::from_utf8_lossy(&text);
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    if !whole {
        lines.pop();
    }
    lines
}

/// The lines of the last `END_BYTES` of `file`, the first one left out when it was cut.
fn last_lines(file: &Path) -> Vec<String> {
    let Ok(mut opened) = fs::File::open(file) else {
        return Vec::new();
    };
    let length = opened.metadata().map_or(0, |metadata| metadata.len());
    let from = length.saturating_sub(END_BYTES);
    let mut text = Vec::new();
    if opened.seek(SeekFrom::Start(from)).is_err() || opened.read_to_end(&mut text).is_err() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&text);
    text.lines()
        .skip(usize::from(from > 0))
        .map(str::to_owned)
        .collect()
}

/// The text at `key` of the JSON object `line`, when it is one of `kind`.
fn said(line: &str, kind: &str, key: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(line).ok()?;
    (value.get("type")?.as_str()? == kind).then_some(())?;
    Some(value.get(key)?.as_str()?.to_owned())
}

// MARK: Claude Code

/// The name Claude Code gives the folder that holds the conversations of `folder`: its path
/// with everything but ASCII letters and digits turned into '-'.
fn claude_folder_name(folder: &Path) -> String {
    folder
        .to_string_lossy()
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() {
                letter
            } else {
                '-'
            }
        })
        .collect()
}

/// Claude Code's conversations in `drive`: `~/.claude/projects/<folder name>/<id>.jsonl`, one
/// JSON object a line.
fn claude(home: &Path, drive: &Path) -> Vec<Past> {
    let within = claude_folder_name(drive);
    let files: Vec<PathBuf> = folders_in(&home.join(".claude").join("projects"))
        .into_iter()
        .filter(|folder| {
            folder
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with(&within))
        })
        .flat_map(|folder| files_in(&folder, "jsonl"))
        .collect();
    newest(files)
        .into_iter()
        .filter_map(|(file, seen)| claude_conversation(&file, seen, drive))
        .collect()
}

/// The conversation Claude Code keeps in `file`. `None` unless its name is an id and it ran in
/// `drive`: two folders can share a folder name here, so the folder is read from the file.
fn claude_conversation(file: &Path, seen: i64, drive: &Path) -> Option<Past> {
    let id = file.file_stem()?.to_str()?.to_owned();
    crate::terminal::resume::is_conversation_id(&id).then_some(())?;
    let folder = first_lines(file).iter().find_map(|line| {
        let value: serde_json::Value = serde_json::from_str(line).ok()?;
        Some(PathBuf::from(value.get("cwd")?.as_str()?))
    })?;
    folder.starts_with(drive).then_some(())?;
    // The title Claude Code gave it last, else what was asked last.
    let ending = last_lines(file);
    let last = |kind: &str, key: &str| ending.iter().rev().find_map(|line| said(line, kind, key));
    let title = last("ai-title", "aiTitle")
        .or_else(|| last("last-prompt", "lastPrompt"))
        .and_then(|words| titled(&words))
        .unwrap_or_else(|| Agent::Claude.label().to_owned());
    Some(Past {
        agent: Agent::Claude,
        id,
        folder,
        title,
        seen,
    })
}

// MARK: Codex

/// Codex's conversations in `drive`: `~/.codex/sessions/<year>/<month>/<day>/rollout-….jsonl`,
/// whose first line says the conversation's id and folder. Their names are in
/// `~/.codex/session_index.jsonl`.
fn codex(home: &Path, drive: &Path) -> Vec<Past> {
    let store = home.join(".codex");
    let days = folders_in(&store.join("sessions"))
        .into_iter()
        .flat_map(|year| folders_in(&year))
        .flat_map(|month| folders_in(&month));
    let files: Vec<PathBuf> = days.flat_map(|day| files_in(&day, "jsonl")).collect();
    let names = codex_names(&store.join("session_index.jsonl"));
    newest(files)
        .into_iter()
        .filter_map(|(file, seen)| codex_conversation(&file, seen, drive, &names))
        .collect()
}

/// Each conversation's name by its id, the last written winning.
fn codex_names(index: &Path) -> std::collections::HashMap<String, String> {
    let Ok(opened) = fs::File::open(index) else {
        return std::collections::HashMap::new();
    };
    BufReader::new(opened)
        .lines()
        .map_while(Result::ok)
        .filter_map(|line| {
            let value: serde_json::Value = serde_json::from_str(&line).ok()?;
            let id = value.get("id")?.as_str()?.to_owned();
            Some((id, value.get("thread_name")?.as_str()?.to_owned()))
        })
        .collect()
}

/// The conversation Codex keeps in `file`. `None` unless its first line gives an id and a
/// folder in `drive`.
fn codex_conversation(
    file: &Path,
    seen: i64,
    drive: &Path,
    names: &std::collections::HashMap<String, String>,
) -> Option<Past> {
    let mut first = String::new();
    BufReader::new(fs::File::open(file).ok()?)
        .read_line(&mut first)
        .ok()?;
    let value: serde_json::Value = serde_json::from_str(&first).ok()?;
    (value.get("type")?.as_str()? == "session_meta").then_some(())?;
    let about = value.get("payload")?;
    let id = about.get("id")?.as_str()?.to_owned();
    crate::terminal::resume::is_conversation_id(&id).then_some(())?;
    let folder = PathBuf::from(about.get("cwd")?.as_str()?);
    folder.starts_with(drive).then_some(())?;
    let title = names
        .get(&id)
        .and_then(|name| titled(name))
        .unwrap_or_else(|| Agent::Codex.label().to_owned());
    Some(Past {
        agent: Agent::Codex,
        id,
        folder,
        title,
        seen,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().expect("a folder")).expect("folders");
        fs::write(path, text).expect("written");
    }

    /// A home with Claude Code and Codex stores holding conversations in and out of
    /// `/drive`.
    fn home() -> tempfile::TempDir {
        let home = tempfile::tempdir().expect("home");
        let claude = home.path().join(".claude/projects");
        write(
            &claude.join("-drive-Films/aaaa-1111.jsonl"),
            concat!(
                r#"{"type":"mode","sessionId":"aaaa-1111"}"#,
                "\n",
                r#"{"type":"user","cwd":"/drive/Films","message":{}}"#,
                "\n",
                r#"{"type":"ai-title","aiTitle":"First cut","sessionId":"aaaa-1111"}"#,
                "\n",
                r#"{"type":"last-prompt","lastPrompt":"trim the ending"}"#,
                "\n",
                r#"{"type":"ai-title","aiTitle":"Trim the ending  of the\nfilm","sessionId":"aaaa-1111"}"#,
                "\n",
            ),
        );
        // No title of its own: what was asked last stands in.
        write(
            &claude.join("-drive/bbbb-2222.jsonl"),
            concat!(
                r#"{"type":"user","cwd":"/drive"}"#,
                "\n",
                r#"{"type":"last-prompt","lastPrompt":"list the files"}"#,
                "\n",
            ),
        );
        // Another folder that shares the drive's folder name, and one that is not a drive's.
        write(
            &claude.join("-drive-x/cccc-3333.jsonl"),
            concat!(r#"{"type":"user","cwd":"/drive.x"}"#, "\n"),
        );
        write(
            &claude.join("-elsewhere/dddd-4444.jsonl"),
            concat!(r#"{"type":"user","cwd":"/elsewhere"}"#, "\n"),
        );
        // Not a conversation: a name that is no id, and a file with no folder in it.
        write(&claude.join("-drive/not an id.jsonl"), "{}\n");
        write(&claude.join("-drive/eeee-5555.jsonl"), "not json\n");

        let codex = home.path().join(".codex");
        write(
            &codex.join("sessions/2026/11/29/rollout-a.jsonl"),
            concat!(
                r#"{"type":"session_meta","payload":{"id":"01a2-codex","cwd":"/drive/Films"}}"#,
                "\n",
                r#"{"type":"event"}"#,
                "\n",
            ),
        );
        write(
            &codex.join("sessions/2026/11/28/rollout-b.jsonl"),
            concat!(
                r#"{"type":"session_meta","payload":{"id":"01a3-codex","cwd":"/other"}}"#,
                "\n",
            ),
        );
        write(
            &codex.join("session_index.jsonl"),
            concat!(
                r#"{"id":"01a2-codex","thread_name":"Old name"}"#,
                "\n",
                r#"{"id":"01a2-codex","thread_name":"Colour the film"}"#,
                "\n",
            ),
        );
        home
    }

    fn found(past: &[Past]) -> Vec<(Agent, &str, &str, &str)> {
        let mut found: Vec<_> = past
            .iter()
            .map(|each| {
                (
                    each.agent,
                    each.id.as_str(),
                    each.folder.to_str().expect("a path"),
                    each.title.as_str(),
                )
            })
            .collect();
        found.sort_by_key(|each| each.1);
        found
    }

    #[test]
    fn each_agents_conversations_in_the_drive_are_read_with_their_folder_and_title() {
        let home = home();
        let past = read(home.path(), Path::new("/drive"));
        assert_eq!(
            found(&past),
            [
                (
                    Agent::Codex,
                    "01a2-codex",
                    "/drive/Films",
                    "Colour the film"
                ),
                (
                    Agent::Claude,
                    "aaaa-1111",
                    "/drive/Films",
                    "Trim the ending of the film"
                ),
                (Agent::Claude, "bbbb-2222", "/drive", "list the files"),
            ]
        );
        assert!(past.windows(2).all(|pair| pair[0].seen >= pair[1].seen));
    }

    #[test]
    fn a_home_with_no_stores_or_a_store_gone_wrong_has_no_past() {
        let empty = tempfile::tempdir().expect("home");
        assert!(read(empty.path(), Path::new("/drive")).is_empty());
        // A store whose files are not what was expected lists nothing, and reads as no error.
        write(
            &empty.path().join(".claude/projects/-drive/ffff-6666.jsonl"),
            "",
        );
        write(
            &empty
                .path()
                .join(".codex/sessions/2026/11/29/rollout-z.jsonl"),
            "[]\n",
        );
        write(
            &empty.path().join(".codex/session_index.jsonl"),
            "nothing\n",
        );
        assert!(read(empty.path(), Path::new("/drive")).is_empty());
    }

    #[test]
    fn a_long_conversation_is_read_from_its_two_ends() {
        let home = tempfile::tempdir().expect("home");
        let filler = format!("{}\n", r#"{"type":"assistant","message":"…"}"#).repeat(20_000);
        let text = format!(
            "{}\n{filler}{}\n",
            r#"{"type":"user","cwd":"/drive"}"#, r#"{"type":"ai-title","aiTitle":"The long one"}"#
        );
        assert!(text.len() as u64 > 2 * END_BYTES);
        write(
            &home.path().join(".claude/projects/-drive/9999-long.jsonl"),
            &text,
        );
        let past = read(home.path(), Path::new("/drive"));
        assert_eq!(
            found(&past),
            [(Agent::Claude, "9999-long", "/drive", "The long one")]
        );
    }

    #[test]
    fn only_the_newest_of_a_store_are_read() {
        let home = tempfile::tempdir().expect("home");
        for number in 0..NEWEST + 5 {
            write(
                &home
                    .path()
                    .join(format!(".claude/projects/-drive/{number:04}-many.jsonl")),
                concat!(r#"{"type":"user","cwd":"/drive"}"#, "\n"),
            );
        }
        assert_eq!(read(home.path(), Path::new("/drive")).len(), NEWEST);
    }
}
