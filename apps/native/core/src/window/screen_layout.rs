//! Layout of the drag chip and the window's three buttons. Frames are in points
//! from the top-left of the view each is drawn in, and every line of text carries its font and
//! colour (`dialog::layout::Line`). A shell draws backgrounds and glyphs at these frames; text is
//! measured by the core's typesetter (`typeset`).

use crate::board::card::Font;
use crate::dialog::layout::{Line, Measure};
use crate::theme::Token;

// MARK: The chip a drag carries

/// The chip is 26 pt tall and at most 224 pt wide. Its text sits 11 pt in and 5 pt down, with
/// 10 pt of padding and a 1 px border on each side.
const CHIP_MOST: f64 = 224.0;
const CHIP_HEIGHT: f64 = 26.0;
const CHIP_FONT: Font = Font::sans(12.0, Font::MEDIUM);
const CHIP_LINE: f64 = 16.0;
const CHIP_WORDS_LEFT: f64 = 11.0;
const CHIP_WORDS_TOP: f64 = 5.0;
const CHIP_ROOM: f64 = 22.0;
/// The pointer sits 14 pt right of and below the chip's top-left corner.
pub const CHIP_POINTER: f64 = 14.0;

/// What follows the pointer while files are dragged: a small panel-coloured chip.
#[derive(Clone, Debug, PartialEq)]
pub struct DragChip {
    pub width: f64,
    pub height: f64,
    pub words: Line,
}

/// The chip carrying `label` (`list::drag_label`): as wide as its text in whole points, up to
/// 224 pt.
pub fn drag_chip(label: &str, measure: &mut Measure) -> DragChip {
    let width = CHIP_MOST.min((measure(label, CHIP_FONT) + CHIP_ROOM).ceil());
    DragChip {
        width,
        height: CHIP_HEIGHT,
        words: Line::new(
            label,
            CHIP_WORDS_LEFT,
            CHIP_WORDS_TOP,
            width - CHIP_ROOM,
            CHIP_LINE,
            CHIP_FONT,
            Token::Foreground,
        ),
    }
}

// MARK: The window's own buttons

/// Close, minimise and zoom: 14 pt tall in the middle of the title bar, the first as far in as it
/// is down, each 20 pt after the last. A Mac draws them, at one size and in its own points, and
/// the app does the same elsewhere (`own_frame`).
pub(super) const WINDOW_BUTTON: f64 = 14.0;
const WINDOW_BUTTON_PITCH: f64 = 20.0;

/// Where the top-left of the window's button `index` (0 close, 1 minimise, 2 zoom) sits, from the
/// window's top-left, in the system's points, while the app is drawn at `size` per cent
/// (`text_size`), its title bar with it.
pub fn window_button(index: u32, size: u32) -> (f64, f64) {
    let bar = super::TITLE_BAR_HEIGHT * f64::from(size) / f64::from(super::text_size::ACTUAL);
    let down = (bar - WINDOW_BUTTON) / 2.0;
    (down + f64::from(index) * WINDOW_BUTTON_PITCH, down)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::typeset::test_measure::sevens;

    #[test]
    fn a_drag_chip_fits_its_words_up_to_224_and_holds_the_pointer_14_in() {
        let chip = drag_chip("notes.md", &mut sevens);
        assert_eq!((chip.width, chip.height), (78.0, 26.0));
        assert_eq!(
            chip.words,
            Line::new(
                "notes.md",
                11.0,
                5.0,
                56.0,
                16.0,
                CHIP_FONT,
                Token::Foreground
            )
        );
        let long = drag_chip(&"a".repeat(60), &mut |text, _| text.len() as f64 * 6.5);
        assert_eq!((long.width, long.words.frame.width), (224.0, 202.0));
        assert_eq!(
            (drag_chip("x", &mut |_, _| 10.2).width),
            33.0,
            "whole points, rounded up"
        );
        assert_eq!(CHIP_POINTER, 14.0);
    }

    #[test]
    fn the_window_buttons_sit_14_in_and_14_down_20_apart() {
        assert_eq!(
            [0, 1, 2].map(|index| window_button(index, 100)),
            [(14.0, 14.0), (34.0, 14.0), (54.0, 14.0)]
        );
    }
}
