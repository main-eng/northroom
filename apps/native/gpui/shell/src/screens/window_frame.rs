//! The window's own frame where the system draws none (`northroom_core::window::own_frame`): the
//! buttons that close, minimise and zoom it, on Windows and on a Linux desktop that leaves the
//! frame to the app, and there the edges it is sized by. A Mac draws its buttons itself, over
//! whatever the window shows, so these are over every screen too, the first run's among them.
//!
//! A press acts as it is let go on the button it began on. Windows 11 shows its layouts for the
//! window while the pointer rests on the zoom button, once it is told where that is
//! (`WindowControlArea::Max`).

use super::{Ask, Screen, on_bubble};
use gpui::{
    App, Bounds, Context, CursorStyle, Decorations, EventEmitter, Hitbox, HitboxBehavior, Hsla,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Point, Render, ResizeEdge, Styled, Window, WindowControlArea, canvas, div,
};
use kit::core::{contains, frame, inset};
use kit::draw::oval;
use kit::icons::{self, Glyph};
use kit::nr::{NrWindowLayout, nr_quit_or_ask};
use kit::theme::{Token, mixed, named};
use northroom_core::window::own_frame::{Button, Pressed, Sides, buttons, sized_by};
use northroom_core::window::text_size;

/// The marks on the buttons, shown while the pointer is among them, and how dark they are.
const MARK: &str = "#000000";
const MARK_SHOWS: f32 = 0.6;
/// How much of a button's side is round its mark.
const MARK_INSET: f32 = 0.2;
/// How dark a button gets while it is held down.
const HELD_SHADE: f32 = 0.2;
/// A button of a window that is not the one in use: this much of the text's colour.
const RESTING: f32 = 0.2;

/// Whether the window's buttons are drawn here now: where the system draws none, but in full
/// screen, which has none anywhere.
fn draws_buttons(window: &Window) -> bool {
    let none = cfg!(target_os = "windows")
        || matches!(window.window_decorations(), Decorations::Client { .. })
        || northroom_core::script::get().draws_buttons;
    none && !window.is_fullscreen()
}

/// Whether the window's buttons stand at the title bar's left end, the system's or these.
pub fn has_buttons(window: &Window) -> bool {
    draws_buttons(window) || (cfg!(target_os = "macos") && !window.is_fullscreen())
}

/// The sides of the window that size it here. None where the system has edges of its own.
fn free_sides(window: &Window) -> Sides {
    match window.window_decorations() {
        Decorations::Client { tiling } if !window.is_fullscreen() && !window.is_maximized() => {
            Sides {
                top: !tiling.top,
                right: !tiling.right,
                bottom: !tiling.bottom,
                left: !tiling.left,
            }
        }
        _ => Sides::default(),
    }
}

#[derive(Default)]
pub struct WindowFrame {
    pressed: Pressed,
    pointer: Option<Point<Pixels>>,
}

impl EventEmitter<Ask> for WindowFrame {}

impl Screen for WindowFrame {
    fn reload(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
    }

    fn place(&mut self, _: Bounds<Pixels>, _: &NrWindowLayout, _: &mut Context<Self>) {}
}

fn points(at: Point<Pixels>) -> (f64, f64) {
    (f64::from(at.x), f64::from(at.y))
}

fn bounds(of: northroom_core::board::Frame) -> Bounds<Pixels> {
    frame(of.x as f32, of.y as f32, of.width as f32, of.height as f32)
}

/// What a press at `at` sizes the window by.
fn edge(at: Point<Pixels>, window: &Window) -> Option<ResizeEdge> {
    let size = window.viewport_size();
    let size = (f64::from(size.width), f64::from(size.height));
    let by = sized_by(points(at), size, free_sides(window))?;
    Some(match (by.top, by.bottom, by.left, by.right) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::TopRight,
        (true, ..) => ResizeEdge::Top,
        (_, true, true, _) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (_, true, ..) => ResizeEdge::Bottom,
        (_, _, true, _) => ResizeEdge::Left,
        _ => ResizeEdge::Right,
    })
}

fn cursor(edge: ResizeEdge) -> CursorStyle {
    match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    }
}

impl WindowFrame {
    fn mouse_down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left {
            return;
        }
        if draws_buttons(window)
            && self
                .pressed
                .press(points(event.position), text_size::shown())
        {
            cx.emit(Ask::Tooltip(None));
            cx.notify();
        } else if let Some(edge) = edge(event.position, window) {
            window.start_window_resize(edge);
        } else {
            return;
        }
        cx.stop_propagation();
    }

    fn mouse_up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        if event.button != MouseButton::Left || self.pressed.held().is_none() {
            return;
        }
        cx.stop_propagation();
        cx.notify();
        let acts = self
            .pressed
            .let_go(points(event.position), text_size::shown());
        match acts {
            // Closing the window quits, so it asks first as Quit does.
            Some(Button::Close) => {
                let said = kit::lists::rename::Said::of(&nr_quit_or_ask());
                cx.emit(Ask::Said(said));
            }
            Some(Button::Minimise) => window.minimize_window(),
            Some(Button::Zoom) => window.zoom_window(),
            None => {}
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        let over = |at: Point<Pixels>| {
            let among = draws_buttons(window) && contains(&bounds(buttons(text_size::shown())), at);
            (among, edge(at, window))
        };
        let before = self.pointer.replace(event.position);
        if before.map(over) != Some(over(event.position)) {
            cx.notify();
        }
    }

    fn paint(&self, zoom: Option<&Hitbox>, window: &mut Window, cx: &mut App) {
        // Off the window the pointer moves unseen, so its last place in it is no word of it.
        let pointer = self.pointer.filter(|_| window.is_window_hovered());
        if let Some(edge) = pointer.and_then(|at| edge(at, window)) {
            window.set_window_cursor_style(cursor(edge));
        }
        let Some(zoom) = zoom else {
            return;
        };
        window.insert_window_control_hitbox(WindowControlArea::Max, zoom.clone());
        let size = text_size::shown();
        let among = pointer.is_some_and(|at| contains(&bounds(buttons(size)), at));
        let among = among || self.pressed.held().is_some();
        for button in Button::ALL {
            let round = bounds(button.frame(size));
            oval(window, round, self.ground(button, among, window));
            if self.pressed.held() == Some(button) {
                oval(window, round, named(MARK).alpha(HELD_SHADE));
            }
            if among {
                let side = f32::from(round.size.width) * MARK_INSET;
                let mark = named(MARK).alpha(MARK_SHOWS);
                icons::draw(window, cx, glyph(button), inset(round, side, side), mark);
            }
        }
    }

    fn ground(&self, button: Button, among: bool, window: &Window) -> Hsla {
        if among || window.is_window_active() {
            named(button.colour())
        } else {
            mixed(Token::Foreground, RESTING)
        }
    }
}

fn glyph(button: Button) -> Glyph {
    match button {
        Button::Close => Glyph::Close,
        Button::Minimise => Glyph::Minus,
        Button::Zoom => Glyph::Plus,
    }
}

impl Render for WindowFrame {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let own = cx.entity();
        div().absolute().top_0().left_0().size_full().child(
            canvas(
                |_, window, _| {
                    draws_buttons(window).then(|| {
                        // What is under them is not pointed at through them.
                        let size = text_size::shown();
                        window.insert_hitbox(bounds(buttons(size)), HitboxBehavior::BlockMouse);
                        window
                            .insert_hitbox(bounds(Button::Zoom.frame(size)), HitboxBehavior::Normal)
                    })
                },
                move |_, zoom, window, cx| {
                    own.update(cx, |own, cx| own.paint(zoom.as_ref(), window, cx));
                    let frame = own.clone();
                    on_bubble(window, move |event: &MouseDownEvent, window, cx| {
                        frame.update(cx, |frame, cx| frame.mouse_down(event, window, cx));
                    });
                    let frame = own.clone();
                    on_bubble(window, move |event: &MouseUpEvent, window, cx| {
                        frame.update(cx, |frame, cx| frame.mouse_up(event, window, cx));
                    });
                    on_bubble(window, move |event: &MouseMoveEvent, window, cx| {
                        own.update(cx, |frame, cx| frame.mouse_move(event, window, cx));
                    });
                },
            )
            .size_full(),
        )
    }
}
