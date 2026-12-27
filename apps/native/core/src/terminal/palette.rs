//! The terminal's colours. Background and text come from the app theme, so the terminal reads
//! as part of the window. The sixteen named colours are the skin's (`theme::Theme::terminal`),
//! or xterm's, suited to the background's lightness.
//!
//! The sixteen are kept as they are given, for a cell's background and for a program that asks
//! for one. Text drawn in one of them on the terminal's own ground is moved, by its lightness
//! alone, until it reads there (`text_on_ground`, ADR-0027): the Design rules meet contrast by
//! moving the colour. A program's own 24-bit colours, and the 240 indexed ones past the
//! sixteen, are its choice and stay as it chose them.

use super::cells::{rgb, Cell, Colour, Rgb};
use crate::theme::{oklch_to_srgb8, raise_contrast, srgb8_to_oklch, Oklch, Theme};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub background: Rgb,
    pub foreground: Rgb,
    /// Behind selected text: the app's accent surface.
    pub selection: Rgb,
    /// Under what a find matched: the colour of a session that needs the person, as a
    /// conversation marks what it finds (`marking_found`); the selection's until it is told.
    pub found: Rgb,
    ansi: [Rgb; 16],
    /// Each of the sixteen as text on `background` draws it (`readable`).
    on_ground: [Rgb; 16],
}

/// Text in one of the sixteen reads on the terminal's own ground at this ratio at least: WCAG's
/// floor for body text.
const TEXT_MINIMUM_RATIO: f64 = 4.5;

/// A colour a program asks the terminal for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Queried {
    /// One of the 256 xterm colours.
    Indexed(u8),
    Foreground,
    Background,
}

/// xterm's sixteen colours, designed for a dark background.
const DARK_GROUND_ANSI: [Rgb; 16] = [
    rgb(0x2e, 0x34, 0x36),
    rgb(0xcc, 0x00, 0x00),
    rgb(0x4e, 0x9a, 0x06),
    rgb(0xc4, 0xa0, 0x00),
    rgb(0x34, 0x65, 0xa4),
    rgb(0x75, 0x50, 0x7b),
    rgb(0x06, 0x98, 0x9a),
    rgb(0xd3, 0xd7, 0xcf),
    rgb(0x55, 0x57, 0x53),
    rgb(0xef, 0x29, 0x29),
    rgb(0x8a, 0xe2, 0x34),
    rgb(0xfc, 0xe9, 0x4f),
    rgb(0x72, 0x9f, 0xcf),
    rgb(0xad, 0x7f, 0xa8),
    rgb(0x34, 0xe2, 0xe2),
    rgb(0xee, 0xee, 0xec),
];

/// For a light background, where xterm's yellows and whites would vanish.
const LIGHT_GROUND_ANSI: [Rgb; 16] = [
    rgb(0x24, 0x29, 0x2f),
    rgb(0xcf, 0x22, 0x2e),
    rgb(0x11, 0x63, 0x29),
    rgb(0x7d, 0x4e, 0x00),
    rgb(0x09, 0x69, 0xda),
    rgb(0x82, 0x50, 0xdf),
    rgb(0x1b, 0x7c, 0x83),
    rgb(0x6e, 0x77, 0x81),
    rgb(0x57, 0x60, 0x6a),
    rgb(0xa4, 0x0e, 0x26),
    rgb(0x1a, 0x7f, 0x37),
    rgb(0x63, 0x3c, 0x01),
    rgb(0x21, 0x8b, 0xff),
    rgb(0xa4, 0x75, 0xf9),
    rgb(0x31, 0x92, 0xaa),
    rgb(0x8c, 0x95, 0x9f),
];

/// A background at least this bright (0–1, weighted towards green like the eye) needs dark
/// text.
const LIGHT_GROUND_MIN_BRIGHTNESS: f32 = 0.5;

fn xterm(background: [u8; 3]) -> [Rgb; 16] {
    let brightness = (0.2126 * f32::from(background[0])
        + 0.7152 * f32::from(background[1])
        + 0.0722 * f32::from(background[2]))
        / 255.0;
    if brightness >= LIGHT_GROUND_MIN_BRIGHTNESS {
        LIGHT_GROUND_ANSI
    } else {
        DARK_GROUND_ANSI
    }
}

/// xterm's sixteen as `#RRGGBB`, those that suit the ground `background`.
pub(crate) fn xterm_on(background: &str) -> Vec<String> {
    let ground = crate::theme::hex_to_oklch(background).map_or([0; 3], oklch_to_srgb8);
    xterm(ground)
        .iter()
        .map(|colour| format!("#{:02X}{:02X}{:02X}", colour.r, colour.g, colour.b))
        .collect()
}

impl Palette {
    /// The terminal and its preview share the same palette. A program still sees the exact
    /// colours the theme names. Its text must also read over the veiled picture.
    pub fn from_theme(theme: &Theme) -> Self {
        Self::build(
            oklch_to_srgb8(theme.background),
            oklch_to_srgb8(theme.foreground),
            oklch_to_srgb8(theme.accent),
            theme.terminal,
            theme.veil.map(|veil| veil.ground),
        )
        .marking_found(oklch_to_srgb8(theme.statuses.needs_you))
    }

    pub fn on(background: [u8; 3], foreground: [u8; 3], selection: [u8; 3]) -> Self {
        Self::build(background, foreground, selection, None, None)
    }

    fn build(
        background: [u8; 3],
        foreground: [u8; 3],
        selection: [u8; 3],
        named: Option<[[u8; 3]; 16]>,
        picture: Option<Oklch>,
    ) -> Self {
        let ground = srgb8_to_oklch(background);
        let ansi = match named {
            Some(colours) => colours.map(|[r, g, b]| rgb(r, g, b)),
            None => xterm(background),
        };
        let on_ground = match picture {
            Some(veiled) => readable(ansi, &[ground, veiled]),
            None => readable(ansi, &[ground]),
        };
        let background = rgb(background[0], background[1], background[2]);
        let selection = rgb(selection[0], selection[1], selection[2]);
        Self {
            background,
            foreground: rgb(foreground[0], foreground[1], foreground[2]),
            selection,
            found: selection,
            ansi,
            on_ground,
        }
    }

    /// The palette with what a find matched marked in `found`.
    pub fn marking_found(self, [red, green, blue]: [u8; 3]) -> Self {
        Self {
            found: rgb(red, green, blue),
            ..self
        }
    }

    /// The xterm 256-colour table.
    fn indexed(self, index: u8) -> Rgb {
        match index {
            0..=15 => self.ansi[usize::from(index)],
            16..=231 => {
                let cube = index - 16;
                let level = |step: u8| if step == 0 { 0 } else { 55 + step * 40 };
                rgb(level(cube / 36), level(cube / 6 % 6), level(cube % 6))
            }
            _ => {
                let grey = 8 + (index - 232) * 10;
                rgb(grey, grey, grey)
            }
        }
    }

    /// The colour a program asked for.
    pub fn queried(self, queried: Queried) -> Rgb {
        match queried {
            Queried::Indexed(index) => self.indexed(index),
            Queried::Foreground => self.foreground,
            Queried::Background => self.background,
        }
    }

    /// A cell colour as RGB, or `None` for the terminal's own background. Bold text in one of
    /// the eight plain colours is drawn in its bright one.
    pub fn resolve(self, colour: Colour, bold: bool) -> Option<Rgb> {
        match colour {
            Colour::Background => None,
            Colour::Foreground => Some(self.foreground),
            Colour::Indexed(index) => Some(self.indexed(bright_when_bold(index, bold))),
            Colour::Rgb(rgb) => Some(rgb),
        }
    }

    /// The colour of text in `colour` drawn on the terminal's own ground, or `None` for the
    /// terminal's own text colour: one of the sixteen as it reads there, any other as `resolve`
    /// gives it.
    pub fn text_on_ground(self, colour: Colour, bold: bool) -> Option<Rgb> {
        match colour {
            Colour::Indexed(index) if index < 16 => {
                Some(self.on_ground[usize::from(bright_when_bold(index, bold))])
            }
            Colour::Indexed(_) | Colour::Rgb(_) | Colour::Foreground | Colour::Background => {
                self.resolve(colour, bold)
            }
        }
    }

    /// The text and background colours of `cell`, `None` for the terminal's own background:
    /// text on the terminal's own ground in one of the sixteen as it reads there
    /// (`text_on_ground`), over a ground the program chose the two as its pair, and inverse
    /// video swapping them. Every view of a terminal draws a cell by this, the window's
    /// (`terminal::frame`) and a phone's (`remote::screen`), so the two read alike.
    pub fn cell_inks(self, cell: &Cell<'_>) -> Inks {
        let (bold, inverse) = (cell.style.bold, cell.style.inverse);
        let on_own_ground = cell.background == Colour::Background && !inverse;
        let text = if on_own_ground {
            self.text_on_ground(cell.foreground, bold)
        } else {
            self.resolve(cell.foreground, bold)
        };
        let ground = self.resolve(cell.background, false);
        if inverse {
            return Inks {
                text: Some(ground.unwrap_or(self.background)),
                ground: Some(text.unwrap_or(self.foreground)),
            };
        }
        Inks { text, ground }
    }
}

/// A cell's text colour and the colour behind it (`Palette::cell_inks`), `None` for the
/// terminal's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Inks {
    pub text: Option<Rgb>,
    pub ground: Option<Rgb>,
}

/// Keep legible colours as given. Move the others by lightness until they read on every ground.
fn readable(ansi: [Rgb; 16], grounds: &[Oklch]) -> [Rgb; 16] {
    ansi.map(|colour| {
        let given = srgb8_to_oklch([colour.r, colour.g, colour.b]);
        match raise_contrast(given, grounds, TEXT_MINIMUM_RATIO) {
            (_, false) => colour,
            (moved, true) => {
                let [red, green, blue] = oklch_to_srgb8(moved);
                rgb(red, green, blue)
            }
        }
    })
}

/// One of the eight plain colours, drawn in its bright one when the text is bold.
fn bright_when_bold(index: u8, bold: bool) -> u8 {
    if bold && index < 8 {
        index + 8
    } else {
        index
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_resolve_for_drawing_and_for_a_program_that_asks() {
        let palette = Palette::on([0x0b, 0x11, 0x0d], [0xdf, 0xec, 0xe1], [0x20, 0x30, 0x24]);
        assert_eq!(palette.resolve(Colour::Background, false), None);
        assert_eq!(
            palette.resolve(Colour::Indexed(1), false),
            Some(rgb(0xcc, 0x00, 0x00))
        );
        // Bold text in a plain colour is drawn in its bright one.
        assert_eq!(
            palette.resolve(Colour::Indexed(1), true),
            Some(rgb(0xef, 0x29, 0x29))
        );
        assert_eq!(
            palette.resolve(Colour::Indexed(196), true),
            Some(rgb(255, 0, 0))
        );
        assert_eq!(
            palette.resolve(Colour::Rgb(rgb(1, 2, 3)), true),
            Some(rgb(1, 2, 3))
        );
        assert_eq!(palette.queried(Queried::Background), rgb(0x0b, 0x11, 0x0d));
        assert_eq!(palette.queried(Queried::Foreground), rgb(0xdf, 0xec, 0xe1));
        assert_eq!(palette.queried(Queried::Indexed(232)), rgb(8, 8, 8));
    }

    #[test]
    fn a_skin_s_named_colours_replace_xterm_s() {
        let mut named = [[0u8; 3]; 16];
        named[1] = [0xbf, 0x61, 0x6a];
        let palette = |colours| {
            Palette::build(
                [0x2e, 0x34, 0x40],
                [0xd8, 0xde, 0xe9],
                [0x40, 0x48, 0x58],
                colours,
                None,
            )
        };
        let skinned = palette(Some(named));
        assert_eq!(
            skinned.resolve(Colour::Indexed(1), false),
            Some(rgb(0xbf, 0x61, 0x6a))
        );
        assert_eq!(skinned.background, palette(None).background);
        assert_ne!(
            skinned.queried(Queried::Indexed(1)),
            palette(None).queried(Queried::Indexed(1))
        );
    }

    /// The WCAG contrast of `text` on `ground`.
    fn contrast(text: Rgb, ground: Rgb) -> f64 {
        let luminance =
            |colour: Rgb| crate::theme::relative_luminance([colour.r, colour.g, colour.b]);
        let (a, b) = (luminance(text), luminance(ground));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// Every ground the app ships a terminal palette for, with that palette: xterm's on each
    /// preset's ground, and each maker's own on its theme's.
    fn shipped() -> Vec<Palette> {
        use crate::settings::appearance::PRESETS;
        let bytes = |hex: &str| {
            let colour = crate::theme::hex_to_oklch(hex).expect("a colour");
            crate::theme::oklch_to_srgb8(colour)
        };
        let each = |(background, foreground, ..): (&str, &str, &str, f64),
                    named: Option<&[&str]>| {
            let palette = |colours| {
                Palette::build(
                    bytes(background),
                    bytes(foreground),
                    [0, 0, 0],
                    colours,
                    None,
                )
            };
            let named = named.filter(|named| named.len() == 16).map(|named| {
                let mut colours = [[0u8; 3]; 16];
                for (slot, hex) in colours.iter_mut().zip(named) {
                    *slot = bytes(hex);
                }
                colours
            });
            [palette(None), palette(named)]
        };
        PRESETS
            .iter()
            .flat_map(|preset| {
                [
                    each(preset.light, preset.terminal.0),
                    each(preset.dark, preset.terminal.1),
                ]
            })
            .flatten()
            .collect()
    }

    #[test]
    fn text_in_every_named_colour_reads_on_every_shipped_ground() {
        for palette in shipped() {
            for index in 0..16 {
                let text = palette
                    .text_on_ground(Colour::Indexed(index), false)
                    .expect("a colour");
                let ratio = contrast(text, palette.background);
                assert!(
                    ratio >= TEXT_MINIMUM_RATIO,
                    "colour {index} on {:?} reads at {ratio:.2}",
                    palette.background
                );
            }
        }
    }

    #[test]
    fn named_text_reads_over_the_picture_without_changing_the_programs_colours() {
        use crate::theme::{derive, Appearance, Backdrop, Mode, TerminalColors};
        for (mode, worst) in [(Mode::Light, [0; 3]), (Mode::Dark, [255; 3])] {
            let appearance = Appearance {
                picture: Some(Backdrop {
                    worst,
                    strength: 100.0,
                    glass: false,
                    solid: 0.0,
                }),
                terminal: TerminalColors::Named([[118, 118, 118]; 16]),
                ..Appearance::shipped(mode)
            };
            let theme = derive(&appearance, mode).expect("theme");
            let palette = Palette::from_theme(&theme);
            let [r, g, b] = oklch_to_srgb8(theme.veil.expect("picture").ground);
            for index in 0..16 {
                assert_eq!(palette.queried(Queried::Indexed(index)), rgb(118, 118, 118));
                let text = palette
                    .text_on_ground(Colour::Indexed(index), false)
                    .expect("text");
                for ground in [palette.background, rgb(r, g, b)] {
                    assert!(
                        contrast(text, ground) >= TEXT_MINIMUM_RATIO,
                        "{mode:?} {index}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_named_colour_moves_only_as_text_and_only_as_far_as_it_must() {
        let palette = Palette::on([0x11, 0x11, 0x11], [0xee, 0xee, 0xf0], [0x30, 0x30, 0x30]);
        let grey = rgb(0x55, 0x57, 0x53);
        // A cell's background, and what a program asks for, are the colour as given.
        assert_eq!(palette.resolve(Colour::Indexed(8), false), Some(grey));
        assert_eq!(palette.queried(Queried::Indexed(8)), grey);
        let moved = palette
            .text_on_ground(Colour::Indexed(8), false)
            .expect("a colour");
        assert!(contrast(moved, palette.background) >= TEXT_MINIMUM_RATIO);
        assert!(contrast(moved, palette.background) < TEXT_MINIMUM_RATIO + 0.3);
        // Its hue is kept: still a grey, a shade lighter.
        assert!(moved.r > grey.r && moved.r.abs_diff(moved.b) <= grey.r.abs_diff(grey.b) + 2);
        // A colour that already reads is not touched, and bold takes the bright one.
        assert_eq!(
            palette.text_on_ground(Colour::Indexed(15), false),
            palette.resolve(Colour::Indexed(15), false)
        );
        assert_eq!(
            palette.text_on_ground(Colour::Indexed(1), true),
            palette.text_on_ground(Colour::Indexed(9), false)
        );
        // A program's own colours are its choice.
        assert_eq!(palette.text_on_ground(Colour::Rgb(grey), false), Some(grey));
        assert_eq!(
            palette.text_on_ground(Colour::Indexed(240), false),
            palette.resolve(Colour::Indexed(240), false)
        );
        assert_eq!(
            palette.text_on_ground(Colour::Foreground, false),
            Some(palette.foreground)
        );
    }

    #[test]
    fn a_light_ground_gets_darker_named_colours() {
        let light = Palette::on([0xf4, 0xf4, 0xf2], [0x20, 0x20, 0x20], [0xd0, 0xd8, 0xe0]);
        assert_eq!(
            light.resolve(Colour::Indexed(3), false),
            Some(rgb(0x7d, 0x4e, 0x00))
        );
    }
}
