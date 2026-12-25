//! A theme's name standing in its painting while a person picks a theme for the first time
//! (ADR-0034). The first screen says each frame what the scene is there for (`show`); the letters
//! are drawn here, in the theme's heading face at the size and place its picture has for them
//! (`northroom_core::skin::title`), and the core sets them in the scene (`scene::title`).

use crate::fonts::TitleFace;
use crate::svg_picture::Lines;
use crate::theme::{Token, color, named};
use gpui::Window;
pub use northroom_core::scene::title::Act;
use northroom_core::scene::title::{Letters, Named};
use northroom_core::skin::title::{Measured, Title};
use std::cell::RefCell;

/// The weight the app's own name is set in, in the first theme's face.
const OPENING_WEIGHT: f64 = 600.0;
/// The size the lines are measured at.
const MEASURED: f64 = 200.0;

/// What the scene is there for, and the theme that is on.
#[derive(Clone, Debug, PartialEq)]
pub struct Showing {
    pub act: Act,
    pub title: Title,
    /// The theme's name, for one whose title has no words of its own.
    pub name: String,
}

thread_local! {
    static SHOWING: RefCell<Option<Showing>> = const { RefCell::new(None) };
}

/// From now on the window's scene is there for `showing`; for the window's background, as every
/// day, with none.
pub fn show(showing: Option<Showing>) {
    SHOWING.with_borrow_mut(|now| *now = showing);
}

pub(crate) fn showing() -> Option<Showing> {
    SHOWING.with_borrow(Clone::clone)
}

/// Whether the first run's scenes move: the person lets themes move and wants no less motion.
pub fn moves() -> bool {
    crate::nr::nr_skin_effects().motion
        && crate::nr::nr_motion_spins(crate::platform::reduce_motion())
}

/// Whether there is an opening to play: this computer draws scenes, and they move.
pub fn plays() -> bool {
    crate::scene::wanted() && moves()
}

/// Whether the theme's colours are light on dark.
pub fn is_dark() -> bool {
    let bright = |token| {
        let colour = crate::theme::stated(token);
        colour.r + colour.g + colour.b
    };
    bright(Token::Foreground) > bright(Token::Background)
}

/// The face the theme's name, and the questions under it, are set in.
pub fn face(window: &Window, weight: f64) -> Option<&'static TitleFace> {
    let system = window.text_system().clone();
    crate::fonts::title_face(weight, move |faces| system.add_fonts(faces).is_ok())
}

/// The words of a theme's picture, ready to be drawn away from the window's thread.
#[derive(Clone)]
pub(crate) struct Words {
    title: Title,
    name: String,
    face: Option<&'static TitleFace>,
    /// The app's own name in the same place, while the first picture opens.
    opening: Option<&'static TitleFace>,
    tone: [f32; 3],
}

impl Words {
    /// Those of the theme that is on now.
    pub(crate) fn of(showing: &Showing, window: &Window) -> Self {
        let mode = if is_dark() {
            northroom_core::theme::Mode::Dark
        } else {
            northroom_core::theme::Mode::Light
        };
        let own = match mode {
            northroom_core::theme::Mode::Light => Token::Cta,
            northroom_core::theme::Mode::Dark => Token::Foreground,
        };
        let title = showing.title.clone();
        let tone: gpui::Rgba = title.colour(mode).map_or_else(|| color(own), named).into();
        let opening = showing.act == Act::Opening;
        Self {
            face: face(window, title.weight),
            opening: opening.then(|| face(window, OPENING_WEIGHT)).flatten(),
            title,
            name: showing.name.clone(),
            tone: [tone.r, tone.g, tone.b],
        }
    }

    /// Draws them for a window `size` pixels large, over a picture `art` large.
    pub(crate) fn drawn(&self, art: (u32, u32), size: (u32, u32)) -> Named {
        let app = Title {
            words: northroom_core::first_run::NAME.to_owned(),
            ..self.title.clone()
        };
        Named {
            opening: self
                .opening
                .and_then(|face| self.letters(&app, face, art, size)),
            name: self
                .face
                .and_then(|face| self.letters(&self.title, face, art, size)),
        }
    }

    fn letters(
        &self,
        title: &Title,
        face: &TitleFace,
        art: (u32, u32),
        size: (u32, u32),
    ) -> Option<Letters> {
        let lines = title.lines(&self.name);
        let set = Lines::new(&face.file, face.family);
        let widths: Vec<_> = lines
            .iter()
            .map(|line| set.ink(line, MEASURED))
            .collect::<Option<_>>()?;
        let capital = set.ink("H", MEASURED)?;
        let measured = Measured {
            size: MEASURED,
            wide: widths.iter().map(|ink| ink.width).fold(1.0, f64::max),
            capital: capital.height,
            lines: lines.len(),
            descends: lines
                .iter()
                .any(|line| line.contains(['g', 'j', 'p', 'q', 'y'])),
        };
        let pair = |(width, height): (u32, u32)| (f64::from(width), f64::from(height));
        let placed = title.set(pair(art), pair(size), measured);
        let grown = placed.size / MEASURED;
        let at: Vec<(&str, f64, f64)> = lines
            .iter()
            .zip(&widths)
            .zip(&placed.baselines)
            // Its ink begins at the left, not the space before its first letter.
            .map(|((line, ink), y)| (*line, placed.left - ink.x * grown, *y))
            .collect();
        Some(Letters {
            width: size.0,
            height: size.1,
            ink: set.drawn(&at, placed.size, size)?,
            tone: self.tone,
            depth: title.depth as f32,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The face a theme's name is drawn in is one the app builds, at a weight of its own.
    #[test]
    fn a_built_face_has_ink() {
        let inter = include_bytes!("../../../core/assets/fonts/Inter-latin.woff2");
        crate::fonts::faces(inter, inter);
        let face = crate::fonts::title_face(640.0, |_| true).expect("a face");
        let set = Lines::new(&face.file, face.family);
        let ink = set.ink("Glasshouse", MEASURED).expect("ink");
        assert!(ink.width > 500.0 && ink.height > 100.0, "{ink:?}");
    }

    #[test]
    fn letters_fill_their_place_and_nothing_outside_it() {
        let lora = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../core/assets/skins/shared/faces/Lora/Lora.ttf"
        ));
        let face: &'static TitleFace = Box::leak(Box::new(TitleFace {
            family: "Lora",
            file: lora.to_vec(),
        }));
        let words = Words {
            title: Title {
                from: 0.1,
                to: 0.6,
                middle: 0.5,
                tall: 0.8,
                ..Title::default()
            },
            name: "Glasshouse".into(),
            face: Some(face),
            opening: None,
            tone: [1.0; 3],
        };
        let named = words.drawn((1600, 900), (800, 450));
        assert!(named.opening.is_none());
        let letters = named.name.expect("letters");
        let inked: Vec<(usize, usize)> = (0..letters.ink.len())
            .filter(|&at| letters.ink[at] > 128)
            .map(|at| (at % 800, at / 800))
            .collect();
        let left = inked.iter().map(|at| at.0).min().expect("ink");
        let right = inked.iter().map(|at| at.0).max().expect("ink");
        let (top, foot) = (
            inked.iter().map(|at| at.1).min().expect("ink"),
            inked.iter().map(|at| at.1).max().expect("ink"),
        );
        // A tenth of the picture in to six tenths, a little wider for what covers the window.
        assert!((67..=71).contains(&left), "{left}");
        assert!((478..=484).contains(&right), "{right}");
        assert!(top > 170 && foot < 280, "{top} to {foot}");
    }
}
