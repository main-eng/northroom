//! Commands on a pinned page follow its file even if the neighbours change.

use super::{key, strings, Entry, Glyph, Menu, WidgetAction};
use crate::columns::Columns;
use crate::window::widgets::Size;

const OPEN: &str = "open";
const EARLIER: &str = "earlier";
const LATER: &str = "later";
const REMOVE: &str = "remove";
const EDIT: &str = "edit";

/// Each size's command and its words.
const SIZES: [(Size, &str, strings::Key); 3] = [
    (Size::Small, "small", key::WIDGET_SMALL),
    (Size::Medium, "medium", key::WIDGET_MEDIUM),
    (Size::Large, "large", key::WIDGET_LARGE),
];

/// The place and size of a widget Home shows.
fn position(columns: &Columns, file: &str) -> Option<(usize, Size)> {
    let mut pages = columns.widgets().iter().enumerate();
    let (at, page) = pages.find(|(_, page)| page.id == file)?;
    columns.widgets_show().then_some((at, page.size))
}

pub(super) fn menu(columns: &Columns, file: &str, language: &str) -> Menu {
    let Some((at, size)) = position(columns, file) else {
        return Menu::new("", vec![]);
    };
    let item = |command: &str, words| {
        Entry::item(format!("{command}:{file}"), strings::text(language, words))
    };
    let mut entries = vec![
        item(OPEN, key::MENU_OPEN_IN_NEW_TAB).icon(Glyph::ArrowSquareOut),
        Entry::separator(),
    ];
    entries.extend(SIZES.map(|(each, command, words)| item(command, words).ticked(each == size)));
    entries.push(Entry::separator());
    if at > 0 {
        entries.push(item(EARLIER, key::WIDGET_MOVE_EARLIER).icon(Glyph::ArrowLeft));
    }
    if at + 1 < columns.widgets().len() {
        entries.push(item(LATER, key::WIDGET_MOVE_LATER).icon(Glyph::ArrowRight));
    }
    if columns.widgets().len() > 1 {
        entries.push(Entry::separator());
    }
    entries.push(item(REMOVE, key::MENU_REMOVE_WIDGET).icon(Glyph::Close));
    if !columns.widgets_edited() {
        entries.push(item(EDIT, key::MENU_EDIT_WIDGETS).icon(Glyph::SquaresFour));
    }
    Menu::new("", entries)
}

/// A stale menu cannot open a file that is no longer pinned in this space.
pub(super) fn choose(columns: &mut Columns, entry: &str) -> Option<()> {
    let (command, file) = entry.split_once(':')?;
    let (at, _) = position(columns, file)?;
    match command {
        OPEN => columns.show_in_tab(file),
        EARLIER if at > 0 => columns.move_widget(file, at - 1),
        LATER if at + 1 < columns.widgets().len() => columns.move_widget(file, at + 1),
        REMOVE => columns.change_widget(file, WidgetAction::Remove),
        EDIT => columns.edit_widgets(true),
        _ => {
            let (size, ..) = SIZES.into_iter().find(|(_, name, _)| *name == command)?;
            columns.size_widget(file, size);
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Workspace;

    #[test]
    fn commands_follow_the_widget_and_expire_when_it_leaves_home() {
        let root = tempfile::tempdir().unwrap();
        let metadata = tempfile::tempdir().unwrap();
        let mut drive = Workspace::open(root.path(), metadata.path()).unwrap();
        let [first, last] = ["timer.html", "clock.html"].map(|name| {
            let path = drive.root().join(name);
            std::fs::write(&path, "hello").unwrap();
            drive.id_at(&path).unwrap()
        });
        let mut columns = Columns::open(drive).unwrap();
        columns.change_widget(&first, WidgetAction::Pin);
        columns.change_widget(&last, WidgetAction::Pin);
        let command = |name: &str| format!("{name}:{first}");
        let first_menu = menu(&columns, &first, "en");
        assert!(first_menu.find(&command(EARLIER)).is_none());
        assert!(first_menu.find(&command(LATER)).is_some());
        choose(&mut columns, &command(LATER)).unwrap();
        choose(&mut columns, &command("small")).unwrap();
        assert_eq!(columns.widgets()[1].id, first);
        assert_eq!(columns.widgets()[1].size, Size::Small);
        assert_eq!(columns.widgets()[0].size, Size::Medium);
        let last_menu = menu(&columns, &first, "en");
        assert!(last_menu.find(&command(EARLIER)).is_some());
        assert!(last_menu.find(&command(LATER)).is_none());
        choose(&mut columns, &command(EARLIER)).unwrap();
        assert_eq!(columns.widgets()[0].id, first);
        assert!(choose(&mut columns, &command("huge")).is_none());
        choose(&mut columns, &command(EDIT)).unwrap();
        assert!(columns.widgets_edited());
        assert!(menu(&columns, &first, "en").find(&command(EDIT)).is_none());
        columns.edit_widgets(false);
        choose(&mut columns, &command(OPEN)).unwrap();
        // From a file's tab, moving them by hand begins on Home, with them in sight.
        columns.toggle_widgets();
        columns.edit_widgets(true);
        assert!(columns.opened().is_none() && columns.widgets_show());
        // Hidden, they are not being moved.
        columns.toggle_widgets();
        assert!(!columns.widgets_edited());
        columns.toggle_widgets();
        choose(&mut columns, &command(OPEN)).unwrap();
        choose(&mut columns, &command(REMOVE)).unwrap();
        assert_eq!(columns.widgets()[0].id, last);
        assert_eq!(columns.opened().unwrap().id, first);
        assert!(choose(&mut columns, &command(OPEN)).is_none());
        columns.toggle_widgets();
        assert!(choose(&mut columns, &format!("{REMOVE}:{last}")).is_none());
        assert_eq!(columns.widgets().len(), 1);
    }
}
