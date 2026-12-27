//! A theme's glass (ADR-0027): how the window's panes stand on its picture. Each value is one of
//! its own, in `skin.json` and among what a person changed of a theme, so one can be had without
//! the others: panes that touch and are still frosted, or clear ones that stand apart.
//!
//! ```json
//! { "glass": { "blur": 40, "spacing": 0, "corners": 0, "solid": 0 } }
//! ```

use crate::Relock;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};
use std::sync::Mutex;

/// The most that can be between two panes, and the most their corners are rounded, in points.
pub const MOST_SPACING: f64 = 24.0;
pub const MOST_CORNERS: f64 = 24.0;

/// One of the values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// How frosted the picture is behind a pane: 0 shows it sharp.
    Blur,
    /// The points between two panes, and nearly as many to the window's edge. At 0 they touch.
    Spacing,
    /// How far a pane's corners are rounded, in points.
    Corners,
    /// How much of the picture a pane hides beyond what its text needs: 100 shows none of it.
    Solid,
}

impl Part {
    pub const ALL: [Self; 4] = [Self::Blur, Self::Spacing, Self::Corners, Self::Solid];

    /// Its name in the files, and in a control's action after `appearance.glass.`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Blur => "blur",
            Self::Spacing => "spacing",
            Self::Corners => "corners",
            Self::Solid => "solid",
        }
    }

    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|part| part.name() == name)
    }

    pub fn most(self) -> f64 {
        match self {
            Self::Blur | Self::Solid => 100.0,
            Self::Spacing => MOST_SPACING,
            Self::Corners => MOST_CORNERS,
        }
    }
}

/// The glass as it shows.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Glass {
    pub blur: f64,
    pub spacing: f64,
    pub corners: f64,
    pub solid: f64,
}

impl Glass {
    /// What a theme has that says nothing.
    pub const PLAIN: Self = Self {
        blur: 100.0,
        spacing: 8.0,
        corners: 12.0,
        solid: 0.0,
    };

    pub fn part(&self, part: Part) -> f64 {
        match part {
            Part::Blur => self.blur,
            Part::Spacing => self.spacing,
            Part::Corners => self.corners,
            Part::Solid => self.solid,
        }
    }

    fn part_mut(&mut self, part: Part) -> &mut f64 {
        match part {
            Part::Blur => &mut self.blur,
            Part::Spacing => &mut self.spacing,
            Part::Corners => &mut self.corners,
            Part::Solid => &mut self.solid,
        }
    }
}

/// The glass of the theme in use. Views ask for it for each pane they lay.
static SHOWN: Mutex<Glass> = Mutex::new(Glass::PLAIN);

/// Says how the window's glass is from now on.
pub fn show(glass: Glass) {
    *SHOWN.relock() = glass;
}

pub fn shown() -> Glass {
    *SHOWN.relock()
}

/// What a theme names of its glass, or a person changed of it. A key a later version wrote is
/// kept as it is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Named {
    #[serde(deserialize_with = "number", skip_serializing_if = "Option::is_none")]
    pub blur: Option<f64>,
    #[serde(deserialize_with = "number", skip_serializing_if = "Option::is_none")]
    pub spacing: Option<f64>,
    #[serde(deserialize_with = "number", skip_serializing_if = "Option::is_none")]
    pub corners: Option<f64>,
    #[serde(deserialize_with = "number", skip_serializing_if = "Option::is_none")]
    pub solid: Option<f64>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// A value that is no number is as if it were not said, and those beside it stay.
fn number<'de, D: Deserializer<'de>>(said: D) -> Result<Option<f64>, D::Error> {
    Ok(Value::deserialize(said)?.as_f64())
}

/// Reads the `glass` a file says. One that is no object is as if it said none, and the rest of the
/// file stays: `glass` was no word of a theme's before, so one may hold anything.
pub(crate) fn read<'de, D: Deserializer<'de>>(said: D) -> Result<Named, D::Error> {
    let said = Value::deserialize(said)?;
    Ok(serde_json::from_value(said).unwrap_or_default())
}

impl Named {
    pub fn part(&self, part: Part) -> Option<f64> {
        match part {
            Part::Blur => self.blur,
            Part::Spacing => self.spacing,
            Part::Corners => self.corners,
            Part::Solid => self.solid,
        }
    }

    pub fn set(&mut self, part: Part, value: Option<f64>) {
        *match part {
            Part::Blur => &mut self.blur,
            Part::Spacing => &mut self.spacing,
            Part::Corners => &mut self.corners,
            Part::Solid => &mut self.solid,
        } = value;
    }

    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// How many of its values are named.
    pub fn count(&self) -> usize {
        let named = |part: &Part| self.part(*part).is_some();
        Part::ALL.iter().filter(|part| named(part)).count()
    }

    /// These values over those of `under`, each held to what it may be.
    pub fn over(&self, under: Glass) -> Glass {
        let mut glass = under;
        for part in Part::ALL {
            if let Some(value) = self.part(part).filter(|value| value.is_finite()) {
                *glass.part_mut(part) = value.clamp(0.0, part.most());
            }
        }
        glass
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_value_written_wrong_loses_only_itself_and_what_a_later_version_wrote_stays() {
        let said = r#"{ "blur": "none", "spacing": 0, "corners": 900, "depth": 3 }"#;
        let named: Named = serde_json::from_str(said).expect("read");
        assert_eq!(
            named.over(Glass::PLAIN),
            Glass {
                spacing: 0.0,
                corners: MOST_CORNERS,
                ..Glass::PLAIN
            }
        );
        assert_eq!(named.count(), 2);
        let written = serde_json::to_value(&named).expect("json");
        assert_eq!(written["depth"], 3);
        assert!(written.get("blur").is_none());
    }
}
