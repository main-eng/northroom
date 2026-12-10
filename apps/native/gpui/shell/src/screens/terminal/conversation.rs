//! A session's conversation, drawn in place of its terminal's grid when the core says it shows
//! as one (`sessions::conversation`). The core reads the agent's history, lays its parts out
//! and says what a press does; this draws the marks it lends, as a page's are drawn, and
//! scrolls them with the kit's scroller, whose offset the core answers each draw.
//!
//! Under it is the message box, the kit's field where the core places it: what is typed there
//! is said to the agent with Return (`conversation_say`), and Escape is pressed in the
//! terminal, which is how an agent is stopped.

use crate::screens::page::marks;
use gpui::{
    App, AppContext, Bounds, ContentMask, CursorStyle, Entity, FocusHandle, Focusable, Hitbox,
    Pixels, Point, ScrollEvent, Window, point, px, size,
};
use kit::controls::input::{Field, Ground, Keys, Placeholder, Shape};
use kit::lists::scroll::Scroller;
use kit::motion::now;
use kit::nr::{NrCardMark, NrRect};
use kit::theme::{Face, Token, color};
use northroom_core::sessions::conversation::ffi::{
    Message, PartShown, Pressed, conversation_forget, conversation_message,
    conversation_message_asks, conversation_pressed, conversation_presses, conversation_say,
    conversation_shown, conversation_stop,
};

/// The conversation a terminal's screen shows, when it shows one.
pub struct Shown {
    scroller: Scroller,
    /// Whether the conversation was drawn at the last draw, and not the terminal.
    shows: bool,
    /// Whether the pointer is over something a press acts on.
    presses: bool,
    /// Where the conversation was last drawn: the screen, down to the message box.
    room: Bounds<Pixels>,
    /// The message box, and what has the keys when it does.
    message: Entity<Field>,
    typing: FocusHandle,
}

/// `rect`, which the core gives from the top left corner of the view at `frame`, in the window.
fn in_window(rect: NrRect, frame: Bounds<Pixels>) -> Bounds<Pixels> {
    Bounds {
        origin: frame.origin + point(px(rect.x as f32), px(rect.y as f32)),
        size: size(px(rect.width as f32), px(rect.height as f32)),
    }
}

/// A view's width and height as the core takes them.
fn extent(frame: Bounds<Pixels>) -> (f64, f64) {
    (
        f64::from(f32::from(frame.size.width)),
        f64::from(f32::from(frame.size.height)),
    )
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
    /// A conversation not shown yet, with its message box. A check's pictures keep the caret.
    pub fn new(blinks: bool, window: &mut Window, cx: &mut App) -> Self {
        let asks = conversation_message_asks();
        let message = cx.new(|cx| {
            let mut field = Field::new(asks, "", window, cx);
            field.keys = Keys::Dialog;
            field.ground = Ground::Message;
            field.placeholder = Placeholder::Words(asks.to_owned());
            field.blinks = blinks;
            field
        });
        let typing = message.focus_handle(cx);
        Self {
            scroller: Scroller::default(),
            shows: false,
            presses: false,
            room: Bounds::default(),
            message,
            typing,
        }
    }

    /// Whether the conversation was drawn at the last draw.
    pub fn shows(&self) -> bool {
        self.shows
    }

    /// The message box.
    pub fn message(&self) -> &Entity<Field> {
        &self.message
    }

    /// What has the keys while the message box does.
    pub fn typing(&self) -> &FocusHandle {
        &self.typing
    }

    /// The message box of the screen at `frame`, as the core places it for the lines typed in
    /// it now.
    fn message_place(&self, frame: Bounds<Pixels>, cx: &App) -> Message {
        conversation_message(extent(frame), self.message.read(cx).line_count())
    }

    /// Puts the message box where the core places it in the screen at `frame`. Its lines are
    /// counted at the width it is given, so it is as tall as what is typed in the same draw.
    pub fn place_message(&self, frame: Bounds<Pixels>, cx: &mut App) {
        let wide = conversation_message(extent(frame), 1).words.width as f32;
        self.message.update(cx, |field, _| {
            field.words.size.width = px(wide);
        });
        let placed = self.message_place(frame, cx);
        let (at, words) = (
            in_window(placed.frame, frame),
            in_window(placed.words, frame),
        );
        self.message.update(cx, |field, cx| {
            field.shape = Shape::Wrapped {
                line_height: placed.line as f32,
            };
            field.face = Face::sans(placed.size as f32, 400.0);
            if field.frame != at || field.words != words {
                field.place(at, words, cx);
            }
        });
    }

    /// Says what is typed in the message box to the agent of terminal `number`, and empties
    /// the box. True when something was said.
    pub fn say(&self, number: u64, cx: &mut App) -> bool {
        let typed = self.message.read(cx).editing.content.clone();
        let said = conversation_say(number, &typed);
        if said {
            self.message
                .update(cx, |field, cx| field.set_content("", cx));
        }
        said
    }

    /// Presses Escape in terminal `number`: the agent stops what it does.
    pub fn stop(number: u64) {
        conversation_stop(number);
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
        // The conversation has the screen down to the message box.
        let over = self.message_place(bounds, cx).over as f32;
        let screen = bounds;
        let bounds = Bounds {
            origin: screen.origin,
            size: size(screen.size.width, px(over)),
        };
        let (width, height) = extent(bounds);
        let wanted = self.scroller.long_offset();
        let shown = conversation_shown(number, (width, height), wanted);
        self.shows = shown.is_some();
        let Some(shown) = shown else {
            return false;
        };
        self.room = bounds;
        kit::draw::fill(window, screen, color(Token::Background));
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

    /// The pointer moved to `at`. True when what is drawn changed: the scrollbar, or whether
    /// a press there would act.
    pub fn moved(&mut self, number: u64, at: Point<Pixels>) -> bool {
        let bounds = self.room;
        if self.scroller.is_held() || self.scroller.pointer(at, bounds, now()) {
            return true;
        }
        let (x, y) = within(at, bounds);
        let presses = kit::core::contains(&bounds, at) && conversation_presses(number, x, y);
        let changed = presses != self.presses;
        self.presses = presses;
        changed
    }

    /// A press at `at`: on the scrollbar, or on the conversation. One under it, on the
    /// message box or beside it, is not the conversation's.
    pub fn pressed(&mut self, number: u64, at: Point<Pixels>) -> Pressed {
        let bounds = self.room;
        if self.scroller.press(at, bounds, now()) {
            return Pressed::Changed;
        }
        if !kit::core::contains(&bounds, at) {
            return Pressed::Nothing;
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
