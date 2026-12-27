//! The menu a right click on text opens: what the menu bar's Edit menu does, beside the text it
//! does it to. A command the text can never take is left out, and one it can't take now is
//! greyed: words that are only read offer no Cut or Paste.

use super::{key, strings, Entry, Menu, Role};
use crate::strings::Key;

/// The entries that open the link the menu was opened on, as a press on it does, and copy its
/// address.
pub const OPEN_LINK_ENTRY: &str = "open-link";
pub const COPY_LINK_ENTRY: &str = "copy-link";
/// The entry that copies the picture the menu was opened on, to paste as a picture.
pub const COPY_IMAGE_ENTRY: &str = "copy-image";

/// What a text takes besides being copied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Takes {
    /// Nothing: it is only read.
    #[default]
    Nothing,
    /// What is pasted, and nothing is cut from it: a terminal, or a table's cells.
    Pasted,
    /// What is typed: a field's words.
    Typed,
}

/// What the system does with selected words, each in a panel of its own beside them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Send {
    LookUp,
    Translate,
    Share,
}

impl Send {
    const ALL: [Self; 3] = [Self::LookUp, Self::Translate, Self::Share];

    /// The entry's id, in a text's menu and in the menu bar's Edit menu.
    pub fn id(self) -> &'static str {
        match self {
            Self::LookUp => "look-up",
            Self::Translate => "translate",
            Self::Share => "share-words",
        }
    }

    pub fn of(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|send| send.id() == id)
    }

    fn title(self) -> Key {
        match self {
            Self::LookUp => key::MENU_LOOK_UP,
            Self::Translate => key::MENU_TRANSLATE,
            Self::Share => key::MENU_SHARE,
        }
    }
}

/// Which of them this computer's system has.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sends {
    pub looks_up: bool,
    pub translates: bool,
    pub shares: bool,
}

impl Sends {
    fn has(self, send: Send) -> bool {
        match send {
            Send::LookUp => self.looks_up,
            Send::Translate => self.translates,
            Send::Share => self.shares,
        }
    }

    /// Their entries after a line, for the end of a menu; none where the system has none.
    pub fn entries(self, language: &str) -> Vec<Entry> {
        let mut entries: Vec<Entry> = Send::ALL
            .into_iter()
            .filter(|send| self.has(*send))
            .map(|send| Entry::item(send.id(), strings::text(language, send.title())))
            .collect();
        if !entries.is_empty() {
            entries.insert(0, Entry::separator());
        }
        entries
    }
}

/// The text a right click is on, as far as its menu goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Text {
    /// Some of it is selected.
    pub selected: bool,
    pub takes: Takes,
    /// The clipboard holds something to paste.
    pub pastes: bool,
    /// All of it can be selected at once.
    pub all: bool,
    /// The pointer is on a link that has an address.
    pub link: bool,
    /// The pointer is on a picture among the words, and it can be copied as one.
    pub picture: bool,
    /// What the system does with what is selected.
    pub sends: Sends,
}

/// The entries for `text`, for a menu that goes on with more of its own (a page's table).
pub fn entries(text: Text, language: &str) -> Vec<Entry> {
    let say = |key| strings::text(language, key);
    let mut entries = Vec::new();
    if text.link {
        entries.push(Entry::item(OPEN_LINK_ENTRY, say(key::MENU_OPEN_LINK)));
        entries.push(Entry::item(COPY_LINK_ENTRY, say(key::MENU_COPY_LINK)));
        entries.push(Entry::separator());
    }
    if text.picture {
        entries.push(copy_image(language));
        entries.push(Entry::separator());
    }
    if text.takes == Takes::Typed {
        entries.push(Entry::system(Role::Cut, say(key::MENU_CUT)).enabled(text.selected));
    }
    entries.push(Entry::system(Role::Copy, say(key::MENU_COPY)).enabled(text.selected));
    if text.takes != Takes::Nothing {
        entries.push(Entry::system(Role::Paste, say(key::MENU_PASTE)).enabled(text.pastes));
    }
    if text.all {
        entries.push(Entry::separator());
        entries.push(Entry::system(Role::SelectAll, say(key::MENU_SELECT_ALL)));
    }
    // A picture has no words to look up, whatever is selected with it.
    if text.selected && !text.picture {
        entries.extend(text.sends.entries(language));
    }
    entries
}

fn copy_image(language: &str) -> Entry {
    Entry::item(
        COPY_IMAGE_ENTRY,
        strings::text(language, key::MENU_COPY_IMAGE),
    )
}

/// The menu for a picture that stands alone, with no words to take.
pub fn picture_menu(language: &str) -> Menu {
    Menu::new("", vec![copy_image(language)])
}

/// The menu for `text`.
pub fn menu(text: Text, language: &str) -> Menu {
    Menu::new("", entries(text, language))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::Kind;

    /// The menu's rows by title, a greyed one in brackets.
    fn rows(text: Text) -> Vec<String> {
        let row = |entry: &Entry| match (entry.kind, entry.enabled) {
            (Kind::Separator, _) => "-".to_owned(),
            (_, true) => entry.title.clone(),
            (_, false) => format!("({})", entry.title),
        };
        menu(text, "en").entries.iter().map(row).collect()
    }

    #[test]
    fn words_that_are_only_read_offer_copy_and_nothing_that_changes_them() {
        let read = Text {
            selected: true,
            pastes: true,
            all: true,
            ..Text::default()
        };
        assert_eq!(rows(read), ["Copy", "-", "Select All"]);
        let nothing_selected = Text {
            selected: false,
            ..read
        };
        assert_eq!(rows(nothing_selected), ["(Copy)", "-", "Select All"]);
        let on_a_link = Text { link: true, ..read };
        assert_eq!(
            rows(on_a_link),
            ["Open Link", "Copy Link", "-", "Copy", "-", "Select All"]
        );
    }

    #[test]
    fn selected_words_are_offered_what_the_system_does_with_them() {
        let mac = Text {
            selected: true,
            sends: Sends {
                looks_up: true,
                translates: true,
                shares: true,
            },
            ..Text::default()
        };
        assert_eq!(rows(mac), ["Copy", "-", "Look Up", "Translate", "Share…"]);
        let windows = Text {
            sends: Sends {
                shares: true,
                ..Sends::default()
            },
            ..mac
        };
        assert_eq!(rows(windows), ["Copy", "-", "Share…"]);
        let nothing_selected = Text {
            selected: false,
            ..mac
        };
        assert_eq!(rows(nothing_selected), ["(Copy)"]);
        for send in Send::ALL {
            assert_eq!(Send::of(send.id()), Some(send));
        }
    }

    #[test]
    fn a_picture_among_words_is_copied_as_a_picture_or_with_them() {
        let picture = Text {
            selected: true,
            picture: true,
            sends: Sends {
                looks_up: true,
                translates: true,
                shares: true,
            },
            ..Text::default()
        };
        assert_eq!(rows(picture), ["Copy Image", "-", "Copy"]);
    }

    #[test]
    fn a_field_offers_what_it_can_take_now_and_greys_the_rest() {
        let typed = Text {
            takes: Takes::Typed,
            pastes: true,
            all: true,
            ..Text::default()
        };
        assert_eq!(rows(typed), ["(Cut)", "(Copy)", "Paste", "-", "Select All"]);
        let selected = Text {
            selected: true,
            pastes: false,
            ..typed
        };
        assert_eq!(
            rows(selected),
            ["Cut", "Copy", "(Paste)", "-", "Select All"]
        );
    }

    #[test]
    fn a_terminal_and_a_table_paste_and_never_cut() {
        let cells = Text {
            selected: true,
            takes: Takes::Pasted,
            pastes: true,
            ..Text::default()
        };
        assert_eq!(rows(cells), ["Copy", "Paste"]);
    }
}
