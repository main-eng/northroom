//! What opens from a terminal's text with ⌘ held (Control elsewhere): a link its program wrote
//! around its text (OSC 8, as `ls --hyperlink`, compilers and agents write them), a web address
//! in a word, or a file the word names (`terminal::paths`). A file opens in a tab as one from
//! the tree does, and an address on the web. While the keys are held the link under the pointer
//! is underlined, so what a press will open is seen before it.

use super::cells::Span;
use std::ops::Range;
use std::path::{Path, PathBuf};

/// What a link opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A web or mail address, opened by the system (`page::inline::is_safe_link`).
    Address(String),
    /// A file or folder on this computer, opened in a tab.
    File(PathBuf),
}

/// A link under the pointer: what it opens and the cells it covers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub target: Target,
    pub span: Span,
}

/// What may end a sentence after an address and is not part of it.
const AFTER_ADDRESS: &[char] = &['.', ',', ';', ':', '!', '?', '\'', '"', '`', ']', '}', '>'];

/// The bytes of `word` that are a web address: from `http://` or `https://` to the end of the
/// word, without what ends the sentence after it. A closing bracket stays when the address
/// opened one, as a Wikipedia page's does. `None` when the word holds none.
pub fn address_in(word: &str) -> Option<Range<usize>> {
    let lower = word.to_ascii_lowercase();
    let start = ["https://", "http://"]
        .iter()
        .filter_map(|scheme| lower.find(scheme))
        .min()?;
    let mut end = word.len();
    loop {
        let address = &word[start..end];
        let trimmed = address.trim_end_matches(AFTER_ADDRESS);
        let unopened =
            trimmed.ends_with(')') && trimmed.matches('(').count() < trimmed.matches(')').count();
        let kept = if unopened {
            &trimmed[..trimmed.len() - 1]
        } else {
            trimmed
        };
        if kept.len() == address.len() {
            break;
        }
        end = start + kept.len();
    }
    let rest = &word[start..end];
    let host = rest.split_once("://").map_or("", |(_, after)| after);
    (!host.is_empty()).then_some(start..end)
}

/// What a link its program wrote around its text opens: a file that exists, named by a `file://`
/// address and found here by `find`, or a web or mail address. `None` for any other scheme, and for a
/// file that is not there.
pub fn of_hyperlink(uri: &str, find: impl Fn(&Path) -> Option<PathBuf>) -> Option<Target> {
    if let Some(rest) = strip_scheme(uri, "file://") {
        // `file://host/path`: the host is this computer's name, or nothing.
        let path = path_of(&decoded(&rest[rest.find('/')?..]));
        return find(&path).map(Target::File);
    }
    crate::page::inline::is_safe_link(uri).then(|| Target::Address(uri.to_owned()))
}

/// The path a `file://` address names after its host: on Windows `/C:/x` is `C:/x`.
fn path_of(after_host: &str) -> PathBuf {
    let bytes = after_host.as_bytes();
    let drive =
        cfg!(windows) && bytes.len() >= 3 && bytes[1].is_ascii_alphabetic() && bytes[2] == b':';
    PathBuf::from(if drive { &after_host[1..] } else { after_host })
}

/// `uri` after `scheme`, whatever the case of the scheme's letters.
fn strip_scheme<'a>(uri: &'a str, scheme: &str) -> Option<&'a str> {
    let head = uri.get(..scheme.len())?;
    head.eq_ignore_ascii_case(scheme)
        .then(|| &uri[scheme.len()..])
}

/// `text` with each `%XX` as the byte it stands for; one that is not two hex digits is kept.
fn decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let escaped = (bytes[at] == b'%')
            .then(|| text.get(at + 1..at + 3))
            .flatten()
            .and_then(|hex| u8::from_str_radix(hex, 16).ok());
        match escaped {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(word: &str) -> Option<&str> {
        address_in(word).map(|bytes| &word[bytes])
    }

    #[test]
    fn a_web_address_is_read_out_of_the_word_it_is_in() {
        assert_eq!(
            address("https://example.com/a?b=c"),
            Some("https://example.com/a?b=c")
        );
        assert_eq!(
            address("(see:https://example.com)."),
            Some("https://example.com")
        );
        assert_eq!(address("'http://x.org/y',"), Some("http://x.org/y"));
        assert_eq!(
            address("https://en.wikipedia.org/wiki/Rust_(language)."),
            Some("https://en.wikipedia.org/wiki/Rust_(language)")
        );
        assert_eq!(address("HTTPS://EXAMPLE.COM"), Some("HTTPS://EXAMPLE.COM"));
        assert_eq!(address("https://"), None);
        assert_eq!(address("src/main.rs:12"), None);
        assert_eq!(address("ftp://example.com"), None);
    }

    #[test]
    fn a_written_link_opens_a_file_that_is_there_or_an_address_on_the_web() {
        let there = |path: &Path| {
            let known = path == Path::new("/tmp/a b/notes.md");
            known.then(|| path.to_owned())
        };
        assert_eq!(
            of_hyperlink("file://my-mac.local/tmp/a%20b/notes.md", there),
            Some(Target::File(PathBuf::from("/tmp/a b/notes.md")))
        );
        assert_eq!(
            of_hyperlink("FILE:///tmp/a%20b/notes.md", there),
            Some(Target::File(PathBuf::from("/tmp/a b/notes.md")))
        );
        assert_eq!(of_hyperlink("file:///tmp/gone.md", there), None);
        let drive = if cfg!(windows) { "C:/x.md" } else { "/C:/x.md" };
        assert_eq!(path_of("/C:/x.md"), PathBuf::from(drive));
        assert_eq!(
            of_hyperlink("https://example.com", there),
            Some(Target::Address("https://example.com".to_owned()))
        );
        assert_eq!(of_hyperlink("x-apple.systempreferences:", there), None);
        assert_eq!(decoded("100%"), "100%");
        assert_eq!(decoded("%e2%9c%93"), "✓");
    }
}
