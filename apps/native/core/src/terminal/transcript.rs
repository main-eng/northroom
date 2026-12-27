//! A terminal's last output, kept as the app quits and shown again, dimmed, above the first new
//! session in that terminal (`Terminal::start`), as Warp brings back recent output. It is plain
//! text: colours, and what a full-screen program drew, are not kept.

use crate::strings::{self, key};
use std::fs;
use std::path::{Path, PathBuf};

/// How many of the last lines are kept.
const LINES_KEPT: usize = 2000;
/// The folder, in the drive's app data, that holds each terminal's kept text.
const FOLDER: &str = "terminals";
/// What the name of the file a terminal's resume command is kept in ends with.
const RESUME_ENDING: &str = "resume";
/// The most of a kept resume command that is read where they are all listed: a command is a
/// line.
const RESUME_MOST_BYTES: u64 = 64 * 1024;

const RESET: &str = "\u{1b}[0m";
const DIM: &str = "\u{1b}[2m";

/// Where terminal `id`'s text is kept in the drive's app data `metadata`.
fn file(metadata: &Path, id: &str) -> PathBuf {
    let name: String = id
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    metadata.join(FOLDER).join(format!("{name}.txt"))
}

/// The last `LINES_KEPT` lines of `text`, without trailing blank lines, line ends or control
/// characters.
fn last_lines(text: &str) -> String {
    let lines: Vec<String> = text
        .lines()
        .map(|line| {
            line.chars()
                .filter(|c| !c.is_control())
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect();
    let end = lines
        .iter()
        .rposition(|line| !line.is_empty())
        .map_or(0, |last| last + 1);
    lines[end.saturating_sub(LINES_KEPT)..end].join("\n")
}

/// Keeps `text`'s last lines for terminal `id`. Text with nothing to show keeps nothing, and
/// clears what was kept before.
pub fn keep(metadata: &Path, id: &str, text: &str) -> std::io::Result<()> {
    let path = file(metadata, id);
    let kept = last_lines(text);
    if kept.is_empty() {
        return match fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let staged = path.with_extension("writing");
    fs::write(&staged, kept)?;
    fs::rename(staged, path)
}

/// Terminal `id`'s kept text. It stays until the next quit replaces it (`keep`) or the person ends
/// the session, as its resume command does: a program that is ended with no time to keep them again,
/// as the computer restarts or loses its power, leaves the next one what the last quit kept.
pub fn kept(metadata: &Path, id: &str) -> Option<String> {
    let text = fs::read_to_string(file(metadata, id)).ok()?;
    (!text.is_empty()).then_some(text)
}

/// Keeps the command that resumes terminal `id`'s agent (`resume::command`), or clears it for
/// `None`.
pub fn keep_resume(metadata: &Path, id: &str, command: Option<&str>) -> std::io::Result<()> {
    let path = file(metadata, id).with_extension(RESUME_ENDING);
    let Some(command) = command else {
        return match fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    };
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, command)
}

/// Terminal `id`'s kept resume command, which stays as its text does (`kept`).
pub fn kept_resume(metadata: &Path, id: &str) -> Option<String> {
    let path = file(metadata, id).with_extension(RESUME_ENDING);
    let command = fs::read_to_string(path).ok()?;
    (!command.trim().is_empty()).then_some(command)
}

/// Every resume command kept in the drive's app data `metadata` for a session to start with
/// (`kept_resume`). A file that is not a plain one, or not text, is passed over.
pub fn kept_resumes(metadata: &Path) -> Vec<String> {
    use std::io::Read;
    let Ok(listed) = fs::read_dir(metadata.join(FOLDER)) else {
        return Vec::new();
    };
    let kept = listed.flatten().filter(|entry| {
        let path = entry.path();
        path.extension()
            .is_some_and(|ending| ending == RESUME_ENDING)
            && entry.file_type().is_ok_and(|kind| kind.is_file())
    });
    kept.filter_map(|entry| {
        let mut command = String::new();
        let file = fs::File::open(entry.path()).ok()?;
        file.take(RESUME_MOST_BYTES)
            .read_to_string(&mut command)
            .ok()?;
        Some(command)
    })
    .collect()
}

/// What a session shows before its shell's first output: `text` dimmed, then a dimmed line in
/// `language` saying it was restored.
pub fn shown(text: &str, language: &str) -> Vec<u8> {
    let mut bytes = format!("{RESET}{DIM}").into_bytes();
    for line in text.lines() {
        bytes.extend_from_slice(line.as_bytes());
        bytes.extend_from_slice(b"\r\n");
    }
    let said = strings::text(language, key::TERMINAL_RESTORED);
    bytes.extend_from_slice(format!("── {said} ──{RESET}\r\n\r\n").as_bytes());
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_terminal_s_last_lines_are_kept_until_others_are() {
        let metadata = tempfile::tempdir().expect("metadata");
        let text = "% ls\nAGENTS.md  Films   \n\u{7}% \n\n\n";
        keep(metadata.path(), "16777234:42", text).expect("kept");
        // A program that shows them and is then ended with no time to keep them again leaves them
        // to the next.
        for _ in 0..2 {
            assert_eq!(
                kept(metadata.path(), "16777234:42").as_deref(),
                Some("% ls\nAGENTS.md  Films\n%")
            );
        }
        keep(metadata.path(), "16777234:42", "% later").expect("kept");
        assert_eq!(
            kept(metadata.path(), "16777234:42").as_deref(),
            Some("% later")
        );
    }

    #[test]
    fn only_the_last_lines_are_kept_and_blank_text_keeps_nothing() {
        let metadata = tempfile::tempdir().expect("metadata");
        let many: String = (0..LINES_KEPT + 5).map(|n| format!("line {n}\n")).collect();
        keep(metadata.path(), "t", &many).expect("kept");
        let text = kept(metadata.path(), "t").expect("text");
        assert_eq!(text.lines().count(), LINES_KEPT);
        assert_eq!(text.lines().next(), Some("line 5"));

        keep(metadata.path(), "t", "old").expect("kept");
        keep(metadata.path(), "t", "  \n \n").expect("cleared");
        assert_eq!(kept(metadata.path(), "t"), None);
    }

    #[test]
    fn a_resume_command_stays_until_another_is_kept_or_none() {
        let metadata = tempfile::tempdir().expect("metadata");
        keep_resume(metadata.path(), "t", Some("claude --resume s")).expect("kept");
        // Windows restarts, twice, while a session runs in the host with no window: neither time
        // is anything kept again, and the agent still opens its conversation.
        for _ in 0..2 {
            assert_eq!(
                kept_resume(metadata.path(), "t").as_deref(),
                Some("claude --resume s")
            );
        }
        keep_resume(metadata.path(), "t", Some("claude --resume u")).expect("kept");
        assert_eq!(
            kept_resume(metadata.path(), "t").as_deref(),
            Some("claude --resume u")
        );
        keep_resume(metadata.path(), "t", None).expect("cleared");
        assert_eq!(kept_resume(metadata.path(), "t"), None);
        // Each kept is listed until it is cleared.
        keep_resume(metadata.path(), "one", Some("claude --resume a")).expect("kept");
        keep_resume(metadata.path(), "two", Some("codex resume --last")).expect("kept");
        keep(metadata.path(), "two", "% ls").expect("its text, not listed");
        let mut kept = kept_resumes(metadata.path());
        kept.sort();
        assert_eq!(kept, ["claude --resume a", "codex resume --last"]);
        keep_resume(metadata.path(), "one", None).expect("cleared");
        assert_eq!(kept_resumes(metadata.path()), ["codex resume --last"]);
        assert!(kept_resumes(&metadata.path().join("none")).is_empty());
    }

    #[test]
    fn restored_text_shows_dimmed_above_a_line_that_says_so() {
        let shown = String::from_utf8(shown("% ls\nFilms", "en")).expect("text");
        assert_eq!(
            shown,
            "\u{1b}[0m\u{1b}[2m% ls\r\nFilms\r\n── Restored from your last session ──\u{1b}[0m\r\n\r\n"
        );
    }
}
