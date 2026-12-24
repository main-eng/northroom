//! A file named in a terminal's text: the word under a click, and the file it names. Programs
//! print paths in many forms (`src/main.rs:12:5`, `'a/b.txt',`, `file:///x`, `b/src/lib.rs` in
//! a diff); the word is tried as each of them against the folders its program works in, and the
//! first that exists is the file. A path with a space in it is not found.

use std::ops::Range;
use std::path::{Path, PathBuf};

/// What may wrap a path in a sentence, before it and after it.
const BEFORE: &[char] = &['\'', '"', '`', '(', '[', '<', '{'];
const AFTER: &[char] = &['\'', '"', '`', ')', ']', '>', '}', ',', ';', '.', ':'];

/// The word of `line` that the byte before `upto` is in; `None` between words.
pub fn word_at(line: &str, upto: usize) -> Option<&str> {
    let before = line.get(..upto)?;
    if before.chars().next_back().is_none_or(char::is_whitespace) {
        return None;
    }
    let from = before
        .char_indices()
        .rev()
        .find(|(_, letter)| letter.is_whitespace())
        .map_or(0, |(at, letter)| at + letter.len_utf8());
    let rest = &line[upto..];
    let to = upto + rest.find(char::is_whitespace).unwrap_or(rest.len());
    Some(&line[from..to])
}

/// The bytes of `word` that are the path, without what wraps it in a sentence: what a link to
/// it underlines (`terminal::links`).
pub fn bare(word: &str) -> Range<usize> {
    let start = word.len() - word.trim_start_matches(BEFORE).len();
    let end = word.trim_end_matches(AFTER).len().max(start);
    start..end
}

/// `path` without the line and column after it (`:12`, `:12:5`).
fn without_place(path: &str) -> &str {
    let mut path = path;
    for _ in 0..2 {
        let digits = path.trim_end_matches(|letter: char| letter.is_ascii_digit());
        match digits.strip_suffix(':') {
            Some(shorter) if digits.len() < path.len() => path = shorter,
            _ => break,
        }
    }
    path
}

/// The paths `word` may name, likeliest first.
fn readings(word: &str) -> Vec<&str> {
    let bare = &word[bare(word)];
    let bare = bare.strip_prefix("file://").unwrap_or(bare);
    let placed = without_place(bare);
    let mut readings = vec![bare, placed];
    // A diff names the two sides of a file `a/…` and `b/…`.
    if let Some(inside) = placed
        .strip_prefix("a/")
        .or_else(|| placed.strip_prefix("b/"))
    {
        readings.push(inside);
    }
    readings.retain(|reading| !matches!(*reading, "" | "." | ".." | "/"));
    readings
}

/// `inner` in `folder`, which may be another computer's: a Mac's or a Linux computer's is written
/// with `/`, also on Windows.
fn joined(folder: &Path, inner: &str) -> PathBuf {
    match folder.to_str() {
        Some(there) if there.starts_with('/') && !inner.starts_with('/') => {
            PathBuf::from(format!("{}/{inner}", there.trim_end_matches('/')))
        }
        _ => folder.join(inner),
    }
}

/// Where `reading` may be: itself when it says where it starts, else in each of `folders`.
fn places(reading: &str, folders: &[PathBuf], home: Option<&Path>) -> Vec<PathBuf> {
    if let Some(rest) = reading.strip_prefix("~/") {
        return home.map(|home| joined(home, rest)).into_iter().collect();
    }
    if Path::new(reading).is_absolute() {
        return vec![PathBuf::from(reading)];
    }
    folders
        .iter()
        .map(|folder| joined(folder, reading))
        .collect()
}

/// The file or folder `word` names, looked for in `folders` in order when it does not say
/// where it starts, as `find` finds it (`Files::find`). `None` when nothing by any of its
/// readings exists.
pub fn named(
    word: &str,
    folders: &[PathBuf],
    home: Option<&Path>,
    find: impl Fn(&Path) -> Option<PathBuf>,
) -> Option<PathBuf> {
    readings(word)
        .into_iter()
        .flat_map(|reading| places(reading, folders, home))
        .find_map(|path| find(&path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_word_under_a_click_is_found_and_a_gap_is_not() {
        let line = "error in src/main.rs:12:5 here";
        // The click is on the `m` of `main`.
        let upto = line.find("main").expect("there") + 1;
        assert_eq!(word_at(line, upto), Some("src/main.rs:12:5"));
        assert_eq!(word_at(line, 1), Some("error"));
        assert_eq!(word_at(line, line.len()), Some("here"));
        assert_eq!(word_at(line, 6), None, "the space after `error`");
        assert_eq!(word_at(line, 0), None);
        assert_eq!(word_at(line, 99), None, "past the end");
        assert_eq!(word_at("é/ü.txt", 2), Some("é/ü.txt"));
    }

    #[test]
    fn a_path_is_what_the_word_holds_inside_what_wraps_it() {
        let bare_of = |word: &'static str| &word[bare(word)];
        assert_eq!(bare_of("'src/a.rs:3',"), "src/a.rs:3");
        assert_eq!(bare_of("(file:///x/y.txt)"), "file:///x/y.txt");
        assert_eq!(bare_of("src/a.rs"), "src/a.rs");
        assert_eq!(bare_of("..."), "");
        assert_eq!(bare_of("\"(\""), "");
    }

    #[test]
    fn a_path_is_read_in_the_forms_programs_print_it() {
        assert_eq!(without_place("a.rs:12:5"), "a.rs");
        assert_eq!(without_place("a.rs:12"), "a.rs");
        assert_eq!(without_place("a.rs"), "a.rs");
        assert_eq!(without_place("v1:2:3:4"), "v1:2");
        assert_eq!(without_place("2024"), "2024");
        assert_eq!(readings("'src/a.rs:3',"), ["src/a.rs:3", "src/a.rs"]);
        assert_eq!(readings("(file:///x/y.txt)"), ["/x/y.txt", "/x/y.txt"]);
        assert_eq!(
            readings("b/src/a.rs"),
            ["b/src/a.rs", "b/src/a.rs", "src/a.rs"]
        );
        assert!(readings("...").is_empty());
        assert!(readings("/").is_empty());
    }

    /// Compared as text: Windows takes both marks for the same, and the other computer does not.
    #[test]
    fn a_path_on_another_computer_is_written_as_that_one_writes_it() {
        let work = [PathBuf::from("/Users/ada/Work")];
        let tried = |reading| {
            let home = Some(Path::new("/Users/ada"));
            let places = places(reading, &work, home).into_iter();
            let text = |path: PathBuf| path.to_str().map(str::to_owned);
            places.filter_map(text).collect::<Vec<_>>()
        };
        assert_eq!(tried("src/a.rs"), ["/Users/ada/Work/src/a.rs"]);
        assert_eq!(tried("~/notes.md"), ["/Users/ada/notes.md"]);
        assert_eq!(tried("/tmp/a.rs"), ["/tmp/a.rs"]);
    }

    #[test]
    fn a_word_names_the_first_file_that_exists() {
        let scratch = std::env::temp_dir().join(format!("nr-paths-{}", std::process::id()));
        let (first, second) = (scratch.join("first"), scratch.join("second"));
        std::fs::create_dir_all(first.join("src")).expect("folder");
        std::fs::create_dir_all(&second).expect("folder");
        std::fs::write(first.join("src/a.rs"), "").expect("file");
        std::fs::write(second.join("notes.md"), "").expect("file");
        let folders = [first.clone(), second.clone()];
        let find = |path: &Path| path.exists().then(|| path.to_owned());
        let named = |word: &str| named(word, &folders, Some(&second), find);
        assert_eq!(named("src/a.rs:12:5"), Some(first.join("src/a.rs")));
        assert_eq!(named("b/src/a.rs"), Some(first.join("src/a.rs")));
        assert_eq!(named("notes.md."), Some(second.join("notes.md")));
        assert_eq!(named("~/notes.md"), Some(second.join("notes.md")));
        let whole = first.join("src/a.rs");
        assert_eq!(named(&format!("\"{}\"", whole.display())), Some(whole));
        assert_eq!(named("src"), Some(first.join("src")));
        assert_eq!(named("missing.rs"), None);
        assert_eq!(named("the"), None);
        std::fs::remove_dir_all(&scratch).expect("removed");
    }
}
