//! The places in a laid out part that a press acts on: a link, a word that may name a file, and
//! the line that stands for the steps an agent took.

use super::layout::Laid;
use crate::board::card::{Mark, Run, Words};
use crate::sessions::history::Part;
use crate::terminal::paths::word_at;
use crate::text::typeset;

/// What a press on a part is on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// A link, by where it leads.
    Address(String),
    /// A word of what was asked or said. It may name a file (`terminal::paths::named`), as a
    /// word in a terminal may.
    Word(String),
    /// What the agent did: a press lists its steps, or folds them into one line again.
    Steps,
}

/// What is at (`x`, `y`) of `part` laid out as `laid`, from the part's own corner. `None` on
/// nothing a press acts on.
pub fn target(part: &Part, laid: &Laid, x: f64, y: f64) -> Option<Target> {
    let on = |(_, bounds): &(Mark, crate::board::Frame)| {
        bounds.x <= x
            && x < bounds.x + bounds.width
            && bounds.y <= y
            && y < bounds.y + bounds.height
    };
    if let Part::Did { steps } = part {
        return (steps.len() > 1 && laid.marks.iter().any(on)).then_some(Target::Steps);
    }
    let (mark, words) = laid
        .marks
        .iter()
        .enumerate()
        .filter(|(_, placed)| on(placed))
        .find_map(|(index, (mark, _))| match mark {
            Mark::PageWords(words) => Some((index, words)),
            _ => None,
        })?;
    let (run, byte) = letter_at(words, x, y)?;
    let link = laid
        .links
        .iter()
        .find(|link| link.mark == mark && link.run == run);
    if let Some(link) = link {
        return Some(Target::Address(link.href.clone()));
    }
    let Run::Words { text, .. } = &words.runs[run] else {
        return None;
    };
    let letter = text[byte..].chars().next().map_or(0, char::len_utf8);
    word_at(text, byte + letter).map(|word| Target::Word(word.to_owned()))
}

/// The letter of `words` at (`x`, `y`): which of its runs, and the byte of that run's text the
/// letter starts at. The words are set again as they were to be drawn, so the letter is the one
/// drawn there. `None` past a line's end, between lines' ends, and on room that is not a
/// letter.
pub fn letter_at(words: &Words, x: f64, y: f64) -> Option<(usize, usize)> {
    let lines = typeset::set(
        &typeset::stretches(&words.runs),
        words.width,
        words.wraps,
        words.tab_spaces,
    );
    let row = ((y - words.top) / words.line_height).floor();
    let line = lines.get((row >= 0.0).then_some(row as usize)?)?;
    let across = x - words.x;
    let piece = line
        .pieces
        .iter()
        .find(|piece| piece.x <= across && across < piece.x + piece.width)?;
    let glyph = piece
        .glyphs
        .iter()
        .rev()
        .find(|glyph| piece.x + glyph.x <= across)?;
    Some((piece.stretch, glyph.start))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::conversation::layout::lay_out;
    use crate::text::typeset::measure;

    /// What a press finds going across `part` at height `y`, each thing once, in order.
    fn across(part: &Part, open: bool, y: f64) -> Vec<Target> {
        let laid = lay_out(part, open, 600.0, "en", &mut measure);
        let mut found: Vec<Target> = Vec::new();
        for x in 0..600 {
            if let Some(target) = target(part, &laid, f64::from(x) + 0.5, y) {
                if found.last() != Some(&target) {
                    found.push(target);
                }
            }
        }
        found
    }

    fn word(word: &str) -> Target {
        Target::Word(word.to_owned())
    }

    #[test]
    fn a_press_on_what_was_said_is_on_a_link_or_on_a_word() {
        let said = Part::Said {
            text: "See [the docs](https://docs.example) and `src/main.rs:12` now".to_owned(),
        };
        // The first line's words, left to right: a link is one thing however many words it is,
        // and a word in code is whole with its line number.
        assert_eq!(
            across(&said, false, 14.0),
            [
                word("See"),
                Target::Address("https://docs.example".to_owned()),
                word("and"),
                word("src/main.rs:12"),
                word("now"),
            ]
        );
        // Under the line there is nothing.
        assert_eq!(across(&said, false, 40.0), []);
    }

    #[test]
    fn a_press_on_what_was_asked_is_on_a_word_and_only_inside_the_words() {
        let asked = Part::You {
            text: "Open notes/plan.md please".to_owned(),
        };
        assert_eq!(
            across(&asked, false, 20.0),
            [word("Open"), word("notes/plan.md"), word("please")]
        );
        // The bubble's own room above its words is not a word.
        assert_eq!(across(&asked, false, 3.0), []);
    }

    #[test]
    fn a_press_on_steps_opens_them_when_there_is_more_than_one() {
        let steps = |count: usize| Part::Did {
            steps: (1..=count).map(|step| format!("Step {step}")).collect(),
        };
        assert_eq!(across(&steps(3), false, 10.0), [Target::Steps]);
        assert_eq!(across(&steps(3), true, 50.0), [Target::Steps]);
        // One step has nothing to open, and the room under the steps is not them.
        assert_eq!(across(&steps(1), false, 10.0), []);
        assert_eq!(across(&steps(3), false, 25.0), []);
    }
}
