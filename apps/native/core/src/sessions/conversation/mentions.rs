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
/// The most of a folder that is read to list from.
const ENTRIES_MOST: usize = 10_000;

/// What is being typed of a file's name at the end of `typed`: where its mark is, and its
/// path so far. `None` when what `typed` ends with is no file's name being typed: the mark
/// begins one only at the start of a word, a path in quotes ends with its closing quote, and
/// one without ends at a space.
pub fn being_typed(typed: &str) -> Option<(usize, &str)> {
    // A quote opened and not closed holds the path, spaces and all.
    let open = (typed.matches(QUOTE).count() % 2 == 1)
        .then(|| typed.rfind(QUOTE))
        .flatten();
    let Some(quote) = open else {
        let word = last_word(typed);
        return typed[word..].strip_prefix(BEGINS).map(|path| (word, path));
    };
    // The mark is the letter before the quote, when it is one: any other letter there may be
    // of more bytes than the mark, and is not cut into.
    let at = typed[..quote].strip_suffix(BEGINS)?.len();
    let begins_a_word = typed[..at]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    let path = &typed[quote + QUOTE.len_utf8()..];
    begins_a_word.then_some((at, path))
}

/// Where the word `typed` ends with begins: after its last space, and at its end when it ends
/// with one.
pub fn last_word(typed: &str) -> usize {
    let space = typed
        .char_indices()
        .rev()
        .find(|(_, letter)| letter.is_whitespace());
    space.map_or(0, |(at, space)| at + space.len_utf8())
}

/// One file or folder in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// Its name in small letters, which it is matched and put in order by.
    small: String,
    pub is_folder: bool,
}

impl Entry {
    pub fn named(name: &str, is_folder: bool) -> Self {
        Self {
            name: name.to_owned(),
            small: name.to_lowercase(),
            is_folder,
        }
    }
}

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
/// lists them, whatever case their names are in. The first `ENTRIES_MOST` the system gives
/// of a folder with more; none for a folder that can't be read. A name that can't be written
/// in a path as it is said to an agent (one with a quote in it, or not text) is left out.
pub fn entries(folder: &Path) -> Vec<Entry> {
    let Ok(read) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut entries: Vec<Entry> = read
        .filter_map(Result::ok)
        .take(ENTRIES_MOST)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let kind = entry.file_type().ok()?;
            // A link to a folder is a folder to list; only a link costs a look at where
            // it leads.
            let is_folder = kind.is_dir() || (kind.is_symlink() && entry.path().is_dir());
            (!name.contains(QUOTE)).then(|| Entry::named(&name, is_folder))
        })
        .collect();
    entries.sort_by(|one, other| one.small.cmp(&other.small));
    entries
}

/// The rows for the `path` being typed, of the `entries` of the folder it is among: those
/// whose names begin as its last part does, then those that hold it, `LISTED_MOST` at most.
/// A name that begins with a dot is listed only once a dot is typed. Each row is called by
/// what picking it types in place of what was typed from the mark on; a folder's row leaves
/// its path open for what is in it.
pub fn matching(entries: &[Entry], path: &str) -> Vec<Listed> {
    let (inside, typed) = path
        .rsplit_once('/')
        .map_or(("", path), |(inside, name)| (&path[..=inside.len()], name));
    let typed = typed.to_lowercase();
    let hidden = typed.starts_with('.');
    let listed = || {
        entries
            .iter()
            .filter(|entry| entry.small.starts_with('.') == hidden)
    };
    let begin = listed().filter(|entry| entry.small.starts_with(&typed));
    let hold =
        listed().filter(|entry| !entry.small.starts_with(&typed) && entry.small.contains(&typed));
    begin
        .chain(hold)
        .take(LISTED_MOST)
        .map(|entry| row(&format!("{inside}{}", entry.name), entry.is_folder))
        .collect()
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
        // A mark inside the path is part of it.
        assert_eq!(
            being_typed("see @node_modules/@types/no"),
            Some((4, "node_modules/@types/no"))
        );
        assert_eq!(being_typed("@\"a dir/icon@2x"), Some((0, "a dir/icon@2x")));
        assert_eq!(being_typed("é @ü"), Some((3, "ü")));
        assert_eq!(being_typed("é @\"ü n"), Some((3, "ü n")));
        for none in [
            "",
            "see src/ma",
            "mail@example.com",
            "see @src/main.rs now",
            "see @src/main.rs ",
            "see @\"My notes/to do.md\"",
            "see @\"My notes/to do.md\" now",
            "he said \"see @src",
            "x@\"My notes/to",
            // A quote after a letter of more bytes than the mark opens no path.
            "café\"",
            "—\"",
            "これは\"",
            "👍\"to",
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
        // Windows has no file with a quote in its name.
        #[cfg(not(windows))]
        std::fs::write(inside.join("a \"quoted\".md"), "").expect("file");
        std::fs::write(folder.path().join("Notes.txt"), "").expect("file");

        let (among_top, name) = among(folder.path(), "no");
        assert_eq!((among_top.as_path(), name), (folder.path(), "no"));
        let top = entries(&among_top);
        assert_eq!(
            top,
            [
                Entry::named("My notes", true),
                Entry::named("Notes.txt", false)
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

        // Inside the folder: its files by name, hidden ones once a dot is typed, and none
        // whose name can't be said.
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
        // A path from the root is among the root's folders: `/`, or the drive's on Windows.
        let root = among(folder.path(), "/us").0;
        assert!(root.has_root() && root.parent().is_none(), "{root:?}");
    }

    #[test]
    fn no_more_is_listed_than_the_list_holds() {
        let many: Vec<Entry> = (0..LISTED_MOST * 3)
            .map(|at| Entry::named(&format!("file-{at:04}.md"), false))
            .collect();
        let rows = matching(&many, "");
        assert_eq!(rows.len(), LISTED_MOST);
        assert_eq!(rows[0].name, "file-0000.md");
        // Those that begin as typed are before those that only hold it.
        let rows = matching(&many, "01");
        assert_eq!(rows[0].name, "file-0001.md");
        let rows = matching(&many, "file-014");
        assert_eq!(rows.len(), 10);
    }
}
