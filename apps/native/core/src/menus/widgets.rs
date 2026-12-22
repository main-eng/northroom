//! Commands on a pinned page follow its file even if the neighbours change.

use super::{key, strings, Entry, Glyph, Menu, WidgetAction};
use crate::columns::Columns;
use crate::window::widgets::Side;

const OPEN: &str = "open";
const UP: &str = "up";
const DOWN: &str = "down";
const LEFT: &str = "left";
const RIGHT: &str = "right";
const REMOVE: &str = "remove";

fn position(columns: &Columns, file: &str) -> Option<(usize, Side)> {
    let side = columns.widget_size()?.side;
    let at = columns.widgets().iter().position(|page| page.id == file)?;
    Some((at, side))
}

pub(super) fn menu(columns: &Columns, file: &str, language: &str) -> Menu {
    let Some((at, side)) = position(columns, file) else {
        return Menu::new("", vec![]);
    };
    let item = |command: &str, words, icon| {
        Entry::item(format!("{command}:{file}"), strings::text(language, words)).icon(icon)
    };
    let mut entries = vec![
        item(OPEN, key::MENU_OPEN_IN_NEW_TAB, Glyph::ArrowSquareOut),
        Entry::separator(),
    ];
    if at > 0 {
        entries.push(item(UP, key::WIDGET_MOVE_UP, Glyph::ArrowUp));
    }
    if at + 1 < columns.widgets().len() {
        entries.push(item(DOWN, key::WIDGET_MOVE_DOWN, Glyph::ArrowDown));
    }
    entries.push(match side {
        Side::Right => item(LEFT, key::WIDGET_MOVE_LEFT, Glyph::ArrowLeft),
        Side::Left => item(RIGHT, key::WIDGET_MOVE_RIGHT, Glyph::ArrowRight),
    });
    entries.push(Entry::separator());
    entries.push(item(REMOVE, key::MENU_REMOVE_WIDGET, Glyph::Close));
    Menu::new("", entries)
}

/// A stale menu cannot open a file that is no longer pinned in this space.
pub(super) fn choose(columns: &mut Columns, entry: &str) -> Option<()> {
    let (command, file) = entry.split_once(':')?;
    let (at, side) = position(columns, file)?;
    match command {
        OPEN => columns.show_in_tab(file),
        UP if at > 0 => columns.move_widget(file, at - 1, side),
        DOWN if at + 1 < columns.widgets().len() => columns.move_widget(file, at + 1, side),
        LEFT => columns.move_widget(file, at, Side::Left),
        RIGHT => columns.move_widget(file, at, Side::Right),
        REMOVE => columns.change_widget(file, WidgetAction::Remove),
        _ => return None,
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::workspace::Workspace;

    #[test]
    fn commands_follow_the_widget_and_expire_when_it_leaves_the_stack() {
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
        let top = menu(&columns, &first, "en");
        assert!(top.find(&command(UP)).is_none());
        assert!(top.find(&command(DOWN)).is_some());
        choose(&mut columns, &command(DOWN)).unwrap();
        choose(&mut columns, &command(LEFT)).unwrap();
        assert_eq!(columns.widgets()[1].id, first);
        let bottom = menu(&columns, &first, "en");
        assert!(bottom.find(&command(RIGHT)).is_some());
        assert!(bottom.find(&command(UP)).is_some());
        assert!(bottom.find(&command(DOWN)).is_none());
        choose(&mut columns, &command(UP)).unwrap();
        choose(&mut columns, &command(RIGHT)).unwrap();
        assert_eq!(columns.widgets()[0].id, first);
        assert_eq!(columns.widget_size().unwrap().side, Side::Right);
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
