//! Commands on a pinned page follow its file even if the neighbours change.

use super::{key, strings, Entry, Glyph, Menu, WidgetAction};
use crate::columns::{Arrangement, Columns};
use crate::window::widgets::Background;

const OPEN: &str = "open";
const REMOVE: &str = "remove";
const EDIT: &str = "edit";
/// Followed by the background's name (`Background::NAMED`).
const STANDS_ON: &str = "on-";

/// Whether Home shows a widget of `file`.
fn shown(columns: &Columns, file: &str) -> bool {
    columns.widgets_show() && columns.widgets().iter().any(|page| page.id == file)
}

pub(super) fn menu(columns: &Columns, file: &str, language: &str) -> Menu {
    if !shown(columns, file) {
        return Menu::new("", vec![]);
    }
    let item = |command: &str, words| {
        Entry::item(format!("{command}:{file}"), strings::text(language, words))
    };
    let mut entries = vec![item(OPEN, key::MENU_OPEN_IN_NEW_TAB).icon(Glyph::ArrowSquareOut)];
    if !columns.widgets_edited() {
        entries.push(item(EDIT, key::MENU_EDIT_WIDGETS).icon(Glyph::SquaresFour));
    }
    entries.push(backgrounds(columns, file, language));
    entries.push(Entry::separator());
    entries.push(item(REMOVE, key::MENU_REMOVE_WIDGET).icon(Glyph::Close));
    Menu::new("", entries)
}

/// What the widget stands on. One of the person's own has no tick: an agent wrote it, or the
/// person did, and any other can be chosen in its place.
fn backgrounds(columns: &Columns, file: &str, language: &str) -> Entry {
    let mut pins = columns.widgets().iter();
    let now = pins
        .find(|page| page.id == file)
        .map(|page| &page.background);
    let entries = Background::NAMED.into_iter().map(|(name, background)| {
        let words = match background {
            Background::Glass => key::MENU_WIDGET_GLASS,
            Background::Solid => key::MENU_WIDGET_SOLID,
            Background::Clear => key::MENU_WIDGET_CLEAR,
            Background::Theme | Background::Own(_) => key::MENU_WIDGET_THEME,
        };
        Entry::item(
            format!("{STANDS_ON}{name}:{file}"),
            strings::text(language, words),
        )
        .ticked(now == Some(&background))
    });
    let title = strings::text(language, key::MENU_WIDGET_BACKGROUND);
    Entry::submenu(title, Menu::new(title, entries.collect())).icon(Glyph::Image)
}

/// A stale menu cannot open a file that is no longer pinned in this space.
pub(super) fn choose(columns: &mut Columns, entry: &str) -> Option<()> {
    let (command, file) = entry.split_once(':')?;
    if !shown(columns, file) {
        return None;
    }
    match command {
        OPEN => columns.show_in_tab(file),
        REMOVE => columns.change_widget(file, WidgetAction::Remove),
        EDIT => columns.edit_widgets(true),
        _ => {
            let name = command.strip_prefix(STANDS_ON)?;
            let mut named = Background::NAMED.into_iter();
            let (_, background) = named.find(|(called, _)| *called == name)?;
            columns.arrange_widgets(Arrangement {
                backgrounds: vec![(file.to_owned(), background)],
                ..Arrangement::default()
            });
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
        assert!(menu(&columns, &first, "en").find(&command(OPEN)).is_some());
        assert!(choose(&mut columns, &command("huge")).is_none());
        choose(&mut columns, &command("on-none")).unwrap();
        assert_eq!(columns.widgets()[0].background, Background::Clear);
        assert_eq!(columns.widgets()[1].background, Background::Theme);
        assert!(choose(&mut columns, &command("on-fire")).is_none());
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
