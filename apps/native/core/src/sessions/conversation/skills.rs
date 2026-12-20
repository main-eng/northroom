//! Calling a skill in the message box (ADR-0021). An agent may name some of what it takes with
//! a mark of its own in place of the one that begins a command: Codex's adapter lists each of
//! its skills so, as Codex's own program calls one, anywhere in what is said. After that mark
//! the list over the box offers the skills whose name what is typed so far could be, and
//! picking one types its name out whole. It is said to the agent as words, mark and all, which
//! is how the agent takes it: with the mark that begins a command before it, Codex's adapter
//! passes it on as words that call nothing.

use super::commands::Listed;
use super::mentions;
use crate::sessions::history::{Command, Live};

/// What a skill's name begins with.
pub const BEGINS: char = '$';

/// Whether `command` is a skill: the agent names it with the mark.
pub fn is_one(command: &Command) -> bool {
    command.name.starts_with(BEGINS)
}

/// What is being typed of a skill's name at the end of `typed`: where its mark is, and its
/// name so far. `None` when what `typed` ends with is no skill's name being typed: the mark
/// begins one only at the start of a word, and a name ends at a space.
pub fn being_typed(typed: &str) -> Option<(usize, &str)> {
    let word = mentions::last_word(typed);
    typed[word..].strip_prefix(BEGINS).map(|name| (word, name))
}

/// The rows for the `name` being typed, of the skills the agent of `live` has: those whose
/// names begin as typed, then those that hold it, each group in the agent's order. Each row is
/// a skill's name with its mark, which is what picking it types in place of what was typed
/// from the mark on. None for an agent with no skills, to which a word that begins with the
/// mark is a word.
pub fn matching(live: &Live, name: &str) -> Vec<Listed> {
    let typed = name.to_lowercase();
    let skills = || live.commands.iter().filter(|command| is_one(command));
    let begins = |command: &&Command| small(command).starts_with(&typed);
    let holds = |command: &&Command| !begins(command) && small(command).contains(&typed);
    let begin = skills().filter(begins);
    let hold = skills().filter(holds);
    begin.chain(hold).map(row).collect()
}

/// A skill's name after its mark, in small letters, which it is matched by.
fn small(skill: &Command) -> String {
    skill.name[BEGINS.len_utf8()..].to_lowercase()
}

fn row(skill: &Command) -> Listed {
    Listed {
        name: skill.name.clone(),
        about: skill.about.clone(),
        asks: false,
        calls: Some(skill.name.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An agent with two commands and three skills.
    fn live() -> Live {
        let command = |name: &str, about: &str| Command {
            input: false,
            name: name.to_owned(),
            about: about.to_owned(),
        };
        Live {
            commands: vec![
                command("review", "Review the changes"),
                command("$tidy-notes", "Tidy the notes in a folder"),
                command("skills", "List available skills."),
                command("$release-notes", "Write the notes for a release"),
                command("$Deck", "Make a deck"),
            ],
            ..Live::default()
        }
    }

    #[test]
    fn a_skill_s_name_is_being_typed_from_its_mark_to_the_end() {
        assert_eq!(being_typed("$"), Some((0, "")));
        assert_eq!(being_typed("$ti"), Some((0, "ti")));
        assert_eq!(being_typed("use $rel"), Some((4, "rel")));
        assert_eq!(being_typed("é $ü"), Some((3, "ü")));
        for none in [
            "",
            "tidy",
            "costs$",
            "a$b",
            "$tidy-notes ",
            "$tidy-notes now",
        ] {
            assert_eq!(being_typed(none), None, "{none}");
        }
    }

    #[test]
    fn the_agent_s_skills_are_listed_by_how_their_names_match() {
        let live = live();
        let names = |name: &str| -> Vec<String> {
            let rows = matching(&live, name);
            rows.into_iter().map(|row| row.name).collect()
        };
        // Only the skills, in the agent's order, each with its mark.
        assert_eq!(names(""), ["$tidy-notes", "$release-notes", "$Deck"]);
        // Those that begin as typed come before those that hold it, whatever the case.
        assert_eq!(names("NOTES"), ["$tidy-notes", "$release-notes"]);
        assert_eq!(names("re"), ["$release-notes"]);
        assert_eq!(names("d"), ["$Deck", "$tidy-notes"]);
        assert!(names("review").is_empty());
        // Picking one types its name, mark and all; what it is for is beside it.
        let row = &matching(&live, "tidy")[0];
        assert_eq!(row.calls.as_deref(), Some("$tidy-notes"));
        assert_eq!(row.about, "Tidy the notes in a folder");
        assert!(!row.asks);
        // An agent with no skills lists nothing for a word that begins with the mark.
        assert!(matching(&Live::default(), "").is_empty());
    }
}
