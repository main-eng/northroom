//! The window's widget stack. A pin reuses the live HTML screen and its sealed page host.
//! Moving a pin keeps that screen, including the page's input, scroll and JavaScript state.

use super::html::{Html, Place};
use super::{Ask, Screen, on_bubble};
use crate::script::probe::Probe;
use gpui::{
    App, AppContext, Bounds, Context, CursorStyle, Entity, EventEmitter, Hitbox, HitboxBehavior,
    IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Pixels,
    Point, Render, Styled, Window, canvas, div,
};
use kit::controls::{Frame, Rect, close};
use kit::core::{frame, inset};
use kit::draw::{fill, rounded};
use kit::icons::{self, Glyph};
use kit::nr::{
    NrWindowLayout, divide_widgets, move_widget, open_widget, remove_widget, resize_widgets,
    space_widgets, widget_words,
};
use kit::theme::{CONTROL_RADIUS, Face, Token, color, mixed};
use northroom_core::columns::{Resize, Widget};
use northroom_core::strings::key;
use northroom_core::window::widgets::{self, DockSize, Panel, Side};

/// Only Northroom's fixed token names and sRGB numbers enter this script. A live page can
/// opt into the skin, or keep all of its own colours. Nothing is written to its file.
pub(super) fn skin_script() -> String {
    use std::fmt::Write;
    let mut script = String::from("(() => { const root = document.documentElement;");
    for token in Token::ALL {
        let rgba = kit::theme::stated(token);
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

struct Pin {
    file: Widget,
    html: Entity<Html>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Edge,
    Split(usize),
    Header(usize),
    Open(usize),
    Close(usize),
}

impl Part {
    fn cursor(self) -> CursorStyle {
        match self {
            Self::Edge => CursorStyle::ResizeLeftRight,
            Self::Split(_) => CursorStyle::ResizeUpDown,
            Self::Header(_) => CursorStyle::OpenHand,
            Self::Open(_) | Self::Close(_) => CursorStyle::PointingHand,
        }
    }
}

struct Press {
    part: Part,
    start: Point<Pixels>,
    width: f64,
    before: Vec<Panel>,
}

#[derive(Default)]
pub struct Widgets {
    pins: Vec<Pin>,
    visible: bool,
    side: Side,
    room: Rect,
    stack: Rect,
    panels: Vec<Panel>,
    held: Option<Press>,
    pointed: Option<Part>,
    target: Option<(usize, Side)>,
    dividing: Option<Vec<f64>>,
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
        self.hover(None, cx);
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

    fn edge_x(&self) -> f64 {
        match self.side {
            Side::Right => self.stack.x,
            Side::Left => self.stack.max_x(),
        }
    }

    fn hitboxes(&self, window: &mut Window) -> Vec<(Part, Hitbox)> {
        let mut hits = Vec::new();
        let mut add = |part, rect: Rect| {
            hits.push((
                part,
                window.insert_hitbox(rect.bounds(), HitboxBehavior::BlockMouse),
            ));
        };
        for (i, panel) in self.panels.iter().enumerate() {
            add(Part::Header(i), panel.header);
            add(Part::Open(i), panel.open);
            add(Part::Close(i), panel.close);
            if i > 0 {
                add(
                    Part::Split(i),
                    Rect::new(self.stack.x, panel.header.y - 3.0, self.stack.width, 7.0),
                );
            }
        }
        add(
            Part::Edge,
            Rect::new(self.edge_x() - 3.0, self.stack.y, 7.0, self.stack.height),
        );
        hits
    }

    fn hover(&mut self, part: Option<Part>, cx: &mut Context<Self>) {
        if self.pointed == part {
            return;
        }
        self.pointed = part;
        let tip = part.and_then(|part| {
            let (rect, words) = match part {
                Part::Open(i) => (self.panels.get(i)?.open, key::MENU_OPEN_IN_NEW_TAB),
                Part::Close(i) => (self.panels.get(i)?.close, key::MENU_REMOVE_WIDGET),
                Part::Header(i) => (self.panels.get(i)?.header, key::WIDGET_DRAG),
                _ => return None,
            };
            Some((rect.bounds(), widget_words(words)))
        });
        cx.emit(Ask::Tooltip(tip));
        cx.notify();
    }

    fn press(&mut self, part: Part, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.hover(None, cx);
        self.cancel();
        // A file can have gone away since the hitboxes were drawn.
        if let Part::Open(i) | Part::Close(i) | Part::Header(i) | Part::Split(i) = part
            && (i >= self.pins.len() || i >= self.panels.len())
        {
            return;
        }
        match (event.click_count, part) {
            (2, Part::Edge) => resize_widgets(widgets::WIDTH, Resize::Release),
            (2, Part::Split(_)) => {
                divide_widgets(&vec![1.0; self.pins.len()]);
                cx.emit(Ask::Changed);
            }
            (2.., Part::Close(_) | Part::Open(_)) => {}
            _ => {
                self.held = Some(Press {
                    part,
                    start: event.position,
                    width: self.stack.width,
                    before: self.panels.clone(),
                })
            }
        }
        cx.notify();
    }

    fn drag(&mut self, at: Point<Pixels>, resize: Resize, cx: &mut Context<Self>) {
        let Some(press) = &self.held else { return };
        let dx = f64::from(at.x - press.start.x);
        let dy = f64::from(at.y - press.start.y);
        match press.part {
            Part::Edge => {
                let width = press.width + if self.side == Side::Left { dx } else { -dx };
                let size = DockSize {
                    width,
                    side: self.side,
                };
                resize_widgets(size.in_room(self.room.width), resize);
            }
            Part::Split(i) => {
                self.dividing = widgets::divided(&press.before, i, press.before[i].header.y + dy);
            }
            Part::Header(i) => {
                self.target = (dx.abs().max(dy.abs()) >= 4.0)
                    .then(|| {
                        widgets::drop_at(
                            self.room,
                            self.stack,
                            self.side,
                            &self.panels,
                            i,
                            f64::from(at.x),
                            f64::from(at.y),
                        )
                    })
                    .flatten();
            }
            Part::Open(_) | Part::Close(_) => {}
        }
        cx.notify();
    }

    fn release(&mut self, at: Point<Pixels>, over: Option<Part>, cx: &mut Context<Self>) {
        self.drag(at, Resize::Release, cx);
        let Some(press) = self.held.take() else {
            return;
        };
        match press.part {
            Part::Open(i) if over == Some(press.part) => open_widget(&self.pins[i].file.id),
            Part::Close(i) if over == Some(press.part) => remove_widget(&self.pins[i].file.id),
            Part::Header(i) => {
                if let Some((to, side)) = self.target.take() {
                    move_widget(&self.pins[i].file.id, to, side);
                }
            }
            Part::Split(_) => {
                if let Some(weights) = self.dividing.take() {
                    divide_widgets(&weights);
                }
            }
            Part::Open(_) | Part::Close(_) | Part::Edge => {}
        }
        cx.emit(Ask::Changed);
        cx.notify();
    }

    fn pointer_moved(
        &mut self,
        event: &MouseMoveEvent,
        over: Option<Part>,
        cx: &mut Context<Self>,
    ) {
        if self.held.is_some() && event.pressed_button == Some(MouseButton::Left) {
            self.drag(event.position, Resize::Drag, cx);
            cx.stop_propagation();
        } else {
            self.cancel();
            self.hover(over, cx);
        }
    }

    fn cancel(&mut self) {
        self.held = None;
        self.dividing = None;
        self.target = None;
    }
}

impl EventEmitter<Ask> for Widgets {}

impl Screen for Widgets {
    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (side, pages) = space_widgets();
        let Some(side) = side else {
            self.pins.retain(|pin| {
                pages
                    .iter()
                    .any(|file| file.id == pin.file.id && file.path == pin.file.path)
            });
            return;
        };
        if self.side != side || self.pins.iter().map(|pin| &pin.file).ne(&pages) {
            self.cancel();
            self.hover(None, cx);
        }
        self.side = side;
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
        let start = if laid.sidebar_hidden {
            0.0
        } else {
            laid.sidebar.width
        };
        let dock = &laid.widgets;
        self.stack = Rect::new(dock.x, dock.y, dock.width, dock.height);
        self.room = Rect::new(start, dock.y, laid.content.width - start, dock.height);
        let weights = self
            .dividing
            .clone()
            .unwrap_or_else(|| self.pins.iter().map(|pin| pin.file.weight).collect());
        let panels = widgets::panels(self.stack, self.side, &weights);
        if panels != self.panels {
            self.panels = panels;
            cx.notify();
        }
        for (panel, pin) in self.panels.iter().zip(&self.pins) {
            pin.html
                .update(cx, |html, cx| html.place(panel.page.bounds(), laid, cx));
        }
    }

    fn probe(&self, probe: &mut Probe, window: &Window, cx: &App) {
        if self.has_keys(window, cx) {
            probe.keys = "WidgetView".to_owned();
        }
    }
}

fn hovered(hits: &[(Part, Hitbox)], window: &Window) -> Option<Part> {
    hits.iter()
        .rev()
        .find(|(_, hit)| hit.is_hovered(window))
        .map(|(part, _)| *part)
}

fn listen(entity: Entity<Widgets>, hits: Vec<(Part, Hitbox)>, window: &mut Window) {
    for (part, hit) in &hits {
        window.set_cursor_style(part.cursor(), hit);
    }
    let down = entity.clone();
    let parts = hits.clone();
    on_bubble(window, move |event: &MouseDownEvent, window, cx| {
        if event.button == MouseButton::Left
            && let Some(part) = hovered(&parts, window)
        {
            down.update(cx, |widgets, cx| widgets.press(part, event, cx));
            cx.stop_propagation();
        }
    });
    let moving = entity.clone();
    let parts = hits.clone();
    on_bubble(window, move |event: &MouseMoveEvent, window, cx| {
        let over = hovered(&parts, window);
        moving.update(cx, |widgets, cx| {
            widgets.pointer_moved(event, over, cx);
        });
    });
    on_bubble(window, move |event: &MouseUpEvent, window, cx| {
        if event.button == MouseButton::Left && entity.read(cx).held.is_some() {
            let over = hovered(&hits, window);
            entity.update(cx, |widgets, cx| widgets.release(event.position, over, cx));
            cx.stop_propagation();
        }
    });
}

impl Widgets {
    fn paint(&self, window: &mut Window, cx: &mut Context<Self>) {
        let edge = self.edge_x() - if self.side == Side::Left { 1.0 } else { 0.0 };
        let line = Rect::new(edge, self.stack.y, 1.0, self.stack.height);
        fill(window, line.bounds(), self.rule(Part::Edge));
        for (i, panel) in self.panels.iter().enumerate() {
            self.paint_header(i, panel, window, cx);
        }
        if let Some((to, side)) = self.target {
            self.paint_drop(to, side, window);
        }
    }

    fn rule(&self, part: Part) -> gpui::Hsla {
        if self.held.as_ref().is_some_and(|p| p.part == part) || self.pointed == Some(part) {
            color(Token::MutedForeground)
        } else {
            color(Token::Border)
        }
    }

    fn paint_header(&self, i: usize, panel: &Panel, window: &mut Window, cx: &mut App) {
        let header = panel.header.bounds();
        kit::materials::lay(window, northroom_core::skin::Surface::Sidebar, header);
        fill(window, header, color(Token::Sidebar));
        if i > 0 {
            let split = Rect {
                height: 1.0,
                ..panel.header
            };
            fill(window, split.bounds(), self.rule(Part::Split(i)));
        }
        let x = panel.header.x as f32;
        let y = panel.header.y as f32;
        let grip = frame(x + 7.0, y + 9.0, 14.0, 14.0);
        let ink = color(Token::MutedForeground);
        icons::draw(window, cx, Glyph::DotsSixVertical, grip, ink);
        let title = self.pins[i].file.title();
        kit::text::draw_line(
            window,
            cx,
            &title,
            Face::sans(13.0, 500.0),
            color(Token::Foreground),
            x + 26.0,
            y,
            panel.header.height as f32,
            (panel.open.x as f32 - x - 32.0).max(0.0),
            None,
        );
        let open = panel.open.bounds();
        if self.pointed == Some(Part::Open(i)) {
            rounded(window, open, mixed(Token::Foreground, 0.08), CONTROL_RADIUS);
        }
        icons::draw(
            window,
            cx,
            Glyph::ArrowSquareOut,
            inset(open, 4.5, 4.5),
            ink,
        );
        close::draw(
            window,
            cx,
            panel.close.bounds(),
            close::State::of(self.pointed == Some(Part::Close(i))),
            close::Shown::REST,
        );
    }

    fn paint_side(&self, side: Side, window: &mut Window) {
        let x = if side == Side::Left {
            self.room.x
        } else {
            self.room.max_x() - self.stack.width
        };
        let target = Rect { x, ..self.stack };
        fill(window, target.bounds(), mixed(Token::Foreground, 0.12));
        let edge = if side == Side::Left {
            target.max_x() - 2.0
        } else {
            x
        };
        fill(
            window,
            Rect::new(edge, target.y, 2.0, target.height).bounds(),
            color(Token::Foreground),
        );
    }

    fn paint_drop(&self, to: usize, side: Side, window: &mut Window) {
        if side != self.side {
            self.paint_side(side, window);
        } else if let Some(Press {
            part: Part::Header(from),
            ..
        }) = &self.held
        {
            let target = self.panels[to];
            let y = if to > *from {
                target.page.max_y() - 3.0
            } else {
                target.header.y
            };
            let line = Rect::new(self.stack.x, y, self.stack.width, 3.0);
            fill(window, line.bounds(), color(Token::Foreground));
        }
    }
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
                        painting.update(cx, |widgets, cx| widgets.paint(window, cx));
                        listen(painting, hits, window);
                    },
                )
                .absolute()
                .size_full(),
            )
    }
}
