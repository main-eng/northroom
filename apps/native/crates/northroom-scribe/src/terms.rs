//! The person's own words (`crate`, ADR-0022): names and terms the model has not met and
//! writes as words it knows, "GPUI" as "GPY". A person who writes them in the file
//! `words.txt` beside the model's folder has the model lean towards them. The list is kept
//! short and plain, because that is what measured well: twenty words helped and changed
//! nothing else, hundreds put a wrong word into ordinary sentences, and a name with a dot
//! in it cut sentences short.

use std::path::Path;

/// The file a person writes their words in, beside the model's folder: one or more to a
/// line.
pub const FILE: &str = "words.txt";
/// The most words that are used, the first in the file.
pub const MOST: usize = 20;
/// The fewest letters a word has: shorter ones are heard in too much.
const LEAST_LETTERS: usize = 2;

/// Whether `word` is plain: letters and digits and nothing else.
fn is_plain(word: &str) -> bool {
    word.chars().count() >= LEAST_LETTERS && word.chars().all(char::is_alphanumeric)
}

/// The words to lean towards among `written`, what the file holds: its first `MOST` plain
/// words, each once. A word that is not plain is passed over.
pub fn among(written: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in written.split_whitespace().filter(|word| is_plain(word)) {
        let known = words.iter().any(|one| one.eq_ignore_ascii_case(word));
        if !known && words.len() < MOST {
            words.push(word.to_owned());
        }
    }
    words
}

/// The person's words, from the file under `keeps_in`. None when there is no file, or it
/// can't be read: the model then writes as it would have.
pub fn read(keeps_in: &Path) -> Vec<String> {
    std::fs::read_to_string(keeps_in.join(FILE))
        .map_or_else(|_| Vec::new(), |written| among(&written))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_are_the_plain_ones_in_the_file_each_once() {
        let written = "GPUI clippy\nNorthroom  gpui\n\nconversation.rs built-in a wgpu\n";
        assert_eq!(among(written), ["GPUI", "clippy", "Northroom", "wgpu"]);
        assert!(among("").is_empty());
    }

    #[test]
    fn no_more_than_the_most_are_used() {
        let written: Vec<String> = (0..30).map(|number| format!("word{number}")).collect();
        let words = among(&written.join("\n"));
        assert_eq!(words.len(), MOST);
        assert_eq!(words.first().map(String::as_str), Some("word0"));
        assert_eq!(words.last().map(String::as_str), Some("word19"));
    }

    #[test]
    fn no_file_is_no_words() {
        let keeps_in = tempfile::tempdir().expect("a folder");
        assert!(read(keeps_in.path()).is_empty());
        std::fs::write(keeps_in.path().join(FILE), "Parakeet\nONNX\n").expect("written");
        assert_eq!(read(keeps_in.path()), ["Parakeet", "ONNX"]);
    }
}
