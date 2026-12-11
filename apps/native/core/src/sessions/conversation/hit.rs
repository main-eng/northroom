//! The places in a laid out part that a press acts on: a link, a word that may name a file, and
//! the line that stands for the steps an agent took.

use super::layout::Laid;
use crate::board::card::{Mark, Run};
use crate::page::layout::letter_at;
use crate::sessions::history::Part;
use crate::terminal::paths::word_at;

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
    /// The line of a step that holds more than it, by the step's place: a press shows what
    /// it holds under it, or puts that away.
    Step(usize),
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
        let mark = laid.marks.iter().position(on)?;
        let step = laid.steps.iter().position(|step| step.mark == mark);
        return match step {
            Some(step) if laid.steps[step].holds => Some(Target::Step(step)),
            // What a step holds is under its line, and not the line.
            None if !laid.steps.is_empty() => None,
            _ => (steps.len() > 1).then_some(Target::Steps),
        };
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sessions::conversation::layout::{lay_out, Opened};
    use crate::text::typeset::measure;

    /// What a press finds going across `part` at height `y`, each thing once, in order.
    fn across(part: &Part, open: bool, y: f64) -> Vec<Target> {
        across_opened(part, &Opened::plainly(open), y)
    }

    fn across_opened(part: &Part, opened: &Opened, y: f64) -> Vec<Target> {
        let laid = lay_out(part, opened, 600.0, "en", &mut measure);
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

    #[test]
    fn a_press_on_a_step_that_holds_more_shows_it_and_what_it_holds_is_not_its_line() {
        let steps = Part::Did {
            steps: vec!["Read notes.md".to_owned(), "Run the sums".to_owned()],
        };
        let holding = |shown: bool| Opened {
            listed: true,
            holds: [(1, shown.then(|| "```\nsum 41\n```".to_owned()))].into(),
        };
        // The first step holds nothing: a press on it folds the steps, as before.
        assert_eq!(
            across_opened(&steps, &holding(false), 10.0),
            [Target::Steps]
        );
        assert_eq!(
            across_opened(&steps, &holding(false), 30.0),
            [Target::Step(1)]
        );
        // Shown, what it holds is under its line, and a press there does nothing.
        assert_eq!(
            across_opened(&steps, &holding(true), 30.0),
            [Target::Step(1)]
        );
        assert_eq!(across_opened(&steps, &holding(true), 60.0), []);
        // A step alone that holds something is pressed as any other.
        let alone = Part::Did {
            steps: vec!["Run the sums".to_owned()],
        };
        let held = Opened {
            listed: false,
            holds: [(0, None)].into(),
        };
        assert_eq!(across_opened(&alone, &held, 10.0), [Target::Step(0)]);
    }
}
