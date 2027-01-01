//! Settings ▸ Shortcuts (ADR-0014): every command with the keys that run it, on one sheet. A press
//! on a command's keys asks for others (`LISTEN`), and the next ones pressed are its own
//! (`PRESS`), Delete for none. Keys another command has are pressed twice, since that one loses
//! them. Reset gives a command what it came with. What is chosen here goes into the settings
//! file's `keys`, which an agent edits, so both change the same thing.

use super::{command_of, each, read, written, Held, Keys, COMMANDS, NAMES};
use crate::menus::{computers, Menu, Shortcut};
use crate::settings::page::{Control, Page, Row, Section};
use crate::strings::{self, key, Key};

/// What the action of each of the page's controls starts with.
pub const ACTIONS: &str = "shortcuts.";
/// Asks for the keys of the command `act` is handed by its name, or no longer does.
pub const LISTEN: &str = "shortcuts.listen";
/// The keys pressed, as the settings file has them; empty for none.
pub const PRESS: &str = "shortcuts.press";
/// Gives the command `act` is handed the keys it came with.
pub const RESET: &str = "shortcuts.reset";
/// Asks no longer for the keys of the command `act` is handed, or for any with none.
pub const STOP: &str = "shortcuts.stop";

/// The commands as the page lists them. Every one that has a name is in one group
/// (`COMMANDS`), but for those that show a computer, which stand under it by their own names.
const GROUPS: [(Key, &[&str]); 6] = [
    (
        key::SHORTCUTS_GO,
        &[
            "search",
            "home",
            "back",
            "forward",
            "next-session",
            "settings",
            "keyboard-shortcuts",
        ],
    ),
    (
        key::SHORTCUTS_TABS,
        &[
            "new-session",
            "close-tab",
            "reopen-closed-tab",
            "open-in-new-tab",
        ],
    ),
    (
        key::SHORTCUTS_WINDOW,
        &[
            "sidebar",
            "widgets",
            "zoom-in",
            "zoom-out",
            "actual-size",
            "full-screen",
            "minimize",
            "hidden-files",
            "edit-widgets",
            "pin-widget",
        ],
    ),
    (
        key::SHORTCUTS_OPEN_FILE,
        &[
            "reload",
            "show-source",
            "rotate-left",
            "rotate-right",
            "find-in-page",
            "open-location",
            "open-in-browser",
        ],
    ),
    (
        key::SHORTCUTS_SELECTED_FILES,
        &[
            "new-page",
            "new-folder",
            "import",
            "rename",
            "compress",
            "duplicate",
            "share",
            "reveal",
            "trash",
        ],
    ),
    (
        key::SHORTCUTS_APP,
        &[
            "quit",
            "change-folder",
            "connect-device",
            "connect-over-ssh",
            "stay-reachable",
            "check-for-updates",
        ],
    ),
];

/// The commands of web tabs, which not every system has (`web::TABS`).
const OF_WEB_TABS: [&str; 3] = ["find-in-page", "open-location", "open-in-browser"];

/// What a command is called here whose menu item says what it would do next, or is there only at
/// times. The others are called what their items are.
const CALLED: [(&str, Key); 6] = [
    ("sidebar", key::SHORTCUTS_SIDEBAR),
    ("widgets", key::SHORTCUTS_WIDGETS),
    ("show-source", key::SHORTCUTS_SOURCE),
    ("edit-widgets", key::MENU_EDIT_WIDGETS),
    ("pin-widget", key::MENU_PIN_WIDGET),
    ("check-for-updates", key::UPDATE_MENU_CHECK),
];

/// The key every shortcut is held with, as this system writes it.
const HELD: &str = if cfg!(target_os = "macos") {
    "⌘"
} else {
    "Ctrl"
};

/// The command whose keys are asked for, by its place in `COMMANDS`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asking {
    command: usize,
    said: Said,
}

/// What is said to the keys pressed last.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Said {
    /// None were pressed yet.
    Nothing,
    /// Another command has them. Pressed again, they are taken from it.
    Has { keys: Shortcut, by: usize },
    /// The system's own, which can't be given away.
    Keeps { keys: Shortcut, by: String },
    /// No keys a shortcut can have.
    NoShortcut,
    /// With Shift it has to be a letter (`read`).
    NoLetter,
}

/// The commands there are here, by group, each by its place in `COMMANDS` and what it is called.
pub struct Sheet<'a> {
    keys: Keys,
    held: Held,
    groups: Vec<(Key, Vec<(usize, String)>)>,
    language: &'a str,
}

impl<'a> Sheet<'a> {
    /// The sheet of `keys`, for the commands of `bar` as it comes, before any keys are set. The
    /// `computers` are this one and those it paired with, as their menu lists them.
    pub fn of(keys: Keys, bar: &mut [Menu], computers: &[String], language: &'a str) -> Self {
        let held = keys.held(bar);
        let mut titles: Vec<Option<String>> = vec![None; COMMANDS.len()];
        each(bar, &mut |entry| {
            if let Some(command) = command_of(entry) {
                titles[command].get_or_insert_with(|| entry.title.clone());
            }
        });
        let mut called = |command: usize| {
            let name = COMMANDS[command].0;
            if !crate::web::TABS && OF_WEB_TABS.contains(&name) {
                return None;
            }
            let own = CALLED.iter().find(|(of, _)| *of == name);
            let title = own.map(|(_, words)| strings::text(language, *words).to_owned());
            let title = title.or_else(|| titles[command].take())?;
            Some((command, title.trim_end_matches('…').to_owned()))
        };
        let mut groups: Vec<(Key, Vec<(usize, String)>)> = GROUPS
            .iter()
            .map(|(group, names)| {
                let places = names.iter().filter_map(|name| place_of(name));
                (*group, places.filter_map(&mut called).collect())
            })
            .collect();
        let shows = |place: usize| {
            let runs = |entries: &[&str]| {
                entries
                    .iter()
                    .any(|id| computers::chosen_by_keys(id) == Some(place))
            };
            COMMANDS.iter().position(|(_, entries)| runs(entries))
        };
        let there = computers.iter().enumerate();
        groups[0]
            .1
            .extend(there.filter_map(|(place, name)| Some((shows(place)?, name.clone()))));
        Self {
            keys,
            held,
            groups,
            language,
        }
    }

    fn say(&self, words: Key) -> &'static str {
        strings::text(self.language, words)
    }

    fn commands(&self) -> impl Iterator<Item = &(usize, String)> {
        self.groups.iter().flat_map(|(_, commands)| commands)
    }

    /// The page, while the keys of the command in `asking` are asked for.
    pub fn page(&self, asking: Option<&Asking>) -> Page {
        let mut page = Page::titled(self.say(key::SETTINGS_SHORTCUTS));
        page.sheet = true;
        for (group, commands) in &self.groups {
            let mut section = Section::new(self.say(*group));
            section.rows = commands
                .iter()
                .map(|(command, title)| {
                    let asked = asking.filter(|asking| asking.command == *command);
                    self.row(*command, title, asked)
                })
                .collect();
            page.sections.push(section);
        }
        page
    }

    fn row(&self, command: usize, title: &str, asked: Option<&Asking>) -> Row {
        let name = COMMANDS[command].0;
        let keys = self.held.of(command);
        let mut row = Row::new(title);
        if asked.is_none() && keys != self.held.shipped.first(command) {
            row = row.with(Control::Button {
                action: RESET.to_owned(),
                value: name.to_owned(),
                title: self.say(key::APPEARANCE_RESET).to_owned(),
                glyph: None,
            });
        }
        let words = match (asked, keys) {
            (Some(asking), _) => self.asks(&asking.said, keys.is_some()),
            (None, Some(keys)) => keys.text(),
            (None, None) => self.say(key::SHORTCUTS_ADD).to_owned(),
        };
        row.with(Control::Keys {
            action: LISTEN.to_owned(),
            value: name.to_owned(),
            of: title.to_owned(),
            words,
            set: keys.is_some(),
            asked: asked.is_some(),
        })
    }

    /// What stands in the place of the keys while others are asked for.
    fn asks(&self, said: &Said, has_some: bool) -> String {
        let fill = |words, of: &[(&str, &str)]| strings::format(self.language, words, of);
        match said {
            Said::Nothing if has_some => self.say(key::SHORTCUTS_PRESS_OR_NONE).to_owned(),
            Said::Nothing => self.say(key::SHORTCUTS_PRESS).to_owned(),
            Said::Has { keys, by } => {
                let mut commands = self.commands();
                let by = commands.find(|(command, _)| command == by);
                let by = by.map_or("", |(_, title)| title);
                fill(key::SHORTCUTS_HAS, &[("name", by), ("keys", &keys.text())])
            }
            Said::Keeps { keys, by } => fill(
                key::SHORTCUTS_KEEPS,
                &[("name", by), ("keys", &keys.text())],
            ),
            Said::NoShortcut => fill(key::SHORTCUTS_HOLD, &[("keys", HELD)]),
            Said::NoLetter => self.say(key::SHORTCUTS_WITH_SHIFT).to_owned(),
        }
    }

    /// The person used one of the page's controls: `action` is the control's and `value` what it
    /// hands back. Returns the keys as they are to be from now on, when that changes them.
    pub fn act(&self, asking: &mut Option<Asking>, action: &str, value: &str) -> Option<Keys> {
        let before = asking.take();
        let command = place_of(value);
        let asked = |command: usize| before.as_ref().is_some_and(|one| one.command == command);
        match action {
            LISTEN => {
                *asking = command
                    .filter(|command| !asked(*command))
                    .map(|command| Asking {
                        command,
                        said: Said::Nothing,
                    });
                None
            }
            // A press elsewhere, which may have been on another command's keys.
            STOP => {
                *asking = before.filter(|one| command.is_some_and(|stops| stops != one.command));
                None
            }
            PRESS => {
                let Asking { command, said } = before?;
                match self.pressed(command, value, &said) {
                    Ok(keys) => self.with(command, keys),
                    Err(said) => {
                        *asking = Some(Asking { command, said });
                        None
                    }
                }
            }
            RESET => command.and_then(|of| self.with(of, self.held.shipped.first(of))),
            _ => None,
        }
    }

    fn with(&self, command: usize, keys: Option<Shortcut>) -> Option<Keys> {
        (self.held.of(command) != keys).then(|| self.keys.with(&self.held, command, keys))
    }

    /// The keys `text` says, for `command`, after `said` to the ones pressed before; or what there
    /// is to say to them.
    fn pressed(&self, command: usize, text: &str, said: &Said) -> Result<Option<Shortcut>, Said> {
        if text.is_empty() {
            return Ok(None);
        }
        // One it came with can be more than is read here (⌘⇧.).
        let mut own = self.held.shipped.of(command);
        let keys = own
            .find(|own| written(*own, NAMES) == text)
            .or_else(|| read(text, NAMES))
            .ok_or_else(|| {
                let without = text.replace("shift+", "");
                match without != text && read(&without, NAMES).is_some() {
                    true => Said::NoLetter,
                    false => Said::NoShortcut,
                }
            })?;
        let mut fixed = self.held.shipped.fixed.iter();
        if let Some((by, _)) = fixed.find(|(_, taken)| *taken == keys) {
            let by = by.clone();
            return Err(Said::Keeps { keys, by });
        }
        let has = Said::Has {
            keys,
            by: match self.other_with(command, keys) {
                Some(by) => by,
                None => return Ok(Some(keys)),
            },
        };
        if has == *said {
            Ok(Some(keys))
        } else {
            Err(has)
        }
    }

    /// The command on the page that would lose `keys` to `command`. Two that came with the same
    /// ones, of which only one is ever possible, both keep them.
    fn other_with(&self, command: usize, keys: Shortcut) -> Option<usize> {
        let came_with = |of: usize| self.held.shipped.of(of).any(|own| own == keys);
        self.commands()
            .map(|(other, _)| *other)
            .filter(|other| *other != command && self.held.of(*other) == Some(keys))
            .find(|other| !(came_with(command) && came_with(*other)))
    }
}

/// The place in `COMMANDS` of the command called `name`.
fn place_of(name: &str) -> Option<usize> {
    COMMANDS.iter().position(|(known, _)| *known == name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::tests::STATE;
    use crate::menus::{menu_bar, COMMAND, SHIFT};
    use serde_json::{json, Value};

    /// The page over the settings file's `keys`, as a person uses it.
    struct Used {
        keys: Keys,
        asking: Option<Asking>,
        computers: Vec<String>,
    }

    impl Used {
        fn new(said: Value) -> Self {
            Self {
                keys: Keys(said.as_object().expect("keys").clone()),
                asking: None,
                computers: Vec::new(),
            }
        }

        fn sheet(&self) -> Sheet<'static> {
            let mut bar = menu_bar(STATE);
            Sheet::of(self.keys.clone(), &mut bar, &self.computers, "en")
        }

        fn act(&mut self, action: &str, value: &str) -> bool {
            let changed = self.sheet().act(&mut self.asking, action, value);
            let has_changed = changed.is_some();
            self.keys = changed.unwrap_or_else(|| self.keys.clone());
            has_changed
        }

        /// Asks for the keys of `command` and presses `keys`.
        fn give(&mut self, command: &str, keys: Shortcut) -> bool {
            self.act(LISTEN, command);
            self.act(PRESS, &written(keys, NAMES))
        }

        /// What stands at the end of the row of `command`, and whether Reset is there.
        fn row(&self, command: &str) -> (String, bool) {
            let page = self.sheet().page(self.asking.as_ref());
            let mut rows = page.sections.iter().flat_map(|section| &section.rows);
            let of = |row: &&Row| {
                let mut controls = row.controls.iter();
                controls.any(|one| matches!(one, Control::Keys { value, .. } if value == command))
            };
            let row = rows.find(of).expect("the command's row");
            let Some(Control::Keys { words, .. }) = row.controls.last() else {
                panic!("the keys are last");
            };
            (words.clone(), row.controls.len() == 2)
        }

        fn file(&self) -> Value {
            Value::Object(self.keys.0.clone())
        }
    }

    fn cmd(key: char) -> Shortcut {
        Shortcut::command(key)
    }

    #[test]
    fn every_command_is_in_one_group_and_computers_stand_by_their_names() {
        let listed: Vec<&str> = GROUPS
            .iter()
            .flat_map(|(_, names)| *names)
            .copied()
            .collect();
        for (name, _) in COMMANDS {
            let times = listed.iter().filter(|other| **other == name).count();
            assert_eq!(times, usize::from(!name.starts_with("computer-")), "{name}");
        }
        assert!(listed.iter().all(|name| place_of(name).is_some()));

        let mut used = Used::new(json!({}));
        let first = |used: &Used| -> Vec<String> {
            let page = used.sheet().page(None);
            let rows = page.sections[0].rows.iter();
            rows.map(|row| row.label.clone()).collect()
        };
        let alone = first(&used);
        assert_eq!(alone[0], "Search");
        assert_eq!(alone.last().map(String::as_str), Some("Keyboard Shortcuts"));
        used.computers = vec!["Office".into(), "Laptop".into()];
        assert_eq!(first(&used)[alone.len()..], ["Office", "Laptop"]);
        assert_eq!(used.row("computer-2"), (cmd('2').text(), false));
    }

    #[test]
    fn a_command_is_called_what_it_does_and_only_what_this_system_has_is_listed() {
        let page = Used::new(json!({})).sheet().page(None);
        let labels: Vec<&str> = page
            .sections
            .iter()
            .flat_map(|section| &section.rows)
            .map(|row| row.label.as_str())
            .collect();
        for there in ["Show or Hide Sidebar", "Pin as Widget", "Check for Updates"] {
            assert!(labels.contains(&there), "{there}");
        }
        assert!(labels.iter().all(|label| !label.ends_with('…')));
        assert_eq!(labels.contains(&"Open Location"), crate::web::TABS);
        // No way of being reached is offered where there is none (`BarState::stays`).
        assert!(!labels.contains(&"Stay Reachable When Closed"));
    }

    #[test]
    fn the_next_keys_pressed_are_the_command_s_and_reset_gives_back_what_it_came_with() {
        let mut used = Used::new(json!({ "mine": 1 }));
        assert!(!used.act(PRESS, "cmd+j"), "nothing was asked for");
        used.act(LISTEN, "home");
        assert_eq!(used.row("home").0, "Press keys, or Delete for none");
        assert!(used.act(PRESS, &written(cmd('j'), NAMES)));
        assert_eq!(used.asking, None);
        assert_eq!(used.row("home"), (cmd('j').text(), true));
        assert_eq!(
            used.file(),
            json!({ "mine": 1, "home": written(cmd('j'), NAMES) })
        );
        assert!(used.act(RESET, "home"));
        assert_eq!(used.row("home"), (cmd('t').text(), false));
        assert_eq!(used.file(), json!({ "mine": 1 }));

        // None at all, for one that came with some and for one that did not.
        used.act(LISTEN, "home");
        assert!(used.act(PRESS, ""));
        assert_eq!(used.row("home"), ("Add".into(), true));
        assert!(used.give("rename", cmd('e')));
        used.act(LISTEN, "rename");
        assert!(used.act(PRESS, ""));
        assert_eq!(used.row("rename"), ("Add".into(), false));
        assert_eq!(used.file(), json!({ "mine": 1, "home": "" }));
    }

    #[test]
    fn keys_another_command_has_are_taken_when_pressed_again() {
        let mut used = Used::new(json!({}));
        assert!(!used.give("home", cmd('k')));
        let keys = cmd('k').text();
        let has = format!("Search has {keys}. Press again to take it");
        assert_eq!(used.row("home").0, has);
        // Others in between ask again, and so does the first after them.
        assert!(!used.act(PRESS, &written(cmd('n'), NAMES)));
        assert!(!used.act(PRESS, &written(cmd('k'), NAMES)));
        assert!(used.act(PRESS, &written(cmd('k'), NAMES)));
        assert_eq!(used.row("home"), (keys.clone(), true));
        assert_eq!(used.row("search"), ("Add".into(), true));
        // Reset on the one that lost them takes them back, and the other has its own again.
        assert!(used.act(RESET, "search"));
        assert_eq!(used.row("search"), (keys, false));
        assert_eq!(used.row("home"), (cmd('t').text(), false));
        assert_eq!(used.file(), json!({}));
    }

    #[test]
    fn what_cannot_be_a_shortcut_is_said_and_asked_for_again() {
        let mut used = Used::new(json!({}));
        used.act(LISTEN, "home");
        let copy = cmd('c').text();
        for (pressed, said) in [
            (written(cmd('c'), NAMES), format!("Copy always has {copy}")),
            (
                "a".into(),
                format!("Hold {HELD} and press a letter, digit or sign"),
            ),
            (
                written(Shortcut::with('1', COMMAND | SHIFT), NAMES),
                "With Shift it has to be a letter".into(),
            ),
        ] {
            assert!(!used.act(PRESS, &pressed));
            assert_eq!(used.row("home").0, said);
        }
        assert_eq!(used.file(), json!({}));
        assert!(used.act(PRESS, &written(cmd('j'), NAMES)));
        // What a command came with it can have, though nothing else could be given it.
        let dot = crate::menus::HIDDEN_FILES_KEYS;
        assert!(used.give("hidden-files", cmd('e')));
        assert!(used.give("hidden-files", dot));
        assert_eq!(used.row("hidden-files"), (dot.text(), false));
    }

    #[test]
    fn a_press_elsewhere_ends_the_asking_but_not_one_begun_by_it() {
        let mut used = Used::new(json!({}));
        used.act(LISTEN, "home");
        used.act(STOP, "home");
        assert_eq!(used.asking, None);
        used.act(LISTEN, "home");
        used.act(LISTEN, "search");
        used.act(STOP, "home");
        assert!(used.asking.is_some(), "search is asked for since");
        used.act(LISTEN, "search");
        assert_eq!(used.asking, None, "a second press ends it");
        used.act(LISTEN, "home");
        used.act(STOP, "");
        assert_eq!(used.asking, None);
    }

    #[test]
    fn two_that_came_with_the_same_keys_both_keep_them() {
        let mut used = Used::new(json!({ "rotate-left": "" }));
        assert!(used.give("rotate-left", cmd('l')));
        assert_eq!(used.file(), json!({}));
        assert_eq!(used.row("rotate-left"), (cmd('l').text(), false));
        let mut bar = menu_bar(STATE);
        let held = used.keys.held(&mut bar);
        let location = place_of("open-location").expect("a command");
        assert_eq!(held.of(location), Some(cmd('l')));
    }
}
