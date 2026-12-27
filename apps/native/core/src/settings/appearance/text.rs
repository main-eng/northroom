//! The person's own say over the app's words, whatever theme is on: how large they are
//! (`window::text_size`) and the fonts of their computer they are set in (`skin::fonts`).
//! Customize shows it under what the theme lets them set.

use super::{Settings, PRESET_SELECT_WIDTH};
use crate::settings::page::{Choice, Control, Row, Section};
use crate::skin::fonts::{self, Source};
use crate::strings::{self, key, Key};
use crate::text::typeface::Slot;
use crate::window::text_size::{self, ACTUAL, SIZES};
use serde::{Deserialize, Deserializer};

/// How large the app is drawn, in per cent.
pub const SIZE_ACTION: &str = "appearance.textSize";
/// The family the app's words are set in, empty for the theme's or the app's own.
pub const FONT_ACTION: &str = "appearance.font";
/// The same for code and the terminal.
pub const CODE_FONT_ACTION: &str = "appearance.codeFont";

pub(super) fn is_actual(size: &u32) -> bool {
    *size == ACTUAL
}

/// Reads the size from the settings file, held to the ones on offer. A word where the number
/// goes loses only itself, not the rest of the appearance.
pub(super) fn size_read<'de, D: Deserializer<'de>>(from: D) -> Result<u32, D::Error> {
    let written = serde_json::Value::deserialize(from)?;
    Ok(written.as_f64().map_or(ACTUAL, text_size::held))
}

fn per_cent(size: u32) -> String {
    format!("{size}%")
}

/// Keeps `value` as `font`. Whether it is another.
pub(super) fn choose(font: &mut String, value: &str) -> bool {
    std::mem::replace(font, value.to_owned()) != value
}

/// The row that sets `slot`'s words in `chosen`: the theme's or the app's own first, then the
/// families of the computer. One it does not have, or that cannot be drawn, keeps its place and
/// is said.
fn font_row(slot: Slot, chosen: &str, language: &str) -> Row {
    let say = |key: Key| strings::text(language, key);
    let (label, action) = match slot {
        Slot::Interface => (key::APPEARANCE_FONT, FONT_ACTION),
        Slot::Code => (key::APPEARANCE_CODE_FONT, CODE_FONT_ACTION),
    };
    let mut families = fonts::installed(slot);
    let known = families.iter().any(|family| family == chosen);
    if !chosen.is_empty() && !known {
        families.insert(0, chosen.to_owned());
    }
    let own = Choice {
        id: String::new(),
        name: say(key::APPEARANCE_FONT_DEFAULT).to_owned(),
        swatch: None,
    };
    let listed = families.into_iter().map(|family| Choice {
        id: family.clone(),
        name: family,
        swatch: None,
    });
    let choices = std::iter::once(own).chain(listed).collect();
    let mut row = Row::new(say(label));
    if fonts::is_refused(&Source::Installed(chosen.to_owned())) {
        let why = if known {
            key::APPEARANCE_FONT_REFUSED
        } else {
            key::APPEARANCE_FONT_MISSING
        };
        row = row.with(Control::words(say(why)));
    }
    row.with(Control::select(
        action,
        true,
        choices,
        chosen,
        PRESET_SELECT_WIDTH,
    ))
}

impl Settings {
    /// The Text section: the size, beside what is drawn instead while the window is too small
    /// for it, and the fonts.
    pub(super) fn text_section(&self, language: &str) -> Section {
        self.text_section_at(text_size::shown(), language)
    }

    fn text_section_at(&self, shown: u32, language: &str) -> Section {
        let say = |key: Key| strings::text(language, key);
        let mut sizes = SIZES.to_vec();
        // One written by hand is a choice of its own, in its place.
        if let Err(place) = sizes.binary_search(&self.text_size) {
            sizes.insert(place, self.text_size);
        }
        let choices = sizes
            .iter()
            .map(|size| Choice {
                id: size.to_string(),
                name: per_cent(*size),
                swatch: None,
            })
            .collect();
        let mut row = Row::new(say(key::APPEARANCE_TEXT_SIZE));
        if shown < self.text_size {
            row = row.with(Control::words(&strings::format(
                language,
                key::APPEARANCE_TEXT_SIZE_FITTED,
                &[("size", &per_cent(shown))],
            )));
        }
        let mut section = Section::new(say(key::APPEARANCE_TEXT));
        section.rows.push(row.with(Control::select(
            SIZE_ACTION,
            true,
            choices,
            &self.text_size.to_string(),
            PRESET_SELECT_WIDTH,
        )));
        section.rows.extend([
            font_row(Slot::Interface, &self.font, language),
            font_row(Slot::Code, &self.code_font, language),
        ]);
        section
    }

    pub(super) fn choose_text_size(&mut self, value: &str) -> bool {
        value
            .parse::<f64>()
            .is_ok_and(|size| self.set_text_size(text_size::held(size)))
    }

    /// Whether `size` is another than the one kept.
    pub fn set_text_size(&mut self, size: u32) -> bool {
        std::mem::replace(&mut self.text_size, size) != size
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Relock;

    fn read(json: &str) -> Settings {
        serde_json::from_str(json).expect("an appearance")
    }

    #[test]
    fn the_size_is_kept_only_once_it_is_not_the_one_everything_is_designed_at() {
        let mut settings = Settings::default();
        let kept =
            |settings: &Settings| serde_json::to_value(settings).expect("json")["textSize"].clone();
        assert!(kept(&settings).is_null());
        assert!(settings.act(SIZE_ACTION, "125"));
        assert_eq!(kept(&settings), 125);
        assert!(!settings.act(SIZE_ACTION, "125"), "the same again");
        assert!(!settings.act(SIZE_ACTION, "large"), "no size");
        assert_eq!(settings.text_size, 125);
    }

    #[test]
    fn a_size_written_by_hand_loses_only_itself_when_it_is_none() {
        let settings = read(r#"{ "textSize": "big", "playGif": false }"#);
        assert_eq!((settings.text_size, settings.motion), (ACTUAL, false));
        assert_eq!(read(r#"{ "textSize": 130 }"#).text_size, 130);
        assert_eq!(read(r#"{ "textSize": 4000 }"#).text_size, 200);
        assert_eq!(read("{}").text_size, ACTUAL);
    }

    #[test]
    fn the_settings_file_changed_by_hand_takes_effect() {
        let mut settings = Settings::default();
        assert!(settings.adopt(read(r#"{ "textSize": 150 }"#)));
        assert_eq!(settings.text_size, 150);
        assert!(!settings.adopt(read(r#"{ "textSize": 150 }"#)));
    }

    #[test]
    fn a_font_is_kept_across_themes_and_let_go_for_the_theme_s_own() {
        let mut settings = Settings::default();
        let kept = |settings: &Settings| serde_json::to_string(settings).expect("json");
        assert!(!kept(&settings).contains("ont\":\""), "{}", kept(&settings));
        assert!(settings.act(FONT_ACTION, "Avenir Next"));
        assert!(!settings.act(FONT_ACTION, "Avenir Next"), "the same again");
        assert!(settings.act(CODE_FONT_ACTION, "Menlo"));
        settings.choose_skin("nord");
        assert_eq!(settings.font, "Avenir Next");
        let again = read(&kept(&settings));
        assert_eq!(
            (again.font.as_str(), again.code_font.as_str()),
            ("Avenir Next", "Menlo")
        );
        assert!(settings.act(FONT_ACTION, ""));
        assert!(settings.act(CODE_FONT_ACTION, ""));
        assert_eq!(kept(&settings), kept(&read(&kept(&settings))));
        // By hand, in the settings file.
        assert!(settings.adopt(read(r#"{ "font": "Optima" }"#)));
        assert!(settings.adopt(read(r#"{ "font": "Optima", "codeFont": "Monaco" }"#)));
        assert_eq!(settings.code_font, "Monaco");
    }

    #[test]
    fn a_font_the_computer_does_not_have_stays_chosen_and_is_said() {
        let _alone = fonts::ALONE.relock();
        let of = |chosen: &str| font_row(Slot::Code, chosen, "en").controls;
        let [Control::Select {
            choices, selected, ..
        }] = &of("")[..]
        else {
            panic!("the fonts alone");
        };
        assert_eq!((choices[0].name.as_str(), *selected), ("Default", 0));
        let gone = "A font of another computer";
        let selected = |controls: &[Control]| match controls.last() {
            Some(Control::Select {
                choices, selected, ..
            }) => choices[*selected].name.clone(),
            _ => panic!("the fonts"),
        };
        assert_eq!(selected(&of(gone)), gone, "the fonts are not read yet");
        assert_eq!(of(gone).len(), 1);
        fonts::refused(Source::Installed(gone.to_owned()));
        let said = of(gone);
        assert_eq!(said[0], Control::words("Not on this computer"));
        assert_eq!(selected(&said), gone);
        // One it has whose file is broken.
        fonts::take_installed(vec![fonts::Installed {
            name: gone.to_owned(),
            fixed: true,
        }]);
        assert_eq!(of(gone).len(), 1, "read again, it may be whole");
        fonts::refused(Source::Installed(gone.to_owned()));
        assert_eq!(of(gone)[0], Control::words("Can’t be drawn"));
        fonts::take_installed(Vec::new());
    }

    #[test]
    fn the_row_offers_every_size_and_says_when_the_window_shows_a_smaller_one() {
        let mut settings = Settings::default();
        settings.set_text_size(130);
        let row = |settings: &Settings, shown: u32| {
            settings.text_section_at(shown, "en").rows[0]
                .controls
                .clone()
        };
        let [Control::Select {
            choices, selected, ..
        }] = &row(&settings, 130)[..]
        else {
            panic!("the size alone");
        };
        let names: Vec<&str> = choices.iter().map(|each| each.name.as_str()).collect();
        assert_eq!(
            names,
            ["80%", "90%", "100%", "110%", "125%", "130%", "150%", "175%", "200%"]
        );
        assert_eq!(choices[*selected].id, "130");
        let fitted = row(&settings, 110);
        assert_eq!(fitted.len(), 2);
        assert_eq!(fitted[0], Control::words("110% fits this window"));
    }
}
