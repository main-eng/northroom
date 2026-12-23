//! The person's own say over the app's words, whatever theme is on: how large they are
//! (`window::text_size`). Customize shows it under what the theme lets them set.

use super::{Settings, PRESET_SELECT_WIDTH};
use crate::settings::page::{Choice, Control, Row, Section};
use crate::strings::{self, key, Key};
use crate::window::text_size::{self, ACTUAL, SIZES};
use serde::{Deserialize, Deserializer};

/// How large the app is drawn, in per cent.
pub const SIZE_ACTION: &str = "appearance.textSize";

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

impl Settings {
    /// The Text section: the size, beside what is drawn instead while the window is too small
    /// for it.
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
        let settings = read(r#"{ "textSize": "big", "sounds": false }"#);
        assert_eq!((settings.text_size, settings.sounds), (ACTUAL, false));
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
