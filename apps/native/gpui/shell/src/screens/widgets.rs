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
use kit::controls::{Frame, Rect};
use kit::draw::fill;
use kit::nr::{
    NrMenu, NrWindowLayout, divide_widgets, menu_widget, move_widget, pinned_widgets,
    resize_widgets,
};
use kit::theme::{Token, color, mixed};
use northroom_core::columns::{Resize, Widget};
use northroom_core::window::widgets::{self, DockSize, Panel, Side};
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Edge,
    Split(usize),
    Page(usize),
}

impl Part {
    fn cursor(self, window: &Window) -> Option<CursorStyle> {
        match self {
            Self::Edge => Some(CursorStyle::ResizeLeftRight),
            Self::Split(_) => Some(CursorStyle::ResizeUpDown),
            Self::Page(_) if window.modifiers().alt => Some(CursorStyle::OpenHand),
            Self::Page(_) => None,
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
            // Page hitboxes only observe. Controls, text selection and scrolls still
            // belong to the live page right up to the resize handles.
            let behavior = match part {
                Part::Page(_) => HitboxBehavior::Normal,
                _ => HitboxBehavior::BlockMouse,
            };
            hits.push((part, window.insert_hitbox(rect.bounds(), behavior)));
        };
        for (i, panel) in self.panels.iter().enumerate() {
            add(Part::Page(i), panel.page);
            if let Some(line) = panel.divider {
                add(
                    Part::Split(i),
                    Rect::new(self.stack.x, line.y - 3.0, self.stack.width, 7.0),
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
        cx.notify();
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

    fn press(&mut self, part: Part, event: &MouseDownEvent, cx: &mut Context<Self>) {
        let left = event.button == MouseButton::Left;
        let context = event.button == MouseButton::Right || (left && event.modifiers.control);
        if let Part::Page(i) = part {
            if context && !event.modifiers.alt {
                self.menu(i, event.position, cx);
                cx.stop_propagation();
                return;
            }
            if !event.modifiers.alt || context {
                return;
            }
        }
        if !left {
            return;
        }
        cx.stop_propagation();
        self.start_drag(part, event, cx);
    }

    fn start_drag(&mut self, part: Part, event: &MouseDownEvent, cx: &mut Context<Self>) {
        self.hover(None, cx);
        self.cancel();
        // A file can have gone away since the hitboxes were drawn.
        if let Part::Page(i) | Part::Split(i) = part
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
                self.dividing = widgets::divided(&press.before, i, press.before[i].top() + dy);
            }
            Part::Page(i) => {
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
        }
        cx.notify();
    }

    fn release(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.drag(at, Resize::Release, cx);
        let Some(press) = self.held.take() else {
            return;
        };
        match press.part {
            Part::Page(i) => {
                if let Some((to, side)) = self.target.take() {
                    move_widget(&self.pins[i].file.id, to, side);
                }
            }
            Part::Split(_) => {
                if let Some(weights) = self.dividing.take() {
                    divide_widgets(&weights);
                }
            }
            Part::Edge => {}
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
        let (side, pages) = pinned_widgets();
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
        if let Some(style) = part.cursor(window) {
            window.set_cursor_style(style, hit);
        }
    }
    let down = entity.clone();
    let parts = hits.clone();
    on_bubble(window, move |event: &MouseDownEvent, window, cx| {
        if let Some(part) = hovered(&parts, window) {
            down.update(cx, |widgets, cx| widgets.press(part, event, cx));
        }
    });
    let moving = entity.clone();
    on_bubble(window, move |event: &MouseMoveEvent, window, cx| {
        let over = hovered(&hits, window).filter(|part| !matches!(part, Part::Page(_)));
        moving.update(cx, |widgets, cx| {
            widgets.pointer_moved(event, over, cx);
        });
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
        let edge = self.edge_x() - if self.side == Side::Left { 1.0 } else { 0.0 };
        let line = Rect::new(edge, self.stack.y, 1.0, self.stack.height);
        // Panes of glass stand apart; only a line held or pointed at shows between them.
        let shows = |part| !kit::scene::live() || self.points_at(part);
        if shows(Part::Edge) {
            fill(window, line.bounds(), self.rule(Part::Edge));
        }
        for (i, panel) in self.panels.iter().enumerate() {
            if let Some(line) = panel.divider.filter(|_| shows(Part::Split(i))) {
                fill(window, line.bounds(), self.rule(Part::Split(i)));
            }
        }
        if let Some((to, side)) = self.target {
            self.paint_drop(to, side, window);
        }
    }

    fn points_at(&self, part: Part) -> bool {
        self.held.as_ref().is_some_and(|held| held.part == part) || self.pointed == Some(part)
    }

    fn rule(&self, part: Part) -> gpui::Hsla {
        if self.points_at(part) {
            color(Token::MutedForeground)
        } else {
            color(Token::Border)
        }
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
            part: Part::Page(from),
            ..
        }) = &self.held
        {
            let target = self.panels[to];
            let y = if to > *from {
                target.page.max_y() - 3.0
            } else {
                target.top()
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
                        painting.read(cx).paint(window);
                        listen(painting, hits, window);
                    },
                )
                .absolute()
                .size_full(),
            )
    }
}
