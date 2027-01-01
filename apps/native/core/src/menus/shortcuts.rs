//! The keys of the app's own commands, as the person or their agent set them: the settings file's
//! `keys` (ADR-0014), each command by its name here and the keys that run it.
//!
//! ```json
//! { "keys": { "search": "ctrl+p", "new-session": "ctrl+shift+n", "sidebar": "" } }
//! ```
//!
//! What is left out keeps the keys it comes with, and an empty one has none. Keys given to one
//! command are taken from the one that came with them. Those of the Edit menu can't be: text has
//! them wherever it is. The menus are the one place that knows a command's keys (`menu_bar`), so
//! they are set there, and what shows or hears a shortcut reads it from them.
//!
//! A person sets them in Settings (`page`), an agent in the file.

pub mod page;

use super::{Entry, Menu, Shortcut, COMMAND, CONTROL, FILE_ENTRY, OPTION, SHIFT};
use crate::strings::{self, key};
use crate::Relock;
use serde_json::{Map, Value};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

/// The settings file's key.
pub const KEYS: &str = "keys";

/// The commands whose keys can be set: what the settings file calls each, and the menu entries
/// that run it. One in the File menu is named without what its id starts with (`FILE_ENTRY`).
const COMMANDS: [(&str, &[&str]); 52] = [
    ("search", &["palette"]),
    ("new-session", &[super::START_TERMINAL_ENTRY]),
    ("next-session", &["next-session"]),
    ("home", &["home"]),
    ("back", &["back"]),
    ("forward", &["forward"]),
    ("close-tab", &["close-tab"]),
    ("reopen-closed-tab", &["reopen-closed-tab"]),
    ("sidebar", &["sidebar"]),
    ("widgets", &["widgets"]),
    ("edit-widgets", &["edit-widgets"]),
    ("pin-widget", &[super::PIN_WIDGET, super::REMOVE_WIDGET]),
    ("settings", &["settings"]),
    ("keyboard-shortcuts", &[super::SHORTCUTS_ENTRY]),
    ("zoom-in", &["zoom-in", "zoom-in-plain"]),
    ("zoom-out", &["zoom-out"]),
    ("actual-size", &["actual-size"]),
    ("full-screen", &[super::FULL_SCREEN_ENTRY]),
    ("reload", &["reload"]),
    ("show-source", &["source"]),
    ("find-in-page", &["find-in-page"]),
    ("open-location", &["open-location"]),
    ("open-in-browser", &["open-in-browser"]),
    ("rotate-left", &["turn-left"]),
    ("rotate-right", &["turn-right"]),
    ("hidden-files", &["hidden-files"]),
    ("new-page", &["new-page"]),
    ("new-folder", &["new-folder"]),
    ("import", &["import"]),
    ("open-in-new-tab", &["open-new-tab"]),
    ("rename", &["rename"]),
    ("compress", &["compress"]),
    ("duplicate", &["duplicate"]),
    ("share", &["share"]),
    ("reveal", &["reveal"]),
    ("trash", &["trash"]),
    ("change-folder", &["change-drive"]),
    ("connect-device", &["connect-phone"]),
    ("connect-over-ssh", &["connect-machine"]),
    ("stay-reachable", &[super::STAY]),
    ("check-for-updates", &["updates"]),
    ("minimize", &[super::MINIMIZE_ENTRY]),
    ("quit", &["quit"]),
    ("computer-1", &["show-computer-1"]),
    ("computer-2", &["show-computer-2"]),
    ("computer-3", &["show-computer-3"]),
    ("computer-4", &["show-computer-4"]),
    ("computer-5", &["show-computer-5"]),
    ("computer-6", &["show-computer-6"]),
    ("computer-7", &["show-computer-7"]),
    ("computer-8", &["show-computer-8"]),
    ("computer-9", &["show-computer-9"]),
];

/// The place in `COMMANDS` of what `entry` runs; `None` for an entry whose keys can't be set.
fn command_of(entry: &Entry) -> Option<usize> {
    let id = entry.id.strip_prefix(FILE_ENTRY).unwrap_or(&entry.id);
    COMMANDS
        .iter()
        .position(|(_, entries)| entries.contains(&id))
}

/// What each held key is called in the settings file, the name the app writes first.
const NAMES_ON_A_MAC: [(u32, &[&str]); 4] = [
    (COMMAND, &["cmd", "command"]),
    (CONTROL, &["ctrl", "control"]),
    (OPTION, &["alt", "option", "opt"]),
    (SHIFT, &["shift"]),
];
/// Off a Mac Control is what ⌘ is on one, so `cmd` in a file that came from a Mac is Control.
const NAMES_ELSEWHERE: [(u32, &[&str]); 4] = [
    (COMMAND, &["ctrl", "control", "cmd", "command"]),
    (CONTROL, &["win", "super"]),
    (OPTION, &["alt", "option", "opt"]),
    (SHIFT, &["shift"]),
];

type Names = [(u32, &'static [&'static str]); 4];

const NAMES: &Names = if cfg!(target_os = "macos") {
    &NAMES_ON_A_MAC
} else {
    &NAMES_ELSEWHERE
};

/// The shortcut `text` says: the keys held and then the one pressed, with a plus between. `None`
/// for what no press can be heard as (`keys::shortcut_of` in the shell): a letter, a digit or a
/// sign with Control or ⌘ held. With Shift it has to be a letter, since what Shift makes of a
/// digit or a sign goes by the keyboard.
fn read(text: &str, names: &Names) -> Option<Shortcut> {
    let text = text.trim().to_lowercase();
    // The key comes last, so a plus there is the key.
    let key = text.chars().next_back()?;
    let before = text[..text.len() - key.len_utf8()].trim_end();
    let mut held = 0;
    for name in before.strip_suffix('+')?.split('+') {
        let known = |(_, called): &&(u32, &[&str])| called.contains(&name.trim());
        held |= names.iter().find(known)?.0;
    }
    let heard = held & (COMMAND | CONTROL) != 0 && !key.is_whitespace() && !key.is_control();
    let same_on_every_keyboard = held & SHIFT == 0 || key.is_alphabetic();
    (heard && same_on_every_keyboard).then_some(Shortcut { key, held })
}

/// `shortcut` as `read` reads it.
fn written(shortcut: Shortcut, names: &Names) -> String {
    names
        .iter()
        .filter(|(bit, _)| shortcut.held & bit != 0)
        .map(|(_, called)| format!("{}+", called[0]))
        .chain([shortcut.key.to_string()])
        .collect()
}

fn shortcut_of(entry: &Entry) -> Option<Shortcut> {
    let held = entry.held;
    entry.key.chars().next().map(|key| Shortcut { key, held })
}

/// Does `what` to every entry of `menus` and their submenus.
fn each(menus: &mut [Menu], what: &mut impl FnMut(&mut Entry)) {
    for entry in menus.iter_mut().flat_map(|menu| &mut menu.entries) {
        what(entry);
        if let Some(submenu) = &mut entry.submenu {
            each(std::slice::from_mut(submenu), what);
        }
    }
}

/// Keys in the settings file that were not used, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// No command has that name.
    NoCommand(String),
    /// What is given to `name` is no shortcut.
    NotKeys { name: String, given: String },
    /// Another command has them: one of the Edit menu's by its title, or one named earlier in
    /// the file.
    Taken {
        name: String,
        given: String,
        by: String,
    },
}

impl Refused {
    pub fn say(&self, language: &str) -> String {
        match self {
            Self::NoCommand(name) => {
                strings::format(language, key::SHORTCUTS_NO_COMMAND, &[("name", name)])
            }
            Self::NotKeys { name, given } => {
                let such = Shortcut::command('p');
                strings::format(
                    language,
                    key::SHORTCUTS_NOT_KEYS,
                    &[
                        ("name", name),
                        ("keys", given),
                        ("example", &written(such, NAMES)),
                    ],
                )
            }
            Self::Taken { name, given, by } => strings::format(
                language,
                key::SHORTCUTS_TAKEN,
                &[("name", name), ("keys", given), ("by", by)],
            ),
        }
    }
}

/// The settings file's `keys`, as it says them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Keys(Map<String, Value>);

/// Which keys the menus come with, before any are set.
#[derive(Default)]
struct Shipped {
    /// Those of a command, by its place in `COMMANDS`.
    own: Vec<(usize, Shortcut)>,
    /// Those that can't be set, by what has them.
    fixed: Vec<(String, Shortcut)>,
}

/// The keys the commands have: those they come with, and those given them instead.
pub struct Held {
    shipped: Shipped,
    given: Vec<(usize, Option<Shortcut>)>,
}

impl Held {
    /// The keys of `command`: what it was given, else what it came with and no other was given.
    fn of(&self, command: usize) -> Option<Shortcut> {
        let taken = |keys: &Shortcut| self.given.iter().any(|(_, other)| *other == Some(*keys));
        match self.given.iter().find(|(of, _)| *of == command) {
            Some((_, keys)) => *keys,
            None => self.shipped.of(command).find(|keys| !taken(keys)),
        }
    }

    /// Every command by name with its keys; empty for none.
    pub fn now(&self) -> Map<String, Value> {
        let keys = |command| self.of(command).map(|keys| written(keys, NAMES));
        let named = COMMANDS.iter().enumerate();
        named
            .map(|(command, (name, _))| {
                let keys = keys(command).unwrap_or_default();
                ((*name).to_owned(), Value::String(keys))
            })
            .collect()
    }
}

impl Shipped {
    /// The keys `command` comes with, the ones it shows first.
    fn of(&self, command: usize) -> impl Iterator<Item = Shortcut> + '_ {
        let own = self.own.iter();
        own.filter_map(move |(of, keys)| (*of == command).then_some(*keys))
    }

    fn first(&self, command: usize) -> Option<Shortcut> {
        self.of(command).next()
    }

    fn in_bar(menus: &mut [Menu]) -> Self {
        let mut shipped = Self::default();
        each(menus, &mut |entry| {
            let Some(keys) = shortcut_of(entry) else {
                return;
            };
            match command_of(entry) {
                Some(command) => shipped.own.push((command, keys)),
                None => shipped.fixed.push((entry.title.clone(), keys)),
            }
        });
        shipped
    }
}

impl Keys {
    pub fn read(settings: &Map<String, Value>) -> Self {
        let keys = settings.get(KEYS).and_then(Value::as_object);
        Self(keys.cloned().unwrap_or_default())
    }

    fn follow(&mut self, file: &Path) -> Result<bool, String> {
        let read = Self::read(&crate::settings::file::read(file)?);
        let changed = read != *self;
        *self = read;
        Ok(changed)
    }

    /// The keys to give, by a command's place in `COMMANDS`, and those that can't be. One that is
    /// given what it came with is as if it was not named, so a file that lists them all
    /// (`listed`) still lets a command's keys go to another.
    fn settle(&self, shipped: &Shipped) -> (Vec<(usize, Option<Shortcut>)>, Vec<Refused>) {
        let mut given: Vec<(usize, Option<Shortcut>)> = Vec::new();
        let mut refused = Vec::new();
        for (name, value) in &self.0 {
            let Some(command) = COMMANDS.iter().position(|(known, _)| known == name) else {
                refused.push(Refused::NoCommand(name.clone()));
                continue;
            };
            let said = match value {
                Value::Null => String::new(),
                Value::String(said) => said.clone(),
                other => other.to_string(),
            };
            if said.trim().is_empty() {
                given.push((command, None));
                continue;
            }
            match Self::keys_for(command, &said, shipped, &given) {
                Ok(keys) => given.extend(keys.map(|keys| (command, Some(keys)))),
                Err(why) => refused.push(why),
            }
        }
        (given, refused)
    }

    /// The keys `said` for `command`, after those `given` already; none when it has them anyway.
    fn keys_for(
        command: usize,
        said: &str,
        shipped: &Shipped,
        given: &[(usize, Option<Shortcut>)],
    ) -> Result<Option<Shortcut>, Refused> {
        let name = COMMANDS[command].0.to_owned();
        let given_as = said.trim().to_owned();
        let read = read(said, NAMES);
        let mut own = shipped.of(command);
        // One it came with can be more than is read here (⌘⇧.).
        if own.any(|own| Some(own) == read || written(own, NAMES) == given_as) {
            return Ok(None);
        }
        let Some(keys) = read else {
            return Err(Refused::NotKeys {
                name,
                given: given_as,
            });
        };
        let fixed = shipped.fixed.iter().find(|(_, taken)| *taken == keys);
        let earlier = given.iter().find(|(_, taken)| *taken == Some(keys));
        let by = fixed
            .map(|(title, _)| title.clone())
            .or_else(|| earlier.map(|(other, _)| COMMANDS[*other].0.to_owned()));
        match by {
            Some(by) => Err(Refused::Taken {
                name,
                given: given_as,
                by,
            }),
            None => Ok(Some(keys)),
        }
    }

    /// Gives the commands in `bar`, the whole menu bar, the keys set for them. Returns those that
    /// can't be given.
    pub fn give(&self, bar: &mut [Menu]) -> Vec<Refused> {
        if self.0.is_empty() {
            return Vec::new();
        }
        let (given, refused) = self.settle(&Shipped::in_bar(bar));
        let taken = |keys: Shortcut| given.iter().any(|(_, other)| *other == Some(keys));
        each(bar, &mut |entry| {
            let Some(command) = command_of(entry) else {
                return;
            };
            match given.iter().find(|(of, _)| *of == command) {
                Some((_, keys)) => entry.set_keys(*keys),
                None if shortcut_of(entry).is_some_and(taken) => entry.set_keys(None),
                None => {}
            }
        });
        refused
    }

    /// The keys the commands of `bar` have, as it comes, before any are given (`give`).
    pub fn held(&self, bar: &mut [Menu]) -> Held {
        let shipped = Shipped::in_bar(bar);
        let (given, _) = self.settle(&shipped);
        Held { shipped, given }
    }

    /// These with `keys` for `command`, or none, where the commands have `held` now. One that was
    /// given them before has its own again.
    fn with(&self, held: &Held, command: usize, keys: Option<Shortcut>) -> Self {
        let name = |command: usize| COMMANDS[command].0;
        let mut set = self.0.clone();
        for (other, had) in &held.given {
            if *other != command && had.is_some() && *had == keys {
                set.remove(name(*other));
            }
        }
        // What it comes with is left out, as it is in a file nobody changed.
        let as_it_comes = match keys {
            Some(keys) => held.shipped.of(command).any(|own| own == keys),
            None => held.shipped.first(command).is_none(),
        };
        if as_it_comes {
            set.remove(name(command));
        } else {
            let said = keys.map(|keys| written(keys, NAMES)).unwrap_or_default();
            set.insert(name(command).to_owned(), Value::String(said));
        }
        Self(set)
    }

    /// What the settings file is to say under `KEYS`.
    pub fn said(self) -> Value {
        Value::Object(self.0)
    }
}

/// The keys a press is, as the settings file has them: `key` by its name, with what is `held`.
pub fn pressed(key: &str, held: u32) -> String {
    let names = NAMES.iter().filter(|(bit, _)| held & bit != 0);
    names
        .map(|(_, called)| format!("{}+", called[0]))
        .chain([key.to_owned()])
        .collect()
}

impl Entry {
    fn set_keys(&mut self, keys: Option<Shortcut>) {
        self.key = keys.map(|keys| keys.key.to_string()).unwrap_or_default();
        self.held = keys.map_or(0, |keys| keys.held);
        self.shortcut = keys.map(Shortcut::text).unwrap_or_default();
    }
}

impl Menu {
    /// This menu, which offers some of the menu bar's commands elsewhere, with the keys they have
    /// in `bar` beside those it shows keys for.
    pub(super) fn keyed_as(mut self, bar: &[Menu]) -> Self {
        for entry in self.entries.iter_mut().filter(|one| !one.key.is_empty()) {
            if let Some(same) = bar.iter().find_map(|menu| menu.find(&entry.id)) {
                entry.set_keys(shortcut_of(same));
            }
        }
        self
    }
}

/// The keys as last read from the settings file.
static SET: LazyLock<Mutex<Keys>> = LazyLock::new(Mutex::default);

/// The keys the person set, in use from the app's start and from each change of the file.
pub fn set() -> Keys {
    SET.relock().clone()
}

/// Takes the keys of the settings `file` into use. Whether they changed; a file that does not read
/// changes nothing, and says why.
pub fn load(file: &Path) -> Result<bool, String> {
    SET.relock().follow(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::tests::{separators_are_tidy, STATE};
    use crate::menus::{bar_command, menu_bar, BarState, Desktop, Role};
    use serde_json::json;

    fn keys(said: Value) -> Keys {
        let settings = json!({ KEYS: said });
        Keys::read(settings.as_object().expect("settings"))
    }

    /// The menu bar with the keys `said`, and what was refused.
    fn bar(said: Value) -> (Vec<Menu>, Vec<Refused>) {
        let mut bar = menu_bar(STATE);
        let refused = keys(said).give(&mut bar);
        (bar, refused)
    }

    fn shown(bar: &[Menu], id: &str) -> String {
        let entry = bar.iter().find_map(|menu| menu.find(id)).expect(id);
        entry.shortcut.clone()
    }

    #[test]
    fn what_only_a_mac_does_keeps_its_keys_there_alone() {
        let hides = if cfg!(target_os = "macos") {
            "cmd+alt+h"
        } else {
            "ctrl+alt+h"
        };
        let refused = |desktop| {
            let mut bar = menu_bar(BarState { desktop, ..STATE });
            assert!(bar.iter().all(separators_are_tidy));
            keys(json!({ "home": hides })).give(&mut bar)
        };
        assert_eq!(refused(Desktop::Mac).len(), 1);
        for desktop in [Desktop::Windows, Desktop::Linux] {
            assert_eq!(refused(desktop), []);
        }
    }

    #[test]
    fn a_shortcut_is_read_as_people_write_it_on_each_system() {
        let mac = |text| read(text, &NAMES_ON_A_MAC);
        let elsewhere = |text| read(text, &NAMES_ELSEWHERE);
        for (text, on_a_mac, off) in [
            ("ctrl+p", (CONTROL, 'p'), (COMMAND, 'p')),
            (
                "Cmd + Shift + P",
                (COMMAND | SHIFT, 'p'),
                (COMMAND | SHIFT, 'p'),
            ),
            (
                "cmd+option+1",
                (COMMAND | OPTION, '1'),
                (COMMAND | OPTION, '1'),
            ),
            ("cmd++", (COMMAND, '+'), (COMMAND, '+')),
        ] {
            let same = |(held, key)| Some(Shortcut { key, held });
            assert_eq!(mac(text), same(on_a_mac), "{text}");
            assert_eq!(elsewhere(text), same(off), "{text}");
        }
        assert_eq!(elsewhere("win+j"), Some(Shortcut::with('j', CONTROL)));
        // Nothing a press is heard as: no key held, one that types, one with a name, none pressed,
        // and one that Shift changes by the keyboard.
        for text in [
            "",
            "p",
            "shift+p",
            "alt+p",
            "ctrl+enter",
            "ctrl+",
            "ctrl",
            "hyper+p",
            "ctrl+ ",
            "ctrl+shift+1",
        ] {
            assert_eq!(elsewhere(text), None, "{text}");
        }
        for names in [&NAMES_ON_A_MAC, &NAMES_ELSEWHERE] {
            let keys = Shortcut::with('p', COMMAND | SHIFT | OPTION);
            assert_eq!(read(&written(keys, names), names), Some(keys));
        }
    }

    #[test]
    fn every_command_named_is_one_and_every_one_with_keys_is_named() {
        let every = crate::menus::BarState {
            phones: &[],
            stays: Some(true),
            ..STATE
        };
        for (name, entries) in COMMANDS {
            for id in entries {
                let filed = format!("{FILE_ENTRY}{id}");
                let bar = menu_bar(every);
                let entry = [*id, &filed]
                    .into_iter()
                    .find_map(|id| bar.iter().find_map(|menu| menu.find(id)));
                let runs = entry.is_some_and(|entry| entry.role != Role::None)
                    || crate::menus::computers::chosen_by_keys(id).is_some()
                    || bar_command(id).is_some()
                    || bar_command(&filed).is_some();
                assert!(runs, "{name} runs nothing");
            }
            let named = COMMANDS.iter().filter(|(other, _)| *other == name).count();
            assert_eq!(named, 1, "{name}");
        }
        // What can't be set is the system's own: the Edit menu's, and a Mac's to hide the app.
        let shipped = Shipped::in_bar(&mut menu_bar(STATE));
        let fixed: Vec<&str> = shipped.fixed.iter().map(|(by, _)| by.as_str()).collect();
        assert_eq!(
            fixed,
            [
                "Hide Northroom",
                "Hide Others",
                "Undo",
                "Redo",
                "Cut",
                "Copy",
                "Paste",
                "Paste and Match Style",
                "Select All"
            ]
        );
    }

    /// People and agents read the names in one place (`northroom_bridge::guide`).
    #[test]
    fn the_guide_to_the_settings_names_every_command_and_no_other() {
        let guide = northroom_bridge::guide::SETTINGS;
        let (_, after) = guide.split_once("The commands:").expect("the commands");
        let (table, _) = after.split_once("## Appearance").expect("their end");
        let told: Vec<&str> = table.split('`').skip(1).step_by(2).collect();
        let is_told = |name: &str| told.contains(&name) || name.starts_with("computer-");
        assert!(COMMANDS.iter().all(|(name, _)| is_told(name)));
        for name in told {
            assert!(COMMANDS.iter().any(|(known, _)| *known == name), "{name}");
        }
        for size in crate::window::text_size::SIZES {
            assert!(guide.contains(&size.to_string()), "{size}");
        }
    }

    #[test]
    fn keys_go_to_the_command_they_are_set_for_and_leave_the_one_that_came_with_them() {
        let (bar, refused) = bar(json!({
            "search": "cmd+n", "sidebar": "", "zoom-in": "cmd+j", "trash": "cmd+e",
        }));
        assert_eq!(refused, []);
        assert_eq!(shown(&bar, "palette"), Shortcut::command('n').text());
        assert_eq!(shown(&bar, "start-terminal"), "", "⌘N is search's now");
        assert_eq!(shown(&bar, "sidebar"), "", "set to none");
        assert_eq!(shown(&bar, "file:trash"), Shortcut::command('e').text());
        for both in ["zoom-in", "zoom-in-plain"] {
            assert_eq!(shown(&bar, both), Shortcut::command('j').text());
        }
        assert_eq!(shown(&bar, "home"), Shortcut::command('t').text());
    }

    #[test]
    fn a_file_that_lists_every_command_changes_nothing_and_can_be_edited() {
        let shipped = menu_bar(STATE);
        let listed = Keys::default().held(&mut shipped.clone()).now();
        assert_eq!(listed.len(), COMMANDS.len());
        assert_eq!(listed["search"], written(crate::menus::SEARCH_KEYS, NAMES));
        assert_eq!(listed["rename"], "");
        let (same, refused) = bar(Value::Object(listed.clone()));
        // An empty one that had none has none, and the rest is as it came.
        assert_eq!((same, refused), (shipped, vec![]));

        let mut edited = listed;
        edited["home"] = json!("cmd+k");
        let (bar, refused) = bar(Value::Object(edited));
        assert_eq!(refused, []);
        assert_eq!(shown(&bar, "home"), Shortcut::command('k').text());
        assert_eq!(shown(&bar, "palette"), "", "⌘K was only what it came with");
    }

    #[test]
    fn what_the_commands_have_is_told_also_of_one_no_menu_offers_now() {
        let given = keys(json!({ "pin-widget": "cmd+e", "home": "cmd+k", "search": "cmd+c" }));
        let mut bar = menu_bar(STATE);
        assert!(bar
            .iter()
            .all(|menu| menu.find(crate::menus::PIN_WIDGET).is_none()));
        let now = given.held(&mut bar).now();
        assert_eq!(now["pin-widget"], written(Shortcut::command('e'), NAMES));
        assert_eq!(now["home"], written(Shortcut::command('k'), NAMES));
        assert_eq!(now["search"], "", "⌘K is home's, and ⌘C can't be given");
        assert_eq!(now["back"], written(Shortcut::command('['), NAMES));
        assert_eq!(
            pressed("p", COMMAND | SHIFT),
            written(Shortcut::with('p', COMMAND | SHIFT), NAMES)
        );
    }

    #[test]
    fn what_cannot_be_used_is_said_and_leaves_the_rest() {
        let (bar, refused) = bar(json!({
            "serch": "cmd+p",
            "search": "cmd+c",
            "home": "cmd+j",
            "settings": "cmd+j",
            "reload": "f5",
            "back": 7,
        }));
        assert_eq!(shown(&bar, "home"), Shortcut::command('j').text());
        for (id, kept) in [
            ("palette", 'k'),
            ("settings", ','),
            ("reload", 'r'),
            ("back", '['),
        ] {
            assert_eq!(shown(&bar, id), Shortcut::command(kept).text(), "{id}");
        }
        let said: Vec<String> = refused.iter().map(|one| one.say("en")).collect();
        let such = written(Shortcut::command('p'), NAMES);
        assert_eq!(
            said,
            [
                "There is no command “serch”.".to_owned(),
                "“search” can’t have cmd+c: Copy has it.".to_owned(),
                "“settings” can’t have cmd+j: home has it.".to_owned(),
                format!("“reload” can’t have f5. Write keys like {such}: a letter, digit or sign, and with Shift only a letter."),
                format!("“back” can’t have 7. Write keys like {such}: a letter, digit or sign, and with Shift only a letter."),
            ]
        );
    }

    #[test]
    fn a_menu_elsewhere_shows_the_keys_the_menu_bar_has() {
        let (bar, _) = bar(json!({ "reopen-closed-tab": "cmd+j", "close-tab": "cmd+u" }));
        let desktop = crate::menus::Desktop::Mac;
        let tab = crate::menus::tab_menu(true, true, None, desktop, "en").keyed_as(&bar);
        let keys: Vec<&str> = tab
            .entries
            .iter()
            .map(|one| one.shortcut.as_str())
            .collect();
        assert_eq!(keys, ["", &Shortcut::command('j').text()]);
    }

    #[test]
    fn the_file_is_followed_and_a_broken_one_changes_nothing() {
        let folder = tempfile::tempdir().expect("folder");
        let file = folder.path().join(crate::settings::file::NAME);
        let write = |text: &str| std::fs::write(&file, text).expect("written");
        let mut set = Keys::default();
        assert_eq!(set.follow(&file), Ok(false), "no file yet");
        write(r#"{ "keys": { "search": "ctrl+j" } }"#);
        assert_eq!(set.follow(&file), Ok(true));
        assert_eq!(set.follow(&file), Ok(false));
        write(r#"{ "keys": { "#);
        assert!(set.follow(&file).is_err());
        assert_eq!(set, keys(json!({ "search": "ctrl+j" })));
        write("{}");
        assert_eq!(set.follow(&file), Ok(true));
        assert_eq!(set, Keys::default());
    }
}
