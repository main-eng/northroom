//! The close mark: the one X that closes a tab, ends a session from its row and dismisses a
//! dialog. It looks and answers the pointer the same everywhere: a 12 pt cross, muted at rest,
//! in the text colour on the 8% overlay under the pointer and on the 12% one while pressed
//! (the design rules' hover and press), in a square with a control's corners. The core lays the
//! square out, `SIDE` wide wherever there is room for it.
//!
//! A row's other mark is drawn the same, in the same square (`draw_mark`): the arrow at the end
//! of the row that starts a session, where a session's row has its X.

use crate::core::inset;
use crate::draw::rounded;
use crate::icons::{self, Glyph};
use crate::theme::{CONTROL_RADIUS, Token, color, mixed};
use gpui::{App, Bounds, Pixels, Window};

/// The side of the mark's square, which takes the press.
pub const SIDE: f32 = 20.0;
/// The side of the cross drawn in it.
const CROSS: f32 = 12.0;
/// The overlays of the text colour behind the cross (DECISIONS.md, design rules).
const POINTED_OVERLAY: f32 = 0.08;
const PRESSED_OVERLAY: f32 = 0.12;

/// What the pointer is doing to a close mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Resting,
    /// The pointer is on it.
    Pointed,
    /// The button is down on it.
    Pressed,
}

impl State {
    /// The state of a mark the pointer is on or not, for a mark that acts on the press itself.
    pub fn of(pointed: bool) -> Self {
        if pointed {
            Self::Pointed
        } else {
            Self::Resting
        }
    }
}

/// How a surface that is moving into or out of view shows what it holds: at this opacity and
/// scale (`motion::Pose`). A surface at rest is `Shown::REST`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub opacity: f32,
    pub scale: f32,
}

impl Shown {
    pub const REST: Self = Self {
        opacity: 1.0,
        scale: 1.0,
    };
}

/// Draws the close mark in `square`, in window points, as `state` and `shown` say.
pub fn draw(window: &mut Window, cx: &mut App, square: Bounds<Pixels>, state: State, shown: Shown) {
    draw_mark(window, cx, Glyph::Close, square, state, shown);
}

/// Draws `glyph` in `square` as the close mark is drawn, as `state` and `shown` say.
pub fn draw_mark(
    window: &mut Window,
    cx: &mut App,
    glyph: Glyph,
    square: Bounds<Pixels>,
    state: State,
    shown: Shown,
) {
    let faded = |ink: gpui::Hsla| ink.alpha(ink.a * shown.opacity);
    let (ink, overlay) = match state {
        State::Resting => (color(Token::MutedForeground), None),
        State::Pointed => (color(Token::Foreground), Some(POINTED_OVERLAY)),
        State::Pressed => (color(Token::Foreground), Some(PRESSED_OVERLAY)),
    };
    if let Some(strength) = overlay {
        let ground = faded(mixed(Token::Foreground, strength));
        rounded(window, square, ground, CONTROL_RADIUS * shown.scale);
    }
    let around = (f32::from(square.size.width) - CROSS * shown.scale) / 2.0;
    icons::draw(window, cx, glyph, inset(square, around, around), faded(ink));
}
