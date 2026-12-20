//! One line of an answer as it is said: its signs given words, each of its words read by
//! `names`, and the marks between them put back where a voice stops for them.

use super::names::{self, Near};

/// A sign a voice has no word for, and what is said for it: a key by its name, an arrow in a
/// menu's path as "then", a tick and a cross as "yes" and "no", a long dash as a comma.
const SIGNS: [(char, &str); 20] = [
    ('⌘', "Command "),
    ('⌥', "Option "),
    ('⌃', "Control "),
    ('⇧', "Shift "),
    ('⏎', "Return"),
    ('↩', "Return"),
    ('⎋', "Escape"),
    ('⌫', "Delete"),
    ('⇥', "Tab"),
    ('→', " , then "),
    ('➜', " , then "),
    ('✓', " yes "),
    ('✔', " yes "),
    ('✅', " yes "),
    ('✗', " no "),
    ('✘', " no "),
    ('❌', " no "),
    ('…', ""),
    ('≈', "about "),
    ('—', " , "),
];
/// Brackets a note's link is written in. A voice of the system's reads what is between two
/// pairs as an order to itself, so they are never given to one.
const LINKED: [&str; 2] = ["[[", "]]"];
/// A word that stands for other words, whatever is around it.
const PHRASES: [(&str, &str); 15] = [
    ("e.g.", "for example,"),
    ("e.g.,", "for example,"),
    ("i.e.", "that is,"),
    ("i.e.,", "that is,"),
    ("vs", "versus"),
    ("vs.", "versus"),
    ("->", ", then"),
    ("=>", ", then"),
    (">", ", then"),
    ("–", ","),
    ("·", ","),
    ("•", ","),
    ("|", ","),
    ("&", "and"),
    ("+", "plus"),
];
/// What opens before a word and what closes after it, which stay as written around what is
/// said for the word.
const OPENS: [char; 8] = ['(', '[', '{', '"', '\'', '“', '‘', '<'];
const CLOSES: [char; 14] = [
    '.', ',', ';', ':', '!', '?', ')', ']', '}', '"', '\'', '”', '’', '>',
];
/// How a word says whose something is.
const OWNS: [&str; 2] = ["'s", "’s"];
/// Brackets left with nothing between them, by a hash that is not read.
const EMPTIED: [&str; 2] = ["()", "[]"];

/// `text` as a voice says it.
pub fn said(text: &str) -> String {
    let worded = signs(text);
    let words: Vec<&str> = worded.split_whitespace().collect();
    let mut out = String::with_capacity(worded.len());
    for (at, word) in words.iter().enumerate() {
        let near = Near {
            before: at.checked_sub(1).map(|before| words[before]),
            after: words.get(at + 1).copied(),
        };
        join(&mut out, &word_said(word, near));
    }
    out
}

/// `text` with each sign a voice has no word for as its words, and no pictures.
fn signs(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for sign in text.chars() {
        match SIGNS.iter().find(|(known, _)| *known == sign) {
            Some((_, said)) => out.push_str(said),
            None if pictured(sign) => {}
            None => out.push(sign),
        }
    }
    LINKED.iter().fold(out, |out, pair| out.replace(pair, ""))
}

/// Whether `sign` is a small picture, which is not said.
fn pictured(sign: char) -> bool {
    matches!(sign, '\u{1F000}'..='\u{1FAFF}' | '\u{2600}'..='\u{27BF}' | '\u{FE0F}')
}

/// One word as it is said between the words `near` it, with what opened before it and closed
/// after it.
fn word_said(word: &str, near: Near) -> String {
    let opened = word.len() - word.trim_start_matches(OPENS).len();
    let (opens, rest) = word.split_at(opened);
    if let Some((_, phrase)) = PHRASES.iter().find(|(known, _)| *known == rest) {
        return format!("{opens}{phrase}");
    }
    let name = rest.trim_end_matches(CLOSES);
    let closes = &rest[name.len()..];
    let (name, owns) = owned(name);
    let said = names::said_near(name, near);
    format!("{opens}{said}{owns}{closes}")
}

/// A word without the ending that says whose something is, and that ending.
fn owned(word: &str) -> (&str, &str) {
    OWNS.iter()
        .find_map(|owns| Some((word.strip_suffix(owns)?, *owns)))
        .unwrap_or((word, ""))
}

/// Adds what is said for a word to the line: after a space, but a mark a voice stops for
/// follows the word before it, and brackets left empty are not said.
fn join(line: &mut String, said: &str) {
    for word in said.split_whitespace() {
        let word = EMPTIED.iter().fold(word, |word, emptied| {
            word.strip_prefix(emptied).unwrap_or(word)
        });
        if word.is_empty() {
            continue;
        }
        let stops = word.chars().all(|mark| CLOSES.contains(&mark));
        if !line.is_empty() && !stops {
            line.push(' ');
        }
        line.push_str(word);
    }
}
