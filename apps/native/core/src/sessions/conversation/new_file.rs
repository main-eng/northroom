//! A new file a conversation puts in its session's folder, under a name every system can hold
//! (`export`, `as_sheet`). A file already there is never written over, nor one that a link
//! stands for.

use std::fs::OpenOptions;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// The most files a folder is looked in for a free name: "Title 2.md" up to this.
const NAMES_MOST: usize = 100;
/// The longest a file's name is before what comes after its title, in letters.
const TITLE_LONGEST: usize = 80;
/// The longest a file's name is on any system, in bytes.
const NAME_MOST_BYTES: usize = 255;

/// What a new file is called: "Title 2026-12-19 1840.md", with " 2" before the ending when that
/// is taken.
pub struct Name<'a> {
    /// What the file is of, in any words.
    pub title: &'a str,
    /// The name of a file whose title has no letter a name can hold.
    pub otherwise: &'a str,
    /// What comes after the title, its space with it: a date, or nothing.
    pub after: &'a str,
    pub extension: &'a str,
}

/// Writes `bytes` to a new file in `folder` called `name`, and returns where it is. What was
/// written of one that could not be written whole is taken away again.
pub fn write(folder: &Path, name: &Name, bytes: &[u8]) -> io::Result<PathBuf> {
    let Name {
        after, extension, ..
    } = name;
    let title = title_of(name.title, name.otherwise);
    let room = NAME_MOST_BYTES - format!("{after} {NAMES_MOST}.{extension}").len();
    let title = title[..title.floor_char_boundary(room)].trim_end();
    for count in 1..=NAMES_MOST {
        let path = folder.join(match count {
            1 => format!("{title}{after}.{extension}"),
            count => format!("{title}{after} {count}.{extension}"),
        });
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => {
                return match file.write_all(bytes) {
                    Ok(()) => Ok(path),
                    Err(error) => {
                        drop(file);
                        take_away(&path);
                        Err(error)
                    }
                }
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

fn take_away(path: &Path) {
    if let Err(error) = std::fs::remove_file(path) {
        eprintln!("part of a file was left at {}: {error}", path.display());
    }
}

/// `title` as a file's name every system can hold: no slashes, colons, quotes or other letters
/// Windows refuses, no dot or space at its end, no dot at its start, which hides a file, not a
/// name Windows keeps for a device, and not too long. `otherwise` when nothing is left.
fn title_of(title: &str, otherwise: &str) -> String {
    let kept: String = title
        .chars()
        .map(|letter| match letter {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => ' ',
            letter if letter.is_control() => ' ',
            letter => letter,
        })
        .take(TITLE_LONGEST)
        .collect();
    let name = kept.split_whitespace().collect::<Vec<_>>().join(" ");
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() {
        otherwise.to_owned()
    } else if is_device(name) {
        format!("_{name}")
    } else {
        name.to_owned()
    }
}

/// Whether Windows takes a file called `name` for one of its devices, whatever its ending:
/// `CON`, `nul.txt`, `COM1`.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let stem = stem.to_ascii_uppercase();
    let numbered = |port: &str| {
        stem.strip_prefix(port)
            .is_some_and(|number| matches!(number.as_bytes(), [b'1'..=b'9']))
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(title: &str) -> Name<'_> {
        Name {
            title,
            otherwise: "Table",
            after: "",
            extension: "csv",
        }
    }

    fn written(folder: &Path, title: &str, bytes: &[u8]) -> String {
        let path = write(folder, &named(title), bytes).expect("written");
        assert_eq!(std::fs::read(&path).expect("read"), bytes);
        path.file_name().unwrap().to_string_lossy().into_owned()
    }

    #[test]
    fn a_name_that_is_taken_is_numbered_and_the_file_there_is_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        assert_eq!(written(folder.path(), "Plan", b"one"), "Plan.csv");
        assert_eq!(written(folder.path(), "Plan", b"two"), "Plan 2.csv");
        assert_eq!(written(folder.path(), "Plan", b"three"), "Plan 3.csv");
        let first = std::fs::read(folder.path().join("Plan.csv")).expect("read");
        assert_eq!(first, b"one");
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_a_name_taken_and_what_it_stands_for_is_kept() {
        let folder = tempfile::tempdir().expect("a folder");
        let kept = folder.path().join("kept.txt");
        std::fs::write(&kept, "kept").expect("written");
        std::os::unix::fs::symlink(&kept, folder.path().join("Plan.csv")).expect("linked");
        assert_eq!(written(folder.path(), "Plan", b"one"), "Plan 2.csv");
        assert_eq!(std::fs::read(&kept).expect("read"), b"kept");
    }

    #[test]
    fn a_name_holds_on_every_system() {
        for (title, name) in [
            ("Fix: the \"login\".", "Fix the login"),
            ("src/main.rs", "src main.rs"),
            (".env", "env"),
            ("  ..  ", "Table"),
            ("", "Table"),
            ("con", "_con"),
            ("NUL.txt", "_NUL.txt"),
            ("LPT1", "_LPT1"),
            ("Common", "Common"),
            ("COM10", "COM10"),
        ] {
            assert_eq!(title_of(title, "Table"), name, "{title}");
        }
        let folder = tempfile::tempdir().expect("a folder");
        let long = "\u{1F600}".repeat(200);
        for _ in 0..2 {
            assert!(written(folder.path(), &long, b"one").len() <= NAME_MOST_BYTES);
        }
    }

    #[test]
    fn a_folder_that_is_gone_is_an_error_and_is_not_made() {
        let folder = tempfile::tempdir().expect("a folder");
        let gone = folder.path().join("gone");
        let error = write(&gone, &named("Plan"), b"one").expect_err("no folder");
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
        assert!(!gone.exists());
    }
}
