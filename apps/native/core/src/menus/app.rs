//! The app's menu, at the sidebar's foot (`window::foot`): what the menu bar offers, in the window. A Mac draws a
//! menu bar over the window and the others draw none, so this is the one way that is in sight on
//! each to the app's settings and to the commands of its File, View and Help menus.

use super::{Entry, Kind, Menu, MenuRole, Role};

/// What its button is called.
pub const MENU: &str = "Menu";

/// The entries of the app's own menu that stand last here, as they do in a browser's.
const LAST: [&str; 2] = ["updates", "quit"];

/// The menu, of what `bar` offers: the settings and the rest of the app's own first, then the File,
/// View and Help menus. The Edit menu's are left out, which every text offers by itself, and the
/// Window menu's, which are the window's own buttons. So is what only a Mac does.
pub fn menu(bar: Vec<Menu>) -> Menu {
    let (mut own, mut menus, mut last) = (Vec::new(), Vec::new(), Vec::new());
    for menu in bar {
        match menu.role {
            MenuRole::App => (last, own) = parted(menu),
            MenuRole::Edit | MenuRole::Window => {}
            MenuRole::None | MenuRole::Help => {
                let title = menu.title.clone();
                menus.push(Entry::submenu(&title, shown(menu)));
            }
        }
    }
    let groups = [own, menus, last];
    let entries = groups.join(&Entry::separator());
    Menu::new("", entries).wide(220.0)
}

/// The app's own menu, in what stands last here (`LAST`) and the rest.
fn parted(menu: Menu) -> (Vec<Entry>, Vec<Entry>) {
    let items = menu.entries.into_iter();
    items
        .filter(|entry| entry.kind == Kind::Item && entry.role == Role::None && !entry.hidden)
        .partition(|entry| LAST.contains(&entry.id.as_str()))
}

/// `menu` with only what shows in it, and no separator that then parts nothing.
fn shown(menu: Menu) -> Menu {
    let mut entries: Vec<Entry> = Vec::with_capacity(menu.entries.len());
    for entry in menu.entries.into_iter().filter(|entry| !entry.hidden) {
        let parts = entry.kind == Kind::Separator;
        let after = entries.last().map(|before| before.kind);
        if !parts || after.is_some_and(|before| before != Kind::Separator) {
            entries.push(entry);
        }
    }
    entries.pop_if(|last| last.kind == Kind::Separator);
    Menu { entries, ..menu }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::tests::{separators_are_tidy, titles, STATE};
    use crate::menus::{bar_command, menu_bar, BarCommand, BarState};

    #[test]
    fn the_settings_are_first_and_every_menu_with_something_of_its_own_is_under_them() {
        let menu = menu(menu_bar(BarState {
            stays: Some(true),
            ..STATE
        }));
        assert_eq!(
            titles(&menu),
            [
                "Settings…",
                "Keyboard Shortcuts…",
                "Change Folder…",
                "Connect Device…",
                "Connect Over SSH…",
                "Stay Reachable When Closed",
                "-",
                "File",
                "View",
                "Help",
                "-",
                "Check for Updates…",
                "Quit Northroom",
            ]
        );
        assert_eq!(
            bar_command(&menu.entries[0].id),
            Some(BarCommand::ShowSettings)
        );
        assert!(separators_are_tidy(&menu));
        // Nothing here is one that shows and does nothing.
        let view = menu.find("sidebar").is_some();
        assert!(
            view && menu.find("home").is_none(),
            "what is hidden stays so"
        );
        let mut every = menu.entries.iter().chain(
            menu.entries
                .iter()
                .filter_map(|entry| entry.submenu.as_ref())
                .flat_map(|submenu| &submenu.entries),
        );
        assert!(every.all(|entry| matches!(entry.role, Role::None | Role::FullScreen)));
    }
}
