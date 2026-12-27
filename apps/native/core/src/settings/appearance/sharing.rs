//! The theme sent to someone as the person sees it, and one sent to them taken in
//! (`skin::share`). Sending changes nothing of the person's own: their changes to a theme are
//! written into the copy that goes, and stay changes here.

use super::changes::{Field, Given};
use super::{Settings, ThemeChoice, MODES, PRESETS, THEME_TERMINAL};
use crate::settings::page::{Control, Row};
use crate::skin::share::{self, Arrived, Parcel, Sending};
use crate::skin::{self, glass, Skin};
use crate::strings::{self, key};
use serde_json::{json, Map, Value};
use std::io::{Error, Result};
use std::path::{Path, PathBuf};

/// The Share button: the shell makes the file of the theme its value names, or of what is in use
/// for none (`Settings::send`), and hands it to the system's share sheet.
pub const SHARE_ACTION: &str = "appearance.share";
/// Puts the other version of the theme in use in its place (`skin::share::swap`).
pub const VERSION_ACTION: &str = "appearance.version";
/// What `skin.json` calls each of `MODES`.
const SIDES: [&str; 2] = ["light", "dark"];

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
                _ => parcel.described = colours(ids, &given)?,
            }
            Ok(self.write_changes(&given, parcel))
        })
    }

    /// Fills `parcel` with the theme `id` as its maker made it.
    fn pack(&self, id: &str, parcel: &mut Parcel) -> Result<()> {
        if let Some(folder) = self.folder_skin_of(id).and_then(|skin| skin.folder) {
            return parcel.take_folder(&folder);
        }
        parcel.described = colours([id; 2], &MODES.map(|mode| self.give(id, mode)))?;
        Ok(())
    }

    /// Writes what the person changed of `given` into the theme in `parcel`. Whether they had
    /// changed anything.
    fn write_changes(&self, given: &[Given; 2], parcel: &mut Parcel) -> bool {
        let mut changed = false;
        for (side, (mode, given)) in SIDES.into_iter().zip(MODES.into_iter().zip(given)) {
            let mine = self.changes.get(&given.key);
            let colours = mine.map(|mine| colours_changed(&mine.of(mode).over(&given.look), given));
            let Some(colours) = colours.filter(|colours| !colours.is_empty()) else {
                continue;
            };
            changed = true;
            let kept = parcel.described.entry(side).or_insert_with(|| json!({}));
            if let Some(kept) = kept.as_object_mut() {
                kept.extend(colours);
            }
        }
        let mine = self.changes.get(&given[0].key);
        let Some(mine) = mine.filter(|_| given[0].key == given[1].key) else {
            return changed;
        };
        let described = &mut parcel.described;
        if let Some(picture) = mine.picture {
            let strength = json!(picture.clamp(0.0, 100.0));
            changed |= described.insert("strength".to_owned(), strength.clone()) != Some(strength);
        }
        if !mine.glass.is_empty() {
            let was: glass::Named = (described.get("glass").cloned())
                .and_then(|was| serde_json::from_value(was).ok())
                .unwrap_or_default();
            let mut now = was.clone();
            for part in glass::Part::ALL {
                now.set(part, mine.glass.part(part).or(was.part(part)));
            }
            changed |= now != was;
            described.insert("glass".to_owned(), json!(now));
        }
        if let Some(style) = &mine.style {
            let was = described.insert("style".to_owned(), json!(style));
            changed |= was != Some(json!(style));
        }
        changed
    }

    /// The person asked for a theme that takes a while to come. The number to put it on by
    /// (`take_in`).
    pub fn expect_one(&mut self) -> u64 {
        self.picks += 1;
        self.picks
    }

    /// Unpacks the theme at `path`, for `take_in`. A folder already among the person's skins is
    /// that skin as it is. It changes nothing and takes as long as the theme is large, so it is
    /// done with no lock held.
    pub fn unpack(&self, path: &Path) -> Result<Arrived> {
        let skins = self.skins_folder().ok_or_else(gone)?;
        if path.is_dir() && path.parent() == Some(skins.as_path()) {
            let id = path.file_name().unwrap_or_default();
            return Ok(Arrived::Here(id.to_string_lossy().into_owned()));
        }
        share::unpack(&skins, path, |id, parcel| self.pack(id, parcel))
    }

    /// Takes in a theme that was unpacked, and puts it on unless the person picked another since
    /// it was `expected`. Whether anything of the appearance changed: a newer version of a theme
    /// they have takes its place either way.
    pub fn take_in(&mut self, arrived: Arrived, expected: u64) -> Result<bool> {
        let id = arrived.install()?;
        let followed = self.follow_the_folders();
        if self.picks == expected {
            self.tried_from = None;
            return Ok(self.choose_skin(&id));
        }
        if followed {
            self.wear();
        }
        Ok(followed)
    }

    /// Goes back to the version of the theme in use before the one a file brought, or forward
    /// again. Whether it did.
    pub(super) fn swap_version(&mut self) -> bool {
        let (Some(skins), Some(skin)) = (self.skins_folder(), self.own_skin()) else {
            return false;
        };
        match share::swap(&skins, &skin) {
            Ok(id) => {
                self.follow_the_folders();
                self.choose_skin(&id)
            }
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

/// What `skin.json` says of a mode whose colours are now those of `look`: nothing when none is
/// another than `given`. A theme that names no accent has its text's colour, and its button is its
/// accent's where it names none, so both are spelled out, since either may have changed.
fn colours_changed(look: &ThemeChoice, given: &Given) -> Map<String, Value> {
    let differs = |field| value_of(look, field) != value_of(&given.look, field);
    if !Field::ALL.into_iter().any(differs) {
        return Map::new();
    }
    Field::ALL
        .into_iter()
        .filter(|field| differs(*field) || matches!(field, Field::Accent | Field::Cta))
        .map(|field| (named(field).to_owned(), value_of(look, field)))
        .collect()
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

/// The `skin.json` of the colours each mode has of the app's own theme that `ids` names for it: the
/// preset's own when both are one. An illustrated theme may be one of two, with its colours alone.
/// Names are in the app's own language whoever sends it, so it is the same theme to everyone.
fn colours(ids: [&str; 2], given: &[Given; 2]) -> Result<Map<String, Value>> {
    let preset = |id: &str| PRESETS.iter().find(|preset| preset.id == id);
    let name = |id: &str| match preset(id) {
        Some(preset) => Some(strings::text("en", preset.name)),
        None => skin::shipped::name(id),
    };
    let [Some(light), Some(dark)] = ids.map(name) else {
        return Err(gone());
    };
    let mut described = Map::new();
    if ids[0] == ids[1] {
        described.insert("id".to_owned(), ids[0].into());
        described.insert("name".to_owned(), light.into());
        let keywords = preset(ids[0]).map_or("", |preset| preset.keywords);
        described.insert("keywords".to_owned(), keywords.into());
    } else {
        described.insert("name".to_owned(), format!("{light} + {dark}").into());
    }
    for (side, Given { look, .. }) in SIDES.into_iter().zip(given) {
        let colours: Map<String, Value> = Field::ALL
            .into_iter()
            .map(|field| (named(field).to_owned(), value_of(look, field)))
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
