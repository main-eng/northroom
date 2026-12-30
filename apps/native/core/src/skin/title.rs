//! How a theme's name stands in its painting as a person picks a theme the first time they open
//! the app (`first_run`): the `title` of its `skin.json`. Places are parts of the picture, 0 to 1
//! from its left and its top.
//!
//! ```json
//! "title": { "words": "AURORA\nBAY", "from": 0.04, "to": 0.8, "middle": 0.34, "tall": 0.5,
//!            "depth": 0.7, "weight": 800, "light": "#FCF8E8" }
//! ```

use crate::theme::Mode;
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Title {
    /// The words, a line of them each; none for the theme's name.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub words: String,
    /// They go from here to there across the picture, as large as fit.
    pub from: f64,
    pub to: f64,
    /// Their middle, down the picture.
    pub middle: f64,
    /// The tallest they may be, of the window.
    pub tall: f64,
    /// How near they stand, as the picture's depth has it (0 the farthest, 1 the nearest): what is
    /// nearer covers them. 1.1 is in front of everything; the more, the further they move with the
    /// pointer.
    pub depth: f64,
    /// The weight of the theme's heading face they are set in.
    pub weight: f64,
    /// Their colour by day and by night, where it is not the theme's own.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub light: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub dark: String,
}

impl Default for Title {
    /// One a theme says nothing of: its name at the left, in front of everything.
    fn default() -> Self {
        Self {
            words: String::new(),
            from: 0.04,
            to: 0.6,
            middle: 0.4,
            tall: 0.3,
            depth: 2.0,
            weight: 600.0,
            light: String::new(),
            dark: String::new(),
        }
    }
}

/// Reads the `title` a skin says. One written wrong is as if it said none, and the rest of the skin
/// stays: `title` was no word of a skin's before 1.18.0, so one may hold anything.
pub(super) fn read<'de, D: Deserializer<'de>>(said: D) -> Result<Title, D::Error> {
    let said = serde_json::Value::deserialize(said)?;
    Ok(serde_json::from_value(said).unwrap_or_default())
}

/// How the lines of a name measure, all at one size.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    pub size: f64,
    /// How wide the widest line's ink is, and how tall a capital.
    pub wide: f64,
    pub capital: f64,
    pub lines: usize,
    /// Whether a letter goes under the line, which the next line then keeps clear of.
    pub descends: bool,
}

/// Where a name is set in a window: its size, where its ink begins, and the baseline of each
/// line, in the window's own units.
#[derive(Clone, Debug, PartialEq)]
pub struct Set {
    pub size: f64,
    pub left: f64,
    pub baselines: Vec<f64>,
}

/// The nearest a name comes to the window's side, of its width, and to its top, of its height.
const SIDE: f64 = 0.035;
const TOP: f64 = 0.09;
/// How a picture covers the window, as `scene.wgsl` has it (`covering`): the side it keeps where
/// it is cut, and how far it goes past the window's edges.
const KEEPS: (f64, f64) = (0.72, 0.5);
const INSIDE: f64 = 0.972;

/// Where a place in the picture, 0 to 1, comes out in the window, when the picture is `art` long
/// that way, `fit` times as large there, and the window `long`.
fn seen(place: f64, art: f64, fit: f64, long: f64, keeps: f64) -> f64 {
    let shown = long / (art * fit);
    let start = (1.0 - shown) * keeps;
    let at = 0.5 + (place - 0.5) / INSIDE;
    (at - start) / shown * long
}

impl Title {
    /// Its lines, or `name` for a theme that says none.
    pub fn lines<'a>(&'a self, name: &'a str) -> Vec<&'a str> {
        let words = if self.words.is_empty() {
            name
        } else {
            &self.words
        };
        words.lines().collect()
    }

    /// Where it is set in a `window` that a picture `art` large covers, once it is `measured`: as
    /// large as fits its place there.
    pub fn set(&self, art: (f64, f64), window: (f64, f64), measured: Measured) -> Set {
        let (width, height) = window;
        let fit = (width / art.0).max(height / art.1);
        let across = |place| seen(place, art.0, fit, width, KEEPS.0);
        let left = across(self.from).max(SIDE * width);
        let right = across(self.to).min(width * (1.0 - SIDE));
        let line = measured.capital * if measured.descends { 1.62 } else { 1.3 };
        let tall = measured.capital + line * (measured.lines.max(1) - 1) as f64;
        let room = (right - left).max(width * 0.2);
        let grown = (room / measured.wide).min(self.tall * height / tall);
        let middle = seen(self.middle, art.1, fit, height, KEEPS.1);
        let top = (middle - tall * grown / 2.0).max(TOP * height);
        Set {
            size: measured.size * grown,
            left,
            baselines: (0..measured.lines)
                .map(|at| top + (measured.capital + line * at as f64) * grown)
                .collect(),
        }
    }

    pub(crate) fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// Its colour in `mode`, `#rrggbb`; `None` for the theme's own.
    pub fn colour(&self, mode: Mode) -> Option<&str> {
        let named = match mode {
            Mode::Light => &self.light,
            Mode::Dark => &self.dark,
        };
        crate::settings::appearance::well_formed(named).then_some(named)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ART: (f64, f64) = (2560.0, 1440.0);

    fn measured(lines: usize) -> Measured {
        Measured {
            size: 200.0,
            wide: 1000.0,
            capital: 140.0,
            lines,
            descends: false,
        }
    }

    #[test]
    fn a_name_is_as_large_as_its_place_in_the_picture_lets_it() {
        let title = Title {
            from: 0.1,
            to: 0.6,
            middle: 0.4,
            tall: 0.9,
            ..Title::default()
        };
        let set = title.set(ART, (1280.0, 720.0), measured(1));
        // Half of the picture across, a little more for what goes past the window's edges.
        let wide = 1000.0 * set.size / 200.0;
        assert!((wide - 0.5 / INSIDE * 1280.0).abs() < 0.01, "{wide}");
        assert!((set.left - (0.5 - 0.4 / INSIDE) * 1280.0).abs() < 0.01);
        // Its middle is where the picture has it.
        let middle = set.baselines[0] - 140.0 * set.size / 200.0 / 2.0;
        assert!((middle - (0.5 - 0.1 / INSIDE) * 720.0).abs() < 0.01);
        let low = Title { tall: 0.1, ..title };
        let set = low.set(ART, (1280.0, 720.0), measured(1));
        assert!((140.0 * set.size / 200.0 - 72.0).abs() < 0.01);
    }

    #[test]
    fn a_name_stays_in_the_window_whatever_its_shape() {
        let title = Title {
            from: 0.0,
            to: 1.0,
            middle: 0.1,
            ..Title::default()
        };
        for window in [(700.0, 1400.0), (3000.0, 700.0), (1280.0, 720.0)] {
            let set = title.set(ART, window, measured(2));
            let grown = set.size / 200.0;
            assert!(set.left >= window.0 * SIDE - 0.01);
            assert!(set.left + 1000.0 * grown <= window.0 * (1.0 - SIDE) + 0.01);
            assert!(set.baselines[0] - 140.0 * grown >= window.1 * TOP - 0.01);
            assert!(set.baselines[1] > set.baselines[0] && set.baselines[1] < window.1);
        }
        // One whose place is cut off by a narrow window has a fifth of it all the same.
        let gone = Title {
            from: 0.0,
            to: 0.1,
            ..Title::default()
        };
        let set = gone.set(ART, (500.0, 1400.0), measured(1));
        assert!(set.size > 0.0);
    }

    #[test]
    fn a_title_written_wrong_loses_only_itself() {
        for wrong in [r#""My skin""#, r#"{ "weight": "bold" }"#, "7", "null"] {
            let written =
                format!(r##"{{ "name": "Lake", "picture": "a.png", "title": {wrong} }}"##);
            let skin: crate::skin::Described = serde_json::from_str(&written).expect(wrong);
            assert_eq!(skin.name, "Lake");
            assert_eq!(skin.drawn.picture, "a.png");
            assert!(skin.title.is_default(), "{wrong}");
        }
        let told: crate::skin::Described =
            serde_json::from_str(r#"{ "title": { "words": "LAKE" } }"#).expect("a title");
        assert_eq!(told.title.words, "LAKE");
    }

    #[test]
    fn a_theme_that_says_no_words_shows_its_name() {
        let title = Title::default();
        assert_eq!(title.lines("Glasshouse"), ["Glasshouse"]);
        let title = Title {
            words: "AURORA\nBAY".into(),
            ..title
        };
        assert_eq!(title.lines("Aurora Bay"), ["AURORA", "BAY"]);
    }
}
