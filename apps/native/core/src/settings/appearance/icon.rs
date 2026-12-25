//! The app's icon in the Dock, whatever theme is on: Northroom's own until the person picks the
//! theme in use or a picture of theirs (`skin::icon` draws it, always with the logo).
//! Customize shows it under the text.

use super::picker::rgb;
use super::{Settings, PRESET_SELECT_WIDTH};
use crate::settings::page::{Choice, Control, Row, Section};
use crate::skin::icon::{Icon, Picture};
use crate::strings::{self, key, Key};
use crate::theme::Mode;
use std::io::{Error, ErrorKind, Read, Result, Write};
use std::path::{Path, PathBuf};

pub const ACTION: &str = "appearance.icon";
/// The setting for the theme in use. No picture is called this: each has an extension.
pub const THEME: &str = "theme";
/// The choices the setting does not hold as they are: Northroom's own is an empty one, and a
/// picture its file's name.
const NORTHROOM: &str = "northroom";
const PICTURE: &str = "picture";

/// What the person's picture is called beside the settings file, before its extension.
const FILE: &str = "App icon";
/// A larger file is no picture anyone means for an icon.
pub const MOST: u64 = 64 * 1024 * 1024;

/// Whether a use of the control asks the shell for a picture, which it hands to
/// `app_ffi::icon_from_picture`.
pub(crate) fn asks_for_a_picture(action: &str, value: &str) -> bool {
    action == ACTION && value == PICTURE
}

/// What the picture at `path` holds, `MOST` bytes at most. Only a plain file is one: a pipe would
/// be waited on for ever.
fn picture_of(path: &Path) -> Result<Vec<u8>> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MOST + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MOST {
        return Err(Error::new(ErrorKind::FileTooLarge, "larger than 64 MB"));
    }
    Ok(bytes)
}

impl Settings {
    /// The icon's section, on a system whose icon the app can change.
    pub(super) fn icon_section(&self, language: &str) -> Option<Section> {
        cfg!(target_os = "macos").then(|| {
            let mut section = Section::new("");
            section.rows.push(self.icon_row(language));
            section
        })
    }

    fn icon_row(&self, language: &str) -> Row {
        let say = |key: Key| strings::text(language, key);
        let chosen = match self.icon.as_str() {
            "" => NORTHROOM,
            THEME => THEME,
            _ => PICTURE,
        };
        let choices = [
            (NORTHROOM, key::APPEARANCE_PRESET_NORTHROOM),
            (THEME, key::APPEARANCE_ICON_THEME),
            (PICTURE, key::APPEARANCE_ICON_OWN),
        ]
        .map(|(id, name)| Choice {
            id: id.to_owned(),
            name: say(name).to_owned(),
            swatch: None,
        });
        Row::new(say(key::APPEARANCE_ICON)).with(Control::select(
            ACTION,
            true,
            choices.into(),
            chosen,
            PRESET_SELECT_WIDTH,
        ))
    }

    /// Takes the choice `value`. Whether it is another. A picture comes by `take_icon`.
    pub(super) fn choose_icon(&mut self, value: &str) -> bool {
        let icon = match value {
            NORTHROOM => "",
            THEME => THEME,
            _ => return false,
        };
        std::mem::replace(&mut self.icon, icon.to_owned()) != icon
    }

    /// Copies `picture` beside the settings file and makes it the icon, so the person can move or
    /// change their own. It takes the place of the one before.
    pub fn take_icon(&mut self, picture: &Path) -> Result<()> {
        let folder = self.beside().ok_or(ErrorKind::NotFound)?.to_path_buf();
        // Read whole first: the one picked may be the copy itself.
        let bytes = picture_of(picture)?;
        let extension = picture.extension().and_then(|extension| extension.to_str());
        let extension = extension.unwrap_or("png").to_lowercase();
        let name = format!("{FILE}.{extension}");
        let writing = folder.join(format!(".{name}"));
        std::fs::create_dir_all(&folder)?;
        // Made anew: what a file left there names may be a link out of the folder.
        let _ = std::fs::remove_file(&writing);
        std::fs::File::create_new(&writing)?.write_all(&bytes)?;
        std::fs::rename(&writing, folder.join(&name)).inspect_err(|_| {
            let _ = std::fs::remove_file(&writing);
        })?;
        let before = std::mem::replace(&mut self.icon, name);
        if before != self.icon && before.starts_with(FILE) {
            if let Some(before) = self.own_icon(&before) {
                let _ = std::fs::remove_file(before);
            }
        }
        Ok(())
    }

    fn beside(&self) -> Option<&Path> {
        self.path.as_deref()?.parent()
    }

    /// The file `name` beside the settings file, when it is one there and not a way out of it.
    fn own_icon(&self, name: &str) -> Option<PathBuf> {
        let plain = Path::new(name).file_name()? == name;
        let path = self.beside()?.join(name);
        (plain && path.is_file()).then_some(path)
    }

    /// What the icon is to be in `mode`, or `None` for Northroom's own: also where the picture
    /// it names is not here, as on another computer of theirs that follows this look.
    pub fn icon_in(&self, mode: Mode) -> Option<Icon> {
        match self.icon.as_str() {
            "" => None,
            THEME => Some(self.theme_icon(mode)),
            name => Some(Icon::Picture(Picture::own(self.own_icon(name)?))),
        }
    }

    fn theme_icon(&self, mode: Mode) -> Icon {
        let chosen = self.folder_skin();
        let painted = |mode| chosen.as_ref().and_then(|chosen| chosen.picture(mode));
        if let Some(shown) = painted(mode) {
            let night = painted(Mode::Dark).unwrap_or_else(|| shown.clone());
            return Icon::Picture(Picture::painting(shown, night));
        }
        let look = self.theme_of(mode);
        Icon::Colours {
            background: rgb(&look.background),
            ink: rgb(&look.accent_color),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::page::Control;

    fn read(json: &str) -> Settings {
        serde_json::from_str(json).expect("an appearance")
    }

    fn kept(settings: &Settings) -> serde_json::Value {
        serde_json::to_value(settings).expect("json")
    }

    #[test]
    fn the_icon_is_northroom_s_until_the_person_picks_another() {
        let mut settings = Settings::default();
        assert_eq!(settings.icon_in(Mode::Dark), None);
        assert!(kept(&settings)["icon"].is_null());

        assert!(settings.act(ACTION, "theme"));
        assert!(!settings.act(ACTION, "theme"), "the same again");
        assert!(!settings.act(ACTION, "a tiger"), "no choice");
        assert_eq!(kept(&settings)["icon"], "theme");
        assert!(settings.icon_in(Mode::Dark).is_some());

        assert!(settings.act(ACTION, "northroom"));
        assert_eq!(settings.icon_in(Mode::Dark), None);
    }

    #[test]
    fn a_theme_s_icon_is_its_painting_for_the_mode_or_its_colours() {
        let folder = tempfile::tempdir().expect("a folder");
        let skin = folder.path().join("skins/Lake.nrskin");
        std::fs::create_dir_all(&skin).expect("a skin");
        std::fs::write(
            skin.join("skin.json"),
            r#"{ "light": { "picture": "day.png" }, "dark": { "picture": "night.png" } }"#,
        )
        .expect("written");
        for name in ["day.png", "night.png"] {
            std::fs::write(skin.join(name), name).expect("written");
        }
        let mut settings = Settings::open(&folder.path().join("settings.json"));
        settings.act(ACTION, "theme");
        settings.choose_skin("nord");
        let icon = |settings: &Settings, mode| settings.icon_in(mode).expect("an icon");
        assert_eq!(
            icon(&settings, Mode::Dark),
            Icon::Colours {
                background: [0x2E, 0x34, 0x40],
                ink: [0x88, 0xC0, 0xD0]
            }
        );
        assert!(settings.choose_skin("Lake.nrskin"));
        let Icon::Picture(day) = icon(&settings, Mode::Light) else {
            panic!("the painting");
        };
        assert_eq!(day.path, skin.join("day.png"));
        assert_eq!(day.seen_in, skin.join("night.png"), "cut round one place");
        assert_ne!(icon(&settings, Mode::Dark), Icon::Picture(day));
    }

    #[test]
    fn a_picture_of_theirs_is_kept_beside_the_settings_and_one_that_is_gone_is_no_icon() {
        let folder = tempfile::tempdir().expect("a folder");
        let home = folder.path().join("northroom");
        let mut settings = Settings::open(&home.join("settings.json"));
        let picked = folder.path().join("Cat.JPG");
        std::fs::write(&picked, "a cat").expect("written");
        settings.take_icon(&picked).expect("taken");
        assert_eq!(settings.icon, "App icon.jpg");
        std::fs::remove_file(&picked).expect("removed");
        let path = |settings: &Settings| match settings.icon_in(Mode::Light)? {
            Icon::Picture(picture) => Some(picture.path),
            Icon::Colours { .. } => None,
        };
        let copy = home.join("App icon.jpg");
        assert_eq!(path(&settings), Some(copy.clone()));

        // The copy itself picked again is not emptied.
        settings.take_icon(&copy).expect("taken");
        assert_eq!(std::fs::read(&copy).expect("read"), b"a cat");

        // Another takes its place, and leaves nothing behind.
        let other = folder.path().join("Dog.png");
        std::fs::write(&other, "a dog").expect("written");
        settings.take_icon(&other).expect("taken");
        let names: Vec<_> = std::fs::read_dir(&home)
            .expect("the folder")
            .map(|entry| entry.expect("an entry").file_name())
            .collect();
        assert_eq!(names, ["App icon.png"]);

        assert!(settings.take_icon(&folder.path().join("gone.png")).is_err());
        assert_eq!(settings.icon, "App icon.png", "as it was");
        std::fs::remove_file(home.join("App icon.png")).expect("removed");
        assert_eq!(settings.icon_in(Mode::Light), None);
        settings.icon = "../northroom/settings.json".to_owned();
        assert_eq!(
            settings.icon_in(Mode::Light),
            None,
            "a way out of the folder"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_link_left_where_the_copy_is_written_is_not_written_through() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut settings = Settings::open(&folder.path().join("settings.json"));
        let (picked, theirs) = (folder.path().join("cat.png"), folder.path().join("theirs"));
        std::fs::write(&picked, "a cat").expect("written");
        std::fs::write(&theirs, "theirs").expect("written");
        std::os::unix::fs::symlink(&theirs, folder.path().join(".App icon.png")).expect("a link");
        settings.take_icon(&picked).expect("taken");
        assert_eq!(std::fs::read(&theirs).expect("read"), b"theirs");
        let copy = std::fs::read(folder.path().join("App icon.png")).expect("read");
        assert_eq!(copy, b"a cat");
        assert!(settings.take_icon(folder.path()).is_err(), "a folder");
    }

    #[test]
    fn a_picture_the_person_put_there_themselves_is_never_taken_away() {
        let folder = tempfile::tempdir().expect("a folder");
        let mut settings = Settings::open(&folder.path().join("settings.json"));
        let theirs = folder.path().join("mine.png");
        std::fs::write(&theirs, "mine").expect("written");
        settings.icon = "mine.png".to_owned();
        assert!(settings.icon_in(Mode::Light).is_some());
        settings.take_icon(&theirs).expect("taken");
        assert!(theirs.exists());
    }

    #[test]
    fn the_settings_file_changed_by_hand_takes_effect_and_a_wrong_value_loses_only_itself() {
        let mut settings = Settings::default();
        assert!(settings.adopt(read(r#"{ "icon": "theme" }"#)));
        assert!(!settings.adopt(read(r#"{ "icon": "theme" }"#)));
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("settings.json");
        let written = r#"{ "appearance": { "icon": 7, "font": "Optima" } }"#;
        std::fs::write(&file, written).expect("written");
        let read = Settings::read(&file).expect("read");
        assert_eq!(read.icon, "");
        assert_eq!(read.font, "Optima");
    }

    #[test]
    fn only_the_choice_of_a_picture_asks_for_one() {
        assert!(asks_for_a_picture(ACTION, "picture"));
        assert!(!asks_for_a_picture(ACTION, "theme"));
        assert!(!asks_for_a_picture("appearance.font", "picture"));
        let settings = read(r#"{ "icon": "App icon.png" }"#);
        let row = settings.icon_row("en");
        let [Control::Select {
            choices, selected, ..
        }] = &row.controls[..]
        else {
            panic!("the choices");
        };
        assert_eq!(choices[*selected].name, "Picture…");
    }
}
