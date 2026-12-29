//! How the button that says what is in a message box comes and goes
//! (`northroom_core::sessions::conversation::sending`), in a conversation's box and the start
//! box's: it fades in at the box's right end as what is left of it glides over to make room, and
//! once it goes they glide back. Where they are pressed is where they come to rest, from the first.

use gpui::{Bounds, Pixels, Window, point, px};
use kit::motion::Move;
use kit::theme::{CONTROL_RADIUS, Token, color};
use northroom_core::ffi::NrMotion;
use northroom_core::glyph::Glyph;
use northroom_core::sessions::conversation::ffi::Sends;
use northroom_core::sessions::conversation::layout::SAYS_MOVES;

/// The button of one box, as it comes or goes.
#[derive(Default)]
pub struct Arrival {
    /// The box it was last settled for, by its number, and whether that box had it.
    last: Option<(u64, bool)>,
    moves: Option<Move>,
}

impl Arrival {
    /// Box `number` has the button now, or not. It moves only where it was seen to change: not as
    /// a box first shows, nor as another conversation's takes its place.
    pub fn settle(&mut self, number: u64, there: bool) {
        let last = self.last.replace((number, there));
        if last == Some((number, there)) {
            return;
        }
        let changes = last == Some((number, !there)) && !kit::platform::reduce_motion();
        self.moves = changes.then(|| Move::entering(NrMotion::Popup));
    }

    /// `frame`, which what is left of the button is drawn in, as far aside as that still has to go.
    pub fn aside(&self, frame: Bounds<Pixels>, window: &Window) -> Bounds<Pixels> {
        let (Some(moves), Some((_, there))) = (&self.moves, self.last) else {
            return frame;
        };
        if moves.runs() {
            window.request_animation_frame();
        }
        let left = (SAYS_MOVES * moves.frame().slide) as f32;
        Bounds {
            origin: frame.origin + point(px(if there { left } else { -left }), px(0.0)),
            size: frame.size,
        }
    }

    /// Draws the button that `does` at `square`, with its `mark`: its ground is the theme's call to
    /// action (Primary in Settings), as the first run's button is, the text colour in a monochrome
    /// theme and a skin's accent in a skin. It has the corners of every control, as the box's other
    /// buttons are lit, with an arrow on it or the square that stands for stopping.
    pub fn paint(
        &self,
        does: Sends,
        square: Bounds<Pixels>,
        mark: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let shown = self
            .moves
            .as_ref()
            .map_or(1.0, |moves| moves.frame().opacity) as f32;
        let faded = |token| {
            let whole = color(token);
            whole.alpha(whole.a * shown)
        };
        let ink = faded(Token::CtaForeground);
        kit::draw::rounded(window, square, faded(Token::Cta), CONTROL_RADIUS);
        match does {
            Sends::Says => kit::icons::draw(window, cx, Glyph::ArrowUp, mark, ink),
            Sends::Stops => kit::draw::rounded(window, mark, ink, 2.0),
        }
    }
}
