//! A skin's frames (ADR-0027): art drawn where no words are, in the room each part already has,
//! so nothing moves. Along the title bar's foot and down the sidebar's right edge a frame repeats,
//! as tall or as wide as its SVG says up to `EDGE_MOST_POINTS`; on the line above the sessions list
//! it is drawn once, centred, up to `DIVIDER_MOST`. A frame that names colours of its own is drawn
//! in them (`colour_art`); one drawn in black takes the skin's accent, so a club's colour, picked
//! as the accent, runs along the edges. An SVG's units are points.

mod edge;

use crate::core::{c, text};
use crate::nr::{nr_skin_art_revision, nr_skin_frame};
use crate::theme::{Token, color};
use gpui::{
    App, Bounds, Pixels, SharedString, Size, TransformationMatrix, Window, point, px, size,
};
use northroom_core::settings::appearance::Border;
use northroom_core::skin::Frame;
use resvg::usvg;
use std::cell::RefCell;
use std::collections::HashMap;

/// A frame along an edge is at most this many points across it.
const EDGE_MOST_POINTS: f32 = 12.0;
/// A divider is at most this many points wide and tall.
const DIVIDER_MOST: (f32, f32) = (160.0, 16.0);

/// A frame as drawn: the key GPUI keeps it under, its SVG and its size in points.
#[derive(Clone)]
struct Drawn {
    key: SharedString,
    svg: std::sync::Arc<[u8]>,
    points: Size<Pixels>,
}

thread_local! {
    /// Each frame asked for at the skin's art revision, `None` for one it has not.
    static KEPT: RefCell<(u64, HashMap<Frame, Option<Drawn>>)> = RefCell::new((0, HashMap::new()));
}

/// The skin's frame for `frame`, asked of the core once each revision of its art.
fn drawn(frame: Frame) -> Option<Drawn> {
    let revision = nr_skin_art_revision();
    KEPT.with(|kept| {
        let mut kept = kept.borrow_mut();
        if kept.0 != revision {
            *kept = (revision, HashMap::new());
        }
        kept.1
            .entry(frame)
            .or_insert_with(|| {
                let named = c(frame.name());
                // SAFETY: a NUL-terminated name.
                let svg = text(&unsafe { nr_skin_frame(named.as_ptr()) });
                let tree = usvg::Tree::from_str(&svg, &usvg::Options::default()).ok()?;
                let side = tree.size();
                Some(Drawn {
                    key: SharedString::from(format!("frame/{revision}/{}.svg", frame.name())),
                    svg: svg.into_bytes().into(),
                    points: size(px(side.width()), px(side.height())),
                })
            })
            .clone()
    })
}

/// Draws the skin's frame for `frame` in `room`: the title bar or the sidebar for a frame along
/// an edge, the line above the sessions list for the divider. Border choices leave the divider alone.
pub fn paint(window: &mut Window, cx: &App, frame: Frame, room: Bounds<Pixels>) {
    let art = drawn(frame);
    if frame == Frame::Divider {
        if let Some(art) = art {
            paint_art(window, cx, frame, room, art, None);
        }
        return;
    }
    let effects = crate::nr::nr_skin_effects();
    if effects.border == Border::Off || crate::core::is_empty(&room) {
        return;
    }
    let edge = edge::Edge::new(window, cx, frame, room, effects);
    if matches!(effects.border, Border::Wave | Border::Flow)
        || art.as_ref().is_some_and(|a| edge::water(frame, &a.svg))
    {
        edge.wave(window);
    } else if let Some(art) = art {
        paint_art(
            window,
            cx,
            frame,
            room,
            art,
            effects.edge_light.then_some(&edge),
        );
    } else if effects.edge_light {
        edge.plain(window);
    }
}

fn paint_art(
    window: &mut Window,
    cx: &App,
    frame: Frame,
    room: Bounds<Pixels>,
    drawn: Drawn,
    edge: Option<&edge::Edge>,
) {
    for at in placed(frame, drawn.points, room) {
        if !crate::colour_art::paint(window, &drawn.key, &drawn.svg, at, 0.0) {
            let unit = TransformationMatrix::unit();
            let accent = color(Token::Primary);
            let _ = window.paint_svg(at, drawn.key.clone(), Some(&drawn.svg), unit, accent, cx);
        }
        let light = edge.map_or(0., |edge| edge.brightness(at.center()));
        if light > 0. {
            let _ = window.paint_svg(
                at,
                drawn.key.clone(),
                Some(&drawn.svg),
                TransformationMatrix::unit(),
                edge::glint().alpha(light),
                cx,
            );
        }
    }
}

/// Where each copy of a frame `points` large goes in `room`.
fn placed(frame: Frame, points: Size<Pixels>, room: Bounds<Pixels>) -> Vec<Bounds<Pixels>> {
    let (width, height) = (f32::from(points.width), f32::from(points.height));
    if width <= 0.5 || height <= 0.5 || crate::core::is_empty(&room) {
        return Vec::new();
    }
    match frame {
        Frame::TitleBar => {
            let tall = height.min(EDGE_MOST_POINTS);
            let tile = size(px(width * tall / height), px(tall));
            let top = room.origin.y + room.size.height - px(tall);
            repeated(room.size.width, tile.width)
                .map(|along| Bounds {
                    origin: point(room.origin.x + along, top),
                    size: tile,
                })
                .collect()
        }
        Frame::Sidebar => {
            let wide = width.min(EDGE_MOST_POINTS);
            let tile = size(px(wide), px(height * wide / width));
            let left = room.origin.x + room.size.width - px(wide);
            repeated(room.size.height, tile.height)
                .map(|along| Bounds {
                    origin: point(left, room.origin.y + along),
                    size: tile,
                })
                .collect()
        }
        Frame::Divider => {
            let scale = (DIVIDER_MOST.0 / width)
                .min(DIVIDER_MOST.1 / height)
                .min(1.0);
            let shown = size(px(width * scale), px(height * scale));
            vec![Bounds {
                origin: room.center() - point(shown.width / 2.0, shown.height / 2.0),
                size: shown,
            }]
        }
    }
}

/// The offsets along a run `length` long at which copies `each` long start, the last cut off.
fn repeated(length: Pixels, each: Pixels) -> impl Iterator<Item = Pixels> {
    let count = (f32::from(length) / f32::from(each)).ceil().max(0.0) as usize;
    (0..count).map(move |index| each * index as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds {
            origin: point(px(x), px(y)),
            size: size(px(width), px(height)),
        }
    }

    #[test]
    fn a_frame_along_the_title_bar_repeats_at_its_foot_no_taller_than_the_edge_allows() {
        // Twice as tall as allowed: halved both ways.
        let copies = placed(
            Frame::TitleBar,
            size(px(72.0), px(24.0)),
            room(0.0, 0.0, 100.0, 42.0),
        );
        assert_eq!(copies.len(), 3);
        assert_eq!(copies[0], room(0.0, 30.0, 36.0, 12.0));
        assert_eq!(copies[2].origin, point(px(72.0), px(30.0)));
    }

    #[test]
    fn a_frame_down_the_sidebar_repeats_at_its_right_edge() {
        let copies = placed(
            Frame::Sidebar,
            size(px(6.0), px(40.0)),
            room(0.0, 42.0, 250.0, 100.0),
        );
        assert_eq!(copies.len(), 3);
        assert_eq!(copies[0], room(244.0, 42.0, 6.0, 40.0));
        assert_eq!(copies[1].origin, point(px(244.0), px(82.0)));
    }

    #[test]
    fn a_divider_is_drawn_once_in_the_middle_of_its_line_and_no_larger_than_allowed() {
        let copies = placed(
            Frame::Divider,
            size(px(320.0), px(16.0)),
            room(0.0, 500.0, 250.0, 6.0),
        );
        assert_eq!(copies, vec![room(45.0, 499.0, 160.0, 8.0)]);
        assert!(
            placed(
                Frame::Divider,
                size(px(0.0), px(9.0)),
                room(0.0, 0.0, 9.0, 9.0)
            )
            .is_empty()
        );
    }
}
