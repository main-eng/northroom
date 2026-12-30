//! The sidebar's foot, under the tree and the sessions list: the name of the computer whose
//! drive the window shows (`menus::ffi::computer_shown`) and the button of the app's menu, laid
//! out by the core (`window::foot`) in the columns of the rows above.
//!
//! A press on the name opens the menu of the computers over it, or, with no other computer to go
//! to, the app's, as the button does. A dot on the screen beside the name says a session needs
//! the person on a computer that is not shown. A name too long for its room is cut before what
//! stands in the way of its computer ("Tanners-Mac… · Out of reach"), and its tooltip says it all.

use super::title_bar::{fade, paint_needs_you};
use super::{Ask, on_bubble, on_bubble_over};
use gpui::{
    Bounds, Context, EventEmitter, Hitbox, HitboxBehavior, IntoElement, MouseButton,
    MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Point, Render, Styled, Window, canvas,
    point, px,
};
use kit::core::{contains, frame, inset, offset};
use kit::draw::{fill, rounded};
use kit::icons::{self, Glyph};
use kit::menu::{Again, Menus, Opens};
use kit::nr::{ComputerShown, NrMenu, computer_shown, menu_app, menu_computers};
use kit::text::{cut_keeping, draw_line, width};
use kit::theme::{CONTROL_RADIUS, Face, Token, color, mixed};
use northroom_core::board::Frame;
use northroom_core::menus::{app, computers};
use northroom_core::window::foot::{self, Listed, Part};
use std::rc::Rc;

/// The glyph's inset in its button.
const GLYPH_INSET: f32 = 6.0;
const LINE_HEIGHT: f32 = 16.0;

#[derive(Default)]
pub struct Foot {
    shown: ComputerShown,
    frame: Bounds<Pixels>,
    /// What the pointer is on.
    over: Option<Part>,
    /// What the window's tooltip was last told to be of. Apart from `over`, which a frame drawn
    /// with something in front of the foot finds out before the pointer moves.
    hinted: Option<Part>,
}

impl Foot {
    /// Reads what the foot says from the core.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let shown = computer_shown();
        if self.shown != shown {
            self.shown = shown;
            cx.notify();
        }
    }

    /// Places the foot at `frame`, `window::foot::HEIGHT` tall.
    pub fn place(&mut self, frame: Bounds<Pixels>, cx: &mut Context<Self>) {
        if self.frame != frame {
            self.frame = frame;
            cx.notify();
        }
    }

    /// The window point at the middle of what is called `name`, for a check: the button of the
    /// app's menu, or the computer by its name.
    pub fn point_of(&self, name: &str) -> Option<Point<Pixels>> {
        let part = match name {
            app::MENU => Part::Menu,
            _ if name == self.shown.title => Part::Computer,
            _ => return None,
        };
        Some(self.frame_of(part).center())
    }

    fn laid(&self) -> foot::Foot {
        foot::Foot::of(f64::from(self.frame.size.width))
    }

    /// Converts a frame of the core's, from the foot's top left, to the window's.
    fn in_window(&self, at: &Frame) -> Bounds<Pixels> {
        let (x, y) = (at.x as f32, at.y as f32);
        let local = frame(x, y, at.width as f32, at.height as f32);
        let origin = self.frame.origin;
        offset(local, f32::from(origin.x), f32::from(origin.y))
    }

    fn frame_of(&self, part: Part) -> Bounds<Pixels> {
        let laid = self.laid();
        self.in_window(match part {
            Part::Computer => &laid.computer,
            Part::Menu => &laid.menu,
        })
    }

    fn part_at(&self, at: Point<Pixels>) -> Option<Part> {
        let local = at - self.frame.origin;
        let on = contains(&self.frame, at);
        on.then(|| self.laid().part_at(f64::from(local.x), f64::from(local.y)))?
    }

    /// What the tooltip over `part` says: the whole of a name that is cut, else what a press
    /// opens.
    fn says(&self, part: Part) -> String {
        let room = self.laid().name_width as f32;
        if part == Part::Computer && width(&self.shown.title, name_face()) > room {
            return self.shown.title.clone();
        }
        let words = match part.opens(self.shown.others) {
            Listed::Computers => computers::COMPUTER,
            Listed::App => app::MENU,
        };
        words.to_owned()
    }

    /// The pointer went to `over`, or the foot went from under it (`None`). The window is told of
    /// the tooltip once for each change: the pointer moves over other controls too, whose tooltips
    /// are not the foot's to hide.
    pub fn point_at(&mut self, over: Option<Part>, cx: &mut Context<Self>) {
        if self.over != over {
            self.over = over;
            cx.notify();
        }
        if self.hinted != over {
            self.hinted = over;
            cx.emit(Ask::Tooltip(
                over.map(|part| (self.frame_of(part), self.says(part))),
            ));
        }
    }

    fn mouse_down(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        cx.stop_propagation();
        cx.emit(Ask::Tooltip(None));
        let part = self.part_at(event.position);
        let Some(part) = part.filter(|_| event.button == MouseButton::Left) else {
            return;
        };
        let listed = part.opens(self.shown.others);
        let (which, again): (NrMenu, Again) = match listed {
            Listed::Computers => (NrMenu::Computers, Rc::new(|_| menu_computers())),
            Listed::App => (NrMenu::App, Rc::new(|_| menu_app())),
        };
        let wide = f64::from(Menus::width_of(&again(cx)));
        let (x, y) = self
            .laid()
            .menu_at(listed, wide, f64::from(self.frame.size.width));
        cx.emit(Ask::Menu {
            which,
            again,
            at: self.frame.origin + point(px(x as f32), px(y as f32)),
            opens: Opens::Above,
        });
    }

    fn listen(&self, hitbox: &Hitbox, window: &mut Window, cx: &mut Context<Self>) {
        let foot = cx.entity();
        on_bubble_over(window, hitbox, move |event: &MouseDownEvent, _, cx| {
            foot.update(cx, |foot, cx| foot.mouse_down(event, cx));
        });
        let (foot, over) = (cx.entity(), hitbox.clone());
        on_bubble(window, move |event: &MouseMoveEvent, window, cx| {
            let hovered = over.is_hovered(window);
            foot.update(cx, |foot, cx| {
                let part = foot.part_at(event.position).filter(|_| hovered);
                foot.point_at(part, cx);
            });
        });
    }

    fn paint(&self, window: &mut Window, cx: &mut Context<Self>) {
        let (left, top) = (
            f32::from(self.frame.origin.x),
            f32::from(self.frame.origin.y),
        );
        let (wide, tall) = (
            f32::from(self.frame.size.width),
            f32::from(self.frame.size.height),
        );
        // The hairlines of the lists above it: over the foot, and at the sidebar's right.
        let hairline = mixed(Token::Foreground, 0.06);
        fill(window, frame(left, top, wide, 1.0), hairline);
        if !kit::scene::live() {
            fill(window, frame(left + wide - 1.0, top, 1.0, tall), hairline);
        }
        for (part, key) in [(Part::Computer, c"computer"), (Part::Menu, c"menu")] {
            let level = fade(window, key, self.over == Some(part));
            let ground = mixed(Token::Foreground, 0.08 * level);
            rounded(window, self.frame_of(part), ground, CONTROL_RADIUS);
        }
        let (laid, ink) = (self.laid(), color(Token::Foreground));
        let glyph = self.in_window(&laid.glyph);
        icons::draw(window, cx, Glyph::Monitor, glyph, ink);
        if self.shown.needs_you {
            paint_needs_you(window, cx, glyph);
        }
        let room = laid.name_width as f32;
        let name = cut_keeping(&self.shown.title, name_face(), room, self.shown.stands);
        draw_line(
            window,
            cx,
            &name,
            name_face(),
            ink,
            left + laid.name_x as f32,
            f32::from(glyph.center().y) - LINE_HEIGHT / 2.0,
            LINE_HEIGHT,
            room + 1.0,
            None,
        );
        let menu = inset(self.in_window(&laid.menu), GLYPH_INSET, GLYPH_INSET);
        icons::draw(window, cx, Glyph::Menu, menu, ink);
    }
}

/// The face of a name in the rows above.
fn name_face() -> Face {
    Face::sans(12.0, 400.0)
}

impl EventEmitter<Ask> for Foot {}

impl Render for Foot {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let foot = cx.entity();
        kit::controls::placed("sidebar-foot", cx.entity_id(), self.frame).child(
            canvas(
                |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::BlockMouse),
                move |_, hitbox, window, cx| {
                    foot.update(cx, |foot, cx| {
                        // The sidebar may have been put away and back under a pointer that is
                        // elsewhere now.
                        let at = window.mouse_position();
                        foot.over = foot.part_at(at).filter(|_| hitbox.is_hovered(window));
                        foot.paint(window, cx);
                        foot.listen(&hitbox, window, cx);
                    })
                },
            )
            .size_full(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{AppContext as _, TestAppContext};
    use std::cell::RefCell;

    #[gpui::test]
    fn a_tooltip_goes_with_the_pointer_though_a_frame_was_drawn_in_between(
        cx: &mut TestAppContext,
    ) {
        cx.update(|cx| kit::text::install(cx.text_system().clone()));
        let foot = cx.new(|_| Foot::default());
        let hints = Rc::new(RefCell::new(Vec::new()));
        let heard = hints.clone();
        cx.update(|cx| {
            cx.subscribe(&foot, move |_, ask: &Ask, _| {
                if let Ask::Tooltip(hint) = ask {
                    heard.borrow_mut().push(hint.is_some());
                }
            })
            .detach();
        });
        foot.update(cx, |foot, cx| foot.point_at(Some(Part::Menu), cx));
        // The palette comes over the foot, which is drawn before the pointer moves.
        foot.update(cx, |foot, _| foot.over = None);
        foot.update(cx, |foot, cx| foot.point_at(None, cx));
        // It moves on over other controls, whose tooltips are theirs.
        foot.update(cx, |foot, cx| foot.point_at(None, cx));
        assert_eq!(*hints.borrow(), [true, false]);
    }
}
