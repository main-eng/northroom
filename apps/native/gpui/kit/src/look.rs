//! A picture large over the window, for a press on one the person sent in a conversation: it is
//! no file of the drive, so it has no tab to open in. It is whole, in the window's middle and
//! no larger than it is, on a darker veil than a dialog's. A press anywhere, Escape or Space
//! puts it away, as in Quick Look.

use crate::core::{frame, inset};
use crate::dialog::veil;
use crate::draw::{cover, rounded};
use crate::lists::thumbs::picture_file;
use crate::theme::{Token, color};
use gpui::{
    App, Bounds, Context, Corners, EventEmitter, FocusHandle, HitboxBehavior, IntoElement,
    KeyDownEvent, MouseDownEvent, Pixels, Render, Window, canvas, div, point, prelude::*, px, size,
};
use northroom_core::sessions::conversation::ffi::Looked;

/// How much of the window the veil takes, the room left at the picture's sides, and its corners.
const VEIL: f32 = 0.8;
const AROUND: f32 = 48.0;
const RADIUS: f32 = 10.0;

/// The person put the picture away.
pub struct Closed;

pub struct Look {
    looked: Looked,
    keys: FocusHandle,
}

impl EventEmitter<Closed> for Look {}

impl Look {
    /// Shows `looked`, with the keys.
    pub fn open(looked: Looked, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let keys = cx.focus_handle();
        window.focus(&keys, cx);
        Self { looked, keys }
    }

    /// The picture's own name, for a check.
    pub fn path(&self) -> &str {
        &self.looked.path
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if matches!(event.keystroke.key.as_str(), "escape" | "space") {
            cx.emit(Closed);
        }
        cx.stop_propagation();
    }

    fn paint(&self, window: &mut Window) {
        let view = window.viewport_size();
        let whole = frame(0.0, 0.0, f32::from(view.width), f32::from(view.height));
        window.paint_quad(gpui::fill(whole, veil(VEIL)));
        let shown = shown(self.looked.size, inset(whole, AROUND, AROUND));
        let longest = f32::from(shown.size.width.max(shown.size.height));
        let pixels = (longest * window.scale_factor()).ceil() as u32;
        // What the conversation draws shows at once, and all of it as soon as it is read.
        let path = &self.looked.path;
        let read = picture_file(path, pixels).or_else(|| picture_file(path, self.looked.drawn));
        if let Some(image) = read {
            rounded(window, shown, color(Token::Muted), RADIUS);
            cover(window, &image, shown, Corners::all(px(RADIUS)));
        }
    }
}

/// Where a picture of so many pixels is shown in `room`: whole, in its middle, and no larger
/// than a point for each of its pixels, as a conversation draws it.
fn shown((wide, tall): (u32, u32), room: Bounds<Pixels>) -> Bounds<Pixels> {
    let (wide, tall) = (wide.max(1) as f32, tall.max(1) as f32);
    let (most_wide, most_tall) = (f32::from(room.size.width), f32::from(room.size.height));
    let scale = (most_wide / wide).min(most_tall / tall).clamp(0.0, 1.0);
    let shown = size(px(wide * scale), px(tall * scale));
    let middle = room.center();
    Bounds {
        origin: point(middle.x - shown.width / 2.0, middle.y - shown.height / 2.0),
        size: shown,
    }
}

impl Render for Look {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let look = cx.entity();
        let layer = div()
            .id("look")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .track_focus(&self.keys)
            .on_key_down(cx.listener(Self::key_down))
            .on_any_mouse_down(cx.listener(|_, _: &MouseDownEvent, _, cx| {
                cx.emit(Closed);
                cx.stop_propagation();
            }))
            .child(
                canvas(
                    |bounds, window, _| {
                        window.insert_hitbox(bounds, HitboxBehavior::BlockMouse);
                    },
                    move |_, (), window, cx: &mut App| look.read(cx).paint(window),
                )
                .size_full(),
            );
        crate::popover::layer(layer, crate::popover::Layer::Dialog)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_whole_in_the_middle_and_never_enlarged() {
        let room = frame(48.0, 48.0, 1184.0, 704.0);
        // One across is as wide as the room, and a phone's screenshot as tall.
        assert_eq!(shown((2368, 704), room), frame(48.0, 224.0, 1184.0, 352.0));
        assert_eq!(shown((1200, 2400), room), frame(464.0, 48.0, 352.0, 704.0));
        assert_eq!(shown((40, 20), room), frame(620.0, 390.0, 40.0, 20.0));
        // A window with no room for it shows nothing, and nothing fails.
        let none = shown((40, 20), frame(48.0, 48.0, -10.0, -10.0));
        assert_eq!((none.size.width, none.size.height), (px(0.0), px(0.0)));
    }
}
