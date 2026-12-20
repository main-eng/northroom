//! A conversation saved as a Markdown file in its session's folder (`/export`), a plain file the
//! person owns and keeps after the session ends and its log is deleted (ADR-0002, ADR-0021).
//! It holds what the conversation shows: what the person said and what the agent said, as they
//! were written, and each step and each agent it started as one short line. Nothing of the log
//! itself is written: no ids, no tool's input or output, no thoughts.

use crate::sessions::history::Part;
use crate::strings;
use std::fs::OpenOptions;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// The most files a folder is looked in for a free name: "Title 2.md" up to this.
const NAMES_MOST: usize = 100;
/// The longest a file's name is, before its date, in letters.
const NAME_LONGEST: usize = 80;

/// `parts` as Markdown under `title`, with `you` and `agent` heading what each said.
pub fn markdown(parts: &[Part], title: &str, (you, agent): (&str, &str)) -> String {
    let mut written = format!("# {}\n", escaped(title));
    let mut heading = None;
    for part in parts {
        let (by, text) = match part {
            Part::You { text } => (you, text.trim().to_owned()),
            Part::Said { text } => (agent, text.trim().to_owned()),
            Part::Did { steps } => (agent, lines(steps.iter().map(String::as_str))),
            Part::Agents { agents } => (
                agent,
                lines(agents.iter().map(|agent| agent.title.as_str())),
            ),
        };
        if text.is_empty() {
            continue;
        }
        if heading != Some(by) {
            written.push_str(&format!("\n## {by}\n"));
            heading = Some(by);
        }
        written.push('\n');
        written.push_str(&text);
        written.push('\n');
    }
    written
}

/// Each of `steps` as one line of a list, its words as written and not as Markdown.
fn lines<'a>(steps: impl Iterator<Item = &'a str>) -> String {
    let lines: Vec<String> = steps
        .map(|step| step.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|step| !step.is_empty())
        .map(|step| format!("- {}", escaped(&step)))
        .collect();
    lines.join("\n")
}

/// `words` with every letter Markdown reads as a mark written as itself.
fn escaped(words: &str) -> String {
    let mut out = String::with_capacity(words.len());
    for letter in words.chars() {
        if "\\`*_[]<>#|".contains(letter) {
            out.push('\\');
        }
        out.push(letter);
    }
    out
}

/// Writes `markdown` to a new file in `folder` named for `title` and the moment `seconds` (since
/// 1970) in the local time zone: "Title 2026-12-19 1840.md", "… 2.md" when that is taken. A file
/// already there is never written over, nor one that a link stands for.
pub fn save(folder: &Path, title: &str, markdown: &str, seconds: i64) -> io::Result<PathBuf> {
    let title = file_name_of(title);
    let date = dated(seconds);
    // Leave space for the date, the largest collision number and the extension in 255 bytes.
    let room = 255 - format!(" {date} {NAMES_MOST}.md").len();
    let stem = format!("{} {date}", &title[..title.floor_char_boundary(room)]);
    for count in 1..=NAMES_MOST {
        let name = match count {
            1 => format!("{stem}.md"),
            count => format!("{stem} {count}.md"),
        };
        let path = folder.join(name);
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                file.write_all(markdown.as_bytes())?;
                return Ok(path);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "every name is taken",
    ))
}

/// `title` as a file's name every system can hold: no slashes, colons, quotes or other letters
/// Windows refuses, no dot or space at its end, and not too long.
fn file_name_of(title: &str) -> String {
    let kept: String = title
        .chars()
        .map(|letter| match letter {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            letter if letter.is_control() => ' ',
            letter => letter,
        })
        .take(NAME_LONGEST)
        .collect();
    let name = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_end_matches(['.', ' ']);
    match name.is_empty() {
        true => strings::text(
            crate::ffi::interface_language(),
            strings::key::SESSIONS_EXPORT_NAME,
        )
        .to_owned(),
        false => name.to_owned(),
    }
}

/// The day and time `seconds` since 1970 fall on here, as a file's name says them:
/// "2026-12-19 1840", with no colon.
fn dated(seconds: i64) -> String {
    match crate::list::local(seconds) {
        Some(at) => format!(
            "{:04}-{:02}-{:02} {:02}{:02}",
            at.year,
            at.month + 1,
            at.day,
            at.hour,
            at.minute
        ),
        None => seconds.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::history::{Sub, SubState};

    fn parts() -> Vec<Part> {
        vec![
            Part::You {
                text: "Paint the hall\n\nhall.png".to_owned(),
            },
            Part::Did {
                steps: vec!["Read notes.md".to_owned(), "Edit src/*.rs".to_owned()],
            },
            Part::Said {
                text: "Done: **ochre**.\n\n![After](/tmp/after.png)".to_owned(),
            },
            Part::You {
                text: "Thanks".to_owned(),
            },
        ]
    }

    #[test]
    fn what_each_said_is_under_who_said_it_and_steps_are_short_lines() {
        let written = markdown(&parts(), "Paint # the hall", ("You", "Claude"));
        assert_eq!(
            written,
            "# Paint \\# the hall\n\n## You\n\nPaint the hall\n\nhall.png\n\n## Claude\n\n\
             - Read notes.md\n- Edit src/\\*.rs\n\nDone: **ochre**.\n\n![After](/tmp/after.png)\n\n\
             ## You\n\nThanks\n"
        );
    }

    #[test]
    fn the_agents_an_agent_started_are_a_line_each() {
        let agent = Sub {
            id: "a1".to_owned(),
            title: "Look at the tests".to_owned(),
            about: "general-purpose".to_owned(),
            state: SubState::Finished,
            steps: 3,
            last: "Read tests.rs".to_owned(),
            files: 0,
            stops: false,
            began: None,
            ended: None,
        };
        let agents = Part::Agents {
            agents: vec![agent],
        };
        let written = markdown(&[agents], "Work", ("You", "Claude"));
        assert!(
            written.ends_with("## Claude\n\n- Look at the tests\n"),
            "{written}"
        );
    }

    #[test]
    fn a_saved_conversation_never_writes_over_a_file_and_its_name_holds_on_every_system() {
        let folder = tempfile::tempdir().expect("a folder");
        let first = save(folder.path(), "Fix: the \"login\".", "one", 0).expect("saved");
        let second = save(folder.path(), "Fix: the \"login\".", "two", 0).expect("saved");
        let name = |path: &Path| path.file_name().unwrap().to_string_lossy().into_owned();
        assert!(
            name(&first).starts_with("Fix the login "),
            "{}",
            name(&first)
        );
        assert!(name(&second).ends_with(" 2.md"), "{}", name(&second));
        assert_eq!(std::fs::read_to_string(&first).expect("read"), "one");
        assert_eq!(std::fs::read_to_string(&second).expect("read"), "two");
        assert_eq!(file_name_of("  ..  "), "Conversation");
        let long = save(folder.path(), &"😀".repeat(80), "one", 0).expect("saved");
        assert!(name(&long).len() <= 255);
    }
}
