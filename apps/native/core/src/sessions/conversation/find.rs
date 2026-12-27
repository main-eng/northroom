//! Finding words in a conversation (⌘F), as a deck finds them in a document: every place they
//! are drawn is marked, and one at a time is the match shown, which Return moves to the one
//! before it and ⇧Return to the one after.
//!
//! What is found is what is drawn: the letters of a part as it is laid out, so a word in a
//! link's address or in a step folded away is not found until it shows. A conversation may
//! hold thousands of parts, so they are not all laid out to be searched: a part is laid out
//! only when it was written with the words in it (`might_hold`), and only as far as the next
//! match is.
//!
//! Letters are found whatever their case: a letter matches its capital and its small letter.

use super::layout::Laid;
use super::select::{read_words, written, At, Selected};
use crate::sessions::history::Part;
use std::ops::Range;

/// Where `query` is in `text`, whatever the case of its letters, each place from its first
/// byte to after its last; places do not overlap. None for an empty `query`.
fn places(text: &str, query: &str) -> Vec<Range<usize>> {
    let wanted: Vec<char> = query.chars().flat_map(char::to_lowercase).collect();
    let Some(first) = wanted.first() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(letter) = text[from..].chars().next() {
        // Nearly every letter of a long conversation is passed here, on each key pressed.
        let begins = letter.to_lowercase().next() == Some(*first);
        match begins.then(|| matched(&text[from..], &wanted)).flatten() {
            Some(length) => {
                found.push(from..from + length);
                from += length;
            }
            None => from += letter.len_utf8(),
        }
    }
    found
}

/// How many bytes at the start of `text` are `wanted` (small letters), when they are.
fn matched(text: &str, wanted: &[char]) -> Option<usize> {
    let mut letters = wanted.iter();
    let mut length = 0;
    for letter in text.chars() {
        length += letter.len_utf8();
        for small in letter.to_lowercase() {
            if letters.next() != Some(&small) {
                return None;
            }
        }
        if letters.len() == 0 {
            return Some(length);
        }
    }
    None
}

/// Whether `part` was written with `query` in it, whatever the case: only such a part can
/// draw it.
pub fn might_hold(part: &Part, query: &str) -> bool {
    !places(&written(part), query).is_empty()
}

/// Every place `query` is drawn in part `part`, laid out as `laid`, in the order they are read.
pub fn matches(part: usize, laid: &Laid, query: &str) -> Vec<Selected> {
    read_words(laid)
        .iter()
        .enumerate()
        .flat_map(|(mark, words)| {
            places(words, query).into_iter().map(move |bytes| Selected {
                from: At {
                    part,
                    mark,
                    byte: bytes.start,
                },
                to: At {
                    part,
                    mark,
                    byte: bytes.end,
                },
            })
        })
        .collect()
}

/// The match of `query` in `parts` next to `from`: the last before it (`older`, up the
/// conversation) or the first after it, going round from the conversation's end to its start
/// or back when there is none that way. Part `at` is laid out by `lay` when it is looked in.
/// `None` when `query` is drawn nowhere.
pub fn next(
    parts: &[Part],
    query: &str,
    (from, older): (At, bool),
    lay: &mut dyn FnMut(usize) -> Laid,
) -> Option<Selected> {
    if parts.is_empty() || query.is_empty() {
        return None;
    }
    let (ahead, round) = order(from.part.min(parts.len() - 1), parts.len(), older);
    let mut look = |at: usize, near: Option<At>| nearest(parts, at, query, (near, older), lay);
    ahead
        .into_iter()
        .find_map(|at| look(at, Some(from)))
        .or_else(|| round.into_iter().find_map(|at| look(at, None)))
}

/// The parts to look in from part `start` of `count`: that way (`older`, up) first, then round
/// from the other end back to it.
fn order(start: usize, count: usize, older: bool) -> (Vec<usize>, Vec<usize>) {
    if older {
        ((0..=start).rev().collect(), (start..count).rev().collect())
    } else {
        ((start..count).collect(), (0..=start).collect())
    }
}

/// The match of `query` in part `at` of `parts` nearest where it is looked at from: its last
/// going up (`older`), else its first; with `from`, only one beyond that place that way.
fn nearest(
    parts: &[Part],
    at: usize,
    query: &str,
    (from, older): (Option<At>, bool),
    lay: &mut dyn FnMut(usize) -> Laid,
) -> Option<Selected> {
    if !might_hold(&parts[at], query) {
        return None;
    }
    let beyond = |found: &Selected| match (from, older) {
        (None, _) => true,
        (Some(from), true) => found.from < from,
        (Some(from), false) => found.from > from,
    };
    let mut found = matches(at, &lay(at), query).into_iter().filter(beyond);
    if older {
        found.next_back()
    } else {
        found.next()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::conversation::layout::{lay_out, Opened};
    use crate::text::typeset::measure;

    fn laid(part: &Part) -> Laid {
        lay_out(part, &Opened::plainly(true), 600.0, "en", &mut measure)
    }

    fn said(text: &str) -> Part {
        Part::Said {
            text: text.to_owned(),
        }
    }

    #[test]
    fn letters_are_found_whatever_their_case_and_not_inside_one_another() {
        assert_eq!(places("Port 80, port 443", "port"), [0..4, 9..13]);
        assert_eq!(places("PORT", "pOrT").first(), Some(&(0..4)));
        assert_eq!(places("aaaa", "aa"), [0..2, 2..4]);
        assert_eq!(places("Café, CAFÉ", "café"), [0..5, 7..12]);
        assert_eq!(places("anything", ""), Vec::<Range<usize>>::new());
        assert_eq!(places("short", "longer words"), Vec::<Range<usize>>::new());
    }

    #[test]
    fn what_is_found_is_what_is_drawn_not_how_it_was_written() {
        // The Markdown's stars are not drawn: the words between them are found across them.
        let part = said("Run **the** tests, and the build.");
        let drawn = laid(&part);
        let found = matches(3, &drawn, "the");
        assert_eq!(found.len(), 2);
        let words = read_words(&drawn);
        for found in &found {
            assert_eq!(found.from.part, 3);
            let text = &words[found.from.mark][found.from.byte..found.to.byte];
            assert_eq!(text, "the");
        }
        // A link's address is not drawn, so it is not found; its words are.
        let link = said("See [the notes](https://example.com/secret).");
        assert!(might_hold(&link, "secret"));
        assert!(matches(0, &laid(&link), "secret").is_empty());
        assert_eq!(matches(0, &laid(&link), "notes").len(), 1);
    }

    #[test]
    fn the_next_match_is_up_or_down_from_the_last_and_goes_round_at_the_ends() {
        let parts = [
            said("The port is 80."),
            Part::You {
                text: "And the other port?".to_owned(),
                pictures: Vec::new(),
            },
            said("Nothing here."),
            said("Port 443, and port 8443."),
        ];
        let laid_count = std::cell::Cell::new(0);
        let mut lay = |at: usize| {
            laid_count.set(laid_count.get() + 1);
            laid(&parts[at])
        };
        // From the end of the last part, up: the last match of the last part.
        let last = next(&parts, "port", (At::end_of(3), true), &mut lay).expect("a match");
        assert_eq!((last.from.part, last.from.byte), (3, 14));
        // Up again: the one before it in the same part, then the person's words. The part
        // written without the words is not laid out on the way.
        let before = next(&parts, "port", (last.from, true), &mut lay).expect("a match");
        assert_eq!((before.from.part, before.from.byte), (3, 0));
        laid_count.set(0);
        let asked = next(&parts, "port", (before.from, true), &mut lay).expect("a match");
        assert_eq!(asked.from.part, 1);
        assert_eq!(
            laid_count.get(),
            2,
            "the part searched from and the person's words only"
        );
        let first = next(&parts, "port", (asked.from, true), &mut lay).expect("a match");
        assert_eq!((first.from.part, first.from.byte), (0, 4));
        // Up from the first: round to the last.
        let round = next(&parts, "port", (first.from, true), &mut lay).expect("a match");
        assert_eq!(round, last);
        // Down from the last: round to the first.
        let down = next(&parts, "port", (last.from, false), &mut lay).expect("a match");
        assert_eq!(down, first);
        // One match only is found again from itself; none is found for words not there.
        let one = [said("A single port.")];
        let mut lay_one = |at: usize| laid(&one[at]);
        let only = next(&one, "port", (At::end_of(0), true), &mut lay_one).expect("a match");
        assert_eq!(
            next(&one, "port", (only.from, true), &mut lay_one),
            Some(only)
        );
        assert_eq!(
            next(&parts, "nowhere", (At::end_of(3), true), &mut lay),
            None
        );
        assert_eq!(next(&parts, "", (At::end_of(3), true), &mut lay), None);
    }
}
