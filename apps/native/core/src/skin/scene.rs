//! What moves in a skin's picture (`Scene`): numbers and colours a skin names, never code. The
//! core's own shader (`crate::scene`) draws rain, mist, drifting flakes and the light of lamps in
//! the picture by them, and follows the pointer by the picture's depth (`Drawn::depth`).
//!
//! ```json
//! { "picture": "night.webp", "depth": "depth.webp",
//!   "scene": { "rain": { "amount": 1, "slant": 0.1 },
//!              "lights": [{ "x": 0.7, "y": 0.6, "radius": 0.2, "strength": 0.5,
//!                           "color": "#FFB44A", "flicker": 0.9 }] } }
//! ```
//!
//! A skin is a file from anyone, so every number is held to what still draws well (`Moves`).

use crate::theme::{hex_to_oklch, oklch_to_srgb8};
use serde::{Deserialize, Serialize};

/// The lights a scene shows at most; the rest are left out.
pub const MOST_LIGHTS: usize = 4;

/// A scene as `skin.json` names it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Scene {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rain: Option<Rain>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mist: Option<Mist>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drift: Option<Drift>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sway: Option<Sway>,
    /// How far the picture follows the pointer by its depth: 1 is the usual, 0 is still.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub parallax: Option<f32>,
    /// How much of the rain and drift falls in the message box while its agent works: 1 is the
    /// usual, 0 is none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at_work: Option<f32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lights: Vec<Light>,
}

/// Rain, seen only in front of what is farther than `before`, so none falls indoors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Rain {
    pub amount: f32,
    pub slant: f32,
    pub speed: f32,
    /// The depth the rain falls behind, 0 far to 1 near; over 1, it falls before everything.
    pub before: f32,
}

impl Default for Rain {
    fn default() -> Self {
        Self {
            amount: 1.0,
            slant: 0.1,
            speed: 1.0,
            before: 1.1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Mist {
    pub amount: f32,
    /// How far up the picture it lies, 0 to 1.
    pub height: f32,
    pub speed: f32,
    pub color: String,
}

impl Default for Mist {
    fn default() -> Self {
        Self {
            amount: 0.4,
            height: 0.5,
            speed: 1.0,
            color: "#FFFFFF".to_owned(),
        }
    }
}

/// What floats in the air.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Snow,
    /// Sparks that rise and glow.
    Embers,
    /// Petals or leaves that turn as they fall.
    Petals,
    /// Specks that hang in the light, or stars.
    #[default]
    Dust,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Drift {
    pub kind: Kind,
    pub amount: f32,
    /// In points.
    pub size: f32,
    pub speed: f32,
    pub color: String,
}

impl Default for Drift {
    fn default() -> Self {
        Self {
            kind: Kind::Dust,
            amount: 0.4,
            size: 1.4,
            speed: 1.0,
            color: "#FFFFFF".to_owned(),
        }
    }
}

/// Leaves and cloth near the front move as in a light wind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Sway {
    pub amount: f32,
    /// The depth it starts at, 0 far to 1 near.
    pub from: f32,
}

impl Default for Sway {
    fn default() -> Self {
        Self {
            amount: 1.0,
            from: 0.65,
        }
    }
}

/// A lamp, a flame or a screen in the picture, whose light wavers over what is round it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Light {
    /// Where it is, as shares of the picture from its top left.
    pub x: f32,
    pub y: f32,
    /// As a share of the picture's height.
    pub radius: f32,
    pub strength: f32,
    pub color: String,
    /// 0 is steady, 1 is a flame.
    pub flicker: f32,
}

impl Default for Light {
    fn default() -> Self {
        Self {
            x: 0.5,
            y: 0.5,
            radius: 0.2,
            strength: 0.3,
            color: "#FFFFFF".to_owned(),
            flicker: 0.4,
        }
    }
}

/// A scene as the shader takes it (`scene.wgsl`): every number finite and within bounds, colours
/// as sRGB from 0 to 1.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Moves {
    pub rain: [f32; 4],
    pub mist: [f32; 4],
    pub mist_colour: [f32; 3],
    /// Amount, kind (1 snow, 2 embers, 3 petals, 4 dust), size, speed.
    pub drift: [f32; 4],
    pub drift_colour: [f32; 3],
    /// How far what is near sways, and from what depth.
    pub sway: [f32; 2],
    pub parallax: f32,
    /// How much of the rain and drift falls in a pane at work.
    pub at_work: f32,
    /// Place, radius and strength; then colour and flicker.
    pub lights: Vec<([f32; 4], [f32; 4])>,
}

/// What falls or floats in a scene, for what a shell draws of it by itself (`menus::glide`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Falls {
    Snow,
    Embers,
    Petals,
    Dust,
    Rain,
}

/// The colour rain has there, which a scene does not name.
const RAIN: [f32; 3] = [0.81, 0.9, 1.0];

/// How far a picture follows the pointer at 1, as a share of its width.
const PARALLAX: f32 = 0.012;
/// How far a leaf sways at 1, as a share of the picture's width.
const SWAY: f32 = 0.0016;

fn held(value: f32, least: f32, most: f32) -> f32 {
    if value.is_finite() {
        value.clamp(least, most)
    } else {
        least
    }
}

fn colour(hex: &str) -> [f32; 3] {
    hex_to_oklch(hex)
        .map_or([255; 3], oklch_to_srgb8)
        .map(|byte| f32::from(byte) / 255.0)
}

impl Scene {
    /// What the shader draws of this scene.
    pub fn moves(&self) -> Moves {
        let rain = self.rain.as_ref().map_or([0.0; 4], |rain| {
            [
                held(rain.amount, 0.0, 2.0),
                held(rain.slant, -1.0, 1.0),
                held(rain.speed, 0.1, 3.0),
                held(rain.before, 0.0, 1.2),
            ]
        });
        let mist = self.mist.as_ref().map_or([0.0; 4], |mist| {
            [
                held(mist.amount, 0.0, 1.0),
                held(mist.height, 0.0, 1.0),
                held(mist.speed, 0.0, 4.0),
                0.0,
            ]
        });
        let drift = self.drift.as_ref().map_or([0.0; 4], |drift| {
            [
                held(drift.amount, 0.0, 1.0),
                match drift.kind {
                    Kind::Snow => 1.0,
                    Kind::Embers => 2.0,
                    Kind::Petals => 3.0,
                    Kind::Dust => 4.0,
                },
                held(drift.size, 0.4, 8.0),
                held(drift.speed, 0.0, 4.0),
            ]
        });
        let lights = self.lights.iter().take(MOST_LIGHTS).map(|light| {
            let [r, g, b] = colour(&light.color);
            (
                [
                    held(light.x, 0.0, 1.0),
                    held(light.y, 0.0, 1.0),
                    held(light.radius, 0.01, 2.0),
                    held(light.strength, 0.0, 1.0),
                ],
                [r, g, b, held(light.flicker, 0.0, 1.0)],
            )
        });
        Moves {
            rain,
            mist,
            mist_colour: self
                .mist
                .as_ref()
                .map_or([1.0; 3], |mist| colour(&mist.color)),
            drift,
            drift_colour: self
                .drift
                .as_ref()
                .map_or([1.0; 3], |drift| colour(&drift.color)),
            sway: self.sway.as_ref().map_or([0.0, 1.0], |sway| {
                [
                    held(sway.amount, 0.0, 3.0) * SWAY,
                    held(sway.from, 0.0, 0.99),
                ]
            }),
            parallax: held(self.parallax.unwrap_or(1.0), 0.0, 2.0) * PARALLAX,
            at_work: held(self.at_work.unwrap_or(1.0), 0.0, 1.5),
            lights: lights.collect(),
        }
    }
}

impl Moves {
    /// What falls or floats here, and its colour: what drifts, else the rain. `None` in a scene
    /// with neither.
    pub fn falls(&self) -> Option<(Falls, [f32; 3])> {
        let [amount, kind, ..] = self.drift;
        let drifts = match kind as u8 {
            1 => Falls::Snow,
            2 => Falls::Embers,
            3 => Falls::Petals,
            _ => Falls::Dust,
        };
        if amount > 0.0 {
            Some((drifts, self.drift_colour))
        } else {
            (self.rain[0] > 0.0).then_some((Falls::Rain, RAIN))
        }
    }

    /// What moves while the day's scene passes into the `night`'s, `share` of the way: what both
    /// have goes from one to the other, and what one alone has is gone by the middle, before the
    /// other's comes.
    pub fn passing(&self, night: &Self, share: f32) -> Self {
        let (near, far) = if share < 0.5 {
            (self, night)
        } else {
            (night, self)
        };
        let way = Way {
            lasts: (2.0 * share - 1.0).abs(),
            away: share.min(1.0 - share),
        };
        let mut moves = near.clone();
        moves.parallax = way.between(near.parallax, far.parallax);
        moves.at_work = way.between(near.at_work, far.at_work);
        moves.rain[0] = way.amount(near.rain[0], far.rain[0]);
        moves.mist[0] = way.amount(near.mist[0], far.mist[0]);
        if far.mist[0] > 0.0 {
            way.colour(&mut moves.mist_colour, &far.mist_colour);
        }
        let floats_alike = near.drift[1] == far.drift[1];
        let floats = if floats_alike { far.drift[0] } else { 0.0 };
        moves.drift[0] = way.amount(near.drift[0], floats);
        moves.sway[0] = way.between(near.sway[0], far.sway[0]);
        for light in &mut moves.lights {
            way.light(light, &far.lights);
        }
        moves
    }
}

/// How far the nearer of two scenes is on the way to the other (`Moves::passing`).
#[derive(Clone, Copy)]
struct Way {
    /// How much there is left of what the nearer alone has.
    lasts: f32,
    /// How far what both have is from the nearer's to the other's.
    away: f32,
}

impl Way {
    fn between(self, near: f32, far: f32) -> f32 {
        near + (far - near) * self.away
    }

    fn amount(self, near: f32, far: f32) -> f32 {
        if near > 0.0 && far > 0.0 {
            self.between(near, far)
        } else {
            near * self.lasts
        }
    }

    fn colour(self, near: &mut [f32], far: &[f32]) {
        for (near, far) in near.iter_mut().zip(far) {
            *near = self.between(*near, *far);
        }
    }

    /// A light, which the other scene has too if one of its `others` is in the same place.
    fn light(self, light: &mut ([f32; 4], [f32; 4]), others: &[([f32; 4], [f32; 4])]) {
        let (place, colour) = light;
        let near_by = |at: usize, other: &[f32; 4]| (other[at] - place[at]).abs() < SAME_LIGHT;
        let same = others
            .iter()
            .find(|(other, _)| near_by(0, other) && near_by(1, other));
        place[3] = self.amount(place[3], same.map_or(0.0, |(other, _)| other[3]));
        if let Some((_, other)) = same {
            self.colour(colour, other);
        }
    }
}

/// Lights of the day and of the night this near each other, as a share of the picture, are one.
const SAME_LIGHT: f32 = 0.03;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scene_passes_from_day_to_night_without_a_jump() {
        let read = |json| {
            serde_json::from_str::<Scene>(json)
                .expect("a scene")
                .moves()
        };
        let day = read(
            r#"{ "mist": { "amount": 0.2 }, "drift": { "kind": "petals", "amount": 0.8 },
                 "lights": [{ "x": 0.5, "y": 0.5, "strength": 0.2 }] }"#,
        );
        let night = read(
            r#"{ "mist": { "amount": 0.6 }, "drift": { "kind": "dust", "amount": 0.4 },
                 "rain": { "amount": 1 },
                 "lights": [{ "x": 0.51, "y": 0.5, "strength": 0.6 }, { "x": 0.1, "strength": 1 }] }"#,
        );
        assert_eq!(day.passing(&night, 0.0), day);
        assert_eq!(day.passing(&night, 1.0), night);
        let amounts = |share: f32| {
            let moves = day.passing(&night, share);
            let light = |at: usize| moves.lights.get(at).map_or(0.0, |(place, _)| place[3]);
            // A kind of flake is a thing of its own.
            let floats = |kind: f32| (moves.drift[1] == kind).then_some(moves.drift[0]);
            [
                moves.mist[0],
                moves.rain[0],
                floats(3.0).unwrap_or(0.0),
                floats(4.0).unwrap_or(0.0),
                light(0),
                light(1),
            ]
        };
        for step in 0..100 {
            let (now, next) = (
                amounts(step as f32 / 100.0),
                amounts((step + 1) as f32 / 100.0),
            );
            for (now, next) in now.into_iter().zip(next) {
                assert!((now - next).abs() < 0.03, "{step}: {now} to {next}");
            }
        }
        assert_eq!(
            amounts(0.5)[1..4],
            [0.0; 3],
            "one is gone before the other comes"
        );
        assert!(
            (amounts(0.5)[0] - 0.4).abs() < 0.001,
            "what both have stays"
        );
    }

    #[test]
    fn a_scene_from_anyone_is_held_to_what_draws_well() {
        let wild: Scene = serde_json::from_str(
            r##"{ "rain": { "amount": 9e9, "slant": -40, "speed": 0 },
                  "drift": { "kind": "embers", "size": 5000 },
                  "sway": { "amount": 1e30, "from": 1 }, "parallax": -4, "atWork": 90,
                  "lights": [{ "radius": 0, "color": "url(http://x)" }, {}, {}, {}, {}, {}] }"##,
        )
        .expect("a scene");
        let moves = wild.moves();
        assert_eq!(moves.rain, [2.0, -1.0, 0.1, 1.1]);
        assert_eq!(moves.drift[1..3], [2.0, 8.0]);
        assert_eq!(moves.sway, [3.0 * SWAY, 0.99]);
        assert_eq!(moves.parallax, 0.0);
        assert_eq!(moves.at_work, 1.5);
        assert_eq!(moves.lights.len(), MOST_LIGHTS);
        assert_eq!(moves.lights[0].0[2], 0.01);
        // What is no colour is white, not a guess at one.
        assert_eq!(moves.lights[0].1[..3], [1.0; 3]);
    }

    #[test]
    fn a_picture_alone_only_follows_the_pointer() {
        let moves = Scene::default().moves();
        assert_eq!(
            (moves.rain[0], moves.mist[0], moves.drift[0]),
            (0.0, 0.0, 0.0)
        );
        assert_eq!(moves.sway[0], 0.0);
        assert_eq!((moves.parallax, moves.at_work), (PARALLAX, 1.0));
    }
}
