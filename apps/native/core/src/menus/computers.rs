//! The menu of the computers, at the sidebar's foot (ADR-0032, `window::foot`): this computer, then
//! each one it paired with, the one whose drive the window shows ticked. Under a computer's name is
//! what stands in its way, or that a session there waits for the person. With no other computer it
//! is empty, and the foot opens the app's menu instead.

use super::{Entry, Menu, Shortcut};
use crate::glyph::Glyph;
use crate::remote::reach::{Seen, Standing};
use crate::strings::{self, key};
use crate::terminal::activity::Activity;

/// The id prefix of a computer's entry, before its key; nothing follows it for this one.
const COMPUTER_ENTRY: &str = "computer:";
/// The id prefix of the hidden entries whose keys show a computer: ⌘1 for this one, ⌘2 for the
/// next in the menu, and so on, as Slack's choose a workspace. The digit follows it.
const KEYS_ENTRY: &str = "show-computer-";
/// What the name at the sidebar's foot is called.
pub const COMPUTER: &str = "Computer";

/// The computer that entry `id` shows: the key of another, or `Some(None)` for this one.
pub fn chosen(id: &str) -> Option<Option<&str>> {
    let key = id.strip_prefix(COMPUTER_ENTRY)?;
    Some((!key.is_empty()).then_some(key))
}

/// The place in the menu of the computer that the keys of entry `id` show.
pub fn chosen_by_keys(id: &str) -> Option<usize> {
    let digit: usize = id.strip_prefix(KEYS_ENTRY)?.parse().ok()?;
    digit.checked_sub(1)
}

/// The hidden entries whose keys show a computer.
pub(super) fn keys() -> impl Iterator<Item = Entry> {
    ('1'..='9').map(|digit| {
        Entry::item(
            format!("{KEYS_ENTRY}{digit}"),
            format!("{COMPUTER} {digit}"),
        )
        .keys(Shortcut::command(digit))
        .hidden()
    })
}

/// Whether a session of `computer` needs the person.
pub fn needs(computer: &Seen) -> bool {
    let mut sessions = computer.sessions.iter();
    computer.standing == Standing::Connected
        && sessions.any(|session| session.doing_what() == Activity::NeedsYou)
}

/// What the row of `computer` says under its name; empty when there is nothing to say.
fn says(computer: &Seen, language: &str) -> String {
    let words = |key| strings::text(language, key).to_owned();
    match computer.standing {
        Standing::Connecting => words(key::COMPUTER_CONNECTING),
        Standing::SettingUp => words(key::COMPUTER_SETTING_UP),
        Standing::OutOfReach => match computer.why.strip_prefix(crate::remote::install::NEEDS) {
            Some(library) => words(key::COMPUTER_NEEDS).replace("{name}", library),
            None if computer.why.is_empty() => words(key::COMPUTER_OUT_OF_REACH),
            None => computer.why.clone(),
        },
        Standing::Connected if !computer.shows_drive => words(key::COMPUTER_NEEDS_UPDATE),
        Standing::Connected => match computer.not_sent.first() {
            _ if needs(computer) => words(key::TERMINAL_ACTIVITY_NEEDS_YOU),
            Some(name) => words(key::COMPUTER_NOT_SENT).replace("{name}", name),
            None => String::new(),
        },
    }
}

/// What the sidebar's foot calls `computer` while the window shows its drive: after its name is what
/// stands in the way, since what is shown is then as it last was.
pub fn title(computer: &Seen, language: &str) -> String {
    let stands = match computer.standing {
        Standing::Connected => return computer.name.clone(),
        Standing::OutOfReach => key::COMPUTER_OUT_OF_REACH,
        Standing::Connecting | Standing::SettingUp => key::COMPUTER_CONNECTING,
    };
    format!("{} · {}", computer.name, strings::text(language, stands))
}

/// The menu, for `this` computer by its name, one of whose sessions `needs_you`, and the
/// `computers` it paired with. Empty with none.
pub fn menu(
    (this, needs_you): (&str, bool),
    computers: &[Seen],
    shown: Option<&str>,
    language: &str,
) -> Menu {
    if computers.is_empty() {
        return Menu::new("", Vec::new());
    }
    let row = |key: &str, name: &str, says: String| {
        Entry::item(format!("{COMPUTER_ENTRY}{key}"), name)
            .icon(Glyph::Monitor)
            .detail(says)
            .ticked(shown.unwrap_or_default() == key)
    };
    let here = match needs_you {
        true => strings::text(language, key::TERMINAL_ACTIVITY_NEEDS_YOU),
        false => "",
    };
    let mut entries = vec![row("", this, here.to_owned())];
    entries.extend(computers.iter().map(|computer| {
        // One that never showed its drive has none here to go to.
        let opens = computer.shows_drive || computer.standing != Standing::Connected;
        row(&computer.key, &computer.name, says(computer, language)).enabled(opens)
    }));
    Menu::new("", entries).wide(240.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::Check;
    use crate::remote::reach::FarSession;

    fn computer(standing: Standing) -> Seen {
        Seen {
            key: "ab12".to_owned(),
            name: "Desktop".to_owned(),
            standing,
            sessions: vec![FarSession {
                id: "session-1".to_owned(),
                name: "Build".to_owned(),
                ..Default::default()
            }],
            why: String::new(),
            ends: true,
            shows_drive: true,
            not_sent: Vec::new(),
        }
    }

    fn rows(computers: &[Seen], shown: Option<&str>) -> Vec<(String, String, String, bool)> {
        let menu = menu(("Laptop", false), computers, shown, "en");
        let row = |entry: Entry| {
            let ticked = entry.check == Check::On;
            (entry.id, entry.title, entry.detail, ticked)
        };
        menu.entries.into_iter().map(row).collect()
    }

    #[test]
    fn the_menu_lists_this_computer_then_the_others_and_ticks_the_one_shown() {
        assert!(rows(&[], None).is_empty(), "nothing to switch to");
        let row = |id: &str, name: &str, says: &str, ticked: bool| {
            (id.to_owned(), name.to_owned(), says.to_owned(), ticked)
        };
        let desktop = computer(Standing::Connected);
        assert_eq!(
            rows(std::slice::from_ref(&desktop), Some("ab12")),
            [
                row("computer:", "Laptop", "", false),
                row("computer:ab12", "Desktop", "", true),
            ]
        );
        assert_eq!(chosen("computer:"), Some(None));
        assert_eq!(chosen("computer:ab12"), Some(Some("ab12")));
        assert_eq!(chosen("session:ab12"), None);
        assert_eq!(chosen_by_keys("show-computer-2"), Some(1));
        assert_eq!(chosen_by_keys("show-computer-0"), None);
    }

    #[test]
    fn a_computer_that_is_shown_and_not_there_says_so_after_its_name() {
        let called = |standing| title(&computer(standing), "en");
        assert_eq!(called(Standing::Connected), "Desktop");
        assert_eq!(called(Standing::OutOfReach), "Desktop · Out of reach");
        assert_eq!(called(Standing::Connecting), "Desktop · Connecting…");
    }

    #[test]
    fn a_computer_s_row_says_what_stands_in_its_way_or_waits_there() {
        let says = |computer: Seen| rows(&[computer], None)[1].2.clone();
        assert_eq!(says(computer(Standing::Connecting)), "Connecting…");
        assert_eq!(says(computer(Standing::SettingUp)), "Setting up…");
        let away = |why: &str| Seen {
            why: why.to_owned(),
            ..computer(Standing::OutOfReach)
        };
        assert_eq!(says(away("")), "Out of reach");
        let refused = "Permission denied (publickey).";
        assert_eq!(says(away(refused)), refused);
        let needs = "Install libsqlite3.so.0 there";
        assert_eq!(says(away("needs:libsqlite3.so.0")), needs);
        let mut desktop = computer(Standing::Connected);
        desktop.not_sent = vec!["Locked.md".to_owned()];
        assert_eq!(says(desktop.clone()), "Locked.md could not be saved there");
        desktop.sessions[0].activity = "needs-you".to_owned();
        assert_eq!(says(desktop.clone()), "Needs you");
        desktop.shows_drive = false;
        assert_eq!(says(desktop.clone()), "Update Northroom there to open it");
        let menu = menu(("Laptop", true), &[desktop], None, "en");
        assert_eq!(menu.entries[0].detail, "Needs you");
        assert!(!menu.entries[1].enabled);
    }
}
