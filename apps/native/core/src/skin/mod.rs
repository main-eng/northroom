//! Skins (ADR-0027): the person's look for the whole app. A skin is one of the presets the app
//! ships, or a folder named `<name>.nrskin` in the `skins` folder beside the settings file,
//! holding a `skin.json` and what it names. Nothing in a skin runs: it is colours and a picture,
//! so a skin from anyone is safe to open, and an agent can write one.
//!
//! ```json
//! { "name": "Sakura Dusk", "picture": "wallpaper.jpg", "strength": 45,
//!   "dark": { "accent": "#FF8FB1", "needsYou": "#FFB347" } }
//! ```
//!
//! Every key is optional. A colour a skin leaves out is taken from its picture
//! (`picture::read`), then from Northroom's own look.

pub mod art;
pub mod fonts;
pub mod picture;
pub mod shipped;

use crate::settings::appearance::PRESETS;
use crate::theme::Mode;
use crate::Relock;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

/// The skins folder's name, beside the settings file.
pub const FOLDER: &str = "skins";
/// A skin folder's name ends with this.
pub const EXTENSION: &str = "nrskin";
/// The file in a skin folder that describes it.
pub const FILE: &str = "skin.json";
/// How much of a skin's picture shows when neither the skin nor the person says, 0 to 100.
pub const STRENGTH: f64 = 45.0;
/// A `skin.json` larger than this is left out: its colours and names take a few hundred bytes.
const MOST_DESCRIBED: u64 = 1024 * 1024;

/// The bytes of the file at `path`, when it is a plain file of at most `most` bytes. A skin is a
/// folder from anyone, and an archive keeps links: one in it to a device, a pipe or a file still
/// growing is not read, since reading it would never end, or would fill the memory, on the thread
/// that asked.
pub(crate) fn file_at_most(path: &Path, most: u64) -> Option<Vec<u8>> {
    use std::io::Read;
    let found = std::fs::metadata(path).ok()?;
    if !found.is_file() || found.len() > most {
        return None;
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .ok()?
        .take(most + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= most).then_some(bytes)
}

/// One mode's colours as a skin names them, each `#RRGGBB`; empty ones are left to the picture
/// and to Northroom.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Colors {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub background: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub foreground: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub accent: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub cta: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contrast: Option<f64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub needs_you: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub finished: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub working: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub idle: String,
    /// The terminal's sixteen named colours in the ANSI order; without them the theme's own
    /// give them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub terminal: Vec<String>,
}

impl Colors {
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// A skin's `skin.json`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Described {
    pub name: String,
    /// The picture's file name in the skin's folder.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub picture: String,
    /// How much of the picture shows, 0 to 100.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strength: Option<f64>,
    #[serde(skip_serializing_if = "Colors::is_empty")]
    pub light: Colors,
    #[serde(skip_serializing_if = "Colors::is_empty")]
    pub dark: Colors,
    #[serde(skip_serializing_if = "Fonts::is_empty")]
    pub fonts: Fonts,
}

/// The faces a skin names, each a file in its folder (`fonts`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Fonts {
    /// In place of Inter, for every word of the interface.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub interface: String,
    /// In place of Geist Mono, for code in pages and conversations.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub code: String,
}

impl Fonts {
    fn is_empty(&self) -> bool {
        self.interface.is_empty() && self.code.is_empty()
    }
}

/// A skin the person can choose.
#[derive(Clone, Debug, PartialEq)]
pub struct Skin {
    /// A preset's id, or the folder's name (`Sakura Dusk.nrskin`).
    pub id: String,
    pub name: String,
    /// `None` for a preset the app ships.
    pub folder: Option<PathBuf>,
    pub described: Described,
}

impl Skin {
    /// The picture's path, when the skin names one inside its own folder. A name that leaves
    /// the folder (`../x`, `/x`) is no picture.
    pub fn picture(&self) -> Option<PathBuf> {
        let folder = self.folder.as_ref()?;
        let named = Path::new(&self.described.picture);
        let inside = !self.described.picture.is_empty()
            && named
                .components()
                .all(|part| matches!(part, Component::Normal(_)));
        inside.then(|| folder.join(named))
    }

    /// How much of the picture shows when the person has not said, 0 to 100.
    pub fn strength(&self) -> f64 {
        self.described
            .strength
            .filter(|strength| strength.is_finite())
            .unwrap_or(STRENGTH)
            .clamp(0.0, 100.0)
    }

    pub fn colors(&self, mode: Mode) -> &Colors {
        match mode {
            Mode::Light => &self.described.light,
            Mode::Dark => &self.described.dark,
        }
    }
}

/// The skins folder beside `settings_file`.
pub fn folder_beside(settings_file: &Path) -> Option<PathBuf> {
    settings_file.parent().map(|parent| parent.join(FOLDER))
}

/// Every skin: the presets in their order, the skins the app ships with pictures (written out in
/// `folder`, `shipped`), then the folders in `folder`, by name.
pub fn list(folder: Option<&Path>, language: &str) -> Vec<Skin> {
    let mut skins = shipped(language);
    if let Some(folder) = folder {
        skins.extend(shipped::ids().filter_map(|id| shipped::skin(folder, id)));
    }
    let mut own: Vec<Skin> = folder
        .and_then(|folder| std::fs::read_dir(folder).ok())
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| read(&entry.path()))
        .collect();
    own.sort_by_key(|skin| (skin.name.to_lowercase(), skin.id.clone()));
    skins.extend(own);
    skins
}

/// The presets as skins: colours only.
fn shipped(language: &str) -> Vec<Skin> {
    PRESETS
        .iter()
        .map(|(id, name, light, dark)| {
            let colors =
                |(background, foreground, accent, contrast): (&str, &str, &str, f64)| Colors {
                    background: background.to_owned(),
                    foreground: foreground.to_owned(),
                    accent: accent.to_owned(),
                    cta: foreground.to_owned(),
                    contrast: Some(contrast),
                    ..Colors::default()
                };
            Skin {
                id: (*id).to_owned(),
                name: crate::strings::text(language, *name).to_owned(),
                folder: None,
                described: Described {
                    light: colors(*light),
                    dark: colors(*dark),
                    ..Described::default()
                },
            }
        })
        .collect()
}

/// Whether `id` names a preset the app ships.
pub fn is_shipped(id: &str) -> bool {
    PRESETS.iter().any(|(preset, ..)| *preset == id)
}

/// The skin in the folder `path` (`<name>.nrskin`). A folder whose `skin.json` is missing or
/// broken is still a skin, named for its folder, so one an agent is still writing lists.
pub fn read(path: &Path) -> Option<Skin> {
    if path.extension()? != EXTENSION || !path.is_dir() {
        return None;
    }
    let described: Described = file_at_most(&path.join(FILE), MOST_DESCRIBED)
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let name = match described.name.trim() {
        "" => path.file_stem()?.to_string_lossy().into_owned(),
        named => named.to_owned(),
    };
    Some(Skin {
        id: path.file_name()?.to_str()?.to_owned(),
        name,
        folder: Some(path.to_path_buf()),
        described,
    })
}

/// Makes a skin of the picture at `picture` in `folder`: a new `<stem>.nrskin` holding a copy of
/// it and a `skin.json` naming it. Returns the skin's id.
pub fn from_picture(folder: &Path, picture: &Path) -> std::io::Result<String> {
    let stem = picture
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(str::trim)
        .filter(|stem| !stem.is_empty())
        .unwrap_or("Picture");
    let extension = picture
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("png")
        .to_lowercase();
    std::fs::create_dir_all(folder)?;
    let skin = (1..)
        .map(|count| match count {
            1 => folder.join(format!("{stem}.{EXTENSION}")),
            _ => folder.join(format!("{stem} {count}.{EXTENSION}")),
        })
        .find(|candidate| !candidate.exists())
        .expect("a free name");
    std::fs::create_dir(&skin)?;
    let file = format!("picture.{extension}");
    std::fs::copy(picture, skin.join(&file))?;
    let described = Described {
        name: stem.to_owned(),
        picture: file,
        ..Described::default()
    };
    std::fs::write(
        skin.join(FILE),
        serde_json::to_vec_pretty(&described).map_err(std::io::Error::other)?,
    )?;
    Ok(skin
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default())
}

/// The picture of the skin in use, which the shell reads and draws behind the window.
static SHOWN: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Says which picture the skin in use has, if any (`ffi::apply_appearance`).
pub fn show_picture(path: Option<PathBuf>) {
    *SHOWN.relock() = path;
}

/// The picture of the skin in use.
pub fn shown_picture() -> Option<PathBuf> {
    SHOWN.relock().clone()
}

/// What each picture read so far gave, by its path. Kept for as long as the app runs: reading
/// one again means decoding it again.
static READINGS: Mutex<Option<HashMap<PathBuf, picture::Reading>>> = Mutex::new(None);

/// What the picture at `path` gave, once the shell has read it.
pub fn reading(path: &Path) -> Option<picture::Reading> {
    READINGS.relock().as_ref()?.get(path).cloned()
}

/// Keeps what the picture at `path` gave.
pub fn keep_reading(path: &Path, reading: picture::Reading) {
    READINGS
        .relock()
        .get_or_insert_with(HashMap::new)
        .insert(path.to_path_buf(), reading);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_skin(folder: &Path, name: &str, json: &str) -> PathBuf {
        let skin = folder.join(name);
        std::fs::create_dir_all(&skin).expect("folder");
        std::fs::write(skin.join(FILE), json).expect("skin.json");
        skin
    }

    #[test]
    fn the_presets_come_first_then_the_person_s_skins_by_name() {
        let folder = tempfile::tempdir().expect("folder");
        write_skin(folder.path(), "b.nrskin", r#"{ "name": "Zen" }"#);
        write_skin(folder.path(), "a.nrskin", r#"{ "name": "Aurora" }"#);
        std::fs::create_dir(folder.path().join("not a skin")).expect("folder");
        let skins = list(Some(folder.path()), "en");
        let names: Vec<&str> = skins.iter().map(|skin| skin.name.as_str()).collect();
        let shipped = shipped::ids().count();
        assert_eq!(names.len(), PRESETS.len() + shipped + 2);
        assert_eq!(names[0], "Northroom");
        assert_eq!(
            &names[PRESETS.len()..PRESETS.len() + shipped],
            ["Sakura Dusk", "Neon Rain", "Matcha Morning"]
        );
        assert_eq!(&names[PRESETS.len() + shipped..], ["Aurora", "Zen"]);
        assert!(skins[..PRESETS.len()]
            .iter()
            .all(|skin| skin.folder.is_none()));
        assert_eq!(list(None, "en").len(), PRESETS.len());
    }

    #[test]
    fn a_skin_names_its_colours_and_picture_and_leaves_out_the_rest() {
        let folder = tempfile::tempdir().expect("folder");
        let path = write_skin(
            folder.path(),
            "Dusk.nrskin",
            r##"{ "name": "Sakura Dusk", "picture": "sky.jpg", "strength": 60,
                 "dark": { "accent": "#FF8FB1", "needsYou": "#FFB347" }, "unknown": 1 }"##,
        );
        let skin = read(&path).expect("a skin");
        assert_eq!(skin.id, "Dusk.nrskin");
        assert_eq!(skin.name, "Sakura Dusk");
        assert_eq!(skin.picture(), Some(path.join("sky.jpg")));
        assert_eq!(skin.strength(), 60.0);
        assert_eq!(skin.colors(Mode::Dark).accent, "#FF8FB1");
        assert_eq!(skin.colors(Mode::Dark).needs_you, "#FFB347");
        assert!(skin.colors(Mode::Light).accent.is_empty());
    }

    #[test]
    fn a_picture_outside_the_skin_s_folder_is_no_picture() {
        let folder = tempfile::tempdir().expect("folder");
        for named in ["../secret.png", "/etc/x.png", "a/../../b.png", ""] {
            let json = format!(r#"{{ "picture": {} }}"#, serde_json::json!(named));
            let path = write_skin(folder.path(), "Out.nrskin", &json);
            assert_eq!(read(&path).expect("a skin").picture(), None, "{named}");
        }
        let path = write_skin(
            folder.path(),
            "In.nrskin",
            r#"{ "picture": "art/sky.png" }"#,
        );
        assert_eq!(
            read(&path).expect("a skin").picture(),
            Some(path.join("art/sky.png"))
        );
    }

    #[test]
    fn a_broken_or_missing_description_is_a_skin_named_for_its_folder() {
        let folder = tempfile::tempdir().expect("folder");
        let broken = write_skin(folder.path(), "Half written.nrskin", "{ \"name\": ");
        let skin = read(&broken).expect("a skin");
        assert_eq!(skin.name, "Half written");
        assert_eq!(skin.described, Described::default());
        assert_eq!(skin.strength(), STRENGTH);
        let bare = folder.path().join("Bare.nrskin");
        std::fs::create_dir(&bare).expect("folder");
        assert_eq!(read(&bare).expect("a skin").name, "Bare");
        assert_eq!(read(&folder.path().join("Missing.nrskin")), None);
    }

    #[test]
    fn a_picture_becomes_a_skin_of_its_own_beside_any_of_the_same_name() {
        let folder = tempfile::tempdir().expect("folder");
        let picture = folder.path().join("Night City.PNG");
        std::fs::write(&picture, b"pixels").expect("picture");
        let skins = folder.path().join(FOLDER);
        let first = from_picture(&skins, &picture).expect("a skin");
        let second = from_picture(&skins, &picture).expect("another");
        assert_eq!(first, "Night City.nrskin");
        assert_eq!(second, "Night City 2.nrskin");
        let skin = read(&skins.join(&first)).expect("a skin");
        assert_eq!(skin.name, "Night City");
        let copied = skin.picture().expect("its picture");
        assert_eq!(copied.file_name().expect("a name"), "picture.png");
        assert_eq!(std::fs::read(copied).expect("copied"), b"pixels");
        // What it writes is only what it names.
        let written = std::fs::read_to_string(skins.join(&first).join(FILE)).expect("written");
        assert!(!written.contains("light"));
    }

    #[test]
    fn a_strength_out_of_range_is_held_to_it() {
        let skin = |strength: Option<f64>| Skin {
            id: String::new(),
            name: String::new(),
            folder: None,
            described: Described {
                strength,
                ..Described::default()
            },
        };
        assert_eq!(skin(Some(140.0)).strength(), 100.0);
        assert_eq!(skin(Some(-1.0)).strength(), 0.0);
        assert_eq!(skin(Some(f64::NAN)).strength(), STRENGTH);
        assert_eq!(skin(None).strength(), STRENGTH);
    }
}
