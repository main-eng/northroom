//! The theme sent to someone as the person sees it, and one sent to them taken in
//! (`skin::share`). Sending changes nothing of the person's own: their changes to a theme are
//! written into the copy that goes, and stay changes here.

use super::changes::{Field, Given};
use super::{Settings, ThemeChoice, MODES, PRESETS, THEME_TERMINAL};
use crate::settings::page::{Control, Row};
use crate::skin::share::{self, Parcel, Sending};
use crate::skin::Skin;
use crate::strings::{self, key};
use crate::theme::Mode;
use serde_json::{json, Map, Value};
use std::io::{Error, Result};
use std::path::{Path, PathBuf};

/// The Share button: the shell makes the file of the theme its value names, or of what is in use
/// for none (`Settings::send`), and hands it to the system's share sheet.
pub const SHARE_ACTION: &str = "appearance.share";
/// Puts the other version of the theme in use in its place (`skin::share::swap`).
pub const VERSION_ACTION: &str = "appearance.version";

fn gone() -> Error {
    Error::other("the theme is no longer here")
}

impl Settings {
    /// Makes the file of the theme `id`, or of what is in use for none, as the person sees it:
    /// their colours in place of the theme's where they changed them.
    pub fn send(&self, id: &str, outbox: &Path, language: &str) -> Result<PathBuf> {
        let skins = self.skins_folder().ok_or_else(gone)?;
        let ids = MODES.map(|mode| if id.is_empty() { self.base(mode) } else { id });
        let given = [0, 1].map(|at| self.give(ids[at], MODES[at]));
        let key = match ids {
            [light, dark] if light == dark => given[0].key.clone(),
            [light, dark] => format!("{light}+{dark}"),
        };
        let sending = Sending {
            skins: &skins,
            key: &key,
            renamed: &|name| remixed(name, language),
        };
        sending.file(outbox, |parcel| {
            match ids {
                [light, dark] if light == dark => self.pack(light, parcel)?,
                _ => parcel.described = colours(ids)?,
            }
            Ok(self.write_changes(&given, parcel))
        })
    }

    /// Fills `parcel` with the theme `id` as its maker made it.
    fn pack(&self, id: &str, parcel: &mut Parcel) -> Result<()> {
        if let Some(folder) = self.folder_skin_of(id).and_then(|skin| skin.folder) {
            return parcel.take_folder(&folder);
        }
        parcel.described = colours([id; 2])?;
        Ok(())
    }

    /// Writes what the person changed of `given` into the theme in `parcel`. Whether they had
    /// changed anything.
    fn write_changes(&self, given: &[Given; 2], parcel: &mut Parcel) -> bool {
        let mut changed = false;
        for (mode, given) in MODES.into_iter().zip(given) {
            let Some(mine) = self.changes.get(&given.key) else {
                continue;
            };
            let look = mine.of(mode).over(&given.look);
            let side = match mode {
                Mode::Light => "light",
                Mode::Dark => "dark",
            };
            let colours: Map<String, Value> = Field::ALL
                .into_iter()
                .filter(|field| value_of(&look, *field) != value_of(&given.look, *field))
                .map(|field| (named(field).to_owned(), value_of(&look, field)))
                .collect();
            if colours.is_empty() {
                continue;
            }
            changed = true;
            let kept = parcel.described.entry(side).or_insert_with(|| json!({}));
            if let Some(kept) = kept.as_object_mut() {
                kept.extend(colours);
            }
        }
        let picture = self
            .changes
            .get(&given[0].key)
            .and_then(|mine| mine.picture);
        if let Some(picture) = picture.filter(|_| given[0].key == given[1].key) {
            let strength = json!(picture.clamp(0.0, 100.0));
            changed |= parcel
                .described
                .insert("strength".to_owned(), strength.clone())
                != Some(strength);
        }
        changed
    }

    /// Takes in the theme at `path` and puts it on. A folder already among the person's skins is
    /// put on as it is.
    pub fn receive(&mut self, path: &Path) -> Result<bool> {
        let skins = self.skins_folder().ok_or_else(gone)?;
        let id = if path.is_dir() && path.parent() == Some(skins.as_path()) {
            path.file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        } else {
            share::receive(&skins, path, |id, parcel| self.pack(id, parcel))?
        };
        self.tried_from = None;
        Ok(self.choose_skin(&id))
    }

    /// Goes back to the version of the theme in use before the one a file brought, or forward
    /// again. Whether it did.
    pub(super) fn swap_version(&mut self) -> bool {
        let (Some(skins), Some(skin)) = (self.skins_folder(), self.own_skin()) else {
            return false;
        };
        match share::swap(&skins, &skin) {
            Ok(id) => self.choose_skin(&id),
            Err(error) => {
                eprintln!("the theme's other version was not put back: {error}");
                false
            }
        }
    }

    /// Which version of `chosen` is in use, with the way to the other one, once a file has
    /// brought a second.
    pub(super) fn version_row(&self, chosen: &Skin, language: &str) -> Option<Row> {
        let skins = self.skins_folder()?;
        let other = share::previous(&skins, chosen)?;
        let version = chosen.version();
        let say = |key| strings::text(language, key);
        let title = if other > version {
            say(key::APPEARANCE_VERSION_FORWARD)
        } else {
            say(key::APPEARANCE_VERSION_BACK)
        };
        Some(
            Row::new(say(key::APPEARANCE_VERSION))
                .with(Control::words(&version.to_string()))
                .with(Control::Button {
                    action: VERSION_ACTION.to_owned(),
                    value: String::new(),
                    title: title.replace("{version}", &other.to_string()),
                    glyph: None,
                }),
        )
    }
}

/// `name` for a theme of someone else's that the person changed; one of those changed again
/// keeps it.
fn remixed(name: &str, language: &str) -> String {
    let pattern = strings::text(language, key::APPEARANCE_REMIX);
    let ending = pattern.replace("{name}", "");
    if name.ends_with(&ending) {
        name.to_owned()
    } else {
        pattern.replace("{name}", name)
    }
}

/// The `skin.json` of the colour theme of each mode: the preset's own when both are one. Its
/// name is in the app's own language whoever sends it, so it is the same theme to everyone.
fn colours(ids: [&str; 2]) -> Result<Map<String, Value>> {
    let presets = ids.map(|id| PRESETS.iter().find(|preset| preset.id == id));
    let [Some(light), Some(dark)] = presets else {
        return Err(gone());
    };
    let name = |preset: &super::presets::Preset| strings::text("en", preset.name).to_owned();
    let mut described = Map::new();
    if light.id == dark.id {
        described.insert("id".to_owned(), light.id.into());
        described.insert("name".to_owned(), name(light).into());
        described.insert("keywords".to_owned(), light.keywords.into());
    } else {
        let both = format!("{} + {}", name(light), name(dark));
        described.insert("name".to_owned(), both.into());
    }
    for (mode, side, preset) in [(Mode::Light, "light", light), (Mode::Dark, "dark", dark)] {
        let mut look = ThemeChoice::shipped(mode);
        look.apply_preset(preset.id, mode);
        let colours: Map<String, Value> = Field::ALL
            .into_iter()
            .map(|field| (named(field).to_owned(), value_of(&look, field)))
            .filter(|(_, value)| !value.is_null())
            .collect();
        described.insert(side.to_owned(), colours.into());
    }
    Ok(described)
}

/// The field's key in a skin's `light` and `dark` (`skin::Colors`).
fn named(field: Field) -> &'static str {
    match field {
        Field::Accent => "accent",
        Field::Cta => "cta",
        Field::Background => "background",
        Field::Foreground => "foreground",
        Field::Contrast => "contrast",
        Field::NeedsYou => "needsYou",
        Field::Finished => "finished",
        Field::Working => "working",
        Field::Idle => "idle",
        Field::Terminal => "terminal",
    }
}

/// What a skin names for `field` to look as `look` does; nothing where it says so by naming
/// none.
fn value_of(look: &ThemeChoice, field: Field) -> Value {
    let colour = |colour: &String| match colour.as_str() {
        "" => Value::Null,
        colour => colour.into(),
    };
    match field {
        Field::Accent => colour(&look.accent_color),
        Field::Cta => colour(&look.cta_color),
        Field::Background => colour(&look.background),
        Field::Foreground => colour(&look.foreground),
        Field::Contrast => json!(look.contrast),
        Field::NeedsYou => colour(&look.needs_you),
        Field::Finished => colour(&look.finished),
        Field::Working => colour(&look.working),
        Field::Idle => colour(&look.idle),
        // A skin that names none has the theme's own, so xterm's are spelled out.
        Field::Terminal => match look.terminal.as_slice() {
            [theme] if theme == THEME_TERMINAL => Value::Null,
            sixteen if sixteen.len() == 16 => json!(sixteen),
            _ => json!(crate::terminal::palette::xterm_on(&look.background)),
        },
    }
}

#[cfg(test)]
mod tests;
