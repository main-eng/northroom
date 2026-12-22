//! Personal icon choices, grouped by workspace in settings.json. Only explicit choices are
//! saved. Unset rows inherit the latest defaults, including the usual thumbnail for media.

use super::file;
use crate::glyph::Glyph;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Change {
    Item(Option<Glyph>),
    Default(Option<Glyph>),
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Choice {
    pub item: Option<Glyph>,
    pub default: Option<Glyph>,
    pub kind: String,
    pub shipped: Option<Glyph>,
}

impl Choice {
    pub fn icon(&self) -> Option<Glyph> {
        self.item.or(self.default).or(self.shipped)
    }
}

/// The product defaults, kept out of the person's settings file.
fn shipped(path: &Path, folder: bool) -> Option<Glyph> {
    let name = path.file_name()?.to_str()?;
    (!folder && name.eq_ignore_ascii_case("Apps.html")).then_some(Glyph::SquaresFour)
}

fn kind(path: &Path, folder: bool) -> String {
    if folder {
        return "folder".into();
    }
    match path.extension().and_then(|ext| ext.to_str()) {
        None | Some("") => "file".into(),
        Some(ext) => format!(".{}", ext.to_ascii_lowercase()),
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Icons {
    items: BTreeMap<PathBuf, String>,
    defaults: BTreeMap<String, String>,
    #[serde(flatten)]
    extra: BTreeMap<String, serde_json::Value>,
}

type Drives = BTreeMap<PathBuf, serde_json::Value>;

fn drives(settings: &Path) -> Result<Drives, String> {
    let value = file::read(settings)?.remove(file::ICONS);
    value
        .map(serde_json::from_value)
        .transpose()
        .map(Option::unwrap_or_default)
        .map_err(|error| error.to_string())
}

fn here(drives: &Drives, root: &Path) -> Result<Icons, String> {
    drives
        .get(root)
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map(Option::unwrap_or_default)
        .map_err(|error| error.to_string())
}

impl Icons {
    pub fn read(settings: &Path, root: &Path) -> Result<Self, String> {
        here(&drives(settings)?, root)
    }

    pub fn choice(&self, relative: &Path, folder: bool) -> Choice {
        let kind = kind(relative, folder);
        Choice {
            item: self.items.get(relative).and_then(|name| Glyph::named(name)),
            default: self.defaults.get(&kind).and_then(|name| Glyph::named(name)),
            kind,
            shipped: shipped(relative, folder),
        }
    }

    /// The icon chosen for every folder without one of its own.
    pub fn for_all_folders(&self) -> Option<Glyph> {
        self.defaults
            .get("folder")
            .and_then(|name| Glyph::named(name))
    }

    pub fn icon(&self, relative: &Path, folder: bool) -> Option<Glyph> {
        if self.items.is_empty() && self.defaults.is_empty() {
            return shipped(relative, folder);
        }
        self.choice(relative, folder).icon()
    }

    /// Re-read before merging so changes to other keys or drives survive. A failed write
    /// leaves the displayed choice intact.
    fn edit(
        &mut self,
        settings: &Path,
        root: &Path,
        change: impl FnOnce(&mut Self),
    ) -> Result<(), String> {
        let mut all = drives(settings)?;
        let mut next = here(&all, root)?;
        change(&mut next);
        if next == Self::default() {
            all.remove(root);
        } else {
            all.insert(
                root.to_owned(),
                serde_json::to_value(&next).map_err(|e| e.to_string())?,
            );
        }
        file::write(
            settings,
            file::ICONS,
            serde_json::to_value(all).map_err(|e| e.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        *self = next;
        Ok(())
    }

    pub fn set(
        &mut self,
        settings: &Path,
        root: &Path,
        path: &Path,
        folder: bool,
        change: Change,
    ) -> Result<(), String> {
        self.edit(settings, root, |next| match change {
            Change::Item(icon) => assign(&mut next.items, path.to_owned(), icon),
            Change::Default(icon) => assign(&mut next.defaults, kind(path, folder), icon),
        })
    }

    /// Move the folder's choices too. A rename and its undo both pass through here.
    pub fn moved(
        &mut self,
        settings: &Path,
        root: &Path,
        from: &Path,
        to: &Path,
    ) -> Result<(), String> {
        if !self.items.keys().any(|path| path.starts_with(from)) {
            return Ok(());
        }
        self.edit(settings, root, |next| {
            let moves: Vec<_> = next
                .items
                .keys()
                .filter_map(|path| {
                    let below = path.strip_prefix(from).ok()?;
                    let target = if below.as_os_str().is_empty() {
                        to.to_owned()
                    } else {
                        to.join(below)
                    };
                    Some((path.clone(), target))
                })
                .collect();
            for (before, after) in moves {
                if let Some(value) = next.items.remove(&before) {
                    next.items.insert(after, value);
                }
            }
        })
    }
}

fn assign<K: Ord>(choices: &mut BTreeMap<K, String>, key: K, icon: Option<Glyph>) {
    if let Some(icon) = icon {
        choices.insert(key, icon.name().to_owned());
    } else {
        choices.remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn overrides_follow_the_item_and_reset_to_the_current_default() {
        let dir = tempfile::tempdir().expect("icon settings");
        let settings = dir.path().join(file::NAME);
        file::write(&settings, "other", json!(42)).expect("icon settings");
        let root = Path::new("drive");
        let app = Path::new("Apps.html");
        let other = Path::new("Other.HTML");
        let mut icons = Icons::default();
        assert_eq!(icons.icon(app, false), Some(Glyph::SquaresFour));
        assert_eq!(icons.icon(app, true), None);
        assert_eq!(icons.icon(other, false), None);
        icons
            .set(
                &settings,
                root,
                app,
                false,
                Change::Item(Some(Glyph::House)),
            )
            .expect("icon settings");
        icons
            .set(
                &settings,
                root,
                other,
                false,
                Change::Default(Some(Glyph::Cube)),
            )
            .expect("icon settings");
        let mut icons = Icons::read(&settings, root).expect("icon settings");
        assert_eq!(icons.icon(app, false), Some(Glyph::House));
        assert_eq!(icons.icon(other, false), Some(Glyph::Cube));
        assert_eq!(
            Icons::read(&settings, Path::new("another"))
                .expect("icon settings")
                .icon(other, false),
            None
        );
        icons
            .set(&settings, root, app, false, Change::Item(None))
            .expect("icon settings");
        assert_eq!(icons.icon(app, false), Some(Glyph::Cube));
        icons
            .set(&settings, root, app, false, Change::Default(None))
            .expect("icon settings");
        assert_eq!(icons.icon(app, false), Some(Glyph::SquaresFour));
        assert_eq!(
            file::read(&settings).expect("icon settings")["other"],
            json!(42)
        );
    }

    #[test]
    fn renaming_folders_moves_nested_choices_and_a_bad_edit_cannot_replace_them() {
        let dir = tempfile::tempdir().expect("icon settings");
        let settings = dir.path().join(file::NAME);
        let root = Path::new("work");
        let mut icons = Icons::default();
        for name in ["games", "games/cards", "games2"] {
            icons
                .set(
                    &settings,
                    root,
                    Path::new(name),
                    true,
                    Change::Item(Some(Glyph::Gamepad)),
                )
                .expect("icon settings");
        }
        icons
            .moved(&settings, root, Path::new("games"), Path::new("play"))
            .expect("icon settings");
        for name in ["play", "play/cards", "games2"] {
            assert_eq!(icons.icon(Path::new(name), true), Some(Glyph::Gamepad));
        }
        assert_eq!(icons.icon(Path::new("games"), true), None);
        std::fs::write(&settings, "{").expect("icon settings");
        assert!(icons
            .set(&settings, root, Path::new("play"), true, Change::Item(None))
            .is_err());
        assert_eq!(icons.icon(Path::new("play"), true), Some(Glyph::Gamepad));
        assert_eq!(
            std::fs::read_to_string(&settings).expect("icon settings"),
            "{"
        );
    }
}
