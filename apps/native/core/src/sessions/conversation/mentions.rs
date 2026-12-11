//! Naming a file in the message box (ADR-0021): after the mark that begins one, the list
//! over the box offers the files and folders in the session's folder that what is typed so
//! far could be. Picking a folder types it out and lists what is in it; picking a file types
//! its path out whole. The path is said to the agent as words, in the form agents' own
//! programs take a file by: after the mark, in quotes when it has a space in it.

use super::commands::Listed;
use std::path::{Path, PathBuf};

/// What a file's name begins with.
pub const BEGINS: char = '@';
/// What goes around a path with a space in it.
const QUOTE: char = '"';
/// The most files and folders listed.
const LISTED_MOST: usize = 50;

/// What is being typed of a file's name at the end of `typed`: where its mark is, and its
/// path so far. `None` when what `typed` ends with is no file's name being typed: the mark
/// begins one only at the start or after a space, a path in quotes ends with its closing
/// quote, and one without ends at a space.
pub fn being_typed(typed: &str) -> Option<(usize, &str)> {
    let at = typed.rfind(BEGINS)?;
    let begins = typed[..at]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    let after = &typed[at + BEGINS.len_utf8()..];
    let path = match after.strip_prefix(QUOTE) {
        Some(quoted) => (!quoted.contains(QUOTE)).then_some(quoted),
        None => (!after.contains(char::is_whitespace)).then_some(after),
    };
    path.filter(|_| begins).map(|path| (at, path))
}

/// One file or folder in a folder: its name, and whether it is a folder.
pub type Entry = (String, bool);

/// The folder whose files the `path` being typed is among, under the session's `folder`,
/// and the start of a name typed after it.
pub fn among<'a>(folder: &Path, path: &'a str) -> (PathBuf, &'a str) {
    let (inside, name) = path.rsplit_once('/').map_or(("", path), |(inside, name)| {
        // The folder at the root is named by nothing before the first mark.
        (if inside.is_empty() { "/" } else { inside }, name)
    });
    (folder.join(inside), name)
}

/// The files and folders in `folder`, by name: folders and files together, as a person
/// lists them, whatever case their names are in. None for a folder that can't be read.
pub fn entries(folder: &Path) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = read
        .filter_map(Result::ok)
        .map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            // A link to a folder is a folder to list.
            (name, entry.path().is_dir())
        })
        .collect();
    entries.sort_by_key(|(name, _)| name.to_lowercase());
    entries
}

/// The rows for the `path` being typed, of the `entries` of the folder it is among: those
/// whose names begin as its last part does, then those that hold it. A name that begins
/// with a dot is listed only once a dot is typed. Each row is called by what picking it
/// types in place of what was typed from the mark on; a folder's row leaves its path open
/// for what is in it.
pub fn matching(entries: &[Entry], path: &str) -> Vec<Listed> {
    let (inside, typed) = path
        .rsplit_once('/')
        .map_or(("", path), |(inside, name)| (&path[..=inside.len()], name));
    let typed = typed.to_lowercase();
    let hidden = typed.starts_with('.');
    let (mut begin, mut hold) = (Vec::new(), Vec::new());
    for (name, is_folder) in entries {
        let lower = name.to_lowercase();
        if lower.starts_with('.') != hidden {
            continue;
        }
        let row = || row(&format!("{inside}{name}"), *is_folder);
        if lower.starts_with(&typed) {
            begin.push(row());
        } else if lower.contains(&typed) {
            hold.push(row());
        }
    }
    begin.append(&mut hold);
    begin.truncate(LISTED_MOST);
    begin
}

/// The row of the file or folder at `path` from the session's folder.
fn row(path: &str, is_folder: bool) -> Listed {
    let quote = if path.contains(char::is_whitespace) {
        QUOTE.to_string()
    } else {
        String::new()
    };
    let (name, calls) = if is_folder {
        (format!("{path}/"), format!("{BEGINS}{quote}{path}/"))
    } else {
        (path.to_owned(), format!("{BEGINS}{quote}{path}{quote}"))
    };
    Listed {
        name,
        about: String::new(),
        asks: is_folder,
        calls: Some(calls),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_s_name_is_being_typed_from_its_mark_to_the_end() {
        assert_eq!(being_typed("@"), Some((0, "")));
        assert_eq!(being_typed("see @src/ma"), Some((4, "src/ma")));
        assert_eq!(being_typed("see @\"My notes/to"), Some((4, "My notes/to")));
        assert_eq!(being_typed("a @one and @tw"), Some((11, "tw")));
        for none in [
            "",
            "see src/ma",
            "mail@example.com",
            "see @src/main.rs now",
            "see @\"My notes/to do.md\"",
            "see @\"My notes/to do.md\" now",
        ] {
            assert_eq!(being_typed(none), None, "{none}");
        }
    }

    #[test]
    fn the_files_of_the_folder_typed_so_far_are_listed_by_how_they_match() {
        let folder = tempfile::tempdir().expect("folder");
        let inside = folder.path().join("My notes");
        std::fs::create_dir_all(inside.join("old")).expect("folders");
        for name in ["To do.md", "plan.md", ".hidden"] {
            std::fs::write(inside.join(name), "").expect("file");
        }
        std::fs::write(folder.path().join("Notes.txt"), "").expect("file");

        let (among_top, name) = among(folder.path(), "no");
        assert_eq!((among_top.as_path(), name), (folder.path(), "no"));
        let top = entries(&among_top);
        assert_eq!(
            top,
            [
                ("My notes".to_owned(), true),
                ("Notes.txt".to_owned(), false)
            ]
        );
        // Those that begin as typed come first; a folder is left open, in quotes when its
        // name has a space.
        let rows = matching(&top, "no");
        let shown: Vec<(&str, Option<&str>, bool)> = rows
            .iter()
            .map(|row| (row.name.as_str(), row.calls.as_deref(), row.asks))
            .collect();
        assert_eq!(
            shown,
            [
                ("Notes.txt", Some("@Notes.txt"), false),
                ("My notes/", Some("@\"My notes/"), true),
            ]
        );

        // Inside the folder: its files by name, hidden ones once a dot is typed.
        let (among_inside, name) = among(folder.path(), "My notes/");
        assert_eq!((among_inside.as_path(), name), (inside.as_path(), ""));
        let within = entries(&among_inside);
        let names = |path: &str| -> Vec<String> {
            let rows = matching(&within, path);
            rows.into_iter().filter_map(|row| row.calls).collect()
        };
        assert_eq!(
            names("My notes/"),
            [
                "@\"My notes/old/",
                "@\"My notes/plan.md\"",
                "@\"My notes/To do.md\""
            ]
        );
        assert_eq!(names("My notes/do"), ["@\"My notes/To do.md\""]);
        assert_eq!(names("My notes/."), ["@\"My notes/.hidden\""]);
        // A folder that is not there lists nothing.
        assert!(entries(&among(folder.path(), "nowhere/x").0).is_empty());
        // A path from the root is among the root's folders.
        assert_eq!(among(folder.path(), "/us").0, Path::new("/"));
    }
}
