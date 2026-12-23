//! The short note a file's view says where the person typed what the file did not take: why, on
//! a small ground of its own, kept inside the part of the view it is about.

use gpui::{App, Bounds, Pixels, Point, Window};
use kit::core::frame;
use kit::draw::stroke;
use kit::theme::{Face, Token, color};

/// The note's text, line and inset.
const SIZE: f32 = 12.0;
const WEIGHT: f32 = 500.0;
const LINE: f32 = 22.0;
const INSET: f32 = 8.0;
const CORNER: f32 = 6.0;

/// Draws `note` with its top left at `at`, moved left and up as far as it takes to keep it in
/// `within`.
pub fn paint(
    note: &str,
    at: Point<Pixels>,
    within: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let face = Face::sans(SIZE, WEIGHT);
    let width = kit::text::width(note, face) + 2.0 * INSET;
    let edge = within.origin + Point::new(within.size.width, within.size.height);
    let left = f32::from(at.x)
        .min(f32::from(edge.x) - width - INSET)
        .max(f32::from(within.origin.x) + INSET);
    let top = f32::from(at.y).min(f32::from(edge.y) - LINE - INSET);
    let ground = frame(left, top, width, LINE);
    kit::draw::rounded(window, ground, color(Token::Popover), CORNER);
    stroke(window, ground, color(Token::Border), CORNER, 1.0);
    kit::text::draw_line(
        window,
        cx,
        note,
        face,
        color(Token::Foreground),
        left + INSET,
        top,
        LINE,
        f32::MAX,
        None,
    );
}
