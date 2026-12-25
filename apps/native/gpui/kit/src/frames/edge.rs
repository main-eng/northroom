//! The curve and the panel cut share one quadratic path. Changes stay within the six
//! points reserved for the artwork, so the sidebar drag target and all text stay put.

use crate::nr::NrSkinEffects;
use crate::theme::{Token, color};
use gpui::{App, Bounds, ContentMask, Hsla, PathBuilder, Pixels, Point, Window, point, px};
use northroom_core::settings::appearance::Border;
use northroom_core::skin::Frame;

const HALF: f32 = 20.0;
const PERIOD: f32 = 2.0 * HALF;
const DEPTH: f32 = 2.25;
const RISE: f32 = 1.5;

/// The wave artwork shared by the water themes and by personal skins borrowing their style.
/// Only replace that exact artwork. A custom SVG keeps its own shape.
pub(super) fn water(frame: Frame, svg: &[u8]) -> bool {
    let source: &[u8] = match frame {
        Frame::TitleBar => {
            include_bytes!("../../../../core/assets/skins/shared/tide/frames/rule.svg")
        }
        Frame::Sidebar => {
            include_bytes!("../../../../core/assets/skins/shared/tide/frames/rail.svg")
        }
        Frame::Divider => return false,
    };
    svg == source
}

pub(super) struct Edge {
    vertical: bool,
    room: Bounds<Pixels>,
    length: f32,
    shift: f32,
    light: bool,
    seconds: f64,
    pointer: Option<Point<Pixels>>,
}

impl Edge {
    pub fn new(
        window: &Window,
        cx: &App,
        frame: Frame,
        room: Bounds<Pixels>,
        effects: NrSkinEffects,
    ) -> Self {
        let vertical = frame == Frame::Sidebar;
        let length = f32::from(if vertical {
            room.size.height
        } else {
            room.size.width
        });
        let moving = (effects.edge_light || effects.border == Border::Flow)
            && crate::motion::theme_moves(window);
        let seconds = if moving {
            crate::motion::again_in(window, cx, crate::motion::STEADY);
            crate::motion::now()
        } else {
            0.0
        };
        let speed = if vertical { -8.0 } else { 8.0 };
        let shift = if effects.border == Border::Flow {
            (seconds * speed).rem_euclid(f64::from(PERIOD)) as f32
        } else {
            0.
        };
        Self {
            vertical,
            room,
            length,
            shift,
            light: effects.edge_light,
            seconds,
            pointer: moving.then(|| window.mouse_position()),
        }
    }

    fn at(&self, along: f32, inset: f32) -> Point<Pixels> {
        if self.vertical {
            point(self.room.right() - px(inset), self.room.top() + px(along))
        } else {
            point(self.room.left() + px(along), self.room.bottom() - px(inset))
        }
    }

    /// A broad travelling glint, and another where the pointer meets the rim.
    pub fn brightness(&self, at: Point<Pixels>) -> f32 {
        if !self.light {
            return 0.0;
        }
        let pointer = self.pointer.map_or(f32::INFINITY, |p| {
            f32::from(at.x - p.x).hypot(f32::from(at.y - p.y))
        });
        let coordinate = if self.vertical { -at.y } else { at.x };
        let distance =
            (f64::from(coordinate) - self.seconds * 76. + 300.).rem_euclid(600.) as f32 - 300.;
        let bell = |d: f32| (1.0 - (d / 118.).powi(2)).max(0.).powi(2);
        bell(distance).max(bell(pointer))
    }

    fn curve(&self, path: &mut PathBuilder, start: f32, rise: f32) {
        path.curve_to(
            self.at(start + HALF, DEPTH),
            self.at(start + HALF / 2., DEPTH + rise * 2.),
        );
    }

    pub fn wave(&self, window: &mut Window) {
        let start = self.shift - PERIOD;
        let mut panel = PathBuilder::fill();
        let mut rim = PathBuilder::stroke(px(1.1));
        panel.move_to(self.at(start, 0.));
        panel.line_to(self.at(start, DEPTH));
        rim.move_to(self.at(start, DEPTH));
        let mut along = start;
        let mut rise = RISE;
        while along < self.length {
            self.curve(&mut panel, along, rise);
            self.curve(&mut rim, along, rise);
            rise = -rise;
            along += HALF;
        }
        panel.line_to(self.at(along, 0.));
        panel.close();
        window.with_content_mask(Some(ContentMask { bounds: self.room }), |window| {
            if let Ok(path) = panel.build() {
                window.paint_path(path, color(Token::Ground).alpha(1.));
            }
            if let Ok(path) = rim.build() {
                window.paint_path(path, color(Token::Primary).alpha(0.62));
            }
            if self.light {
                self.shine(window, start);
            }
        });
    }

    /// Each short stroke meets the previous one's end colour.
    fn shine(&self, window: &mut Window, mut start: f32) {
        let mut rise = RISE;
        while start < self.length {
            let a = self.brightness(self.at(start, DEPTH));
            let b = self.brightness(self.at(start + HALF, DEPTH));
            if a + b > 0.0 {
                self.highlight(window, start, rise, a, b);
            }
            start += HALF;
            rise = -rise;
        }
    }

    fn highlight(&self, window: &mut Window, start: f32, rise: f32, a: f32, b: f32) {
        let accent = color(Token::Primary);
        let angle = if self.vertical { 180. } else { 90. };
        for (width, ink, opacity) in [(4., accent, 0.14), (1.35, glint(), 0.95)] {
            let mut stroke = PathBuilder::stroke(px(width));
            stroke.move_to(self.at(start, DEPTH));
            self.curve(&mut stroke, start, rise);
            if let Ok(path) = stroke.build() {
                window.paint_path(
                    path,
                    gpui::linear_gradient(
                        angle,
                        gpui::linear_color_stop(ink.alpha(opacity * a), 0.),
                        gpui::linear_color_stop(ink.alpha(opacity * b), 1.),
                    ),
                );
            }
        }
    }

    /// With no supplied frame, draw a fine accent line only where the light passes.
    pub fn plain(&self, window: &mut Window) {
        let mut start = 0.;
        while start < self.length {
            let end = (start + HALF).min(self.length);
            let a = self.at(start, 1.);
            let b = self.at(end, 0.);
            let (from, to) = (self.brightness(a), self.brightness(b));
            if from + to > 0. {
                let ink = color(Token::Primary);
                let gradient = gpui::linear_gradient(
                    if self.vertical { 180. } else { 90. },
                    gpui::linear_color_stop(ink.alpha(from), 0.),
                    gpui::linear_color_stop(ink.alpha(to), 1.),
                );
                window.paint_quad(gpui::fill(Bounds::from_corners(a, b), gradient));
            }
            start = end;
        }
    }
}

pub(super) fn glint() -> Hsla {
    let mut ink = color(Token::Primary);
    ink.l = if color(Token::Ground).l < 0.5 {
        0.85
    } else {
        0.32
    };
    ink
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    fn sample(vertical: bool) -> Edge {
        Edge {
            vertical,
            room: Bounds {
                origin: point(px(13.), px(22.)),
                size: size(px(300.), px(180.)),
            },
            length: 180.,
            shift: 0.,
            light: true,
            seconds: 0.,
            pointer: None,
        }
    }

    #[test]
    fn both_edges_are_inset_from_the_correct_side_and_leave_room_for_text() {
        let top = sample(false);
        let side = sample(true);
        for depth in [DEPTH - RISE, DEPTH, DEPTH + RISE] {
            let point_a = top.at(20., depth);
            let point_b = side.at(20., depth);
            assert_eq!(point_a, point(px(33.), px(202. - depth)));
            assert_eq!(point_b, point(px(313. - depth), px(42.)));
            assert!((0.55..6.).contains(&depth));
        }
    }

    #[test]
    fn the_highlight_repeats_without_a_jump_and_only_reacts_when_enabled() {
        let mut edge = sample(false);
        assert_eq!(
            edge.brightness(point(px(0.), px(0.))),
            edge.brightness(point(px(600.), px(0.)))
        );
        let at = point(px(300.), px(201.));
        assert_eq!(edge.brightness(at), 0.);
        edge.pointer = Some(at);
        assert_eq!(edge.brightness(at), 1.);
        edge.light = false;
        assert_eq!(edge.brightness(at), 0.);
    }
}
