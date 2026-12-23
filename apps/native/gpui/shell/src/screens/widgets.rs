//! Home's widgets, on their grid. A pin reuses the live HTML screen and its sealed page host.
//! Moving a pin keeps that screen, including the page's input, scroll and JavaScript state.

use super::html::{Html, Place};
use super::{Ask, Screen, on_bubble};
use crate::script::probe::Probe;
use gpui::{
    App, AppContext, Bounds, Context, CursorStyle, Entity, EventEmitter, Hitbox, HitboxBehavior,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Point, Render, Styled, Window, canvas, div,
};
use kit::controls::{Frame, Rect};
use kit::draw::{rounded, stroke};
use kit::nr::{NrMenu, NrWindowLayout, menu_widget, move_widget, pinned_widgets};
use kit::theme::{Token, color, mixed};
use northroom_core::columns::Widget;
use northroom_core::window::widgets::{self, Size};
use std::rc::Rc;

/// Only Northroom's fixed token names and sRGB numbers enter this script. A live page can
/// opt into the skin, or keep all of its own colours. Nothing is written to its file.
pub(super) fn skin_script() -> String {
    use std::fmt::Write;
    let mut script = String::from("(() => { const root = document.documentElement;");
    let glass = kit::scene::live();
    for token in Token::ALL {
        let mut rgba = kit::theme::stated(token);
        if glass {
            rgba = on_glass(token, rgba);
        }
        let byte = |value: f32| (value * 255.0).round() as u8;
        let [r, g, b, a] = [rgba.r, rgba.g, rgba.b, rgba.a].map(byte);
        let name = token.name();
        let _ = write!(
            script,
            "root.style.setProperty('--nr-{name}', '#{r:02x}{g:02x}{b:02x}{a:02x}');"
        );
    }
    script.push_str("root.setAttribute('data-nr-widget',''); return null; })()");
    script
}

/// `token` for a page pinned over the skin's glass: a page's ground is the glass itself, and what
/// stands out from it is a little of the text's colour, so any page that takes the skin's colours
/// is of glass without knowing of it.
fn on_glass(token: Token, color: gpui::Rgba) -> gpui::Rgba {
    let share = match token {
        Token::Background | Token::Panel => return gpui::Rgba { a: 0.0, ..color },
        Token::Card | Token::PanelHeader => 0.05,
        Token::Muted | Token::Frame | Token::Secondary | Token::Input | Token::Field => 0.08,
        Token::Accent => 0.12,
        _ => return color,
    };
    gpui::Rgba {
        a: share,
        ..kit::theme::stated(Token::Foreground)
    }
}

struct Pin {
    file: Widget,
    html: Entity<Html>,
}

/// A widget held with Option, by its place, and where it was taken.
struct Press {
    at: usize,
    start: Point<Pixels>,
}

#[derive(Default)]
pub struct Widgets {
    pins: Vec<Pin>,
    visible: bool,
    tiles: Vec<Rect>,
    held: Option<Press>,
    /// The place the held widget takes if it is let go now.
    target: Option<usize>,
}

impl Widgets {
    pub fn visible_pages(&self) -> impl Iterator<Item = &Entity<Html>> {
        self.pins
            .iter()
            .filter(|_| self.visible)
            .map(|pin| &pin.html)
    }

    pub fn hide(&mut self, cx: &mut Context<Self>) {
        if !self.visible {
            return;
        }
        for page in self.visible_pages() {
            page.read(cx).hide();
        }
        self.visible = false;
        self.cancel();
        cx.notify();
    }

    pub fn has_keys(&self, window: &Window, cx: &App) -> bool {
        self.visible_pages().any(|page| {
            page.read(cx)
                .keys(cx)
                .is_some_and(|keys| keys.is_focused(window))
        })
    }

    fn screen(&self, file: Widget, window: &mut Window, cx: &mut Context<Self>) -> Pin {
        let kept = self
            .pins
            .iter()
            .find(|pin| pin.file.id == file.id && pin.file.path == file.path);
        let html = if let Some(pin) = kept {
            pin.html.update(cx, |html, cx| html.reload(window, cx));
            pin.html.clone()
        } else {
            cx.new(|cx| Html::new(&file.path.to_string_lossy(), Place::Widget, window, cx))
        };
        Pin { file, html }
    }

    /// These only observe. Controls, text selection and scrolls still belong to the live page.
    fn hitboxes(&self, window: &mut Window) -> Vec<Hitbox> {
        let mut over = |tile: &Rect| window.insert_hitbox(tile.bounds(), HitboxBehavior::Normal);
        self.tiles.iter().map(&mut over).collect()
    }

    fn menu(&self, index: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(pin) = self.pins.get(index) else {
            return;
        };
        let file = pin.file.id.clone();
        cx.emit(Ask::Menu {
            which: NrMenu::Widget,
            again: Rc::new(move |_| menu_widget(&file)),
            at,
            below: false,
        });
    }

    fn press(&mut self, at: usize, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let left = event.button == MouseButton::Left;
        let context = event.button == MouseButton::Right || (left && event.modifiers.control);
        if context && !event.modifiers.alt {
            self.menu(at, event.position, cx);
            cx.stop_propagation();
        } else if left && !context && event.modifiers.alt && at < self.pins.len() {
            // A file can have gone away since the hitboxes were drawn.
            self.held = Some(Press {
                at,
                start: event.position,
            });
            self.target = None;
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn drag(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(press) = &self.held else { return };
        let moved = |to: Pixels, from: Pixels| f64::from(to - from).abs();
        let far = moved(at.x, press.start.x).max(moved(at.y, press.start.y)) >= 4.0;
        let (x, y) = (f64::from(at.x), f64::from(at.y));
        let target = far.then(|| widgets::drop_at(&self.tiles, press.at, x, y));
        self.target = target.flatten();
        cx.notify();
    }

    fn release(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag(at, cx);
        let (held, target) = (self.held.take(), self.target.take());
        let pin = held.and_then(|held| self.pins.get(held.at));
        if let (Some(pin), Some(to)) = (pin, target) {
            move_widget(&pin.file.id, to);
            cx.emit(Ask::Changed);
        }
        cx.notify();
    }

    fn pointer_moved(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if self.held.is_none() {
            return;
        }
        if event.pressed_button == Some(MouseButton::Left) {
            self.drag(event.position, cx);
            cx.stop_propagation();
        } else {
            self.cancel();
            cx.notify();
        }
    }

    fn cancel(&mut self) {
        self.held = None;
        self.target = None;
    }
}

impl EventEmitter<Ask> for Widgets {}

impl Screen for Widgets {
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (shows, pages) = pinned_widgets();
        if !shows {
            self.pins.retain(|pin| {
                pages
                    .iter()
                    .any(|file| file.id == pin.file.id && file.path == pin.file.path)
            });
            return;
        }
        if self.pins.iter().map(|pin| &pin.file).ne(&pages) {
            self.cancel();
        }
        self.pins = pages
            .into_iter()
            .map(|page| self.screen(page, window, cx))
            .collect();
        cx.notify();
    }

    fn place(&mut self, _: Bounds<Pixels>, laid: &NrWindowLayout, cx: &mut Context<Self>) {
        if !self.visible {
            self.visible = true;
            cx.notify();
        }
        let home = &laid.widgets;
        let room = Rect::new(home.x, home.y, home.width, home.height);
        let sizes: Vec<Size> = self.pins.iter().map(|pin| pin.file.size).collect();
        let tiles = widgets::tiles(room, laid.widgets_middle, &sizes);
        if tiles != self.tiles {
            self.tiles = tiles;
            cx.notify();
        }
        for (tile, pin) in self.tiles.iter().zip(&self.pins) {
            pin.html
                .update(cx, |html, cx| html.place(tile.bounds(), laid, cx));
        }
    }

    fn probe(&self, probe: &mut Probe, window: &Window, cx: &App) {
        if self.has_keys(window, cx) {
            probe.keys = "WidgetView".to_owned();
        }
    }
}

fn listen(entity: Entity<Widgets>, hits: Vec<Hitbox>, window: &mut Window) {
    if window.modifiers().alt {
        for hit in &hits {
            window.set_cursor_style(CursorStyle::OpenHand, hit);
        }
    }
    let down = entity.clone();
    on_bubble(window, move |event: &MouseDownEvent, window, cx| {
        if let Some(at) = hits.iter().position(|hit| hit.is_hovered(window)) {
            down.update(cx, |widgets, cx| widgets.press(at, event, cx));
        }
    });
    let moving = entity.clone();
    on_bubble(window, move |event: &MouseMoveEvent, _, cx| {
        moving.update(cx, |widgets, cx| widgets.pointer_moved(event, cx));
    });
    on_bubble(window, move |event: &MouseUpEvent, _, cx| {
        if event.button == MouseButton::Left && entity.read(cx).held.is_some() {
            entity.update(cx, |widgets, cx| widgets.release(event.position, cx));
            cx.stop_propagation();
        }
    });
}

impl Widgets {
    fn paint(&self, window: &mut Window) {
        let radius = kit::scene::RADIUS;
        if !kit::scene::live() {
            for tile in &self.tiles {
                round_corners(tile.bounds(), radius, window);
            }
        }
        if let Some(tile) = self.target.and_then(|to| self.tiles.get(to)) {
            let place = kit::scene::inset(window, tile.bounds());
            rounded(window, place, mixed(Token::Foreground, 0.12), radius);
            let edge = kit::core::inset(place, 1.0, 1.0);
            stroke(window, edge, color(Token::Foreground), radius - 1.0, 2.0);
        }
    }
}

/// A page's hole in the window is square. This lays the ground over the hole's corners and an
/// edge along the rounded page. Glass has a rim of its own, and a skin's flat picture, which
/// shows through the ground, keeps its corners.
fn round_corners(page: Bounds<Pixels>, radius: f32, window: &mut Window) {
    let ground = color(Token::Ground);
    if ground.a >= 1.0 {
        // From a corner to its curve is √2 − 1 of the radius. A stroke is centred on its path.
        let over = (radius * 0.42).ceil();
        let around = kit::core::inset(page, -over / 2.0, -over / 2.0);
        stroke(window, around, ground, radius + over / 2.0, over);
    }
    let edge = kit::core::inset(page, 0.5, 0.5);
    stroke(window, edge, color(Token::Border), radius - 0.5, 1.0);
}

impl Render for Widgets {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let placing = cx.entity();
        let painting = cx.entity();
        div()
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .children(self.visible_pages().cloned())
            .child(
                canvas(
                    move |_, window, cx| placing.read(cx).hitboxes(window),
                    move |_, hits, window, cx| {
                        painting.read(cx).paint(window);
                        listen(painting, hits, window);
                    },
                )
                .absolute()
                .size_full(),
            )
    }
}
