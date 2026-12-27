//! The places in a laid out part that a press acts on: a link, a word that may name a file, the
//! line that stands for the steps an agent took, or for the agents it started, a picture or film
//! drawn where it was said, and the buttons that judge a receipt.

use super::layout::{Judgement, Laid};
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
    /// What the agent did: a press lists its steps, or folds them into one line again. The
    /// line that stands for the agents it started: a press lists them, a line each, or folds
    /// them again. And the line under what the person said at length: a press shows all of it,
    /// or how it begins again.
    Steps,
    /// The line of a step that holds more than it, by the step's place: a press shows what
    /// it holds under it, or puts that away.
    Step(usize),
    /// A picture or a film drawn where it was said, by its file: a press opens the file in a tab
    /// of its own, as a press on its name does, or in its own application when it is none of the
    /// drive's.
    Opens(String),
    /// A button under a receipt that waits on the person.
    Judged(Judgement),
}

/// A mark and where it is drawn.
type Placed = (Mark, crate::board::Frame);

/// What is at (`x`, `y`) of `part` laid out as `laid`, from the part's own corner. `None` on
/// nothing a press acts on.
pub fn target(part: &Part, laid: &Laid, x: f64, y: f64) -> Option<Target> {
    let on = |placed: &Placed| pressed(placed, x, y);
    // The line under what the person said at length is the only line such a part has.
    let folds = |placed: &Placed| matches!(placed.0, Mark::Line { .. }) && on(placed);
    match part {
        // A picture a step gave is pressed as itself, and not as what its line does.
        Part::Did { steps } => drawn_at(laid, x, y)
            .or_else(|| step_at(laid, steps.len(), laid.marks.iter().position(on)?)),
        // The agents' line is their part's first mark; the lines under it open nothing.
        Part::Agents { .. } => laid
            .marks
            .first()
            .filter(|line| on(line))
            .map(|_| Target::Steps),
        Part::You { .. } if laid.marks.iter().any(folds) => Some(Target::Steps),
        // A picture, a film or a receipt's button is pressed as itself, before any words.
        Part::You { .. } | Part::Said { .. } => drawn_at(laid, x, y).or_else(|| {
            let words = laid
                .marks
                .iter()
                .enumerate()
                .filter(|(_, placed)| on(placed));
            in_words(laid, words, x, y)
        }),
    }
}

/// A button that judges a receipt at (`x`, `y`), else a picture or a film there.
fn drawn_at(laid: &Laid, x: f64, y: f64) -> Option<Target> {
    let judged = laid.verdict.and_then(|verdict| verdict.at(x, y));
    if let Some((judgement, _)) = judged {
        return Some(Target::Judged(judgement));
    }
    let inside = |frame: &crate::board::Frame| {
        (frame.x..frame.x + frame.width).contains(&x)
            && (frame.y..frame.y + frame.height).contains(&y)
    };
    let file = laid.files.iter().find(|(frame, _)| inside(frame));
    file.map(|(_, path)| Target::Opens(path.clone()))
}

/// Whether a press at (`x`, `y`) is on `placed`: inside its bounds, or, across, inside what its
/// clip shows. A code block scrolled across draws its words to its ground and nothing past it,
/// while their bounds move with them, so the room the clip shows is what can be pressed.
fn pressed((mark, bounds): &Placed, x: f64, y: f64) -> bool {
    let across = super::select::clip_of(mark).unwrap_or(*bounds);
    across.x <= x && x < across.x + across.width && bounds.y <= y && y < bounds.y + bounds.height
}

/// What a press on mark `mark` of what the agent did, `steps` steps in all, acts on.
fn step_at(laid: &Laid, steps: usize, mark: usize) -> Option<Target> {
    let step = laid.steps.iter().position(|step| step.mark == mark);
    match step {
        Some(step) if laid.steps[step].holds => Some(Target::Step(step)),
        // What a step holds is under its line, and not the line.
        None if !laid.steps.is_empty() => None,
        _ => (steps > 1).then_some(Target::Steps),
    }
}

/// The address or word at (`x`, `y`) in the words among the marks `under` that point.
fn in_words<'a>(
    laid: &Laid,
    mut under: impl Iterator<Item = (usize, &'a Placed)>,
    x: f64,
    y: f64,
) -> Option<Target> {
    let (mark, words) = under.find_map(|(index, (mark, _))| match mark {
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
    fn a_press_on_a_code_block_scrolled_across_finds_what_shows_there_and_nothing_beside_it() {
        let said = Part::Said {
            text: format!("```\n{} tail.md\n```", "lead ".repeat(60)),
        };
        let mut laid = lay_out(&said, &Opened::plainly(false), 600.0, "en", &mut measure);
        let code = laid.codes[0].clone();
        assert!(code.over > 0.0, "the line reaches past the block");
        let ground = code.ground;
        let y = ground.y + 12.0 + 10.0;
        crate::sessions::conversation::layout::scroll_code(&mut laid, 0, (0.0, code.over));
        // Left of the block is the conversation's margin, not the words scrolled out of sight.
        assert_eq!(target(&said, &laid, ground.x - 4.0, y), None);
        // The block's right end shows the line's last word, scrolled in, and a press finds it.
        let end = ground.x + ground.width - 16.0 - 4.0;
        assert_eq!(target(&said, &laid, end, y), Some(word("tail.md")));
    }

    #[test]
    fn a_press_on_a_table_scrolled_across_finds_the_cell_that_shows_there() {
        let heads: Vec<String> = (1..=12).map(|at| format!("Column {at}")).collect();
        let cells: Vec<String> = (1..=12)
            .map(|at| format!("[cell{at}](https://x.example/{at})"))
            .collect();
        let said = Part::Said {
            text: format!(
                "| {} |\n|{}\n| {} |",
                heads.join(" | "),
                "---|".repeat(12),
                cells.join(" | ")
            ),
        };
        let mut laid = lay_out(&said, &Opened::plainly(false), 600.0, "en", &mut measure);
        let table = laid.codes[0].clone();
        let shows = table.shows.expect("a table");
        assert!(table.over > 0.0, "twelve columns reach past the part");
        let within = |laid: &Laid, cell: usize| laid.marks[table.words.start + 12 + cell].1;
        let link = |at: usize| Some(Target::Address(format!("https://x.example/{at}")));
        let press = |laid: &Laid, cell: usize| {
            let frame = within(laid, cell);
            target(&said, laid, frame.x + 4.0, frame.y + 6.0 + 10.0)
        };
        // Each cell that shows is pressed where it is, and not the first of its row for it.
        assert_eq!(press(&laid, 0), link(1));
        assert_eq!(press(&laid, 2), link(3));
        // The last column is past what shows: a press where it would be finds nothing.
        assert!(within(&laid, 11).x > shows.x + shows.width);
        assert_eq!(press(&laid, 11), None);
        crate::sessions::conversation::layout::scroll_code(&mut laid, 0, (0.0, table.over));
        // Scrolled to its end, the last column is pressed where it shows now, and where the
        // first column showed, the cell that shows there is.
        assert_eq!(press(&laid, 11), link(12));
        assert!(within(&laid, 0).x + within(&laid, 0).width < shows.x);
        assert_eq!(press(&laid, 0), None);
        let at = (shows.x + 4.0, within(&laid, 0).y + 6.0 + 10.0);
        let found = target(&said, &laid, at.0, at.1);
        assert!(
            found != link(1),
            "the first column is scrolled out of sight: {found:?}"
        );
    }

    #[test]
    fn a_press_on_the_line_under_what_was_said_at_length_opens_it() {
        let long = Part::You {
            text: "word ".repeat(2000),
            pictures: Vec::new(),
        };
        let laid = lay_out(&long, &Opened::plainly(false), 600.0, "en", &mut measure);
        let (_, line) = laid.marks.last().expect("the line");
        let on_line = target(&long, &laid, line.x + 4.0, line.y + 4.0);
        assert_eq!(on_line, Some(Target::Steps));
        // The words over it are words still.
        let (_, words) = laid.marks[1];
        let on_words = target(&long, &laid, words.x + 4.0, words.y + 4.0);
        assert_eq!(on_words, Some(word("word")));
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
            pictures: Vec::new(),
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
            ..Opened::plainly(true)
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
            holds: [(0, None)].into(),
            ..Opened::plainly(false)
        };
        assert_eq!(across_opened(&alone, &held, 10.0), [Target::Step(0)]);
    }
}
