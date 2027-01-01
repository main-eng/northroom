//! The keys that run a command, on a cap as search shows them: 26 pt tall, its cap 22 with 4 px
//! corners. A press asks for others: then the cap is outlined, and says what to press in the
//! place of the keys. A command with none says so in muted words with no cap.

use super::placed;
use crate::core::inset;
use crate::draw::{rounded, stroke};
use crate::text::{draw_line, width};
use crate::theme::{Face, Token, color, mixed};
use gpui::{
    App, Bounds, Context, EventEmitter, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Render, Role, StatefulInteractiveElement, Styled, Window, canvas,
};

const HEIGHT: f32 = 26.0;
/// The cap's inset from the control's top and bottom, its corners and the words' inset in it.
const CAP_IN: f32 = 2.0;
const RADIUS: f32 = 4.0;
const WORDS_IN: f32 = 7.0;

fn face() -> Face {
    Face::sans(12.0, 500.0)
}

/// Emitted when a press is released over the keys.
pub struct Pressed;

#[derive(Clone)]
pub struct Keys {
    /// What the command is called.
    of: String,
    words: String,
    set: bool,
    asked: bool,
    hovered: bool,
    pressed: bool,
    pub frame: Bounds<Pixels>,
}

impl EventEmitter<Pressed> for Keys {}

impl Keys {
    /// The keys of the command called `of`, which `words` say: `set` when it has some, `asked`
    /// while others are asked for.
    pub fn new(of: String, words: String, set: bool, asked: bool) -> Self {
        Self {
            of,
            words,
            set,
            asked,
            hovered: false,
            pressed: false,
            frame: Bounds::default(),
        }
    }

    pub fn size(&self) -> (f32, f32) {
        (width(&self.words, face()) + 2.0 * WORDS_IN, HEIGHT)
    }

    pub fn place(&mut self, frame: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.frame = frame;
        cx.notify();
    }

    fn paint(&self, window: &mut Window, cx: &mut App) {
        let cap = inset(self.frame, 0.0, CAP_IN);
        let shade = match (self.set && !self.asked, self.hovered) {
            (true, true) => 0.16,
            (true, false) => 0.1,
            (false, true) => 0.08,
            (false, false) => 0.0,
        };
        if shade > 0.0 {
            rounded(window, cap, mixed(Token::Foreground, shade), RADIUS);
        }
        if self.asked {
            let edge = inset(cap, 0.5, 0.5);
            stroke(window, edge, color(Token::Ring), RADIUS - 0.5, 1.0);
        }
        let ink = if self.set || self.asked || self.hovered {
            Token::Foreground
        } else {
            Token::MutedForeground
        };
        let (x, y) = super::origin_of(self.frame);
        draw_line(
            window,
            cx,
            &self.words,
            face(),
            color(ink),
            x + WORDS_IN,
            y + 5.0,
            16.0,
            f32::MAX,
            None,
        );
    }
}

impl Render for Keys {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.clone();
        placed("keys", cx.entity_id(), self.frame)
            .role(Role::Button)
            .aria_label(format!("{}: {}", self.of, self.words))
            .on_hover(cx.listener(|keys, over: &bool, _, cx| {
                keys.hovered = *over;
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|keys, _, _, _| keys.pressed = true),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|keys, _, _, cx| {
                    if std::mem::take(&mut keys.pressed) {
                        cx.emit(Pressed);
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|keys, _, _, _| keys.pressed = false),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    // Paint at the core's frame, not the pixel-rounded layout.
                    move |_, (), window, cx| shown.paint(window, cx),
                )
                .size_full(),
            )
    }
}
