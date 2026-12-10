//! A session's conversation, drawn in place of its terminal's grid when the core says it shows
//! as one (`sessions::conversation`). The core reads the agent's history, lays its parts out
//! and says what a press does; this draws the marks it lends, as a page's are drawn, and
//! scrolls them with the kit's scroller, whose offset the core answers each draw.

use crate::screens::page::marks;
use gpui::{
    App, Bounds, ContentMask, CursorStyle, Hitbox, Pixels, Point, ScrollEvent, Window, point, px,
};
use kit::lists::scroll::Scroller;
use kit::motion::now;
use kit::nr::{NrCardMark, NrRect};
use kit::theme::{Token, color};
use northroom_core::sessions::conversation::ffi::{
    PartShown, Pressed, conversation_forget, conversation_pressed, conversation_presses,
    conversation_shown,
};

/// The conversation a terminal's screen shows, when it shows one.
#[derive(Default)]
pub struct Shown {
    scroller: Scroller,
    /// Whether the conversation was drawn at the last draw, and not the terminal.
    shows: bool,
    /// Whether the pointer is over something a press acts on.
    presses: bool,
}

/// The marks a part lends and the frame of each.
fn lent(part: &PartShown) -> (&[NrCardMark], &[NrRect]) {
    if part.count == 0 {
        return (&[], &[]);
    }
    // SAFETY: the core lends `count` marks and as many frames until the conversation is next
    // asked for, which is the next draw.
    unsafe {
        (
            std::slice::from_raw_parts(part.marks, part.count),
            std::slice::from_raw_parts(part.bounds, part.count),
        )
    }
}

/// Draws the marks of `part` that are in a view `height` tall, the part's corner at `corner`
/// in the window and `top` under the view's top.
fn paint_part(
    part: &PartShown,
    corner: Point<Pixels>,
    height: f64,
    window: &mut Window,
    cx: &mut App,
) {
    let (marks, bounds) = lent(part);
    for (mark, frame) in marks.iter().zip(bounds) {
        let above = part.top + frame.y + frame.height < 0.0;
        let below = part.top + frame.y > height;
        if !above && !below {
            marks::paint(window, cx, mark, corner);
        }
    }
}

impl Shown {
    /// Whether the conversation was drawn at the last draw.
    pub fn shows(&self) -> bool {
        self.shows
    }

    /// Draws the conversation of terminal `number` in `bounds`. False when the terminal shows
    /// as itself, and nothing was drawn.
    pub fn paint(
        &mut self,
        number: u64,
        bounds: Bounds<Pixels>,
        hitbox: &Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) -> bool {
        let width = f64::from(f32::from(bounds.size.width));
        let height = f64::from(f32::from(bounds.size.height));
        let wanted = self.scroller.long_offset();
        let shown = conversation_shown(number, (width, height), wanted);
        self.shows = shown.is_some();
        let Some(shown) = shown else {
            return false;
        };
        kit::draw::fill(window, bounds, color(Token::Background));
        let corner = bounds.origin + point(px(shown.left as f32), px(0.0));
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for part in &shown.parts {
                let under = point(px(0.0), px(part.top as f32));
                paint_part(part, corner + under, height, window, cx);
            }
            paint_part(&shown.working, corner, height, window, cx);
        });
        self.scroller.set_long_extent(shown.view, shown.length);
        self.scroller.scroll_to_long(shown.offset);
        let moment = now();
        // The scrollbar fade animates frame by frame.
        if self.scroller.tick(moment) {
            window.request_animation_frame();
        }
        self.scroller.paint_bar(window, bounds, moment);
        let pointer = if self.presses {
            CursorStyle::PointingHand
        } else {
            CursorStyle::Arrow
        };
        window.set_cursor_style(pointer, hitbox);
        true
    }

    /// A wheel or trackpad event over the conversation. True when it scrolled.
    pub fn wheel(&mut self, event: &ScrollEvent) -> bool {
        self.scroller.wheel(event, now())
    }

    /// The pointer moved to `at` over the view at `bounds`. True when what is drawn changed:
    /// the scrollbar, or whether a press there would act.
    pub fn moved(&mut self, number: u64, at: Point<Pixels>, bounds: Bounds<Pixels>) -> bool {
        if self.scroller.is_held() || self.scroller.pointer(at, bounds, now()) {
            return true;
        }
        let (x, y) = within(at, bounds);
        let presses = kit::core::contains(&bounds, at) && conversation_presses(number, x, y);
        let changed = presses != self.presses;
        self.presses = presses;
        changed
    }

    /// A press at `at` over the view at `bounds`: on the scrollbar, or on the conversation.
    pub fn pressed(&mut self, number: u64, at: Point<Pixels>, bounds: Bounds<Pixels>) -> Pressed {
        if self.scroller.press(at, bounds, now()) {
            return Pressed::Changed;
        }
        let (x, y) = within(at, bounds);
        conversation_pressed(number, x, y)
    }

    /// The button was released. True when it let the scrollbar go.
    pub fn released(&mut self) -> bool {
        self.scroller.release(now())
    }

    /// Takes the conversation of terminal `number` off screen, as its view goes.
    pub fn forget(number: u64) {
        conversation_forget(number);
    }
}

/// Window point `at` from the top left corner of `bounds`.
fn within(at: Point<Pixels>, bounds: Bounds<Pixels>) -> (f64, f64) {
    (
        f64::from(f32::from(at.x - bounds.origin.x)),
        f64::from(f32::from(at.y - bounds.origin.y)),
    )
}
