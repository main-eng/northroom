//! The icon menu previews each choice and keeps changing a whole type one level deeper.
use super::{Entry, Menu};
use crate::glyph::Glyph;
use crate::settings::icons::{Change, Choice};
use crate::strings::{self, key, Key};

const PICKS: &[(Glyph, Key)] = &[
    (Glyph::SquaresFour, key::ICON_APPS),
    (Glyph::House, key::ICON_HOME),
    (Glyph::Folder, key::ICON_FOLDER),
    (Glyph::FileText, key::ICON_PAGE),
    (Glyph::ChartLine, key::ICON_CHART),
    (Glyph::CreditCard, key::ICON_CARD),
    (Glyph::Gamepad, key::ICON_GAMES),
    (Glyph::CheckSquare, key::ICON_TASKS),
    (Glyph::FileCode, key::ICON_CODE),
    (Glyph::Image, key::ICON_PHOTO),
    (Glyph::FilmStrip, key::ICON_FILM),
    (Glyph::MusicNote, key::ICON_MUSIC),
];

fn choices(prefix: &str, selected: Option<Glyph>, reset: Key, language: &str) -> Menu {
    let mut entries = vec![
        Entry::item(format!("{prefix}:reset"), strings::text(language, reset))
            .ticked(selected.is_none()),
        Entry::separator(),
    ];
    entries.extend(PICKS.iter().map(|&(icon, label)| {
        Entry::item(
            format!("{prefix}:{}", icon.name()),
            strings::text(language, label),
        )
        .icon(icon)
        .ticked(selected == Some(icon))
    }));
    let mut menu = Menu::new("", entries).wide(170.0);
    menu.max_height = 420.0;
    menu
}

fn default_label(kind: &str, language: &str) -> String {
    match kind {
        "folder" => strings::text(language, key::ICON_ALL_FOLDERS).into(),
        "file" => strings::text(language, key::ICON_NO_EXTENSION).into(),
        _ => strings::format(language, key::ICON_FOR_EXTENSION, &[("extension", kind)]),
    }
}

pub(super) fn entry(choice: &Choice, workspace: bool, language: &str) -> Entry {
    let mut menu = choices("icon", choice.item, key::ICON_USE_DEFAULT, language);
    let title = if workspace {
        key::ICON_WORKSPACE
    } else {
        menu.entries.push(Entry::separator());
        menu.entries.push(Entry::submenu(
            &default_label(&choice.kind, language),
            choices(
                "default-icon",
                choice.default,
                key::ICON_NORTHROOM,
                language,
            ),
        ));
        key::ICON_CHANGE
    };
    Entry::submenu(strings::text(language, title), menu)
        .icon(choice.icon().unwrap_or(Glyph::SquaresFour))
}

pub(super) fn command(id: &str) -> Option<Change> {
    let (scope, name) = id.split_once(':')?;
    let icon = match name {
        "reset" => None,
        _ => Some(PICKS.iter().find(|(glyph, _)| glyph.name() == name)?.0),
    };
    match scope {
        "icon" => Some(Change::Item(icon)),
        "default-icon" => Some(Change::Default(icon)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::menus::Check;
    #[test]
    fn defaults_and_individual_icons_have_separate_commands_and_ticks() {
        let choice = Choice {
            item: Some(Glyph::House),
            default: Some(Glyph::ChartLine),
            kind: ".html".into(),
            shipped: Some(Glyph::SquaresFour),
        };
        let menu = entry(&choice, false, "en").submenu.expect("choices");
        assert_eq!(menu.find("icon:house").expect("home").check, Check::On);
        assert_eq!(
            menu.find("default-icon:chartLine").expect("type").check,
            Check::On
        );
        assert_eq!(menu.find("icon:reset").expect("reset").check, Check::Off);
        assert_eq!(command("icon:reset"), Some(Change::Item(None)));
        assert_eq!(command("default-icon:reset"), Some(Change::Default(None)));
        assert_eq!(command("icon:garbage"), None);
        for &(glyph, _) in PICKS {
            assert_eq!(
                command(&format!("icon:{}", glyph.name())),
                Some(Change::Item(Some(glyph)))
            );
        }
    }
}
