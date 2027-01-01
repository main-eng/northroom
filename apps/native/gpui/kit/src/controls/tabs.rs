//! The names of Settings' pages side by side, in the page's title type on a 28 pt line and 20 pt
//! apart. The page shown is in the text colour and the others are muted, brighter under the
//! pointer.

use super::placed;
use crate::core::frame;
use crate::text::{draw_line, width};
use crate::theme::{Face, Token, color};
use gpui::{
    App, Bounds, Context, EventEmitter, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Render, Role, StatefulInteractiveElement, Styled, Window, canvas,
};

const HEIGHT: f32 = 28.0;
const GAP: f32 = 20.0;

fn face() -> Face {
    Face::sans(20.0, 600.0)
}

/// The place of the page pressed.
pub struct Picked(pub usize);

pub struct Tabs {
    labels: Vec<String>,
    selected: usize,
    hovered: Option<usize>,
    frame: Bounds<Pixels>,
}

impl EventEmitter<Picked> for Tabs {}

impl Tabs {
    pub fn new(labels: Vec<String>, selected: usize) -> Self {
        Self {
            labels,
            selected,
            hovered: None,
            frame: Bounds::default(),
        }
    }

    /// Each name's left end and width.
    fn spans(&self) -> Vec<(f32, f32)> {
        let mut left = 0.0;
        let spans = self.labels.iter().map(|label| {
            let span = (left, width(label, face()));
            left += span.1 + GAP;
            span
        });
        spans.collect()
    }

    pub fn size(&self) -> (f32, f32) {
        let end = self.spans().last().map_or(0.0, |(left, wide)| left + wide);
        (end, HEIGHT)
    }

    pub fn place(&mut self, frame: Bounds<Pixels>, cx: &mut Context<Self>) {
        self.frame = frame;
        cx.notify();
    }

    fn paint(&self, index: usize, window: &mut Window, cx: &mut App, at: Bounds<Pixels>) {
        let lit = index == self.selected || self.hovered == Some(index);
        let ink = color(if lit {
            Token::Foreground
        } else {
            Token::MutedForeground
        });
        let (x, y) = super::origin_of(at);
        let label = &self.labels[index];
        draw_line(window, cx, label, face(), ink, x, y, HEIGHT, f32::MAX, None);
    }
}

impl Render for Tabs {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (x, y) = super::origin_of(self.frame);
        let names = self.spans().into_iter().enumerate().map(|(index, span)| {
            let tabs = cx.entity();
            let (left, wide) = span;
            gpui::div()
                .id(("tab", index))
                .role(Role::Tab)
                .aria_label(self.labels[index].clone())
                .absolute()
                .left(gpui::px(left))
                .w(gpui::px(wide))
                .h(gpui::px(HEIGHT))
                .on_hover(cx.listener(move |tabs, over: &bool, _, cx| {
                    if *over {
                        tabs.hovered = Some(index);
                    } else if tabs.hovered == Some(index) {
                        tabs.hovered = None;
                    }
                    cx.notify();
                }))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |tabs, _, _, cx| {
                        if index != tabs.selected {
                            cx.emit(Picked(index));
                        }
                    }),
                )
                .child(
                    canvas(
                        |_, _, _| (),
                        // Paint at the core's frame, not the pixel-rounded layout.
                        move |_, (), window, cx| {
                            let at = frame(x + left, y, wide, HEIGHT);
                            tabs.update(cx, |tabs, cx| tabs.paint(index, window, cx, at));
                        },
                    )
                    .size_full(),
                )
        });
        let names: Vec<_> = names.collect();
        placed("tabs", cx.entity_id(), self.frame).children(names)
    }
}
