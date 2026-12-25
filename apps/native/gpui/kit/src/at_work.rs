//! What a message box shows while the agent it speaks to works, in place of a line that says so:
//! a light that runs round its edge in the theme's accent. Over a skin's scene, the scene's own
//! rain, embers or petals fall in its glass as well (`scene::pane_at_work`), so each skin works in
//! its own way. It comes and goes softly. With reduced motion the whole edge is lit, and still.

use crate::controls::spinner::clock;
use crate::motion::{SWIFT, again_in};
use crate::nr::{nr_motion_spin, nr_motion_spins};
use crate::theme::{Token, color};
use gpui::{App, Bounds, PathBuilder, Pixels, Point, Window, point, px};
use std::f32::consts::{FRAC_PI_2, TAU};

/// How long the light takes to come up or go, and to run once round, in seconds.
const EASES: f64 = 0.4;
const LAP: f64 = 3.6;
/// How much of the edge the light trails over, drawn in pieces about this long, in points, each
/// of one strength.
const TAIL: f32 = 0.42;
const PIECE: f32 = 14.0;
/// How far before its head the light fades in, and in how many pieces.
const TIP: f32 = 28.0;
const TIP_PIECES: usize = 7;
/// The edge's corners are drawn in straight steps this long.
const STEP: f32 = 2.0;
/// How strongly the whole edge is lit under the light, and with reduced motion.
const REST: f32 = 0.16;
const STILL: f32 = 0.6;
/// The light's line and the glow round it: how wide each is, and how strong.
const STROKES: [(f32, f32); 2] = [(5.0, 0.20), (1.5, 1.0)];

/// Whether the agent of a message box works, and since when it does or does not.
#[derive(Clone, Copy, Debug, Default)]
pub struct AtWork {
    works: bool,
    turned: Option<f64>,
}

impl AtWork {
    /// The agent works, or no longer does.
    pub fn set(&mut self, works: bool) {
        self.set_at(works, clock());
    }

    fn set_at(&mut self, works: bool, now: f64) {
        if self.works != works {
            // Turned about halfway, it goes back from where it is.
            let shown = f64::from(self.shows_at(now));
            let gone = if works { shown } else { 1.0 - shown };
            *self = Self {
                works,
                turned: Some(now - gone * EASES),
            };
        }
    }

    /// How much of it shows now, 0 to 1.
    pub fn shows(&self) -> f32 {
        self.shows_at(clock())
    }

    fn shows_at(&self, now: f64) -> f32 {
        let since = self.turned.map_or(1.0, |turned| (now - turned) / EASES);
        let eased = since.clamp(0.0, 1.0) as f32;
        if self.works { eased } else { 1.0 - eased }
    }

    /// Draws the light round the box at `frame`, whose corners are `radius` round.
    pub(crate) fn paint(&self, window: &mut Window, cx: &App, frame: Bounds<Pixels>, radius: f32) {
        let shows = self.shows();
        if shows <= 0.0 && !self.works {
            return;
        }
        let reduced = crate::platform::reduce_motion();
        let edge = Edge::new(frame, radius);
        let rest = if reduced { STILL } else { REST };
        edge.stroke(window, (0.0, edge.length), rest * shows);
        if !reduced {
            let head = head(clock()) * edge.length;
            for (from, long, strength) in light(edge.length) {
                edge.stroke(window, (head + from, long), strength * shows);
            }
        }
        if shows < 1.0 {
            window.request_animation_frame();
        } else if nr_motion_spins(reduced) {
            again_in(window, cx, SWIFT);
        }
    }
}

/// Where the light's head is at `seconds`, as a share of the way round: once round in `LAP`, and
/// on from where it began.
fn head(seconds: f64) -> f32 {
    nr_motion_spin(seconds / LAP, false) as f32
}

/// The light on an edge `length` long, in pieces: where each begins from the light's head, how
/// long it is and how strong. They go with the head, so the light glides and never steps.
fn light(length: f32) -> impl Iterator<Item = (f32, f32, f32)> {
    let tail = length * TAIL;
    let trail = (tail / PIECE).ceil().max(1.0);
    let behind = (0..trail as usize).map(move |index| {
        let long = tail / trail;
        let left = 1.0 - (index as f32 + 0.5) / trail;
        (-long * (index + 1) as f32, long, left * left)
    });
    let ahead = (0..TIP_PIECES).map(|index| {
        let long = TIP / TIP_PIECES as f32;
        let left = 1.0 - (index as f32 + 0.5) / TIP_PIECES as f32;
        (long * index as f32, long, left * left)
    });
    behind.chain(ahead)
}

/// The edge of a box, half a point inside it, measured clockwise from the top left corner's end.
struct Edge {
    box_: Bounds<Pixels>,
    radius: f32,
    length: f32,
}

impl Edge {
    fn new(frame: Bounds<Pixels>, radius: f32) -> Self {
        let box_ = crate::core::inset(frame, 0.5, 0.5);
        let (width, height) = (f32::from(box_.size.width), f32::from(box_.size.height));
        let radius = (radius - 0.5).min(width / 2.0).min(height / 2.0).max(0.0);
        Self {
            box_,
            radius,
            length: 2.0 * (width + height) - 8.0 * radius + TAU * radius,
        }
    }

    /// Draws the edge from `from` on for `long`, in the accent at `strength`.
    fn stroke(&self, window: &mut Window, (from, long): (f32, f32), strength: f32) {
        let ink = color(Token::Primary);
        let places: Vec<Point<Pixels>> = self
            .stops(from, long)
            .into_iter()
            .map(|along| self.at(along))
            .collect();
        for (width, share) in STROKES {
            let mut path = PathBuilder::stroke(px(width));
            path.move_to(places[0]);
            for place in &places[1..] {
                path.line_to(*place);
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, ink.alpha(ink.a * strength * share));
            }
        }
    }

    /// Where a line along the edge from `from` on for `long` turns, its ends among them: at the
    /// ends of a straight side, and every `STEP` round a corner. The light is drawn dozens of
    /// times a second for as long as an agent works, so a side is one line and not hundreds.
    fn stops(&self, from: f32, long: f32) -> Vec<f32> {
        let (width, height) = (
            f32::from(self.box_.size.width),
            f32::from(self.box_.size.height),
        );
        let arc = FRAC_PI_2 * self.radius;
        let half = width + height - 4.0 * self.radius + 2.0 * arc;
        let sides = [width - 2.0 * self.radius, height - 2.0 * self.radius];
        let end = from + long;
        let mut stops = vec![from];
        // Each side and the corner after it, from the round of the edge `from` is in.
        let mut start = (from / self.length).floor() * self.length;
        while start < end && half > 0.0 {
            for side in sides {
                let corner = start + side;
                let steps = (arc / STEP).ceil().max(1.0);
                let turns = (0..=steps as usize).map(|step| corner + arc * step as f32 / steps);
                stops.extend(turns.filter(|&at| at > from && at < end));
                start = corner + arc;
            }
        }
        stops.push(end);
        stops
    }

    fn at(&self, along: f32) -> Point<Pixels> {
        let mut left = along.rem_euclid(self.length);
        let r = self.radius;
        let (width, height) = (
            f32::from(self.box_.size.width),
            f32::from(self.box_.size.height),
        );
        // Each side, then the corner after it: where the side starts, which way it goes, how
        // long it is.
        let sides = [
            ((r, 0.0), (1.0, 0.0), width - 2.0 * r),
            ((width, r), (0.0, 1.0), height - 2.0 * r),
            ((width - r, height), (-1.0, 0.0), width - 2.0 * r),
            ((0.0, height - r), (0.0, -1.0), height - 2.0 * r),
        ];
        let placed = |x: f32, y: f32| self.box_.origin + point(px(x), px(y));
        for ((x, y), (dx, dy), long) in sides {
            if left <= long {
                return placed(x + dx * left, y + dy * left);
            }
            left -= long;
            let arc = FRAC_PI_2 * r;
            if left <= arc {
                // The corner turns about a point to the right of the way the side goes.
                let (end, turned) = ((x + dx * long, y + dy * long), left / r);
                let (sin, cos) = turned.sin_cos();
                return placed(
                    end.0 + (dx * sin - dy * (1.0 - cos)) * r,
                    end.1 + (dy * sin + dx * (1.0 - cos)) * r,
                );
            }
            left -= arc;
        }
        placed(r, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::size;

    fn edge() -> Edge {
        Edge::new(
            Bounds {
                origin: point(px(10.0), px(20.0)),
                size: size(px(301.0), px(81.0)),
            },
            14.5,
        )
    }

    #[test]
    fn the_light_runs_round_the_edge_without_a_jump() {
        let edge = edge();
        let steps = 2000;
        let step = edge.length / steps as f32;
        for index in 0..=steps {
            let (a, b) = (
                edge.at(index as f32 * step),
                edge.at((index + 1) as f32 * step),
            );
            let apart = f32::from(b.x - a.x).hypot(f32::from(b.y - a.y));
            assert!(
                (apart - step).abs() < step * 0.05,
                "{index}: {apart} {step}"
            );
            assert!(a.x >= px(10.4) && a.x <= px(310.6) && a.y >= px(20.4) && a.y <= px(100.6));
        }
    }

    #[test]
    fn the_light_follows_the_edge_in_few_lines() {
        let edge = edge();
        // Two sides of 272 and 52 and their corners, twice: far fewer than one every `STEP`.
        assert!(edge.stops(0.0, edge.length).len() < 60);
        for from in [-300.0, -1.0, 0.0, 100.0, 271.0, 280.0, 700.0] {
            for long in [3.0, PIECE, 200.0, edge.length] {
                let stops = edge.stops(from, long);
                assert_eq!((stops[0], stops[stops.len() - 1]), (from, from + long));
                for pair in stops.windows(2) {
                    assert!(pair[1] > pair[0], "{from} {long}: {pair:?}");
                    // The line between two of them never leaves the edge.
                    let (a, b) = (edge.at(pair[0]), edge.at(pair[1]));
                    let on = edge.at((pair[0] + pair[1]) / 2.0);
                    let off = f32::from((a.x + b.x) / 2.0 - on.x)
                        .hypot(f32::from((a.y + b.y) / 2.0 - on.y));
                    assert!(off < 0.05, "{from} {long}: {off} off the edge at {pair:?}");
                }
            }
        }
    }

    #[test]
    fn the_light_goes_all_the_way_round_and_on_without_a_cut() {
        let edge = edge();
        let frames = 600;
        let at = |frame: i32| edge.at(head(f64::from(frame) * LAP * 2.0 / 600.0) * edge.length);
        let step = edge.length * 2.0 / 600.0;
        let mut reached = [false; 4];
        for frame in 0..frames {
            let (a, b) = (at(frame), at(frame + 1));
            let apart = f32::from(b.x - a.x).hypot(f32::from(b.y - a.y));
            assert!(apart < step * 1.05, "it jumps {apart} at {frame}");
            let sides = [
                a.y < px(21.0),
                a.x > px(310.0),
                a.y > px(100.0),
                a.x < px(11.0),
            ];
            for (seen, on) in reached.iter_mut().zip(sides) {
                *seen |= on;
            }
        }
        assert_eq!(reached, [true; 4]);
    }

    #[test]
    fn the_light_is_brightest_at_its_head_and_fades_both_ways_without_gaps() {
        let mut pieces: Vec<_> = light(1600.0).collect();
        pieces.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert!((pieces[0].0 + 1600.0 * TAIL).abs() < 0.01);
        for two in pieces.windows(2) {
            assert!((two[0].0 + two[0].1 - two[1].0).abs() < 0.01, "{two:?}");
            assert_eq!(two[0].2 < two[1].2, two[1].0 < 0.0, "{two:?}");
        }
        let (start, long, strength) = pieces[pieces.len() - 1];
        assert!((start + long - TIP).abs() < 0.01 && strength < 0.02);
        assert!(pieces.iter().any(|piece| piece.2 > 0.9));
    }

    #[test]
    fn it_comes_and_goes_softly_and_turns_back_from_where_it_is() {
        let mut at_work = AtWork::default();
        let began = 100.0;
        assert_eq!(at_work.shows_at(began), 0.0);
        at_work.set_at(true, began);
        assert!(at_work.shows_at(began) == 0.0 && at_work.shows_at(began + 1.0) == 1.0);
        let turned = began + EASES * 0.25;
        at_work.set_at(false, turned);
        assert!((at_work.shows_at(turned) - 0.25).abs() < 0.001);
        assert_eq!(at_work.shows_at(turned + EASES), 0.0);
    }
}
