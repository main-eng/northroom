//! The words in a message box that say what its agent is set to (`conversation::options`), as the
//! start box and a conversation's box both draw them and open their menu.

use super::Ask;
use super::microphone::placed;
use super::terminal::conversation::paint_part;
use gpui::{App, Bounds, Pixels, Window, point, px};
use kit::menu::{Menus, Run};
use kit::theme::{CONTROL_RADIUS, Token, mixed};
use northroom_core::menus::Menu;
use northroom_core::sessions::conversation::ffi::{Options, Which};
use northroom_core::sessions::conversation::options::menu_top;

/// Draws `options`, laid out in the view at `frame`, the word the pointer is `over` on a ground,
/// as the box's buttons light.
pub fn paint(
    options: &Options,
    frame: Bounds<Pixels>,
    over: Option<Which>,
    window: &mut Window,
    cx: &mut App,
) {
    let lit = options.words.iter().find(|word| over == Some(word.which));
    if let Some(word) = lit {
        let ground = mixed(Token::Foreground, 0.08);
        kit::draw::rounded(window, placed(&word.square, frame), ground, CONTROL_RADIUS);
    }
    let height = f64::from(f32::from(frame.size.height));
    paint_part(&options.marks(), frame.origin, height, window, cx);
}

/// Opens `menu` over a message box whose top, or that of what is over it, is `top` in the window,
/// its right edge at that of the `word` pressed.
pub fn opens(menu: Menu, word: Bounds<Pixels>, top: Pixels, run: Run) -> Ask {
    let left = word.right() - px(Menus::width_of(&menu));
    let height = f64::from(Menus::height_of(&menu));
    let top = menu_top(f64::from(f32::from(top)), height) as f32;
    Ask::Choices {
        menu,
        at: point(left.max(px(0.0)), px(top)),
        run,
    }
}
