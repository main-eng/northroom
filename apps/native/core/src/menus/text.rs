//! The menu a right click on text opens: what the menu bar's Edit menu does, beside the text it
//! does it to. A command the text can never take is left out, and one it can't take now is
//! greyed: words that are only read offer no Cut or Paste.

use super::{key, strings, Entry, Menu, Role};

/// The entry that copies the address of the link the menu was opened on.
pub const COPY_LINK_ENTRY: &str = "copy-link";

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
}

/// The entries for `text`, for a menu that goes on with more of its own (a page's table).
pub fn entries(text: Text, language: &str) -> Vec<Entry> {
    let say = |key| strings::text(language, key);
    let mut entries = Vec::new();
    if text.link {
        entries.push(Entry::item(COPY_LINK_ENTRY, say(key::MENU_COPY_LINK)));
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
    entries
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
            ["Copy Link", "-", "Copy", "-", "Select All"]
        );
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
