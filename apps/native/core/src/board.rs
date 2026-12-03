//! What an opened file's drawing shares: a rectangle (`Frame`), the marks and fonts a shell
//! draws text with (`card`), and their boundary (`ffi`).

pub mod card;
pub mod face;
pub mod ffi;

use crate::page::{BlockKind, Page};

/// A rectangle in points, y downwards.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Text as the paragraphs of a page titled `title`: a blank line ends a paragraph, single
/// line breaks stay inside it.
pub fn plain_text_page(title: &str, text: &str) -> Page {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    // A break is a line end, any other white space, and a line end: `/\n[^\S\n]*\n/u`.
    let mut paragraphs: Vec<&str> = Vec::new();
    let mut rest = normalized.as_str();
    'split: loop {
        let mut search = 0;
        while let Some(found) = rest[search..].find('\n') {
            let start = search + found;
            let after = &rest[start + 1..];
            let blank = after.len()
                - after
                    .trim_start_matches(|character: char| {
                        character.is_whitespace() && character != '\n'
                    })
                    .len();
            if after[blank..].starts_with('\n') {
                paragraphs.push(&rest[..start]);
                rest = &after[blank + 1..];
                continue 'split;
            }
            search = start + 1;
        }
        paragraphs.push(rest);
        break;
    }
    let blocks = paragraphs
        .into_iter()
        .filter(|paragraph| !paragraph.trim().is_empty())
        .enumerate()
        .map(|(index, paragraph)| crate::page::Block {
            id: (index + 1).to_string(),
            kind: BlockKind::Paragraph {
                text: paragraph.to_owned(),
            },
        })
        .collect();
    let mut page = Page {
        title: title.to_owned(),
        blocks,
        states_title: false,
        segments: Vec::new(),
        numbers: Vec::new(),
        source: crate::page::PageSource::default(),
    };
    page.derive();
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_reads_as_paragraphs_split_at_blank_lines() {
        let texts = |text: &str| -> Vec<String> {
            plain_text_page("t", text)
                .blocks
                .iter()
                .map(|block| match &block.kind {
                    BlockKind::Paragraph { text } => text.clone(),
                    _ => panic!("only paragraphs"),
                })
                .collect()
        };
        assert_eq!(texts("plain text\n"), ["plain text\n"]);
        assert_eq!(texts("one\ntwo\n\nthree"), ["one\ntwo", "three"]);
        assert_eq!(texts("one\r\n \t\r\ntwo"), ["one", "two"]);
        // Three line ends: the first two are the break and the third stays with what follows.
        assert_eq!(texts("one\n\n\ntwo"), ["one", "\ntwo"]);
        assert_eq!(texts("one\n\n\n\ntwo"), ["one", "two"]);
        assert!(texts("  \n\n \n").is_empty());
        assert!(texts("").is_empty());
    }
}
