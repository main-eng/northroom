//! What is said aloud in a call with the agent (ADR-0035), as the parts of the conversation it is:
//! the person's words and those of the agent's voice, each a few at a time as they are said, then
//! whole. The two may speak at once, so either's part may not be the last.

use super::{said as says, text_at, Held, Log, Part, TEXT_MOST_CHARS};
use serde_json::Value;

/// The marks that end a sentence or a part of one.
const MARKS: [char; 4] = ['.', ',', '?', '!'];

/// Takes in what the note `voice` says was said aloud. False when it says something else.
pub(super) fn said(voice: &Value, held: &mut Held) -> bool {
    let text = |at: &str| text_at(voice, at);
    if let Some(more) = text("/hears") {
        goes_on(true, more, &mut held.log);
    } else if let Some(more) = text("/says") {
        goes_on(false, more, &mut held.log);
    } else if let Some(words) = text("/you") {
        whole(true, words, held);
    } else if let Some(words) = text("/said") {
        whole(false, words, held);
    } else {
        return false;
    }
    true
}

/// `more` of what the person is saying, or the voice, which begins a part unless they were saying
/// something already.
fn goes_on(person: bool, more: &str, log: &mut Log) {
    if let Some(at) = *part_of(person, log) {
        if let Some(words) = words_at(at, log).filter(|words| words.len() < TEXT_MOST_CHARS) {
            words.push_str(more);
            if person {
                *words = written(words);
            }
            log.changed(at);
        }
        return;
    }
    let part = part(person, more.trim_start());
    log.parts.push(part);
    *part_of(person, log) = log.parts.len().checked_sub(1);
    // What the agent writes next is no more of what its voice says.
    log.parted |= !person;
}

/// What the person said, or the voice, whole: in place of its pieces, where those came.
fn whole(person: bool, words: &str, held: &mut Held) {
    let empty = words.is_empty();
    let whole = part(person, words);
    if let Some(at) = part_of(person, &mut held.log).take() {
        if let Some(pieces) = held.log.parts.get_mut(at).filter(|_| !empty) {
            *pieces = whole;
            held.log.changed(at);
        }
    } else if person && !empty {
        says(whole, held);
    } else if !empty {
        held.log.parts.push(whole);
        held.log.parted = true;
    }
}

fn part(person: bool, words: &str) -> Part {
    match person {
        true => Part::You {
            text: written(words),
            pictures: Vec::new(),
        },
        false => Part::Said {
            text: words.to_owned(),
        },
    }
}

/// Where the part of what the person is saying is, or of what the voice is.
fn part_of(person: bool, log: &mut Log) -> &mut Option<usize> {
    match person {
        true => &mut log.aloud.person,
        false => &mut log.aloud.voice,
    }
}

fn words_at(at: usize, log: &mut Log) -> Option<&mut String> {
    match log.parts.get_mut(at)? {
        Part::You { text, .. } | Part::Said { text } => Some(text),
        _ => None,
    }
}

/// The person's `words` as they are written. They are told as they were heard, with a mark at times
/// after the space it goes before ("two ?", "Cool .Hello") or ahead of all of them (".Hello").
fn written(words: &str) -> String {
    let words: Vec<char> = words.chars().collect();
    let mut text = String::new();
    for (at, one) in words.iter().enumerate() {
        let apart = at == 0 || words[at - 1].is_whitespace();
        if apart && MARKS.contains(one) {
            let (next, after) = (words.get(at + 1), words.get(at + 2));
            let ends = next.is_none_or(|next| next.is_whitespace());
            // Of a sentence that begins, not of a name: ".He" and not ".NET" or ".env".
            let begins = next.is_some_and(|next| next.is_uppercase())
                && !after.is_some_and(|after| after.is_uppercase());
            if ends || begins {
                text.truncate(text.trim_end().len());
                if !text.is_empty() {
                    text.push(*one);
                    text.extend(begins.then_some(' '));
                }
                continue;
            }
        }
        text.push(*one);
    }
    text.trim_start().to_owned()
}

#[cfg(test)]
mod tests {
    use super::written;

    #[test]
    fn a_mark_is_written_after_the_word_it_ends() {
        let said = [
            ("Cool .Hello", "Cool. Hello"),
            (".Kasuga", "Kasuga"),
            ("What is two plus two ?", "What is two plus two?"),
            (
                "with a command , and tell me .",
                "with a command, and tell me.",
            ),
            (
                "my dog .He is a mix. He is black,",
                "my dog. He is a mix. He is black,",
            ),
            // Not what ends a sentence.
            ("open .env in .NET 4 .5 ...", "open .env in .NET 4 .5 ..."),
            // More may follow.
            ("tell me ", "tell me "),
        ];
        for (told, reads) in said {
            assert_eq!(written(told), reads);
            assert_eq!(written(reads), reads, "written once more");
        }
    }
}
